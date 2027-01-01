"""The flow check's parts about the start of a workflow's step whose account rests after its usage limit, each in a Workroom of
its own: `flow.py WORKROOM --only step_rests` runs the first alone. The start waits for the reset by itself. The parts share the
class here, and what is in flow_cut_moved.py."""
import json, pathlib, signal, subprocess, time
from flow_account_limits import HOUR, MARGIN
from flow_agent_pause import notes, WORKS
from flow_cut_moved import flow_of, Moved, prompts_of
from flow_unreadable_copy import gone
from flowlib import check, idle, record_of, says, step_yaml, until, workflow_yaml, WORKROOM

RESTS, OWN, ANY = "Waiting for a limit to reset: ", "set another account for this step's agent on the Agents page and run this step again", "give the item another account"
ONE = "make it blue"
told = lambda v: [n for n in notes(v) if n.startswith(RESTS)]
waits = lambda v: v["task"]["waits"] or {}


class Rests(Moved):
    """One with a workflow `rests`: `first` runs on the second account and its outcome leads to `two`, whose agent is on the
    first, as those of `three` and `talk` (which a message starts) are; `plain` names no agent. The turn of `cuts` is cut once
    by its limit, and `words` takes the person's messages."""
    def __init__(self, base, others, name, holds=()):
        super().__init__(base, others, name, "say one-ran\noutcome done", holds)
        for file, text in (("first", "say first-ran\noutcome done"), ("work", "say work-ran\noutcome done"), ("talk", "say talk-ran\noutcome done"),
                           ("cuts", "say cut-begun\nwaitfor go\nlimit 1800\nsay cut-ran\noutcome done"), ("words", "say words-ran")):
            self.says_at(file, text)
        works = lambda id, agent, prompt="work", to="parked", on=WORKS: step_yaml(id, id.title(), "active", **({"agent": agent} if agent else {}), prompt=f"prompts/{prompt}.md", on=on, outcomes={"done": to})
        self.flow("rests", works("first", "free", "first", "two"), works("two", "quick"), works("three", "careful"), works("plain", None),
                  works("talk", "careful", "talk", on={"enter": ["wait_for_person"], "comment": ["start_agent"], "turn_end": ["use_outcome"]}),
                  works("cuts", "careful", "cuts"), works("words", "careful", "words", on={"enter": ["start_agent"], "comment": ["start_agent"], "turn_end": ["wait_for_person"]}),
                  step_yaml("parked", "Parked", "waiting"))

    def clock_at(self):
        return int(time.time()) + self.ahead

    def rest(self, seconds=2 * HOUR, agent="quick"):
        """The account of an agent reaches its limit, by default two hours from now. Says until when it rests."""
        self.limited(self.new(f"limit {seconds}", f"Rests {agent}", agent=agent, workflow="simple"))
        return self.rows("SELECT MAX(until) FROM account_rest WHERE account = ?", "b" if agent == "free" else "claude")[0][0]

    def had_one(self, title):
        """An item that has had a turn, in a step where nothing starts."""
        t = self.made(title, "parked")
        self.h.ok("POST", f"/api/tasks/{t}/start", {"here": True})
        self.turns(t, 1)
        return t

    def made(self, title, step=None, **more):
        t = self.h.new_task(self.p, "Work.", title=title, workflow="rests", **more)
        if step:
            self.h.move(t, step)
        return t

    def rests(self, t, at=None, times=1):
        """The item once its step's start waits for a reset, which is `at`, and its conversation has said so at least `times`
        times: it does that a moment after the start has begun to wait."""
        v = self.h.wait(t, lambda v: waits(v).get("for") == "limit" and v["task"]["state"] in ("idle", "new") and len(told(v)) >= times)
        if at:
            w = waits(v)
            needs = self.h.ok("GET", "/api/state")["needs_you"]["tasks"]
            check(w["at"] == at + MARGIN and w["words"].startswith("resting until ") and v["task"]["line"] is None and t not in needs and not flow_of(v).get("waiting"),
                  f"{v['task']['title']}: it says until when it rests, one reason alone, and needs nobody", json.dumps([w, at, v["task"]["line"], needs, flow_of(v)])[:900])
        return v

    def goes_at(self, at):
        """The clock stands three seconds before what waits for the reset `at` may go."""
        self.later(at + MARGIN - 3 - self.clock_at())

    def began(self, t, n):
        return self.h.task(t)["turns"][n - 1]["started_ts"] + self.ahead

    def program(self, *args):
        ran = subprocess.run([WORKROOM, "task", *args, "--port", self.h.url.rsplit(":", 1)[1]], env=self.h.env, text=True, capture_output=True, timeout=60)
        return ran.stdout + ran.stderr

    def accounts(self, order):
        self.h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": order})
        self.h.ok("POST", "/api/consent", {"hash": self.h.ok("GET", "/api/consent")["hash"]})


