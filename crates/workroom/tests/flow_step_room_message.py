"""The flow check's `step_room_message` part, in a Workroom of its own: `flow.py WORKROOM --only step_room_message` runs it
alone. What the parts share is in flowlib.py."""
import json
from flowlib import check, new_repo, rested, step_yaml, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/actions/room.rs crates/workroom/src/engine/actions/outcomes.rs
# seconds: 10
def step_room_message(base, others):
    """`max_items` and a person's message: the move the message sets off at once is by the person's hand and goes into a
    full step; what the workflow does after it (the next step's `enter` list, the outcome of the turn the message
    started) is the workflow's own move, and waits for room."""
    h = Workroom(base / "h-room-message").start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-room-message"))})["id"]
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("letters", "straight",
        step_yaml("straight", "Straight", "backlog", on={"comment": ["move_to: desk"]}),
        step_yaml("detour", "Detour", "backlog", on={"comment": ["move_to: hall"]}),
        step_yaml("hall", "Hall", "active", on={"enter": ["move_to: desk"]}),
        step_yaml("work", "Work", "backlog", on={"comment": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "desk"}),
        step_yaml("desk", "Desk", "waiting", max_items=1, on={"enter": ["wait_for_person"]}, outcomes={"ok": "end"}),
        step_yaml("end", "End", "done"))})
    new = lambda title, step: h.new_task(p, title, title=title, workflow="letters", step=step)
    there = lambda t: h.wait(t, lambda v: v["task"]["step"] == "desk" and rested(v))
    held = lambda t: h.wait(t, lambda v: rested(v) and v["task"]["line"])["task"]
    came = lambda t: [e["detail"]["to"] for e in h.entries("task.move", task=t)]

    first = new("First", "desk"); there(first)
    a, b, c = new("A", "straight"), new("B", "detour"), new("C", "work")

    h.prompt(a, "go on")
    there(a)
    check(came(a) == ["desk"] and not h.entries("workflow.room", task=a), "the move a person's message sets off goes into a full step", str(came(a)))

    h.prompt(b, "go on")
    v = held(b)
    check(v["step"] == "hall" and v["line"]["for"] == "step" and came(b) == ["hall"], "the workflow's next move after it waits for room", json.dumps(v["line"]))

    h.prompt(c, "outcome done")
    v = held(c)
    check(v["step"] == "work" and v["line"]["ahead"] == 1 and came(c) == [], "so does the outcome of the turn a message started, behind the one before it", json.dumps(v["line"]))

    # There is room once both are gone from the step: they go on by themselves, in their turn.
    for t in (first, a):
        h.ok("POST", f"/api/tasks/{t}/outcome", {"word": "ok"})
    there(b)
    h.ok("POST", f"/api/tasks/{b}/outcome", {"word": "ok"})
    there(c)
    check(came(b) == ["hall", "desk", "end"] and came(c) == ["desk"], "both go on by themselves once there is room", str([came(b), came(c)]))
