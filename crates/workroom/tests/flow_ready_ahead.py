"""The flow check's `ready_ahead` part, in a Workroom of its own: `flow.py WORKROOM --only ready_ahead` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, subprocess, time
from flowlib import check, git, idle, new_repo, says, until, Workroom

# As in flow_ready_build.py: texts that are put together by the files' times. `out/big*` make the build large enough that
# it is copied in several pieces (4 MB each), and are as new as the build says they are.
MAKE = """all: out/a out/b out/big1 out/big2 out/big3
	@if test -e layout; then sh ./layout; fi
out/big%:
\t@mkdir -p out && echo "built big$*" && head -c 5000000 /dev/zero > $@
out/%: %.txt
\t@mkdir -p out && echo "built $*" && cp $< $@
"""

# A folder laid out as Cargo's, with what the compiler knows of a crate from its last two builds. That the real one goes on
# from the newer is checked in engine/ready_cargo_tests.rs.
LAYOUT = """cd out; mkdir -p cargo/debug/build cargo/debug/deps cargo/debug/.fingerprint; echo '{}' > cargo/.rustc_info.json
cd cargo/debug; mkdir -p incremental/one-1abc; cd incremental/one-1abc
for s in s-100-1a s-101-1b; do mkdir -p $s-hash; echo $s > $s-hash/dep-graph.bin; echo $s > $s-hash/query-cache.bin; : > $s.lock; done
"""


def threads(h, name):
    """The threads of Workroom with this name: each one's number and nice value."""
    found = []
    for t in pathlib.Path(f"/proc/{h.proc.pid}/task").iterdir():
        try:
            if (t / "comm").read_text().strip() == name:
                found.append((t.name, int((t / "stat").read_text().rpartition(")")[2].split()[16])))
        except OSError:
            pass  # it has just ended
    return found


