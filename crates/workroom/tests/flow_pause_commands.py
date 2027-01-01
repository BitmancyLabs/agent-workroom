"""The flow check's `pause_commands` part, in a Workroom of its own: `flow.py WORKROOM --only pause_commands` runs it alone.
What the parts share is in flowlib.py, and the bench is flow_command_waits.py's."""
import json
from flowlib import check, new_repo, rested, until
from flow_command_waits import bench


# fits: crates/workroom/src/engine/project_controls.rs crates/workroom/src/engine/actions/command.rs
# seconds: 20
def pause_commands(base, others):
    """Pausing or archiving a project stops the command that an item's workflow runs in it, and names the item. It waits
    for the person then, as after Stop, also once the project goes on. A command that waits for room waits on, and one of
    another project runs on."""
    w = bench(base, others, "pc")
    h, p, step = w.h, w.p, lambda t: h.task(t)["task"]["step"]
    project = lambda name: h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-pc-{name}"))})["id"]

    def stopped(t, how):
        v = h.wait(t, lambda v: rested(v) and w.ended(t))
        check(v["task"]["step"] == "go" and v["workflow"]["waiting"] and "was stopped by a person" in v["workflow"]["why"],
              f"{how} stops the command its item's workflow runs, and the item waits for the person", json.dumps(v["workflow"]))

    runs, other = w.hold("Runs a command"), project("other")
    waits, apart = w.new("Waits for room", "hold"), w.new("In another project", "hold", project=other)
    w.stands(waits)
    w.stands(apart)
    said = h.ok("POST", f"/api/projects/{p}/pause")
    check(said["stopped"] == [runs], "the item is named, and the one that waits for room is not", json.dumps(said))
    stopped(runs, "a pause")
    until(lambda: (h.home / "commands" / f"t{apart}" / "work" / "at-gate").exists(), "the other project's command to have the place")
    check(w.running(waits).get("waits") is True and not w.ended(waits), "what waits for room in the paused project waits on", json.dumps(w.running(waits)))
    check(h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})["stopped"] == [], "and the project goes on")
    w.let_go(apart)
    w.let_go(waits)
    check(step(runs) == "go" and len(w.began(runs)) == 1, "the stopped command is not run again by that", json.dumps(w.began(runs)))

    last = w.hold("Runs when it is archived", project=other)
    said = h.ok("POST", f"/api/projects/{other}/archive")
    check(said["stopped"] == [last], "an archived project names it too", json.dumps(said))
    stopped(last, "archiving the project")
