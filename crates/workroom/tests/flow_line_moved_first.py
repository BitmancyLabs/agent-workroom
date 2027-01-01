"""The flow check's `line_moved_first` part, in a Workroom of its own: `flow.py WORKROOM --only line_moved_first` runs it alone."""
import json, signal
from flow_turn_line import Bench, running
from flowlib import check, idle, says


# fits: crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/turn_line.rs
# seconds: 15
def line_moved_first(base, others):
    """Two messages wait with a task in the line, and the person moves the second to the front: it goes first."""
    w = Bench(base, others, "lmf")
    h, a, b = w.h, w.a, w.b
    w.limits(turns=1)
    h.prompt(a, "sleep 60"); h.wait(a, running)
    h.prompt(b, "say first-written")
    h.prompt(b, "say moved-to-front")
    second = h.task(b)["queued"][1]["id"]
    h.ok("POST", f"/api/tasks/{b}/queued/{second}/move", {"to": 0})
    shown = [q["text"] for q in h.task(b)["queued"]]
    w.stop(a)
    v = h.wait(b, lambda v: idle(v) and not v["queued"] and {"first-written", "moved-to-front"} <= set(says(v)))
    went = [s for s in says(v) if s in ("first-written", "moved-to-front")]
    check(went == [s[4:] for s in shown], "the waiting messages go in the order the page shows", json.dumps([shown, went]))
    h.kill(signal.SIGTERM)
