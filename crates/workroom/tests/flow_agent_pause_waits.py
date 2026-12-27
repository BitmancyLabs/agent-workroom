"""The flow check's parts about what comes for a paused agent and waits for it, each in a Workroom of its own: `flow.py
WORKROOM --only agent_pause_waits` runs the first alone. The class they share is in flow_agent_pause.py."""
import base64, hashlib, hmac, http.client, json, signal, subprocess, time
from flow_account_limits import HOUR, MARGIN
from flow_agent_pause import Pausing, WHY, working, WORKS
from flowlib import check, GATE, idle, open_gate, record_of, rested, says, step_yaml, until, WORKROOM


class Ahead(Pausing):
    """One whose clock can be moved (WORKROOM_TEST_CLOCK_FILE)."""
    def __init__(self, base, others, name, **more):
        self.clock, self.ahead = base / f"{name}-clock", 0
        self.clock.write_text("0")
        super().__init__(base, others, name, env={"WORKROOM_TEST_CLOCK_FILE": str(self.clock)}, **more)

    def later(self, seconds):
        """A turn's end is stamped by the machine's clock, not this one: more than an hour ahead, a step that starts the same
        agent again begins a new conversation, which knows no earlier instructions. `w.later(-w.ahead)` before such a step."""
        self.ahead += seconds
        new = self.clock.with_suffix(".new")
        new.write_text(str(self.ahead)); new.replace(self.clock)


def post_signed(h, path, secret, body):
    """A webhook's request, signed as its sender does."""
    port, ts = int(h.url.rsplit(":", 1)[1]), int(time.time())
    key = base64.b64decode(secret.split("_", 1)[1])
    sig = base64.b64encode(hmac.new(key, f"msg_1.{ts}.".encode() + body, hashlib.sha256).digest()).decode()
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
    c.request("POST", path, body=body, headers={"Host": f"127.0.0.1:{port}", "webhook-id": "msg_1", "webhook-timestamp": str(ts),
                                                "webhook-signature": f"v1,{sig}", "content-type": "application/json"})
    return c.getresponse().status