# fits: crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/waits.rs
# seconds: 40
def step_rests(base, others):
    """A step whose agent's account rests, come to by an outcome, a move, a schedule and a coordinator's start, waits for the reset
    and starts once then, 15 seconds after it, with its own request. Over a restart too; and not once the item has left it."""
    w = Rests(base, others, "sr")
    h, p = w.h, w.p
    h.ok("POST", "/api/orgs/default/workflows", {"text": "schema: 1\nid: routine\nname: routine\nstart: look\n\nsteps:\n"
        + step_yaml("look", "Looking", "active", agent="careful", prompt="prompts/work.md", on=WORKS, outcomes={"done": "end"}) + "\n" + step_yaml("end", "End", "done")
        + "\nschedules:\n  - id: tick\n    cron: \"0 0 1 1 *\"\n    title: Each time\n    project: letters\n"})
    subprocess.run([WORKROOM, "config", "project", str(base / "repo-sr-a"), "set", "intake", "letters"], env=h.env, check=True, capture_output=True, timeout=60)
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("led", "go", step_yaml("go", "Go", "active", agent="quick", prompt="prompts/work.md", on=WORKS, outcomes={"done": "end"}), step_yaml("end", "End", "done"))})
    h.ok("POST", f"/api/projects/{p}/settings", {"key": "workflow", "value": "led"})
    lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make", "agent": "free"})["task"]
    h.wait(lead, idle)
    at = w.rest()

    t = {"By an outcome": w.made("By an outcome", "first"), "By a move": w.made("By a move", "two")}
    t["By a schedule"] = h.ok("POST", "/api/schedules/default/routine/tick/fire")["task"]["id"]
    h.prompt(lead, 'wr start_task {"title": "Led", "prompt": "Work."}')
    t["Led"] = until(lambda: next((x["id"] for x in h.ok("GET", "/api/state")["tasks"] if x["title"] == "Led"), None), "the coordinator's task")
    t |= {name: w.made(name, "two") for name in ("Out and back", "Away", "To another step", "A message")}
    t["No agent named"] = w.made("No agent named", "plain")
    t["A comment"] = w.made("A comment", "talk")
    h.prompt(t["A comment"], ONE)
    had = {"By an outcome": 1}
    for name, x in t.items():
        v = w.rests(x, at)
        said = told(v)
        check(len(said) == 1 and (ANY if name == "No agent named" else OWN) in said[0] and "move " in said[0] and "starts by itself then" in said[0]
              and not any("Not started" in n or "when there is room" in n for n in notes(v)) and len(v["turns"]) == had.get(name, 0),
              f"{name}: no turn starts, and the conversation says once why, until when and what the person can do", json.dumps(notes(v))[-1500:])
    words = " ".join(says(h.wait(lead, lambda v: idle(v) and "Made task" in " ".join(says(v)))))
    check("Its account rests until 20" in words and "its next turn starts by itself then" in words and "do not start it again" in words and "and started it" not in words, "a coordinator that starts such a task is told that it starts by itself and when", words[-600:])
    x = t["By a move"]
    check("resting until" in w.program("show", str(x)) and "waited for its account's rest" in w.program("times", str(x)), "`workroom task` says that it rests, and its times name the limit", w.program("show", str(x)) + w.program("times", str(x)))
    here, said = h.call("POST", f"/api/tasks/{w.made('Here', None)}/start", {"here": True})
    alone, plain = h.call("POST", f"/api/tasks/{w.new('say never', 'Plain', agent=None, start=False, workflow='simple')}/start")
    check(here == alone == 409 and "rests until" in said["error"] and "rests until" in plain["error"], "a plain start, and one of the agent where the item is, are refused as before", json.dumps([here, said, alone, plain]))

    # What comes meanwhile.
    h.prompt(t["A message"], "say mine-ran")
    h.move(t["Out and back"], "parked"), h.move(t["Out and back"], "two")
    h.move(t["Away"], "parked")
    h.move(t["To another step"], "three")
    asks = w.new("quiet\nwr send_message " + json.dumps({"to": t["By an outcome"], "text": "say asked-ran", "needs_reply": True}), "Asks", agent="free", workflow="simple")
    heard = " ".join(says(h.wait(asks, lambda v: idle(v) and v["turns"])))
    check("or for a usage limit to reset; its agent starts by itself then" in heard, "another agent that writes to such an item is told what it waits for", heard[-500:])
    for name in ("Out and back", "To another step"):
        w.rests(t[name], at, times=2)
    h.kill(signal.SIGTERM)
    h.start()
    for name in ("By an outcome", "By a move", "By a schedule", "Out and back", "A message"):
        check(len(told(w.rests(t[name], at))) == (2 if name == "Out and back" else 1), f"{name}: after a restart it waits as before, and nothing is said again")
    check(not waits(h.task(t["Away"])), "an item that was moved away waits for nothing")
    counts = [len(h.task(x)["turns"]) for x in t.values()]
    check(counts == [had.get(name, 0) for name in t], "nothing has started before the reset", str(counts))

    w.goes_at(at)
    for name, x in t.items():
        if name == "Away":
            continue
        n = had.get(name, 0) + 1
        v = h.wait(x, lambda v: len(v["turns"]) >= n and v["turns"][n - 1]["state"] == "done", 90)
        ran = "talk-ran" if name == "A comment" else "work-ran"
        check(f"say {ran}" in v["turns"][n - 1]["prompt"] and w.began(x, n) >= at + MARGIN, f"{name}: it starts 15 seconds after the reset, with the step's own request",
              json.dumps([prompts_of(v)[-1][-300:], w.began(x, n) - at]))
    v = w.turns(t["A message"], 2)
    check("say mine-ran" in v["turns"][1]["prompt"] and "work-ran" in says(v), "a message written meanwhile goes after the step's turn, in one of its own", json.dumps(prompts_of(v))[-600:])
    check(w.given(h.task(t["A comment"])["turns"][0]["id"])[0][0].count(ONE) == 1, "the words that set a step's start off go with it, once")
    more = {"By an outcome": 2, "A message": 2, "Away": 0}
    counts = dict(zip(t, w.quiet(*t.values())))
    check(counts == {name: more.get(name, 1) for name in t}, "each has started once, and nothing where the item had left the step", json.dumps(counts))
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/rest.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/turn_behind.rs
# seconds: 35
def step_rests_accounts(base, others):
    """Two accounts of `agent.fallback` rest, the second free first: a step's start waits for that one and runs there. The
    person's own cut turn goes on after it where both wait. Before that a start is let go sooner in each
    of the two ways that the conversation names."""
    w = Rests(base, others, "sa")
    h = w.h
    mine = w.had_one("Mine and the step's")
    h.prompt(mine, f"limit {3 * HOUR}\nsay mine-ran")
    w.limited(mine)
    late = record_of(h, mine, "account.rest")[0]["until"]

    # With no list: the account of the step's agent changed on the Agents page, and the item given another account.
    other, given = w.made("Another account for its agent", "three"), w.made("Given another account", "plain")
    w.rests(other, late), w.rests(given, late)
    w.agent("careful", "Careful reviewer", more="account: b\n")
    check(w.quiet(other) == [0], "an agent's other account alone moves nothing")
    h.move(other, "three", again=True)
    v = w.ran(other, "work-ran")
    check(v["task"]["kind"] == "b" and len(v["turns"]) == 1, "run again, the step starts at once on the account its agent has now", v["task"]["kind"])
    h.ok("POST", f"/api/tasks/{given}/runs-as", {"runs_as": "b"})
    v = w.ran(given, "work-ran")
    check(v["task"]["kind"] == "b" and len(v["turns"]) == 1, "an item in a step that names no agent goes on at once on the account it is given", v["task"]["kind"])

    soon = w.rest(HOUR, "free")
    w.accounts("claude,b")
    first = w.made("Free first", "two")
    w.rests(first, soon)
    check("Second" in told(h.task(first))[0], "the account that is free first is named", told(h.task(first))[0])
    h.move(mine, "two")
    until(lambda: told(h.task(mine)), "the step's start to wait")  # until then the person's cut turn waits, for its own account
    v = w.rests(mine, soon)
    check(len(v["turns"]) == 2 and not any("does not go on" in n for n in notes(v)), "the step's start waits before the person's own cut turn, which is kept", json.dumps(notes(v)[-3:]))
    w.goes_at(soon)
    v = w.ran(first, "work-ran", 60)
    check(v["task"]["kind"] == "b" and w.began(first, 1) >= soon + MARGIN and len(v["turns"]) == 1, "the start goes on the account that is free first, 15 seconds after its reset", json.dumps([v["task"]["kind"], w.began(first, 1) - soon]))
    w.ran(mine, "work-ran", 60)
    went = w.began(mine, 3)
    check(w.quiet(mine) == [3], "while the person's cut turn waits for its own account")
    w.goes_at(late)
    # Its words hold the limit, which cuts it in its new conversation too: that it starts is what counts.
    v = h.wait(mine, lambda v: len(v["turns"]) == 4, 90)
    check(w.quiet(mine) == [4], "each of the item with both starts once")
    account = [x[0] for x in w.rows("SELECT m.account FROM meter m JOIN turns t ON t.id = m.turn_id JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ? ORDER BY t.id", mine)]
    check("say work-ran" in v["turns"][2]["prompt"] and "say mine-ran" in v["turns"][3]["prompt"] and account[2:] == ["b", "claude"] and soon + MARGIN <= went < late and w.began(mine, 4) >= late + MARGIN,
          "the step's of the item with both goes there too, and the person's after it on its own account", json.dumps([account, prompts_of(v)])[-900:])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/attached.rs crates/workroom/src/engine/rest.rs
