"""The flow check's parts about what a person wrote, where the turn that was told it is cut and its item moves on, each in a
Workroom of its own: `flow.py WORKROOM --only cut_told` runs the first alone. Words that a step's turn had read reach the next
agent once, and a turn that is the person's own goes on behind the new step's. They share the class here, and what is in
flow_cut_moved.py."""
import json, signal
from flow_account_limits import HOUR, MARGIN
from flow_agent_pause import notes, WORKS
from flow_cut_before import FILES
from flow_cut_moved import FILE, flow_of, LEFT, Moved, ONE, prompts_of
from flowlib import check, idle, rested, says, step_yaml, until

ALONG = "What you wrote before goes to the agent that starts next"
WARNED = "An agent before you may have read"
AGAIN, ENDED = "its step runs again from its beginning", "does not go on: the item has ended"
STARTED, GIVEN = "they have started you again now", "has given the work to you now"
TOO = "The turn on your earlier message, which was cut and waited behind this one, does not go on either"
RESTS = HOUR // 2
stops = lambda v: [n for n in notes(v) if "does not go on" in n]


class Heard(Moved):
    """One with a workflow `told`. Careful reviewer's steps are `talk` (which a message starts), `one`, `leads` (to `shelf`) and `cuts`
    (whose turn the first account's limit cuts), and `desk` and `shelf`, where nothing starts; `two` is Quick's, and `other` and `bench` are on a
    second account."""
    def __init__(self, base, others, name):
        super().__init__(base, others, name, "say one-begun\nwaitfor go\nsay one-ran\noutcome done")
        self.says_at("cuts", f"say one-begun\nwaitfor go\nlimit {RESTS}\nsay one-ran\noutcome done")
        works = lambda id, agent, prompt, on=WORKS, to="parked": step_yaml(id, id.title(), "active", agent=agent, prompt=f"prompts/{prompt}.md", on=on, outcomes={"done": to})
        talks = {"enter": ["wait_for_person"], "comment": ["start_agent"], "turn_end": ["use_outcome"]}
        self.flow("told", works("talk", "careful", "one", talks), works("one", "careful", "one"), works("cuts", "careful", "cuts", talks),
                  works("two", "quick", "two"), works("other", "free", "two"), works("slow", "free", "one"),
                  works("leads", "careful", "one", to="shelf"), step_yaml("asks", "Asks", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "one"}),
                  step_yaml("desk", "Desk", "active", agent="careful", outcomes={"done": "end"}), step_yaml("bench", "Bench", "active", agent="free", outcomes={"done": "end"}),
                  step_yaml("shelf", "Shelf", "active", agent="careful", outcomes={"done": "end"}), step_yaml("parked", "Parked", "waiting", outcomes={"done": "end"}))

    def made(self, title, step):
        t = self.h.new_task(self.p, "Work.", title=title, workflow="told")
        self.h.move(t, step)
        return t

    def begun(self, how, step="talk"):
        """An item whose step's agent was told the person's words in this way, and works."""
        if how == "a message":
            t = self.made(how, step)
            self.h.prompt(t, ONE, attachments=FILES[1:])
        elif how == "an outcome":
            t = self.made(how, "asks")
            self.h.ok("POST", f"/api/tasks/{t}/outcome", {"word": "done", "message": ONE})
        else:
            t = self.h.new_task(self.p, "Work.", title=how, workflow="told")
            self.h.move(t, "one", **({"message": ONE} if how == "a move" else {}))
        self.ran(t, "one-begun", 60)
        return t

    def own(self, title, does="say mine-ran", step="desk"):
        """An item in a step that starts nobody, whose agent works on a message of the person's."""
        t = self.h.new_task(self.p, "say ready", title=title, workflow="told")
        self.h.move(t, step)
        self.h.ok("POST", f"/api/tasks/{t}/start", {"here": True})
        self.turns(t, 1)
        self.h.prompt(t, f"say mine-begun\nwaitfor go\n{does}")
        self.ran(t, "mine-begun", 60)
        return t

    def first(self, t, n):
        """What the item's turn `n` was started with, once it is there."""
        v = self.h.wait(t, lambda v: len(v["turns"]) >= n, 90)
        return until(lambda: self.given(v["turns"][n - 1]["id"]), f"turn {n} of task {t} to be given its words")[0][0]

    def heard(self, t, n, what, file=False):
        """Turn `n` is told the person's words once, with their files, and once that an agent before it may have read them."""
        text = self.first(t, n)
        check(text.count(ONE) == 1 and text.count(WARNED) == 1 and (not file or text.count(FILE) == 1 and "report.pdf" in text), what, text[-2500:])

    def as_news(self, t, n):
        """Whether turn `n` is told the words anew, not only among the person's earlier ones."""
        text = self.first(t, n)
        return WARNED in text or text.count(ONE) > text.count("The person's earlier words")

    def unaccepted(self):
        """Kill Workroom and start it again with "Before you start" to be read, so that nothing goes on yet."""
        self.h.kill()
        self.h.accept = False
        self.h.env["WORKROOM_RULES_COMMANDS"] = "allow" if self.h.env.get("WORKROOM_RULES_COMMANDS") != "allow" else "ask"
        self.h.start()

    def accept(self):
        self.h.accept = True
        self.h.ok("POST", "/api/consent", {"hash": self.h.ok("GET", "/api/consent")["hash"]})

    def account_rests(self):
        """The first account reaches its limit in another task, while the turns that run on it go on."""
        self.limited(self.new(f"limit {RESTS}", "Rests", agent="quick", workflow="simple"))

    def order(self, t):
        """The item's turns after its first two, by what each was to do."""
        return ["mine" if "say mine-ran" in x else "step" if "say two-ran" in x else x[-80:] for x in prompts_of(self.h.task(t))[2:]]

    def after_step(self, t, what, limits=False):
        """The person's own turn goes on once, behind the turn of the new step. With `limits` it is not let to its end: its
        words hold the limit, which would cut it in its new conversation too."""
        try:
            self.h.wait(t, lambda v: "two-ran" in says(v), 60)
            until(lambda: self.order(t).count("mine"), f"the person's turn of task {t} to go on", 20)
            if not limits:
                self.h.go(t)
                self.ran(t, "mine-ran", 60)
            self.h.wait(t, lambda v: says(v).count("mine-begun") == 2, 60)
            self.quiet()
        except AssertionError:
            pass  # said by the check
        v = self.h.task(t)
        check(self.order(t) == ["step", "mine"] and says(v).count("mine-begun") == 2 and (limits or "mine-ran" in says(v)), what, json.dumps([self.order(t), notes(v)[-6:]])[:1500])


