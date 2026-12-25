"""The flow check's `tries_cut` part, in a Workroom of its own: `flow.py WORKROOM --only tries_cut` runs it alone.
What the parts share is in flowlib.py."""
import json, threading, time
from flowlib import check, idle, new_repo, until, Workroom


# fits: crates/workroom/src/engine/tries.rs crates/workroom/src/engine/attempts.rs
# seconds: 20
def tries_cut(base, others):
    """Attempts at one piece of work over restarts: cut while two work, both go on; cut between the person's choice and
    the discards, the choice stands, the other one starts nothing more and is discarded, and the record says it once."""
    choice, clock, ending = base / "trc-choice", base / "trc-clock", base / "trc-ending"
    clock.write_text("0\n")  # its clock is looked at every second
    h = Workroom(base / "h-trc", {"WORKROOM_TEST_TRIES": "1", "WORKROOM_TEST_AFTER_CHOICE": str(choice), "WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_TEST_KEEP_HOLD": str(ending)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-trc"))})["id"]
    at = f"/api/projects/{p}/tries"
    made = h.ok("POST", at, {"title": "Same work", "prompt": "say on it\nwaitfor go\nwritenow a.txt x", "mode": "accept-edits", "attempts": [{}, {}]})
    n, (a, b) = made["id"], [x["task"] for x in made["attempts"]]
    h.ok("POST", f"{at}/{n}/start")
    running = lambda v: v["turns"] and v["turns"][-1]["state"] == "running"
    for t in (a, b):
        h.wait(t, running)
    h.kill(); h.start()
    for t in (a, b):
        h.wait(t, lambda v: running(v) and len(v["turns"]) == 2)
    view = h.ok("GET", f"{at}/{n}")
    check(view["state"] == "open" and [x["state"] for x in view["attempts"]] == ["working"] * 2 and len({x["base_sha"] for x in view["attempts"]}) == 1,
          "a restart cuts both, and both go on with their work, still two attempts from one commit", json.dumps(view)[:600])

    # The choice, with one still at work; Workroom dies before anything is discarded.
    h.go(a); h.wait(a, idle)
    choice.write_text("")
    def keep():
        try: h.call("POST", f"{at}/{n}/keep", {"task": a})
        except Exception: pass  # Workroom is killed under it
    asking = threading.Thread(target=keep); asking.start()
    until(lambda: choice.read_text() == "waits", "the choice to be written")
    time.sleep(1.5)  # its clock looks too meanwhile, and waits like the request
    view, other, kept = h.ok("GET", f"{at}/{n}"), h.task(b)["task"]["state"], h.entries("try.keep")
    check(view["state"] == "kept" and view["kept_task"] == a and other == "working" and kept == [],
          "the choice is written before the other is stopped", json.dumps([view["state"], view["kept_task"], other, kept])[:600])
    h.kill(); asking.join(); choice.unlink(); h.start()
    until(lambda: h.task(b)["task"]["state"] == "discarded", "the other to be discarded after the restart")
    until(lambda: h.entries("try.keep"), "the choice in the record")
    view, kept = h.ok("GET", f"{at}/{n}"), h.entries("try.keep")
    check(view["state"] == "kept" and view["kept_task"] == a and h.task(a)["task"]["state"] == "idle" and len(kept) == 1 and kept[0]["actor"] == "person"
          and len(h.task(b)["turns"]) == 2,
          "after the restart the choice stands: the other starts no more turns and is discarded, and the record has it once, as the person's", json.dumps([view, kept])[:900])
    s, said = h.finish(a)
    until(lambda: h.task(a)["task"]["state"] == "merged", "the kept one to be finished")
    check(s == 200, "and the kept one is finished", str(said))

    # A turn that takes long to bring its work back is stopped once, however often the clock looks meanwhile.
    made = h.ok("POST", at, {"title": "Same work", "prompt": "say on it\nwaitfor go\nwritenow b.txt x", "mode": "accept-edits", "attempts": [{}, {}]})
    n, (a, b) = made["id"], [x["task"] for x in made["attempts"]]
    h.ok("POST", f"{at}/{n}/start")
    for t in (a, b):
        h.wait(t, running)
    h.go(a); h.wait(a, idle)
    ending.write_text("")
    h.ok("POST", f"{at}/{n}/keep", {"task": a})
    until(lambda: ending.read_text() == "waits", "the stopped turn to end")
    time.sleep(3)
    ending.unlink()
    until(lambda: h.task(b)["task"]["state"] == "discarded", "the other to be discarded once its turn has ended")
    stops = [e for e in h.entries("session.stop") if e["subject"] == f"task/{b}"]
    check(len(stops) == 1, "a turn that ends slowly is stopped once, and then discarded", str(len(stops)))
