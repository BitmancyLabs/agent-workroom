"""The flow check's `archive` part, in a Workroom of its own: `flow.py WORKROOM --only archive` runs it alone.
What the parts share is in flowlib.py."""
import pathlib
from flowlib import answer_all, check, idle, new_repo, record_of, until, Workroom


# seconds: 4
def archive(base, others):
    """Archive takes a task out of its project's list in the sidebar and changes nothing else: a turn that runs goes
    on, the work copy stays, the record says who did it. Archive with `archived: false` brings it back, and so does a
    message from the person."""
    home, repo = base / "h-archive", new_repo(base / "repo-archive")
    h = Workroom(home).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    def archived_ts(t):
        return next(x for x in h.ok("GET", "/api/state")["tasks"] if x["id"] == t)["archived_ts"]

    t = h.new_task(project, "sleep 3\nwrite kept.txt kept\nsay slept", title="Archived while it runs", mode="accept-edits", start=True)
    h.wait(t, lambda v: v["task"]["state"] == "working")
    got = h.ok("POST", f"/api/tasks/{t}/archive", {})
    check(got["archived"] is True and archived_ts(t) > 0 and h.task(t)["task"]["state"] == "working",
          "a task is archived while its turn runs, and the turn goes on", str(got))
    # The stand-in asks before it writes, as Claude Code does for a file it is not told it may edit: say yes.
    v = answer_all(h, t)
    wt = pathlib.Path(v["task"]["worktree"])
    check(archived_ts(t) > 0 and v["task"]["state"] not in ("discarded", "merged") and (wt / "kept.txt").is_file(),
          "an archived task keeps its state and its work copy, with what the turn wrote", f"{v['task']['state']} {wt}")
    again = h.ok("POST", f"/api/tasks/{t}/archive", {"archived": True})
    check(again["archived"] is True and len(record_of(h, t, "task.archive")) == 1,
          "archiving an archived task again changes nothing and writes no second entry")
    entry = h.entries("task.archive", task=t)[0]
    check(entry["actor"] == "person", "the record says the person archived it", str(entry))

    h.ok("POST", f"/api/tasks/{t}/archive", {"archived": False})
    check(archived_ts(t) == 0 and len(record_of(h, t, "task.unarchive")) == 1,
          "Unarchive brings it back to the list, and the record says so")

    h.ok("POST", f"/api/tasks/{t}/archive", {})
    h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say back again"})
    until(lambda: archived_ts(t) == 0, "a message to bring the task back", secs=10)
    check(len(record_of(h, t, "task.unarchive")) == 2 and record_of(h, t, "task.unarchive")[-1].get("because") == "message",
          "a message from the person brings an archived task back to the list, and the record says that was why")
    h.wait(t, lambda v: idle(v) and len(v["turns"]) >= 2)

    status, _ = h.call("POST", "/api/tasks/99999/archive", {})
    check(status == 404, "a task that is not there is not archived", str(status))

    # Only true or false: the word "false" is not read as true.
    bad = [h.call("POST", f"/api/tasks/{t}/archive", {"archived": x})[0] for x in ("false", 0, 1, [], {})]
    check(bad == [400] * 5 and archived_ts(t) == 0, "archived takes only true or false; anything else is refused and changes nothing", str(bad))

    # Requests at once make one change and one entry in the record.
    import concurrent.futures
    lone = h.new_task(project, "say lone", title="Archived twice at once")
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        codes = list(pool.map(lambda _: h.call("POST", f"/api/tasks/{lone}/archive", {"archived": True})[0], range(8)))
    check(codes == [200] * 8 and archived_ts(lone) > 0 and len(record_of(h, lone, "task.archive")) == 1,
          "eight archives at once make one change and one entry in the record", f"{codes} {len(record_of(h, lone, 'task.archive'))}")

    # A quick chat can be archived now, and a message brings it back; its files stay.
    chat = h.ok("POST", "/api/chats", {"prompt": "writenow note.txt kept\nsay hi"})["id"]
    cv = h.wait(chat, idle)
    c_wt, c_state = pathlib.Path(cv["task"]["worktree"]), cv["task"]["state"]
    c_got = h.ok("POST", f"/api/tasks/{chat}/archive", {})
    check(c_got["archived"] is True and archived_ts(chat) > 0 and len(record_of(h, chat, "task.archive")) == 1
          and h.task(chat)["task"]["state"] == c_state and (c_wt / "note.txt").is_file(),
          "a quick chat is archived, keeps its state and its file, and the record has one entry", f"{c_got} {c_state}")
    h.ok("POST", f"/api/tasks/{chat}/prompt", {"text": "say back"})
    until(lambda: archived_ts(chat) == 0, "a message to bring the chat back", secs=10)
    check(len(record_of(h, chat, "task.unarchive")) == 1 and record_of(h, chat, "task.unarchive")[-1].get("because") == "message",
          "a message from the person brings an archived quick chat back, and the record says that was why")
    h.wait(chat, lambda v: idle(v) and len(v["turns"]) >= 2)

    # A project's coordinator, a team chat's agent chat and a discarded task stay refused (409), with no record entry.
    lead = h.ok("POST", f"/api/projects/{project}/coordinator", {"on": True, "may": "make"})["task"]
    h.ok("POST", "/api/orgs/default/agents", {"name": "Alpha", "kind": "claude"})
    h.ok("POST", "/api/orgs/default/agents", {"name": "Beta", "kind": "claude"})
    room_chat = h.ok("POST", "/api/rooms", {"agents": ["alpha", "beta"], "name": "Room"})["agents"][0]["task"]
    lead_err = "this is a project's coordinator: archive the project, or turn its coordinator off"
    room_err = "this chat is an agent's in a team chat, and is listed with it"
    l_res = [h.call("POST", f"/api/tasks/{lead}/archive", body) for body in ({}, {"archived": False})]
    r_res = [h.call("POST", f"/api/tasks/{room_chat}/archive", body) for body in ({}, {"archived": False})]
    gone = h.new_task(project, "say gone", title="Discarded first")
    h.ok("POST", f"/api/tasks/{gone}/discard")
    d_status, _ = h.call("POST", f"/api/tasks/{gone}/archive", {})
    check(all(s == 409 and b.get("error") == lead_err for s, b in l_res)
          and all(s == 409 and b.get("error") == room_err for s, b in r_res) and d_status == 409
          and not any(record_of(h, x, act) for x in (lead, room_chat) for act in ("task.archive", "task.unarchive"))
          and not record_of(h, gone, "task.archive"),
          "a coordinator, a team chat's agent chat and a discarded task are refused 409, with nothing in the record",
          f"{l_res} {r_res} {d_status}")
