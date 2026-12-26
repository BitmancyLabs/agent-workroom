"""The flow check's parts about what goes on around a paused agent, each in a Workroom of its own: `flow.py WORKROOM --only
agent_pause_around` runs the first alone. The classes they share are in flow_agent_pause.py and flow_agent_pause_waits.py."""
import json, pathlib, signal, subprocess, time
from flow_agent_pause import notes, Pausing, WHY, working, WORKS
from flow_agent_pause_waits import Ahead
from flow_kept_for_me import Kept
from flowlib import at_gate, check, GATE, git, idle, rested, says, step_yaml, until, WORKROOM


# fits: crates/workroom/src/engine/agent_pause.rs crates/workroom/src/engine/rooms.rs crates/workroom/src/engine/runs_as.rs
# seconds: 35
def agent_pause_around(base, others):
    """Around a paused agent the rest goes on: no step is called stalled, those behind go, a team chat goes on with the
    others, a wait for the task ends, the coordinator is told, the other attempt can be chosen, and one task can be
    given to another agent."""
    w = Ahead(base, others, "aa")
    h, p = w.h, w.p

    # A limit on the time in a step, and one on how many are in it.
    w.says_at("slow", "say slow-ran\noutcome done")
    w.flow("timed", step_yaml("slow", "Slow", "active", agent="careful", prompt="prompts/slow.md", stall_after="1m", on_stall="late", on=WORKS, outcomes={"done": "end"}),
           step_yaml("late", "Too late", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"stop": "end"}))
    w.flow("narrow", step_yaml("ready", "Ready", "active", agent="quick", prompt=w.says_at("ready", "outcome done"), on=WORKS, outcomes={"done": "desk"}),
           step_yaml("desk", "Desk", "active", agent="careful", prompt="prompts/slow.md", max_items=1, on=WORKS, outcomes={"done": "tail"}),
           step_yaml("tail", "Tail", "active", agent="quick", prompt="prompts/ready.md", on=WORKS, outcomes={"done": "end"}))
    w.pause()
    slow = h.new_task(p, "Slowly.", title="Has a time limit", workflow="timed")
    h.move(slow, "slow")
    first = h.new_task(p, "In.", title="In the narrow step", workflow="narrow")
    h.move(first, "desk")
    behind = h.new_task(p, "Behind.", title="Behind it", workflow="narrow")
    h.move(behind, "ready")
    other = h.new_task(p, "Past.", title="Goes past", workflow="narrow")
    h.move(other, "tail")
    h.wait(other, lambda v: rested(v) and v["task"]["step"] == "end")
    w.held(slow); w.held(first)
    until(lambda: w.line(behind).get("for") == "step", "the one behind to wait for room in the step")
    w.later(600)
    time.sleep(3)  # nothing is to be moved for the time that passed
    check([h.task(t)["task"]["step"] for t in (slow, first, behind)] == ["slow", "desk", "ready"] and "desk" == h.task(first)["task"]["step"],
          "a task whose agent is paused is not called stalled and keeps its place in a full step, and one that can go goes past it",
          json.dumps([[h.task(t)["task"]["step"], w.line(t)] for t in (slow, first, behind)]))
    # What `workroom task` says of it, and its wait.
    port = h.url.rsplit(":", 1)[1]
    ran = subprocess.run([WORKROOM, "task", "wait", str(slow), "--timeout", "30", "--port", port], env=h.env, capture_output=True, text=True, timeout=60)
    check(ran.returncode == 3 and WHY in ran.stdout + ran.stderr, "`workroom task wait` ends for it, and says why", f"{ran.returncode} {ran.stdout} {ran.stderr}")
    lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make", "agent": "quick"})["task"]
    h.wait(lead, lambda v: idle(v) and v["turns"])
    h.prompt(lead, "wr project_status {}")
    told = " ".join(says(h.wait(lead, lambda v: idle(v) and "Has a time limit" in " ".join(says(v)))))
    check("the person has paused its agent, Careful reviewer" in told, "the coordinator sees which task waits for a paused agent", told[-900:])
    w.again()
    for t in (slow, first, behind):
        h.wait(t, lambda v: rested(v) and v["task"]["step"] == "end")
    check(True, "started again, they go on through their steps")

    # A team chat whose member is stopped as it answers.
    room = h.ok("POST", "/api/rooms", {"agents": ["careful", "quick"], "name": "Two"})
    rid = room["room"]["id"]
    chat = next(a["task"] for a in room["agents"] if a["id"] == "careful")
    h.ok("POST", f"/api/rooms/{rid}/say", {"text": "waitfor go\nsay an-answer"})
    h.wait(chat, lambda v: working(v) and v["turns"])
    w.pause()
    quick = next(a["task"] for a in room["agents"] if a["id"] == "quick")
    h.go(quick)
    lines = lambda: [(l["who"], l.get("name"), l["text"]) for l in h.ok("GET", f"/api/rooms/{rid}")["lines"]]
    until(lambda: ("agent", "Quick", "an-answer") in [(a, b, c.split("\n")[-1]) for a, b, c in lines()], "the other one's answer")
    waits = [x["task"] for x in w.view()["waiting"]]
    w.again()
    h.go(chat)
    until(lambda: [b for a, b, c in lines() if a == "agent"] == ["Quick", "Careful reviewer"], "the one that was stopped to be asked again")
    check(waits == [chat], "a team chat goes on with the others where a member is stopped, and asks that member again afterwards", json.dumps(lines())[:900])

    # Two attempts at one piece of work.
    at = f"/api/projects/{p}/tries"
    made = h.ok("POST", at, {"title": "Same work", "prompt": "writenow a.txt x\nsay tried", "mode": "accept-edits", "attempts": [{"agent": "careful"}, {"agent": "quick"}]})
    a, b = (x["task"] for x in made["attempts"])
    w.pause()
    h.ok("POST", f"{at}/{made['id']}/start")
    w.held(a)
    w.turns(b, 1)
    states = [x["state"] for x in h.ok("GET", f"{at}/{made['id']}")["attempts"]]
    h.ok("POST", f"{at}/{made['id']}/keep", {"task": b})
    until(lambda: h.task(a)["task"]["state"] == "discarded", "the other attempt to be thrown away")
    check(h.task(a)["turns"] == [] and w.line(a) == {}, "one of two attempts waits while its agent is paused, and you can choose the other", json.dumps(states))

    # One task given to another agent, or taken from the paused one alone.
    w.again()
    one, two = (w.new("say here\nwaitfor go\nsay all-done", t) for t in ("Given away", "Without the agent"))
    for t in (one, two):
        w.ran(t, "here")
    w.pause()
    for t in (one, two):
        w.held(t)
    kinds = [k["word"] for k in next(x for x in h.ok("GET", "/api/state")["projects"] if x["id"] == p)["kinds"]]
    row = h.task(two)["task"]
    said = h.ok("POST", f"/api/tasks/{two}/runs-as", {"runs_as": row["kind"] or kinds[0]})
    h.go(two)
    v = w.ran(two, "all-done")
    left = [n for n in notes(v) if "You took this task from Careful reviewer, which is paused" in n]
    check(len(left) == 1 and "instructions, notes and skills went with it" in left[0] and v["task"]["named_agent"] == "" and w.view()["paused"],
          "you can take one task from the paused agent on the same account: it goes on, and says what went with the agent", json.dumps([left, notes(v)[-4:], kinds, bool(said)])[:900])
    check(w.line(one).get("for") == "paused", "and the others wait on")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/waits.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/runs_as.rs
