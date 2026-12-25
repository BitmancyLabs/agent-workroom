"""The flow check's `aside` part, in Workrooms of its own: `flow.py WORKROOM --only aside` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib
from flowlib import check, FAKE_ACP, idle, new_repo, record_of, says, until, Workroom


class Side:
    """What a person does with the side questions of one task."""
    def __init__(self, h, task):
        self.h, self.task, self.path = h, task, f"/api/tasks/{task}/sides"

    def view(self):
        return self.h.ok("GET", self.path)

    def ask(self, text, side=None):
        """Ask, and give the side question's number."""
        return self.h.ok("POST", self.path if side is None else f"{self.path}/{side}/ask", {"text": text})["side"]

    def refused(self, text, side=None):
        status, said = self.h.call("POST", self.path if side is None else f"{self.path}/{side}/ask", {"text": text})
        return f"{status} {said.get('error', '')}"

    def of(self, side):
        return self.h.ok("GET", f"{self.path}/{side}")

    def answered(self, side, turns=1):
        """The side question at rest after its answer number `turns`, and the words of its agent."""
        def at_rest():
            v = self.of(side)
            return v if not v["running"] and len(v["turns"]) == turns and v["turns"][-1]["ended_ts"] else None
        v = until(at_rest, f"the answer {turns} of the side question {side}")
        return v, says(v)

    def began(self, side):
        def works():
            return "turn " in " ".join(says(self.of(side)))
        until(works, f"the side question {side} at work")

    def go(self, side):
        work = pathlib.Path(self.h.home) / "sessions" / f"s{self.of(side)['turns'][-1]['session_id']}" / "work"
        (work / "go").write_text("")


def conversation(h, view):
    """The file of a task's conversation, as its agent program keeps it."""
    folder = pathlib.Path(h.home) / "login" / f"s{view['sessions'][0]['id']}" / "projects"
    return next(folder.glob("*/*.jsonl"))


