"""The flow check's parts about what a reopening has to tell the agent, each in a Workroom of its own: `flow.py WORKROOM --only
kept_message_told` runs the first alone."""
import json, signal
from flow_turn_line import Bench, running
from flowlib import check, idle, says, step_yaml, workflow_yaml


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


MERGED = "Your earlier work in this task was merged into"
# What stands before such words where they are told later than they were written.
SINCE = "What follows was so when this task was taken up again"
at_rest = lambda turns: lambda v: v["task"]["state"] in ("idle", "merged") and len(v["turns"]) == turns


def taken_out(w, title, **more):
    """A finished task whose next message reopened it and was taken out of the line: it waits, kept, with room for a turn."""
    h = w.h
    t = h.new_task(w.pa, f"writenow {title}.txt one", title=title, mode="accept-edits", **more)
    if more:
        h.move(t, "desk")
    h.ok("POST", f"/api/tasks/{t}/start")
    h.wait(t, lambda v: idle(v) and v["turns"])
    check(h.goes_in(t)[0] == 200, "it is finished")
    w.limits(turns=1)
    h.prompt(w.a, "sleep 60"); h.wait(w.a, running)
    h.prompt(t, "told")
    check(w.act(t, "out")[0] == 200, "its message is taken out of the line")
    w.stop(w.a); h.wait(w.a, idle)
    w.limits()
    return t


# fits: crates/workroom/src/engine/actions/reopened_words.rs crates/workroom/src/engine/turn/spawn.rs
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
    words = heard.find(MERGED)
    check(heard.startswith("heard: [Workroom] ") and 0 < words < heard.find("[The person's message]") < heard.rfind("told"),
          "a message that goes into a running turn tells it as Workroom's words, above the person's own", heard[:900])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/actions/reopened_words.rs crates/workroom/src/engine/tasks.rs
# seconds: 10
def kept_message_discarded(base, others):
    """Such a task discarded before the message went, and taken up by another: its agent is told both, each once."""
    w = Bench(base, others, "kmd")
    h = w.h
    t = taken_out(w, "gone")
    h.ok("POST", f"/api/tasks/{t}/discard")
    h.prompt(t, "told")
    # The one that was kept goes by itself after that turn.
    heard = [x for x in says(h.wait(t, at_rest(3))) if x.startswith("told: ")]
    check(heard[0].count(MERGED) == 1 and heard[0].count("This task was discarded and is now taken up again") == 1,
          "its agent is told that its work was merged, and that the task was discarded since", heard[0][:900])
    check(len(heard) == 2 and MERGED not in heard[1], "the next message, which was kept till then, tells it no more", json.dumps(heard)[:1500])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/actions/reopened_words.rs crates/workroom/src/engine/actions/outcomes.rs
# seconds: 10
def kept_message_step(base, others):
    """Such a message taken back, and the next one written in a step that says what a message sets off: the agent which that
    starts is told it."""
    w = Bench(base, others, "kmw")
    h = w.h
    (w.cfg.parent / "prompts" / "told.md").write_text("told\n")
    step = lambda id, **on: step_yaml(id, id.title(), "active", agent="builder", prompt="prompts/told.md", **on)
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("talks", "desk", step("desk"), step("talk", on={"comment": ["start_agent"]}),
                                                                       step_yaml("end", "End", "done"))})
    t = taken_out(w, "step", workflow="talks")
    [q] = h.task(t)["queued"]
    h.ok("POST", f"/api/tasks/{t}/queued/{q['id']}/drop")
    h.move(t, "talk")
    h.prompt(t, "and this")
    heard = says(h.wait(t, at_rest(2)))[-1]
    check(heard.count(MERGED) == 1 and heard.count(SINCE) == 1,
          "the agent that a message starts by its step is told that its earlier work was merged", heard[:900])
    # That turn changed no file, so the task is finished again and the next message reopens it, with words of its own.
    h.prompt(t, "and that")
    heard = says(h.wait(t, at_rest(3)))[-1]
    check(SINCE not in heard and heard.count(MERGED) <= 1, "the next message does not tell what was kept again", heard[:900])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/composer/mod.rs crates/workroom/src/engine/actions/reopened_words.rs
# seconds: 8
def kept_message_refused(base, others):
    """A message that reopens a finished task and is refused a turn, by a budget that is used up: it is not kept, and the
    next one still tells that the earlier work was merged."""
    w = Bench(base, others, "kmr")
    h = w.h
    t = h.new_task(w.pa, "writenow refused.txt one", title="refused", mode="accept-edits", start=True)
    h.wait(t, lambda v: idle(v) and v["turns"])
    check(h.goes_in(t)[0] == 200, "it is finished")
    h.ok("POST", "/api/budgets", {"id": "spent", "scope": "org:default", "measure": "turns", "limit": 1, "period": "total"})
    status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "told"})
    v = h.task(t)
    check(status >= 400 and idle(v) and not v["queued"] and len(v["turns"]) == 1,
          "the message reopens the task, and is refused a turn and not kept", json.dumps([status, said])[:600])
    h.ok("POST", "/api/budgets/spent/remove")
    h.prompt(t, "told")
    heard = says(h.wait(t, at_rest(2)))[-1]
    check(heard.count(MERGED) == 1 and heard.count(SINCE) == 1, "the next one tells that the earlier work was merged", heard[:900])
    h.kill(signal.SIGTERM)
