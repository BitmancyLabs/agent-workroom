"""The flow check's parts about what a person says while a turn runs, where that turn is cut: a message sent into it, and an
answer with its question. Each is in a Workroom of its own: `flow.py WORKROOM --only cut_told_during` runs the first alone.
They share the class here, and what is in flow_cut_told.py."""
import json, signal
from flow_account_limits import MARGIN
from flow_agent_pause import Pausing
from flow_cut_moved import ONE
from flow_cut_told import ENDED, Heard, RESTS, stops, WARNED
from flow_kept_goes_on import GoesOn, kind
from flowlib import check, FAKE_ACP, idle, rested, says, step_yaml, until

ASKED, LATER, LAST = "Which colour?", "use two coats", "and mind the door"
SWATCH = {"name": "swatch.txt", "text": "swatch-words"}
told = lambda answer: f'Asked "{ASKED}", the person answered: {answer}'
TEAL, PLUM = told("teal"), told("plum")
steered = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt" and e["data"].get("steered")]
HEARS = f"waitfor go\nask {ASKED}|teal|plum\nwaitfor then\n"


class During(Heard):
    """One whose steps' agents hear a message, ask the person, and are cut or let go after the answer."""
    def says_at(self, step, text):
        return super().says_at(step, text.replace("waitfor go\n", HEARS))

    def sends(self, t, text, **more):
        """A message into the turn that runs: it is in the conversation once it went in."""
        q = self.h.prompt(t, text, **more)["queued_now"]
        self.h.ok("POST", f"/api/tasks/{t}/queued/{q}/now")
        self.h.wait(t, lambda v: text in steered(v))

    def asks(self, t):
        return self.h.wait(t, lambda v: v["permissions"])["permissions"][0]["id"]

    def answers(self, t, answer="teal", **more):
        self.h.ok("POST", f"/api/permissions/{self.asks(t)}/answer", {"decision": "allow", "answers": {ASKED: answer}, **more})
        self.ran(t, f"the answer was: {answer}")

    def said(self, t, text=LATER, answer="teal"):
        """The person's message, with a file, and then their answer."""
        self.sends(t, text, attachments=[SWATCH] if text == LATER else [])
        self.h.go(t)
        self.answers(t, answer)
        return t

    def mine(self, title, step="desk", cut=""):
        """The person's own turn, which hears both."""
        return self.said(self.own(title, f"ask {ASKED}|teal|plum\nwaitfor then\n{cut}say mine-ran", step))

    def told_all(self, t, n, what, *words, first=None, once=True):
        """Turn `n` is told each of the words once and in this order, behind `first`, and once that one before may have read them."""
        text = self.first(t, n)
        places = [text.find(x) for x in (first, *words) if x]
        good = all(text.count(x) == 1 for x in words) and -1 not in places and places == sorted(places)
        check(good and text.count(WARNED) == int(once) and (LATER not in words or text.count("swatch-words") == 1), what, json.dumps([places, text[-2500:]]))
        return text

    def told_none(self, t, n, what):
        text = self.first(t, n)
        check(not any(x in text for x in (LATER, TEAL, WARNED)), what, text[-1800:])

    def cuts(self, how, *items):
        """Cut their turns in one of the four ways, each item at rest after it and its turn not gone on yet."""
        if how == "a limit":
            for x in items:
                self.h.go(x, "then")
            for x in items:
                self.limited(x)
        elif how == "a pause":
            self.pause()
            for x in items:
                self.held(x)
        else:
            self.h.kill(signal.SIGTERM if how == "an ordinary stop" else signal.SIGKILL)
            self.h.accept = False
            self.h.env["WORKROOM_RULES_COMMANDS"] = "allow" if self.h.env.get("WORKROOM_RULES_COMMANDS") != "allow" else "ask"
            self.h.start()
            for x in items:
                self.h.wait(x, idle)


