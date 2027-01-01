"""The flow check's parts about a turn that the part of a plan kept for the person would hold, and that goes on with the next
account of `agent.fallback` (`agent.kept_goes_on`), each in a Workroom of its own: `flow.py WORKROOM --only kept_goes_on`
runs the first alone. The class they share is in flow_kept_for_me.py."""
import json, pathlib, signal, time
from flow_kept_for_me import Kept, running
from flowlib import check, idle, record_of, rested, says, step_yaml, until, workflow_yaml

ONE, TWO, FILE = "make it blue", "green after all", "words of the file"
WORKS = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
kind = lambda v: v["task"]["kind"] or "claude"


class GoesOn(Kept):
    """One whose held turns go on along `fallback`. A part of each account's plan is kept; `claude` is past it."""
    def __init__(self, base, others, name, also, fallback="claude,b,c", on="on", **more):
        super().__init__(base, others, name, keep="claude=20,b=20,c=20", also=also,
                         agent=(f'kept_goes_on = "{on}"\n' if on else "") + f'fallback = "{fallback}"\n', **more)

    def set(self, key, value):
        said = self.h.ok("POST", "/api/settings", {"key": key, "value": value})
        if self.h.ok("GET", "/api/consent")["accepted"] is False:
            self.h.ok("POST", "/api/consent", {"hash": self.h.ok("GET", "/api/consent")["hash"]})
        return said.get("said", "")

    def prompt_of(self, step, text):
        (self.cfg.parent / "prompts" / f"{step}.md").write_text(text + "\n")

    def moves(self, t):
        return [(d["from"], d["to"]) for d in record_of(self.h, t, "task.runs_as")]

    def sent(self, t):
        return record_of(self.h, t, "prompt.send")

    def at_rest(self, t, turns, secs=40):
        return self.h.wait(t, lambda v: rested(v) and len(v["turns"]) == turns, secs)

    def tells_late(self):
        """The workflows of `worded`. Words, a comment and a file for an agent that could not start wait for the next one,
        which a blocker's end starts: nobody asked for that turn."""
        self.prompt_of("gone", "told")
        self.prompt_of("told", "told all\nsay step-ran\noutcome done")
        self.h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("part", "open", step_yaml("open", "Open", "backlog"), step_yaml("closed", "Closed", "done"))})
        self.h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("kept", "todo", step_yaml("todo", "To do", "backlog"),
            step_yaml("gone", "Gone", "active", agent="builder", prompt="prompts/gone.md", on={**WORKS, "comment": ["start_agent"]}, outcomes={"done": "end"}),
            step_yaml("hold", "Held", "waiting", on={"unblocked": ["move_to: next"]}, outcomes={"done": "end"}),
            step_yaml("next", "Next", "active", agent="builder", prompt="prompts/told.md", on=WORKS, outcomes={"done": "rest"}),
            step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}), step_yaml("end", "End", "done"))})

    def stops(self, t, n):
        said = lambda: [x for x in notes(self.h.task(t)) if x.startswith("The workflow stopped in the step")]
        return until(lambda: len(said()) == n and said(), "the start to be refused")[-1]

    def worded(self, title):
        """An item whose agent could not be told ONE, given with a move, nor TWO, a comment with a file; its next turn
        starts by itself."""
        h = self.h
        self.prompt_of("gone", "told")
        first = h.new_task(self.p, "say blocker", title=f"Before {title}", workflow="part")
        t = h.new_task(self.p, "Work.", title=title, workflow="kept")
        h.ok("POST", f"/api/tasks/{t}/links", {"task": first, "as": "blocked_by"})
        (self.cfg.parent / "prompts" / "gone.md").unlink()
        h.move(t, "gone", message=ONE); self.stops(t, 1)
        h.prompt(t, TWO, attachments=[{"name": "list.txt", "text": FILE}]); self.stops(t, 2)
        h.move(t, "hold")
        h.move(first, "closed")
        return t

    def told_once(self, t, what):
        self.ran(t, "step-ran")
        v = self.h.wait(t, rested)
        # The stand-in says it a second time with the outcome behind it, which is no other turn.
        prompts = "\n".join(x for x in says(v) if x.startswith("told: ") and not x.endswith("OUTCOME: done"))
        check([prompts.count(x) for x in (ONE, TWO, FILE)] == [1, 1, 1] and len(v["turns"]) == 1, what, json.dumps([prompts, notes(v)])[:1200])
        return v


