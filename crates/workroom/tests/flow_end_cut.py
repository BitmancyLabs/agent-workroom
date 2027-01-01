"""The flow check's `end_cut` part, in Workrooms of its own: `flow.py WORKROOM --only end_cut` runs it alone.
What the parts share is in flowlib.py."""
import signal, time
from flowlib import check, idle, new_repo, until, Workroom


# fits: crates/workroom/src/engine/actions/between.rs crates/workroom/src/engine/stopping.rs crates/workroom/src/engine/turn/finish.rs crates/workroom/src/engine/turn/after.rs
# seconds: 25
def end_cut(base, others):
    """Workroom is told to stop in the moment after a plain task's turn has ended and before what follows it is done: it
    does that first. A turn its account's limit cut goes on after the reset. One that is done is checked, and the bell
    tells of it. Each of that as with no stop, and once."""
    for stops in (False, True):
        how = "a stop right after its end" if stops else "no stop"
        ended = base / f"ec-ended-{stops}"
        h = Workroom(base / f"h-ec-{stops}", {"WORKROOM_TEST_ENDED_HOLD": str(ended)}).start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-ec-{stops}"))})["id"]
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": "test -f a.txt"})

        def ends(prompt):
            """A task whose turn ends, and where it `stops`, Workroom right after it."""
            if stops:
                ended.write_text("")
            t = h.new_task(p, prompt, title="Ends as Workroom does", start=True)
            if stops:
                until(lambda: ended.read_text() == "waits", "the turn's end to be held", secs=30, every=0.02)
                h.proc.send_signal(signal.SIGTERM)
                time.sleep(0.5)
                check(h.proc.poll() is None, "a stop waits for what follows a turn that is over")
                ended.unlink()
                h.proc.wait(timeout=20)
                h.start()
            return t
        checks = lambda v: [e["data"]["state"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]
        bell = lambda t: [x for x in h.ok("GET", "/api/notices")["notices"] if t in (x.get("task_id"), x.get("task"))]

        t = ends("writenow a.txt ok\nsay done")
        until(lambda: bell(t) and checks(h.task(t)) == ["passed"], "the check and the bell", secs=30)
        t2 = ends("limit 7200\nwritenow after.txt ok")
        v = h.wait(t2, lambda v: idle(v) and v["turns"] and (v["task"]["waits"] or {}).get("for") == "limit")
        rests = [a["id"] for a in h.ok("GET", "/api/accounts")["accounts"] if a["resting_until"]]
        check(len(rests) == 1 and len(v["turns"]) == 1 and not bell(t2),
              f"a turn its account's limit cut waits for the reset ({how})", (v["turns"][-1]["state"], v["task"]["note"], rests, bell(t2)))
        h.kill(signal.SIGTERM)
        h.start()
        v = h.wait(t, idle)
        check(len(bell(t)) == 1 and checks(v) == ["passed"] and len(v["turns"]) == 1 and v["turns"][0]["state"] == "done",
              f"a turn that is done is checked and told of, once ({how})", (bell(t), checks(v), v["turns"]))
        h.kill(signal.SIGTERM)