# fits: crates/workroom/src/engine/cut_before.rs crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/agent_stop.rs crates/workroom/src/engine/actions/command_wait.rs
# seconds: 25
def cut_told(base, others):
    """A pause cuts a step's turn that had read the person's words, given in a message, with an outcome or with a move. The item
    leaves the step, or runs it again: the next agent is told them once, with their files, and that one before it may have."""
    w = Heard(base, others, "ct")
    h = w.h
    ways = ("a message", "an outcome", "a move")
    t = {how: w.begun(how) for how in ways}
    again = {how: w.begun(how) for how in ways[1:]}
    none = w.begun("nothing said")
    w.pause()
    for x in (*t.values(), *again.values(), none):
        w.held(x)
    for x in (*t.values(), none):
        h.move(x, "two")
    for how, x in again.items():
        h.move(x, "one", again=True)
    for how, x in t.items():
        w.heard(x, 2, f"after a pause and a move the next agent is told the words of {how} once", how == "a message")
        line = stops(h.task(x))
        check(len(line) == 1 and LEFT in line[0] and line[0].count(ALONG) == 1, f"and the item says where they went ({how})", json.dumps(line))
    line = stops(h.task(none))
    check(ONE not in w.first(none, 2) and WARNED not in w.first(none, 2) and len(line) == 1 and LEFT in line[0] and ALONG not in line[0], "nothing of that is said where there were no words", json.dumps(line))
    for x in t.values():
        h.wait(x, lambda v: v["task"]["step"] == "parked" and rested(v), 60)
    w.again()
    for how, x in again.items():
        w.heard(x, 2, f"the same where the step is run again after a pause ({how})")
        line = stops(h.task(x))
        check(len(line) == 1 and AGAIN in line[0] and line[0].count(ALONG) == 1 and "has left the step" not in json.dumps(notes(h.task(x))), f"and the item says that it runs again ({how})", json.dumps(line))
    for how, x in t.items():
        h.move(x, "one")
        check(not w.as_news(x, 3), f"back in its first step nothing is told a second time ({how})", w.first(x, 3)[-1500:])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/cut_before.rs crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/recover.rs crates/workroom/src/engine/writer.rs
