"""The flow check's parts about pressing Pause on a named agent, each in a Workroom of its own: `flow.py WORKROOM --only
agent_pause` runs the first alone. What waits meanwhile is in flow_agent_pause_waits.py, what Start again does in
flow_agent_pause_again.py, and what goes on around a paused agent in flow_agent_pause_around.py. They share the class here,
and what is in flowlib.py."""
import json, re, signal, subprocess, threading, time
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, processes_of, says, step_yaml, until, workflow_yaml, Workroom, WORKROOM

WORKS = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}
WHY = "You paused Careful reviewer at "
working = lambda v: v["task"]["state"] == "working"
notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]


class Pausing:
    """A Workroom with two named agents, Careful reviewer (`careful`) and Quick (`quick`), and a project. The files named by
    `holds` are the places where a test can hold it, each a variable of test_hooks.rs."""
    def __init__(self, base, others, name, holds=(), env=None, settings=""):
        self.base, self.name = base, name
        self.root = base / f"{name}-settings"
        for folder in ("agents", "prompts"):
            (self.root / folder).mkdir(parents=True)
        self.agent("careful", "Careful reviewer")
        self.agent("quick", "Quick")
        self.cfg = self.root / "config.toml"
        self.cfg.write_text('[intake]\nschedules = "on"\n' + settings)
        self.hold = {hold: base / f"{name}-{hold}" for hold in holds}
        self.h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(self.cfg), "WORKROOM_TEST_LEAD_SETTLE_MS": "200",
                                              **{f"WORKROOM_TEST_{hold}": str(file) for hold, file in self.hold.items()}, **(env or {})})
        self.h.start(); others.append(self.h)
        self.p = self.project("a")

    def project(self, name):
        return self.h.ok("POST", "/api/projects", {"path": str(new_repo(self.base / f"repo-{self.name}-{name}"))})["id"]

    def agent(self, id, name, text="careful-rule", more=""):
        (self.root / "agents" / f"{id}.md").write_text(f"---\nname: {name}\nkind: claude\n{more}---\n{text}\n")

    def says_at(self, step, text):
        """What the agent of a step is asked for, one command of the stand-in a line."""
        (self.root / "prompts" / f"{step}.md").write_text(text + "\n")
        return f"prompts/{step}.md"

    def flow(self, id, *steps):
        self.h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo", step_yaml("todo", "To do", "backlog"), *steps,
                                                                                step_yaml("end", "End", "done"))})

    def new(self, prompt, title, agent="careful", start=True, project=None, **more):
        return self.h.new_task(project or self.p, prompt, title=title, start=start, **({"agent": agent} if agent else {}), **more)

    def pause(self, how="stop", agent="careful", org="default"):
        return self.h.ok("POST", f"/api/orgs/{org}/agents/{agent}/pause", {"how": how})

    def again(self, agent="careful", org="default", **more):
        return self.h.ok("POST", f"/api/orgs/{org}/agents/{agent}/resume", {"how": "all", **more})

    def view(self, agent="careful", org="default"):
        return self.h.ok("GET", f"/api/orgs/{org}/agents/{agent}/pause")

    def line(self, t):
        return self.h.task(t)["task"]["line"] or {}

    def held(self, t, secs=40):
        """What the task says once its next turn waits for the paused agent."""
        until(lambda: self.line(t).get("for") == "paused", f"task {t} to wait for its paused agent", secs)
        return self.line(t)

    def ran(self, t, words, secs=40):
        return self.h.wait(t, lambda v: words in says(v), secs)

    def turns(self, t, n, secs=40):
        """The task once it has had `n` turns and is at rest."""
        return self.h.wait(t, lambda v: len(v["turns"]) == n and idle(v), secs)

    def held_at(self, hold):
        until(lambda: self.hold[hold].read_text() == "waits", f"Workroom to stand at {hold}")

    def let(self, hold):
        self.hold[hold].unlink()


def beside(work):
    """Do `work` beside the test. Gives how to get its answer."""
    got = []
    def do():
        try:
            got.append(work())
        except Exception as e:  # said where the answer is read
            got.append(e)
    thread = threading.Thread(target=do)
    thread.start()
    def answer():
        thread.join(60)
        if not got or isinstance(got[0], Exception):
            raise AssertionError(f"what was done beside the test gave {got}")
        return got[0]
    return answer


