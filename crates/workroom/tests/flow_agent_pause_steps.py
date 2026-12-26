"""The flow check's parts about the step a waiting turn is of while an agent is paused, each in a Workroom of its own:
`flow.py WORKROOM --only agent_pause_steps` runs the first alone. The classes they share are in flow_agent_pause.py and
flow_agent_pause_waits.py."""
import json, signal, time
from flow_account_limits import HOUR, MARGIN
from flow_agent_pause import beside, notes, working, WORKS
from flow_agent_pause_waits import Ahead
from flowlib import check, idle, record_of, rested, says, step_yaml, until

prompts_of = lambda v: [x["prompt"] for x in v["turns"]]
flow_of = lambda v: json.loads(v["task"]["flow"] or "{}")
flagged = lambda v: flow_of(v).get("waiting") == "flagged"
gone = lambda v, how: any(f"The turn that was {how} does not go on" in n for n in notes(v))


# fits: crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/workflows.rs crates/workroom/src/engine/actions/outcomes.rs
# seconds: 25
def agent_pause_steps(base, others):
    """An item waits in a step for its paused agent and comes to a step whose agent is not paused, or runs its step again.
    In the moment between the move and the new step's start the line looks: the old step's turn does not start, and the
    new step's runs once."""
    w = Ahead(base, others, "sm", holds=("STEP_STARTS_HOLD",))
    h, p = w.h, w.p
    w.says_at("old", "say old-ran\noutcome done")
    w.says_at("new", "say new-ran\noutcome done")
    w.flow("steps", step_yaml("old", "Old", "active", agent="careful", prompt="prompts/old.md", on=WORKS, outcomes={"done": "new"}),
           step_yaml("new", "New", "active", agent="quick", prompt="prompts/new.md", on=WORKS, outcomes={"done": "end"}))

    def waits(title):
        t = h.new_task(p, "Work.", title=title, workflow="steps")
        h.move(t, "old")
        w.held(t)
        return t

    def moved(t, move, meanwhile=lambda: None):
        """Move the item, and let the line look a few times before the step it came to begins. Gives the turns until then."""
        w.hold["STEP_STARTS_HOLD"].write_text("")
        answer = beside(move)
        w.held_at("STEP_STARTS_HOLD")
        meanwhile()
        time.sleep(3)  # the line looks every second, and nothing is to start
        turns = len(h.task(t)["turns"])
        w.let("STEP_STARTS_HOLD")
        answer()
        return turns

    w.pause()
    hand, word, again, cut = (waits(x) for x in ("Moved by hand", "Moved by an outcome", "Run again", "Workroom ends"))
    for t, move, how in ((hand, lambda: h.move(hand, "new"), "a move by hand"),
                         (word, lambda: h.ok("POST", f"/api/tasks/{word}/outcome", {"word": "done"}), "an outcome the person chooses")):
        early = moved(t, move)
        v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "end")
        check(early == 0 and [("new-ran" in x, "old-ran" in x) for x in prompts_of(v)] == [(True, False)],
              f"after {how} only the new step's turn runs, once, also where the line looks before it is there", json.dumps([early, prompts_of(v)])[:600])

    # Workroom ends in that moment: as after any move it was in the middle of, the item says so and waits for the person.
    w.hold["STEP_STARTS_HOLD"].write_text("")
    answer = beside(lambda: h.call("POST", f"/api/tasks/{cut}/move", {"step": "new"}))
    w.held_at("STEP_STARTS_HOLD")
    h.kill()
    try:
        answer()
    except AssertionError:
        pass  # Workroom ended under it
    w.let("STEP_STARTS_HOLD")
    h.start()
    h.wait(cut, lambda v: v["task"]["step"] == "new" and flagged(v) and v["task"]["line"] is None)
    h.move(cut, "new", again=True)
    v = h.wait(cut, lambda v: rested(v) and v["task"]["step"] == "end")
    check([("new-ran" in x, "old-ran" in x) for x in prompts_of(v)] == [(True, False)], "and where Workroom ends in that moment the old step's turn is gone, and the new step's runs when it is run again", json.dumps(prompts_of(v))[:600])

    # Run again, and its agent is started again in that moment: the turn of the step's last visit is let go by nothing.
    w.says_at("old", "say second-visit\noutcome done")
    early = moved(again, lambda: h.move(again, "old", again=True), w.again)
    v = h.wait(again, lambda v: rested(v) and v["task"]["step"] == "end")
    check(early == 0 and [next(s for s in ("old-ran", "second-visit", "new-ran") if s in x) for x in prompts_of(v)] == ["second-visit", "new-ran"],
          "a step that is run again starts its agent once, also where that agent is started again just then", json.dumps([early, prompts_of(v)])[:600])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/writer.rs
