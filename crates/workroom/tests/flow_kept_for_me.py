"""The flow check's parts about the last percent of a plan that the person keeps for themselves (`agent.keep_for_me`),
each in a Workroom of its own: `flow.py WORKROOM --only kept_for_me` runs the first alone. How much of a plan is used is
made up: the stand-in agent reads it from `plan-usage.json` in its login's folder. What the parts share is in flowlib.py."""
import datetime, json, os, pathlib, signal, subprocess, time
from flowlib import at_gate, check, GATE, git, idle, new_repo, open_gate, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM

HOUR = 3600
iso = lambda ts: datetime.datetime.fromtimestamp(ts, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
running = lambda v: v["task"]["state"] == "working"


class Kept:
    """A Workroom whose default login, and a second one `b`, use as much of their plans as a part says, and a project. The
    workflow `two` does its first step for the person, who moves the task there, and its second by itself; that one's
    agent runs on Sonnet in the workflow `sonnet`. `also` are accounts beside them, with the percent used of each one's week,
    and `agent` more lines of the settings' [agent]."""
    def __init__(self, base, others, name, keep="claude=20", week=85, more=None, env=None, also=None, agent=""):
        self.me = base / f"{name}-home"
        self.logins = {"claude": self.me / ".claude", "b": self.me / "logins" / "b", **{a: self.me / "logins" / a for a in also or {}}}
        for login in self.logins.values():
            login.mkdir(parents=True)
            (login / ".credentials.json").write_text("made-up sign-in\n")
        self.cfg, self.clock = base / f"{name}-settings" / "config.toml", base / f"{name}-clock"
        root = self.cfg.parent
        for folder in ("agents", "prompts"):
            (root / folder).mkdir(parents=True)
        (root / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\n---\nbuild-rule\n")
        (root / "agents" / "poet.md").write_text("---\nname: Poet\nkind: claude\nmodel: sonnet\n---\nbuild-rule\n")
        (root / "prompts" / "one.md").write_text("say first-ran\noutcome done\n")
        (root / "prompts" / "two.md").write_text("say second-ran\noutcome done\n")
        self.cfg.write_text('[agent]\nkinds = "' + ",".join(self.logins) + '"\n' + agent + (f'keep_for_me = "{keep}"\n' if keep else "")
                            + '[intake]\nschedules = "on"\n[accounts.b]\nkind = "claude"\nlabel = "Second plan"\nlogin_dir = "~/logins/b"\n'
                            + "".join(f'[accounts.{a}]\nkind = "claude"\nlabel = "Plan {a}"\nlogin_dir = "~/logins/{a}"\n' for a in also or {} if a != "b"))
        self.ahead = 0
        self.clock.write_text("0")
        self.reset = int(time.time()) + 30 * HOUR  # when the weekly limit resets
        self.h = h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(self.cfg), "WORKROOM_TEST_CLOCK_FILE": str(self.clock),
                                                  "WORKROOM_TEST_LEAD_SETTLE_MS": "200", "HOME": str(self.me), **(env or {})})
        h.env.pop("WORKROOM_AGENT_LOGIN_FILE")
        self.used(week, more=more)
        self.used(login="b", fails=True)
        for login, percent in (also or {}).items():
            self.used(percent, login=login)
        h.start(); others.append(h)
        self.repo = new_repo(base / f"repo-{name}")
        self.p = h.ok("POST", "/api/projects", {"path": str(self.repo)})["id"]
        for flow, agent in (("two", "builder"), ("sonnet", "poet")):
            h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(flow, "todo",
                step_yaml("todo", "To do", "backlog"),
                step_yaml("one", "First", "active", agent="builder", prompt="prompts/one.md",
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "two"}),
                step_yaml("two", "Second", "active", agent=agent, prompt="prompts/two.md",
                          on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "end", "back": "todo", "ask": "asks"}),
                step_yaml("asks", "Asks you", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"yes": "two"}),
                step_yaml("end", "End", "done"))})

    def used(self, week=85, login="claude", more=None, **how):
        """What the program says is used from now on: 37% of the 5 hours, `week` percent of the week, and `more`. `how`:
        `fails`, no answer, or `slow`, the seconds it takes."""
        limits = {"five_hour": {"utilization": 37, "resets_at": iso(self.reset - 27 * HOUR)},
                  "seven_day": {"utilization": week, "resets_at": iso(self.reset)}, **(more or {})}
        file = self.logins[login] / "plan-usage.json"
        file.with_suffix(".new").write_text(json.dumps({"rate_limits": limits, **how}))
        file.with_suffix(".new").replace(file)

    def asked(self, login="claude"):
        """How often the program was asked how much is used."""
        file = self.logins[login] / "plan-asked"
        return len(file.read_text().splitlines()) if file.exists() else 0

    def later(self, seconds):
        self.ahead += seconds
        self.clock.with_suffix(".new").write_text(f"{self.ahead}\n")
        os.replace(self.clock.with_suffix(".new"), self.clock)

    def flow(self, title, workflow="two"):
        """A task the person moves to the first step of a workflow."""
        t = self.h.new_task(self.p, "Do the work.", title=title, workflow=workflow)
        self.h.move(t, "one")
        return t

    def line(self, t):
        return self.h.task(t)["task"]["line"] or {}

    def held(self, t, secs=40):
        """What the line says of a task once it is held for the kept part."""
        until(lambda: self.line(t).get("for") == "kept", f"task {t} to be held for the kept part", secs)
        return self.line(t)

    def ran(self, t, words="second-ran", secs=40):
        return self.h.wait(t, lambda v: words in says(v), secs)

    def act(self, t, what):
        return self.h.call("POST", f"/api/tasks/{t}/line/{what}")


