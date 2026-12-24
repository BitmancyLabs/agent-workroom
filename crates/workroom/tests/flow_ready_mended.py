"""The flow check's `ready_mended` part, in a Workroom of its own: `flow.py WORKROOM --only ready_mended` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, time
from flowlib import check, git, idle, new_repo, says, until, Workroom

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
    """The edges of a task's copy of the ready-made build: an empty folder in its way, a first run that keeps nothing, two
    first runs with room for one copy, and a kept build that is damaged a second time."""
    home, repo, clock = base / "h-mended", new_repo(base / "repo-mended"), base / "mended-clock"
    clock.write_text("0")  # a look at the projects each second
    memory = base / "mended-meminfo"
    memory.write_text(f"MemTotal: {64 << 20} kB\nMemAvailable: {60 << 20} kB\n")
    slow, rest = base / "mended-slow", base / "mended-rest"  # see flow_ready_ahead.py
    for name, text in (("Makefile", MAKE), ("a.txt", "first a\n"), ("b.txt", "first b\n"), (".gitignore", "out/\n")):
        (repo / name).write_text(text)
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "texts")
    h = Workroom(home, {"WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_TEST_MEMINFO_FILE": str(memory),
                        "WORKROOM_TEST_SLOW_AHEAD": str(slow), "WORKROOM_TEST_SLOW_AHEAD_REST": str(rest)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    builds = pathlib.Path(h.home) / "check-builds"
    kept = builds / f"s{p}"
    said = lambda: json.loads(next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == p)["ready_said"] or "{}")
    whole = lambda t: [x for x in builds.glob(f"a{t}.ahead*") if x.is_dir() and x.with_name(x.name + ".files").is_file()]
    held = lambda file: until(lambda: file.exists() and file.read_text() == "waits", "the copying to stand still")

    def made(what):
        tip = git(repo, "rev-parse", "main").strip()
        until(lambda: said().get("commit") == tip and said()["state"] == "made", what, secs=60)

    run = lambda command: "wr run_check " + json.dumps({"command": command})
    begin = lambda title, prompt: h.new_task(p, prompt, title=title, mode="accept-edits", start=True)

    def ended(t, turns=1):
        return says(h.wait(t, lambda v: idle(v) and len(v["turns"]) == turns, secs=60))[-1]

    def of_ready(t):
        return [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note" and "ready-made build" in e["data"].get("text", "")]

    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "", "quick": "true", "ready": "make"})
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

    # Room for one copy beside the 2 GB that stay free, and none is made ahead.
    h.kill()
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
    told, note = harmed("Damaged")
    until(lambda: entries()[n:] == ["damaged", "made"], "one in its place", secs=60)
    check("first b" in told and "makes a new one" in note and said()["state"] == "made", "a damaged build is made again once", json.dumps([told, note]))
    told, note = harmed("Damaged again")
    time.sleep(4)  # several looks, none of which may make a third
    now = said()
    check(entries()[n:] == ["damaged", "made", "damaged"] and "first b" in told and "makes no third" in note
          and now["state"] == "failed" and "no third" in now["why"] and "out/b is not as it was" in now["why"],
          "when that one is damaged too there is no third, and the conversation and the settings say why", json.dumps([entries()[n:], told, note, now]))
    (repo / "a.txt").write_text("second a\n"); git(repo, "commit", "-q", "-am", "second")
    made("the build of the next version")
    check(said()["from_nothing"], "the next version of the project gets one, from nothing", json.dumps(said()))
