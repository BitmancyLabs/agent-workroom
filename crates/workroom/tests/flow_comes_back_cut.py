"""The flow check's `comes_back_cut` part: `flow.py WORKROOM --only comes_back_cut` runs it alone."""
from flow_agent_pause import notes, WORKS
from flow_agent_pause_waits import Ahead
from flowlib import check, idle, record_of, rested, says, step_yaml, until


# fits: crates/workroom/src/engine/writer.rs
# seconds: 15
def comes_back_cut(base, others):
    """A step's turn that was cut and goes on by itself is no start of the step: more than an hour later it goes on in its
    conversation, after a pause, after a restart, and from the line. (After a limit's reset: flow_account_limits.py.)"""
    w = Ahead(base, others, "cbc"); h = w.h
    w.flow("cut", step_yaml("build", "Building", "active", agent="careful", on=WORKS, outcomes={"done": "end"}))
    both = [h.new_task(w.p, "say begun\nwaitfor go\noutcome done", title=title, workflow="cut") for title in ("One", "Two")]
    for t in both:
        h.move(t, "build"); w.ran(t, "begun")
    w.pause(); [w.held(t) for t in both]
    w.cfg.write_text(w.cfg.read_text() + '[machine]\nturns = "1"\n'); w.later(4000); w.again()
    running = lambda t, n: h.wait(t, lambda v: len(v["turns"]) == n and v["turns"][-1]["state"] == "running" and says(v)[-1:] == ["begun"])
    until(lambda: any(len(h.task(t)["turns"]) == 2 for t in both), "one of the two to go on")
    one, two = sorted(both, key=lambda t: -len(h.task(t)["turns"])); running(one, 2)
    check(w.line(two).get("for") == "turns", "a cut turn waits in line for room", str(w.line(two)))
    until(lambda: len(record_of(h, one, "prompt.send")) == 2, "its start to stand in the record")
    h.kill(); w.later(4000); h.start()
    for t, n, how in ((one, 3, ["after_pause", "after_restart"]), (two, 2, ["after_pause"])):
        running(t, n); h.go(t)
        # At rest for a moment only: the item goes to its last step and is closed.
        v, sent = h.wait(t, lambda v: len(v["turns"]) == n and rested(v)), record_of(h, t, "prompt.send")
        check(not sent[0]["resumes"] and sent[1]["resumes"] and {s["resumes"] for s in sent[1:]} == {sent[1]["resumes"]}
              and all(s.get(k) is True for s, k in zip(sent[1:], how)) and not any("A new conversation" in x for x in notes(v)),
              f"more than an hour later a cut turn goes on in its conversation ({', '.join(how)})", str(sent)[:900])

    # A step begins a new conversation after that hour, a usage limit cuts it before its first word, and the item is moved
    # to another step of the same agent: that start is told what the cut one was.
    w.says_at("one", "say one-ran\noutcome done"); w.says_at("two", "say two-ran\noutcome done")
    step = lambda id, to: step_yaml(id, id.title(), "active", agent="careful", prompt=f"prompts/{id}.md", on=WORKS, outcomes={"done": to})
    w.flow("moved", step("one", "rest"), step_yaml("rest", "Resting", "waiting", outcomes={"done": "end"}), step("two", "end"))
    t = h.new_task(w.p, "About bread.", title="Moved", workflow="moved")
    w.later(-w.ahead); h.move(t, "one", message="No lard."); h.wait(t, lambda v: idle(v) and v["task"]["step"] == "rest")
    w.later(4000); w.says_at("one", "limitnow 14400"); h.move(t, "one", message="Shorter.")
    until(lambda: record_of(h, t, "account.rest"), "the limit to cut the turn"); h.wait(t, idle)
    w.later(-w.ahead); h.move(t, "two", message="With rye."); w.later(20000)
    w.ran(t, "two-ran"); sent = record_of(h, t, "prompt.send"); told = sent[-1]["text"]
    words = ("The person's earlier words", "No lard.", "What you said yourself", "one-ran", "Shorter.", "With rye.")
    check(len(sent) == 3 and not any(s["resumes"] for s in sent) and [told.count(x) for x in words] == [1] * len(words),
          "after a limit cut its new conversation, the same agent is told the earlier words once in another step", told)