def four(w, how):
    """A step's turn that began with the person's words, and with none, and their own turn, each cut in the way `how` and its
    item moved, by hand or by an outcome, or its step run again."""
    h, limit = w.h, how == "a limit"
    step = "cuts" if limit else "talk"
    with_words, by_word = (w.said(w.begun("a message", step)) for _ in range(2))
    none = w.said(w.begun("nothing")) if not limit else w.said(begun_cuts(w))
    again = None if limit else w.said(w.begun("nothing"))
    own = w.mine("Mine", cut=f"limit {RESTS}\n" if limit else "")
    items = [x for x in (with_words, by_word, none, again, own) if x]
    w.cuts(how, *items)
    h.move(with_words, "parked")
    h.ok("POST", f"/api/tasks/{by_word}/outcome", {"word": "done"})
    h.move(none, "parked")
    if how in ("a kill", "an ordinary stop"):
        # Their turns would go on once it is accepted: the agent is paused first, so that each way is tried before that.
        w.pause()
        w.accept()
        w.held(again)
    for x in (with_words, by_word, none):
        h.move(x, "other")
    if again:
        h.move(again, "one", again=True)
    h.move(own, "other")
    w.told_all(with_words, 2, f"cut by {how} and moved, the next agent is told the message, its file and the answer, behind the words the turn began with", LATER, TEAL, first=ONE)
    w.told_all(by_word, 2, f"and where an outcome moves it ({how})", LATER, TEAL, first=ONE)
    w.told_all(none, 2, f"and where the turn began with nothing of the person's ({how})", LATER, TEAL)
    check("What you wrote before goes to the agent that starts next" in stops(h.task(none))[0], f"which the item says ({how})", json.dumps(stops(h.task(none))))
    w.ran(own, "two-ran", 60)
    w.again() if not limit else w.later(RESTS + MARGIN)
    if again:
        text = w.told_all(again, 2, f"and where its step is run again ({how})", LATER, TEAL)
    text = w.told_all(own, 4, f"the person's own turn goes on with its request first, and then is told both ({how})", LATER, TEAL, first="say mine-ran")
    check("say mine-begun" in text and LATER not in w.first(own, 3), f"and the new step's agent is not ({how})", w.first(own, 3)[-900:])
    h.kill(signal.SIGTERM)


def begun_cuts(w):
    """An item whose step's turn a limit cuts, started with an empty move."""
    w.says_at("one", f"say one-begun\nwaitfor go\nlimit {RESTS}\nsay one-ran\noutcome done")
    return w.begun("nothing")


# fits: crates/workroom/src/engine/said_in_turn.rs crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/agent_stop.rs
# seconds: 25
def cut_told_during(base, others):
    """A pause cuts turns in which the person sent a message and answered a question, and their items move on."""
    four(During(base, others, "cda"), "a pause")


# fits: crates/workroom/src/engine/said_in_turn.rs crates/workroom/src/engine/turn/finish.rs crates/workroom/src/engine/rest.rs
# seconds: 25
def cut_told_during_limit(base, others):
    """The same for a usage limit."""
    four(During(base, others, "cdb"), "a limit")


# fits: crates/workroom/src/engine/said_in_turn.rs crates/workroom/src/engine/recover.rs
# seconds: 25
def cut_told_during_kill(base, others):
    """The same where Workroom is killed."""
    four(During(base, others, "cdc"), "a kill")


# fits: crates/workroom/src/engine/said_in_turn.rs crates/workroom/src/engine/recover.rs
# seconds: 25
def cut_told_during_stop(base, others):
    """The same where Workroom is stopped in the ordinary way."""
    four(During(base, others, "cdd"), "an ordinary stop")


# fits: crates/workroom/src/engine/said_in_turn.rs crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/cut_before.rs
# seconds: 35
def cut_told_during_on(base, others):
    """Such a turn goes on with no move: in its own conversation it is told none of it again, and on the next account, in a new
    one, all of it once. Cut there again it is told none, and once it is moved then the next agent is told each once."""
    w = During(base, others, "cde")
    h = w.h
    step, own = w.said(w.begun("a message")), w.mine("Mine")
    w.cuts("a kill", step, own)
    w.accept()
    for x, n in ((step, 2), (own, 3)):
        w.told_none(x, n, "a turn that goes on in its own conversation is told none of it again")
        w.said(x, LAST, "plum")
    w.cuts("a pause", step, own)
    w.again()
    for x, n in ((step, 3), (own, 4)):
        w.told_none(x, n, "nor after a second cut")
    w.cuts("a pause", step, own)
    h.move(step, "other"), h.move(own, "other")
    w.told_all(step, 4, "cut three times and then moved, the next agent is told what was said in each turn once, in that order", LATER, TEAL, LAST, PLUM, first=ONE)
    w.told_all(own, 6, "and so the person's own turn", LATER, TEAL, LAST, PLUM, first="say mine-ran")
    w.again()

    h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
    w.accept()
    step, own = w.said(w.begun("a message", "cuts")), w.mine("Mine too", cut=f"limit {RESTS}\n")
    for x in (step, own):
        h.go(x, "then")
    for x, n, first in ((step, 2, "say one-ran"), (own, 3, "say mine-ran")):
        text = w.told_all(x, n, "on the next account, in a new conversation, it has its request first, and then both once", LATER, TEAL, first=first)
        check("Nothing of the work is lost" in text.split(first)[0], "and is told that the work is there", text[:900])
        h.wait(x, lambda v: says(v).count("mine-begun" if x == own else "one-begun") == 2, 60)
    w.cuts("a kill", step, own)
    w.accept()
    for x, n in ((step, 3), (own, 4)):
        w.told_none(x, n, "cut there and gone on with there, it is not told them a second time")
    w.cuts("a pause", step, own)
    h.move(step, "other"), h.move(own, "other")
    w.told_all(step, 4, "and moved then, the next agent is told them once", LATER, TEAL, first=ONE)
    w.told_all(own, 6, "and so the person's own turn", LATER, TEAL, first="say mine-ran")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/said_in_turn.rs crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/find_said.rs