# fits: crates/workroom/src/engine/kept_for_me.rs crates/workroom/src/engine/turn_line.rs
# seconds: 30
def kept_for_me(base, others):
    """Past the part of a plan the person keeps, a workflow's step, another agent's message, a coordinator's news and a
    failed check wait in line, with why and until when. What the person writes, starts, asks on the side or gives to
    two agents goes ahead, and they can let a held turn go."""
    try:
        w = Kept(base, others, "kfm", keep="", week=95, env={"WORKROOM_TEST_TRIES": "1"})
        h, p = w.h, w.p
        setting = lambda login, n: h.call("POST", f"/api/accounts/{login}/keep", {"percent": n})

        # No mark: 95% used holds nothing, and the program is not asked for the step's sake.
        until(w.asked, "the look that every start of Workroom takes at its accounts")
        w.later(400)
        w.ran(w.flow("No mark"))
        check(w.asked() == 1 and not h.entries("turn.line"), "with no part kept a workflow's step starts at 95% used, and nobody asks how much is used", str(w.asked()))

        # The last 20% kept, one of two limits past it.
        w.used(85)
        refused = [setting("claude", n)[0] for n in (0, 100, "20", 2.5)] + [setting("nobody", 20)[0]]
        status, said = setting("claude", 20)
        check(refused == [400] * 4 + [404] and status == 200 and "You keep the last 20%" in said["said"] and 'keep_for_me = "claude=20"' in w.cfg.read_text(),
              "the part to keep is 1 to 99 percent of an account that is there", str([refused, said]))
        f = w.flow("Held step")
        l = w.held(f)
        noted = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "Waiting for a limit to reset" in e["data"].get("text", "")]
        v = h.wait(f, noted)
        # The turn of the step before is over a moment after the next step waits; until then it says "working".
        until(lambda: h.ok("GET", f"/api/tasks/{f}/status")["standing"] != "working", "the turn of the step before to be over")
        ran = subprocess.run([WORKROOM, "task", "show", str(f), "--port", h.url.rsplit(":", 1)[1]], env=h.env, text=True, capture_output=True, timeout=60)
        check("first-ran" in says(v) and "second-ran" not in says(v) and l["words"] == "Waiting for a limit to reset"
              and all(x in l["why"] for x in ("you keep the last 20% of", "“Weekly limit” is 85% used", "when the limit resets, ")) and "5-hour" not in l["why"],
              "the step the person moved it to ran, and the next one waits: the account, its limit and when it resets are named", json.dumps(l))
        check("Weekly limit" in ran.stdout, "`workroom task` says it too", ran.stdout + ran.stderr)
        check(len(noted(v)) == 1 and "when there is room" not in noted(v)[0], "the conversation says it once, and speaks of no room", json.dumps(noted(v)))

        # Theirs go ahead: a task they start, a side question, and one given to two agents.
        mine = h.new_task(p, "say mine-ran", title="Mine", start=True)
        w.ran(mine, "mine-ran")
        side = h.ok("POST", f"/api/tasks/{mine}/sides", {"text": "say aside-ran"})["side"]
        until(lambda: "aside-ran" in says(h.ok("GET", f"/api/tasks/{mine}/sides/{side}")), "the side question's answer")
        two = h.ok("POST", f"/api/projects/{p}/tries", {"title": "Same work", "prompt": "say tried", "attempts": [{"kind": "claude"}, {"kind": "claude"}]})
        h.ok("POST", f"/api/projects/{p}/tries/{two['id']}/start")
        for a in two["attempts"]:
            w.ran(a["task"], "tried")
        check(w.line(f).get("for") == "kept", "what the person starts, asks on the side or gives to two agents goes ahead meanwhile")

        # Another agent's message waits, and its sender is told until when. The person's own to the same task goes.
        other = h.new_task(p, "say other-ran", title="Other", start=True)
        w.ran(other, "other-ran")
        h.wait(other, idle)
        h.prompt(mine, f'wr send_message {{"to": {other}, "text": "say woken", "needs_reply": true}}')
        w.held(other)
        told = h.wait(mine, lambda v: idle(v) and "waits in line" in " ".join(says(v)))
        check("the person keeps the rest of its account's plan" in " ".join(says(told)) and "when the limit resets" in " ".join(says(told)) and "woken" not in says(h.task(other)),
              "another agent's message is held, and that agent is told until when", " ".join(says(told))[-500:])

        # A coordinator talks with the person, and is not woken by news.
        lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make"})["task"]
        h.wait(lead, idle)
        h.prompt(lead, 'wr start_task {"title": "Led", "prompt": "say led-ran"}')
        led = until(lambda: next((t["id"] for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == "Led"), None), "the coordinator's task")
        w.held(led)
        words = " ".join(says(h.wait(lead, lambda v: idle(v) and "Made task" in " ".join(says(v)))))
        check("Waiting for a limit to reset" in words and "when there is room" not in words, "a coordinator answers the person, and the task it starts is held", words[-500:])
        status, _ = w.act(led, "now")
        w.ran(led, "led-ran")
        w.held(lead)
        check(status == 200, "\"Start it now anyway\" starts a held turn; and the news of it, the coordinator's own turn, is held")
        w.act(lead, "out")

        # Not in a paused project.
        h.ok("POST", f"/api/projects/{p}/pause", {})
        status, said = w.act(other, "now")
        h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
        check(status == 409 and "paused" in said["error"], "in a paused project it is refused still", str(said))

        # The person's message to a task whose own step is held: the step's turn goes first, at once.
        h.prompt(f, "say heard-you")
        w.ran(f)
        v = w.ran(f, "heard-you")
        check(any("uses the part of" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"),
              "the person's message to a held step starts it, reaches its agent, and the conversation says whose part it uses", json.dumps(says(v)))

        # An account with none of it kept, behind the held ones.
        b = h.new_task(p, "say b-made", title="On b", kind="b", start=True)
        w.ran(b, "b-made")
        h.wait(b, idle)
        h.prompt(mine, f'wr send_message {{"to": {b}, "text": "say b-woken", "needs_reply": true}}')
        w.ran(b, "b-woken")
        check(w.line(other).get("for") == "kept", "a turn on another account goes past the held ones")

        # The person moves held items out of their step, on the board and by an outcome: that step's turn is not to start any more.
        aside, on = w.flow("Moved aside"), w.flow("Sent on")
        for t in (aside, on):
            w.held(t)
        h.move(aside, "todo")
        h.ok("POST", f"/api/tasks/{on}/outcome", {"word": "done"})
        left = [w.line(t) for t in (aside, on)]

        # Another agent wrote to four such items meanwhile and asks for an answer: its message has the turn's place, but not
        # in an item that ends, nor in one that waits for the person: that one is among what needs them.
        moved, back, ended, asks = four = [w.flow(f"Asked, then {how}") for how in ("moved", "sent back", "ended", "put before the person")]
        for t in four:
            w.held(t)
        writer = h.new_task(p, "\n".join(f'wr send_message {{"to": {t}, "text": "say answer-{t}", "needs_reply": true}}' for t in four),
                            title="Asks four", start=True)
        h.wait(writer, lambda v: idle(v) and " ".join(says(v)).count("waits in line") == 4)
        h.move(moved, "todo")
        h.ok("POST", f"/api/tasks/{back}/outcome", {"word": "back"})
        h.move(ended, "end")
        h.move(asks, "asks")
        kept = [w.line(t).get("for") for t in four]
        needs = until(lambda: asks in h.ok("GET", "/api/state")["needs_you"]["tasks"], "the step to ask the person")

        # An Update pressed while there is no room waits ahead of the held turn: its combining stays when that turn goes.
        one = w.cfg.parent / "prompts" / "one.md"
        before = one.read_text()
        one.write_text("writenow a.txt ours\nonclash a.txt both\noutcome done\n")
        clash = h.new_task(p, "Do the work.", title="Clashes", workflow="two", mode="accept-edits")
        h.move(clash, "one")
        w.held(clash)
        one.write_text(before)
        (w.repo / "a.txt").write_text("theirs\n")
        git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "theirs")
        busy = h.new_task(p, "waitfor go", title="Has the room", start=True)
        h.wait(busy, running)
        limits = w.cfg.read_text()
        w.cfg.write_text(limits + '[machine]\nturns = "1"\n')
        h.ok("POST", f"/api/tasks/{clash}/update")
        file = pathlib.Path(h.task(clash)["task"]["worktree"]) / "a.txt"
        until(lambda: "<<<<<<<" in file.read_text() and w.line(clash).get("for") == "turns", "the combining to wait for room")
        h.move(clash, "todo")
        h.go(busy)
        h.wait(clash, lambda v: idle(v) and file.read_text().strip() == "both")
        check("second-ran" not in says(h.task(clash)), "what an Update asked for is done, though the turn that waited behind it is gone with its step")
        w.cfg.write_text(limits)

        setting("claude", None)
        w.ran(other, "woken")
        v = [h.task(t) for t in (aside, on)]
        check(left == [{}, {}] and [x["task"]["step"] for x in v] == ["todo", "end"] and not any("second-ran" in says(x) for x in v),
              "a held turn does not start in a step the person moved its item to, when the others go", json.dumps([left, [says(x) for x in v]])[:600])
        for t in (moved, back):
            w.ran(t, f"answer-{t}")
        v = [h.task(t) for t in (moved, back, ended)]
        check(kept == ["kept", "kept", None, None] and [x["task"]["step"] for x in v] == ["todo", "todo", "end"] and not any("second-ran" in says(x) for x in v)
              and len(v[2]["turns"]) == 1 and f"answer-{ended}" not in says(v[2]),
              "another agent's message starts the item's agent after a move and after an outcome, and nothing in an item that ended",
              json.dumps([kept, [says(x) for x in v]])[:600])
        h.ok("POST", f"/api/tasks/{asks}/outcome", {"word": "yes"})
        w.ran(asks, f"answer-{asks}")
        check(needs, "an item that waits for the person needs them, whoever wrote to it, and its agent is given that message once they have chosen")

        # An account that is gone, taken out here or by hand in the file, does not keep the others from being changed.
        setting("b", 30)
        h.ok("POST", "/api/accounts/b/remove")
        gone = "b=30" not in w.cfg.read_text()
        first, _ = setting("claude", 25)
        w.cfg.write_text(w.cfg.read_text().replace('"claude=25"', '"claude=25,nobody=10"'))
        second, said = setting("claude", 20)
        check(gone and first == second == 200 and 'keep_for_me = "claude=20"' in w.cfg.read_text(),
              "once an account is gone, what is kept of another can still be changed", str([gone, first, second, said])[:600])

        # A failed check is not sent back meanwhile.
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": "exit 1", "fix_rounds": 1})
        c = h.new_task(p, "writenow made.txt one", title="Check me", mode="accept-edits", start=True)
        w.held(c, 60)
        check(len(h.task(c)["turns"]) == 1, "a failed check that would go back to its agent is held")
        h.kill(signal.SIGTERM)
    except (AssertionError, KeyError, TypeError, StopIteration, subprocess.TimeoutExpired) as err:
        check(False, "the checks of the part kept for the person go through", f"{type(err).__name__}: {str(err)[:900]}")


