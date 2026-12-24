"""The flow check's `disk_room` part, in a Workroom of its own: `flow.py WORKROOM --only disk_room` runs it alone.
What the parts share is in flowlib.py. What is never touched, folder by folder and use by use, is in the unit tests of
`engine/disk_room.rs`: this part shows it on tasks that really built something."""
import json, pathlib, signal, sqlite3, time
from flowlib import answer_all, check, git, idle, new_repo, says, until, Workroom

MB, GB = 1 << 20, 1 << 30


def cargo(at, mb):
    """A shell command that leaves in the folder `at` what cargo leaves in one, so many megabytes of it."""
    return (f"mkdir -p {at}/.fingerprint/app-1 {at}/deps && echo x > {at}/.fingerprint/app-1/dep && echo x > {at}/.cargo-lock "
            f"&& echo x > {at}/app && echo x > {at}/app.d && head -c {mb * MB} /dev/urandom > {at}/deps/lib")


# fits: crates/workroom/src/engine/disk_room.rs crates/workroom/src/engine/disk_room/*
# seconds: 35
def disk_room(base, others):
    """While the disk is short of room Workroom removes what it kept from the test runs of the task that has been still the
    longest, and no more than is missing; the next run there builds it again and passes. A finished task's copy that stays
    for a note in it keeps the note, and its build files are moved out for a day. When there is still too little room a new task says which
    tasks of its organization hold the most, and a press removes the build files there and nothing else."""
    home, repo, clock = base / "h-disk-room", new_repo(base / "repo-disk-room"), base / "disk-room-clock"
    clock.write_text("0")  # a look at the disk each second
    (repo / ".gitignore").write_text("target/\nout/\n.notes/\n.env\n"); (repo / "Cargo.toml").write_text("[package]\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a project that is built")
    h = Workroom(home, {"WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_MACHINE_FREE_DISK": "1",
                        "WORKROOM_TEST_FREE_BYTES": str(100 * GB)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "true", "when": "asked"})
    builds = home / "check-builds"
    BUILD = "test -f out/lib && echo was there || { mkdir -p out && head -c 4194304 /dev/urandom > out/lib && echo built anew; }"

    def again(free):
        """Workroom starts again, with so much free on the disk."""
        h.kill(signal.SIGTERM); h.env["WORKROOM_TEST_FREE_BYTES"] = str(free); h.start()

    def turn(t, text):
        n = len(h.task(t)["turns"])
        h.prompt(t, text); answer_all(h, t)
        return h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)

    def run(t):
        return str(says(turn(t, "wr run_check " + json.dumps({"command": BUILD}))))

    def notes(t, key="builds_cleared"):
        return [e["data"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get(key) is not None]

    def tree(folder):
        return sorted(str(f.relative_to(folder)) for f in folder.rglob("*") if f.is_file() and ".git" not in f.parts)

    made = lambda title: h.new_task(p, "writenow own.txt mine", title=title, mode="accept-edits", start=True)
    still, newer, done, works = (made(x) for x in ("Still for long", "Newer", "Done with", "At work"))
    wt = {t: pathlib.Path(h.wait(t, lambda v: idle(v) and v["turns"])["task"]["worktree"]) for t in (still, newer, done, works)}

    # A finished task whose agent left a folder of notes that git leaves out, beside a build.
    turn(done, "bash mkdir -p .notes && echo seen > .notes/what.md && " + cargo("target/debug", 5))
    status, _ = h.finish(done)
    until(lambda: notes(done, "set_aside"), "the build files of the finished task to go")
    check(status == 200 and (wt[done] / ".notes/what.md").read_text() == "seen\n" and (wt[done] / "own.txt").is_file() and not (wt[done] / "target/debug").exists(),
          "the copy of a finished task that stays for a note keeps the note and loses its build", str(tree(wt[done])))
    moved = notes(done, "set_aside")[-1]
    said, aside = moved["text"], home / "set-aside" / f"t{done}"
    check(str(wt[done]) in said and "5 MB" in said and "only the build files" in said and "kept for one day" in said,
          "the task says where the copy is, what was moved out of it and for how long", said)
    # A task that ends later loses what was moved out before; what is moved out of a finished one stays its day.
    again(100 * GB); time.sleep(3)
    check(any(f.is_file() for f in aside.rglob("*")), "looked at again, what was moved out is still kept", str(tree(aside)))
    for x in moved["set_aside"]:
        h.ok("POST", f"/api/tasks/{done}/put-back", {"id": x["id"]})
    again(100 * GB); time.sleep(3)
    check((wt[done] / "target/debug").is_dir() and len(notes(done, "set_aside")) == 1, "put back by the person, it is where it was, and stays there")

    first = [run(t) for t in (still, newer, works)]
    check(all("built anew" in s for s in first) and all((builds / f"a{t}").is_dir() for t in (still, newer, works)), "each task's test runs keep what they built", str(first)[:300])
    h.prompt(works, "sleepfirst 60\nsay done")
    h.wait(works, lambda v: v["task"]["state"] == "working")
    h.kill(signal.SIGTERM)
    con = sqlite3.connect(home / "workroom.db", timeout=20)
    for t, hours in ((still, 50), (newer, 20), (works, 90)):
        con.execute("UPDATE turns SET ended_ts = ?1, started_ts = ?1 WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?2)", (int(time.time()) - hours * 3600, t))
        con.execute("UPDATE tasks SET created_ts = 1 WHERE id = ?", (t,))
    con.commit(); con.close()
    # What a run of the task at work would have left if Workroom had ended in its middle.
    cut = home / f"checks/a{works}/work/target"
    cut.mkdir(parents=True); (cut / "lib").write_bytes(b"x" * MB)
    before = {t: tree(wt[t]) for t in (still, newer, works)}
    again(1 * GB - 3 * MB)
    until(lambda: notes(still), "room to be made")
    time.sleep(3)  # further looks, but none for room: the made-up figure of what is free does not grow
    why = [r["detail"] for r in h.entries("builds.cleared") if r["detail"]["why"] == "cut"]
    check(not cut.exists() and [w["runs"] for w in why] == [[f"checks/a{works}"]] and why[0]["bytes"] >= MB,
          "what a cut-off run left goes at the start, also of a task at work", str(why))
    check(not (builds / f"a{still}").exists() and (builds / f"a{newer}/out/lib").is_file() and (builds / f"a{works}").is_dir(),
          "with the disk short of room, what the stillest task kept goes, and no more than is missing", str(list(builds.iterdir())))
    told = notes(still)
    check(told[0]["text"].startswith("The disk was getting full, so Workroom removed what it had kept from this task's earlier test runs (4 MB). The next run builds it again")
          and not notes(newer) and not notes(works), "its conversation says so in one line, and no other's", str(told))
    rec = h.entries("builds.cleared", task=still)
    check(rec and rec[-1]["actor"] == "workroom" and rec[-1]["detail"]["why"] == "short" and rec[-1]["detail"]["bytes"] >= 4 * MB, "and so does the record", str(rec))
    check({t: tree(wt[t]) for t in before} == before, "no task's own copy lost a file", str(before))
    v = run(still)
    check("built anew" in v and "was there" not in v.rsplit("built anew", 1)[1], "the next run builds it again and passes", v[-400:])

    # Far too little room, and what fills the disk is in a task's own copy: that is the person's to say.
    turn(newer, "writenow later.txt later\nbash echo KEY=1 > .env && " + cargo("target/debug", 12))
    h.env["WORKROOM_TEST_MINUTE_SECS"] = "1"
    again(100 * MB)
    until(lambda: not (builds / f"a{still}").exists(), "what may go by itself to go")
    def told_of_room():
        t = h.new_task(p, "say ready", title="New", start=True)
        h.wait(t, idle)
        return notes(t, "disk_short")
    short = until(told_of_room, "a new task to say that the disk is short", 60, 2)
    check("100 MB are free, and Workroom tries to keep 1 GB free" in short[0]["text"] and [(x["task"], x["title"]) for x in short[0]["disk_short"]] == [(newer, "Newer")]
          and (wt[newer] / "target/debug/deps/lib").is_file(), "a new task says how much is free and who holds the most, and nothing of it went by itself", str(short))
    mine = [f for f in tree(wt[newer]) if not f.startswith("target/debug/")]
    r = h.ok("POST", f"/api/tasks/{newer}/clear-builds")
    check(r["bytes"] >= 12 * MB and not (wt[newer] / "target/debug").exists() and tree(wt[newer]) == mine and ".env" in mine and "later.txt" in mine,
          "pressed, the build files there go, and all else stays", f"{r} {tree(wt[newer])}")
    # A project that goes to another organization takes its tasks along: they are named there, and no longer here.
    moved = new_repo(base / "repo-disk-moved")
    (moved / ".gitignore").write_text("target/\n"); (moved / "Cargo.toml").write_text("[package]\n")
    git(moved, "add", "-A"); git(moved, "commit", "-q", "-m", "another that is built")
    m = h.ok("POST", "/api/projects", {"path": str(moved)})["id"]
    big = h.new_task(m, "say ready", title="Of the lab", mode="accept-edits", start=True); h.wait(big, idle)
    turn(big, "bash " + cargo("target/debug", 12))
    h.ok("POST", "/api/orgs", {"name": "Lab"}); h.ok("POST", f"/api/projects/{m}/settings", {"key": "org", "value": "lab"})
    again(100 * MB)
    def named(project):
        t = h.new_task(project, "say ready", title="New", start=True)
        h.wait(t, idle)
        return notes(t, "disk_short")
    there = until(lambda: named(m), "a new task of the moved project to say that the disk is short", 60, 2)
    here = until(lambda: named(p), "a new task of the project that stayed to say so", 60, 2)
    check([x["task"] for x in there[0]["disk_short"]] == [big] and here[0]["disk_short"] == [] and "Of the lab" not in str(here) and "another organization on this computer do" in here[0]["text"],
          "a task whose project went to another organization is named there, and not where it was made", f"{there} {here}")
    who = h.entries("builds.cleared", task=newer)
    check(who[-1]["actor"] == "person" and "You removed this task's build files (" in notes(newer)[-1]["text"], "the record and the conversation say who did it", str(who[-1:]))
    check(h.ok("POST", f"/api/tasks/{newer}/clear-builds")["bytes"] == 0 and h.call("POST", "/api/tasks/9999/clear-builds")[0] == 404, "pressed again, there is nothing left")