# seconds: 30
def cut_told_restart(base, others):
    """The same where Workroom is killed and starts again."""
    w = Heard(base, others, "cu")
    h = w.h
    ways = ("a message", "an outcome", "a move")
    t = {how: w.begun(how) for how in ways}
    again = {how: w.begun(how) for how in ways[1:]}
    w.unaccepted()
    for x in (*t.values(), *again.values()):
        h.wait(x, idle)
    for x in t.values():
        h.move(x, "parked")
    # Their turns wait for the agent then, so that the step can be run again before they go on.
    w.pause()
    w.accept()
    for x in again.values():
        w.held(x)
        h.move(x, "one", again=True)
    for how, x in t.items():
        line = stops(h.task(x))
        check(len(line) == 1 and LEFT in line[0] and line[0].count(ALONG) == 1, f"after a kill and a move the item says where the words of {how} went", json.dumps(line))
        h.move(x, "two")
        w.heard(x, 2, f"and the next agent is told them once ({how})", how == "a message")
    w.again()
    for how, x in again.items():
        w.heard(x, 2, f"the same where the step is run again after a kill ({how})")
        line = stops(h.task(x))
        check(len(line) == 1 and AGAIN in line[0] and line[0].count(ALONG) == 1 and "has left the step" not in json.dumps(notes(h.task(x))), f"and the item says that it runs again ({how})", json.dumps(line))
    # Here the cut turn waits for its account, and the step run again starts at once on another.
    x = w.begun("a move")
    w.account_rests()
    w.cut()
    h.wait(x, idle)
    w.agent("careful", "Careful reviewer", more="account: b\n")
    h.move(x, "one", again=True)
    w.heard(x, 2, "and where the step run again starts before the cut turn could")
    line = stops(h.task(x))
    check(len(line) == 1 and AGAIN in line[0] and line[0].count(ALONG) == 1, "and the item says so there too", json.dumps(line))
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/cut_before.rs crates/workroom/src/engine/rest.rs crates/workroom/src/engine/turn/begin.rs
# seconds: 40
def cut_told_twice(base, others):
    """A usage limit cuts such a turn, and then a kill cuts its start again, on its own account or on another: moved then, the
    next agent is told the words once. And once a turn is over, what it was told is told to nobody again."""
    w = Heard(base, others, "cv")
    h = w.h
    once, twice = (w.begun("a message", "cuts") for _ in range(2))
    done, stopped = (w.begun("a message") for _ in range(2))
    h.go(done)
    h.wait(done, lambda v: "one-ran" in says(v) and v["task"]["step"] == "parked" and rested(v), 60)
    h.ok("POST", f"/api/tasks/{stopped}/stop")
    h.wait(stopped, lambda v: idle(v) and rested(v))
    for x in (once, twice):
        h.go(x)
    for x in (once, twice):
        w.limited(x)
    for x, how in ((done, "is done"), (stopped, "the person stopped")):
        h.move(x, "other")
        check(not w.as_news(x, 2) and not stops(h.task(x)), f"what a turn was told that {how} is told to nobody again", w.first(x, 2)[-1500:])
    h.move(once, "other")
    w.heard(once, 2, "a turn that a limit cut gives the words on once, and says that one before may have read them", True)
    check(stops(h.task(once))[0].count(ALONG) == 1, "and the item says where they went", json.dumps(stops(h.task(once))))

    w.later(RESTS + MARGIN)
    h.wait(twice, lambda v: says(v).count("one-begun") == 2, 60)
    h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
    w.accept()
    over = w.begun("a message", "cuts")
    h.go(over)
    h.wait(over, lambda v: len(v["turns"]) == 2 and says(v).count("one-begun") == 2 and v["task"]["kind"] == "b", 60)
    w.unaccepted()
    for x, what in ((twice, "cut by a limit and then by a kill, a turn gives the words on once"), (over, "and so where the limit had moved it to another account")):
        h.wait(x, idle)
        h.move(x, "parked")
    w.accept()
    for x, what in ((twice, "cut by a limit and then by a kill, a turn gives the words on once"), (over, "and so where the limit had moved it to another account")):
        h.move(x, "other")
        w.heard(x, 3, what, True)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/runs_as.rs crates/workroom/src/engine/workflows.rs