# seconds: 30
def cut_told_during_not(base, others):
    """What is not told: what was said in a turn that the person stopped, or whose item ended, another agent's message, a
    question with no answer, a message that waits still or was taken back, a no without words. And no right goes along."""
    w = During(base, others, "cdf")
    h = w.h
    stopped, ended, mine_ended = w.said(w.begun("a message")), w.said(w.begun("a message")), w.mine("Ended")
    h.ok("POST", f"/api/tasks/{stopped}/stop")
    h.wait(stopped, lambda v: idle(v) and rested(v))
    h.move(stopped, "other")
    text = w.first(stopped, 2)
    check(not any(x in text for x in (ONE, LATER, TEAL, WARNED)), "what was said in a turn that the person stopped is told to nobody again", text[-1500:])

    # Three questions: a no with words, one without, and one that is open still as the turn is cut.
    w.says_at("talk", "")
    (w.root / "prompts" / "one.md").write_text(f"say one-begun\nwaitfor go\nbash echo first\nbash echo second\nbash echo third\nask {ASKED}|teal|plum\nsay one-ran\noutcome done\n")
    nos = w.begun("nothing")
    w.sends(nos, LATER, attachments=[SWATCH])
    w.tell(nos, "theirs-along", needs_reply=True)
    until(lambda: any("theirs-along" in x for x, _ in w.given(h.task(nos)["turns"][-1]["id"])), "another agent's message to go in")
    h.go(nos)
    for more in ({"decision": "deny", "message": "not that one"}, {"decision": "deny"}, {"decision": "allow_always", "scope": "project"}):
        at = w.asks(nos)
        h.ok("POST", f"/api/permissions/{at}/answer", more)
        h.wait(nos, lambda v: v["permissions"] and v["permissions"][0]["id"] != at)
    rights = lambda: [w.rows(f"SELECT tool, prefix FROM {table} ORDER BY id") for table in ("rules", "project_rules")]
    had = rights()
    # Two more messages wait for the turn to end, and the person takes one of them back.
    kept, back = (h.prompt(nos, x)["queued_now"] for x in ("say waits-still", "say taken-back"))
    h.ok("POST", f"/api/tasks/{nos}/queued/{back}/drop")
    w.cuts("a pause", nos, ended, mine_ended)
    h.move(ended, "end"), h.move(mine_ended, "end")
    h.move(nos, "other")
    text = w.told_all(nos, 2, "a message and a no with words are told, the no in one line with what was asked", LATER, 'The person said no to "echo first": not that one')
    check(not any(x in text for x in ("echo second", "echo third", f'Asked "{ASKED}"')), "but no no without words, no yes, and no question that nobody answered", text[-1500:])
    check("theirs-along" not in text.split(WARNED)[1], "nor another agent's message as the person's words", text[-1500:])
    everything = lambda: "\n".join(x for turn in h.task(nos)["turns"] for x, _ in w.given(turn["id"]))
    w.ran(nos, "waits-still", 60)
    check(everything().count("say waits-still") == 1 and "say taken-back" not in everything(), "a message that waits still is told once, as the message it is, and one that was taken back is not", everything()[-2500:])
    check(had[1] and rights() == had,"an \"always allow\" stays as it was given", json.dumps([had, rights()]))

    check(all(len(h.task(x)["turns"]) == n and ENDED.split(":")[0] in stops(h.task(x))[0] for x, n in ((ended, 1), (mine_ended, 2))), "an item that ended goes on with none of it", json.dumps([stops(h.task(x)) for x in (ended, mine_ended)]))
    w.again()
    for x, n in ((ended, 2), (mine_ended, 3)):
        h.prompt(x, "say taken-up")
        text = w.first(x, n)
        check(WARNED not in text and text.count(LATER) <= text.count("The person's earlier words"), "nor is an agent told it as new once the item is taken up again", text[-1500:])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/find_said.rs crates/workroom/src/engine/words_kept.rs crates/workroom/src/engine/actions/told_persons.rs