# fits: crates/workroom/src/engine/kept_for_me.rs crates/workroom/src/engine/turn/moving.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/writer.rs
# seconds: 28
def kept_goes_on(base, others):
    """A workflow's step that the kept part would hold starts on the next account that can take it, which the item, its
    agent and the record say with the reason; it stays there. With none free it waits as ever, and for room on the next
    account it waits there. What the person asks for stays on its own account."""
    try:
        w = GoesOn(base, others, "kgo", {"b": 40, "c": 90})
        h, p = w.h, w.p
        w.prompt_of("two", "heard\nsay second-ran\noutcome done")

        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("stays", "todo", step_yaml("todo", "To do", "backlog"),
            step_yaml("one", "First", "active", agent="builder", prompt="prompts/one.md", on=WORKS, outcomes={"done": "two"}),
            step_yaml("two", "Second", "active", agent="builder", prompt="prompts/two.md", on={"enter": ["start_agent"]}, outcomes={"done": "end"}),
            step_yaml("end", "End", "done"))})
        f = w.flow("Goes on", "stays")
        w.ran(f)
        v = w.at_rest(f, 2)
        note = [n for n in notes(v) if "goes on as" in n]
        told = "\n".join(says(v))
        said = record_of(h, f, "task.runs_as")
        check(kind(v) == "b" and v["task"]["agent_on"] == {"agent": "builder", "name": "Builder"} and len(note) == 1
              and all(x in note[0] for x in ("You keep the last 20% of", "“Weekly limit” is 85% used", "as Second plan (agent.fallback)", "in a new conversation")),
              "a step that the kept part would hold starts on the next account, and the item says why", json.dumps([kind(v), v["task"]["agent_on"], note]))
        check("moved from the account claude, whose last 20% the person keeps for themselves and whose “Weekly limit” is 85% used, to b" in told
              and "usage limit, to" not in told and " rests" not in note[0], "its agent is told the same first", told[:900])
        check(len(said) == 1 and {k: said[0][k] for k in ("from", "to", "why", "limit", "used_percent", "kept_percent")}
              == {"from": "claude", "to": "b", "why": "kept for the person", "limit": "Weekly limit", "used_percent": 85, "kept_percent": 20}
              and not record_of(h, f, "task.account_fallback"), "and so does the record, which speaks of no rest", json.dumps(said))
        h.prompt(f, "say third-ran")
        v = w.ran(f, "third-ran")
        check(kind(v) == "b" and w.sent(f)[2]["resumes"] and w.sent(f)[2]["resumes"] == v["sessions"][0]["agent_session"] and len(w.moves(f)) == 1,
              "its next turn stays there, in the same conversation", json.dumps([[x["resumes"] for x in w.sent(f)], v["sessions"], notes(v)[-4:]])[:1500])

        # What the person asks for stays: what they start, a side question and attempts.
        mine = h.new_task(p, "say mine-ran", title="Mine", start=True)
        w.ran(mine, "mine-ran")
        side = h.ok("POST", f"/api/tasks/{mine}/sides", {"text": "say aside-ran"})["side"]
        until(lambda: "aside-ran" in says(h.ok("GET", f"/api/tasks/{mine}/sides/{side}")), "the side question's answer")
        two = h.ok("POST", f"/api/projects/{p}/tries", {"title": "Same work", "prompt": "say tried", "attempts": [{"kind": "claude"}, {"kind": "claude"}]})
        h.ok("POST", f"/api/projects/{p}/tries/{two['id']}/start")
        theirs = [mine] + [a["task"] for a in two["attempts"]]
        for t in theirs[1:]:
            w.ran(t, "tried")
        check([kind(h.task(t)) for t in theirs] == ["claude"] * 3 and not any(w.moves(t) for t in theirs), "what the person starts, asks on the side or gives to two agents stays on its account")

        # The turn of an agent the person paused waits for that agent, and moves once it is started again.
        h.ok("POST", "/api/orgs/default/agents/poet/pause", {"how": "finish"})
        paused = w.flow("Paused", "sonnet")
        until(lambda: w.line(paused).get("for") == "paused", "the turn to wait for its agent")
        before = kind(h.task(paused))
        h.ok("POST", "/api/orgs/default/agents/poet/resume", {"how": "all"})
        w.ran(paused)
        check(before == "claude" and w.moves(paused) == [("claude", "b")], "a paused agent's turn waits for that agent, and goes on once it is started again", json.dumps([before, w.moves(paused)]))

        # No room on the next account: it waits there. What the person asks for sends the turn on its own account at once.
        w.set("agent.turns_at_once", "b=1")
        busy = h.new_task(p, "waitfor go", title="Has b", kind="b", start=True)
        h.wait(busy, running)
        waits, asked, now = [w.flow(x) for x in ("Waits for room", "Written to", "Started anyway")]
        for t in (waits, asked, now):
            until(lambda: w.line(t).get("for") == "account", f"task {t} to wait for room")
        l = w.line(waits)
        check("Second plan" in l["why"] and kind(h.task(waits)) == "claude", "with no room on the next account it waits for room there, and the task names it", json.dumps(l))
        h.prompt(asked, "say heard-you")
        status, _ = w.act(now, "now")
        v = w.ran(asked, "heard-you")
        check(says(v).index("second-ran") < says(v).index("heard-you") and kind(v) == "claude" and not w.moves(asked),
              "the person's message sends the turn that waits for that room on its own account, and then comes itself", json.dumps(says(v)))
        v = w.ran(now)
        check(status == 200 and kind(v) == "claude" and not w.moves(now), "so does \"Start it now anyway\"", str(status))
        check(w.line(waits).get("for") == "account", "and the one nobody asked for waits on")
        h.go(busy)
        v = w.ran(waits)
        check(w.moves(waits) == [("claude", "b")], "it starts there once there is room")

        # The next account is past its own part: the one after. All are: it waits, in the words of a hold.
        w.used(90, login="b"); w.used(10, login="c")
        w.later(400)
        g = w.flow("Passes b")
        w.ran(g)
        check(w.moves(g) == [("claude", "c")], "one that is past its own kept part is passed over", json.dumps(w.moves(g)))
        w.used(95, login="c")
        w.later(400)
        none = w.flow("None is free")
        l = w.held(none)
        check(l["words"] == "Waiting for a limit to reset" and "you keep the last 20% of" in l["why"] and "“Weekly limit” is 85% used" in l["why"] and "when the limit resets" in l["why"]
              and kind(h.task(none)) == "claude" and not w.moves(none), "with all of them past theirs it waits for its own account, in the words of a hold", json.dumps(l))
        h.kill(signal.SIGTERM)
    except (AssertionError, KeyError, TypeError, StopIteration, IndexError) as err:
        check(False, "the checks of held turns that go on go through", f"{type(err).__name__}: {str(err)[:900]}")


