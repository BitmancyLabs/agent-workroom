"""The flow check's parts `lead_again` and `lead_again_refused`, each in a Workroom of its own: `flow.py WORKROOM --only
lead_again` runs one alone. What the parts share is in flowlib.py."""
import json
from flowlib import answer_all, check, idle, new_repo, rested, says, step_yaml, until, workflow_yaml, Workroom

notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
ACTS = {"enter": ["start_agent"], "turn_end": ["use_outcome"]}


class Led:
    """A Workroom with a coordinator that may start tasks, and workflows of the person's own."""

    def __init__(self, base, others, name):
        cfg = base / f"{name}-settings" / "config.toml"
        (cfg.parent / "prompts").mkdir(parents=True)
        for step, said in {"build": "md I built it.\noutcome done", "edit": "md I went over it.\noutcome done",
                           "read": "md I read it.\noutcome approve"}.items():
            (cfg.parent / "prompts" / f"{step}.md").write_text(said + "\n")
        # The news would start the coordinator between the calls of this check.
        self.h = h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_LEAD_SETTLE_MS": "600000"}).start(); others.append(h)
        build = step_yaml("build", "Building", "active", prompt="prompts/build.md", on=ACTS, outcomes={"done": "read"})
        read = step_yaml("read", "Being read", "active", prompt="prompts/read.md", access="read", max_visits=1, on=ACTS, outcomes={"approve": "finished"})
        last = step_yaml("finished", "Finished", "done")
        self.flow("make", "build", build, read, last)
        for name in ("Writer", "Editor"):
            h.ok("POST", "/api/orgs/default/agents", {"name": name, "about": "Works", "kind": "claude", "mode": "accept-edits"})
        self.flow("two", "build", step_yaml("build", "Writing", "active", agent="writer", prompt="prompts/build.md", on=ACTS, outcomes={"done": "edit"}),
                  step_yaml("edit", "Editing", "active", agent="editor", prompt="prompts/edit.md", on=ACTS, outcomes={"done": "read"}), read, last)
        self.flow("asks", "build", build.replace("done: read", "done: ready"), step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"yes": "finished"}), last)
        # Neither has a step that builds.
        self.flow("bare", "todo", step_yaml("todo", "To do", "backlog"), last)
        self.flow("end", "finished", last)
        self.p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"{name}-repo")), "name": name})["id"]
        self.lead = h.ok("POST", f"/api/projects/{self.p}/coordinator", {"on": True, "may": "make"})["task"]
        h.wait(self.lead, idle)

    def flow(self, id, start, *steps):
        self.h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, start, *steps)})

    def wr(self, name, args):
        before = len(says(self.h.task(self.lead)))
        self.h.prompt(self.lead, f"wr {name} " + json.dumps(args))
        return " ".join(says(answer_all(self.h, self.lead))[before:])

    def again(self, t, message="say put right"):
        return self.wr("restart_task", {"task": t, "message": message})

    def back(self, t, message="say put right"):
        return self.wr("send_back_task", {"task": t, "message": message})

    def made(self, title, prompt, workflow=""):
        """A task the coordinator started, at rest."""
        self.wr("start_task", {"title": title, "prompt": prompt, **({"workflow": workflow} if workflow else {})})
        t = until(lambda: next((t["id"] for t in self.h.ok("GET", "/api/state")["tasks"] if t["title"] == title), None), f"the task {title}")
        self.h.wait(t, lambda v: idle(v) and rested(v) and v["turns"])
        return t

    def way(self, t):
        return [e["detail"]["to"] for e in self.h.entries("task.move", task=t)]

    def at(self, t, step, turns):
        """Wait until the task rests in a step after so many turns."""
        return self.h.wait(t, lambda v: idle(v) and rested(v) and v["task"]["step"] == step and len(v["turns"]) >= turns)

    def file(self, t, name="page.txt"):
        from pathlib import Path
        f = Path(self.h.task(t)["task"]["worktree"]) / name
        return f.read_text().strip() if f.is_file() else ""