# seconds: 35
def cut_own(base, others):
    """A pause cuts a turn that is the person's own, or for another agent's message, and the item is moved. It goes on once its
    new agent may run, behind the new step's start, and that agent is not told that it was paused."""
    w = Heard(base, others, "co")
    h = w.h
    starts, nobody, same, ends = (w.own(x) for x in ("Starts", "Starts nobody", "The same agent", "Ends"))
    theirs = h.new_task(w.p, "say ready", title="Theirs", workflow="told")
    h.move(theirs, "desk"), h.ok("POST", f"/api/tasks/{theirs}/start"), w.turns(theirs, 1)
    w.tell(theirs, "say mine-begun\nwaitfor go\nsay mine-ran", needs_reply=True)
    w.ran(theirs, "mine-begun", 60)
    early = h.new_task(w.p, "say ready", title="Waits", workflow="told")
    h.move(early, "desk"), h.ok("POST", f"/api/tasks/{early}/start"), w.turns(early, 1)
    w.pause()
    h.prompt(early, "say early-ran"), w.held(early)
    h.move(early, "two"), h.prompt(early, "say later-ran")
    for x in (starts, nobody, same, ends, theirs):
        w.held(x)
    h.move(starts, "two"), h.move(nobody, "bench"), h.move(same, "leads"), h.move(ends, "end"), h.move(theirs, "shelf")
    w.after_step(starts, "after a pause and a move the person's own turn goes on once, behind the new step's")
    v = h.wait(early, lambda v: "later-ran" in says(v) and rested(v), 60)
    told = "\n".join(prompts_of(v)[1:])
    check([told.count(x) for x in ("say two-ran", "say early-ran", "say later-ran")] == [1] * 3 and told.index("say two-ran") < told.index("say early-ran") < told.index("say later-ran"),
          "a message that waited for the paused agent goes after the new step's turn, and before a later one", told[-900:])
    goes = lambda x: until(lambda: (lambda v: (len(v["turns"]) == 3 or stops(v)) and v)(h.task(x)), "the turn to go on, or not", 60)
    v = goes(nobody)
    if not check(len(v["turns"]) == 3 and not stops(v), "it goes on at once where the new step starts nobody", json.dumps(notes(v)[-4:])):
        return h.kill(signal.SIGTERM)
    h.go(nobody)
    w.turns(nobody, 3, 60)
    text = w.first(nobody, 3)
    said = notes(h.task(nobody))
    check(GIVEN in text and STARTED not in text and any("You took it from the agent you had paused" in n for n in said) and not any("You started its agent again" in n for n in said),
          "neither its agent nor the item says that the paused agent was started again", json.dumps([text[-900:], said[-4:]]))
    v = h.task(ends)
    check(len(stops(v)) == 1 and ENDED in stops(v)[0] and not v["task"]["line"], "in a final step it does not go on, and the item says that it has ended", json.dumps([stops(v), v["task"]["line"]]))
    check(w.quiet(same) == [2] and not stops(h.task(same)), "where the new step's agent is the paused one both wait")
    w.again()
    v = goes(theirs)
    check(len(v["turns"]) == 3 and not stops(v), "a turn for another agent's message goes on after the move too", json.dumps(notes(v)[-4:]))
    w.turns(theirs, 3, 60)
    h.wait(same, lambda v: len(v["turns"]) == 3, 60)
    h.go(same)
    h.wait(same, lambda v: len(v["turns"]) == 4, 60)
    h.go(same)
    v = w.turns(same, 4, 60)
    kinds = ["mine" if "say mine-ran" in x else "step" for x in prompts_of(v)[2:]]
    check(kinds == ["step", "mine"] and STARTED in w.first(same, 4), "and go in that order once it is started again, which it is told", json.dumps([kinds, w.first(same, 4)[-600:]]))
    check(len(h.task(ends)["turns"]) == 2, "and nothing of the ended item starts")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/rest.rs