# seconds: 35
def step_rests_again(base, others):
    """A step that is run again while its cut turn waits for the reset: the start waits in its place, with what the person had
    said to the cut one, and the item says that this one does not go on. And a limit whose program gave no time."""
    w = Rests(base, others, "sg")
    h = w.h
    cut, words = w.made("Cut", "cuts"), w.made("Its words", "words")
    w.turns(words, 1), w.ran(cut, "cut-begun")
    h.prompt(words, f"{ONE}\nlimit 1800")
    w.limited(words)
    h.go(cut)
    w.limited(cut)
    at = w.rows("SELECT until FROM account_rest")[0][0]
    for t, step, n in ((cut, "cuts", 1), (words, "words", 2)):
        # Twice, as a person does who sees nothing start. It waits for the reset before each of them already, so what it says
        # of this one is what shows that the start waits too.
        for times in (1, 2):
            h.move(t, step, again=True)
            h.wait(t, lambda v: len(told(v)) == times)
        v = w.rests(t, at)
        check(sum("The turn that was cut does not go on" in x for x in notes(v)) == 1 and not any("has left the step" in x for x in notes(v)) and len(told(v)) == 2 and len(v["turns"]) == n,
              f"{v['task']['title']}: the item says once that the cut turn does not go on, and each time it is run again until when the step waits", json.dumps(notes(v))[-1200:])
    w.goes_at(at)
    h.wait(cut, lambda v: says(v).count("cut-begun") == 2, 60)
    h.go(cut)
    w.ran(cut, "cut-ran", 60)
    v = w.turns(words, 3)
    text = w.given(v["turns"][2]["id"])[0][0]
    check(text.count(ONE) == 1 and "say words-ran" in text and says(v).count("words-ran") >= 2, "after the reset the step runs with what the person had said to the cut turn, once", text[-1500:])
    check(w.quiet(cut, words) == [2, 3], "each has started once")
    h.prompt(words, "say after-that")
    check(ONE not in w.sent(words, 4), "and the turn after that is told none of it again")

    at = w.rest("none")
    check(HOUR - 60 < at - w.clock_at() <= HOUR, "a limit that gives no time rests the account for an hour", str(at - w.clock_at()))
    t = w.made("No time given", "two")
    w.rests(t, at)
    w.goes_at(at)
    w.ran(t, "work-ran", 60)
    check(w.began(t, 1) >= at + MARGIN and w.quiet(t) == [1], "and a step's start waits for that hour and 15 seconds")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/copy_unread.rs crates/workroom/src/engine/turn/begin.rs
