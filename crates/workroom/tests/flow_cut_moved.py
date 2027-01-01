"""The flow check's parts about an item that leaves its step while a turn there was cut and is to start again by itself, each
in a Workroom of its own: `flow.py WORKROOM --only cut_moved` runs the first alone. The turn of the step goes with the step;
what the person wrote and what other agents sent do not. They share the class here, and what is in flow_cut_before.py."""
import json, signal, time
from flow_account_limits import HOUR, MARGIN
from flow_agent_pause import notes, WORKS
from flow_agent_pause_waits import Ahead
from flow_cut_before import Cut, FILES, whole
from flowlib import check, git, idle, record_of, rested, says, step_yaml, until

LEFT = "does not go on: the item has left the step it was of"
ONE, TWO, FILE = "make it blue", "green after all", "remember-this"
flow_of = lambda v: json.loads(v["task"]["flow"] or "{}")
left = lambda v: sum(LEFT in n for n in notes(v))
prompts_of = lambda v: [x["prompt"] for x in v["turns"]]


class Moved(Cut):
    """One whose clock can be moved, with an agent on a second account (`free`), and a workflow whose steps start an agent on
    the first account (`one`, `two`, `next`), start nobody (`parked`, `desk`, `bench`, `spare`), or wait for the person (`asks`, `talk`;
    `ends` after a turn)."""
    def __init__(self, base, others, name, one, holds=()):
        self.clock, self.ahead = base / f"{name}-clock", 0
        self.clock.write_text("0")
        super().__init__(base, others, name, holds, {"WORKROOM_TEST_CLOCK_FILE": str(self.clock)})
        self.agent("free", "Free", more="account: b\n")
        self.says_at("one", one)
        self.says_at("two", "say two-ran\noutcome done")
        step = lambda id, agent, on=None, to="end", **more: step_yaml(id, id.title(), "active", **({"agent": agent} if agent else {}), **({"on": on} if on else {}), outcomes={"done": to}, **more)
        self.flow("steps", step("one", "careful", WORKS, "parked", prompt="prompts/one.md"), step("two", "quick", WORKS, prompt="prompts/two.md"),
                  step("other", "free", WORKS, prompt="prompts/two.md"),
                  step("talk", "careful", {"enter": ["wait_for_person"], "comment": ["start_agent"], "turn_end": ["use_outcome"]}, prompt="prompts/one.md"),
                  step("asks", "careful", {"enter": ["wait_for_person"]}, "spare"), step("parked", None), step("desk", "careful"), step("bench", "careful"), step("spare", "free"),
                  step("ends", "careful", {"turn_end": ["wait_for_person"]}), step("next", "quick", WORKS, "parked", prompt="prompts/two.md"))

    later = Ahead.later

    def item(self, title, step=None, **more):
        t = self.h.new_task(self.p, "Work.", title=title, workflow="steps", **more)
        if step:
            self.h.move(t, step)
        return t

    def at_work(self, title):
        """An item in a step that starts nobody, whose agent has had a turn: it takes the person's messages."""
        t = self.h.new_task(self.p, "say ready", title=title, workflow="steps")
        self.h.move(t, "desk")
        self.h.ok("POST", f"/api/tasks/{t}/start")
        self.turns(t, 1)
        return t

    def limited(self, t):
        until(lambda: record_of(self.h, t, "account.rest"), f"the limit to cut the turn of task {t}")
        return self.h.wait(t, idle)

    def quiet(self, *items, secs=3):
        """How many turns each has once one that must not start had the time to: the line and the resets are looked at each second."""
        time.sleep(secs)
        return [len(self.h.task(t)["turns"]) for t in items]

    def sent(self, t, n):
        """What the item's turn `n` was started with, once it is over. An item that ends with it, its work empty, is closed."""
        v = self.h.wait(t, lambda v: len(v["turns"]) >= n and (idle(v) and rested(v) or v["task"]["state"] == "done"), 60)
        return self.given(v["turns"][n - 1]["id"])[0][0]