# fits: crates/workroom/src/engine/kept_for_me.rs crates/workroom/src/engine/plan_usage/kept.rs
# seconds: 20
def kept_over_restart(base, others):
    """What is past the mark stays so when a later look fails and over a restart, and holds a new schedule's turn then
    too, until the limit resets, also with nobody there and no answer. A new sign-in ends it at once."""
    try:
        w = Kept(base, others, "kor", week=40)
        h, p = w.h, w.p
        subprocess.run([WORKROOM, "config", "project", str(w.repo), "set", "intake", "letters"], env=h.env, check=True, capture_output=True, timeout=60)
        # A turn that runs when the mark is passed goes on, also where a restart cuts it.
        cut =w.flow("Runs meanwhile")
        (w.cfg.parent / "prompts" / "two.md").write_text("waitfor go\nsay second-ran\noutcome done\n")
        h.wait(cut, lambda v: running(v) and v["task"]["step"] == "two")
        (w.cfg.parent / "prompts" / "two.md").write_text("say second-ran\noutcome done\n")
        w.used(85)
        w.later(400)
        f = w.flow("Held step")
        w.held(f)
        check(running(h.task(cut)), "a turn that runs is not stopped when the mark is passed")

        # The program gives no answer from now on, and Workroom is started again.
        w.used(fails=True)
        h.kill(signal.SIGTERM)
        w.later(400)
        h.start()
        h.wait(cut, running)
        h.go(cut)
        w.ran(cut)
        check(w.line(f).get("for") == "kept", "after a restart the turn it cut goes on past the mark, and the held one is held")

        # A schedule fires for the first time after it, still with no answer.
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("routine", "work",
            step_yaml("work", "Working", "active", agent="builder", prompt="prompts/two.md", on={"enter": ["start_agent"]}, outcomes={"done": "end"}),
            step_yaml("end", "End", "done")) + (
            "\nschedules:\n  - id: tick\n    cron: \"* * * * *\"\n    title: Minute look\n    project: letters\n")})
        ticks = lambda: [t["id"] for t in h.ok("GET", "/api/state")["tasks"] if t.get("source") == "schedule:default/routine/tick"]
        w.later(max(0, 57 - (int(time.time()) + w.ahead) % 60))  # a whole minute comes 3 seconds from now
        tick = until(ticks, "the schedule to fire", 75)[0]
        l = w.held(tick)
        check(w.asked() > 1 and "“Weekly limit” is 85% used" in l["why"] and not h.task(tick)["turns"],
              "with the look failing since before the restart, a new schedule's turn is held too", json.dumps([w.asked(), l]))
        h.kill(signal.SIGTERM)
        h.start()
        w.held(tick)
        w.held(f)
        check(True, "after another restart a schedule's turn is still held as one")

        # The reset passes with nobody doing anything, and still no answer.
        w.later(w.reset - int(time.time()) - w.ahead + 5)
        w.ran(tick)
        w.ran(f)
        check(w.line(tick) == {} and w.line(f) == {}, "when the limit has reset the held turns start by themselves, though the program does not answer")

        # Past the mark again, and then a new sign-in from the Accounts page.
        w.reset += 200 * HOUR
        w.used(90)
        w.later(2 * HOUR)
        g = w.flow("Held again")
        w.held(g, 60)
        w.used(fails=True)
        h.ok("POST", "/api/accounts/claude/run", {"what": "sign_in"})
        w.ran(g)
        check(True, "a new sign-in on the account lifts the hold")
        h.kill(signal.SIGTERM)
    except (AssertionError, KeyError, TypeError, subprocess.SubprocessError) as err:
        check(False, "the checks of the kept part over a restart go through", f"{type(err).__name__}: {str(err)[:900]}")