# seconds: 25
def cut_told_during_anew(base, others):
    """More than an hour later the same agent begins a new conversation, and is told the person's earlier words. What a cut turn
    gives back is not among them too: its step run again, or the person's own turn behind the new step's."""
    w = During(base, others, "cdg")
    h = w.h
    again, own = w.said(w.begun("nothing")), w.mine("Mine")
    w.cuts("a pause", again, own)
    w.later(3700)
    h.move(again, "one", again=True), h.move(own, "leads")
    w.again()
    text = w.told_all(again, 2, "run again in a new conversation, the step's agent is told each once", LATER, TEAL)
    w.ran(own, "one-begun", 60)
    step = w.first(own, 3)
    check("say ready" in step or "earlier words" in step, "the new step's agent begins anew", step[-900:])
    w.said(own, LAST, "plum")
    h.go(own, "then")
    # The stand-in does what it reads among the earlier words too: the person's message is there, and asks again.
    w.ran(own, "mine-begun", 60)
    h.go(own)
    w.answers(own, "plum")
    h.go(own, "then")
    text = w.first(own, 4)
    both = [step.count(x) + text.count(x) for x in (LATER, TEAL)]
    check(both == [1, 1], "and what the person's own turn carries still is told once in that conversation", json.dumps([both, step[-1500:], text[-1500:]]))
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/said_in_turn.rs crates/workroom/src/engine/cut_before.rs crates/workroom/src/engine/turn/begin.rs
# seconds: 25
def cut_told_during_unnamed(base, others):
    """A turn that began with nothing of the person's carries what they said to the next account, and is cut there before its
    agent has named a conversation: it starts again whole with all of it, or its item moves and the next agent is told it."""
    w = During(base, others, "cdh")
    h = w.h
    h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "claude,b"})
    w.accept()
    w.says_at("one", f"unnamed first\nsay one-begun\nwaitfor go\nlimit {RESTS}\nsay one-ran\noutcome done")
    items = []
    for title in ("Stays", "Moves"):
        t = h.new_task(w.p, "Work.", title=title, workflow="told")
        h.move(t, "one")
        w.unnamed(t, "first")
        h.go(t, "first")
        w.ran(t, "one-begun", 60)
        items.append(w.said(t))
    # The stand-in waits so once in a task, by a mark in the login folder that the next account's turn has too: without the
    # marks that turn waits as well.
    for mark in h.home.glob("login/s*/**/unnamed-first"):
        mark.unlink()
    for t in items:
        h.go(t, "then")
    for t in items:
        h.wait(t, lambda v: len(v["turns"]) == 2, 60)
        w.unnamed(t, "first")
    stays, moves = items
    names = w.rows("SELECT task_id, agent_session FROM sessions ORDER BY task_id")
    check(names == [(t, "") for t in items], "the turn on the next account is cut before its agent has named a conversation", json.dumps(names))
    w.cuts("a kill", *items)
    h.move(moves, "parked")
    w.accept()
    text = w.told_all(stays, 3, "cut before its agent began, the turn starts again with what it carried, once", LATER, TEAL, first="say one-ran")
    h.move(moves, "other")
    w.told_all(moves, 3, "and where its item moves the next agent is told it once, and that one before may have read it", LATER, TEAL)
    h.kill(signal.SIGTERM)


class KeptDuring(GoesOn):
    """One whose turns wait for the part of a plan that the person keeps, with what the parts here do."""
    rows, given, first = Heard.rows, Heard.given, Heard.first
    sends, asks, answers, said, told_all, told_none = During.sends, During.asks, During.answers, During.said, During.told_all, During.told_none

    def holds(self, change):
        """Cut the agent's turn with a pause, `change` how much is used, which a start of Workroom reads, and let it go on."""
        act = lambda what, **how: self.h.ok("POST", f"/api/orgs/default/agents/builder/{what}", how)
        act("pause", how="stop")
        until(lambda: any(self.line(t).get("for") == "paused" for t in self.items), "the turn to wait for its agent")
        before = {a: self.asked(a) for a in self.logins}
        self.h.kill(signal.SIGTERM)
        change()
        self.h.start()
        until(lambda: all(self.asked(a) > n for a, n in before.items()), "each account to be asked what is used")
        act("resume", how="all")


