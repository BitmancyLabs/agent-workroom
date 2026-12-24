"""The flow check's `busy_database` part, in a Workroom of its own: `flow.py WORKROOM --only busy_database` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/store/src/giving_way.rs crates/workroom/src/engine/saved.rs crates/workroom/src/engine/turn/finish.rs
import contextlib, pathlib, sqlite3, threading, time
from flowlib import check, idle, new_repo, Workroom

# Longer than the five seconds after which a write once gave up.
HELD = 8


@contextlib.contextmanager
def held(home):
    """Another program holds the database, as a write does that waits for a slow disk."""
    c = sqlite3.connect(home / "workroom.db", timeout=20, isolation_level=None, check_same_thread=False)
    c.execute("BEGIN IMMEDIATE")
    let_go = threading.Timer(HELD, lambda: c.execute("ROLLBACK"))
    let_go.start()
    try:
        yield
    finally:
        let_go.join(); c.close()


def sql(home, text):
    c = sqlite3.connect(home / "workroom.db", timeout=20, isolation_level=None)
    try: c.execute(text)
    finally: c.close()


# seconds: 30
def busy_database(base, others):
    """While something else holds the database for a while, what a person asks for waits and is done, and the end of a
    turn is not lost."""
    home = base / "h-busy"
    h = Workroom(home).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "busy"))})
    with held(home):
        answer = []
        asks = threading.Thread(target=lambda: answer.append(
            h.call("POST", "/api/tasks", {"project_id": p["id"], "title": "Waits", "prompt": "writenow a.txt one"})))
        asks.start()
        time.sleep(1)
        waits = not answer
        status, _ = h.call("GET", "/api/health")
        check(waits and not answer and status == 200, "the health check answers while a write waits", f"{status}, {str(answer)[:300]}")
        asks.join()
    check(answer[0][0] == 200, "a new task waits for a busy database and is made", str(answer)[:300])
    t = h.new_task(p, "sleep 2\nwritenow b.txt two", title="Ends", mode="accept-edits", start=True)
    h.wait(t, lambda v: v["task"]["state"] == "working" and v["turns"])
    with held(home):
        pass
    v = h.wait(t, idle)
    check(v["turns"][-1]["state"] == "done" and v["turns"][-1]["commit_sha"], "a turn that ends while the database is busy is saved as done, with its work", str(v["turns"][-1]))
    c = h.ok("GET", "/api/health")["checks"]["work:saved"][0]
    check(c["status"] == "pass", "and nothing is left that is not saved", str(c))

    # The end of a turn that a finished task was only asked something in is late: a message sent meanwhile is not undone.
    s, r = h.finish(t)
    check(s == 200, "the task is finished", str(r)[:300])
    sql(home, "CREATE TRIGGER held_back BEFORE UPDATE OF state ON tasks WHEN NEW.state = 'merged' BEGIN SELECT RAISE(ABORT, 'database is locked'); END")
    h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "say it is merged"})
    for _ in range(600):
        c = h.ok("GET", "/api/health")["checks"]["work:saved"][0]
        if c["status"] != "pass": break
        time.sleep(0.1)
    check("is not saved yet" in c.get("words", ""), "the health check names what is not saved", str(c))
    h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "writenow c.txt three\nsleep 3\nwritenow d.txt four"})
    sql(home, "DROP TRIGGER held_back")
    v = h.wait(t, lambda v: idle(v) and "four" in str(v["turns"][-1]["prompt"]))
    there = [(pathlib.Path(v["task"]["worktree"]) / f).exists() for f in ("c.txt", "d.txt")]
    check(v["turns"][-1]["state"] == "done" and all(there), "a message sent before the end was saved keeps its turn and its work", f"{there} {v['turns'][-1]}")
