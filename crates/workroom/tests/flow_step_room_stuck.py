"""The flow check's `step_room_stuck` part, in a Workroom of its own: `flow.py WORKROOM --only step_room_stuck` runs it
alone. What the parts share is in flowlib.py."""
import json, math, os, time
from flowlib import check, new_repo, open_gate, rested, step_yaml, until, workflow_yaml, GATE, Workroom


# fits: crates/workroom/src/engine/actions/room.rs crates/workroom/src/engine/actions/stall.rs
# seconds: 30
def step_room_stuck(base, others):
    """`max_items` never leaves items waiting for ever: one sent back to a step it was in goes in at once; where items can
    only wait for one another the one that has waited longest goes over the limit (two full steps that feed each other,
    items made by one in the step, tasks that block each other's step across projects). A step's time limit moves none
    that waits for room, and an item in a `run_check` step takes a place there."""
    cfg = base / "stuck-settings" / "config.toml"
    prompts = cfg.parent / "prompts"
    prompts.mkdir(parents=True)
    for name, text in {"done": "outcome done\n", "gate": "waitfor go\noutcome done\n", "back": "waitfor back\noutcome back\n"}.items():
        (prompts / f"{name}.md").write_text(text)
    clock = base / "stuck-clock"
    h = Workroom(base / "h-stuck", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_CLOCK_FILE": str(clock)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-stuck"))})["id"]
    p2 = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-stuck-2"))})["id"]
    row = lambda t: next(x for x in h.ok("GET", "/api/state")["tasks"] if x["id"] == t)
    line = lambda t: row(t)["line"]
    step = lambda t: row(t)["step"]
    into = lambda t: [e["detail"]["to"] for e in h.entries("task.move", task=t)]
    over = lambda t: [e["detail"].get("over_limit", False) for e in h.entries("task.move", task=t)]
    outcome = lambda t, word: h.ok("POST", f"/api/tasks/{t}/outcome", {"word": word})
    inside = lambda workflow, id: next(c for c in h.ok("GET", f"/api/board?project={p}&workflow={workflow}")["steps"] if c["id"] == id)["in_step"]
    held = lambda t: h.wait(t, lambda v: rested(v) and v["task"]["line"])
    works = lambda t: h.wait(t, lambda v: v["turns"] and v["turns"][-1]["state"] == "running")

    def save(id, start, *steps):
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, start, *steps)})

    agent = lambda prompt: {"prompt": f"prompts/{prompt}.md", "on": {"enter": ["start_agent"], "turn_end": ["use_outcome"]}}
    asks = {"enter": ["wait_for_person"]}

    # Sent back to a full step: in at once, over the limit; the next one in still waits.
    save("mends", "look",
         step_yaml("look", "Looking", "active", **agent("done"), outcomes={"done": "build"}),
         step_yaml("build", "Building", "waiting", max_items=1, on=asks, outcomes={"done": "test"}),
         step_yaml("test", "Testing", "active", **agent("back"), outcomes={"back": "build"}),
         step_yaml("end", "End", "done"))
    new = lambda title, workflow, project=p, **more: h.new_task(project, title, title=title, workflow=workflow, **more)
    a = new("A", "mends"); h.wait(a, lambda v: v["task"]["step"] == "build" and rested(v))
    b = new("B", "mends"); held(b)
    c = new("C", "mends"); held(c)
    outcome(a, "done")
    until(lambda: step(b) == "build", "the next item to take the place of the one that left")
    works(a); h.go(a, "back")
    until(lambda: step(a) == "build", "the item that was sent back to be in the step again")
    check(inside("mends", "build") == 2 and over(a) == [False, False, False] and step(c) == "look" and line(c)["ahead"] == 0,
          "an item sent back to a full step it was in goes there at once, and the next new one waits", json.dumps([inside("mends", "build"), over(a), line(c)]))
    for t in (c, b, a):
        h.ok("POST", f"/api/tasks/{t}/discard")

    # Two full steps that feed each other: the one that waits longest goes over the limit, the other then takes its place.
    save("swaps", "left",
         step_yaml("left", "Left", "active", max_items=1, max_visits=1, on_cap="decide", **agent("gate"), outcomes={"done": "right"}),
         step_yaml("right", "Right", "active", max_items=1, max_visits=1, on_cap="decide", **agent("gate"), outcomes={"done": "left"}),
         step_yaml("decide", "To decide", "waiting", on=asks, outcomes={"ok": "end"}),
         step_yaml("end", "End", "done"))
    x, y = new("X", "swaps"), new("Y", "swaps", step="right")
    works(x); works(y)
    h.go(x)
    held(x)
    h.go(y)
    until(lambda: into(x)[:1] == ["right"] and into(y)[:1] == ["left"], "both to have changed places")
    check(over(x)[0] is True and over(y)[0] is False, "of two full steps that feed each other, the item that waited longest goes over the limit, and the other then has room", json.dumps([over(x), over(y)]))

    # An item in the full step is blocked by one that must come there.
    save("family-kid", "look",
         step_yaml("look", "Looking", "active", **agent("done"), outcomes={"done": "work"}),
         step_yaml("work", "Working", "active", max_items=1, on={"unblocked": ["move_to: end"]}),
         step_yaml("end", "End", "done"))
    first = new("First", "family-kid", step="work")
    kid = new("Kid", "family-kid", step="look")
    held(kid)
    check(step(kid) == "look", "an item that rests in the step where the person can move it on holds the place")
    h.ok("POST", f"/api/tasks/{first}/links", {"task": kid, "as": "blocked_by"})
    until(lambda: step(kid) == "work", "the item that the one in the step waits for")
    check(over(kid) == [True] and inside("family-kid", "work") == 2, "an item that the one in the full step waits for goes over the limit", str(over(kid)))
    h.move(kid, "end")
    until(lambda: step(first) == "end", "the item that waited for it")

    # The same in a circle over two projects: each one's step is held by an item that waits for one of the other project.
    p1in, p2in = new("One in", "family-kid", step="work"), new("Two in", "family-kid", project=p2, step="work")
    p1out = new("One out", "family-kid"); held(p1out)  # it waits the longer of the two
    p2out = new("Two out", "family-kid", project=p2); held(p2out)
    h.ok("POST", f"/api/tasks/{p1in}/links", {"task": p2out, "as": "blocked_by"})
    time.sleep(1.5)
    check([step(t) for t in (p1out, p2out)] == ["look"] * 2, "while the person can still move one of them on, all wait")
    h.ok("POST", f"/api/tasks/{p2in}/links", {"task": p1out, "as": "blocked_by"})
    until(lambda: step(p1out) == "work", "the one that waited longest")
    check(over(p1out) == [True] and step(p2out) == "look", "tasks that block each other's step across two projects: one goes over the limit", json.dumps(line(p2out)))
    h.move(p1out, "end")
    until(lambda: step(p2out) == "work" and step(p2in) == "end", "the other to follow, once the first has ended")
    h.move(p2out, "end")

    # An item whose children need the step it is in.
    save("parents", "look",
         step_yaml("look", "Looking", "active", **agent("done"), outcomes={"done": "work"}),
         step_yaml("work", "Working", "active", max_items=1, on={"children_done": ["move_to: end"]}),
         step_yaml("split", "Splitting", "active", on={"enter": ["create_items: [{title: Child, workflow: parents}]", "move_to: work"]}),
         step_yaml("end", "End", "done"))
    mother = new("Mother", "parents", step="split")
    child = until(lambda: next((t for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == "Child"), None), "the item it made")["id"]
    until(lambda: step(child) == "work", "the child to be in the step its maker is in")
    check(over(child) == [True] and step(mother) == "work", "an item that one in the full step made, and waits for, goes over the limit", str(over(child)))
    h.move(child, "end")
    until(lambda: step(mother) == "end", "the maker to go on")

    # A step's time limit moves no item that waits for room.
    save("timed", "look",
         step_yaml("look", "Looking", "active", stall_after="1h", on_stall="late", **agent("done"), outcomes={"done": "desk"}),
         step_yaml("desk", "Desk", "waiting", max_items=1, on=asks, outcomes={"ok": "end"}),
         step_yaml("late", "Late", "waiting", on=asks, outcomes={"ok": "end"}),
         step_yaml("end", "End", "done"))
    s = new("S", "timed"); until(lambda: step(s) == "desk", "the first to be there")
    w = new("W", "timed"); held(w)
    (base / "stuck-clock.new").write_text(f"{math.ceil(3700)}\n"); os.replace(base / "stuck-clock.new", clock)
    time.sleep(3)
    check(step(w) == "look" and line(w)["for"] == "step", "past its step's time limit, an item that waits for room stays and waits", json.dumps(line(w)))

    # An item in a step that waits for the project's check takes a place in it.
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": GATE, "when": "asked"})
    save("checks", "test",
         step_yaml("look", "Looking", "active", **agent("done"), outcomes={"done": "test"}),
         step_yaml("test", "Testing", "active", max_items=1, on={"enter": ["run_check"]}, outcomes={"ok": "end", "failed": "end"}),
         step_yaml("end", "End", "done"))
    q = h.new_task(p, "writenow q.txt q\noutcome done", title="Q", workflow="checks", step="test")
    h.wait(q, lambda v: (v["workflow"]["running"] or {}).get("action") == "run_check")
    r = new("R", "checks", step="look"); held(r)
    check(inside("checks", "test") == 1 and "waits for you" not in line(r)["why"], "an item that waits for the project's check takes a place in its step, and does not wait for the person", json.dumps(line(r)))
    open_gate(h)
    until(lambda: step(r) == "test", "the next to have its place once the check has ended")