# seconds: 25
def agent_pause_steps_cut(base, others):
    """A turn that a limit cut, and a start that never began, go with the step they are of like a stopped one."""
    w = Ahead(base, others, "sc")
    h, p = w.h, w.p
    w.says_at("one", f"say one-begun\nwaitfor go\nlimit {2 * HOUR}\nsay one-ran\noutcome done")
    w.says_at("two", "say two-ran\noutcome done")
    w.flow("steps", *(step_yaml(id, id.title(), "active", agent=agent, prompt=f"prompts/{prompt}.md", on=on, outcomes={"done": to})
                      for id, agent, prompt, on, to in (("one", "careful", "one", WORKS, "two"), ("first", "quick", "one", WORKS, "three"),
                                                        ("three", "careful", "two", WORKS, "end"), ("two", "quick", "two", WORKS, "end"),
                                                        ("blocked", "careful", "one", {**WORKS, "unblocked": ["move_to: parked"]}, "end"))),
           step_yaml("parked", "Parked", "waiting", outcomes={"done": "end"}))

    def cut(title, step):
        t = h.new_task(p, "Work.", title=title, workflow="steps")
        h.move(t, step)
        w.ran(t, "one-begun")
        return t
    hand, word, other = cut("By hand", "one"), cut("By an outcome", "one"), cut("To the paused one", "first")
    for t in (hand, word, other):
        h.go(t)
        until(lambda: record_of(h, t, "account.rest") or h.task(t)["turns"][-1]["state"] == "failed", "the limit")
        h.wait(t, idle)

    # A start that never began, and a list of the step's own that takes the item to a step that starts nobody.
    blocker = w.new("say done", "Blocks it", agent="quick", start=False)
    w.pause()
    b = h.new_task(p, "Work.", title="Its blocker ends", workflow="steps")
    h.ok("POST", f"/api/tasks/{b}/links", {"task": blocker, "as": "blocked_by"})
    h.move(b, "blocked")
    w.held(b)
    h.ok("POST", f"/api/tasks/{blocker}/discard")
    v = h.wait(b, lambda v: v["task"]["step"] == "parked" and v["task"]["line"] is None)
    check(b not in [x["task"] for x in w.view()["waiting"]], "a start that never began leaves the line when the workflow takes its item to a step that starts nobody", json.dumps(v["task"]["line"]))

    # Moved to a step whose agent is paused, before the reset; and to one whose agent is not, after it.
    h.move(other, "three")
    w.held(other)
    w.later(2 * HOUR + MARGIN)
    w.held(hand), w.held(word)
    h.move(hand, "two")
    h.ok("POST", f"/api/tasks/{word}/outcome", {"word": "done"})
    for t, how in ((hand, "by hand"), (word, "by an outcome")):
        v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "end")
        check(["two-ran" in x for x in prompts_of(v)] == [False, True] and gone(v, "cut"),
              f"a turn that a limit cut does not go on in the step its item is moved to {how}, and the task says so", json.dumps([prompts_of(v), notes(v)])[:900])
    w.again()
    v = h.wait(other, lambda v: rested(v) and v["task"]["step"] == "end")
    check(["two-ran" in x for x in prompts_of(v)] == [False, True] and gone(v, "cut"),
          "nor is it put before the turn of a step whose agent is paused", json.dumps([prompts_of(v), notes(v)])[:900])
    time.sleep(2)  # nothing more is to start
    check(h.task(b)["turns"] == [] and len(h.task(hand)["turns"]) == 2, "and nothing of a step that was left starts later")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/agent_stop.rs crates/workroom/src/engine/turn/after.rs crates/workroom/src/engine/runs_as.rs