# fits: crates/workroom/src/engine/kept_for_me.rs crates/workroom/src/engine/turn/moving.rs crates/workroom/src/engine/settings_page.rs
# seconds: 25
def kept_goes_on_refused(base, others):
    """An account that refuses the turn is passed over, and the turn keeps all it was to say. With the choice off nothing
    changes. Saving it says what it cannot do, and what may cost money."""
    try:
        w = GoesOn(base, others, "kgr", {"b": 10, "c": 10}, on="off")
        h, p = w.h, w.p
        off = w.flow("Choice off")
        w.held(off)
        check(kind(h.task(off)) == "claude" and not w.moves(off), "with the choice off it waits, though the next account is free")
        w.act(off, "out")

        # What saving it says.
        h.ok("POST", "/api/accounts", {"id": "paid", "kind": "claude", "label": "Paid by use", "api": "anthropic"})
        w.set("agent.kinds", "claude,b,c,paid")
        said = {}
        for accounts in ("", "claude", "claude,b,paid", "claude,b,c"):
            w.set("agent.fallback", accounts)
            w.set("agent.kept_goes_on", "off")
            said[accounts] = w.set("agent.kept_goes_on", "on")
        nobody = "There is no next account yet"
        check(all(nobody in said[x] and "Accounts to go on with at a usage limit" in said[x] for x in ("", "claude")) and nobody not in said["claude,b,c"],
              "with no list, or a list of one, saving it says that there is no next account and how to list them", json.dumps(said))
        check("use an API key, and work that goes on there costs money: Paid by use." in said["claude,b,paid"] and "API key" not in said["claude,b,c"],
              "and it names the listed accounts that cost money", json.dumps(said["claude,b,paid"]))
        w.set("agent.fallback", "")
        alone = w.flow("No list")
        w.held(alone)
        w.act(alone, "out")
        w.set("agent.fallback", "claude,b,c")

        # b takes no more turns.
        h.ok("POST", "/api/budgets", {"id": "b-turns", "scope": "account:b", "measure": "turns", "limit": 1, "period": "total", "tz": "UTC"})
        w.ran(h.new_task(p, "say uses-b", title="Uses b", kind="b", start=True), "uses-b")
        w.tells_late()
        t = w.worded("One after takes it")
        v = w.told_once(t, "the next account refuses the turn and the one after takes it: its agent is told the words, the comment and the file once each")
        refusals = lambda v: [n for n in notes(v) if n.startswith("This turn could not start as Second plan: ") and "is used up" in n
                              and n.endswith("Second plan is passed over until the turn starts.")]
        check(w.moves(t) == [("claude", "c")] and len(refusals(v)) == 1, "and the item says once who refused it", json.dumps([w.moves(t), notes(v)])[:900])

        w.set("agent.fallback", "claude,b")
        t = w.worded("No other is left")
        w.held(t)
        for _ in range(4):  # some looks along the line, in which b must not be tried again
            w.later(30); time.sleep(0.7)
        v = h.task(t)
        check(kind(v) == "claude" and not w.moves(t) and not v["turns"] and len(refusals(v)) == 1, "with no other account the item has its own account, waits, and says so once", json.dumps([kind(v), notes(v)])[:900])
        w.reset -= 29 * 3600
        w.used(3)
        w.later(31 * 3600)
        v = w.told_once(t, "and after the reset its own account's agent is told all of it once")
        check(kind(v) == "claude" and not w.moves(t), "on its own account")
        h.kill(signal.SIGTERM)
    except (AssertionError, KeyError, TypeError, StopIteration, IndexError) as err:
        check(False, "the checks of an account that refuses go through", f"{type(err).__name__}: {str(err)[:900]}")