# fits: crates/workroom/src/engine/said_in_turn.rs crates/workroom/src/engine/turn/moving.rs crates/workroom/src/engine/kept_for_me.rs
# seconds: 25
def cut_told_during_kept(base, others):
    """A cut turn that the kept part would hold goes on with the next account, also where the first one refuses it, and is told
    there once what the person said in it. Cut again, it goes back to the first account in a new conversation, and so again."""
    w = KeptDuring(base, others, "cdi", {"b": 10, "c": 10}, week=10)
    h = w.h
    h.ok("POST", "/api/budgets", {"id": "b-turns", "scope": "account:b", "measure": "turns", "limit": 1, "period": "total", "tz": "UTC"})
    w.ran(h.new_task(w.p, "say uses-b", title="Uses b", kind="b", start=True), "uses-b")
    # The second step is started by the workflow alone: the kept part holds no turn that the person asked for.
    w.prompt_of("two", f"say second-ran\n{HEARS}outcome done")
    t = w.flow("Kept")
    w.items = [t]
    w.ran(t, "second-ran")
    w.said(t)
    w.holds(lambda: w.used(85))
    w.told_all(t, 3, "on the account after the one that refuses, the turn has its request first, and then both once", LATER, TEAL, first="say second-ran")
    v = h.wait(t, lambda v: says(v).count("second-ran") == 2, 60)
    check(kind(v) == "c" and w.moves(t) == [("claude", "c")], "which the record says", json.dumps([kind(v), w.moves(t)]))
    w.said(t, LAST, "plum")
    w.holds(lambda: (w.used(5), w.used(90, login="c")))
    w.told_all(t, 4, "cut there and back on its first account, in a new conversation, it is told what was said in both turns once", LATER, TEAL, LAST, PLUM, first="say second-ran")
    check(kind(h.task(t)) == "claude", "on that account", kind(h.task(t)))
    h.kill(signal.SIGTERM)


class NoWords(Pausing):
    """One whose named agents speak the Agent Client Protocol, which carries no words with a no."""
    rows = Heard.rows

    def agent(self, id, name, text="careful-rule", more=""):
        (self.root / "agents" / f"{id}.md").write_text(f"---\nname: {name}\nkind: antigravity\n{more}---\n{text}\n")


# fits: crates/workroom/src/engine/said_in_turn.rs crates/workroom/src/engine/session.rs
# seconds: 15
def cut_told_during_acp(base, others):
    """The words with a no to an agent that can't be given them wait as the person's next message. The turn is cut before that
    goes, and the item moves: they are told once, as that message."""
    token = base / "cdj-sign-in"
    token.write_text("not a real sign-in\n")
    w = NoWords(base, others, "cdj", env={"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_LOGIN_FILE": str(token),
                "WORKROOM_AGENT_ARGS": "acp --sign-in .gemini/antigravity-cli/antigravity-oauth-token --empty-mcp-config", "WORKROOM_AGENT_EGRESS": ""})
    h = w.h
    steps = [step_yaml(id, id.title(), "active", agent=agent, prompt=w.says_at(id, does), on={"enter": ["start_agent"]}, outcomes={"done": "end"})
             for id, agent, does in (("one", "careful", "bash echo first\nwaitfor go"), ("two", "quick", "say two-ran"))]
    w.flow("nos", *steps)
    t = h.new_task(w.p, "Work.", title="A no", workflow="nos")
    h.move(t, "one")
    asked = h.wait(t, lambda v: v["permissions"])["permissions"][0]["id"]
    h.ok("POST", f"/api/permissions/{asked}/answer", {"decision": "deny", "message": "not that one"})
    h.wait(t, lambda v: v["queued"])
    w.pause()
    w.held(t)
    h.move(t, "two")
    given = lambda: "\n".join(b for (b,) in w.rows("SELECT body FROM frames WHERE dir = 'out' AND turn_id > (SELECT MIN(id) FROM turns)") if "session/prompt" in b)
    until(lambda: "not that one" in given(), "the words with the no to go", 60)
    h.wait(t, rested, 60)
    check(given().count("not that one") == 1 and "About the request I said no to (echo first): not that one" in given() and "The person said no to" not in given(),
          "the words with a no are told once, as the person's message", given()[-2500:])
    h.kill(signal.SIGTERM)