# fits: crates/workroom/src/engine/rest.rs crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/workflows.rs crates/workroom/src/engine/actions/outcomes.rs
# seconds: 40
def cut_moved(base, others):
    """A usage limit cuts a turn of a step and the item leaves that step before the reset: the turn does not go on, and the
    item says so at once. A turn of the person's or for another agent's message goes on, one that an older Workroom kept with no
    step, and one whose step is run again."""
    # Under an hour: a step that starts from its beginning after it goes on in its conversation, where the limit cut once.
    rest = HOUR // 2
    w = Moved(base, others, "cm", f"say one-begun\nwaitfor go\nlimit {rest}\nsay one-ran\noutcome done")
    h, p = w.h, w.p
    names = ("Parked", "An outcome", "Refused", "Back again", "Run again", "Ended", "Wrote more", "By a comment", "No step kept")
    of_step = {name: w.item(name, "talk" if name == "By a comment" else "one") for name in names}
    h.prompt(of_step["By a comment"], "quickly please")
    mine = {name: w.at_work(name) for name in ("Theirs", "Mine", "Mine to a paused one")}
    w.tell(mine["Theirs"], f"say one-begun\nwaitfor go\nlimit {rest}", needs_reply=True)
    h.prompt(mine["Mine"], f"say one-begun\nwaitfor go\nlimit {rest}\nsay mine-ran")
    h.prompt(mine["Mine to a paused one"], f"unnamed go\nlimitnow {rest}\nsay mine-ran")  # another agent begins a new conversation
    every = [*of_step.values(), *mine.values()]
    for t in every[:-1]:
        w.ran(t, "one-begun", 90)
    w.unnamed(every[-1])
    for t in every:
        h.go(t)
    for t in every:
        w.limited(t)
    t = of_step
    h.prompt(t["Wrote more"], "say more-ran")

    h.move(t["Parked"], "parked")
    h.ok("POST", f"/api/tasks/{t['An outcome']}/outcome", {"word": "done"})
    h.move(t["Refused"], "two")
    h.move(t["Back again"], "parked"); h.move(t["Back again"], "one")
    h.move(t["Run again"], "one", again=True)
    h.move(t["Ended"], "end")
    h.move(t["Wrote more"], "parked")
    h.move(t["By a comment"], "parked")
    w.rows("UPDATE resume_after_limit SET extra = json_remove(extra, '$.step') WHERE task_id = ?", t["No step kept"])
    h.move(t["No step kept"], "bench")
    h.move(mine["Theirs"], "bench"), h.move(mine["Mine"], "bench")
    w.pause(agent="quick")
    h.move(mine["Mine to a paused one"], "next")  # whose turn, which goes first, does not end the item
    for name in ("Parked", "An outcome", "Ended", "Wrote more", "By a comment"):
        v = h.wait(t[name], rested)
        # The message that waits in the last one does start a turn at the reset.
        said = [v["task"]["note"], v["turns"][-1]["outcome"], json.dumps(v["task"].get("waits")) if name != "Wrote more" else ""]
        check(left(v) == 1 and not any("by itself then" in s or "goes on by itself" in s or "Its next turn starts by itself" in s for s in said),
              f"the item says at the move, once, that the cut turn does not go on, and nothing that it does ({name})", json.dumps([left(v), said])[:900])
    said = lambda name, words: sum(words in n for n in notes(h.task(t[name])))
    for name, what in (("Refused", "the start of the new step waits for the reset, once the cut turn is dropped"), ("Back again", "and so where it came back to its step at once"),
                       ("Run again", "and where its step is run again")):
        until(lambda: said(name, "Waiting for a limit to reset"), f"{name} to wait for the reset")
        v = h.task(t[name])
        check(left(v) == (name != "Run again") and said(name, "its step runs again from its beginning") == (name == "Run again") and not flow_of(v).get("waiting"), what, json.dumps([flow_of(v), notes(v)[-4:]])[:900])
    check(w.quiet(*every) == [1] * len(names) + [2, 2, 2], "nothing starts before the reset")

    w.later(rest + MARGIN)
    for x, ran in ((mine["Mine"], "mine-ran"), (t["Back again"], "one-ran"), (t["Run again"], "one-ran"), (t["No step kept"], "one-ran")):
        h.wait(x, lambda v: says(v).count("one-begun") == 2, 60)
        h.go(x)
        w.ran(x, ran, 60)
    check("say mine-ran" in w.sent(mine["Mine"], 3), "what the person wrote goes on after the reset, also in the step the item was moved to")
    # Its conversation has the message already: the turn that goes on is not told it again.
    v = h.wait(mine["Theirs"], lambda v: len(v["turns"]) == 3 and idle(v), 60)
    check([x["state"] for x in v["turns"]] == ["done", "failed", "done"] and len(h.task(t["No step kept"])["turns"]) == 2, "so does the turn for another agent's message, and one that was kept with no step")
    check("say more-ran" in w.sent(t["Wrote more"], 2), "a message they wrote while the cut turn waited goes at the reset")
    w.again(agent="quick")
    w.ran(mine["Mine to a paused one"], "mine-ran", 60)
    check(True, "and what the person wrote is not lost where the new step's agent was paused")
    counts = dict(zip(names, w.quiet(*of_step.values())))
    ran = [name for name in names if "one-ran" in says(h.task(t[name]))]
    check(ran == ["Back again", "Run again", "No step kept"] and counts == {**{n: 1 for n in names}, "Refused": 2, "Back again": 2, "Run again": 2, "Wrote more": 2, "No step kept": 2},
          "nothing of the step that was left runs after the reset, and the step the item is in by then has started once", json.dumps([ran, counts]))
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/recover.rs crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/rest.rs
# seconds: 25
def cut_moved_restart(base, others):
    """The same for a turn that a restart cuts and that waits, as "Before you start" is not accepted yet."""
    w = Moved(base, others, "cr", "say one-begun\nsleepfirst 120\nsay one-ran\noutcome done")
    h = w.h
    t, stays = w.item("Moved", "one"), w.item("Stays", "one")
    mine = w.at_work("Mine")
    h.prompt(mine, "say one-begun\nwaitfor go\nsay mine-ran")
    # In one, Workroom has asked its agent to combine the work with newer work of the project.
    asked = h.new_task(w.project("b"), "onclash both.txt both-sides\nwritenow both.txt task-side\noncombine say combining\noncombine waitfor go\nsay ready", title="Asked", workflow="steps")
    h.move(asked, "desk"), h.ok("POST", f"/api/tasks/{asked}/start"), w.turns(asked, 1)
    repo = base / "repo-cr-b"
    (repo / "both.txt").write_text("main-side\n")
    git(repo, "add", "-A"), git(repo, "commit", "-q", "-m", "main-side")
    h.ok("POST", f"/api/tasks/{asked}/update")
    w.ran(asked, "combining", 60)
    for x in (t, stays, mine):
        w.ran(x, "one-begun", 60)
    h.kill()
    h.accept = False
    h.env["WORKROOM_RULES_COMMANDS"] = "allow"
    h.start()
    h.wait(t, idle), h.wait(mine, idle), h.wait(asked, idle)
    h.move(t, "parked"), h.move(mine, "bench"), h.move(asked, "bench")
    v = h.task(t)
    check(left(v) == 1 and "goes on by itself" not in v["task"]["note"] + v["turns"][-1]["outcome"], "a turn that a restart cut is dropped at the move too, and the item says so", json.dumps([v["task"]["note"], notes(v)[-4:]]))
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    h.wait(mine, lambda v: says(v).count("one-begun") == 2, 60)
    h.go(mine)
    w.ran(mine, "mine-ran", 60), w.ran(stays, "one-ran", 60)
    h.wait(asked, lambda v: says(v).count("combining") == 2, 60)
    h.go(asked)
    v = h.wait(asked, lambda v: len(v["turns"]) == 3 and idle(v), 60)
    check([x["state"] for x in v["turns"]] == ["done", "interrupted", "done"], "what Workroom had asked for itself goes on after the move", json.dumps(v["turns"][1:])[:900])
    counts = w.quiet(t, mine)
    check(counts == [1, 3] and "one-ran" not in says(h.task(t)), "once it is accepted nothing of the step that was left runs, and the person's own turn does", json.dumps([counts, prompts_of(h.task(t)), prompts_of(h.task(mine))])[:2500])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/cut_before.rs crates/workroom/src/engine/rest.rs crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/turn_behind.rs
