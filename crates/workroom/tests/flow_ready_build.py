"""The flow check's `ready_build` part, in a Workroom of its own: `flow.py WORKROOM --only ready_build` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, sqlite3, time
from flowlib import check, git, idle, new_repo, says, until, Workroom

# A project of texts that are put together, with a build tool that goes by the files' times: out/a from a.txt, and so on.
# Each thing built is said, and out/places has the folder each was built in, as many tools write it into what they build.
# `current` leads to a.txt.
MAKE = """all: out/a out/b out/current
out/%: %.txt
\t@mkdir -p out && echo "built $*" && cp $< $@ && pwd >> out/places
"""


# fits: crates/workroom/src/engine/ready.rs crates/workroom/src/engine/cargos.rs crates/workroom/src/engine/check.rs crates/fence/src/bwrap.rs
# seconds: 42
def ready_build(base, others):
    """A project's ready-made build: the person's command, run on the newest commit of the base branch; a new task's
    first run of its own starts from a copy of it and builds only what the task changed. What a task does to its copy
    reaches neither the kept build nor another task; a build that was cut off or failed is never used; a file that is
    older than the build but not the one it was built from is built again; and the project's check uses none of it."""
    home, repo, clock = base / "h-ready", new_repo(base / "repo-ready"), base / "ready-clock"
    clock.write_text("0")  # a look at the projects each second
    # Much memory free, whatever else runs on this computer: a run beside a build would wait for room otherwise.
    memory = base / "ready-meminfo"
    memory.write_text(f"MemTotal: {64 << 20} kB\nMemAvailable: {60 << 20} kB\n")
    for name, text in (("Makefile", MAKE), ("a.txt", "first a\n"), ("b.txt", "first b\n"), (".gitignore", "out/\n")):
        (repo / name).write_text(text)
    (repo / "current.txt").symlink_to("a.txt")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "texts")
    h = Workroom(home, {"WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_TEST_MEMINFO_FILE": str(memory)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    url, builds = f"/api/projects/{p}/check-command", pathlib.Path(h.home) / "check-builds"
    kept = builds / f"s{p}"
    row = lambda: next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == p)
    said = lambda: json.loads(row()["ready_said"] or "{}")
    tip = lambda: git(repo, "rev-parse", "main").strip()

    def made(what, state="made"):
        until(lambda: said().get("commit") == tip() and said()["state"] == state, what, secs=60)
        until(lambda: any(e["detail"].get("commit") == tip() and e["detail"]["state"] == state for e in h.entries("project.ready_made")), what + " to stand in the record")
        return said()

    def run(t, command, before=""):
        """The agent of task `t` runs a command in the check's sandbox, after the steps `before`; what it was told."""
        n = len(h.task(t)["turns"])
        h.prompt(t, before + "wr run_check " + json.dumps({"command": command}))
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) > n, secs=60)
        return says(v)[-1]

    def task(title):
        t = h.new_task(p, "say here", title=title, mode="accept-edits", start=True)
        h.wait(t, idle)
        return t

    def rest(t):
        """The last turn of task `t` ended two hours ago: its agent is not at work."""
        with sqlite3.connect(h.home / "workroom.db", timeout=20) as c:
            c.execute("UPDATE turns SET ended_ts = ended_ts - 7200 WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?)", (t,))

    def of_ready(t):
        """What its conversation says of the ready-made build."""
        return [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note" and "ready-made build" in e["data"].get("text", "")]

    h.ok("POST", url, {"command": "", "quick": "true"})  # so that the agents may run commands as a check would

    # Without the command nothing is built and nothing is told.
    plain = task("Plain")
    told = run(plain, "make; pwd")
    check("built a" in told and "built b" in told and f"checks/a{plain}/work" in told and not kept.exists(),
          "a project with no such command notices nothing: its runs build in their own folder, from nothing", told)
    # Such a task's runs go on from each other. A file that the agent put back has its old time again, and one that it
    # changed while a run went has a time before that run's end: a tool that goes by times would take both for built.
    run(plain, "make", "writenow a.txt odd a\n")
    told = run(plain, "make; cat out/a out/b", "writenow a.txt first a\nhelper touch -r b.txt a.txt\n")
    check("built a" in told and "built b" not in told and "first a\nfirst b\n" in told, "a file the agent put back with its old time is built again, and nothing else", told)
    then = int(time.time()) + 1
    run(plain, "sleep 2; make", "writenow b.txt odd b\n")
    told = run(plain, "make; cat out/a out/b", f"writenow b.txt late b\nhelper touch -d @{then} b.txt\n")
    check("built b" in told and "built a" not in told and "first a\nlate b\n" in told, "so is one that was changed while the run before went", told)
    told = run(plain, "make; echo done")
    check("built" not in told and "done" in told, "and the next run builds nothing", told)
    # What was made while a run went, from a file written then too, is still newer than that file.
    then = int(re.search(r"^at (\d+)$", run(plain, "date +'at %s'; sleep 3"), re.M).group(1)) + 1
    told = run(plain, "test out2/stamp -nt b.txt && make; cat out/b",
               f"writenow b.txt new b\nhelper mkdir -p out2\nhelper touch -d @{then} b.txt\nhelper touch -d @{then + 1} out2/stamp\n")
    check("built b" in told and "new b" in told, "what was generated while a run went stays newer than what it was made from", told)
    bad = [h.call("POST", url, {"command": "", "ready": x})[0] for x in (3, "x" * 2001, ["make"])]
    check(bad == [400, 400, 400], "it is one command; anything else is refused", str(bad))

    early = task("Early")  # its copy of the work is older than any build
    h.ok("POST", url, {"command": "", "ready": "make"})
    first = made("the first build")
    check((kept / "build/out/a").read_text() == "first a\n" and first["bytes"] > 0 and first["from_nothing"]
          and h.entries("project.ready_build")[-1]["detail"]["command"] == "make" and h.entries("project.ready_made")[-1]["detail"]["state"] == "made",
          "Workroom builds the project by itself, and the record says so", json.dumps(first))

    # A new task's first run.
    one = task("One")
    told = run(one, "make; cat out/a out/b; sort -u out/places; pwd; git status --short", "writenow a.txt changed a\n")
    check("built a" in told and "built b" not in told and "changed a\nfirst b\n/workroom/work\n/workroom/work\n M a.txt\n" in told,
          "a new task's first run builds only what the task changed, at the place the build was made at, and git works there", told)
    notes = of_ready(one)
    check(len(notes) == 1 and "start from a copy" in notes[0], "its conversation says so, once", json.dumps(notes))
    told = run(one, "make; echo mine > out/b; echo done")
    check("built" not in told and "done" in told, "its next run builds nothing: a file it changed before is not new again", told)
    told = run(one, "cat out/b; make; cat out/a", "writenow a.txt first a\n")
    check("mine\n" in told and "built a" in told and told.count("first a") == 1, "a file changed back is built again", told)

    # An agent that builds in its own work copy, and then puts back what it had changed: what is there was made from
    # the content between, so the file may not get the time it had in the ready-made build.
    own = task("Own")
    time.sleep(2)  # a stand-in does all three within the first second of its turn, which counts as before it
    told = run(own, "make; cat out/a out/b", "writenow a.txt odd a\nhelper make\nwritenow a.txt first a\n")
    check("built a" in told and "built b" not in told and "first a\nfirst b\n" in told and "odd" not in told,
          "a file the agent put back after a build of its own is built again", told)

    # A link the agent has lead elsewhere: the file behind it is as old as the build, and no time says so.
    link = task("Link")
    told = run(link, "make; cat out/current", "helper ln -sf b.txt current.txt\n")
    check("built current" in told and told.count("first b") == 1, "a link that leads elsewhere is not taken for what was built", told)

    # What one task did to its copy stays in it.
    two = task("Two")
    told = run(two, "make; cat out/b")
    check((kept / "build/out/b").read_text() == "first b\n" and "first b" in told and "mine" not in told and "built" not in told,
          "what a task writes in its copy reaches neither the kept build nor another task's copy", told)

    # The base branch moves on: the next one is made, from the one before.
    rest(early)
    # The person has another branch open meanwhile, whose rules do not leave `out` out: those of the commit count.
    git(repo, "checkout", "-q", "-b", "other"); git(repo, "rm", "-q", ".gitignore"); git(repo, "commit", "-q", "-m", "no rules")
    side = base / "ready-side"
    git(repo, "worktree", "add", "-q", str(side), "main")
    (side / "b.txt").write_text("second b\n"); git(side, "commit", "-q", "-am", "b")
    second = made("the second build")
    git(repo, "worktree", "remove", "--force", str(side)); git(repo, "checkout", "-q", "main")
    check((kept / "build/out/b").read_text() == "second b\n" and not second["from_nothing"] and not (builds / f"s{p}.new").exists()
          and (kept / "build/out/places").read_text().count("\n") == 4,
          "when the base branch moves the build is made again, and only what changed is built", json.dumps(second))
    # A task from before: its b.txt is not the one the build has, and is older than the build. Going by the times it was
    # copied with, the tool would take the build's b for its own.
    told = run(early, "make; cat out/a out/b")
    check("built b" in told and "built a" not in told and "first a\nfirst b\n" in told,
          "a file that differs from the build's is built again, also when it is older than the build", told)

    # The base branch gets a new file while agents are at work that have run no test yet: a build made from that one is of
    # no use to them, since nothing says what was made of a file that the task does not have. So they get the one before.
    before = [task("Before one"), task("Before two")]
    (repo / "note.md").write_text("a note\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a note")
    noted = made("the build with one more file")
    given = [(builds / f"a{t}/out/b").is_file() and (builds / f"a{t}.files").is_file() for t in before]
    told = [run(t, "make; cat out/b") for t in before]
    notes = [of_ready(t) for t in before]
    check(given == [True, True] and not noted["from_nothing"] and not (builds / f"s{p}.old").exists()
          and all("built" not in x and "second b" in x for x in told) and all(len(n) == 1 and "got a copy" in n[0] for n in notes),
          "tasks at work get the build before the next one takes its place, when that is of no use to them", json.dumps([given, noted, told, notes]))
    told = run(before[0], "make; cat out/a out/b", "writenow a.txt before a\n")
    check("built a" in told and "built b" not in told and "before a\nsecond b\n" in told, "what such a task changes is built again, and nothing else", told)
    # A task that can use the next one as well gets none before its first run.
    fits = task("Fits")
    (repo / "note.md").write_text("another note\n"); git(repo, "commit", "-q", "-am", "the note")
    made("the build with another note")
    check(not (builds / f"a{fits}").exists() and "built" not in run(fits, "make") and "start from a copy" in of_ready(fits)[0], "a task that the next build fits takes that one", str(of_ready(fits)))
    # Nor does one whose agent rests. It is told why it builds everything.
    late = task("Late"); rest(late)
    (repo / "later.md").write_text("another\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "another note")
    made("the build after another note")
    told, notes = run(late, "make"), of_ready(late)
    check("built a" in told and "built b" in told and len(notes) == 1 and "does not fit this task" in notes[0] and "later.md was there and is not in this task" in notes[0],
          "a task that has not all the build was made from builds everything itself, and its conversation says why", json.dumps([told, notes]))

    # The project's check is given none of it.
    h.ok("POST", url, {"command": "test -e out && echo found a build || echo built from the commit"})
    v = h.prompt(two, "writenow c.txt c") and h.wait(two, lambda v: idle(v) and v["check"] and v["check"]["state"] == "passed", secs=60)
    check("built from the commit" in v["check"]["output"], "the project's check starts from its own files and never from the ready-made build", v["check"]["output"])
    h.ok("POST", url, {"command": ""})

    # One that fails, and one that Workroom's end cuts off half way, are never used: the one before stays.
    # (The command first: a look at the projects may come between the two.)
    h.ok("POST", url, {"command": "", "ready": "make; test ! -e stop || . ./stop"})
    (repo / "a.txt").write_text("third a\n"); (repo / "stop").write_text("exit 3\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a, and a stop")
    failed = made("the failed build", "failed")
    check(failed["why"].startswith("it ended with 3") and "built a" in failed["output"] and (kept / "build/out/a").read_text() == "first a\n" and not (builds / f"s{p}.new").exists(),
          "a build that fails says why, and the one before stays", json.dumps(failed))
    (repo / "stop").write_text("sleep 300\n"); git(repo, "commit", "-q", "-am", "a longer stop")
    half = pathlib.Path(h.home) / "checks" / f"ready-{p}" / "work/out/a"
    until(lambda: half.exists() and half.read_text() == "third a\n", "the next build to be half made", secs=60)
    three = task("Three")
    told = run(three, "make; cat out/a")
    check("third a" in told and "built a" in told and "built b" not in told, "a task that starts meanwhile gets the whole one before", told)
    h.kill()
    git(repo, "rm", "-q", "stop"); git(repo, "commit", "-q", "-m", "no stop")
    check((kept / "build/out/a").read_text() == "first a\n", "a build that was cut off is not put in its place")
    # Little room on the disk: a task starts with none, and says so.
    h.env["WORKROOM_TEST_FREE_BYTES"] = str(1 << 20)
    h.start()
    full = made("the build with no room", "failed")
    check("too little room" in full["why"] and kept.exists(), "with too little room on the disk none is made, and it says so", json.dumps(full))
    four = task("Four")
    told = run(four, "make")
    notes = of_ready(four)
    check("built a" in told and "built b" in told and len(notes) == 1 and "too little room" in notes[0], "a task then builds everything itself, and is told why", json.dumps([told, notes]))
    del h.env["WORKROOM_TEST_FREE_BYTES"]
    h.kill(); h.start()
    # Tried for this commit already: the next commit is built.
    (repo / "b.txt").write_text("last b\n"); (repo / "current.txt").unlink(); (repo / "current.txt").symlink_to("b.txt")
    git(repo, "commit", "-q", "-am", "last b")
    last = made("the build after the restart")
    built = {name: (kept / "build/out" / name).read_text() for name in ("a", "b", "current")}
    check(built == {"a": "third a\n", "b": "last b\n", "current": "last b\n"} and last["from_nothing"],
          "after a restart the next one is made whole, and from nothing where a link of the project leads elsewhere now", json.dumps([built, last]))

    # A file that a build saw and that is gone has no time that says so. The command keeps a list of the texts, made once,
    # and not before the new text is there: a look at the projects may come between the command and the commit.
    h.ok("POST", url, {"command": "", "ready": "make; test -e out/list || test ! -e more.txt || ls *.txt > out/list"})
    (repo / "more.txt").write_text("more\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "more")
    made("the build with one more")
    more = "more.txt" in (kept / "build/out/list").read_text()
    five, rules = task("Five"), task("Rules")
    run(five, "test -e a.txt && echo nothing built")  # so that this is not its first run
    told = run(five, "make; cat out/list || echo none", "helper rm more.txt\n")
    git(repo, "rm", "-q", "more.txt"); git(repo, "commit", "-q", "-m", "no more")
    after = made("the build with one less")
    check(more and "none" in told and "built b" in told and after["from_nothing"] and not (kept / "build/out/list").exists(),
          "nothing that was built is used once a file it was built with is gone, in a task and on the base branch", json.dumps([more, told, after]))

    # What is kept is by the ignore rules of its commit. A task with others has it nowhere among its own files.
    told = run(rules, "ls out || echo none; make", "writenow .gitignore nothing/\n")
    check("none" in told and "built a" in told and "built b" in told, "a task whose ignore rules do not leave the build out gets none of it", told)

    # What Cargo built is used all the same, and nothing beside it. Here is a folder laid out as Cargo's: that the real one
    # builds what it has to is checked in engine/ready_cargo_tests.rs.
    cargos = "out/cargo/debug/deps/one-0123456789abcdef"
    h.ok("POST", url, {"command": "", "ready": f"make; cd out; mkdir -p cargo/debug/build cargo/debug/deps cargo/debug/.fingerprint; echo '{{}}' > cargo/.rustc_info.json; echo by cargo > ../{cargos}; echo 'x: /elsewhere/one.rs' > ../{cargos}.d"})
    until(lambda: (kept / "build" / cargos).exists(), "the build with a folder of Cargo's", secs=60)
    six = task("Six")
    told, notes = run(six, f"cat {cargos}; make", "helper rm note.md\n"), of_ready(six)
    check("by cargo" in told and "built a" in told and "built b" in told and len(notes) == 1 and "Only what Cargo built in it is used: note.md was there and is not in this task." in notes[0],
          "where a file is gone what Cargo built is used, nothing else is, and the conversation says so", json.dumps([told, notes]))

    # What goes, and when.
    own = [builds / f"a{one}", builds / f"a{one}.files"]
    there = all(x.exists() for x in own)
    h.ok("POST", f"/api/tasks/{one}/discard")
    until(lambda: not any(x.exists() for x in own), "the task's copy to go")
    check(there, "a task's copy goes with the task")
    h.ok("POST", url, {"command": "", "ready": ""})
    copies = pathlib.Path(h.home) / "check-copies"
    until(lambda: not kept.exists() and not list(copies.glob(f"b{p}*")), "the kept build to go", secs=20)
    check(row()["ready_said"] == "" and (builds / f"a{two}").exists(), "with the command taken away the kept build goes, and the tasks keep their own", str(sorted(os.listdir(builds))))
    # Also of a project whose build never worked, which has no kept one.
    never = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-never"))})["id"]
    of = f"/api/projects/{never}/check-command"
    h.ok("POST", of, {"command": "", "quick": "true", "ready": "sh -c 'exit 3'; mkdir out"})
    until(lambda: list(copies.glob(f"b{never}*")), "the files of its commit")
    ended = lambda: json.loads(next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == never)["ready_said"] or "{}")
    until(lambda: ended().get("state") == "failed", "its build to fail")
    why = ended()["why"]
    check("exit 3" in why and "ended with 3" in why and "|| true" in why and "before" not in why, "each part of the command counts, not only its last", why)
    h.ok("POST", of, {"command": "", "ready": ""})
    until(lambda: not list(copies.glob(f"b{never}*")), "the files of its commit to go", secs=20)
    check(not list(builds.glob(f"s{never}*")), "nothing is left of a project whose build never worked", str(sorted(os.listdir(builds))))