# fits: crates/workroom/src/engine/actions/by_lead.rs crates/workroom/src/engine/leads.rs
# seconds: 40
def lead_again(base, others):
    """A project's coordinator starts a task of its own again that stopped by itself, and sends one back that is ready: its
    words reach the agent, reading comes again though it had its last try, the person sees who did it, and there is an
    end to it."""
    w = Led(base, others, "la")
    h = w.h

    # A turn that failed: the same step runs again, with its prompt.
    t = w.made("Fails", "fail", "make")
    v = h.task(t)
    check(v["turns"][-1]["state"] == "failed" and v["task"]["step"] == "build" and v["task"]["move"]["who"] != "nobody", "a turn that fails leaves the task in its step", json.dumps(v["task"])[:900])
    said = w.again(t, "writenow page.txt first")
    v = w.at(t, "finished", 3)
    check("was started again" in said and "1 of at most 3 times" in said and w.file(t) == "first" and w.way(t) == ["read", "finished"],
          "a stopped task starts again in its step, with the coordinator's words, and goes on from there", json.dumps([said, w.way(t), notes(v)])[:1800])
    e = h.entries("lead.restart", task=t)
    check(len(e) == 1 and e[0]["actor"].startswith("agent:") and e[0]["detail"]["principal"].startswith("turn:") and e[0]["detail"]["text"] == "writenow page.txt first"
          and any("coordinator started this task again (1 of at most 3 times)" in n for n in notes(v)),
          "the record and the conversation say who started it, and with what words", json.dumps([e, notes(v)])[:1500])
    m = h.ok("GET", f"/api/tasks/{t}/messages")["messages"]
    check([(x["text"], x["state"], x["from_task"]) for x in m] == [("writenow page.txt first", "delivered", w.lead)], "what it said is a message of its agent's, given once", json.dumps(m)[:900])

    # Ready, but not right: to the step whose agent did the work, and read again, though that had its one try.
    said = w.back(t, "writenow page.txt second")
    v = w.at(t, "finished", 5)
    check("sent back to the step “Building”" in said and w.file(t) == "second" and w.way(t) == ["read", "finished", "build", "read", "finished"] and v["task"]["state"] == "idle",
          "a ready task goes back to be built, is read again, and is ready again", json.dumps([said, w.way(t), notes(v)])[:1800])
    e = h.entries("lead.send_back", task=t)
    check(len(e) == 1 and (e[0]["detail"]["from"], e[0]["detail"]["to"], e[0]["detail"]["times"]) == ("finished", "build", 2) and any("because the project's coordinator sent it back" in n for n in notes(v)),
          "the record and the conversation say that too", json.dumps([e, notes(v)])[:1500])

    # Three in all, and then it is the person's.
    w.back(t, "writenow page.txt third")
    w.at(t, "finished", 7)
    said = w.back(t, "writenow page.txt fourth")
    check("left to the person" in said and w.file(t) == "third" and len(w.way(t)) == 8, "after three times it is left to the person", said)

    # A turn that gave no outcome, also after it was asked once more.
    t = w.made("No outcome", "writenow page.txt draft\noutcome -", "make")
    check(h.task(t)["task"]["step"] == "build", "a turn without an outcome leaves the task in its step", json.dumps(notes(h.task(t)))[:900])
    said = w.again(t, "say with an outcome")
    w.at(t, "finished", 3)
    check("was started again" in said, "a task whose agent gave no outcome starts again", said)

    # Several agents: the one that changed the files has it back, not the one that worked last.
    t = w.made("Two agents", "writenow page.txt first", "two")
    w.at(t, "finished", 3)
    # The editor writes the same page once more, which changes nothing. The writer is paused, so its turn waits.
    h.ok("POST", "/api/orgs/default/agents/writer/pause", {"how": "stop"})
    said = w.back(t, "writenow more.txt second")
    check("sent back to the step “Writing”" in said and "It has not begun yet" in said and "do not start it again" in said and len(h.task(t)["turns"]) == 3,
          "where the agent can't start now, the coordinator is told that the task waits", said)
    h.ok("POST", "/api/orgs/default/agents/writer/resume", {"how": "all"})
    w.at(t, "finished", 6)
    check(w.file(t, "more.txt") == "second" and w.way(t) == ["edit", "read", "finished", "build", "edit", "read", "finished"], "with several agents it goes to the one that did the work", json.dumps([said, w.way(t)]))

    # Where the agent can't start at all, the coordinator is told why. That try counts, and its words wait for the agent.
    t = w.made("No prompt", "fail", "make")
    prompt = base / "la-settings" / "prompts" / "build.md"
    text = prompt.read_text(); prompt.unlink()
    said = w.again(t, "say one")
    check("did not start" in said and "1 of at most 3 times" in said and len(h.task(t)["turns"]) == 1, "a start that fails is told, with why, and counts", said)
    states = lambda: [m["state"] for m in h.ok("GET", f"/api/tasks/{t}/messages")["messages"]]
    prompt.write_text(text)
    said = w.again(t, "writenow page.txt two")
    w.at(t, "finished", 3)
    check("2 of at most 3 times" in said and w.file(t) == "two" and states() == ["delivered"] * 2, "it can be tried again, and the agent is given both", json.dumps([said, states()]))
    # The same for one that is sent back: it has left its last step by then, and everybody is told so.
    prompt.unlink()
    said = w.back(t, "writenow page.txt three")
    v = h.task(t)
    e = h.entries("lead.send_back", task=t)
    check("sent back to the step “Building”" in said and "did not start" in said and "stands in that step now" in said and v["task"]["step"] == "build" and len(v["turns"]) == 3
          and [x["detail"]["text"] for x in e] == ["writenow page.txt three"] and any("coordinator sent this task back (3 of at most 3 times)" in n for n in notes(v)),
          "sent back where the agent can't start, the coordinator, the record and the conversation say where the task is", json.dumps([said, e, notes(v)])[:1800])
    said = w.again(t, "say more")
    check("left to the person" in said and states()[2:] == ["waiting"], "starts that fail come to an end too", json.dumps([said, states()]))
    prompt.write_text(text)
    h.move(t, "build", again=True)
    w.at(t, "finished", 5)
    check(w.file(t) == "three" and states() == ["delivered"] * 3, "when the person runs the step, its agent has the coordinator's words", json.dumps(states()))

    # The built-in workflow: its one agent goes on.
    t = w.made("Built in", "fail")
    said = w.again(t, "writenow page.txt first")
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
    check("was started again" in said and v["turns"][-1]["state"] == "done" and w.file(t) == "first", "on the built-in workflow a stopped task starts again", json.dumps([said, notes(v)])[:900])
    said = w.back(t, "writenow page.txt second")
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
    check("was sent back" in said and w.file(t) == "second", "and one that is ready goes on with what is wrong", json.dumps([said, notes(v)])[:900])