# seconds: 20
def agent_pause_other_holds(base, others):
    """What holds a turn beside the pause holds it after Start again too: the kept part of a plan, and "Before you
    start". One task can go to another account meanwhile."""
    w = Kept(base, others, "po")
    h, p = w.h, w.p
    press = lambda what: h.ok("POST", f"/api/orgs/default/agents/builder/{what}", {"how": "all" if what == "resume" else "stop"})
    paused = lambda t: until(lambda: w.line(t).get("for") == "paused", f"task {t} to wait for its paused agent") and w.line(t)

    f = w.flow("Held for both")
    w.held(f)
    press("pause")
    both = paused(f)
    status, said = h.call("POST", f"/api/tasks/{f}/line/now")
    check("You paused Builder at " in both["why"] and status == 409 and w.line(f).get("for") == "paused" and "second-ran" not in says(h.task(f)),
          "a turn held for the kept part of a plan names the pause first, and \"Start it now anyway\" does not get past it", json.dumps([both, status, said]))

    # Another account, chosen for one task by the person.
    given = h.new_task(p, "say given-ran", title="Given away", agent="builder", start=True)
    paused(given)
    h.ok("POST", f"/api/tasks/{given}/runs-as", {"runs_as": "b"})
    v = w.ran(given, "given-ran")
    check(v["task"]["kind"] == "b" and w.line(f).get("for") == "paused", "a task the person switches to another account goes on, and the others wait", str(v["task"]["kind"]))

    # "Before you start" asked for again meanwhile.
    asks = h.new_task(p, "say asked-ran", title="Before you start", agent="builder", start=True)
    paused(asks)
    third = w.me / "logins" / "c"
    third.mkdir()
    (third / ".credentials.json").write_text("made-up sign-in\n")
    h.ok("POST", "/api/accounts", {"id": "c", "kind": "claude", "label": "Third plan", "login_dir": "~/logins/c", "offer": True})
    until(lambda: h.ok("GET", "/api/state")["consent_needed"], "\"Before you start\" to be asked for")
    press("resume")
    time.sleep(3)  # nothing is to start before it is accepted
    still = len(h.task(asks)["turns"])
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    w.ran(asks, "asked-ran")
    check(still == 0, "\"Before you start\" still has to be accepted after Start again, and then the turn goes", str(still))
    kept = w.held(f)
    status, said = w.act(f, "now")
    w.ran(f)
    check("you keep the last 20% of" in kept["why"] and status == 200, "the kept part of the plan holds its turn again, and there \"Start it now anyway\" works", json.dumps([kept, said])[:600])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/writer.rs crates/workroom/src/engine/finish_combine.rs