# fits: crates/workroom/src/engine/agent_pause.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/intake.rs
# seconds: 35
def agent_pause_waits(base, others):
    """Whatever comes for a paused agent waits, each in its task and with the reason, for more than an hour: a message of the
    person's and of an agent, a step, a schedule's and a webhook's task, a failed check, a start, a task that starts after
    another, a quick chat and a coordinator. A side question is refused. Started again, each goes once."""
    w = Ahead(base, others, "pw", settings='hooks_start = "run"\n')
    h, p = w.h, w.p
    w.says_at("one", "say step-ran\noutcome done")
    w.flow("steps", step_yaml("one", "One", "active", agent="careful", prompt="prompts/one.md", on=WORKS, outcomes={"done": "end"}))
    w.says_at("look", "say looked\noutcome done")
    h.ok("POST", "/api/orgs/default/workflows", {"text": "schema: 1\nid: routine\nname: routine\nstart: look\n\nsteps:\n"
        + step_yaml("look", "Looking", "active", agent="careful", prompt="prompts/look.md", on=WORKS, outcomes={"done": "end"}) + "\n" + step_yaml("end", "End", "done")
        + "\nschedules:\n  - id: tick\n    cron: \"0 0 1 1 *\"\n    title: Each time\n    project: letters\n    overlap: allow\n"})
    subprocess.run([WORKROOM, "config", "project", str(base / "repo-pw-a"), "set", "intake", "letters"], env=h.env, check=True, capture_output=True, timeout=60)
    h.ok("POST", "/api/hooks", {"id": "inbox", "project_id": p, "workflow": "routine", "title": "/title"})
    secret = h.ok("POST", "/api/hooks/inbox/secret")["secret"]

    # At rest before the pause: one for the person's message, one for an agent's, one whose check runs and will fail.
    mine, theirs = (w.new("say hello", title) for title in ("Written to", "Asked by an agent"))
    checks = w.project("b")
    h.ok("POST", f"/api/projects/{checks}/check-command", {"command": f"if test -e fixed.txt; then true; else {GATE}; false; fi", "fix_rounds": 1})
    failed = w.new("writenow a.txt one\nsay wrote", "Check fails", project=checks, mode="accept-edits")
    runs = w.new("say begun\nwaitfor go\nwritenow a.txt one\nwaitfor on\nsay let-end", "Let finish", mode="accept-edits")
    first = w.new("say first", "The first", agent="quick", start=False)
    second = w.new("say second-ran", "After the first", start=False)
    h.ok("POST", f"/api/tasks/{second}/links", {"task": first, "as": "after"})
    for t in (mine, theirs):
        w.turns(t, 1)
    w.ran(runs, "begun")
    until(lambda: list((h.home / "checks").glob("c*/work/at-gate")), "the check to begin")

    # A side question that is being answered is stopped with the rest, and says when to ask again; the turn is let finish first.
    w.pause("finish")
    h.prompt(runs, "say reached-it")
    writer = w.new(f'wr send_message {{"to": {runs}, "text": "say from-another", "needs_reply": true}}\nwr send_message {{"to": {theirs}, "text": "say asked-ran", "needs_reply": true}}',
                   "Asks two", agent="quick")
    told = " ".join(says(w.turns(writer, 1)))
    check(told.count("paused") >= 2 and "do not send it again" in told, "an agent that asks a paused one is told so at once, with its message kept", told[-900:])
    refused, said = h.call("POST", f"/api/tasks/{mine}/sides", {"text": "say aside"})
    check(refused == 409 and WHY in said["error"] and "Ask again after you start Careful reviewer again" in said["error"], "a side question to a paused agent is refused at once, with why", str(said))

    # What comes meanwhile.
    h.prompt(mine, "say mine-ran")
    step = h.new_task(p, "Do it.", title="A step", workflow="steps")
    h.move(step, "one")
    fire = lambda: h.call("POST", "/api/schedules/default/routine/tick/fire")
    status, made = fire()
    tick = made["task"]["id"]
    hooked_status = post_signed(h, "/hooks/inbox", secret, b'{"title": "From outside"}')
    hooked = until(lambda: next((t["id"] for t in h.ok("GET", "/api/state")["tasks"] if t.get("source") == "hook:inbox"), None), "the webhook's task")
    begun = h.new_task(p, "say start-ran", title="Started", agent="careful")
    status_start, _ = h.call("POST", f"/api/tasks/{begun}/start")
    chat = h.ok("POST", "/api/chats", {"title": "A chat", "prompt": "say chat-ran", "agent": "careful"})["id"]
    lead = h.ok("POST", f"/api/projects/{w.project('c')}/coordinator", {"on": True, "agent": "careful"})["task"]
    open_gate(h, "c*")
    h.ok("POST", f"/api/tasks/{first}/start")
    w.turns(first, 1)
    h.finish(first)
    everything = {"your message": mine, "another agent's": theirs, "a step": step, "a schedule's": tick, "a webhook's": hooked, "a start": begun,
                  "a failed check": failed, "one after another": second, "a quick chat": chat, "a coordinator": lead}
    lines = {what: w.held(t) for what, t in everything.items()}
    check(status == 200 and hooked_status in (200, 202) and status_start == 200 and all(l["why"].startswith(WHY) for l in lines.values()),
          "each of them waits in its task and says since when you have its agent paused", json.dumps([made, hooked_status, lines])[:1500])
    status, said = fire()
    before = [t["id"] for t in h.ok("GET", "/api/state")["tasks"]]
    check(status == 409 and "Careful reviewer" in said["error"] and "paused" in said["error"], "a schedule makes no second task while the last waits, also where its file lets them overlap", str(said))

    # The turn that was let finish hears the person and not the other agent.
    h.go(runs)
    steered = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt" and e["data"].get("steered")]
    h.wait(runs, steered)
    h.go(runs, "on")
    h.wait(runs, lambda v: "let-end" in says(v) and idle(v))
    w.held(runs)
    v = h.task(runs)
    check(len(v["turns"]) == 1 and len(steered(v)) == 1 and "reached-it" in steered(v)[0] and "from-another" not in json.dumps(says(v) + steered(v)),
          "your message reaches a turn that is let finish, and another agent's waits", json.dumps([says(v), steered(v)]))

    # More than an hour later.
    counts = {t: len(h.task(t)["turns"]) for t in [*everything.values(), runs]}
    w.later(2 * HOUR)
    time.sleep(4)  # the clock is looked at every second: nothing is to start, be refused or go to another agent
    now = {what: (w.line(t).get("for"), h.task(t)["task"]["step"], len(h.task(t)["turns"]) == counts[t]) for what, t in everything.items()}
    needs = set(h.ok("GET", "/api/state")["needs_you"]["tasks"]) & set(everything.values())
    check(all(x[0] == "paused" and x[2] for x in now.values()) and not needs and before == [t["id"] for t in h.ok("GET", "/api/state")["tasks"]],
          "more than an hour later all of it waits as before, none was refused, and none of it needs you", json.dumps([now, sorted(needs)]))
    status, said = h.call("POST", f"/api/tasks/{step}/line/now")
    check(status == 409 and w.line(step).get("for") == "paused", "\"Start it now anyway\" does not get past the pause", str(said))

    # Taken out of the line, one does not come back. The rest goes, each once.
    h.ok("POST", f"/api/tasks/{begun}/line/out")
    listed = {x["task"] for x in w.view()["waiting"]}
    check(listed == {*everything.values(), runs} - {begun}, "the box to start it again lists all that waits, with its task", json.dumps(w.view()["waiting"])[:1200])
    w.again()
    for t, words in ((mine, "mine-ran"), (theirs, "asked-ran"), (step, "step-ran"), (tick, "looked"), (hooked, "looked"), (second, "second-ran"), (chat, "chat-ran"), (runs, "from-another")):
        w.ran(t, words, 60)
    h.wait(failed, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] != "running")
    h.wait(lead, lambda v: idle(v) and v["turns"])
    more = {what: len(h.task(t)["turns"]) - counts[t] for what, t in everything.items()}
    check(all(n == (what != "a start") for what, n in more.items()), "started again, each of them goes once, and one you took out of the line does not", json.dumps(more))
    status, _ = fire()
    check(status == 200, "and the schedule makes its next task")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn_behind.rs