# seconds: 45
def cut_own_moved(base, others):
    """A usage limit, a kill or an ordinary stop cuts the person's own turn, and the item is moved to a step whose agent starts at
    once, or waits for the same reset: the person's goes on once, behind it. Gone on with elsewhere it runs once too."""
    w = Heard(base, others, "cp")
    h = w.h
    limited, waits, ends, on = (w.own(x, f"limit {RESTS}\nsay mine-ran", step) for x, step in (("Limited", "desk"), ("Both wait", "desk"), ("Ends", "desk"), ("Gone on with", "parked")))
    killed, stopped = w.own("Killed"), w.own("Stopped")
    for x in (limited, waits, ends, on):
        h.go(x)
    for x in (limited, waits, ends, on):
        w.limited(x)
    h.move(limited, "other"), h.move(waits, "two"), h.move(ends, "end")
    h.ok("POST", f"/api/tasks/{on}/runs-as", {"runs_as": "b", "go_on": True})
    h.wait(on, lambda v: says(v).count("mine-begun") == 2, 60)
    waits_still = w.rows("SELECT (SELECT COUNT(*) FROM resume_after_limit WHERE task_id = ?1) + (SELECT COUNT(*) FROM turn_line WHERE task_id = ?1) + (SELECT COUNT(*) FROM turn_behind WHERE task_id = ?1)", on)[0][0]
    h.ok("POST", f"/api/tasks/{on}/stop")  # or the restarts below would cut it
    h.wait(on, lambda v: idle(v) and rested(v))
    v = h.task(ends)
    check(len(stops(v)) == 1 and ENDED in stops(v)[0], "in a final step a cut turn of the person's does not go on, and the item says that it has ended", json.dumps(notes(v)[-3:]))
    # The account rests, so what each restart cut waits still when the item is moved.
    w.cut(signal.SIGTERM)
    h.wait(stopped, idle)
    h.move(stopped, "other")
    h.wait(stopped, lambda v: v["task"]["step"] == "parked" and rested(v), 60)  # else the kill cuts the end of the step
    h.wait(killed, idle)
    w.cut()
    h.move(killed, "other")
    w.ran(killed, "two-ran", 60)
    w.ran(limited, "two-ran", 60)
    check([w.order(x) for x in (limited, killed, stopped, waits)] == [["step"]] * 3 + [[]], "the new step's agent starts at once where its account is free", json.dumps([w.order(x) for x in (limited, killed, stopped, waits)]))
    w.later(RESTS + MARGIN)
    for x, what in ((limited, "a usage limit"), (killed, "a kill"), (stopped, "an ordinary stop")):
        w.after_step(x, f"after {what} and a move the person's own turn goes on once, behind the new step's", x == limited)
    w.after_step(waits, "and so where the new step's start waited for the same reset", True)
    check(len(h.task(ends)["turns"]) == 2, "nothing of the ended item starts")
    v = h.task(on)
    check(waits_still == 0 and len(v["turns"]) == 3, "gone on with on another account, it is not started once more at the reset", json.dumps([waits_still, prompts_of(v)])[-900:])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/turn_behind.rs
