"""The flow check's `restart_answer` part, in a Workroom of its own: `flow.py WORKROOM --only restart_answer` runs it alone.
What the parts share is in flowlib.py."""
import http.client, threading, time
from flowlib import check, until, Workroom


# fits: crates/workroom/src/api/restart.rs crates/workroom/src/api/mod.rs
# seconds: 8
def restart_answer(base, others):
    """Whoever asks for a restart hears that it is made: Workroom does not replace itself before the answer to that
    request is written and the request has let go. It waits ten seconds in all for that at most; here that limit is
    set long, so that a slow machine does not end what this holds back."""
    # While the first file is there, a request for a restart stops after the route has given its answer and before the
    # answer is written. While the second is there, a restart that is due and finds that answer still owed stops before
    # it waits for it. While the third is there, the request stops once more with its answer written, before it lets go
    # of what it owes. While the fourth is there, the restart stops right before it cuts what runs, with no answer owed
    # or its limit over. Each writes `waits` into its file when it stops.
    held, owed, written, cuts = base / "ra-held", base / "ra-owed", base / "ra-written", base / "ra-cuts"
    try:
        h = Workroom(base / "h-ra", {"WORKROOM_TEST_RESTART_ANSWER_HOLD": str(held), "WORKROOM_TEST_RESTART_OWES_ANSWER": str(owed),
                                     "WORKROOM_TEST_RESTART_ANSWERED_HOLD": str(written), "WORKROOM_TEST_RESTART_CUTS": str(cuts),
                                     "WORKROOM_TEST_RESTART_ANSWER_SECS": "600"}).start(); others.append(h)
        # A request that is held is open meanwhile and is given 30 seconds: the stops stay well under that.
        stops = lambda file: until(lambda: file.read_text() == "waits", f"the Workroom to stop at {file.name}", secs=10, every=0.02)
        run = lambda: h.call("GET", "/api/restart")[1]["run"]
        before = run()
        held.write_text(""); owed.write_text(""); written.write_text(""); cuts.write_text("")
        got = []

        def not_made():
            """What must not happen has no moment to wait for: a restart that did not wait would be made within this look."""
            end = time.time() + 0.5
            while time.time() < end:
                try:
                    if run() != before:
                        return False
                except (OSError, http.client.HTTPException):
                    return False
                time.sleep(0.02)
            return True

        def ask(path):
            try:
                got.append(h.call("POST", path, {"now": True}))
            except (OSError, http.client.HTTPException) as e:
                got.append(repr(e))
        # The path with a stroke at its end is the same request to Workroom, and is owed its answer as well.
        asker = threading.Thread(target=ask, args=("/api/restart/",)); asker.start()
        stops(held)  # the restart is taken, and its answer is not written
        stops(owed)  # the restart is due, and has found that answer owed
        owed.unlink()  # from here it waits for the answer itself
        check(not_made(), "a restart that is due before its answer is written is not made meanwhile")
        check(cuts.read_text() == "", "and nothing is cut for it yet")
        held.unlink()
        asker.join(30)
        answered = lambda: len(got) == 1 and not isinstance(got[0], str) and got[0][0] == 200 and got[0][1].get("restarting") is True
        check(answered(), "whoever asked for it is answered, by the program that took the request", str(got)[:300])
        stops(written)  # the answer is out, and the request has not let go yet
        check(not_made() and cuts.read_text() == "", "nor is it made, or anything cut, between the writing of the answer and the request's end")
        written.unlink()
        # Somebody who asks again once the restart has begun to cut is owed an answer as well, for what is left of the time.
        stops(cuts)
        got.clear(); held.write_text("")
        asker = threading.Thread(target=ask, args=("/api/restart",)); asker.start()
        stops(held)
        cuts.unlink()
        check(not_made(), "a restart that cuts while somebody asks again is not made before that answer is written either")
        held.unlink()
        asker.join(30)
        check(answered(), "and that one is answered as well", str(got)[:300])

        def again():
            try:
                return run() != before
            except (OSError, http.client.HTTPException):
                return False
        until(again, "Workroom to have started again", 30, 0.1)
        check(run() != before, "and with the answer out, Workroom starts again")
    except Exception as e:
        check(False, "the restart_answer part ran to its end", repr(e)[:600])
    finally:
        for file in (held, owed, written, cuts):
            file.unlink(missing_ok=True)