# seconds: 25
def agent_pause_after(base, others):
    """After Start again: the person's Stop on a stopped turn that goes on ends what waits behind it too, and a turn that
    waits for its account's reset takes its agent as the file is by then. A stopped turn of a task that is taken from its
    agent says that, and not that the agent was started again. A paused agent whose file cannot be read stays on its card."""
    w = Ahead(base, others, "sa")
    h, p = w.h, w.p

    # Taken from its agent, on the same account.
    t = w.new("say begun\nwaitfor go\nsay it-ran", "Taken from it")
    w.ran(t, "begun")
    w.pause()
    w.held(t)
    h.ok("POST", f"/api/tasks/{t}/runs-as", {"runs_as": "claude"})
    h.go(t)
    v = w.turns(t, 2)
    said = json.dumps(notes(v)) + v["turns"][-1]["prompt"]
    check("has given the work to you now" in v["turns"][-1]["prompt"] and "You took it from the agent you had paused: it goes on" in said
          and "started its agent again" not in said and "started you again" not in said and w.view()["paused"],
          "a stopped turn that is taken from its paused agent goes on, and neither the task nor its agent is told that the agent was started again", said[-1500:])

    # Its file cannot be read.
    listed = lambda: h.ok("GET", "/api/orgs/default/agents")
    for text in ("---\nname: Careful reviewer\n---\nno kind\n", "---\nname: [\n---\nno yaml\n"):
        (w.root / "agents" / "careful.md").write_text(text)
        v = listed()
        card = next(a for a in v["agents"] if a["id"] == "careful")
        check(card["ok"] is False and (card["pause"] or {}).get("paused") and v["paused_gone"] == [], "a paused agent whose file cannot be read stays on its card", json.dumps([card, v["paused_gone"]])[:600])
    w.again()
    check(next(a for a in listed()["agents"] if a["id"] == "careful")["pause"] is None, "and is started again there")
    w.agent("careful", "Careful reviewer")

    # The person's Stop, with another start of the step behind the turn that goes on.
    w.says_at("work", "say work-begun\nwaitfor go\noutcome done")
    w.flow("steps", step_yaml("work", "Work", "active", agent="careful", prompt="prompts/work.md", on={**WORKS, "unblocked": ["start_agent"]}, outcomes={"done": "end"}))
    blocker = w.new("say done", "Blocks it", agent="quick", start=False)
    t = h.new_task(p, "Work.", title="Stopped by hand", workflow="steps")
    h.ok("POST", f"/api/tasks/{t}/links", {"task": blocker, "as": "blocked_by"})
    h.move(t, "work")
    w.ran(t, "work-begun")
    w.pause()
    w.held(t)
    w.says_at("work", "say second-ran\noutcome done")
    h.ok("POST", f"/api/tasks/{blocker}/discard")
    until(lambda: t in [x["task"] for x in w.view()["waiting"]], "the second start to wait")
    w.again()
    h.wait(t, lambda v: working(v) and len(v["turns"]) == 2 and says(v).count("work-begun") == 2)
    h.ok("POST", f"/api/tasks/{t}/stop")
    h.wait(t, lambda v: idle(v) and flagged(v))
    time.sleep(3)  # nothing is to start any more
    v = h.task(t)
    check(len(v["turns"]) == 2 and v["task"]["step"] == "work" and v["task"]["line"] is None and "did not finish" in flow_of(v).get("why", ""),
          "where the person stops a turn that goes on, what waited behind it does not start, and the step waits for them", json.dumps([prompts_of(v), flow_of(v)])[:900])

    # Cut by a limit, and its agent paused, changed and started again before the reset.
    t = w.new(f"say begun\nlimit {2 * HOUR}\nblocks", "Waits for the reset")
    until(lambda: record_of(h, t, "account.rest"), "the limit")
    h.wait(t, idle)
    w.pause()
    until(lambda: t in [x["task"] for x in w.view()["waiting"]], "the box to list it")
    w.agent("careful", "Careful reviewer", "new-rule")
    w.again()
    time.sleep(2)  # its account rests still
    early = len(h.task(t)["turns"])
    w.later(2 * HOUR + MARGIN)
    v = w.turns(t, 2)
    check(early == 1 and v["task"]["agent_notes"] == "new-rule" and any("was changed while it was paused" in n for n in notes(v)),
          "a cut turn whose agent is started again before the reset waits for it still, and goes on with the agent as its file is by then", json.dumps([early, v["task"]["agent_notes"], notes(v)])[:900])
    h.kill(signal.SIGTERM)