# seconds: 60
def cut_moved_whole(base, others):
    """A turn of a step that is cut before its agent began, with the person's words, their file and another agent's message:
    in its step it starts again with all of it, and once the item has left the step each of them reaches the next agent once."""
    w = Moved(base, others, "cw", f"unnamed go\nunnamed again\nlimitnow {2 * HOUR}\nsay one-ran\noutcome done")
    h = w.h

    def begun(title):
        """An item whose step's agent was given all of that and has not named its conversation."""
        t = w.item(title, "talk")
        w.tell(t, f"say along-{t}", needs_reply=True)
        h.prompt(t, ONE, attachments=FILES[1:2])
        w.unnamed(t)
        return t

    def each(t, n, what, *words):
        text = w.sent(t, n)
        check(whole(text, ONE, FILE, f"say along-{t}", *words) and "say one-ran" not in text, what, text[-1800:])
        check("may have read what the person wrote" not in text, "and not that an agent before it may have read them, as none had begun", text[-1800:])
        return text

    every = stays, parked, free, asks, twice = [begun(x) for x in ("Stays", "Parked", "Free", "Asks", "Cut twice")]
    # Each is cut by a restart, then again by its limit: its words are kept through both. All have begun before the first
    # limit, after which the account they share starts none.
    w.cut()
    for t in every:
        w.unnamed(t, "again")
    for t in every:
        h.go(t, "again")
    for t in every:
        w.limited(t)
    n = len(h.task(twice)["turns"])
    check(n == 2, "each was cut twice before its agent began, by a restart and by the limit", str(n))
    h.move(free, "spare")
    text = each(free, 3, "a message that a dropped turn had taken starts the item's agent at once where the new step lets it, and the person's words and file go along")
    h.move(asks, "asks")
    h.move(parked, "parked", message=TWO)
    check(w.quiet(asks, parked, stays) == [2, 2, 2] and h.ok("GET", f"/api/tasks/{asks}/messages")["waiting"] == 1, "in a step that waits for the person the message waits on")
    check([left(h.task(t)) for t in (free, asks, parked, stays)] == [1, 1, 1, 0], "and each item that was moved says once that the turn does not go on")
    w.later(2 * HOUR + MARGIN)
    # Its turn done, the item goes to its last step and is closed: at rest for a moment only, and at its end for good.
    v = h.wait(stays, lambda v: len(v["turns"]) == 3 and "one-ran" in says(v) and rested(v), 60)
    text = w.given(v["turns"][-1]["id"])[0][0]
    check(whole(text, ONE, FILE, f"say along-{stays}", "say one-ran") and "one-ran" in says(v), "in its step a turn that the limit cut before its conversation had a name starts again whole after the reset", text[-1800:])
    check(w.quiet(asks, parked) == [2, 2], "and nothing of the others starts then")
    h.prompt(parked, "say third-ran")
    text = each(parked, 3, "the next agent is told what a dropped turn carried, once", TWO, "say third-ran")
    check(text.index(ONE) < text.index(TWO) < text.index("say third-ran"), "in the order it was said", text[-1800:])
    h.ok("POST", f"/api/tasks/{asks}/outcome", {"word": "done"})
    each(asks, 3, "and so where the item first waited for the person")
    for t in (parked, asks, free):
        h.prompt(t, "say after-that")
        text = w.sent(t, 4)
        check(ONE not in text and FILE not in text and f"along-{t}" not in text, "the turn after that is told none of it again", text[-900:])

    # A pause stops it, and the item leaves the step while the turn waits in the line.
    t = begun("Paused")
    w.pause()
    w.held(t)
    h.move(t, "spare")
    each(t, 2, "the same after a pause of its agent")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/words_kept.rs crates/workroom/src/engine/turn_behind.rs
