"""The flow check's `kept_message_told` part, in a Workroom of its own: `flow.py WORKROOM --only kept_message_told` runs it alone."""
import json, signal
from flow_turn_line import Bench, running
from flowlib import check, idle, says


# fits: crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/composer/queue.rs
# seconds: 15
def kept_message_told(base, others):
    """A message that reopens a finished task, taken out of the line and sent later, or taken back and written again: its
    agent still learns that its earlier work was merged, as it does where the message goes by itself when its place comes."""
    w = Bench(base, others, "kmt")
    h, a = w.h, w.a
    heard = {}
    for how in ("goes", "out", "back"):
        t = h.new_task(w.pa, f"writenow {how}.txt one", title=how, mode="accept-edits", start=True)
        h.wait(t, lambda v: idle(v) and v["turns"])
        check(h.goes_in(t)[0] == 200, "it is finished")
        w.limits(turns=1)
        h.prompt(a, "sleep 60"); h.wait(a, running)
        h.prompt(t, "told")
        check(w.line(t) is not None, "the message that reopens it waits in line", json.dumps(w.line(t)))
        if how != "goes":
            check(w.act(t, "out")[0] == 200, "it is taken out")
        w.stop(a); h.wait(a, idle)
        if how == "out":
            [q] = h.task(t)["queued"]
            h.ok("POST", f"/api/tasks/{t}/queued/{q['id']}/now")
        if how == "back":
            [q] = h.task(t)["queued"]
            h.ok("POST", f"/api/tasks/{t}/queued/{q['id']}/drop")
            h.prompt(t, "told")
        v = h.wait(t, lambda v: v["task"]["state"] in ("idle", "merged") and len(v["turns"]) == 2)
        heard[how] = says(v)[-1][:300]
        w.limits()
    for how, text in heard.items():
        check(text.count("Your earlier work in this task was merged") == 1, f"the agent is told its earlier work was merged ({how})", text)
    h.kill(signal.SIGTERM)
