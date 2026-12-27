"""The flow check's parts about a turn that goes on by itself and is put off, each in a Workroom of its own: `flow.py
WORKROOM --only put_off` runs the first alone. What the parts share is in flowlib.py."""
import signal, time
from flow_account_fallback import two_accounts
from flow_account_limits import Clocked, HOUR, MARGIN
from flowlib import check, idle, record_of, says, until

SLOW = "sleepfirst 120\nsay went on"


def notes(v):
    return [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]


def waiting(v):
    """The lines that say what the next turn waits for."""
    return [n for n in notes(v) if "Its next turn starts by itself at" in n or "“Before you start” waits" in n]


def running(h, project, title, asks=SLOW):
    t = h.new_task(project, asks, title=title, start=True)
    h.wait(t, says)
    return t


def again(h):
    h.kill(signal.SIGTERM)
    h.start()


# fits: crates/workroom/src/engine/rest.rs crates/workroom/src/engine/waits.rs
# seconds: 20
def put_off(base, others):
    """Turns that a restart cut say in the conversation, once, that their account rests and until when, or that "Before
    you start" waits: in the words of the task's state, also after another restart. One that goes on at once does not."""
    try:
        w = Clocked(base, others, "putoff")
        h = w.h
        once = running(h, w.project, "Goes on at once")
        again(h)
        v = h.wait(once, lambda v: idle(v) and len(v["turns"]) == 2)
        check("went on" in says(v) and not waiting(v), "a cut turn that goes on at once says nothing of waiting", str(notes(v)))

        cut = [running(h, w.project, name) for name in ("One", "Two")]
        limited = h.new_task(w.project, f"limit {2 * HOUR}\nsay after it", title="Cut by the limit", start=True)
        h.wait(limited, lambda v: idle(v) and v["turns"])
        reset = record_of(h, limited, "account.rest")[0]["until"]
        again(h)
        for t in cut:
            v = h.wait(t, waiting)
            check(waiting(v) == [v["task"]["waits"]["why"]] and v["task"]["waits"]["at"] == reset + MARGIN,
                  "each turn a restart cut whose account rests says so and until when, as the task's state does", str([notes(v), v["task"]["waits"]]))
        again(h)
        time.sleep(3)  # more than one look at the clock: give a second line that must NOT come the time to show
        check([len(waiting(h.task(t))) for t in cut] == [1, 1], "after another restart it is still said once", str([notes(h.task(t)) for t in cut]))
        w.move_to(reset + MARGIN)
        for t in cut:
            v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
            check("went on" in says(v) and len(waiting(v)) == 1, "after the reset it goes on", str(notes(v)))
        v = h.wait(limited, lambda v: idle(v) and len(v["turns"]) == 2)
        check(sum("reached its usage limit" in n for n in notes(v)) == 1, "a turn the limit cut tells of the limit once", str(notes(v)))

        t = running(h, w.project, "Before you start")
        h.accept, h.env["WORKROOM_RULES_COMMANDS"] = False, "allow"
        again(h)
        w.move_to(int(time.time()) + w.ahead + 120)
        v = h.wait(t, waiting)
        check(waiting(v) == [v["task"]["waits"]["why"]], "with \"Before you start\" to be accepted it says that", str([notes(v), v["task"]["waits"]]))
        again(h)
        time.sleep(3)  # as above
        check(len(waiting(h.task(t))) == 1, "and still once after another restart", str(notes(h.task(t))))
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        check("went on" in says(v), "once it is accepted the turn goes on", str(notes(v)))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of turns that are put off could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")


# fits: crates/workroom/src/engine/rest.rs
# seconds: 10
def put_off_elsewhere(base, others):
    """Where agent.fallback moves the cut turn to another account, nothing is said of waiting for the reset."""
    try:
        h, project = two_accounts(base, "putoff2", others)
        h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
        h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        # The other account begins a new conversation, in which `sleepfirst` would sleep again.
        t = running(h, project, "Moves", "say begun\nwaitfor go\nsay went on")
        limited = h.new_task(project, "limit 600 default sign-in\nsay after it", title="Cut by the limit", start=True)
        h.wait(limited, lambda v: idle(v) and len(v["turns"]) == 2)
        check(h.task(t)["task"]["kind"] != "b", "the turn runs on the account that rests now")
        again(h)
        h.wait(t, lambda v: len(v["turns"]) == 2)
        h.go(t)
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        until(lambda: record_of(h, t, "task.account_fallback"), "the move to be in the record")
        check(h.task(t)["task"]["kind"] == "b" and not waiting(h.task(t)), "a cut turn that goes on with another account says nothing of a wait",
              str(notes(v)))
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of a cut turn that moves could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