# seconds: 20
def cut_moved_anew(base, others):
    """The same more than an hour after the item's last turn. A step that starts the same agent begins a new conversation, and
    the item says so once, also where that turn is cut before its agent began. And an agent that comes back in a new one is
    told what a dropped turn carried once: not among the person's earlier words too."""
    w = Moved(base, others, "ca", f"unnamed go\nunnamed again\nlimitnow {2 * HOUR}\nsay one-ran\noutcome done")
    h = w.h
    same = w.at_work("The same agent")
    back = h.new_task(w.p, "say ready", title="Comes back", workflow="steps")
    h.move(back, "spare"), h.ok("POST", f"/api/tasks/{back}/start"), w.turns(back, 1)
    h.prompt(back, "say first-ran")
    w.turns(back, 2)
    w.later(HOUR + MARGIN)
    for t in (same, back):
        h.move(t, "talk"), h.prompt(t, ONE), w.unnamed(t)
    w.cut()
    for t in (same, back):
        w.unnamed(t, "again")
    said = [n for n in notes(h.task(same)) if "its last one ended more than an hour ago" in n]
    check(len(said) == 1 and len(h.task(same)["turns"]) == 3, "a new conversation is said once, also where its first turn was cut before its agent began", json.dumps(notes(h.task(same)))[-900:])
    h.go(back, "again")
    w.limited(back)
    h.move(back, "parked", message=TWO)
    h.move(back, "other")
    text = w.sent(back, 5)
    # What is kept with the item stands before all else, as ever.
    check(whole(text, "The person's earlier words", "say first-ran", ONE, TWO) and text.index(ONE) < text.index("The person's earlier words") < text.index("say first-ran") < text.index(TWO),
          "an agent that comes back in a new conversation is told the person's earlier words, and once what the dropped turn carried", text[-2500:])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/messages/deliver.rs crates/workroom/src/engine/actions/mod.rs
