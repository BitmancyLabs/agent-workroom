"""The flow check's `step_not_again` part, in a Workroom of its own: `flow.py WORKROOM --only step_not_again` runs it alone."""
import json, signal
from flow_account_fallback import two_accounts
from flowlib import check, idle, step_yaml, until, workflow_yaml


# fits: crates/workroom/src/engine/turn/after.rs crates/workroom/src/engine/notices.rs
# seconds: 15
def step_not_again(base, others):
    """A step's turn loses its sign-in, and the start again that Workroom makes is refused by a budget: the item waits for the
    person, as after any turn of a step that did not finish, and they are told once, with why."""
    h, project = two_accounts(base, "not-again", others)
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("line", "build",
        step_yaml("build", "Build", "active", on={"enter": ["start_agent"], "turn_end": ["move_to: look"]}),
        step_yaml("look", "Look", "active"), step_yaml("end", "End", "done"))})
    agree = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    agree()
    # Without a budget for the start again, and with one: both turns fail for the sign-in, or the second is refused.
    for how, turns, why in (("fails twice", 2, "did not finish"), ("is refused", 1, "could not be started again")):
        if turns == 1:
            h.ok("POST", "/api/budgets", {"id": "one-turn", "scope": "item", "measure": "turns", "limit": 1, "period": "total"})
            agree()
        t = h.new_task(project, "authfail always", title=how, workflow="line")
        bell = lambda: [x for x in h.ok("GET", "/api/notices")["notices"] if t in (x.get("task_id"), x.get("task"))]
        until(bell, "the bell to tell of it", secs=40)
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == turns)
        flow = json.loads(v["task"]["flow"] or "{}")
        said = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and why in e["data"].get("text", "")]
        check(flow.get("waiting") == "flagged" and not flow.get("running") and why in flow["why"] and len(said) == 1,
              f"a step's turn that {how}: the workflow stops and waits for the person, and says why once", json.dumps([flow, said]))
    check(len(bell()) == 1 and "budget" in bell()[0]["body"], "the bell tells of the refusal once, with its reason", json.dumps(bell()))
    v = h.move(t, "look")
    check(h.task(t)["task"]["step"] == "look", "and the person can move the item on")
    h.kill(signal.SIGTERM)