# fits: crates/workroom/src/engine/turn/moving.rs crates/workroom/src/engine/budgets.rs
# seconds: 20
def kept_goes_on_not_its_own(base, others):
    """A refusal that is not the next account's own (the sandbox's folder can't be written, a budget of the project's) names
    no account and ends the start at once: the step stops for the person, and what they said stays with the item."""
    try:
        w = GoesOn(base, others, "kgn", {"b": 10, "c": 10})
        h, p = w.h, w.p
        w.tells_late()
        sessions = pathlib.Path(h.home) / "sessions"
        sessions.mkdir(exist_ok=True)
        named = lambda v: [n for n in notes(v) if "passed over" in n or "could not start as" in n]
        stands = lambda v: kind(v) == "claude" and not v["turns"] and not named(v) and not w.line(v["task"]["id"])
        sessions.chmod(0o555)
        t = w.worded("No folder")
        why = w.stops(t, 3)
        v = h.task(t)
        check(stands(v) and "ession" in why, "a start that fails for the sandbox's folder names no account and stops for the person", json.dumps([kind(v), w.line(t), notes(v)])[:1500])
        sessions.chmod(0o755)
        h.move(t, "next", again=True)
        w.told_once(t, "and the words, the comment and the file are told once when the step runs again")

        h.ok("POST", "/api/budgets", {"id": "lab", "scope": f"project:{w.repo}", "measure": "turns", "limit": 1, "period": "total", "tz": "UTC"})
        t = w.worded("Project's budget")
        w.stops(t, 3)
        time.sleep(1)  # a second try that must not come
        v = h.task(t)
        check(stands(v) and len([n for n in notes(v) if n.startswith("Budget: ")]) == 1 and len(record_of(h, t, "budget.stop")) == 1,
              "a used up budget of the project's is said once, with no account's name, and the step stops", json.dumps([kind(v), w.line(t), notes(v)])[:1500])
        h.kill(signal.SIGTERM)
    except (AssertionError, KeyError, TypeError, StopIteration, IndexError) as err:
        check(False, "the checks of a refusal that is not the account's go through", f"{type(err).__name__}: {str(err)[:900]}")