# seconds: 40
def step_rests_meanwhile(base, others):
    """What may change while a step's start waits for a reset: its folder can't be read, its agent is paused, the limit is over
    sooner, the budget is used up, its agent's file goes. None of them starts a turn that must not, or loses one in silence."""
    w = Rests(base, others, "sm")
    h = w.h
    folder, used, spent = (w.had_one(x) for x in ("Its folder", "Budget used up", "Budget used up before"))
    copy = pathlib.Path(h.task(folder)["task"]["worktree"])
    at = w.rest()
    paused = w.made("Its agent is paused", "three")
    h.move(folder, "two")
    w.rests(folder, at), w.rests(paused, at)
    gone(copy)
    w.pause()
    w.held(paused)
    w.goes_at(at)
    broke = "can't be read as a git copy any more"
    v = h.wait(folder, lambda v: flow_of(v).get("waiting") == "flagged" and any(broke in n for n in notes(v)), 60)  # the flag comes first
    said = [x for x in notes(v) if broke in x]
    check(len(said) == 1 and broke in flow_of(v)["why"] and w.quiet(folder, paused) == [1, 0] and folder in h.ok("GET", "/api/state")["needs_you"]["tasks"],
          "a folder that breaks meanwhile: at the reset the item says so once, starts no turn and needs the person", json.dumps([said, flow_of(v)])[:1500])
    w.again()
    w.ran(paused, "work-ran")
    check(w.quiet(paused) == [1], "an agent that is paused meanwhile: its start waits for the pause then, and goes once")

    at = w.rest(5 * HOUR)
    sooner = w.made("Sooner", "two")
    w.rests(sooner, at)
    w.rows("UPDATE account_rest SET until = ?", w.clock_at() + 60)
    check(waits(h.task(sooner))["at"] < at - HOUR, "a rest that ends sooner than was said: the item names the new time")
    w.later(60 + MARGIN)
    w.ran(sooner, "work-ran")
    check(w.quiet(sooner) == [1], "and its start goes then, once")

    at = w.rest(9 * HOUR)
    file = w.made("Its agent's file goes", "three")
    h.move(used, "two")
    w.rests(used, at), w.rests(file, at)
    h.ok("POST", "/api/budgets", {"id": "none", "scope": "item", "measure": "turns", "limit": 1, "period": "total"})
    h.move(spent, "two")
    v = h.wait(spent, lambda v: flow_of(v).get("waiting") == "flagged")
    check("budget" in flow_of(v)["why"] and not waits(v) and len(v["turns"]) == 1, "a budget that is used up refuses a step's start though the account rests", json.dumps(flow_of(v)))
    (w.root / "agents" / "careful.md").unlink()
    w.goes_at(at)
    v = h.wait(used, lambda v: flow_of(v).get("waiting") == "flagged", 60)
    check("budget" in flow_of(v)["why"] and w.quiet(used) == [1], "a budget that is used up meanwhile: at the reset the item needs the person, with that reason", json.dumps([flow_of(v), notes(v)[-3:]])[:1500])
    w.ran(file, "work-ran", 60)
    check(w.quiet(file) == [1], "an agent whose file goes meanwhile: its start, asked for before, goes once")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/waits.rs