# fits: crates/workroom/src/engine/ahead.rs crates/workroom/src/engine/ready.rs crates/workroom/src/engine/disk_room.rs
# seconds: 45
def ready_ahead(base, others):
    """A task's copy of the ready-made build is made while its agent reads, at the lowest priority: its first run finds
    it, or waits for the rest of it at ordinary priority and begins no second one. A copy nobody came for goes, with the
    turn, a stop, the task or a restart; a new ready-made build does not mix into it; and with little room there is none."""
    home, repo, clock = base / "h-ahead", new_repo(base / "repo-ahead"), base / "ahead-clock"
    clock.write_text("0")  # a look at the projects each second
    memory = base / "ahead-meminfo"
    memory.write_text(f"MemTotal: {64 << 20} kB\nMemAvailable: {60 << 20} kB\n")
    # While one of these files is there, the copying stands still after a piece: at the lowest priority, or for a run.
    slow, rest, clean = base / "ahead-slow", base / "ahead-rest", base / "ahead-clean"
    for name, text in (("Makefile", MAKE), ("a.txt", "first a\n"), ("b.txt", "first b\n"), (".gitignore", "out/\n")):
        (repo / name).write_text(text)
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "texts")
    h = Workroom(home, {"WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_TEST_MEMINFO_FILE": str(memory),
                        "WORKROOM_TEST_SLOW_AHEAD": str(slow), "WORKROOM_TEST_SLOW_AHEAD_REST": str(rest),
                        "WORKROOM_TEST_SLOW_CLEAN": str(clean), "WORKROOM_MACHINE_COMMANDS": "1"}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    builds = pathlib.Path(h.home) / "check-builds"
    kept = builds / f"s{p}"
    said = lambda: json.loads(next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == p)["ready_said"] or "{}")

    def made(what):
        tip = git(repo, "rev-parse", "main").strip()
        until(lambda: said().get("commit") == tip and said()["state"] == "made", what, secs=60)
        until(lambda: any(e["detail"].get("commit") == tip and e["detail"]["state"] == "made" for e in h.entries("project.ready_made")), what + " to stand in the record")

    def ahead(t):
        """The copies made ahead that there are of task `t`, whole or not."""
        return sorted(x for x in builds.glob(f"a{t}.ahead*") if x.is_dir())

    whole = lambda t: [x for x in ahead(t) if x.with_name(x.name + ".files").is_file()]
    held = lambda file: until(lambda: file.exists() and file.read_text() == "waits", "the copying to stand still")

    def begin(title, then="", command="make; cat out/a out/b"):
        """A task whose agent waits for `go` before its first run."""
        run = "wr run_check " + json.dumps({"command": command})
        return h.new_task(p, f"waitfor go\n{then}{run}", title=title, mode="accept-edits", start=True)

    def ended(t):
        v = h.wait(t, lambda v: idle(v) and v["turns"], secs=60)
        return says(v)[-1]

    def of_ready(t):
        return [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note" and "ready-made build" in e["data"].get("text", "")]

    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "", "quick": "true", "ready": "make"})
    made("the first build")

    # The copy is there before the run.
    one = begin("One", "writenow a.txt changed a\n")
    until(lambda: whole(one), "the copy ahead")
    early = not (builds / f"a{one}").exists() and of_ready(one) == []
    apart = [(x / "out/big1").stat() for x in (kept / "build", whole(one)[0])]
    check(early and len(ahead(one)) == 1 and apart[0].st_ino != apart[1].st_ino and apart[1].st_nlink == 1 and apart[0].st_mtime_ns == apart[1].st_mtime_ns,
          "a task's copy is there before its agent runs anything, with files of its own", str([early, ahead(one), apart]))
    h.go(one)
    told, notes = ended(one), of_ready(one)
    check("built a" in told and "built b" not in told and "built big" not in told and "changed a\nfirst b\n" in told
          and len(notes) == 1 and "copied while the agent worked)" in notes[0] and not ahead(one) and (builds / f"a{one}/out/a").exists(),
          "its first run takes that copy, builds what the task changed, and says so once", json.dumps([told, notes]))

    # Whether it can be used is decided with the files as they are at the run.
    gone = begin("Gone", "helper rm b.txt\n", command="make || true")
    until(lambda: whole(gone), "the copy for a task that loses a file")
    h.go(gone)
    told, notes = ended(gone), of_ready(gone)
    check("built a" in told and len(notes) == 1 and "does not fit this task" in notes[0] and "b.txt" in notes[0] and not ahead(gone),
          "a copy that does not fit the files by then goes, and the conversation says why", json.dumps([told, notes]))

    # A run that comes in the middle.
    slow.write_text(""); rest.write_text("")
    first = 'wrs [["run_check", {"command": "git log --oneline -1; ls"}]]\nwaitfor go\n'
    then = 'wrs ' + json.dumps([["run_check", {"command": "make; cat out/a out/b"}]]) + '\nwrs [["wait_for", {"run": 2, "seconds": 60}]]'
    two = h.new_task(p, first + then, title="Two", mode="accept-edits", start=True)
    held(slow)
    # A command that only reads starts at once and leaves the copy alone.
    until(lambda: any("passed" in x for x in says(h.task(two))), "the run that only reads")
    read = says(h.task(two))[-1]
    check("texts" in read and "Makefile" in read and "out" not in read.split() and not (builds / f"a{two}").exists() and of_ready(two) == [] and slow.read_text() == "waits",
          "a command that only reads needs no copy, and is not the task's first run", read)
    half = ahead(two)
    low = threads(h, "copy-ahead")
    idle_disk = [subprocess.run(["ionice", "-p", n], capture_output=True, text=True).stdout.strip() for n, _ in low]
    check(len(half) == 1 and not whole(two) and [nice for _, nice in low] == [19] and idle_disk == ["idle"],
          "the copy is made at the lowest priority for processor and disk", str([half, low, idle_disk]))
    h.go(two)
    held(rest)
    running = h.task(two)["turns"][-1]["state"] == "running" and not (pathlib.Path(h.home) / f"checks/a{two}/work/out").exists()
    now = threads(h, "copy-for-run")
    check(running and ahead(two) == half and [nice for _, nice in now] == [0], "a run that comes meanwhile waits for the rest, which is made at ordinary priority, and begins no second copy",
          str([running, ahead(two), now]))
    # The one place on this machine is free meanwhile: another task, which has its build, runs a command there.
    waits = until(lambda: next((x for x in says(h.task(two)) if "waits until this task has its copy" in x), None), "the call to come back")
    h.prompt(one, "wr run_check " + json.dumps({"command": "test -e a.txt; make; expr 6 + 1"}))
    v = h.wait(one, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
    # Had the run a place, the other's would have got it only once this turn had ended.
    still = h.task(two)["turns"][-1]["state"]
    check("7" in says(v)[-1] and "passed" in says(v)[-1] and rest.read_text() == "waits" and still == "running" and bool(waits),
          "a run that waits for its copy has no place on the machine, and its agent goes on", json.dumps([waits, still, says(v)[-1]]))
    # Both the slow copy and the run stand still here: only the run's goes on.
    rest.unlink()
    told, notes = ended(two), of_ready(two)
    check("built" not in told and "first a\\nfirst b\\n" in told and len(notes) == 2 and "waits for this task's copy" in notes[0]
          and "copied while the agent worked; this run waited" in notes[1] and slow.exists(),
          "and goes on from where the slow one was, and the conversation says both", json.dumps([told, notes]))
    slow.unlink()

    # A new ready-made build takes its place while a copy is made.
    slow.write_text("")
    three = begin("Three", command="cat out/a out/b; make")
    held(slow)
    for name in ("a.txt", "b.txt"):
        (repo / name).write_text(f"second {name[0]}\n")
    git(repo, "commit", "-q", "-am", "second")
    made("the second build")
    now = (kept / "build/out/b").read_text()
    slow.unlink()
    until(lambda: whole(three), "the copy of the build before")
    until(lambda: not list(builds.glob(f"s{p}.old*")), "the build before to go once it is copied", secs=20)
    h.go(three)
    told = ended(three)
    check(now == "second b\n" and "first a\nfirst b\n" in told and "built" not in told, "a new build in its place changes nothing of a copy that is half made", json.dumps([now, told]))

    # Nobody comes for it.
    slow.write_text("")
    idler = h.new_task(p, "waitfor go", title="Only words", mode="accept-edits", start=True)
    held(slow)
    h.go(idler); ended(idler)
    until(lambda: not ahead(idler), "the half made copy to go")
    slow.unlink()
    h.prompt(idler, "waitfor again")
    until(lambda: whole(idler), "a copy in its second turn")
    h.go(idler, "again"); h.wait(idler, lambda v: idle(v) and len(v["turns"]) == 2)
    until(lambda: not ahead(idler), "the whole copy to go")
    check(not list(builds.glob(f"a{idler}*")) and of_ready(idler) == [], "a copy goes, half or whole, with the turn that made no run", str(os.listdir(builds)))
    h.prompt(idler, "waitfor third")
    # Another task that begins after it has its copy by then: this one was passed over, and is not late.
    four = begin("Four")
    until(lambda: whole(four), "the copy of a task that began later")
    check(not ahead(idler), "a task with two turns and no run gets none ahead", str(os.listdir(builds)))
    h.go(idler, "third")

    # Stopped, and discarded, in the middle.
    slow.write_text("")
    stopped = begin("Stopped")
    held(slow)
    h.ok("POST", f"/api/tasks/{stopped}/stop")
    until(lambda: not list(builds.glob(f"a{stopped}.*")), "a stopped task's copy to go")
    h.wait(stopped, idle)
    h.ok("POST", f"/api/tasks/{stopped}/discard")
    check(not list(builds.glob(f"a{stopped}*")), "a stopped task's copy goes with it", str(os.listdir(builds)))

    # Workroom ends in the middle of a copy.
    slow.write_text("")
    five = begin("Five")
    held(slow)
    cut = ahead(five)
    h.kill()
    there = cut[0].is_dir()
    slow.unlink()
    h.start()
    until(lambda: not cut[0].exists(), "what was half made to go")
    # The cut turn goes on by itself, with a copy that is whole.
    until(lambda: whole(five), "a new copy after the restart")
    h.go(five)
    told = ended(five)
    check(there and "built big" not in told and "second a\nsecond b\n" in told and not ahead(five),
          "a restart in the middle leaves nothing that is taken for whole", json.dumps([there, told]))

    # A kept build that is not as it was made: nobody's run fails for it, and the next is made from nothing.
    (repo / "layout").write_text(LAYOUT); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a layout")
    made("the build with a folder of Cargo's")
    krate = kept / "build/out/cargo/debug/incremental/one-1abc"
    sessions = lambda: sorted(x.name for x in krate.iterdir())
    check(sessions() == ["s-101-1b-hash", "s-101-1b.lock"], "of what the compiler knows of a crate only the newest is kept", str(sessions()))

    def harmed(what, harm):
        """The kept build is harmed, and a task begins: what its run says, and how the next build was made."""
        n = len(h.entries("project.ready_made"))
        harm()
        t = begin(what)
        until(lambda: any("is damaged" in x for x in of_ready(t)), "the damage to be found")
        h.go(t)
        told, notes = ended(t), of_ready(t)
        until(lambda: [e["detail"]["state"] for e in h.entries("project.ready_made")[n:]] == ["damaged", "made"], "a new build", secs=60)
        return told, notes, said(), sessions()

    def bytes_changed():
        at = krate / "s-101-1b-hash/dep-graph.bin"
        was = at.stat()
        at.write_text(at.read_text().replace("s", "x"))
        os.utime(at, ns=(was.st_atime_ns, was.st_mtime_ns))

    def cut_cleaning():
        # As a cleaning leaves it that was cut off when it had begun with the newest one too.
        (krate / "s-101-1b-hash/query-cache.bin").unlink()

    for what, harm in (("Damaged", bytes_changed), ("Half cleaned", cut_cleaning)):
        told, notes, now, there = harmed(what, harm)
        check("passed" in told and "second a\nsecond b\n" in told and "s-101-1b-hash" in notes[0] and "is damaged" in notes[0]
              and now["from_nothing"] and there == ["s-101-1b-hash", "s-101-1b.lock"],
              f"a kept build that is not whole ({what}) breaks no run, and the next is made from nothing", json.dumps([told, notes, now, there]))
        # Another version of the project: of one, only a single build is made in place of a damaged one (flow_ready_mended.py).
        (repo / "more").write_text(what); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", what)
        made("the build of the next version")

    # Workroom ends in the middle of the cleaning of a new one: that one never takes its place.
    before = said()["commit"]
    clean.write_text("")
    (repo / "b.txt").write_text("third b\n"); git(repo, "commit", "-q", "-am", "third")
    held(clean)
    h.kill(); clean.unlink()
    check((builds / f"s{p}.new/build/out/cargo").exists() and (kept / "build/out/b").read_text() == "second b\n",
          "a build whose cleaning was cut off is not in its place", str(os.listdir(builds)))
    h.start()
    made("the build after that")
    seven = begin("Seven")
    until(lambda: whole(seven), "a copy of it")
    h.go(seven)
    told = ended(seven)
    check(before != said()["commit"] and "built" not in told and "third b" in told and sessions() == ["s-101-1b-hash", "s-101-1b.lock"],
          "and the next one is whole", json.dumps([told, said(), sessions()]))

    # Less is free than Workroom wants to keep free, so it clears up at each look, but more than a quarter of that.
    h.kill()
    h.env.update(WORKROOM_TEST_FREE_BYTES=str(3 << 30), WORKROOM_MACHINE_FREE_DISK="8")
    h.start()
    eight = begin("Eight")
    until(lambda: whole(eight), "a copy with less free than is wanted")
    time.sleep(3)  # further looks at the disk, which must leave it alone
    there = whole(eight)
    h.go(eight)
    told, notes = ended(eight), of_ready(eight)
    check(there and "built" not in told and len(notes) == 1 and "copied while the agent worked)" in notes[0],
          "a copy is made ahead and stays while more than a quarter of the wanted room is free", json.dumps([str(there), told, notes]))

    # Less than a quarter of it: the first run copies as before.
    h.kill()
    h.env.update(WORKROOM_MACHINE_FREE_DISK="16")
    h.start()
    six = begin("Six")
    until(lambda: h.task(six)["turns"], "its turn")
    until(lambda: not threads(h, "copy-decides") and not threads(h, "copy-ahead"), "it to be decided")
    none = not ahead(six)
    h.go(six)
    told, notes = ended(six), of_ready(six)
    check(none and "built" not in told and len(notes) == 1 and ", copied in " in notes[0], "with little room on the disk nothing is copied ahead, and the first run copies", json.dumps([none, told, notes]))