# fits: crates/workroom/src/engine/actions/by_lead.rs crates/workroom/src/engine/leads.rs
# seconds: 40
def lead_again_refused(base, others):
    """What a project's coordinator can't start again or send back: a task that isn't its own, one the person stopped or
    finished, one that waits for the person, and one with nothing to go back to. Nothing of any of them moves."""
    w = Led(base, others, "lr")
    h = w.h

    def refused(t, call, word, what):
        before = (len(h.task(t)["turns"]), w.way(t))
        said = call(t)
        after = (len(h.task(t)["turns"]), w.way(t))
        check("workroom refused: " in said and word in said and before == after and not h.entries("lead.restart", task=t) and not h.entries("lead.send_back", task=t),
              what, json.dumps([said, before, after]))

    # The person's own, and another project's.
    mine = h.new_task(w.p, "fail", start=True, title="Mine")
    h.wait(mine, lambda v: idle(v) and v["turns"])
    other = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "lr-other")), "name": "other"})["id"]
    away = h.new_task(other, "fail", start=True, title="Away")
    h.wait(away, lambda v: idle(v) and v["turns"])
    for call in (w.again, w.back):
        refused(mine, call, "you did not start this task", "a task it did not start is refused")
        refused(away, call, "there is no task", "another project's is not there for it")

    # Nothing has stopped, and nothing is ready.
    t = w.made("At rest", "writenow page.txt x")
    refused(t, w.again, "has not stopped", "a task whose turn ended as it should is not started again")
    t = w.made("Fails", "fail", "make")
    refused(t, w.back, "is not ready", "a task that is not ready is not sent back")

    # The person takes back that it may start tasks, while tasks it started are open; and gives it again.
    ready = w.made("Ready", "writenow page.txt x", "make")
    w.at(ready, "finished", 2)
    may = lambda what: h.ok("POST", f"/api/projects/{w.p}/coordinator", {"may": what})
    may("propose")
    refused(t, w.again, "you may only propose", "one that may only propose starts nothing again, also what it started before")
    refused(ready, w.back, "you may only propose", "and sends nothing back")
    may("make")
    # The person wrote to this one meanwhile, and no script has it: it may still go on.
    h.prompt(ready, "writenow page.txt y")
    w.at(ready, "finished", 3)
    said = w.back(ready, "writenow page.txt z")
    w.at(ready, "finished", 5)
    check("was sent back" in said and w.file(ready) == "z", "let start tasks again, it sends back one the person wrote to", said)

    # The person's own stop, of a turn that would otherwise look like any other that ended early.
    w.wr("start_task", {"title": "Stopped", "prompt": "waitfor go", "workflow": "make"})
    t = until(lambda: next((t["id"] for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == "Stopped"), None), "the task")
    h.wait(t, lambda v: v["turns"] and v["turns"][-1]["state"] == "running")
    refused(t, w.again, "is at work", "one at work is not started a second time")
    h.ok("POST", f"/api/tasks/{t}/stop")
    h.wait(t, lambda v: idle(v) and rested(v))
    refused(t, w.again, "the person stopped this task", "one the person stopped stays stopped")

    # Its workflow gives the next word to the person: it looks like the stop above on the page, and is not one.
    t = w.made("Asks", "writenow page.txt x", "asks")
    w.at(t, "ready", 1)
    refused(t, w.again, "waits for the person", "a wait the workflow gives to the person is theirs")
    refused(t, w.back, "is not ready", "and is not gone round by sending back")

    # A workflow with no step that builds: back to where the agent worked, whose step starts nobody, so the words do.
    t = w.made("Bare", "writenow page.txt x", "bare")
    h.move(t, "finished")
    w.at(t, "finished", 1)
    said = w.back(t, "writenow page.txt y")
    w.at(t, "todo", 2)
    check("sent back to the step “To do”" in said and w.file(t) == "y", "with no step that builds it goes back to where its agent worked", said)
    # Its agent worked in the last step alone: there is nothing before it to go back to.
    t = w.made("Nowhere", "writenow page.txt x", "end")
    refused(t, w.back, "no step to send it back to", "with no such step it is refused")

    # Finished, or discarded.
    t = w.made("Goes in", "writenow page.txt x", "make")
    w.at(t, "finished", 2)
    h.goes_in(t)
    refused(t, w.back, "is finished, closed or discarded", "a finished task is not sent back")
    t = w.made("Thrown away", "fail", "make")
    h.ok("POST", f"/api/tasks/{t}/discard")
    refused(t, w.again, "is finished, closed or discarded", "a discarded task is not started again")