# fits: crates/workroom/src/engine/kept_for_me.rs crates/workroom/src/engine/finish_combine.rs
# seconds: 45
def kept_limits(base, others):
    """One model's own limit holds only the turns on that model. Finish pressed past the mark has its agent combine work
    that clashes. A program that gives no answer keeps no turn of the person's waiting and no other one for ever, and
    one that never gave any holds nothing."""
    try:
        # Opus' own week is past the mark, everybody's is not.
        w = Kept(base, others, "kli", week=40, more={"seven_day_opus": {"utilization": 85, "resets_at": iso(int(time.time()) + 30 * HOUR)}})
        h, p = w.h, w.p
        (w.cfg.parent / "agents" / "builder.md").write_text("---\nname: Builder\nkind: claude\nmodel: opus\n---\nbuild-rule\n")

        on_opus, on_sonnet = w.flow("On Opus"), w.flow("On Sonnet", "sonnet")
        l = w.held(on_opus)
        w.ran(on_sonnet)
        check("“Weekly limit, Opus” is 85% used" in l["why"] and w.line(on_opus).get("for") == "kept",
              "one model's own limit past the mark holds a step on it, and one on another model starts", json.dumps(l))

        # The model of the agent's file counts as it is now, as the start of a message's turn reads it, not the one of its
        # last turn.
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("rests", "todo", step_yaml("todo", "To do", "backlog"),
            step_yaml("one", "First", "active", agent="builder", prompt="prompts/one.md", on={"enter": ["start_agent"]}, outcomes={"done": "end"}),
            step_yaml("end", "End", "done"))})
        rests = w.flow("Rests", "rests")
        h.wait(rests, lambda v: idle(v) and "first-ran" in says(v))
        writes = lambda words: h.new_task(p, f'wr send_message {{"to": {rests}, "text": "say {words}", "needs_reply": true}}', title="Writes", start=True)
        on_model = lambda m: (w.cfg.parent / "agents" / "builder.md").write_text(f"---\nname: Builder\nkind: claude\nmodel: {m}\n---\nbuild-rule\n")
        writes("woken-once")
        w.held(rests)
        on_model("sonnet")
        w.ran(rests, "woken-once")
        check(True, "a held turn goes once its agent's file names another model than the limit's")
        h.wait(rests, idle)
        on_model("opus")
        writes("woken-twice")
        l = w.held(rests)
        check("“Weekly limit, Opus” is 85% used" in l["why"], "and one whose agent's file names the limit's model now is held, though its last turn ran on another", json.dumps(l))

        # An answer is good for five minutes; an older one is asked for again before a background turn, and only then.
        asked = w.asked()
        w.ran(w.flow("Soon after", "sonnet"))
        same = w.asked()
        w.used(85)
        w.later(400)
        late = w.flow("Later", "sonnet")
        w.held(late)
        check(same == asked and w.asked() == asked + 1, "an answer older than five minutes is asked for again before a held-back kind of turn starts", str([asked, same, w.asked()]))

        # Finish: two change one file, the second one's agent combines them, past the mark.
        one, two = (h.new_task(p, words, title=t, mode="accept-edits", start=True)
                    for t, words in (("One", "writenow a.txt first"), ("Two", "onclash a.txt first and second\nwritenow a.txt second")))
        for t in (one, two):
            h.wait(t, lambda v: idle(v) and v["turns"])
        # The first one's check is under way and the project then paused, so both stand in the line of finished work.
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"if grep -qs first a.txt; then {GATE}; fi", "fix_rounds": 0})
        h.ok("POST", f"/api/tasks/{one}/check")
        at_gate(h)
        took = [h.finish(one)]
        h.ok("POST", f"/api/projects/{p}/pause", {})
        open_gate(h)
        h.wait(one, lambda v: v["check"]["state"] == "passed")
        took.append(h.finish(two))
        check(all(status == 200 and said.get("in_line") for status, said in took), "Finish is taken past the mark", str(took)[:400])
        h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
        # Another agent writes to it while its combined work is checked: that message's turn is held, and is no part of the
        # combining.
        at_gate(h)
        h.new_task(p, f'wr send_message {{"to": {two}, "text": "say woken", "needs_reply": true}}', title="Writes", start=True)
        w.held(two)
        open_gate(h)
        v = h.wait(two, lambda v: (v["task"]["finish_line"] or {}).get("kind") == "combined")
        check(len(v["turns"]) == 2 and [w.line(t).get("for") for t in (late, two)] == ["kept"] * 2,
              "finished work that clashes is combined by its agent past the mark, as the person pressed Finish, also where another agent's message is held behind it",
              json.dumps(v["task"]["finish_line"]))
        status, _ = h.goes_in(two)
        check(status == 200 and (w.repo / "a.txt").read_text().strip() == "first and second", "and both are in")

        # No answer at all, from an account that never gave one: it is waited for 15 seconds, by a background turn alone.
        h.ok("POST", "/api/accounts/b/keep", {"percent": 20})
        w.used(login="b", slow=600)
        w.later(2 * HOUR)
        asked = w.asked("b")
        b = h.new_task(p, "say b-made", title="On b", kind="b", start=True)
        w.ran(b, "b-made", 10)
        check(w.asked("b") == asked, "the person's own turn starts without a look")
        h.wait(b, idle)
        began = time.time()
        h.new_task(p, f'wr send_message {{"to": {b}, "text": "say b-woken", "needs_reply": true}}', title="Asks", start=True)
        until(lambda: w.asked("b") > asked, "the program to be asked")
        mine = h.new_task(p, "say b-mine", title="Also on b", kind="b", start=True)
        w.ran(mine, "b-mine", 12)
        check("b-woken" not in says(h.task(b)), "while the look for another agent's message gets no answer, the person's own turn starts at once")
        w.ran(b, "b-woken", 60)
        check(time.time() - began < 50, "and the background turn does not wait for ever: with no answer nothing is held", f"{time.time() - began:.0f} s")
        row = next(a for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == "b")
        check(row["keep"] == {"percent": 20, "reports": False}, "the account's row says that it reports nothing now", json.dumps(row["keep"]))
        h.kill(signal.SIGTERM)
    except (AssertionError, KeyError, TypeError, StopIteration) as err:
        check(False, "the checks of which limits hold go through", f"{type(err).__name__}: {str(err)[:900]}")
