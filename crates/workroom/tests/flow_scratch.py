"""The flow check's `scratch` part, in a Workroom of its own: `flow.py WORKROOM --only scratch` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, re, shutil, signal, subprocess, tempfile, time
from flowlib import answer_all, check, idle, new_repo, record_of, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM

MB = 1 << 20
TMPFS = "1021994"
# Where a program's scratch folders and its home are, as the numbers of their file systems.
PLACES = 'echo places $(stat -f -c %t /tmp /var/tmp "$HOME")'


def on_tmpfs(path):
    return subprocess.run(["stat", "-f", "-c", "%t", str(path)], capture_output=True, text=True).stdout.strip() == TMPFS


def places(text):
    """What a run of PLACES printed: (`/tmp` on the disk, `/var/tmp` on the disk, the home in memory)."""
    words = re.search(r"places ([0-9a-f]+) ([0-9a-f]+) ([0-9a-f]+)", text).groups()
    return words[0] != TMPFS, words[1] != TMPFS, words[2] == TMPFS


# fits: crates/fence/src/scratch.rs crates/fence/src/bwrap.rs crates/fence/src/session.rs
# seconds: 40
def scratch(base, others):
    """What an agent, a check, a setup or a workflow's command writes to /tmp and /var/tmp takes the disk and not the
    memory; no other sandbox sees it; it is gone after an end, a stop, and a kill of Workroom, and a link left in it
    leads nowhere. An agent's home folder stays in memory. When the disk is almost full, the one that took the most is
    stopped, and it is said why."""
    # The checks of memory need a folder on the disk. In a sandbox /var/tmp may be memory: the build's folder is not. The
    # names are short, for the paths of the sockets below it.
    own = pathlib.Path(tempfile.mkdtemp(prefix="", dir=pathlib.Path(WORKROOM).parents[1])) if on_tmpfs(base) else base
    try:
        ran(own, base, others)
    finally:
        if own != base:
            for h in others:
                if h.proc and h.proc.poll() is None:
                    h.kill()
            shutil.rmtree(own, ignore_errors=True)


def ran(own, base, others):
    home, repo = own / "h1", new_repo(base / "repo-scratch")
    # The data folder may be one a person had files in: folders of theirs, closed to others like Workroom's own.
    theirs = [home / "scratch", home / "workroom-scratch-7"]
    home.mkdir(mode=0o700)
    for d in theirs:
        d.mkdir(mode=0o700)
        (d / "notes").write_text("mine")
    kept = lambda: all((d / "notes").is_file() and (d / "notes").read_text() == "mine" for d in theirs)
    # Each run of Workroom makes a folder of its own for its sandboxes' folders, with a file that says so.
    roots = lambda: [d for d in home.glob("workroom-scratch-*") if d not in theirs]
    left = lambda: [p.name for d in roots() for p in d.glob("*") if p.name != ".made-by-workroom"]
    # A command of Claude Code runs in its own sandbox inside Workroom's: of /tmp it may write only its $TMPDIR. What the
    # program starts without that (`helper`) may write all of /tmp and /var/tmp.
    in_tmp = lambda name: list(home.glob(f"workroom-scratch-*/*/tmp/claude/{name}"))
    # Deleted by a thread of its own once the sandbox has ended: hundreds of MB, on a disk others write to as well. What
    # stays is named with its size.
    def gone(what):
        end = time.time() + 40
        while left() and time.time() < end:
            time.sleep(0.2)
        there = left() and subprocess.run(["du", "-a", "-d", "4", *map(str, roots())], capture_output=True, text=True).stdout
        check(not there, what, str(there)[-900:])
    h = Workroom(home).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    # An agent's command.
    outside = base / "scratch-outside"
    outside.mkdir()
    (outside / "keep").write_text("kept")
    t = h.new_task(p, "\n".join([
        f"bash {PLACES} > places.txt", "cat places.txt",
        f"helper ln -s {outside} /tmp/out && ln -s {outside}/keep /var/tmp/out && echo mine > /var/tmp/mine",
        f"bash ln -s {outside} $TMPDIR/out; head -c {512 * MB} /dev/zero > $TMPDIR/big",
        "waitfor go"]), title="Writes a lot", mode="accept-edits", start=True)
    big = lambda: next((f for f in in_tmp("big") if f.stat().st_size == 512 * MB), None)

    def written():
        for ask in h.task(t)["permissions"]:
            h.call("POST", f"/api/permissions/{ask['id']}/answer", {"decision": "allow"})
        return big()
    file = until(written, "the large file, in the scratch folder on this machine's disk")
    # Not by how much memory the machine uses: whatever else runs on it moves that number.
    check(not on_tmpfs(file), "512 MB an agent's command writes to its folder in /tmp are a file on the disk, not in memory")
    tmp, one, root = file.parents[1:4]
    modes = [oct(d.stat().st_mode & 0o7777) for d in (root, one, tmp)]
    check(modes == ["0o700", "0o700", "0o1777"], "nobody else on the computer gets to it", str(modes))
    check((tmp / "out").is_symlink() and (one / "var-tmp" / "out").is_symlink() and (one / "var-tmp" / "mine").is_file(),
          "control: links that lead out of it were left in /tmp and /var/tmp")
    # Another task's agent, meanwhile: the first one's turn goes on until this one has looked, however long that takes.
    t2 = h.new_task(p, f"bash echo own > $TMPDIR/own; echo looked $(ls -A /tmp /var/tmp $TMPDIR) $(ls -d {root} 2>&1) > seen.txt\ncat seen.txt", title="Looks", start=True)
    seen = says(answer_all(h, t2))[-1]
    check("looked" in seen and "own" in seen and "No such file" in seen and "big" not in seen and "mine" not in seen and big(),
          "another task's agent sees its own scratch files and nothing of these", seen)
    h.go(t)
    v = answer_all(h, t)
    disk = places(" ".join(says(v)))
    check(disk == (True, True, True), "an agent's /tmp and /var/tmp are on the disk, and its home is in memory", str(disk))
    gone("nothing is left after the turns ended")
    check((outside / "keep").read_text() == "kept", "a link the agent left in /tmp leads nowhere when it is cleared")

    # A check, a setup and a workflow's command: the home too may be on the disk, as none of them is given a secret.
    h.ok("POST", f"/api/projects/{p}/setup", {"command": f"{PLACES}; echo x > /tmp/left"})
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{PLACES}; ls -A /tmp; echo x > /tmp/left"})
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(
        "looks", "one", step_yaml("one", "One", "active", on={"enter": [f"run_command: {{ run: {json.dumps(['bash', '-c', PLACES + '; echo x > /tmp/left'])}, timeout: 60 }}"]},
                                  outcomes={"ok": "end", "failed": "end"}), step_yaml("end", "End", "done"))})
    t3 = h.new_task(p, "writenow a.txt a", title="Checked", mode="accept-edits", start=True)
    v = h.wait(t3, lambda v: idle(v) and (v["check"] or {}).get("state") not in (None, "running"))
    said = {"check": v["check"]["output"], "setup": record_of(h, t3, "task.setup")[0]["output"]}
    t4 = h.new_task(p, "nothing", title="Command", workflow="looks")
    ended = lambda: next((e["data"] for e in h.task(t4)["events"] if e["kind"] == "workflow" and "places " in e["data"].get("output", "")), None)
    said["command"] = until(ended, "the workflow's command to end")["output"]
    for what, text in said.items():
        check(places(text) == (True, True, False), f"a {what}'s /tmp, /var/tmp and home are on the disk", text[-300:])
    check("left" not in said["check"], "the check finds nothing the setup left", said["check"][-300:])
    gone("nothing is left after the check, the setup and the command")

    # A stop, then a kill of Workroom itself.
    hold = f"bash head -c {8 * MB} /dev/zero > $TMPDIR/held; ln -s {outside} $TMPDIR/out; sleep 300"
    held = lambda t: until(lambda: ([h.call("POST", f"/api/permissions/{a['id']}/answer", {"decision": "allow"}) for a in h.task(t)["permissions"]],
                                    in_tmp("held"))[1], "the held file")
    h.ok("POST", f"/api/projects/{p}/setup", {"command": ""})
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})
    t5 = h.new_task(p, hold, title="Stopped", start=True)
    held(t5); h.ok("POST", f"/api/tasks/{t5}/stop"); h.wait(t5, idle)
    gone("nothing is left after a stop")
    t6 = h.new_task(p, hold, title="Killed", start=True)
    held(t6); h.kill(signal.SIGKILL)
    check(left(), "control: a kill leaves the folder for the next start")
    # The next two steps without systemd scopes, as on a machine that has none: any start of Workroom ends the scopes of
    # the turns its data folder says are running, a second one's too. The first one would then clear the ended agent's
    # folder itself, and the look at what the second one deletes would say nothing.
    scopes = {k: h.env.pop(k) for k in ("XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS") if k in h.env}
    h.start()
    until(lambda: not roots(), "the leftovers to go at the next start", 20)
    check(kept() and (outside / "keep").read_text() == "kept", "the next start clears them, and nothing that is not Workroom's own")
    # A cut turn goes on by itself some seconds after each start, and its new sandbox has a scratch folder again. So a
    # task that was cut here is put away, whether its turn has begun again by now or not.
    put_away = lambda t: until(lambda: (h.call("POST", f"/api/tasks/{t}/stop"), h.call("POST", f"/api/tasks/{t}/discard"))[1][0] == 200, "the cut task to be put away")
    put_away(t6)

    # A second Workroom on the same data folder, with another port, while an agent of the first one runs.
    t7 = h.new_task(p, hold, title="Used", start=True)
    file = held(t7)[0]
    second = Workroom(home); others.append(second)
    second.start(back=False)
    # It looks for leftovers at its start, and four times more in the 8 seconds after it; then it says what it left.
    time.sleep(10)
    check(subprocess.run(["pgrep", "-f", str(file.parents[2])], capture_output=True).returncode == 0, "control: the first one's agent still runs")
    check(file.is_file() and file.stat().st_size == 8 * MB, "a second Workroom's start leaves the scratch files of a running one alone")
    second.kill(signal.SIGTERM)
    said = second.proc.stdout.read()
    check(kept() and said.count("nothing in it says that Workroom made it") == 1 and str(theirs[1]) in said and f"{theirs[0]} " not in said,
          "a folder of the person's with such a name is left as it is, and that is said", said[-900:])
    h.kill(signal.SIGTERM)
    h.env.update(scopes)

    # The disk is getting full: said once. Almost full: the one with the most scratch files is stopped, in plain words.
    h.env["WORKROOM_TEST_FREE_BYTES"] = str(1024 * MB)
    h.start()
    put_away(t7)
    t7 = h.new_task(p, f"bash head -c {300 * MB} /dev/zero > $TMPDIR/much\nsleep 7", title="Low", start=True)
    v = answer_all(h, t7)
    notes = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "getting full" in e["data"].get("text", "")]
    check(len(notes) == 1 and "1 GB free" in notes[0] and "300 MB" in notes[0] and v["turns"][-1]["outcome"] == "finished",
          "an agent whose scratch files take much of a disk that is getting full is told once, and goes on", str(notes))
    h.kill(signal.SIGTERM)

    h.env["WORKROOM_TEST_FREE_BYTES"] = str(400 * MB)
    h.start()
    t8 = h.new_task(p, f"writenow kept.txt work\nbash head -c {200 * MB} /dev/zero > $TMPDIR/much; sleep 300", title="Full", mode="accept-edits", start=True)
    v = answer_all(h, t8)
    said = json.dumps([e["data"] for e in v["events"]]) + json.dumps(v["turns"][-1])
    check("Workroom stopped the agent: the computer's disk was almost full (400 MB free)" in said and "Free some space on the disk" in said,
          "an agent that filled the disk is stopped, and its conversation says why and what to do", said[-900:])
    check((pathlib.Path(v["task"]["worktree"]) / "kept.txt").is_file(), "its work so far is kept")
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"head -c {200 * MB} /dev/zero > /tmp/much; sleep 300"})
    h.ok("POST", f"/api/tasks/{t8}/check")
    v = h.wait(t8, lambda v: (v["check"] or {}).get("state") not in (None, "running"))
    check(v["check"]["state"] == "error" and "disk was almost full" in v["check"]["why"], "a check that did is stopped too: it could not run, which is no word on the work", str(v["check"])[:500])
    # Next to nothing in /tmp: stopping it would give nothing back.
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo x > /tmp/little; sleep 1; echo fine"})
    h.ok("POST", f"/api/tasks/{t8}/check")
    v = h.wait(t8, lambda v: (v["check"] or {}).get("state") == "passed")
    check("fine" in v["check"]["output"], "one with next to nothing there goes on")
    gone("and nothing is left")