# fits: crates/workroom/src/engine/agent_pause.rs crates/workroom/src/engine/agent_stop.rs
# seconds: 25
def agent_pause(base, others):
    """Pause with "Stop now" stops the agent's turns in every project and no other agent's, keeps what they wrote, and
    lets commands go on that are no agent's; "Let running turns finish" lets them end as ever."""
    w = Pausing(base, others, "ap", settings='[agent]\nwarm_minutes = "5"\n')
    h, p, q = w.h, w.p, w.project("b")

    # Beside the turns: a program kept ready, a project's check and a workflow's own command, all at a task of this agent.
    ready = w.new("say ready", "Kept ready")
    h.wait(ready, lambda v: idle(v) and "ready" in says(v))
    w.flow("runs", step_yaml("run", "Running", "active", agent="careful", on={"enter": [f"run_command: {{ run: {json.dumps(['bash', '-c', GATE])}, timeout: 100 }}"]}))
    command = h.new_task(q, "Run it.", title="Runs a command", workflow="runs")
    h.move(command, "run")
    folder = until(lambda: list(h.home.glob("*/*/work/at-gate")), "the workflow's command to begin")[0].parent
    r = w.project("c")
    h.ok("POST", f"/api/projects/{r}/check-command", {"command": GATE, "fix_rounds": 1})
    checked = w.new("writenow a.txt one", "Checked", project=r, mode="accept-edits")
    at_gate(h, "c*")

    # Two projects, one of the turns waiting for the person's answer, and another agent's turn.
    a = w.new("writenow kept.txt half\nsay begun\nwaitfor go\nsay a-ran", "In one project", mode="accept-edits")
    c = w.new("ask Which one?|This|That\nsay c-ran", "In another", project=q)
    o = w.new("waitfor go\nsay o-ran", "Another agent's", agent="quick")
    w.ran(a, "begun")
    h.wait(c, lambda v: v["permissions"])
    h.wait(o, lambda v: working(v) and v["turns"])
    bell = lambda: [n for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] in (a, c)]
    before, rang = w.view(), len(bell())
    check(before["paused"] is False and (before["turns"], before["tasks"]) == (2, 2), "before it is paused, the agent says how many turns run in how many tasks", json.dumps(before))
    paused = w.pause()
    va, vc = (h.wait(t, idle) for t in (a, c))
    check(sorted(paused["ended"]) == [a, c] and paused["not_stopped"] == [] and paused["paused"] and paused["why"].startswith(WHY)
          and [x["task"] for x in paused["stopped"]] == [a, c] and va["turns"][-1]["state"] == vc["turns"][-1]["state"] == "stopped",
          "Pause and \"Stop now\" stop the agent's turns in both projects", json.dumps(paused))
    said = [v["turns"][-1]["outcome"] for v in (va, vc)]
    needs = h.ok("GET", "/api/state")["needs_you"]["tasks"]
    check(all(s.startswith(WHY) and "person" not in s and "goes on once you start that agent again" in s for s in said)
          and "kept.txt" in [f["path"] for f in h.ok("GET", f"/api/tasks/{a}/diff")["files"]] and not vc["permissions"]
          and not h.entries("check.start", task=a) and len(bell()) <= rang and not {a, c} & set(needs)
          and not [n for v in (va, vc) for n in notes(v) if "cut" in n],
          "a stopped task keeps its files, says that you paused its agent, and has no check, no notice and nothing for you to do",
          json.dumps([said, needs, bell(), notes(va)])[:900])
    line = w.held(a)
    check(line["words"] == "Waiting for its agent" and WHY in line["why"], "and says that it waits for its agent", json.dumps(line))
    left = lambda: [cmd for _, cmd in processes_of(h.home, h) if "fake_claude" in cmd]
    until(lambda: len({s for c in left() for s in re.findall(r"/sessions/(s\d+)/", c)}) <= 1, "the other agent's program to be the only one")
    check(working(h.task(o)), "a program kept ready for the agent is ended, and another agent's turn goes on", str(left()))

    # The commands go on to their end.
    (folder / "go").write_text("")
    h.wait(command, lambda v: h.acted(command, "run_command"))
    open_gate(h, "c*")
    v = h.wait(checked, lambda v: v["check"]["state"] == "passed")
    done = h.acted(command, "run_command")[-1]["detail"]
    check(done["result"] == "ok", "a workflow's own command and a project's check that run go on to their end", json.dumps(done))
    h.go(o)
    w.ran(o, "o-ran")

    # No agent can do it, and the record says who did and what was stopped.
    tools = " ".join(says(w.turns(w.new("mcplist workroom", "Lists its tools", agent="quick"), 1)))
    entry = h.entries("agent.pause")
    check("list_peers" in tools and "pause" not in tools and "resume" not in tools and len(entry) == 1 and entry[0]["actor"] == "person" and entry[0]["detail"]["person_id"]
          and (entry[0]["detail"]["id"], entry[0]["detail"]["how"], sorted(entry[0]["detail"]["stopped"])) == ("careful", "stop", [a, c]),
          "no agent has a tool for it, and the record says who paused which agent, how, and which tasks that stopped", json.dumps(entry)[:600])

    # Started again: both go on, and the one that had asked asks again.
    w.again()
    v = h.wait(c, lambda v: v["permissions"])
    told = v["turns"][-1]["prompt"]
    check("The person paused you" in told and 'ask it again if you still need the answer: "Which one?"' in told, "an agent that was stopped as it waited for your answer is told so, and asks again", told)
    h.go(a)
    v = w.ran(a, "a-ran")
    conversation = [e["detail"] for e in h.entries("agent.resume")]
    check(len(v["turns"]) == 2 and "What you had written so far was kept" in v["turns"][-1]["prompt"] and len(conversation) == 1 and conversation[0]["went_on"] == [a, c],
          "a stopped turn goes on, is told that you had paused it and that its work is there; the record has that too", json.dumps(conversation))

    # "Let running turns finish".
    h.prompt(a, "waitfor go\nsay a-ended")
    h.wait(a, lambda v: working(v) and len(v["turns"]) == 3)  # this message's turn, not the end of the one before
    kept = w.pause("finish")
    runs = [w.view()["turns"], [h.task(t)["task"]["state"] for t in (a, c)]]
    h.go(a)
    v = h.wait(a, lambda v: idle(v) and "a-ended" in says(v))
    one = until(lambda: (lambda x: x["turns"] == 1 and x)(w.view()), "one turn to be left")
    check(kept["paused"] and kept["ended"] == [] and runs == [2, ["working", "working"]] and v["turns"][-1]["state"] == "done" and one["paused"],
          "with \"Let running turns finish\" they end as ever, and the agent says how many still run", json.dumps([kept, runs, one]))
    stopped = w.pause("stop")
    v = h.wait(c, idle)
    check(stopped["ended"] == [c] and stopped["since"] == kept["since"] and stopped["turns"] == 0 and v["turns"][-1]["state"] == "stopped",
          "and \"Stop now\" stops those that are left", json.dumps(stopped))
    w.again()
    h.wait(c, lambda v: v["permissions"])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/agent_stop.rs crates/workroom/src/engine/turn_behind.rs
