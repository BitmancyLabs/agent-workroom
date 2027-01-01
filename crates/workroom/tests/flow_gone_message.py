"""The flow check's `gone_message` part, in a Workroom of its own: `flow.py WORKROOM --only gone_message` runs it alone.
What the parts share is in flowlib.py."""
from flowlib import check, idle, new_repo, Workroom


# fits: crates/workroom/src/engine/composer/queue.rs
# seconds: 8
def gone_message(base, others):
    """A page that is a few seconds old presses on a waiting message that has gone: each of its four requests is refused,
    and the message that waits now stays as it was. Also after Workroom was started again."""
    h = Workroom(base / "h-gone").start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-gone"))})["id"]
    t = h.new_task(project, "say ready", title="Gone message", start=True)
    h.wait(t, idle)
    at = f"/api/tasks/{t}/queued"

    def works(until_named):
        """A turn that stands still, so that what is written waits."""
        h.prompt(t, f"waitfor {until_named}")
        h.wait(t, lambda v: v["task"]["state"] == "working")

    def refused(gone, when):
        """The line is empty but for a new message, and the page presses on `gone`."""
        waits = h.prompt(t, "say waits")["queued_now"]
        before = h.task(t)
        said = [h.call("POST", f"{at}/{gone}/{act}", body) for act, body in
                (("now", {}), ("move", {"to": 0}), ("edit", {"text": "say changed"}), ("drop", {}))]
        after = h.task(t)
        check(all(status == 404 and "that message is not waiting any more" in str(body) for status, body in said)
              and after["queued"] == before["queued"] and [m["id"] for m in after["queued"]] == [waits]
              and after["task"]["state"] == "working" and len(after["turns"]) == len(before["turns"]),
              f"a press on a waiting message that has gone is refused, and the one that waits stays as it was{when}",
              f"{gone} {waits} {[status for status, _ in said]} {after['queued']}")
        return waits

    works("go")
    first = h.prompt(t, "say gone")["queued_now"]
    h.ok("POST", f"{at}/{first}/drop")
    second = refused(first, "")
    h.ok("POST", f"{at}/{second}/drop")
    h.go(t)
    h.wait(t, idle)
    h.kill()
    h.start()
    works("again")
    refused(second, ", also after a restart")
    h.go(t, "again")
    h.wait(t, lambda v: idle(v) and not v["queued"])