# seconds: 15
def step_rests_room(base, others):
    """What the person started or wrote waits for room when another task's turn uses the account up: it stays in the line,
    where they can take it out, with the reset as the reason. Only a workflow's start says that it rests."""
    w = Rests(base, others, "sl")
    h, free = w.h, w.cfg.read_text()
    new = lambda prompt, title: w.new(prompt, title, agent=None, workflow="simple")
    wrote = new("say wrote-ready", "Wrote")
    w.turns(wrote, 1)
    w.cfg.write_text(free + '[machine]\nturns = "1"\n')
    runs = new("say begun\nwaitfor go\nlimit 1800", "Runs")
    w.ran(runs, "begun")
    started = new("say started-ran", "Started")
    h.prompt(wrote, "say wrote-ran")
    for t in (started, wrote):
        until(lambda: w.line(t).get("for") == "turns", f"task {t} to wait for room")
    h.go(runs)
    w.limited(runs)
    at = record_of(h, runs, "account.rest")[0]["until"]
    for t in (started, wrote):
        v = h.task(t)["task"]
        line = v["line"] or {}
        check(line.get("for") == "held" and "rests until" in line["why"] and v["waits"] is None,
              f"{v['title']}: it stays in the line, which says until when the account rests", json.dumps([line, v["waits"]]))
    h.ok("POST", f"/api/tasks/{started}/line/out")
    check(not w.line(started), "taken out of the line, it is out")
    w.cfg.write_text(free)
    w.goes_at(at)
    w.ran(wrote, "wrote-ran", 60)
    check(w.began(wrote, 2) >= at + MARGIN and w.quiet(started, wrote) == [0, 2], "15 seconds after the reset the message goes, once, and what was taken out does not start")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn/finish.rs crates/workroom/src/engine/rest.rs