# fits: crates/workroom/src/engine/turn/moving.rs crates/workroom/src/engine/opening.rs crates/workroom/src/engine/writer.rs
# seconds: 28
def kept_goes_on_cut(base, others):
    """A stop of Workroom between the move and the turn undoes the move, and the turn runs once. An item that goes back to an
    account it wrote its work on goes on in its conversation there. A coordinator's own turn goes on too."""
    try:
        slow = base / "kgc-slow"
        w = GoesOn(base, others, "kgc", {"b": 10}, fallback="claude,b", on="off", env={"WORKROOM_TEST_SLOW_START": str(slow)})
        h, p = w.h, w.p
        t = w.flow("A slow start")
        w.held(t)
        slow.write_text("")
        w.set("agent.kept_goes_on", "on")
        until(lambda: slow.read_text() == "waits", "the start to stand after the move")
        between = kind(h.task(t))
        h.kill()
        w.cfg.write_text(w.cfg.read_text().replace('kept_goes_on = "on"', 'kept_goes_on = "off"'))
        slow.unlink()
        h.start()
        w.held(t)
        v = h.task(t)
        check(between == "b" and kind(v) == "claude" and not w.moves(t) and len(v["turns"]) == 1, "a stop after the move and before the turn leaves the item on its own account, in the line", json.dumps([between, kind(v)]))
        w.set("agent.kept_goes_on", "on")
        w.ran(t)
        time.sleep(2)  # a second start that must not come
        v = h.wait(t, rested)
        check(len(v["turns"]) == 2 and w.moves(t) == [("claude", "b")] and len([n for n in notes(v) if "goes on as Second plan" in n]) == 1,
              "it goes on once, and the conversation and the record say why it moved", json.dumps([w.moves(t), notes(v)])[:900])
        h.kill(signal.SIGTERM); h.start()
        check(kind(h.task(t)) == "b", "a later start of Workroom leaves a move whose turn was written as it is")

        # Written on b, read there by another agent, and written again: each step's agent starts from its own account.
        w.prompt_of("build", "writenow page.txt words\noutcome done")
        w.prompt_of("read", "say reads\noutcome changes")
        w.prompt_of("again", "heard\nsay built-again\noutcome done")
        (w.cfg.parent / "agents" / "reader.md").write_text("---\nname: Reader\nkind: claude\n---\nRead.\n")
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("back", "todo", step_yaml("todo", "To do", "backlog"),
            step_yaml("first", "First", "active", agent="reader", prompt="prompts/one.md", on=WORKS, outcomes={"done": "build"}),
            step_yaml("build", "Building", "active", agent="builder", prompt="prompts/build.md", on=WORKS, outcomes={"done": "read"}),
            step_yaml("read", "Reading", "active", agent="reader", prompt="prompts/read.md", access="read", on=WORKS, outcomes={"changes": "again"}),
            step_yaml("again", "Again", "active", agent="builder", prompt="prompts/again.md", on=WORKS, outcomes={"done": "rest"}),
            step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}), step_yaml("end", "End", "done"))})
        item = h.new_task(p, "Write a page.", title="Goes back", workflow="back", mode="accept-edits")
        h.move(item, "first")
        w.ran(item, "built-again")
        v = h.wait(item, rested)
        sent, moved = w.sent(item), [n for n in notes(v) if "goes on as Second plan" in n]
        check(w.moves(item) == [("claude", "b")] * 3 and len(sent) == 4 and [bool(s["resumes"]) for s in sent] == [False, False, False, True],
              "an item that goes back to the account it wrote its work on goes on in the conversation it had there", json.dumps([w.moves(item), [s["resumes"] for s in sent], notes(v)])[:1500])
        check("in its earlier conversation" in moved[-1] and "in a new conversation" in moved[0] and "this is your earlier one, in the same work. Look at what is there before you go on." in "\n".join(says(v)), "which the item says, and its agent is told", json.dumps([moved, says(v)])[:1500])

        # A coordinator, and the task it starts.
        lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make"})["task"]
        h.wait(lead, idle)
        h.prompt(lead, 'wr start_task {"title": "Led", "prompt": "say led-ran"}')
        led = until(lambda: next((x["id"] for x in h.ok("GET", "/api/state")["tasks"] if x["title"] == "Led"), None), "the coordinator's task")
        w.ran(led, "led-ran")
        until(lambda: w.moves(lead), "the coordinator's own turn to go on")
        check(w.moves(led) == w.moves(lead) == [("claude", "b")], "a coordinator's own turn goes on with the next account, and so does the task it starts", json.dumps([w.moves(led), w.moves(lead)]))
        h.kill(signal.SIGTERM)
    except (AssertionError, KeyError, TypeError, StopIteration, IndexError) as err:
        check(False, "the checks of a stop between the move and the turn go through", f"{type(err).__name__}: {str(err)[:900]}")


