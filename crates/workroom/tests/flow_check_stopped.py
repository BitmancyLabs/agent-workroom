"""The flow check's `check_stopped` and `check_discarded` parts, each in a Workroom of its own: `flow.py WORKROOM --only
check_stopped` runs one alone. What the parts share is in flowlib.py."""
import json
from flowlib import at_gate, check, GATE, idle, new_repo, until, Workroom
from flow_heavy_commands import bench


# fits: crates/workroom/src/engine/check.rs crates/workroom/src/engine/whole_check.rs
# seconds: 10
def check_stopped(base, others):
    """A check of a task that changes two projects, stopped after the first one's has ended and before the second one's
    begins, has not passed: the second was never looked at. Where the first one's failed, it stays failed."""
    hold = base / "check-next-hold"
    h = Workroom(base / "h-check-stopped", {"WORKROOM_TEST_CHECK_NEXT_HOLD": str(hold)}).start(); others.append(h)
    app, login = (h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"stopped-{n}")), "name": n})["id"] for n in ("app", "login"))
    h.ok("POST", f"/api/projects/{app}/together", {"projects": [login]})
    h.ok("POST", f"/api/projects/{login}/check-command", {"command": "echo never; exit 1", "when": "asked"})
    t = h.ok("POST", "/api/tasks", {"project_id": app, "title": "Both", "mode": "accept-edits", "also": [login],
                                    "prompt": "writenow a.txt one\nwritenow ../more/login/b.txt two"})["id"]
    h.ok("POST", f"/api/tasks/{t}/start"); h.wait(t, idle)
    for command, state in (("echo looked", "error"), ("echo looked; exit 3", "failed")):
        h.ok("POST", f"/api/projects/{app}/check-command", {"command": command, "when": "asked", "fix_rounds": 0})
        hold.write_text("")
        h.ok("POST", f"/api/tasks/{t}/check")
        until(lambda: hold.read_text() == "waits", "the first project's check to end")
        h.ok("POST", f"/api/tasks/{t}/check/stop")
        hold.unlink()
        c = h.wait(t, lambda v: (v["check"] or {}).get("state") not in (None, "running"))["check"]
        why = "a person stopped it" if state == "error" else "login: the check was stopped before this began"
        check(c["state"] == state and why in c["why"] and "never" not in c["output"] and "== login" in c["output"],
              f"`{command}`, and a stop before the second project: {state}", json.dumps(c)[:900])
        until(lambda: not h.task(t)["task"].get("checking"), "the check to be over")


# fits: crates/workroom/src/engine/check.rs crates/workroom/src/engine/tasks.rs
# seconds: 15
def check_discarded(base, others):
    """Discard ends the task's check that runs, and the next one has its place on the machine."""
    w = bench(base, others, "cd")
    h, p = w.h, w.p
    w.cfg.write_text("[machine]\ncommands = 1\n")
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": GATE, "fix_rounds": 0})
    t = w.written("Thrown away")
    at_gate(h)
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "echo checked"})
    other = w.written("Wanted")
    until(lambda: w.waits(other), "the other task's check to wait for room")
    h.ok("POST", f"/api/tasks/{t}/discard")
    until(lambda: w.state(other) == "passed", "the other task's check to have its place")
    c = h.task(t)["check"]
    check(c["state"] == "error" and c["why"] == "a person stopped it", "the check of a discarded task ends, and the next one has its place", json.dumps(c)[:500])
