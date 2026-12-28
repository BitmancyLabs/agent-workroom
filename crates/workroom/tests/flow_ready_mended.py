"""The flow check's `ready_mended` part, in a Workroom of its own: `flow.py WORKROOM --only ready_mended` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, time
from flow_ready_ahead import threads
from flowlib import answer_all, at_gate, check, GATE, git, idle, new_repo, open_gate, says, until, Workroom

# As in flow_ready_ahead.py: `out/big*` make the build 15 MB large, so it is copied in several pieces of 4 MB.
MAKE = """all: out/a out/b out/big1 out/big2 out/big3
out/big%:
\t@mkdir -p out && echo "built big$*" && head -c 5000000 /dev/zero > $@
out/%: %.txt
\t@mkdir -p out && echo "built $*" && cp $< $@
"""


# fits: crates/workroom/src/engine/ahead.rs crates/workroom/src/engine/ready.rs crates/workroom/src/engine/check_fix.rs
# seconds: 30
def ready_mended(base, others):
    """The edges of a task's copy of the ready-made build: an empty folder in its way, a first run that keeps nothing, a run
    that outlasts its turn, one with no sandbox, two first runs with room for one copy, and a kept build that is damaged,
    whose next one fails at first and is damaged as well."""
    home, repo, clock = base / "h-mended", new_repo(base / "repo-mended"), base / "mended-clock"
    clock.write_text("0")  # a look at the projects each second
    memory = base / "mended-meminfo"
    memory.write_text(f"MemTotal: {64 << 20} kB\nMemAvailable: {60 << 20} kB\n")
    slow, rest = base / "mended-slow", base / "mended-rest"  # see flow_ready_ahead.py
    outside = base / "mended-outside"  # while `stop` is in it, the build command fails
    outside.mkdir()
    for name, text in (("Makefile", MAKE), ("a.txt", "first a\n"), ("b.txt", "first b\n"), (".gitignore", "out/\n")):
        (repo / name).write_text(text)
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "texts")
    h = Workroom(home, {"WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_TEST_MEMINFO_FILE": str(memory),
                        "WORKROOM_TEST_SLOW_AHEAD": str(slow), "WORKROOM_TEST_SLOW_AHEAD_REST": str(rest),
                        "WORKROOM_TEST_READY_AGAIN_SECS": "2", "WORKROOM_AGENT_EXTRA_RO": f"{outside}=/opt/outside"}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    builds = pathlib.Path(h.home) / "check-builds"
    kept = builds / f"s{p}"
    said = lambda: json.loads(next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == p)["ready_said"] or "{}")
    whole = lambda t: [x for x in builds.glob(f"a{t}.ahead*") if x.is_dir() and x.with_name(x.name + ".files").is_file()]
    held = lambda file: until(lambda: file.exists() and file.read_text() == "waits", "the copying to stand still")

    def made(what):
        tip = git(repo, "rev-parse", "main").strip()
        until(lambda: said().get("commit") == tip and said()["state"] == "made", what, secs=60)
        until(lambda: any(e["detail"].get("commit") == tip and e["detail"]["state"] == "made" for e in h.entries("project.ready_made")), what + " to stand in the record")

    run = lambda command: "wr run_check " + json.dumps({"command": command})
    begin = lambda title, prompt: h.new_task(p, prompt, title=title, mode="accept-edits", start=True)

    def ended(t, turns=1):
        return says(h.wait(t, lambda v: idle(v) and len(v["turns"]) == turns, secs=60))[-1]

    def of_ready(t):
        return [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note" and "ready-made build" in e["data"].get("text", "")]

    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "", "quick": "true", "ready": "make; test ! -e /opt/outside/stop"})
    made("the first build")

    # An empty folder of the build's name, and a run that comes while the copy is half made.
    slow.write_text("")
    empty = begin("Empty", "waitfor go\nhelper mkdir out\n" + run("make; cat out/a out/b"))
    held(slow)
    h.go(empty)
    told, notes = ended(empty), of_ready(empty)
    slow.unlink()
    check("built" not in told and "first a\nfirst b\n" in told and "copied while the agent worked" in notes[-1],
          "an empty folder in the agent's copy does not keep a run from waiting for the rest of its copy", json.dumps([told, notes]))

    # A first run that keeps nothing leaves its folder empty.
    nothing = begin("Nothing", run("rm -rf out; expr 1 + 1"))
    ended(nothing)
    empty_one = (builds / f"a{nothing}").is_dir() and not list((builds / f"a{nothing}").iterdir())
    h.prompt(nothing, "waitfor go")
    until(lambda: whole(nothing), "a copy ahead in the next turn")
    h.go(nothing); ended(nothing, 2)
    check(empty_one, "after a first run that kept nothing the next turn gets its copy ahead", str(os.listdir(builds)))
    unfit = begin("Unfit", "helper rm b.txt\n" + run("expr 1 + 1"))
    ended(unfit)
    before = of_ready(unfit)
    h.prompt(unfit, run("ls"))
    told = ended(unfit, 2)
    check(len(before) == 1 and "does not fit" in before[0] and "a.txt" in told and of_ready(unfit) == before,
          "a command that only reads does not say again that the build does not fit", json.dumps([told, before, of_ready(unfit)]))

    # A run that outlasts its turn has the task's build in its sandbox: the next turn begins no copy.
    decided = lambda: until(lambda: not threads(h, "copy-decides") and not threads(h, "copy-ahead"), "it to be decided")
    longer = begin("Longer", run("make") + "\nwrs " + json.dumps([["run_check", {"command": GATE}]]) + "\nwaitfor go")
    at_gate(h, f"a{longer}")
    away = not list((builds / f"a{longer}").iterdir())
    h.go(longer); ended(longer)
    slow.write_text("")
    h.prompt(longer, "waitfor go")
    h.wait(longer, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "running")
    decided()
    none = not list(builds.glob(f"a{longer}.ahead*")) and slow.read_text() == ""
    slow.unlink()
    open_gate(h, f"a{longer}")
    until(lambda: (builds / f"a{longer}/out/a").exists(), "its build to be back")
    h.go(longer); ended(longer, 2)
    check(away and none, "while a run of the turn before goes, the next turn gets no copy of the build ahead", str([away, none, os.listdir(builds)]))

    # With no sandbox the build is of no use: no copy is begun, ahead or for the run.
    h.kill()
    h.env.update(WORKROOM_SANDBOX_OFF="always", WORKROOM_AGENT_SANDBOX="off")
    h.start()
    slow.write_text(""); rest.write_text("")
    bare = begin("Bare", "waitfor go\n" + run("make"))
    until(lambda: h.task(bare)["turns"], "its turn")
    decided()
    ahead = slow.read_text()
    h.go(bare)
    told = says(answer_all(h, bare))[-1]
    check("built a" in told and "built big1" in told and [ahead, slow.read_text(), rest.read_text()] == ["", "", ""] and of_ready(bare) == [],
          "a run with no sandbox gets no copy, ahead or when it begins", json.dumps([told, ahead, slow.read_text(), rest.read_text(), of_ready(bare)]))
    slow.unlink(); rest.unlink()

    # Room for one copy beside the 2 GB that stay free, and none is made ahead.
    h.kill()
    for name in ("WORKROOM_SANDBOX_OFF", "WORKROOM_AGENT_SANDBOX"):
        h.env.pop(name)
    h.env.update(WORKROOM_TEST_FREE_BYTES=str((2 << 30) + 20_000_000), WORKROOM_MACHINE_FREE_DISK="16")
    h.start()
    rest.write_text("")
    first = begin("First", run("make; echo done"))
    held(rest)
    second = begin("Second", run("make; echo done"))
    told, notes = ended(second), of_ready(second)
    check("built a" in told and "done" in told and len(notes) == 1 and "could not be copied (the disk has too little room for it)" in notes[0],
          "of two first runs with room for one copy the second makes none, and says the real reason", json.dumps([told, notes]))
    rest.unlink()
    told = ended(first)
    check("built" not in told and "done" in told, "and the first has its copy", told)
    h.kill()
    for name in ("WORKROOM_TEST_FREE_BYTES", "WORKROOM_MACHINE_FREE_DISK"):
        h.env.pop(name)
    h.start()

    # A kept build that is damaged, and then the one that was made in its place.
    entries = lambda: [e["detail"]["state"] for e in h.entries("project.ready_made")]

    def harmed(title):
        (kept / "build/out/b").write_text("other b\n")
        t = begin(title, "waitfor go\n" + run("make; cat out/b"))
        until(lambda: any("is damaged" in x for x in of_ready(t)), "the damage to be found")
        h.go(t)
        return ended(t), of_ready(t)[0]

    n = len(entries())
    (outside / "stop").write_text("")  # the one in its place fails, for a reason that is not the project's
    told, note = harmed("Damaged")
    until(lambda: entries()[n:n + 3] == ["damaged", "failed", "failed"], "the one in its place to fail twice", secs=60)
    until(lambda: said().get("again_in", 0) >= 4, "the second pause to be longer than the first")
    (outside / "stop").unlink()
    until(lambda: said()["state"] == "made" and entries()[-1] == "made", "one in its place, in the record too", secs=60)
    tries = entries()[n:]
    check(tries[0] == "damaged" and set(tries[1:-1]) == {"failed"} and tries[-1] == "made" and "first b" in told and "makes a new one" in note,
          "a damaged build is made again once, and one that merely failed meanwhile does not count", json.dumps([tries, told, note]))
    told, note = harmed("Damaged again")
    time.sleep(4)  # several looks, none of which may make a third
    now = said()
    check(entries()[n:] == tries + ["damaged"] and "first b" in told and "makes no third" in note
          and now["state"] == "failed" and "no third" in now["why"] and "out/b is not as it was" in now["why"],
          "when that one is damaged too there is no third, and the conversation and the settings say why", json.dumps([entries()[n:], told, note, now]))
    (repo / "a.txt").write_text("second a\n"); git(repo, "commit", "-q", "-am", "second")
    made("the build of the next version")
    check(said()["from_nothing"], "the next version of the project gets one, from nothing", json.dumps(said()))
