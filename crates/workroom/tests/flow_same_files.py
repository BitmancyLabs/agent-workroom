"""The flow check's `same_files` part, in a Workroom of its own: `flow.py WORKROOM --only same_files` runs it alone.
What the parts share is in flowlib.py."""
import json, time
from flowlib import answer_all, check, idle, new_repo, says, step_yaml, until, workflow_yaml, Workroom


# seconds: 40
def same_files(base, others):
    """Two open tasks that change the same file: said once in both conversations and to each agent at its next turn, and
    shown beside the changes. Not for files a command writes, not to an agent that can't see the other task (nor where it
    reads its own conversation), not to one that only reads in its step, and not where the project turned it off. What a task changes, and is to change, is in list_peers and project_status, and a
    coordinator that makes a task hears which open tasks change the same."""
    h = Workroom(base / "h-same", {"WORKROOM_TEST_LEAD_SETTLE_MS": "500"}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-same"))})["id"]
    p2 = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-same-2"))})["id"]
    notes = lambda t: [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note" and "Nothing is held up" in e["data"].get("text", "")]
    shown = lambda t: h.task(t)["task"]["same_files"]

    def turn(t, text):
        had = len(h.task(t)["turns"])
        h.prompt(t, text)
        return says(h.wait(t, lambda v: idle(v) and len(v["turns"]) > had))

    def writes(title, *files, project=p, **more):
        """A task that has written these files and rests."""
        t = h.new_task(project, "\n".join(f"writenow {f} {title}" for f in files), start=True, title=title, mode="accept-edits", **more)
        h.wait(t, lambda v: idle(v) and v["turns"])
        return t

    # The second of the two brings it to light; each hears it, once.
    a = writes("Prices", "prices.txt", "a.txt")
    alone = (shown(a), notes(a))
    b = writes("Offer", "prices.txt", "b.txt")
    until(lambda: notes(a) and notes(b), "both conversations to say so")
    check(alone == ([], []) and notes(a) == ["“Offer” has changed prices.txt too. Nothing is held up: the two changes come together when both tasks are finished."]
          and len(notes(b)) == 1 and "“Prices” has changed prices.txt too" in notes(b)[0],
          "two open tasks that changed the same file: both conversations say so", json.dumps([alone, notes(a), notes(b)]))
    check(shown(a) == [{"task": b, "title": "Offer", "files": ["prices.txt"], "count": 1}] and shown(b)[0]["task"] == a, "it stands beside each one's changes", json.dumps([shown(a), shown(b)]))
    first, second = turn(a, "told")[-1], turn(a, "told")[-1]
    check(f"task {b} “Offer”: prices.txt" in first and "a.txt" not in first and "Other open tasks" not in second and len(h.task(a)["turns"]) == 3 and len(h.task(b)["turns"]) == 1,
          "an agent is told at the start of its next turn, once, and no turn starts for it", json.dumps([first, second]))
    turn(b, "writenow b.txt more")
    time.sleep(1)
    check(len(notes(a)) == 1 and len(notes(b)) == 1, "the same file is not said again", json.dumps([notes(a), notes(b)]))
    turn(b, "writenow a.txt also")
    until(lambda: len(notes(a)) == 2, "the next file to be said")
    check("changed a.txt too" in notes(a)[1] and shown(a)[0]["files"] == ["a.txt", "prices.txt"], "another file they come to share is", json.dumps([notes(a), shown(a)]))

    # list_peers: what each has changed and is to change, for the caller's own project.
    c = h.new_task(p, "say c", title="Later", changes=["./plans/", "prices.txt"])
    peers = {x["item"]: x for x in json.loads(turn(b, "wr list_peers {}")[-1].partition("workroom said: ")[2])["peers"]}
    check(peers[a]["changed"] == ["a.txt", "prices.txt"] and peers[c]["will_change"] == ["plans", "prices.txt"] and "changed" not in peers[c],
          "list_peers says what each has changed and is to change", json.dumps(peers))
    bad = [h.call("POST", "/api/tasks", {"project_id": p, "prompt": "x", "title": "No", "changes": x})[0] for x in (["../else"], ["/etc"], "prices.txt", ["a"] + [f"{n}" for n in range(10)])]
    check(bad == [400] * 4, "what is no place in the project is refused", str(bad))

    # Finished: it is no open task any more, so nothing is shown.
    s, said = h.finish(a)
    check(s == 200 and shown(b) == [], "once one of them is finished the other shows nothing", json.dumps([said, shown(b)])[:600])

    # An agent that can't see the other task in list_peers is not told its files; the person still is.
    h.ok("POST", "/api/settings", {"key": "messages.reach", "value": "off"})
    d = writes("Quiet", "b.txt")
    until(lambda: notes(d), "the person to be told")
    unseen = turn(d, "told")[-1]
    # Nor does it find them in its own conversation, where the person reads them.
    tool = lambda name, args: turn(d, f"wr {name} " + json.dumps(args))[-1].partition("workroom said: ")[2]
    # (Its own request to search is a hit too: only Workroom's lines count here.)
    own = lambda: [tool("read_session", {"item": d}), " ".join(x["words"] for x in json.loads(tool("search_sessions", {"query": "has changed b.txt", "item": d}))["hits"] if x["kind"] == "note")]

    def set_to(key, value):
        h.ok("POST", "/api/settings", {"key": key, "value": value})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

    set_to("sessions.reach", "family")
    narrow = own()
    set_to("sessions.reach", "project")
    wide = own()
    check("the person wrote: writenow b.txt Quiet" in narrow[0] and "Offer" not in narrow[0] and narrow[1] == ""
          and all("“Offer” has changed b.txt too" in x for x in wide),
          "an agent that may not read the other task doesn't find its name and files in its own conversation; one that may does", json.dumps([narrow, wide])[:3000])
    set_to("messages.reach", "project")
    seen = turn(d, "told")[-1]
    check("Other open tasks" not in unseen and f"task {b} “Offer”: b.txt" in seen, "an agent hears only of tasks it may see", json.dumps([unseen, seen]))

    # A turn that only reads is not the one that changes the files: the word waits for the turn that does.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("looked-over", "work", step_yaml("work", "Work", "active"),
                                                                      step_yaml("look", "Look", "waiting", access="read"), step_yaml("end", "End", "done"))})
    k = writes("Looked over", "b.txt", workflow="looked-over")
    until(lambda: notes(k), "the person to be told")
    h.move(k, "look")
    reads = turn(k, "told")[-1]
    h.move(k, "work")
    changes = turn(k, "told")[-1]
    check("Other open tasks" not in reads and f"task {b} “Offer”: b.txt" in changes, "a turn that only reads isn't told, and doesn't use up the word", json.dumps([reads, changes]))

    # Files a command writes are left out, and a project can turn the word off.
    h.ok("POST", f"/api/projects/{p2}/made-files", {"files": "built", "command": "true"})
    e, f = writes("One", "built/x.txt", "one.txt", project=p2), writes("Two", "built/x.txt", "two.txt", project=p2)
    time.sleep(1)
    check(not notes(e) and shown(f) == [], "files a command writes are left out", json.dumps([notes(e), shown(f)]))
    row = h.ok("POST", f"/api/projects/{p2}/same-files", {"on": False})
    turn(f, "writenow one.txt two")
    time.sleep(1)
    check(row["same_files"] == 0 and not notes(e) and shown(f) == [] and h.entries("project.same_files")[-1]["detail"]["on"] == "off"
          and h.call("POST", f"/api/projects/{p2}/same-files", {})[0] == 400,
          "with the word turned off in the project nothing is said", json.dumps([row.get("same_files"), notes(e), shown(f)]))

    # A coordinator sees who changes what, hears of an overlap when it makes a task, and is told when one turns up.
    lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make"})["task"]
    h.wait(lead, idle)

    def wr(name, args=None):
        h.wait(lead, idle)
        had = len(says(h.task(lead)))
        h.prompt(lead, f"wr {name} " + json.dumps(args or {}))
        return " ".join(says(answer_all(h, lead))[had:])

    named = lambda title: until(lambda: next((t for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == title), None), f"the task {title}")["id"]
    status = wr("project_status")
    check("is to change plans and prices.txt" in status and "has changed a.txt, b.txt and prices.txt" in status, "project_status says who changes what", status[:1500])
    said = wr("start_task", {"title": "Plans", "prompt": "say plans", "changes": ["plans/2027.txt"]})
    waits = wr("start_task", {"title": "Plans after", "prompt": "say plans", "changes": ["plans/2027.txt"], "after": [c, named("Plans")]})
    free = wr("start_task", {"title": "Free", "prompt": "say free", "changes": ["free.txt"]})
    check(f"task {c} “Later” (plans)" in said and "start_task's after" in said and "Made task" in waits and "other open tasks change too" not in waits and "other open tasks change too" not in free,
          "a coordinator that makes a task hears which open ones change the same", json.dumps([said, waits, free])[:1500])
    g = named("Free")
    h.wait(g, idle)
    h.prompt(g, "writenow b.txt free")
    answer_all(h, g)
    told = lambda: [x for x in h.ok("GET", f"/api/tasks/{lead}/messages")["messages"] if "have both changed b.txt" in x["text"]]
    until(told, "the coordinator to hear of it")
    check(f"Task {g} “Free”: it and task" in told()[0]["text"], "it is told when a task of its own and another change the same file", json.dumps(told())[:900])
