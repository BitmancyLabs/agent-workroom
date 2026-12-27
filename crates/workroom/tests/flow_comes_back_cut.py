"""The flow check's `comes_back_cut` part: `flow.py WORKROOM --only comes_back_cut` runs it alone."""
from flow_agent_pause import notes, WORKS
from flow_agent_pause_waits import Ahead
from flowlib import check, idle, record_of, says, step_yaml, until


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
    h.kill(); w.later(4000); h.start()
    for t, n, how in ((one, 3, ["after_pause", "after_restart"]), (two, 2, ["after_pause"])):
        running(t, n); h.go(t)
        v, sent = h.wait(t, lambda v: len(v["turns"]) == n and idle(v)), record_of(h, t, "prompt.send")
        check(not sent[0]["resumes"] and sent[1]["resumes"] and {s["resumes"] for s in sent[1:]} == {sent[1]["resumes"]}
              and all(s.get(k) is True for s, k in zip(sent[1:], how)) and not any("A new conversation" in x for x in notes(v)),
              f"more than an hour later a cut turn goes on in its conversation ({', '.join(how)})", str(sent)[:900])