# seconds: 25
def cut_own_refused(base, others):
    """A usage limit cuts the person's own turn and the item is moved. Where the new step's start is refused, the person's goes
    on after the reset all the same. Where they stop the new step's turn, or take it out of the line, the item says that
    theirs goes too."""
    w = Heard(base, others, "cy")
    h = w.h
    refused, stopped, out = (w.own(x, f"limit {RESTS}\nsay mine-ran") for x in ("Refused", "Stopped", "Taken out"))
    none = w.made("Nothing of theirs", "slow")
    w.ran(none, "one-begun", 60)
    for x in (refused, stopped, out):
        h.go(x)
    for x in (refused, stopped, out):
        w.limited(x)
    h.move(stopped, "slow"), h.move(out, "two")
    w.ran(stopped, "one-begun", 60)
    until(lambda: (lambda t: t["waits"] and t["step"] == "two")(h.task(out)["task"]), "the new step's start to wait for the reset")
    for x in (stopped, none):
        h.ok("POST", f"/api/tasks/{x}/stop")
    h.ok("POST", f"/api/tasks/{out}/line/out")
    said = lambda x: sum(TOO in n for n in notes(h.task(x)))
    for x in (stopped, none):
        h.wait(x, lambda v: idle(v) and rested(v))
    check([said(x) for x in (stopped, out, none)] == [1, 1, 0], "stopped or taken out of the line before the person's own cut turn, the item says once that theirs goes too, and only where there was one",
          json.dumps([notes(h.task(x))[-3:] for x in (stopped, out, none)]))
    # Each item has had its two turns, so the new step's start is refused.
    h.ok("POST", "/api/budgets", {"id": "two", "scope": "item", "measure": "turns", "limit": 2, "period": "total"})
    h.move(refused, "other")
    v = h.wait(refused, lambda v: rested(v) and flow_of(v).get("why"), 60)
    check("budget" in flow_of(v)["why"] and w.quiet(refused) == [2], "the start of the new step is refused, and the person's own turn waits for its reset still", json.dumps([flow_of(v), notes(v)[-4:]]))
    h.ok("POST", "/api/budgets/two", {"limit": 50})
    w.later(RESTS + MARGIN)
    try:
        h.wait(refused, lambda v: says(v).count("mine-begun") == 2, 30)
    except AssertionError:
        pass  # said by the check
    counts = w.quiet(refused, stopped, out)
    check(w.order(refused) == ["mine"] and counts == [3, 3, 2], "after the reset it goes on once, and none of the others does", json.dumps([w.order(refused), counts, notes(h.task(refused))[-5:]]))
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/waits.rs
# seconds: 15
def cut_own_rests(base, others):
    """The person's own turn that a pause stopped, its agent started again while the account rests, stays in the line, where they
    can take it out."""
    w = Heard(base, others, "cx")
    h = w.h
    t = w.own("Paused")
    w.pause()
    w.held(t)
    w.account_rests()
    w.again()
    until(lambda: w.line(t).get("for") not in ("paused", None) or h.task(t)["task"]["waits"], "the turn to wait for something else than its agent")
    v = h.task(t)["task"]
    check((v["line"] or {}).get("for") == "held" and "rests until" in v["line"]["why"] and v["waits"] is None and "resting until" not in json.dumps(v), "it stands in the line and says why", json.dumps([v["line"], v["waits"]]))
    status, said = h.call("POST", f"/api/tasks/{t}/line/out")
    w.later(RESTS + MARGIN)
    check(status == 200 and not w.line(t) and w.quiet(t) == [2], "taken out of the line, it does not start at the reset", json.dumps([status, said])[:600])
    h.kill(signal.SIGTERM)