# seconds: 30
def agent_pause_moments(base, others):
    """A pause in the moment a turn begins, while its files are copied, or beside the person's own Stop: each turn is
    stopped, never begins or is the person's, and goes on once or not at all."""
    # With the test's clock the line is looked at every second.
    w = Pausing(base, others, "am", ("WRITTEN_HOLD", "SLOW_START", "KEEP_HOLD", "PAUSED_HOLD"), env={"WORKROOM_TEST_CLOCK_FILE": str(base / "am-clock")})
    h = w.h

    # Its row is written, its program not started.
    w.hold["WRITTEN_HOLD"].write_text("")
    t = w.new("say it-ran", "Begins just then", start=False)
    started = beside(lambda: h.call("POST", f"/api/tasks/{t}/start"))
    w.held_at("WRITTEN_HOLD")
    before = w.view()
    pressed = beside(w.pause)
    until(lambda: w.view()["paused"], "the hold")
    w.let("WRITTEN_HOLD")
    paused, _ = pressed(), started()
    v = h.wait(t, idle)
    w.held(t)
    check(before["turns"] == 1 and paused["ended"] == [t] and [x["state"] for x in v["turns"]] == ["stopped"] and says(v) == [],
          "a turn that is only just written is counted in the box, and stopped before its program starts", json.dumps([before, paused, v["turns"]])[:900])

    # A second one is held right after the pause is written: what begins then waits.
    w.again()
    v = w.ran(t, "it-ran")
    check(len(v["turns"]) == 2 and v["turns"][-1]["prompt"].strip() == "say it-ran", "one stopped before it had a conversation begins with its whole message", json.dumps(v["turns"])[:600])
    h.wait(t, idle)
    w.hold["PAUSED_HOLD"].write_text("")
    pressed = beside(w.pause)
    w.held_at("PAUSED_HOLD")
    late = w.new("say late-ran", "Begins just after")
    w.held(late)
    w.let("PAUSED_HOLD")
    paused = pressed()
    check(paused["ended"] == [] and h.task(late)["turns"] == [], "one that comes just after the hold never begins", json.dumps(paused))
    w.again()
    w.ran(late, "late-ran")

    # While its files are copied.
    w.hold["SLOW_START"].write_text("")
    slow = w.new("say slow-ran", "A slow start", start=False)
    started = beside(lambda: h.call("POST", f"/api/tasks/{slow}/start"))
    w.held_at("SLOW_START")
    counted = w.view()["turns"]
    w.pause()
    w.let("SLOW_START")
    started()
    w.held(slow)
    w.hold["SLOW_START"].write_text("")
    time.sleep(4)  # the line looks every second: nothing is copied at any of them
    check(counted == 1 and h.task(slow)["turns"] == [] and w.hold["SLOW_START"].read_text() == "",
          "a pause while the files are copied lets no turn begin, and they are not copied again at each look")
    w.hold["SLOW_START"].unlink()
    w.again()
    check(len(w.ran(slow, "slow-ran")["turns"]) == 1, "and once it is started again, the turn begins once")

    # The person's own Stop, while the pause is ending the turn.
    mine = w.new("say begun\nwaitfor go\nsay mine-ran", "Stopped by hand")
    w.ran(mine, "begun")
    w.hold["KEEP_HOLD"].write_text("")
    w.pause()
    w.held_at("KEEP_HOLD")
    h.ok("POST", f"/api/tasks/{mine}/stop")
    w.let("KEEP_HOLD")
    v = h.wait(mine, idle)
    check(v["turns"][-1]["state"] == "stopped" and "you paused" not in v["turns"][-1]["outcome"].lower() and w.line(mine) == {},
          "where the person presses Stop while the pause ends a turn, the task says they stopped it", json.dumps(v["turns"][-1]))

    # Workroom ends in that time, and another such task is thrown away.
    w.again()
    cut, gone = (w.new("say begun\nwaitfor go\nsay it-goes-on", title) for title in ("Cut by a restart", "Thrown away"))
    for x in (cut, gone):
        w.ran(x, "begun")
    w.pause()
    w.held(gone)
    h.ok("POST", f"/api/tasks/{gone}/discard")
    w.held(cut)
    w.again()
    h.wait(cut, working)
    w.hold["KEEP_HOLD"].write_text("")
    w.pause()
    w.held_at("KEEP_HOLD")
    h.kill()
    w.let("KEEP_HOLD")
    h.start()
    w.held(cut)
    kept = [x["task"] for x in w.view()["stopped"]]
    w.again()
    h.go(cut)
    v = h.wait(cut, lambda v: idle(v) and "it-goes-on" in says(v))
    check(kept == [cut] and len(v["turns"]) == 3, "a restart while a pause ends a turn loses none and doubles none", json.dumps([kept, [x["state"] for x in v["turns"]]]))
    check(len(h.task(gone)["turns"]) == 1 and len(h.task(mine)["turns"]) == 1 and h.task(gone)["task"]["state"] == "discarded",
          "what the person stopped or threw away does not start again")
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/agent_stop.rs
# seconds: 15
def agent_pause_not_stopped(base, others):
    """A turn whose program does not end is named in the answer."""
    w = Pausing(base, others, "an", env={"WORKROOM_TEST_NOT_STOPPED": "1"})
    t = w.new("say begun\nwaitfor go", "Does not end")
    w.ran(t, "begun")
    said = w.pause()
    check(t == 1 and said["not_stopped"] == [{"task": 1, "title": "Does not end"}] and said["ended"] == [],
          "a turn that could not be stopped is named in the answer", json.dumps(said))
    w.h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/agent_pause.rs crates/workroom/src/database/put_back.rs
