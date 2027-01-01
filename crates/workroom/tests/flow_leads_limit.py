"""The flow check's `leads_limit` part, in a Workroom of its own: `flow.py WORKROOM --only leads_limit` runs it alone.
What the parts share is in flowlib.py."""
import contextlib, json, signal, sqlite3
from flowlib import check, idle, new_repo, until, Workroom


# fits: crates/workroom/src/engine/leads.rs
# seconds: 25
def leads_limit(base, others):
    """News that waits because a coordinator's starts for the day are used up starts it once they are not, by itself and
    with nothing lost: after a restart (which is also how one stuck in an older Workroom goes on) and without one. The
    limit holds all the while."""
    h = Workroom(base / "h-leads-limit", {"WORKROOM_TEST_LEAD_SETTLE_MS": "200"}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-leads-limit"))})["id"]
    titles = ["First", "Second", "Third", "Fourth"]
    tasks = {t: h.new_task(p, "say hello", title=f"{t} item") for t in titles}
    lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "wakes": 1})["task"]
    h.wait(lead, idle)
    # As if the coordinator had started them: news of other tasks starts nobody.
    with contextlib.closing(sqlite3.connect(h.home / "workroom.db", timeout=10)) as con:
        con.execute("UPDATE tasks SET source = ? WHERE lead_of = 0", (f"lead:{lead}",)); con.commit()

    def news():
        return [m for m in h.ok("GET", f"/api/tasks/{lead}/messages")["messages"] if m["from_actor"] in ("lead:news", "lead:note")]

    def ends(title):
        h.ok("POST", f"/api/tasks/{tasks[title]}/discard")
        until(lambda: any(f"{title} item" in m["text"] for m in news()), f"the news of {title}")

    def told(title):
        return any(f"{title} item" in m["text"] and m["state"] == "delivered" for m in news())

    def a_day_later():
        """The starts so far were more than a day ago: what a day that passes does to them."""
        with contextlib.closing(sqlite3.connect(h.home / "workroom.db", timeout=10)) as con:
            con.execute("UPDATE messages SET delivered_ts = delivered_ts - 90000 WHERE delivered_ts > 0"); con.commit()

    wakes = lambda: len(h.entries("lead.wake"))

    def started(n, what):
        """The coordinator's start number n by news, and the end of its turn. The news says that it was given a moment
        before its turn is there; the record says so once it is."""
        until(lambda: wakes() >= n, what)
        h.wait(lead, idle)

    ends("First")
    started(1, "the day's one start")
    ends("Second")
    until(lambda: h.entries("lead.capped"), "the limit to hold the news")
    ends("Third")
    held = news()[-1]
    check(wakes() == 1 and held["state"] == "waiting" and "Second item" in held["text"] and "Third item" in held["text"],
          "past the day's limit news is gathered and starts nothing", json.dumps(held)[:600])

    h.kill(signal.SIGTERM)
    a_day_later()
    h.start()
    started(2, "the held news to start the coordinator after the restart")
    check(wakes() == 2 and told("Second") and told("Third"),"a day later, across a restart, all the news that waited starts it once, with nothing new said")

    ends("Fourth")
    until(lambda: len(h.entries("lead.capped")) == 2, "the limit to hold again")
    check(wakes() == 2 and not told("Fourth"), "a start by news that had waited counts: the limit holds")
    a_day_later()
    started(3, "the held news to start the coordinator with no restart")
    check(wakes() == 3 and told("Fourth"),"and with no restart, it is started as soon as the limit allows it again")