# fits: crates/workroom/src/engine/kept_for_me.rs crates/workroom/src/engine/rest.rs
# seconds: 15
def kept_goes_on_rest(base, others):
    """The step's own account rests after its usage limit, and the next one of `agent.fallback` is past the part kept of it.
    With nothing chosen the item goes to that one as ever, whose kept part holds it; with the choice on it goes to the one
    after, and what is said of it is the rest."""
    try:
        w = GoesOn(base, others, "kgs", {"b": 90, "c": 10}, fallback="claude", on=None, week=10)
        h, p = w.h, w.p
        w.prompt_of("one", "say first-ran\nwaitfor go\noutcome done")
        f = w.flow("Its own rests")
        w.ran(f, "first-ran")
        h.wait(h.new_task(p, "limit 3000", title="Reaches its limit", start=True), lambda v: idle(v) and v["task"]["resumes_at"])
        w.set("agent.fallback", "claude,b,c")
        h.go(f)
        l = w.held(f)
        v = h.task(f)
        check("first-ran" in says(v) and "second-ran" not in says(v) and "you keep the last 20% of Second plan" in l["why"] and "“Weekly limit” is 90% used" in l["why"],
              "with nothing chosen, the next account's own kept part holds the turn", json.dumps([l, kind(v)]))
        w.set("agent.kept_goes_on", "on")
        v = w.ran(f)
        last = [n for n in notes(v) if "goes on as" in n][-1]
        check(kind(v) == "c" and record_of(h, f, "task.account_fallback")[-1]["to"] == "c" and not w.moves(f) and " rests until " in last and "You keep" not in last,
              "with the choice on it goes to the one after, and the rest is the reason", json.dumps([kind(v), last]))
        h.kill(signal.SIGTERM)
    except (AssertionError, KeyError, TypeError, StopIteration, IndexError) as err:
        check(False, "the checks of an account that rests beside a kept one go through", f"{type(err).__name__}: {str(err)[:900]}")
