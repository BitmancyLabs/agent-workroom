"""The flow check's `record_waits` part, in a Workroom of its own: `flow.py WORKROOM --only record_waits` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/recorder* crates/workroom/src/page_reads.rs crates/ledger/src/waiting.rs
import json, sqlite3, subprocess, threading, time
from flowlib import check, new_repo, until, Workroom, WORKROOM


# seconds: 6
def record_waits(base, others):
    """A step that happened while the record cannot be written waits beside it, through a kill too, and goes in by
    itself with when it happened; one that is asked first is refused meanwhile, and the page and `record verify` say
    how many wait."""
    home, repo = base / "h-record-waits", new_repo(base / "repo-record-waits")
    # No daily backup, which is made seconds after a start and is a step too: it would wait with the ones counted here.
    h = Workroom(home, {"WORKROOM_BACKUP_KEEP": "0"}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    a, b, c = (h.new_task(project, "say hi", title=t) for t in ("One", "Two", "Three"))
    kept = home / "record" / "waiting.ndjson"

    def refuse(on):
        h.holds_record_back = on
        # The record's own table takes nothing while this is there, as when the database stays locked at that moment;
        # Workroom's other tables go on, so that a step can happen.
        with sqlite3.connect(home / "workroom.db", timeout=20) as db:
            db.execute("CREATE TRIGGER busy BEFORE INSERT ON ledger_intent BEGIN SELECT RAISE(FAIL, 'database is locked'); END"
                       if on else "DROP TRIGGER busy")

    def verify():
        r = subprocess.run([WORKROOM, "record", "verify", "--home", str(home), "--json"], capture_output=True, text=True)
        return r.returncode, json.loads(r.stdout)

    refuse(True)
    for t in (a, b):
        check(h.call("POST", f"/api/tasks/{t}/archive", {})[0] == 200, "a step whose entry has to wait still happens")
    status, said = h.call("POST", "/api/tasks", {"project_id": project, "prompt": "say no", "title": "Refused"})
    check(status == 500 and "wait to be written" in str(said) and not any(t["title"] == "Refused" for t in h.ok("GET", "/api/state")["tasks"]),
          "a step that is asked first is refused, and does not happen", f"{status} {said}")
    seen = h.ok("GET", "/api/record/verify")
    check(seen["ok"] and seen["waiting"]["steps"] == 2 and "2 steps that happened are not in the record yet" in seen["check"]["words"]
          and seen["check"]["status"] == "warn", "the page is told how many steps wait", str(seen))
    code, r = verify()
    check(code == 0 and r["ok"] and r["waiting"] == 2 and kept.stat().st_mode & 0o777 == 0o600,
          "`workroom record verify` says so too, and nobody else can read where they wait", str(r))
    check(not h.entries("task.archive"), "neither is in the record yet")

    refuse(False)
    until(lambda: len(h.entries("task.archive")) == 2, "the steps to go in by themselves", 20, 0.1)
    got = h.entries("task.archive", late=True)
    check([e["subject"] for e in got] == [f"task/{a}", f"task/{b}"]
          and all(e["detail"]["late"]["happened"] <= e["ts"] for e in got) and not kept.exists(),
          "they go in in the order they happened, each with when that was, and nothing waits any more", str(got))

    refuse(True)
    h.ok("POST", f"/api/tasks/{c}/archive", {})
    check(kept.exists(), "another step waits on the disk")
    h.kill()
    refuse(False)
    h.start()
    all_of = h.entries()
    names = [e["action"] for e in all_of]
    last = len(names) - 1 - names[::-1].index("task.archive")
    check(names.count("task.archive") == 3 and names[last + 1] == "workroom.start" and names.count("workroom.start") == 2,
          "killed meanwhile, Workroom writes it once at its next start, before that start's own entry", str(names))
    code, r = verify()
    check(code == 0 and r["waiting"] == 0, "and the record checks out", str(r))

    # Another program holds the whole database, and a change of the person's waits for it: what is open on the page is
    # still answered.
    db = sqlite3.connect(home / "workroom.db", timeout=20, isolation_level=None)
    db.execute("BEGIN IMMEDIATE")
    got = []
    change = threading.Thread(target=lambda: got.append(h.call("POST", f"/api/tasks/{a}/archive", {"archived": False})[0]))
    change.start()
    time.sleep(0.5)
    began = time.time()
    shown = len(h.ok("GET", "/api/state")["tasks"]), h.task(a)["task"]["title"]
    took = time.time() - began
    check(change.is_alive() and shown == (3, "One") and took < 2, "the page's answers do not wait for a change that waits for the database",
          f"{shown} in {took:.1f} s")
    db.execute("ROLLBACK")
    change.join()
    check(got == [200], "and the change goes through once the database is free", str(got))