# seconds: 15
def step_rests_gap(base, others):
    """The moment in which a turn that its account's limit cut is saved as ended, held: the account rests already, so the
    next turn of the line does not start on it, and a Workroom that is killed then still knows it."""
    w = Rests(base, others, "sg", ("ENDED_HOLD",))
    h = w.h
    w.cfg.write_text(w.cfg.read_text() + '[machine]\nturns = "1"\n')
    new = lambda prompt, title, agent=None: w.new(prompt, title, agent=agent, workflow="simple")
    rest = lambda account: w.rows("SELECT until FROM account_rest WHERE account = ?", account)
    # The program says no time, so the rest is counted from when the limit is known: a second count would be a later one.
    runs = new("say begun\nwaitfor go\nlimit none", "Runs")
    w.ran(runs, "begun")
    behind = new("say behind-ran", "Behind")
    until(lambda: w.line(behind).get("for") == "turns", "the second task to wait for room")
    w.hold["ENDED_HOLD"].write_text("")
    h.go(runs)
    w.held_at("ENDED_HOLD")
    kept, turns, line = rest("claude"), w.quiet(behind), w.line(behind)
    check(len(kept) == 1 and turns == [0] and line.get("for") == "held" and "rests until" in line["why"],
          "a turn that the limit cut has just ended: its account rests, and the next task stays in the line", json.dumps([kept, turns, line]))
    w.let("ENDED_HOLD")
    v = w.limited(runs)
    said, at = record_of(h, runs, "account.rest"), time.strftime("%Y-%m-%d %H:%M", time.localtime(kept[0][0]))
    words = [n for n in notes(v) if "reached its usage limit" in n]
    check([x["until"] for x in said] == [kept[0][0]] and rest("claude") == kept and len(words) == 1 and f"It rests until {at}" in words[0],
          "the record, the account and the words say one time, each once", json.dumps([said, kept, rest("claude"), words, at]))

    w.hold["ENDED_HOLD"].write_text("")
    new("limit 1800", "Killed", agent="free")
    w.held_at("ENDED_HOLD")
    kept = rest("b")
    h.kill()
    w.let("ENDED_HOLD")
    h.start()
    row = [a["resting_until"] for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == "b"]
    check(len(kept) == 1 and rest("b") == kept and row == [kept[0][0]], "Workroom killed in that moment: after its start the account rests still", json.dumps([kept, rest("b"), row]))
    h.kill(signal.SIGTERM)
