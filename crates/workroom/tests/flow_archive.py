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

    # A quick chat is in no project's list; a discarded task has left it already.
    chat = h.ok("POST", "/api/chats", {"prompt": "say hi"})["id"]
    c_status, c_body = h.call("POST", f"/api/tasks/{chat}/archive", {})
    gone = h.new_task(project, "say gone", title="Discarded first")
    h.ok("POST", f"/api/tasks/{gone}/discard")
    d_status, _ = h.call("POST", f"/api/tasks/{gone}/archive", {})
    check(c_status == 400 and "quick chat" in c_body.get("error", "") and d_status == 409
          and not record_of(h, chat, "task.archive") and not record_of(h, gone, "task.archive"),
          "a quick chat and a discarded task are not archived, and the record has no entry for either", f"{c_status} {c_body} {d_status}")