# seconds: 30
def agent_pause_lives(base, others):
    """A pause is of one agent in one organization, for as long as the person says: it outlives a restart, a change of the
    agent's file and its removal, and is not that of an agent made later under its id. A copy of the database that is
    put back starts nothing that was kept."""
    w = Pausing(base, others, "al", env={"WORKROOM_TEST_CLOCK_FILE": str(base / "al-clock")})
    h = w.h
    listed = lambda org="default": h.ok("GET", f"/api/orgs/{org}/agents")
    of = lambda id, org="default": next(a for a in listed(org)["agents"] if a["id"] == id)
    other = w.project("b")
    h.ok("POST", "/api/orgs", {"name": "Newsroom"})
    h.ok("POST", "/api/orgs/newsroom/agents", {"name": "Careful reviewer", "id": "careful", "kind": "claude", "instructions": "news-rule"})
    theirs = next(a["id"] for a in listed("newsroom")["agents"])
    h.ok("POST", f"/api/projects/{other}/settings", {"key": "org", "value": "newsroom"})

    w.agent("careful-reviewer", "Careful reviewer")  # the id the page gives in the other organization
    me = "careful-reviewer"
    t = w.new("say begun\nwaitfor go\nsay old-ran", "Of the old one", agent=me)
    w.ran(t, "begun")
    w.pause(agent=me)
    w.held(t)
    far = h.new_task(other, "say far-ran", title="Same id elsewhere", agent=theirs, start=True)
    w.ran(far, "far-ran")
    check(theirs == me and not of(theirs, "newsroom")["pause"], "the agent with the same id in another organization is another agent, and works on")

    h.kill(); h.start()
    after = of(me)["pause"]
    w.agent(me, "Careful reviewer", "another-rule")
    changed = of(me)["pause"]
    check(after["paused"] and changed["paused"] and w.line(t).get("for") == "paused" and len(h.task(t)["turns"]) == 1, "a restart and a change of its file leave it paused")
    h.ok("POST", f"/api/orgs/default/agents/{me}/remove", {})
    view = listed()
    gone = view["paused_gone"]
    check(me not in [a["id"] for a in view["agents"]] and [(g["id"], g["name"], [x["task"] for x in g["stopped"]]) for g in gone] == [(me, "Careful reviewer", [t])]
          and w.held(t), "a removed agent stays paused, and can still be started again", json.dumps(gone))

    # Another one is made under its id.
    h.ok("POST", "/api/orgs/default/agents", {"name": "Careful reviewer", "kind": "claude", "instructions": "new-rule"})
    now = of(me)
    w.says_at("one", "say step-ran\noutcome done")
    w.flow("steps", step_yaml("one", "One", "active", agent=me, prompt="prompts/one.md", on=WORKS, outcomes={"done": "end"}))
    step = h.new_task(w.p, "Do it.", title="A step", workflow="steps")
    h.move(step, "one")
    w.ran(step, "step-ran")
    message = w.new("say new-ran", "Of the new one", agent=me)
    w.turns(message, 1)
    h.prompt(message, "say again-ran")
    w.turns(message, 2)
    cut = w.new("say begun\nsleepfirst 60\nsay cut-ran", "Cut", agent=me)
    w.ran(cut, "begun")
    h.kill(); h.start()
    w.ran(cut, "cut-ran")
    check(now["pause"] is None and [g["id"] for g in listed()["paused_gone"]] == [me] and w.line(t).get("for") == "paused",
          "an agent made later under that id is not paused: its step, your message and its turn that a restart cut all go")
    life = listed()["paused_gone"][0]["life"]
    w.again(agent=me, life=life)
    h.go(t)
    w.ran(t, "old-ran")
    check(listed()["paused_gone"] == [], "and the old one is started again beside it")

    # An organization with a paused agent stays.
    h.ok("POST", f"/api/projects/{other}/settings", {"key": "org", "value": "default"})
    w.pause(agent=theirs, org="newsroom")
    status, said = h.call("POST", "/api/orgs/newsroom/remove", {})
    check(status == 409 and "Careful reviewer" in said["error"] and "paused" in said["error"], "an organization with a paused agent is not removed, and the refusal says why", str(said))
    w.again(agent=theirs, org="newsroom")

    # A copy of the database, with one agent paused in it, and another one paused after it was made.
    kept = w.new("say begun\nwaitfor go\nsay kept-ran", "In the copy")
    w.ran(kept, "begun")
    w.pause()
    w.held(kept)
    h.kill(signal.SIGTERM)
    tool = lambda *words: subprocess.run([WORKROOM, "database", *words, "--home", str(h.home)], env=h.env, capture_output=True, text=True)
    subprocess.run(["python3", "-c", "import sqlite3, sys; c = sqlite3.connect(sys.argv[1]); c.execute('PRAGMA user_version = 0'); c.commit()", str(h.home / "workroom.db")], check=True)
    h.start()  # which makes a copy first
    w.again()
    h.go(kept)
    w.ran(kept, "kept-ran")
    w.pause(agent="quick")
    h.kill(signal.SIGTERM)
    name = re.search(r"\S+-v0\.db", tool("copies").stdout).group(0)
    back = tool("put-back", name, "--yes")
    h.start()
    both = [of(x)["pause"] for x in ("careful", "quick")]
    check(back.returncode == 0 and all(x and x["paused"] for x in both), "after a copy of the database is put back, an agent paused in it or just before is paused", back.stdout[-300:] + json.dumps(both)[:500])
    n = len(h.task(kept)["turns"])
    if both[0]:
        w.again()
    time.sleep(3)  # nothing is to start here
    check(len(h.task(kept)["turns"]) == n and not working(h.task(kept)), "and nothing that was kept for it starts by itself", json.dumps(w.line(kept)))
    h.kill(signal.SIGTERM)
