"""The flow check's `step_room` part, in a Workroom of its own: `flow.py WORKROOM --only step_room` runs it alone.
What the parts share is in flowlib.py."""
import json, subprocess, time
from flowlib import check, new_repo, rested, step_yaml, until, workflow_yaml, Workroom, WORKROOM


def desk_flow(id, limit=None):
    """An agent looks at an item, and it then waits on the person's desk, where at most `limit` may be."""
    room = {} if limit is None else {"max_items": limit}
    return workflow_yaml(id, "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("look", "Looking", "active", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "desk"}),
        step_yaml("desk", "On the desk", "waiting", **room, on={"enter": ["wait_for_person"]}, outcomes={"ok": "end"}),
        step_yaml("end", "End", "done"))


# fits: crates/workroom/src/engine/actions/room.rs
# seconds: 40
def step_room(base, others):
    """`max_items`: the workflow itself puts an item into a step only while fewer than that are in it. One that finds
    it full stays in its step, says so with its place, and goes on by itself in its turn, also after a restart; the
    person's own moves always go through. The limit is the file's as it is now, and each project counts for itself."""
    h = Workroom(base / "h-room").start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-room"))})["id"]
    p2 = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-room-2"))})["id"]
    save = lambda limit: h.ok("POST", "/api/orgs/default/workflows/desks",
                              {"text": desk_flow("desks", limit), "base_sha": h.ok("GET", "/api/orgs/default/workflows/desks")["sha"]})
    row = lambda t: next(x for x in h.ok("GET", "/api/state")["tasks"] if x["id"] == t)
    line = lambda t: row(t)["line"]
    step = lambda t: row(t)["step"]
    ok = lambda t: h.ok("POST", f"/api/tasks/{t}/outcome", {"word": "ok"})
    room = lambda t: [e["detail"]["what"] for e in h.entries("workflow.room", task=t)]
    column = lambda pid=p, id="desk": next(c for c in h.ok("GET", f"/api/board?project={pid}&org=default&workflow=desks")["steps"] if c["id"] == id)
    places = lambda *ts: [line(t)["ahead"] for t in ts]
    there = lambda t: h.wait(t, lambda v: v["task"]["step"] == "desk" and rested(v))

    def look(title, project=p, waits=False):
        t = h.new_task(project, "outcome done", title=title, workflow="desks", step="look")
        if waits:
            h.wait(t, lambda v: rested(v) and v["task"]["line"])
        else:
            there(t)
        return t

    # With no limit in the file nothing waits, and nothing new is said: this part of the test holds on a Workroom from
    # before there were limits, too.
    h.ok("POST", "/api/orgs/default/workflows", {"text": desk_flow("desks")})
    free = [look(f"Free {n}") for n in range(3)]
    col = column()
    check([step(t) for t in free] == ["desk"] * 3 and not any(line(t) for t in free) and not h.entries("workflow.room") and "max_items" not in col and "in_step" not in col,
          "a workflow with no limit moves its items as before, and nothing of a limit is said", json.dumps(col)[:400])
    for t in free:
        ok(t)

    save(2)
    a, b = look("A"), look("B")
    c, d, e = (look(x, waits=True) for x in "CDE")
    v = h.task(c)
    check([step(t) for t in (a, b, c, d, e)] == ["desk", "desk", "look", "look", "look"] and places(c, d, e) == [0, 1, 2],
          "two are in the step, and the others stay where they are, in the order they came", json.dumps([line(t) for t in (c, d, e)]))
    check(line(d)["words"] == "Waiting for room in On the desk: 1 ahead of it" and line(c)["words"] == "Waiting for room in On the desk: it is next"
          and line(c)["why"] == "At most 2 items may be there at once. Each of them waits for you." and line(c)["for"] == "step",
          "each says what it waits for, its place and the limit, and that all in the step wait for the person", json.dumps([line(c), line(d)]))
    bells = [n["title"] for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] in (c, d, e)]
    standing = h.ok("GET", f"/api/tasks/{c}/status")["standing"]
    check(not v["workflow"]["waiting"] and not v["workflow"]["needs_person"] and len(v["turns"]) == 1 and v["task"]["state"] == "idle" and not bells and standing == "waits_for_room",
          "one that waits for room asks nobody, runs nothing and is no error", json.dumps([v["workflow"], bells, standing])[:900])
    waited = subprocess.run([WORKROOM, "task", "wait", str(c), "--timeout", "1", "--port", h.url.rsplit(":", 1)[1]], env=h.env, capture_output=True, text=True, timeout=60)
    check(waited.returncode == 4, "`workroom task wait` goes on waiting for it", str([waited.returncode, waited.stdout, waited.stderr]))
    check((column()["in_step"], column()["max_items"]) == (2, 2) and "max_items" not in column(id="look"), "the board says how many of how many, where there is a limit", json.dumps(column())[:300])

    # Each project counts for itself.
    other = look("Elsewhere", project=p2)
    check(step(other) == "desk" and column(p2)["in_step"] == 1, "a full step in one project holds nothing in another")

    # The person is never held: an item made there, and one moved there out of the line.
    f = h.new_task(p, "say f", title="F", workflow="desks", step="desk")
    h.move(e, "desk")
    there(f); there(e)
    check(column()["in_step"] == 4 and line(e) is None and places(c, d) == [0, 1], "the person puts items into a full step, and one of them leaves the line by it", json.dumps(column())[:300])

    # Let one go first; a restart changes nothing.
    h.ok("POST", f"/api/tasks/{d}/line/first")
    check(places(c, d) == [1, 0] and step(d) == "look", "the one let go first is at the front, and waits for room as before", str(places(c, d)))
    h.kill(); h.start()
    check(places(c, d) == [1, 0] and [step(t) for t in (c, d)] == ["look"] * 2, "after a restart they wait in the same order", str(places(c, d)))
    for t in (a, b):
        ok(t)
    time.sleep(1.5)
    check(places(c, d) == [1, 0] and column()["in_step"] == 2, "with more in it than the limit, none comes in until fewer than that are there", json.dumps(column())[:300])
    ok(e)
    there(d)
    check(places(c) == [0] and step(c) == "look", "one place is free: one goes, the one that was let go first")
    # Discarded in the step: that frees a place as well.
    h.ok("POST", f"/api/tasks/{f}/discard")
    there(c)
    check(line(c) is None and [e["detail"]["to"] for e in h.entries("task.move", task=c)] == ["desk"] and len(h.task(c)["turns"]) == 1 and room(c) == ["waits for room"] and room(d) == ["waits for room", "goes first"],
          "one in the step discarded frees its place; the item went on by itself, with one move and no turn more", str([room(c), room(d)]))

    # The limit is read from the file as it is now, by items made before as well.
    g, i, j = (look(x, waits=True) for x in "GIJ")
    said = save(3)["said"]
    there(g)
    check(places(i, j) == [0, 1] and "count from now on" in said, "a higher limit lets the first go at once, though all follow the older version", said)
    save(1)
    time.sleep(1.5)
    check(column()["in_step"] == 3 and column()["max_items"] == 1 and [step(t) for t in (c, d, g)] == ["desk"] * 3 and "At most 1 item may" in line(i)["why"],
          "a lower limit moves nothing out", json.dumps([column()["in_step"], line(i)]))
    h.ok("POST", "/api/orgs/default/workflows/desks/remove")
    time.sleep(1.5)
    check([step(t) for t in (i, j)] == ["look"] * 2 and "At most 2 items" in line(i)["why"], "with the file gone, the limit is that of the version each item follows", json.dumps(line(i)))
    h.ok("POST", "/api/orgs/default/workflows", {"text": desk_flow("desks")})
    there(i); there(j)
    check(line(i) is None and "max_items" not in column(), "with the limit taken out all of them go")
    for t in (c, d, g, i, j):
        ok(t)

    # Out of the line by hand: discarded, or moved elsewhere. A project that is paused holds its items.
    save(1)
    k = look("K")
    l = h.new_task(p, "writenow l.txt l\noutcome done", title="L", workflow="desks", step="look", mode="accept-edits")
    h.wait(l, lambda v: rested(v) and v["task"]["line"])
    m, n, o, q = (look(x, waits=True) for x in "MNOQ")
    until(lambda: h.finish(l)[0] == 200, "the first in line to be finished")
    h.ok("POST", f"/api/tasks/{m}/discard")
    h.move(n, "end")
    check(places(o, q) == [0, 1] and line(n) is None and line(l) is None and row(l)["state"] == "merged", "finished, discarded or moved elsewhere, an item leaves the line", str(places(o, q)))
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": True})
    ok(k)
    time.sleep(1.5)
    check(step(o) == "look" and "paused" in (line(o)["why"] or ""), "in a paused project none goes, and says why", json.dumps(line(o)))
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
    there(o)

    # A turn runs in the first in line: those behind it pass, and it goes when the turn has ended.
    r = look("R", waits=True)
    h.prompt(q, "waitfor go\noutcome done")
    h.wait(q, lambda v: v["task"]["state"] == "working")
    check(line(q) is None and h.ok("GET", f"/api/tasks/{q}/status")["standing"] == "working", "one the person wrote to while it waits is shown at work", json.dumps(line(q)))
    ok(o)
    there(r)
    check(step(q) == "look", "one whose turn runs lets the next pass")
    h.go(q)
    h.wait(q, lambda v: rested(v) and v["task"]["line"])
    ok(r)
    there(q)
    ok(q)

    # The work changes while the move waits: its outcome was about other work, so the person is asked.
    s = look("S")
    u = look("U", waits=True)
    repo = base / "repo-room"
    (repo / "news.txt").write_text("news\n")
    subprocess.run(["git", "-C", str(repo), "add", "-A"], check=True)
    subprocess.run(["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@example.test", "commit", "-q", "-m", "news"], check=True)
    h.ok("POST", f"/api/tasks/{u}/update")
    ok(s)
    v = h.wait(u, lambda v: rested(v) and v["workflow"]["needs_person"])
    check(v["task"]["step"] == "look" and v["task"]["line"] is None and "changed" in v["workflow"]["why"], "work that changed while its move waited is not moved: the person is asked", json.dumps(v["workflow"])[:700])

    # In the archive: one that waits goes on in its turn as before, and takes no place once it is there.
    full = look("Full")
    put, after = look("Put away", waits=True), look("After", waits=True)
    h.ok("POST", f"/api/tasks/{put}/archive")
    check(line(put)["ahead"] == 0, "an item in the archive keeps its place in the line", json.dumps(line(put)))
    ok(full)
    until(lambda: step(put) == "desk" and step(after) == "desk", "the archived item to go on, and the next")
    check(column()["in_step"] == 1 and line(put) is None, "an item in the archive goes on when there is room, and takes no place in the step", json.dumps(column())[:300])
    ok(after)

    # Two at the same moment, and one place.
    pair = [h.new_task(p, "waitfor go\noutcome done", title=x, workflow="desks", step="look") for x in ("One", "Two")]
    for t in pair:
        h.wait(t, lambda v: v["turns"] and v["turns"][-1]["state"] == "running")
    for t in pair:
        h.go(t)
    until(lambda: sorted(step(t) for t in pair) == ["desk", "look"] and any(line(t) for t in pair), "one of the two to be in the step")
    time.sleep(1.5)
    check(sorted(step(t) for t in pair) == ["desk", "look"] and column()["in_step"] == 1, "of two that come at once for one place, one gets it", json.dumps([row(t)["line"] for t in pair]))

    # The person answered, and the workflow goes on from there: also after a wait, that is kept as theirs.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("posts", "ask",
        step_yaml("ask", "Asking", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"ok": "sort"}),
        step_yaml("sort", "Sorting", "active", on={"enter": ["move_to: tray"]}),
        step_yaml("tray", "In the tray", "waiting", max_items=1, on={"enter": ["wait_for_person"]}, outcomes={"ok": "end"}),
        step_yaml("end", "End", "done"))})
    first, second = (h.new_task(p, title, title=title, workflow="posts", step="ask") for title in ("First post", "Second post"))
    for t in (first, second):
        h.wait(t, lambda v: v["workflow"]["waiting"])
    ok(first)
    until(lambda: step(first) == "tray", "the first to go on")
    ok(second)
    until(lambda: line(second), "the second to wait for room")
    ok(first)
    until(lambda: step(second) == "tray", "the second to go on")
    me = h.entries("task.create", task=second)[0]["detail"]["person_id"]
    moves = [(e["detail"]["to"], e["detail"].get("person_id")) for e in h.entries("task.move", task=second)]
    check(me and moves == [("sort", me), ("tray", me)], "what the person set off is kept as theirs, also after it waited for room", json.dumps(moves))