# seconds: 60
def agent_pause_writer(base, others):
    """What Workroom asks for itself (combine the work with newer work) goes to the step's agent while the one that wrote it
    is paused, and says so. With both paused it waits, and finished work keeps its place in line."""
    w = Pausing(base, others, "aw")
    h = w.h
    w.agent("helper", "Helper", "help-rule", "mode: accept-edits\n")
    w.agent("careful", "Careful reviewer", "careful-rule", "mode: accept-edits\n")
    w.says_at("build", "onclash both.txt both-sides\nwritenow both.txt task-side\nsay built\noutcome done")
    w.says_at("review", "say reading\nwaitfor go\nsay read-it\noutcome approve")
    w.says_at("draft", "onclash both.txt both-by-helper\noutcome done")
    w.flow("team", step_yaml("draft", "Draft", "active", agent="helper", prompt="prompts/draft.md", on=WORKS, outcomes={"done": "build"}),
           step_yaml("build", "Building", "active", agent="careful", prompt="prompts/build.md", on=WORKS, outcomes={"done": "review"}),
           step_yaml("review", "In review", "active", agent="quick", prompt="prompts/review.md", access="read", on=WORKS, outcomes={"approve": "ready"}),
           step_yaml("ready", "Ready", "waiting", agent="helper", on={"enter": ["wait_for_person"]}, outcomes={"done": "end"}))
    by = lambda v: [e["data"]["agent"] for e in v["events"] if e["kind"] == "prompt"]
    speaker = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note" and "combin" in e["data"].get("text", "")]
    made = [0]

    def item(title, project=None):
        """An item that `careful` has built, being read by `quick`."""
        made[0] += 1
        name = f"p{made[0]}"
        p = project or w.project(name)
        t = h.new_task(p, "Change the page.", title=title, workflow="team")
        h.move(t, "draft")
        w.ran(t, "reading", 60)
        return p, base / f"repo-aw-{name}", t

    def newer(repo, text="main-side"):
        (repo / "both.txt").write_text(text + "\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", f"main: {text}")
    file = lambda t: (pathlib.Path(h.task(t)["task"]["worktree"]) / "both.txt").read_text().strip()

    # The reviewer is paused in its turn; the person presses Update, which clashes: the writer combines meanwhile.
    _, repo, t = item("Reviewer paused")
    w.pause(agent="quick")
    w.held(t)
    newer(repo)
    n = len(h.task(t)["turns"])
    h.ok("POST", f"/api/tasks/{t}/update")
    h.wait(t, lambda v: len(v["turns"]) == n + 1 and idle(v))
    v = h.wait(t, lambda v: (v["task"]["line"] or {}).get("for") == "paused")
    combined = file(t)
    w.again("quick")
    h.go(t)
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "ready")
    check(combined == "both-sides" and v["turns"][-2]["state"] == "done" and "The person paused you" in v["turns"][-1]["prompt"] and "read-it" in says(v),
          "with the reviewer paused in its turn, the agent that wrote the work combines it, and the reviewer goes on afterwards", json.dumps([combined, [x["state"] for x in v["turns"]]]))

    # The writer is paused: the step's agent does it, and the task says so.
    w.pause()
    who = h.task(t)["workflow"]["combines"]
    newer(repo, "main again")
    n = len(v["turns"])
    h.ok("POST", f"/api/tasks/{t}/update")
    v = h.wait(t, lambda v: rested(v) and len(v["turns"]) > n)
    line = [x for x in notes(v) if "Careful reviewer wrote this work and cannot take this turn" in x]
    check(who["name"] == "Helper" and who["instead_of"] == "Careful reviewer" and "paused" in who["why"] and len(line) == 1 and w.line(t) == {} and v["task"]["step"] == "ready",
          "with the writer paused, the step's agent combines the work, and the task says why", json.dumps([who, line, notes(v)[-4:]])[:900])

    # The pause itself stops the turn that combines: it is asked for again at once, and not kept as a stopped turn too.
    w.again()
    w.says_at("build", "oncombine say combining\noncombine waitfor go\nonclash both.txt both-sides\nwritenow both.txt task-side\nsay built\noutcome done")
    _, repo, t = item("Combining is stopped")
    h.go(t)
    h.wait(t, lambda v: rested(v) and v["task"]["step"] == "ready")
    newer(repo)
    n = len(h.task(t)["turns"])
    h.ok("POST", f"/api/tasks/{t}/update")
    h.wait(t, lambda v: "combining" in says(v), 60)
    w.pause()
    v = h.wait(t, lambda v: rested(v) and len(v["turns"]) == n + 2, 60)
    kept = [x["task"] for x in w.view()["stopped"]]
    check(kept == [] and v["turns"][-2]["state"] == "stopped" and by(v)[-1] == "Helper",
          "a combining turn that the pause stopped goes to the step's agent at once, and is not kept as well", json.dumps([kept, by(v), [x["state"] for x in v["turns"]]]))
    w.again()
    time.sleep(2)  # it is not to go on a second time
    check(len(h.task(t)["turns"]) == n + 2, "nor does it start again later")

    # Both paused, in the line of finished work: the item keeps its place, and the one behind it goes in.
    w.says_at("build", "onclash both.txt both-sides\nwritenow both.txt task-side\nsay built\noutcome done")
    p, repo, t = item("Both paused")
    h.go(t)
    h.wait(t, lambda v: rested(v) and v["task"]["step"] == "ready")
    first = h.new_task(p, "writenow both.txt main-side", title="Ahead", mode="accept-edits", start=True)
    last = h.new_task(p, "writenow other.txt more", title="Behind", mode="accept-edits", start=True)
    for x in (first, last):
        w.turns(x, 1)
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"if grep -qsx main-side both.txt && ! test -e other.txt; then {GATE}; fi", "when": "asked"})
    h.ok("POST", f"/api/tasks/{first}/check")
    folder = at_gate(h, "c*")
    took = [h.finish(first)]
    h.ok("POST", f"/api/projects/{p}/pause", {})
    (folder / "go").write_text("")
    h.wait(first, lambda v: v["check"]["state"] == "passed")
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})
    w.pause(); w.pause(agent="helper")
    took += [h.finish(t), h.finish(last)]
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
    for x in (first, last):
        h.wait(x, lambda v: v["task"]["state"] == "merged", 60)
    w.held(t, 60)
    place = h.task(t)["task"]["finish_line"]
    n = len(h.task(t)["turns"])
    check(all(s == 200 for s, _ in took) and "paused" in json.dumps(place) and w.line(t).get("for") == "paused",
          "with both paused, finished work that clashes keeps its place in the line, says why, and the others go in", json.dumps([place, w.line(t), [s for s, _ in took]])[:900])
    w.again()
    v = h.wait(t, lambda v: len(v["turns"]) == n + 1 and rested(v) and (v["task"]["finish_line"] or {}).get("state") == "left", 60)
    check(v["task"]["finish_line"]["kind"] == "combined" and file(t) == "both-sides", "and is combined once one of them is started again",
          json.dumps([v["task"]["finish_line"], by(v), notes(v)[-6:]]))
    h.kill(signal.SIGTERM)
