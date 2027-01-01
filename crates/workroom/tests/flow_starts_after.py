"""The flow check's `starts_after` part, in a Workroom of its own: `flow.py WORKROOM --only starts_after` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, subprocess, time
from flowlib import answer_all, at_gate, check, GATE, idle, new_repo, open_gate, rested, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM


# seconds: 40
def starts_after(base, others):
    """A task that starts by itself once other tasks of its project are finished: not before the last of them, with all
    their work in its copy, also across a restart and a pause. One that is discarded ends the wait, said once. The
    person can start it sooner. It is refused where it can't be (a circle, another project, a task that has started).
    A link made without asking for it starts nothing. A workflow's first step waits too. A coordinator can use it."""
    h = Workroom(base / "h-after", {"WORKROOM_TEST_LEAD_SETTLE_MS": "500"}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-after"))})["id"]
    p2 = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-after-2"))})["id"]
    line = lambda t: h.task(t)["task"]["line"]
    begun = lambda t: bool(h.task(t)["turns"])
    notes = lambda t, words: [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note" and words in e["data"].get("text", "")]
    link = lambda t, other, word: h.call("POST", f"/api/tasks/{t}/links", {"task": other, "as": word})
    standing = lambda t: h.ok("GET", f"/api/tasks/{t}/status")["standing"]

    def writes(name, start=True):
        """A task that writes a file of its own name."""
        return h.new_task(p, f"writenow {name}.txt {name}", start=start, title=name, mode="accept-edits")

    def finish(t):
        h.wait(t, idle)
        s, said = h.finish(t)
        assert s == 200, said

    def files(t):
        return {f.name for f in pathlib.Path(h.wait(t, begun_and_idle)["task"]["worktree"]).iterdir()}

    begun_and_idle = lambda v: bool(v["turns"]) and idle(v)

    # Two others to wait for: the first alone is not enough, nor is work that is done and not finished.
    a, b = writes("prices"), writes("terms")
    c = h.new_task(p, "say offer", title="Offer", after=[a, b, a])
    h.wait(a, idle); h.wait(b, idle)
    time.sleep(1.5)
    v = h.task(c)
    check(v["task"]["state"] == "new" and not v["turns"] and not v["sessions"] and v["task"]["line"]["for"] == "after"
          and v["task"]["line"]["words"] == "Starts when “prices” and “terms” are finished" and standing(c) == "waits_for_tasks",
          "a task made to start after two others is not started, takes nothing, and says what it waits for", json.dumps([v["task"]["line"], standing(c)]))
    shown = next(t for t in h.ok("GET", "/api/state")["tasks"] if t["id"] == c)["line"]
    links = h.ok("GET", f"/api/tasks/{c}/links")["links"]
    check(shown == v["task"]["line"] and [(l["as"], l["starts"], l["task"]["id"]) for l in links] == [("blocked_by", True, a), ("blocked_by", True, b)],
          "the page's list says the same, and its links are those of tasks that block it", json.dumps([shown, links])[:900])
    finish(a)
    time.sleep(1.5)
    check(not begun(c) and line(c)["words"] == "Starts when “terms” is finished", "with one of them finished it waits for the other", str(line(c)))
    h.kill(); h.start()
    time.sleep(1.5)
    check(not begun(c) and line(c)["words"] == "Starts when “terms” is finished", "it still waits after a restart", str(line(c)))
    finish(b)
    got = files(c)
    v = h.task(c)
    check({"prices.txt", "terms.txt"} <= got and "offer" in says(v) and len(v["turns"]) == 1 and v["task"]["line"] is None,
          "once the last is finished it starts by itself, one turn, with both their work in its copy", str([got, says(v)]))
    start = h.entries("task.start", task=c)
    check(len(start) == 1 and start[0]["detail"].get("principal") == "links" and h.entries("task.create", task=c)[0]["detail"]["after"] == [a, b],
          "the record says what it was made to wait for, and that its links started it", json.dumps(start)[:600])
    check([l["starts"] for l in h.ok("GET", f"/api/tasks/{c}/links")["links"]] == [False, False], "its links only say what blocked it from then on")

    # A link made without asking for this starts nothing; asked for later, the same link does. A pause holds it back.
    d = writes("plan")
    e = h.new_task(p, "say next", title="Next")
    f = h.new_task(p, "say plain", title="Plain")
    s1, l1 = link(e, d, "blocked_by")
    s2, l2 = link(e, d, "after")
    s3, _ = link(e, d, "after")
    link(f, d, "blocked_by")
    check((s1, s2, s3) == (200, 200, 409) and l1["id"] == l2["id"] and len(h.ok("GET", f"/api/tasks/{e}/links")["links"]) == 1,
          "a link that says one blocks the other becomes one that also starts it, not a second link", str([l1, l2]))
    finish(d)
    h.wait(e, begun_and_idle)
    time.sleep(1.5)
    check(not begun(f) and line(f) is None, "a link nobody asked that of starts nothing")
    g = writes("sums")
    i = h.new_task(p, "say after-pause", title="After the pause", after=[g])
    h.wait(g, idle)
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": True})
    s, _ = h.finish(g)
    time.sleep(1.5)
    held = line(i)
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
    if s != 200:
        finish(g)
    h.wait(i, begun_and_idle)
    check(held and held["for"] == "after", "in a paused project it does not start, and it does once the project goes on", str([s, held]))

    # One of them discarded: it never starts by itself, says why once, and the person can start it.
    x, y = writes("left"), writes("right")
    z = h.new_task(p, "say both", title="Both", after=[x, y])
    w = h.new_task(p, "say w", title="After both", after=[z])
    h.wait(x, idle)
    h.ok("POST", f"/api/tasks/{x}/discard")
    until(lambda: notes(z, "does not start by itself"), "the task to say that it does not start")
    finish(y)
    time.sleep(1.5)
    v = h.task(z)
    check(not v["turns"] and v["task"]["line"] is None and len(notes(z, "does not start by itself")) == 1 and "“left” was discarded" in v["task"]["note"]
          and standing(z) == "not_started" and not begun(w) and line(w)["words"] == "Starts when “Both” is finished",
          "one of them discarded: it does not start by itself, and says why once; one that waits for it goes on waiting", json.dumps([v["task"]["note"], line(w)]))
    h.ok("POST", f"/api/tasks/{z}/start")
    h.wait(z, begun_and_idle)

    # Start it now, whatever it waits for.
    h.ok("POST", f"/api/tasks/{w}/start")
    h.wait(w, begun_and_idle)
    check(len(h.task(w)["turns"]) == 1 and line(w) is None and h.entries("task.start", task=w)[0]["actor"] == "person", "the person starts one without waiting")

    # One that changed nothing and is closed is finished too: what waits for it starts by itself, not before.
    read = h.new_task(p, "say read", title="Only read", start=True)
    next_one = h.new_task(p, "say after-read", title="After the reading", after=[read])
    # Its answer is there and all that follows its turn is over: nothing of it could start the next one any more.
    h.wait(read, lambda v: v["task"]["move"]["why"] == "answer")
    waited, early = line(next_one), begun(next_one)
    h.ok("POST", f"/api/tasks/{read}/done", {})
    v = h.wait(next_one, begun_and_idle)
    check(waited and waited["for"] == "after" and not early and "after-read" in says(v) and len(v["turns"]) == 1,
          "a task closed with nothing changed counts as finished, and what waited for it starts", json.dumps(waited))

    # Where it cannot be.
    j, k = h.new_task(p, "say j", title="J"), h.new_task(p, "say k", title="K")
    link(j, k, "after")
    other = h.new_task(p2, "say o", title="Elsewhere")
    chat = h.ok("POST", "/api/chats", {"prompt": "say hi"})["id"]
    make = lambda after: h.call("POST", "/api/tasks", {"project_id": p, "title": "No", "prompt": "say no", "after": after})
    refused = [(link(k, j, "after"), 409, "wait on the other"), (link(k, other, "after"), 409, "its own project"), (link(w, k, "after"), 409, "started already"),
               (make([other]), 404, "no task"), (make([chat]), 404, "no task"), (make([x]), 409, "discarded"), (make("k"), 400, "task numbers"), (make(["k"]), 400, "task numbers")]
    bad = [(s, said) for (s, said), want, words in refused if s != want or words not in said.get("error", "")]
    check(not bad and not [t for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == "No"],
          "a circle, a task of another project, a quick chat, one that was discarded and one that has started are refused", str(bad))
    # Its link taken away, it is a task like any other that was not started.
    h.ok("POST", f"/api/links/{h.ok('GET', f'/api/tasks/{j}/links')['links'][0]['id']}/remove")
    time.sleep(1.2)
    check(line(j) is None and not begun(j), "with its link taken away it waits for nothing, and does not start")

    # On a workflow: nothing of the first step runs before. An item that ends as done with nothing to merge is finished;
    # with work on its branch it is not, until that is merged; one that ends otherwise ends the wait.
    for text in (workflow_yaml("ends", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done"), step_yaml("dropped", "Dropped", "stopped")),
                 workflow_yaml("builds", "build", step_yaml("build", "Build", "active", on={"enter": ["start_agent"]}), step_yaml("end", "End", "done"))):
        h.ok("POST", "/api/orgs/default/workflows", {"text": text})
    m = h.new_task(p, "say m", title="Read only", workflow="ends")
    n = h.new_task(p, "say built", title="Built", workflow="builds", after=[m])
    time.sleep(1.5)
    before = h.task(n)
    h.move(m, "closed")
    v = h.wait(n, begun_and_idle)
    check(not before["turns"] and before["task"]["line"]["for"] == "after" and not before["workflow"]["waiting"] and "built" in says(v) and len(v["turns"]) == 1,
          "a workflow's first step runs once the wait is over, and an item that is done with nothing to merge is finished", json.dumps(before["task"]["line"]))
    q = h.new_task(p, "writenow q.txt q", title="With work", workflow="ends", mode="accept-edits", start=True)
    r = h.new_task(p, "say r", title="Reads it", workflow="builds", after=[q])
    h.wait(q, lambda v: idle(v) and rested(v))
    h.move(q, "closed")
    time.sleep(1.5)
    waits = line(r)
    finish(q)
    check(waits and "waits for its Finish" in waits["why"] and "q.txt" in files(r), "one that is done with work to merge is waited for until that is merged", str(waits))
    m2 = h.new_task(p, "say m2", title="Given up", workflow="ends")
    n2 = h.new_task(p, "say n2", title="Never", workflow="builds", after=[m2])
    h.move(m2, "dropped")
    v = h.wait(n2, lambda v: v["workflow"]["needs_person"])
    check(not v["turns"] and "ended without being finished" in v["workflow"]["why"], "one that ends without being finished ends the wait, and the item waits for the person", str(v["workflow"]["why"]))
    h.move(n2, "build", again=True)
    h.wait(n2, begun_and_idle)
    check(len(h.task(n2)["turns"]) == 1, "the person runs its step then")

    # What it waited for is finished while its workflow runs a command for it: it starts once that has ended.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("prepares", "ready", step_yaml("ready", "Ready", "backlog", on={"enter": [{"run_command": {"run": ["sh", "-c", GATE]}}]}), step_yaml("over", "Over", "done"))})
    b1 = h.new_task(p, "say b1", title="Short", workflow="ends")
    b2 = h.new_task(p, "say busy-then", title="Busy", workflow="prepares")
    h.ok("POST", f"/api/tasks/{b2}/links", {"task": b1, "as": "after"})
    at_gate(h, f"t{b2}", "commands")
    h.move(b1, "closed")
    held = line(b2)
    open_gate(h, f"t{b2}", "commands")
    v = h.wait(b2, begun_and_idle)
    check(held and "busy with it now" in held["why"] and "busy-then" in says(v) and len(v["turns"]) == 1 and not notes(b2, "the start failed"),
          "one whose workflow has it at that moment starts when it is through", json.dumps([held, v["task"]["note"]]))

    # Made with "start": false: the tasks it names only block it.
    b3 = h.ok("POST", "/api/tasks", {"project_id": p, "title": "By hand", "prompt": "say b3", "after": [b1], "start": False})["id"]
    time.sleep(1.5)
    check([(l["as"], l["starts"]) for l in h.ok("GET", f"/api/tasks/{b3}/links")["links"]] == [("blocked_by", False)] and not begun(b3) and line(b3) is None,
          "one made not to start is only blocked by them")

    # From a terminal.
    port = h.url.rsplit(":", 1)[1]
    cli = lambda *args: subprocess.run([WORKROOM, "task", *map(str, args), "--port", port], env=h.env, text=True, capture_output=True)
    k2 = writes("report")
    made = cli("start", "say cli", "--project", p, "--title", "From a script", "--after", k2)
    cid = next(t["id"] for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == "From a script")
    wrong = cli("start", "say cli", "--project", p, "--after", "report")
    listed = cli("list").stdout
    waited = cli("wait", cid, "--timeout", 1).returncode
    finish(k2)
    h.wait(cid, begun_and_idle)
    check(made.returncode == 0 and f"Made task {cid}" in made.stdout and "Starts when “report” is finished" in made.stdout
          and wrong.returncode == 2 and "waiting for other tasks to be finished" in listed and waited == 4,
          "workroom task start --after makes one, says what it waits for, and a wait for it goes on", str([made.stdout, made.stderr, wrong.stderr, waited]))

    # A project's coordinator: what it makes waits and starts by itself; it is told once of one that will not start.
    lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make"})["task"]
    h.wait(lead, idle)

    def wr(name, args=None):
        h.wait(lead, idle)
        had = len(says(h.task(lead)))
        h.prompt(lead, f"wr {name} " + json.dumps(args or {}))
        return " ".join(says(answer_all(h, lead))[had:])

    named = lambda title: until(lambda: next((t for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == title), None), f"the task {title}")
    u = writes("base")
    said = wr("start_task", {"title": "Builds on it", "prompt": "say on-it", "after": [u]})
    t1 = named("Builds on it")["id"]
    status = wr("project_status")
    elsewhere = wr("start_task", {"title": "No", "prompt": "say no", "after": [other]})
    check(f"Made task {t1}" in said and "Starts when “base” is finished" in said and "do not start it again" in said and not begun(t1)
          and "Starts when “base” is finished" in status and "Made task" not in elsewhere,
          "a coordinator makes a task that waits for others of its project, and sees that it waits", json.dumps([said, elsewhere])[:900])
    h.wait(u, idle)
    h.ok("POST", f"/api/tasks/{u}/discard")
    told = lambda: [x for x in h.ok("GET", f"/api/tasks/{lead}/messages")["messages"] if "“base” was discarded" in x["text"]]
    until(told, "the coordinator to hear of it")
    time.sleep(2)
    check(len(told()) == 1 and told()[0]["text"].count("does not start by itself") == 1 and not begun(t1), "it hears once that the task does not start", json.dumps(told())[:900])
    h.wait(lead, idle)
    h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "propose"})
    u2 = writes("base2")
    wr("start_task", {"title": "Proposed", "prompt": "say proposed", "after": [u2]})
    prop = next(x for x in h.ok("GET", "/api/state")["proposals"] if x["title"] == "Proposed")
    s, _ = h.call("POST", f"/api/proposals/{prop['id']}/accept", {"project_id": p2})
    took = h.ok("POST", f"/api/proposals/{prop['id']}/accept", {"project_id": p})
    held = line(took["task"])
    finish(u2)
    check(prop["chosen"]["after"] == [u2] and s == 409 and took["started"] == "after" and held["words"] == "Starts when “base2” is finished" and "base2.txt" in files(took["task"]),
          "one it may only propose keeps what it starts after, for the person's Start", json.dumps([prop["chosen"], took, held]))