# seconds: 35
def agent_pause_keeps(base, others):
    """What can stand one after the other for one task: a stopped turn and the start of its step, a turn cut by a limit
    before the pause, then a message and a step. A step waits for its own agent, whoever the task names."""
    w = Ahead(base, others, "pk")
    h, p = w.h, w.p

    # The step starts its agent again with each message; the stopped turn and that start both stay.
    talks = {"enter": ["start_agent"], "comment": ["start_agent"]}
    w.says_at("talk", "say talk-begun\nwaitfor go\nsay talk-ran")
    w.flow("talk", step_yaml("talk", "Talking", "active", agent="careful", prompt="prompts/talk.md", on=talks, outcomes={"done": "end"}))
    t = h.new_task(p, "Talk.", title="Stopped and started", workflow="talk")
    h.move(t, "talk")
    w.ran(t, "talk-begun")
    w.pause()
    w.held(t)
    h.prompt(t, "say word-one")
    rows = [[x["what"] for x in w.view()[k]] for k in ("stopped", "waiting")]
    w.again()
    for n in (2, 3):
        h.wait(t, lambda v: working(v) and len(v["turns"]) == n)
        h.go(t)
    v = h.wait(t, lambda v: rested(v) and "word-one" in says(v))
    states = [(x["state"], "The person paused you" in x["prompt"]) for x in v["turns"]]
    check(states[:2] == [("stopped", False), ("done", True)] and len(states) == 3 and rows == [["a turn that was stopped"], ["a message of yours"]],
          "a stopped turn goes on first, and then your message, for which the step starts its agent; the box lists both", json.dumps([states, rows]))

    # What the item waited for ends, for which its step starts the agent as well.
    w.says_at("held", "say held-begun\nwaitfor go\nsay held-ran")
    w.flow("holds", step_yaml("held", "Held", "active", agent="careful", prompt="prompts/held.md", on={"enter": ["start_agent"], "unblocked": ["start_agent"]}, outcomes={"done": "end"}))
    first = w.new("say done", "Blocks it", agent="quick")
    w.turns(first, 1)
    t = h.new_task(p, "Hold.", title="Waits for another", workflow="holds")
    h.ok("POST", f"/api/tasks/{t}/links", {"task": first, "as": "blocked_by"})
    h.move(t, "held")
    w.ran(t, "held-begun")
    w.pause()
    w.held(t)
    h.ok("POST", f"/api/tasks/{first}/discard")
    until(lambda: [x["task"] for x in w.view()["waiting"]] == [t], "the step's other start to wait too")
    kept = [x["task"] for x in w.view()["stopped"]]
    w.again()
    for n in (2, 3):
        h.wait(t, lambda v: working(v) and len(v["turns"]) == n)
        h.go(t)
    v = w.turns(t, 3)
    told = ["The person paused you" in x["prompt"] for x in v["turns"]]
    check(kept == [t] and told == [False, True, False], "a stopped turn and another start of its step are both kept, and go one after the other", json.dumps([kept, told]))

    # A turn that a limit cut, then the pause, a message and another start of the step.
    first = w.new("say done", "Blocks the next", agent="quick")
    w.turns(first, 1)
    w.says_at("held", f"limit {2 * HOUR}\nsay cut-ran")
    cut = h.new_task(p, "Hold.", title="Cut by a limit", workflow="holds")
    h.ok("POST", f"/api/tasks/{cut}/links", {"task": first, "as": "blocked_by"})
    h.move(cut, "held")
    h.wait(cut, lambda v: idle(v) and record_of(h, cut, "account.rest"))
    w.says_at("held", "say held-again")
    w.pause()
    h.prompt(cut, "say message-ran")
    h.ok("POST", f"/api/tasks/{first}/discard")
    w.later(2 * HOUR + MARGIN)
    w.held(cut)
    time.sleep(3)  # past the reset: the cut turn is not to start
    still = len(h.task(cut)["turns"])
    w.again()
    want = {"cut-ran", "held-again", "message-ran"}
    v = h.wait(cut, lambda v: idle(v) and want <= set(says(v)))
    order = [s for s in says(v) if s in want]
    check(still == 1 and order[0] == "cut-ran" and len(order) == 3, "a turn that a limit had cut goes on first once its agent is started again, and the message and the step's start after it",
          json.dumps([still, order]))

    # The step's agent is the one that counts, whoever the task names.
    w.says_at("quick", "say quick-ran\noutcome done")
    w.flow("both", step_yaml("careful", "Careful", "active", agent="careful", prompt=w.says_at("careful", "say careful-ran\noutcome done"), on=WORKS, outcomes={"done": "quick"}),
           step_yaml("quick", "Quick", "active", agent="quick", prompt="prompts/quick.md", on=WORKS, outcomes={"done": "rest"}),
           step_yaml("rest", "Rest", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "end"}),
           step_yaml("back", "Back", "active", agent="careful", prompt="prompts/careful.md", on=WORKS, outcomes={"done": "end"}))
    a, b = (h.new_task(p, "Both.", title=f"Both {n}", workflow="both") for n in "ab")
    w.pause()
    h.move(a, "careful")
    w.held(a)
    h.move(a, "quick")
    w.ran(a, "quick-ran")
    h.wait(a, lambda v: rested(v) and v["task"]["step"] == "rest")
    h.move(b, "quick")
    w.ran(b, "quick-ran")
    h.wait(b, lambda v: rested(v) and v["task"]["step"] == "rest")
    h.move(b, "back")
    l = w.held(b)
    check(h.task(b)["turns"][-1]["state"] == "done" and WHY in l["why"] and "careful-ran" not in says(h.task(a)),
          "a step whose agent is paused waits though the task last ran as another, and one whose agent is not goes on in a task that waited", json.dumps(l))

    # Stop, and "take it out of the line": neither comes back.
    w.again()
    w.ran(b, "careful-ran")
    left, stopped = (w.new("say begun\nwaitfor go\nsay never", title) for title in ("Taken out", "Stopped while held"))
    for x in (left, stopped):
        w.ran(x, "begun")
    w.pause()
    for x in (left, stopped):
        w.held(x)
    h.ok("POST", f"/api/tasks/{left}/line/out")
    h.ok("POST", f"/api/tasks/{stopped}/stop")
    gone = [w.line(x) for x in (left, stopped)]
    w.again()
    time.sleep(3)  # neither is to start
    check(gone == [{}, {}] and all(len(h.task(x)["turns"]) == 1 for x in (left, stopped)), "a stopped turn that you take out of the line, or stop, does not come back", json.dumps(gone))

    # A side question that runs is stopped with the rest.
    t = w.new("say here", "Asked on the side")
    w.turns(t, 1)
    side = h.ok("POST", f"/api/tasks/{t}/sides", {"text": "say aside-begun\nsleep 60"})["side"]
    shown = lambda: h.ok("GET", f"/api/tasks/{t}/sides/{side}")
    until(lambda: "aside-begun" in says(shown()), "the side question's answer")
    w.pause()
    v = until(lambda: (lambda v: v["turns"][-1]["state"] == "stopped" and v)(shown()), "it to be stopped")
    outcome = v["turns"][-1]["outcome"]
    w.again()
    time.sleep(2)  # it is not to go on
    check(WHY in outcome and "Ask again after you start that agent again" in outcome and len(shown()["turns"]) == 1, "an answer on the side is stopped too, and says to ask again", outcome)
    h.kill(signal.SIGTERM)
