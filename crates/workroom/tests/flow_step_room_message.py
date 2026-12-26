"""The flow check's `step_room_message` part, in a Workroom of its own: `flow.py WORKROOM --only step_room_message` runs it
alone. What the parts share is in flowlib.py."""
import json
from flowlib import check, new_repo, rested, step_yaml, until, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/actions/room.rs crates/workroom/src/engine/actions/outcomes.rs
# seconds: 20
def step_room_message(base, others):
    """`max_items` and a person's message: the move the message sets off at once is by the person's hand and goes into a
    full step; what the workflow does after it (the next step's `enter` list, the outcome of the turn the message
    started) is the workflow's own move, and waits for room."""
    hold = base / "room-hold"
    h = Workroom(base / "h-room-message", {"WORKROOM_TEST_ROOM_HOLD": str(hold)}).start(); others.append(h)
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

    # The agent it comes to after the wait is told the message, with what was attached to it.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("notes", "inbox",
        step_yaml("inbox", "Inbox", "backlog", on={"comment": ["move_to: sort"]}),
        step_yaml("sort", "Sorting", "active", on={"enter": ["move_to: read"], "comment": ["move_to: pile"]}),
        step_yaml("pile", "Pile", "active", on={"enter": ["move_to: read"]}),
        step_yaml("work", "Work", "backlog", on={"comment": ["start_agent"]}),
        step_yaml("read", "Reading", "active", max_items=1, on={"enter": ["start_agent"]}),
        step_yaml("end", "End", "done"))})
    note = lambda title: h.new_task(p, title, title=title, workflow="notes", step="inbox")
    said = lambda t: [x["prompt"] for x in h.task(t)["turns"]]
    d, e = note("D"), note("E")
    h.prompt(d, "say read")
    h.wait(d, lambda v: v["turns"] and rested(v))
    h.ok("POST", f"/api/tasks/{e}/prompt", {"text": "say mind the blue one", "attachments": [{"name": "list.txt", "text": "blue, red"}]})
    held(e)
    h.kill(); h.start()
    h.move(d, "end")
    v = h.wait(e, lambda v: v["turns"] and rested(v))
    check("The person wrote:\n\nsay mind the blue one" in said(e)[0], "an agent that is started after a wait is told the person's message, also after a restart", json.dumps(said(e))[:500])
    check("list.txt" in json.dumps([x for x in v["events"] if x["kind"] == "prompt"]), "with the file attached to it", json.dumps(v["events"])[-900:])

    # However the wait ends, the message goes along until an agent is told it.
    told = lambda t, *words: [any(w in x for x in said(t)) for w in words]
    done = lambda t, n=1: h.wait(t, lambda v: len(v["turns"]) >= n and rested(v))
    f, g, i = note("F"), note("G"), note("I")
    for t, mark in ((f, "one"), (g, "three"), (i, "five")):
        h.prompt(t, f"say {mark} fish")
        held(t)
    h.move(f, "read")
    done(f)
    check(told(f, "one fish") == [True], "moved by hand to the step it waited for, the agent there is told the message", json.dumps(said(f))[:500])
    h.prompt(g, "say four fish")
    h.wait(g, lambda v: rested(v) and v["task"]["step"] == "pile" and v["task"]["line"])
    h.move(i, "work"); h.move(i, "sort")
    held(i)
    h.move(e, "end")
    # The first in line is on its way into the step and not there yet: its place is taken, so the next one is not let go.
    hold.write_text("")
    h.move(f, "end")
    until(lambda: hold.read_text() == "waits", "the first in line to be let go")
    line = h.task(i)["task"]["line"]
    check(line["ahead"] == 0 and "soon" not in line["words"], "nobody passes one that is on its way into a step", json.dumps(line))
    hold.unlink()
    done(g)
    check(told(g, "three fish", "four fish") == [True, True], "of two messages written while it waits the agent is told both", json.dumps(said(g))[:500])
    h.move(g, "end")
    done(i)
    check("\n".join(said(i)).count("five fish") == 1, "moved to a third step and on to a later wait, the message goes along and is told once", json.dumps(said(i))[:500])

    # One that a message reopens: the agent started after the wait still learns what became of its earlier work.
    k = h.new_task(p, "K", title="K", workflow="notes", step="work", mode="accept-edits")
    h.prompt(k, "writenow k.txt one")
    done(k)
    h.move(k, "inbox")
    check(h.finish(k)[0] == 200, "it is finished")
    h.prompt(k, "told")
    held(k)
    h.move(i, "end")
    done(k, 2)
    heard = [x["data"].get("text", "") for x in h.task(k)["events"] if x["kind"] == "say"]
    check("Your earlier work in this task was merged" in heard[-1], "an agent started after a wait in a reopened item is told that its work was merged", heard[-1][:500])