# seconds: 25
def aside(base, others):
    """Side questions: asked while the task works, in a copy of its conversation; the task never sees them. The side
    agent only reads and asks for nothing. One of a task runs at a time and none waits. What it costs counts on the
    task, once. It can be stopped, gone on with and discarded, stays readable after Finish, and is not begun again by a
    restart. An agent that cannot continue a copy gets the conversation as text."""
    cfg = base / "aside-settings" / "config.toml"
    cfg.parent.mkdir()
    cfg.write_text("")
    h = Workroom(base / "h-aside", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-aside"))})
    t = h.new_task(project, "say the word is blue\nwritenow made.txt one\nargv\ncost 0.5", title="Paint it", start=True)
    v = h.wait(t, lambda v: idle(v) and v["turns"])
    started_with = next(s for s in says(v) if s.startswith("args: "))
    s = Side(h, t)
    told = s.view()
    check(told["sides"] == [] and told["why_not"] is None and "first question costs more" in told["told"]["cost"]
          and told["told"]["again"] == "The task worked a few minutes ago, so most of it is cheap to read again."
          and "last commit" in told["told"]["files"], "before the first question the page is told what it costs, in plain words", json.dumps(told))

    # Asked while the task works.
    h.prompt(t, "waitfor go\nsay task went on")
    working = h.wait(t, lambda v: v["turns"][-1]["state"] == "running" and "turn 2" in " ".join(says(v)))
    told = s.view()["told"]
    check(told["again"] == "The task is at work now, so most of it is cheap to read again." and told["tokens"] == 500,
          "while the task works that is said, with how much its conversation holds now", json.dumps(told))
    file = conversation(h, working)
    before = (file.read_text(), [e["id"] for e in working["events"]])
    a = s.ask("say aside-one\nwrite made.txt two\nwritenow made.txt three\nargv\ncat made.txt\nwaitfor go\nmcp")
    s.began(a)
    check(s.view()["sides"][0]["running"] is True and s.refused("say more").startswith("409 a side question of this task is being answered")
          and s.refused("say more", a).startswith("409 a side question of this task is being answered"),
          "one side question of a task runs at a time", json.dumps(s.view())[:600])
    s.go(a)
    one, said = s.answered(a)
    words = "\n".join(said)
    check("turn 3 of this conversation (resumed)" in words and "aside-one" in words, "the side agent goes on in a copy of the task's conversation", words)
    check("not allowed to write made.txt" in words and "could not write made.txt" in words and not h.task(t)["permissions"]
          and "one" in words and h.ok("GET", "/api/state").get("permissions", []) == [], "what it wants to write is refused, and the person is asked for nothing", words)
    args = next(x for x in said if x.startswith("args: "))
    fence = next(e["detail"]["fence"] for e in h.entries("session.sandbox") if e["subject"] == f"task/{a}")
    check("--fork-session" in args and "--mcp-config" not in args and "mcp servers: none" in words
          and not any(x.startswith(("messages: ", "questions: ")) for x in fence)
          and all(w in started_with for w in args.split() if w.startswith("--") and w not in ("--fork-session", "--resume")),
          "it is started as the task was, in a copy and with no tool server", f"{args}\n{started_with}")
    now = h.task(t)
    new = [e for e in now["events"] if e["id"] not in before[1]]
    check(now["turns"][-1]["state"] == "running" and file.read_text() == before[0] and "aside-one" not in json.dumps(now["events"]) and not new,
          "the task works on, and neither its conversation nor its agent's own file of it has a trace of the question", json.dumps(new)[:900])
    h.go(t)
    v = h.wait(t, idle)
    check("task went on" in says(v) and "aside" not in file.read_text() and "turn 3" not in " ".join(says(v)), "the task goes on as if nothing had been asked", str(says(v)[-3:]))

    # A second question goes on in the same copy; its cost is its own, and counts on the task once.
    s.ask("say again-one\ncost 0.25\nargv", a)
    two, said = s.answered(a, 2)
    check("turn 4 of this conversation (resumed)" in " ".join(said) and "--fork-session" not in said[-1], "the next question goes on in the same side question", str(said[-4:]))
    costs = [round(x["cost_usd"], 4) for x in two["turns"]]
    # The copy goes on from the total of the task's conversation, which is no cost of its own.
    check(costs == [0.001, 0.25], "each answer says what it cost itself", str(costs))
    b = s.ask("say another")
    s.answered(b)
    check([x["id"] for x in s.view()["sides"]] == [a, b] and len(h.ok("GET", "/api/state")["tasks"]) == 1, "the side questions are listed on the task, and only there")

    # No side question is a task to ask for, and nothing takes one for it.
    gone = [h.call(m, p, {} if m == "POST" else None)[0] for m, p in (("GET", f"/api/tasks/{a}"), ("POST", f"/api/tasks/{a}/prompt"),
            ("POST", f"/api/tasks/{a}/merge"), ("POST", f"/api/tasks/{a}/discard"), ("GET", f"/api/tasks/{a}/sides"))]
    check(gone == [404] * 5, "a side question is no task: every request for one says it is not there", str(gone))

    # No room: it says so and starts nothing.
    h.prompt(t, "waitfor go")
    h.wait(t, lambda v: v["turns"][-1]["state"] == "running")
    cfg.write_text('[agent]\nturns_at_once = "claude=1"\n')
    full = until(lambda: (r := s.refused("say no room")).startswith("409 Nothing was started") and r, "a side question with no room")
    check(len(s.view()["sides"]) == 2 and not h.entries("turn.line"), "with no room for one more agent it says so, and nothing waits", full)
    cfg.write_text("")
    h.go(t)
    h.wait(t, idle)

    # Stopped, and discarded while it is answered.
    c = until(lambda: s.h.call("POST", s.path, {"text": "waitfor go\nsay too late"})[1].get("side"), "a side question with room again")
    s.began(c)
    h.ok("POST", f"{s.path}/{c}/stop")
    cut, said = s.answered(c)
    check(cut["turns"][0]["state"] == "stopped" and "too late" not in said, "an answer can be stopped", json.dumps(cut["turns"]))
    s.ask("waitfor go", c)
    until(lambda: s.of(c)["running"], "the side question at work again")
    login = pathlib.Path(h.home) / "login" / f"s{cut['turns'][0]['session_id']}"
    h.ok("POST", f"{s.path}/{c}/discard")
    check([x["id"] for x in s.view()["sides"]] == [a, b] and h.call("GET", f"{s.path}/{c}")[0] == 404 and until(lambda: not login.exists(), "its copy removed"),
          "a discarded one is gone, and the copy of the conversation with it")
    asked = record_of(h, t, "side.ask")
    check(len(asked) == 5 and asked[0]["side"] == a and len(record_of(h, t, "side.discard")) == 1, "the record says on the task what was asked and discarded", str(asked)[:600])

    # A restart cuts the answer, and does not begin it again.
    s.ask("waitfor go\nsay never", b)
    until(lambda: s.of(b)["running"], "the side question at work before the restart")
    h.kill(); h.start()
    cut, said = s.answered(b, 2)
    check(cut["turns"][-1]["state"] == "interrupted" and "never" not in said and "ask again" in json.dumps(cut["events"]).lower(), "a restart cuts an answer, which says so and is not begun again", json.dumps(cut["events"][-2:]))
    s.ask("say after all", b)
    check("after all" in s.answered(b, 3)[1], "and it can be asked again")

    # After Finish the answers stay; no more can be asked. They go with a discard.
    status, said = h.finish(t)
    check(status == 200, "the task is finished", str(said))
    h.wait(t, lambda v: v["task"]["state"] == "merged")
    v = s.of(a)
    check("aside-one" in says(v) and "finished" in v["why_not"] and s.refused("say x", a).startswith("409 this task is finished")
          and s.refused("say x").startswith("409"), "after Finish the answers stay to be read, and nothing more can be asked", str(v["why_not"]))
    h.ok("POST", f"{s.path}/{a}/discard")
    check([x["id"] for x in s.view()["sides"]] == [b], "and one can still be discarded")
    other = h.new_task(project, "say hi\nsay the sky is grey", title="Another", start=True)
    v = h.wait(other, lambda v: idle(v) and v["turns"])
    o = Side(h, other)
    # The sign-in is renewed in the first answer: what starts again is still told that it is a copy, and what it may do.
    renewed = o.ask("authfail\ntold")
    v2, said = o.answered(renewed, 2)
    told = next((x for x in said if x.startswith("told: ")), "")
    check([x["state"] for x in v2["turns"]] == ["failed", "done"] and "This is a side question" in told and "You are a copy of the task's agent" in told
          and "You only read" in told, "an answer started again after the sign-in was renewed is told again that it is a side question", f"{v2['turns']} {told}"[:900])

    # Claude Code deleted the conversation's file, as it does with old ones: the newest part goes as text, and the page says so.
    conversation(h, v).unlink()
    told = o.view()["told"]
    check("no file of this conversation to copy" in told["as_text"] and "as text" in told["as_text"] and "cost" not in told and "again" not in told,
          "where the conversation's file is gone the page says so before the question", json.dumps(told))
    side = o.ask("say beside\nargv")
    words = "\n".join(o.answered(side)[1])
    check("turn 1 of this conversation" in words and "the sky is grey" in words and "beside" in words and "--fork-session" not in words and "--resume" not in words,
          "and the side agent is given the newest part of it as text", words[:900])
    o.ask("say still beside", side)
    check("turn 2 of this conversation (resumed)" in " ".join(o.answered(side, 2)[1]), "the next question goes on in its own conversation")
    h.ok("POST", f"/api/tasks/{other}/discard")
    check(o.view()["sides"] == [], "a task that is discarded takes its side questions with it")

    as_text(base, others)


def as_text(base, others):
    """An agent program that cannot continue a copy."""
    token = base / "aside-sign-in"
    token.write_text("not a real sign-in\n")
    env = {"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_LOGIN_FILE": str(token), "WORKROOM_AGENT_EGRESS": "",
           "WORKROOM_AGENT_ARGS": "acp --sign-in .gemini/antigravity-cli/antigravity-oauth-token --empty-mcp-config"}
    h = Workroom(base / "h-aside-acp", env).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-aside-acp"))})
    t = h.new_task(project, "say hello\nsay the word is green", title="Green", start=True)
    h.wait(t, lambda v: idle(v) and v["turns"])
    s = Side(h, t)
    told = s.view()["told"]
    check(told["as_text"].startswith("Antigravity CLI can't continue a copy. It gets the newest part of the conversation as text")
          and "cost" not in told and "again" not in told, "of an agent that cannot continue a copy the page says so", json.dumps(told))
    a = s.ask("say beside it")
    v, said = s.answered(a)
    words = "\n".join(said)
    # The stand-in does the lines of its message: also those of the conversation it was given as text.
    check("turn 1 of this conversation" in words and "the word is green" in words and "beside it" in words, "it is given the newest of the conversation as text", words)
    s.ask("write no.txt no", a)
    v, said = s.answered(a, 2)
    check("not allowed" in " ".join(said[-3:]) and h.task(t)["permissions"] == [], "and it may not write either", str(said[-3:]))
