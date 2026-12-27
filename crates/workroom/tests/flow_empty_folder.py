"""The flow check's `empty_folder` part, in a Workroom of its own: `flow.py WORKROOM --only empty_folder` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib
from flowlib import check, git, idle, new_repo, says, until, Workroom

# out/a is built from a.txt, and so on, by the files' times. Each thing built is said.
MAKE = """all: out/a out/b
out/%: %.txt
\t@mkdir -p out && echo "built $*" && cp $< $@
"""


# fits: crates/workroom/src/engine/ready.rs crates/workroom/src/engine/check.rs
# seconds: 20
def empty_folder(base, others):
    """A folder in the agent's work copy that git leaves out and that holds nothing counts as if it were not there: a run
    starts from the ready-made build, and the next one from what the last one built. A file that changed between two runs
    is built again all the same. A folder with a file in it, a link, and one that git does not leave out are the task's."""
    home, repo, clock = base / "h-empty", new_repo(base / "repo-empty"), base / "empty-clock"
    clock.write_text("0")  # a look at the projects each second
    memory = base / "empty-meminfo"
    memory.write_text(f"MemTotal: {64 << 20} kB\nMemAvailable: {60 << 20} kB\n")
    for name, text in (("Makefile", MAKE), ("a.txt", "first a\n"), ("b.txt", "first b\n"), (".gitignore", "out\ngen/\n")):
        (repo / name).write_text(text)
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "texts")
    h = Workroom(home, {"WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_TEST_MEMINFO_FILE": str(memory)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    url, builds = f"/api/projects/{p}/check-command", pathlib.Path(h.home) / "check-builds"
    h.ok("POST", url, {"command": "", "quick": "true"})  # so that the agents may run commands as a check would

    def run(t, command, before=""):
        """The agent of task `t` runs a command in the check's sandbox, after the steps `before`; what it was told."""
        n = len(h.task(t)["turns"])
        h.prompt(t, before + "wr run_check " + json.dumps({"command": command}))
        return says(h.wait(t, lambda v: idle(v) and len(v["turns"]) > n, secs=60))[-1]

    def task(title):
        t = h.new_task(p, "say here", title=title, mode="accept-edits", start=True)
        h.wait(t, idle)
        return t

    def of_ready(t):
        return [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note" and "ready-made build" in e["data"].get("text", "")]

    def goes_on(t, told):
        """After a first run that built both: nothing is built again but what changed, and never tried as it was."""
        both = "built a" in told and "built b" in told
        again = run(t, "make; echo done")
        changed = run(t, "make; cat out/a out/b", "writenow a.txt changed a\nhelper touch -d @1000000000 a.txt\n")
        check(both and "built" not in again and "done" in again, "the next run finds what the last one built", json.dumps([told, again]))
        check("built a" in changed and "built b" not in changed and "changed a\nfirst b\n" in changed,
              "a file that changed between two runs is built again, also one with an old time, and nothing else", changed)

    # Without a ready-made build.
    goes_on(plain := task("Plain"), run(plain, "make", "helper mkdir out\n"))
    seen = run(plain, "ls out", "helper ls -A out\n")
    check((builds / f"a{plain}/out/a").exists() and "a\nb" in seen, "what is built is kept beside the agent's folder", seen)
    own = [run(plain, x) for x in ("echo mine > a.txt; make; cat out/a", "make; cat out/a out/b", "make; echo done")]
    check("mine" in own[0] and "built a" in own[1] and "built b" not in own[1] and "changed a\nfirst b\n" in own[1] and "built" not in own[2],
          "what a run built from a file it changed only in its copy is built again in the next run, once", json.dumps(own))
    # The folder that has a file is the agent's own, and what a run builds in it is not kept. No file of it is lost.
    told = [run(plain, "ls out; make", before) for before in ("writenow out/mine x\n", "")]
    check(all("mine" in x and "built a" in x and "built b" in x for x in told), "a folder with a file in it is used as the agent has it, in each run", json.dumps(told))

    # The build makes a folder more, `gen`: where a task has each folder of the build, its runs use those and say nothing.
    h.ok("POST", url, {"command": "", "ready": "make; mkdir gen; echo x > gen/x"})
    until(lambda: (builds / f"s{p}/about.json").exists(), "the build", secs=60)
    for title, make in (("Empty", "helper mkdir out\n"), ("Only empty folders", "helper mkdir -p out/deep/er out/more gen/deep\n")):
        t = task(title)
        told = run(t, "make; echo done", make)
        notes = of_ready(t)
        check("built" not in told and "done" in told and len(notes) == 1 and "start from a copy" in notes[0], f"a task with such a folder starts from the ready-made build: {title}", json.dumps([told, notes]))
        changed = run(t, "make; cat out/a out/b", "writenow a.txt changed a\n")
        check("built a" in changed and "built b" not in changed and "changed a\nfirst b\n" in changed, f"and builds what it changes: {title}", changed)

    # Those that are the task's. Nothing of such a run is kept, so the next one asks for the build again: the words are
    # said at that one too, and do not call it the first.
    for title, make in (("File", "writenow out/mine x\n"), ("Link", "helper mkdir elsewhere\nhelper ln -s elsewhere out\n"),
                        ("Not left out", "writenow .gitignore nothing/\nhelper mkdir out\n")):
        t = task(title)
        told = [run(t, "make", make), run(t, "make")]
        notes = of_ready(t)
        check(all("built a" in x and "built b" in x for x in told) and len(notes) == 2
              and all("does not fit this task, so this test run does not start from it" in n and "first" not in n for n in notes),
              f"a folder that is the task's own is not replaced, and each run says what is so: {title}", json.dumps([told, notes]))