# seconds: 30
def moved_message(base, others):
    """Another agent's message that asks for an answer waits with an item that waits for the person. Moved, or by an outcome
    they choose, the item comes to a step with an agent that nothing starts there: the message starts it."""
    w = Moved(base, others, "mm", "say one-ran\noutcome done")
    h = w.h

    def waits(title, reply=True):
        t = w.at_work(title)
        h.move(t, "asks")
        w.tell(t, f"say asked-{t}", **({"needs_reply": True} if reply else {}))
        return t
    hand, word, final, starts, note, still = (waits(x, x != "No answer") for x in ("By hand", "By an outcome", "Final", "Starts", "No answer", "Still asks"))
    check(w.quiet(hand, word, final, starts, note, still, secs=1) == [1] * 6, "each message waits with its item, which waits for the person")
    h.move(hand, "spare")
    h.ok("POST", f"/api/tasks/{word}/outcome", {"word": "done"})
    h.move(final, "end"), h.move(starts, "other"), h.move(note, "spare"), h.move(still, "talk")
    for t, how in ((hand, "a move by hand"), (word, "an outcome the person chooses")):
        check(w.sent(t, 2).count(f"say asked-{t}") == 1, f"after {how} the message starts the agent of the step the item came to")
    text = w.sent(starts, 2)
    check("two-ran" in text and text.count(f"say asked-{starts}") == 1, "a step that starts its agent starts it once, with the message", text[-900:])
    check(w.quiet(hand, word, final, starts, note, still) == [2, 2, 1, 2, 1, 1], "a message that asks for no answer starts nobody, and nothing starts in a final step or in one that waits for the person")

    # The person's own message goes before it. One written while a turn ran is held back where the item then waits for them,
    # and the move lets both go.
    def mine_first(t, n, what):
        w.ran(t, "mine-ran", 60)
        v = h.wait(t, lambda v: idle(v) and rested(v))
        check("say mine-ran" in v["turns"][n - 1]["prompt"] and w.sent(t, n).count(f"say asked-{t}") == 1 and w.quiet(t) == [n], what, json.dumps(prompts_of(v))[:900])
    first = w.at_work("Mine and theirs")
    h.move(first, "ends")
    h.prompt(first, "waitfor go")
    h.wait(first, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "running")
    h.prompt(first, "say mine-ran")
    h.go(first)
    h.wait(first, lambda v: idle(v) and rested(v) and flow_of(v).get("waiting"))
    w.tell(first, f"say asked-{first}", needs_reply=True)
    check(w.quiet(first) == [2] and len(h.task(first)["queued"]) == 1, "a message of the person's and another agent's wait with an item that waits for the person")
    h.move(first, "desk")
    mine_first(first, 3, "the person's own message goes first after the move, and takes the other along")

    # One that waited for the reset goes by itself then, with no move.
    first = waits("Theirs and mine")
    rests = w.new(f"limit {2 * HOUR}", "Rests")
    w.limited(rests)
    h.prompt(first, "say mine-ran")
    check(len(h.task(first)["queued"]) == 1, "a message of the person's waits for the reset")
    w.later(2 * HOUR + MARGIN + 5)
    mine_first(first, 2, "the person's own message goes first at the reset, and takes the other along")
    h.kill(signal.SIGTERM)
