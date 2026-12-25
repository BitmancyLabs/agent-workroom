"""The flow check's `ready_restart` part, in a Workroom of its own: `flow.py WORKROOM --only ready_restart` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib
from flowlib import at_gate, check, GATE, git, idle, new_repo, open_gate, says, until, Workroom


# fits: crates/workroom/src/engine/ready.rs crates/workroom/src/engine/check_fix.rs crates/workroom/src/engine/check_line.rs
# seconds: 12
def ready_restart(base, others):
    """While a restart waits, a task's first run begins no copy of the ready-made build: its agent is told at once that the
    restart holds it back. Called off, the run has its copy and goes."""
    repo, clock, memory = new_repo(base / "repo-rr"), base / "rr-clock", base / "rr-meminfo"
    clock.write_text("0")  # a look at the projects each second
    memory.write_text(f"MemTotal: {64 << 20} kB\nMemAvailable: {60 << 20} kB\n")
    rest = base / "rr-rest"  # a copy that a run waits for writes into it, and stands still while it is there
    (repo / ".gitignore").write_text("out/\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "what is built is left out")
    # Room for a copy at the run, and not for one ahead: see flow_ready_mended.py.
    h = Workroom(base / "h-rr", {"WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_TEST_MEMINFO_FILE": str(memory), "WORKROOM_TEST_SLOW_AHEAD_REST": str(rest),
                                 "WORKROOM_TEST_FREE_BYTES": str((2 << 30) + 50_000_000), "WORKROOM_MACHINE_FREE_DISK": "16"}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    builds = pathlib.Path(h.home) / "check-builds"
    said = lambda: json.loads(next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == p)["ready_said"] or "{}")
    notes = lambda t: [e["data"].get("text", "") for e in h.task(t)["events"] if e["kind"] == "note"]
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "", "quick": "true", "ready": "mkdir -p out && touch $(seq -f out/%g 200) && echo built > out/all"})
    until(lambda: said().get("state") == "made", "the build", secs=60)

    # A command that a restart waits for.
    long = h.new_task(p, "wrs " + json.dumps([["run_check", {"command": GATE}]]) + "\nwaitfor go", title="Long", mode="accept-edits", start=True)
    at_gate(h, f"a{long}")
    first = h.new_task(p, "say at work\nwaitfor go\nwrs " + json.dumps([["run_check", {"command": "cat out/all; test -e x || true"}]])
                       + "\nwrs " + json.dumps([["wait_for", {"run": 1, "seconds": 60}]]), title="First", mode="accept-edits", start=True)
    h.wait(first, lambda v: "at work" in says(v))
    rest.write_text("")
    waiting = h.ok("POST", "/api/restart", {"wait_minutes": 30})["restart"]["waiting"]
    h.go(first)
    until(lambda: any("Run 1 " in s for s in says(h.task(first))), "the agent to be told how its run stands")
    told = next(s for s in says(h.task(first)) if "Run 1 " in s)
    v = h.task(first)
    check(waiting and "Run 1 does not begin now: Workroom is about to restart" in told and "copy" not in told
          and any("Workroom is about to restart, so it does not begin now" in n for n in notes(first))
          and (v["task"]["command_waits"] or {}).get("words", "").startswith("The agent's check does not start now: Workroom is about to restart"),
          "a first run asked for while a restart waits says at once that the restart holds it back", json.dumps([told, notes(first), v["task"]["command_waits"]]))
    check(rest.read_text() == "" and not list(builds.glob(f"a{first}.ahead*")), "and no copy of the build is begun for it", str(list(builds.iterdir())))

    h.ok("POST", "/api/restart/cancel")
    until(lambda: rest.read_text() == "waits", "the copy to be begun")
    rest.unlink()
    v = h.wait(first, idle, secs=60)
    check(any("start from a copy of the project's ready-made build" in n for n in notes(first)) and any("passed" in s and "built" in s for s in says(v)),
          "called off, the run has its copy and goes by itself", json.dumps([says(v), notes(first)]))
    open_gate(h, f"a{long}")
    h.go(long)
    h.wait(long, idle, secs=60)
