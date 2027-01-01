"""The flow check's parts about what a reopening has to tell the agent, each in a Workroom of its own: `flow.py WORKROOM --only
kept_message_told` runs the first alone."""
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


def taken_out(w, title):
    """A finished task whose next message reopened it and was taken out of the line: it waits, kept, with room for a turn."""
    h = w.h
    t = h.new_task(w.pa, f"writenow {title}.txt one", title=title, mode="accept-edits", start=True)
    h.wait(t, lambda v: idle(v) and v["turns"])
    check(h.goes_in(t)[0] == 200, "it is finished")
    w.limits(turns=1)
    h.prompt(w.a, "sleep 60"); h.wait(w.a, running)
    h.prompt(t, "told")
    check(w.act(t, "out")[0] == 200, "its message is taken out of the line")
    w.stop(w.a); h.wait(w.a, idle)
    w.limits()
    return t


# fits: crates/workroom/src/engine/composer/told_first.rs crates/workroom/src/engine/turn/spawn.rs
# seconds: 10
def kept_message_steered(base, others):
    """Such a message sent into a turn that runs, which another agent's question started: what it has to tell first stands
    there as Workroom's words, apart from the person's."""
    w = Bench(base, others, "kms")
    h = w.h
    t = taken_out(w, "steered")
    h.prompt(w.a, f'wr send_message {{"to": {t}, "text": "waitfor go", "needs_reply": true}}')
    h.wait(t, running); h.wait(w.a, idle)
    [q] = h.task(t)["queued"]
    h.ok("POST", f"/api/tasks/{t}/queued/{q['id']}/now")
    h.wait(t, lambda v: not v["queued"])
    h.go(t)
    v = h.wait(t, lambda v: v["task"]["state"] in ("idle", "merged") and any(x.startswith("heard: ") for x in says(v)))
    [heard] = [x for x in says(v) if x.startswith("heard: ")]
    words = heard.find("Your earlier work in this task was merged")
    check(heard.startswith("heard: [Workroom] ") and 0 < words < heard.find("[The person's message]") < heard.rfind("told"),
          "a message that goes into a running turn tells it as Workroom's words, above the person's own", heard[:900])
    h.kill(signal.SIGTERM)
