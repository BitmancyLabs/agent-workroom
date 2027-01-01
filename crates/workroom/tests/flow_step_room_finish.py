"""The flow check's `step_room_finish` part, in a Workroom of its own: `flow.py WORKROOM --only step_room_finish` runs it
alone. What the parts share is in flowlib.py."""
import json, pathlib
from flowlib import check, GATE, new_repo, rested, step_yaml, until, workflow_yaml, Workroom


# fits: crates/workroom/src/engine/actions/room.rs crates/workroom/src/engine/standing.rs
# seconds: 25
def step_room_finish(base, others):
    """An item that waits for room and that the person finishes as it is: from then on it is in line to finish, and says
    so. Room that comes free does not move it meanwhile, and one that is sent back is the person's."""
    h = Workroom(base / "h-room-finish").start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-room-finish"))})["id"]
    desks = lambda starts: workflow_yaml("desks", "work",
        step_yaml("work", "Work", "backlog", on={starts: ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "desk"}),
        step_yaml("desk", "Desk", "waiting", max_items=1, on={"enter": ["wait_for_person"]}, outcomes={"ok": "end"}),
        step_yaml("end", "End", "done"))
    h.ok("POST", "/api/orgs/default/workflows", {"text": desks("comment")})
    standing = lambda t: h.ok("GET", f"/api/tasks/{t}/status")["standing"]
    place = lambda t: (h.task(t)["task"]["finish_line"] or {}).get("state")
    command = lambda c: h.ok("POST", f"/api/projects/{p}/check-command", {"command": c, "fix_rounds": 0})

    def waits(title, prompt):
        t = h.new_task(p, title, title=title, workflow="desks", mode="accept-edits")
        h.prompt(t, f"{prompt}\noutcome done")
        h.wait(t, lambda v: rested(v) and v["task"]["line"])
        return t

    def checked(t):
        h.ok("POST", f"/api/tasks/{t}/check")
        until(lambda: (h.task(t)["check"] or {}).get("state") == "running", "the check to run")
        status, said = h.finish(t)
        assert status == 200 and said.get("in_line"), said
        return h.task(t)["task"]

    def let(word):
        """Let the check of the work whose a.txt says `word` go on."""
        def look():
            for gate in (pathlib.Path(h.home) / "checks").glob("c*/work/at-gate"):
                if (gate.parent / "a.txt").read_text() == f"{word}\n":
                    (gate.parent / "go").write_text("")
                    return True
        until(look, f"the check of {word} to stand at its gate")

    full = h.new_task(p, "Full", title="Full", workflow="desks", step="desk")
    h.wait(full, rested)

    # Both changed the same file, and wait for their checks: the first goes in while the second still waits.
    first = waits("First", "writenow a.txt first")
    second = waits("Second", "onclash a.txt both\nwritenow a.txt second")
    command(f"if grep -qsx -e first -e second a.txt; then {GATE}; fi")
    checked(first)
    v = checked(second)
    check(standing(second) == "line_to_finish" and v["line"] is None,
          "one that waits for room and is finished is in line to finish, and says that alone", f"{standing(second)} {json.dumps(v['line'])}")
    let("first")
    until(lambda: h.task(first)["task"]["state"] == "merged", "the first to be in")
    h.ok("POST", f"/api/tasks/{full}/outcome", {"word": "ok"})
    third = h.new_task(p, "Third", title="Third", workflow="desks", mode="accept-edits")
    h.prompt(third, "outcome done")
    h.wait(third, lambda v: rested(v) and v["task"]["step"] == "desk")
    v = h.task(second)["task"]
    check(v["step"] == "work" and place(second) == "waits", "room that comes free does not move it meanwhile, and the next goes there", f"{v['step']} {json.dumps(v['finish_line'])[:300]}")

    # Its agent combines it with the first one's work; the person is to look at that before it goes in.
    let("second")
    seen = set()
    until(lambda: (place(second) == "left", seen.add((place(second), standing(second))))[0], "its agent to combine it", 60)
    check(not [s for s in seen if s[1] == "waits_for_room"], "nothing says that it waits for room meanwhile", str(seen))
    v = h.task(second)["task"]
    check(standing(second) == "sent_back" and v["line"] is None and v["finish_line"]["kind"] == "combined",
          "combined, it waits for the person, not for room", f"{standing(second)} {json.dumps(v['line'])}")
    # The one at the desk waits for the person, and this one: two.
    h.ok("POST", "/api/orgs/default/workflows/desks", {"text": "stop_new_when_waiting: 2\n" + desks("enter"),
                                                       "base_sha": h.ok("GET", "/api/orgs/default/workflows/desks")["sha"]})
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("maker", "make",
        step_yaml("make", "Making", "active", on={"enter": ["create_items: [{title: Made, prompt: say made, workflow: desks}]"]}),
        step_yaml("end", "End", "done"))})
    h.new_task(p, "make", title="Maker", workflow="maker")
    made = until(lambda: next((t for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == "Made"), None), "the item another workflow made")["id"]
    held = until(lambda: h.task(made)["turns"] or h.task(made)["task"]["line"], "it to begin or to wait")
    check("2 items wait for you" in json.dumps(held), "and counts as one that waits for the person where new work stops for those", json.dumps(held)[:300])
    status, done = h.goes_in(second)
    check(status == 200 and h.task(second)["task"]["state"] == "merged", "and goes in once they finish it", json.dumps(done)[:300])

    # Closed with nothing to bring in is ended too: it holds no place in its step any more.
    fourth = h.new_task(p, "outcome done", title="Fourth", workflow="desks")  # its first step starts its agent by itself
    h.wait(fourth, lambda v: rested(v) and v["task"]["line"])
    h.ok("POST", f"/api/tasks/{third}/done")
    v = h.wait(fourth, lambda v: rested(v) and v["task"]["step"] == "desk")
    check(h.task(third)["task"]["state"] == "done" and not v["task"]["line"], "one in the step that is closed, having changed nothing, frees its place", json.dumps(v["task"]["line"]))
