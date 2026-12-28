"""The flow check's parts about a turn that is for something else and is told of two versions on its way, each in a Workroom
of its own: `flow.py WORKROOM --only told_on_the_way` runs the first alone. They share the class here, what
flow_told_to_combine.py has, and what is in flowlib.py."""
import json, pathlib, signal, sqlite3
from flow_agent_pause import notes, WORKS
from flow_cut_before import whole
from flow_said_not_lost import piece
from flow_told_to_combine import AT, Combining, FILES, OPEN, shown, WHOLE
from flowlib import check, git, idle, new_repo, record_of, rested, says, step_yaml, turn_end, until

MARKED = "these files have conflicts: a.txt, c.txt."
SHORT = "these files have two versions that are not combined yet: a.txt, c.txt. You need not combine them for this message"
BOTH = {"a.txt": "both a\n", "c.txt": "both c\n"}
COMBINES = "writenow a.txt both a\nwritenow c.txt both c"
STEP = f"told all\n{COMBINES}\nsay did-step"
NOTE = "mind the colours"
TOLD_SO = "two versions are not combined yet: a.txt, c.txt. "


class OnTheWay(Combining):
    """One whose items can go from each step to others: to the same agent and to another, past a command, to one that only
    reads, to one that a message starts, and to rest."""
    def __init__(self, base, others, name, holds=()):
        super().__init__(base, others, name, holds=holds)
        self.on = "ways"
        self.agent("second", "Second")
        step = lambda id, agent="quick", on=WORKS, prompt="write", **more: step_yaml(
            id, id.title(), "active", agent=agent, prompt=f"prompts/{prompt}.md", on=on, outcomes={"done": "rest", "same": id, "other": "other"}, **more)
        self.says_at("look", "told all\nsay looked\noutcome done")
        command = 'run_command: { run: ["echo", "tested"], timeout: 60 }'
        self.flow("ways", step("write"), step("other", "careful"), step("checks", on={**WORKS, "enter": [command, "start_agent"]}),
                  step("elsewhere", "second"), step("reads", prompt="look", access="read"), step("talks", on={"comment": ["start_agent"], "turn_end": ["use_outcome"]}),
                  step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}))

    def several(self, *titles):
        """Items of one project that each changed both files, which the project changed too since. Their agent combines
        them when it is asked to."""
        repo = new_repo(self.base / f"repo-{self.name}-several")
        p = self.h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        self.does("writenow a.txt task\nwritenow c.txt task\n" + "\n".join(f"oncombine {x}" for x in COMBINES.split("\n")))
        made = {title: self.h.new_task(p, "Work.", title=title, workflow=self.on) for title in titles}
        for t in made.values():
            self.h.move(t, "write")
        for t in made.values():
            self.h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest", 90)
        for name in BOTH:
            (repo / name).write_text("project\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "newer")
        self.does(STEP)
        return made

    def full(self):
        """No room on the machine, until the turn this gives is let go."""
        self.room(1)
        t = self.new("say begun\nwaitfor go", "Has the place", agent="quick")
        self.ran(t, "begun")
        return t

    def room(self, turns):
        self.cfg.write_text(self.cfg.read_text().split("[machine]")[0] + f'[machine]\nturns = "{turns}"\n')

    def asks(self, t, step="write"):
        """The start of the item's step waits for room, if one is given, and Workroom's request with it."""
        if step:
            self.h.move(t, step)
            self.waits(t)
        self.h.ok("POST", f"/api/tasks/{t}/update")
        self.waits(t)
        assert self.open(t) == ["a.txt", "c.txt"], self.open(t)

    def waits(self, t):
        until(lambda: self.line(t), f"a turn of task {t} to wait for room")

    def behind_others(self):
        """How many turns wait behind their task's first."""
        with sqlite3.connect(f"file:{pathlib.Path(self.h.home) / 'workroom.db'}?mode=ro", uri=True) as db:
            return db.execute("SELECT COUNT(*) FROM turn_behind").fetchone()[0]

    def told(self, t):
        """What each turn that says so was told, but for the same said again with its outcome."""
        return [x for x in says(self.h.task(t)) if x.startswith("told: ") and not x.endswith("OUTCOME: done")]

    def states(self, t):
        """What each turn of the item was told of two versions, as the database has it."""
        with sqlite3.connect(f"file:{pathlib.Path(self.h.home) / 'workroom.db'}?mode=ro", uri=True) as db:
            return [x for x, in db.execute("SELECT told_combine FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ? ORDER BY t.id", (t,))]

    def does_both(self, t, what, said=(), n=1, note=""):
        """The item's one turn since its first `n` was told of both files once, ahead of its step's part, did both, and the
        conversation shows the step's words as they are."""
        v = self.h.wait(t, lambda v: len(v["turns"]) > n and rested(v) and v["task"]["step"] == "rest" and not v["task"]["line"], 90)
        heard = self.told(t)
        turn = v["turns"][-1]
        check(len(v["turns"]) == n + 1 and len(heard) == 1 and heard[0].count(MARKED) == 1 and -1 < heard[0].find(MARKED) < heard[0].find("say did-step")
              and heard[0].count(NOTE) == turn["prompt"].count(NOTE) == int(bool(note)), f"{what}: one turn, told once of both files, before its step's part",
              json.dumps([len(v["turns"]), heard, turn["prompt"]])[:2500])
        check("merged the branch" not in turn["prompt"] and "did-step\noutcome done" in turn["prompt"] and turn["by"].startswith("workflow:")
              and sum(TOLD_SO in x for x in notes(v)) == 1, f"{what}: the conversation shows the step's own words, and says apart who was told", json.dumps([turn["prompt"], notes(v)[-6:]])[:1500])
        self.concluded(t, BOTH, f"{what}: that turn made one of the two, and went on with its step")


# fits: crates/workroom/src/engine/combining.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/workflows.rs
# seconds: 50
def told_on_the_way(base, others):
    """However the turn is replaced that Workroom's request to combine two versions waited with, the next agent that may
    write is told of them, once and before what its turn is for, and one turn does both."""
    w = OnTheWay(base, others, "ow")
    h = w.h
    me = base / "ow-home"
    for file, words in ((me / ".claude", "default sign-in"), (me / "logins" / "b", "sign-in of b")):
        file.mkdir(parents=True); (file / ".credentials.json").write_text(words + "\n")
    h.kill(signal.SIGTERM)
    h.env["HOME"] = str(me); h.env.pop("WORKROOM_AGENT_LOGIN_FILE", None)
    h.start()
    h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b", "offer": True})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    w.agent("second", "Second", more="account: b\n")
    t = w.several("run again", "run again with a note", "sent to the same step", "moved to another agent", "sent to another agent", "moved to a step with a command first",
                  "moved to rest and on", "given to another account", "asked at rest, then moved", "taken out of the line, then run again")
    has_it = w.full()
    for what, item in t.items():
        w.asks(item, None if "at rest" in what else "write")
    began = {what: w.line(item) for what, item in t.items()}
    h.move(t["run again"], "write", again=True)
    h.move(t["run again with a note"], "write", again=True, message=NOTE)
    h.ok("POST", f"/api/tasks/{t['sent to the same step']}/outcome", {"word": "same"})
    h.move(t["moved to another agent"], "other")
    h.ok("POST", f"/api/tasks/{t['sent to another agent']}/outcome", {"word": "other"})
    h.move(t["moved to a step with a command first"], "checks")
    h.move(t["moved to rest and on"], "rest")
    h.move(t["moved to rest and on"], "write")
    h.move(t["given to another account"], "elsewhere")
    h.move(t["asked at rest, then moved"], "write")
    h.ok("POST", f"/api/tasks/{t['taken out of the line, then run again']}/line/out")
    h.move(t["taken out of the line, then run again"], "write", again=True)
    # Each start waits behind its request, but for the one whose request went with its place.
    until(lambda: w.behind_others() == len(t) - 1, "every step to start its agent")
    check(all(began.values()) and all(len(h.task(item)["turns"]) == 1 for item in t.values()), "nothing began while there was no room", str(began)[:600])
    h.go(has_it)
    for what, item in t.items():
        w.does_both(item, what, note="note" in what)
    check(all(any("Careful reviewer was told so" in x for x in notes(h.task(t[what]))) for what in ("moved to another agent", "sent to another agent")),
          "and it is said by name who was told", str(notes(h.task(t["moved to another agent"]))[-5:]))
    check(all(w.states(item)[-1] == 2 for item in t.values()), "kept as told on the way")
    check(turn_end(h, t["given to another account"])["account"] == "b", "and the other account ran the turn it was given", str(turn_end(h, t["given to another account"])["account"]))
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/combining.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/turn_behind.rs
# seconds: 50
def told_on_the_way_waits(base, others):
    """The request goes alone and first where the start behind it may not write or cannot begin, or where there is none; it
    goes without a turn once the two versions are one. And nothing is told twice."""
    w = OnTheWay(base, others, "wa")
    h = w.h
    # An item that waits for the person after each turn, with a message they wrote while a turn ran.
    w.on, waits = "keeps", {"enter": ["wait_for_person"], "turn_end": ["wait_for_person"]}
    w.flow("keeps", step_yaml("write", "Write", "active", agent="quick", prompt="prompts/write.md", on=WORKS, outcomes={"done": "rest", "asks": "asks"}),
           step_yaml("asks", "Asks", "waiting", on=waits), step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}))
    kept = w.behind()
    w.says_at("write", "say at-it\nwaitfor go\noutcome asks")
    h.move(kept, "write"); h.wait(kept, lambda v: "at-it" in says(v))
    h.prompt(kept, "say before"); h.go(kept)
    h.wait(kept, lambda v: rested(v) and v["task"]["step"] == "asks" and v["workflow"]["waiting"] and v["queued"])
    w.on = "ways"
    t = w.several("Update pressed twice", "a message meanwhile", "moved to rest", "a reading step", "combined by hand", "combined by hand, asked alone", "its agent is paused")
    t["combined by hand, with messages"] = kept
    has_it = w.full()
    for what, item in t.items():
        w.asks(item, {"a reading step": None, "combined by hand, asked alone": None, "combined by hand, with messages": None, "its agent is paused": "other"}.get(what, "write"))
    # A turn that only reads takes no room of its own: it waits for the request.
    h.move(t["a reading step"], "reads")
    h.ok("POST", f"/api/tasks/{t['Update pressed twice']}/update")
    h.prompt(t["a message meanwhile"], "told all\nsay heard-it\noutcome done")
    h.move(t["moved to rest"], "rest")
    h.prompt(kept, "say since")
    for what in ("combined by hand", "combined by hand, asked alone", "combined by hand, with messages"):
        copy = w.copy(t[what])
        for name, text in BOTH.items():
            (copy / name).write_text(text)
        git(copy, "add", "-A"); git(copy, "commit", "-q", "-m", "by hand")
    w.pause()
    h.go(has_it)

    w.does_both(t["Update pressed twice"], "Update pressed twice")

    v = h.wait(t["a message meanwhile"], lambda v: "heard-it" in says(v) and rested(v), 90)
    heard = w.told(t["a message meanwhile"])
    check([x.count(MARKED) for x in heard] == [1, 0] and heard[1].startswith("told: told all | say heard-it") and w.open(t["a message meanwhile"]) is None,
          "a message for the item goes to the turn that does both, or after it, and is told nothing itself", json.dumps([[x["by"] for x in v["turns"]], heard])[:1500])

    v = h.wait(t["moved to rest"], lambda v: len(v["turns"]) == 2 and rested(v), 90)
    check(v["turns"][1]["by"] == "workroom" and MARKED in v["turns"][1]["prompt"] and w.open(t["moved to rest"]) is None and "did-step" not in says(v),
          "moved to rest, the request is a turn of its own", json.dumps(v["turns"][1])[:900])

    v = h.wait(t["a reading step"], lambda v: "looked" in says(v) and rested(v), 90)
    check([x["by"].split(":")[0] for x in v["turns"][1:]] == ["workroom", "workflow"] and w.states(t["a reading step"])[1:] == [1, 0]
          and all("merged the branch" not in x and SHORT not in x for x in w.told(t["a reading step"])) and w.open(t["a reading step"]) is None,
          "before a step that only reads, the request runs first and alone, and the reading turn is not given it", json.dumps([w.told(t["a reading step"]), w.states(t["a reading step"])])[:1500])

    v = h.wait(t["combined by hand"], lambda v: "did-step" in says(v) and rested(v), 90)
    check(len(v["turns"]) == 2 and not any("merged the branch" in x for x in w.told(t["combined by hand"])) and v["turns"][1]["state"] == "done" and not any(TOLD_SO in x for x in notes(v)),
          "combined by hand meanwhile, the request goes without a turn, and the step's agent is told nothing", json.dumps([len(v["turns"]), w.told(t["combined by hand"])])[:1500])
    alone = t["combined by hand, asked alone"]
    until(lambda: not w.line(alone), "the request that is not needed any more to go", 60)
    check(len(h.task(alone)["turns"]) == 1 and idle(h.task(alone)), "and alone it starts no agent", str(len(h.task(alone)["turns"])))
    # Let go too, the older one would have gone first.
    v = h.wait(kept, lambda v: "since" in says(v) and rested(v) and v["workflow"]["waiting"], 60)
    check(len(v["turns"]) == 3 and "before" not in says(v) and [q["text"] for q in v["queued"]] == ["say before"],
          "a message written since it waited goes by itself, and one from before it, while a turn ran, stays for the person", json.dumps([[x["prompt"] for x in v["turns"]], v["queued"]])[:900])

    held = t["its agent is paused"]
    v = h.wait(held, lambda v: len(v["turns"]) == 2 and idle(v) and (v["task"]["line"] or {}).get("for") == "paused", 90)
    check(v["turns"][1]["by"] == "workroom" and w.open(held) is None, "a start whose agent is paused does not take the request's place, and does not hold it up", json.dumps(v["turns"][1])[:900])
    w.again()
    v = h.wait(held, lambda v: "did-step" in says(v) and rested(v), 60)
    check(len(v["turns"]) == 3 and not any("merged the branch" in x for x in w.told(held)), "and is told nothing when it goes", json.dumps(w.told(held))[:900])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn/mod.rs crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/writer.rs crates/workroom/src/engine/actions/status.rs crates/workroom/src/engine/cut_before.rs
# seconds: 55
def told_on_the_way_cut(base, others):
    """A restart while both wait, one between the turn's start and its agent's first word, and one before the agent has named
    its conversation, neither lose the request nor tell of it twice; a turn stopped before its agent had the words leaves them to the next.
    An agent that comes back in a new conversation, as its last is too old, is told as any other. And the page names who combines."""
    w = OnTheWay(base, others, "cu", holds=("WRITTEN_HOLD",))
    h = w.h
    t = w.several("a restart while both wait", "a restart before the first word", "stopped before the first word",
                  "a restart before its conversation has a name", "a request that was stopped", "who combines")
    behind = w.behind_others

    def waiting():
        item = t["a restart while both wait"]
        has_it = w.full()
        w.asks(item)
        check(behind() == 1, "the step's start waits behind the request", str(behind()))
        h.kill(); h.start()
        h.wait(has_it, lambda v: says(v).count("begun") == 2, 60)
        h.go(has_it)
        w.does_both(item, "a restart while both wait")
        check(behind() == 0 and not w.line(item), "and nothing of them waits any more")
        w.room(8)
    piece("a restart while both wait", waiting)

    def between(what, cut):
        item = t[what]
        has_it = w.full()
        w.asks(item)
        w.hold["WRITTEN_HOLD"].write_text("")
        h.go(has_it)
        w.held_at("WRITTEN_HOLD")
        check(behind() == 0 and not w.line(item) and w.states(item)[-1] == 2, f"{what}: the request and the start end with the write that begins the turn", str([behind(), w.states(item)]))
        cut(item)
        w.room(8)

    def killed():
        def cut(item):
            h.kill()
            w.let("WRITTEN_HOLD")
            h.start()
            w.does_both(item, "a restart before the first word", n=2)
        between("a restart before the first word", cut)
    piece("a restart before the first word", killed)

    def stopped():
        def cut(item):
            h.ok("POST", f"/api/tasks/{item}/stop")
            w.let("WRITTEN_HOLD")
            v = h.wait(item, lambda v: v["turns"][-1]["state"] == "stopped" and rested(v))
            check(not w.told(item) and w.open(item) == ["a.txt", "c.txt"], "stopped before its agent had the words, the files stay open", str(says(v)[-3:]))
            h.move(item, "write", again=True)
            v = h.wait(item, lambda v: len(v["turns"]) == 3 and rested(v), 60)
            check([x.count(MARKED) for x in w.told(item)] == [1], "and the next turn is told again", json.dumps(w.told(item))[:900])
            w.concluded(item, BOTH, "which makes one of the two")
        between("stopped before the first word", cut)
    piece("stopped before the first word", stopped)

    def unnamed():
        """Another agent takes the item over, so its conversation is new: the turn starts again whole, and what it is told of
        the two versions is not a part of what is kept of it."""
        what = "a restart before its conversation has a name"
        item = t[what]
        has_it = w.full()
        w.does(f"unnamed named\n{STEP}")
        w.asks(item, "other")
        h.go(has_it)
        until(lambda: list(h.home.glob("login/s*/**/unnamed-named")), "the agent to have its prompt")
        with sqlite3.connect(f"file:{h.home / 'workroom.db'}?mode=ro", uri=True) as db:
            kept = [x for x, in db.execute("SELECT data FROM workflow_kept WHERE task_id = ? AND kind = 'turn_whole'", (item,))]
        check(len(kept) == 1 and MARKED not in kept[0], f"{what}: the turn is kept whole, without what it was told of the two versions", str(kept)[:1500])
        h.kill(); h.start()
        v = h.wait(item, lambda v: len(v["turns"]) == 3 and rested(v) and v["task"]["step"] == "rest", 60)
        heard = w.told(item)
        check(len(heard) == 1 and whole(heard[0], MARKED, "say did-step", f"The item: {what}") and heard[0].find(MARKED) < heard[0].find("say did-step") and v["turns"][-1]["prompt"] == v["turns"][-2]["prompt"],
              f"{what}: the next turn has its own words whole, and is told of the two versions once, before them", json.dumps([heard, v["turns"][-1]["prompt"]])[:2500])
        check(w.states(item)[-2:] == [2, 2], f"{what}: both were told on the way", str(w.states(item)))
        w.concluded(item, BOTH, f"{what}: which makes one of the two")
        w.does(STEP)
        w.room(8)
    piece("a restart before its conversation has a name", unnamed)

    def comes_back():
        """The step's own agent, whose last turn left the files open, is started again when that conversation is too old."""
        what = "its own agent back after more than an hour"
        item = w.left_open()
        w.does(STEP)
        w.later(4000)
        h.move(item, "write")
        w.does_both(item, what, n=2)
        heard, sent, v = w.told(item), record_of(h, item, "prompt.send"), h.task(item)
        check(sent[-2]["resumes"] and not sent[-1]["resumes"] and sum("its last one ended more than an hour ago" in x for x in notes(v)) == 1,
              f"{what}: the turn is in a new conversation, and the item says why", json.dumps([[s["resumes"] for s in sent], notes(v)[-6:]])[:1500])
        check(heard[0].count("The item: Two versions") == 1 and -1 < heard[0].find(MARKED) < heard[0].find("The item: Two versions") and w.states(item)[-1] == 2,
              f"{what}: it is told of the two versions before all that its step tells an agent that starts anew", json.dumps([heard, w.states(item)])[:2500])
        w.later(-w.ahead)
    piece("its own agent back after more than an hour", comes_back)

    def the_request_stopped():
        item = w.behind(more="\noncombine say asked\noncombine waitfor go")
        w.update(item, lambda v: "asked" in says(v))
        h.ok("POST", f"/api/tasks/{item}/stop"); h.wait(item, rested)
        # Marks are left in the files, so this conversation is told in the same words, and waits as it did.
        w.does(STEP)
        h.move(item, "write")
        h.wait(item, lambda v: says(v).count("asked") == 2)
        h.go(item)
        w.does_both(item, "a request that was stopped", n=2)
    piece("a request that was stopped", the_request_stopped)

    def named():
        item = t["who combines"]
        has_it = w.full()
        w.does(f"told all\nsay at-it\nwaitfor go\n{COMBINES}\nsay did-step")
        w.asks(item, "other")
        check(h.task(item)["workflow"]["combines"]["name"] == "Quick", "while both wait, the page names who wrote the work", str(h.task(item)["workflow"]["combines"]))
        h.go(has_it)
        v = h.wait(item, lambda v: "at-it" in says(v), 60)
        check(v["workflow"]["combines"]["name"] == "Careful reviewer", "the page names the agent that took it over as the one that combines", str(v["workflow"]["combines"]))
        h.go(item)
        w.does_both(item, "who combines")
        w.room(8)
    piece("who combines", named)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/combining.rs crates/workroom/src/engine/turn/keep_work.rs crates/workroom/src/engine/agent_stop.rs crates/workroom/src/engine/rest.rs
# seconds: 60
def told_on_the_way_goes_on(base, others):
    """A turn that combined the two versions and is cut goes on, finds nothing left to do, and ends as done; its item goes on
    after it. So it is in the task's copy of another project, which Finish takes then."""
    w = OnTheWay(base, others, "go")
    h = w.h

    def cut(what, does, again):
        def one():
            t = w.left_open()
            n, head = len(h.task(t)["turns"]), w.head(t)
            w.does(f"told all\n{COMBINES}\nsay combined\n{does}\nsay did-step")
            h.move(t, "write")
            h.wait(t, lambda v: "combined" in says(v))
            again(t)
            h.wait(t, lambda v: len(v["turns"]) == n + 2 and says(v).count("combined") == 2, 60)
            if does == "waitfor go":
                check(w.open(t) == ["a.txt", "c.txt"] and w.head(t) == head and {name: (w.copy(t) / name).read_text() for name in BOTH} == BOTH,
                      f"{what}: what the cut part made is in the task's copy, and not concluded by its end", str(w.open(t)))
                h.go(t)
            v = h.wait(t, lambda v: rested(v) and v["task"]["state"] != "working" and len(v["turns"]) == n + 2 and not v["task"]["line"], 60)
            check(v["task"]["step"] == "rest" and w.states(t)[-2:] == [2, 2], f"{what}: the turn that goes on ends as done, and the item goes on", json.dumps([v["task"]["step"], v["turns"][-1]["outcome"], w.states(t)]))
            w.concluded(t, BOTH, f"{what}: with the two made one")
        piece(what, one)

    def restarted(*how):
        def do(t):
            h.kill(*how); h.start()
        return do
    cut("Workroom is killed", "waitfor go", restarted())
    cut("Workroom is stopped", "waitfor go", restarted(signal.SIGTERM))

    def paused(t):
        w.pause(agent="quick")
        w.held(t)
        w.again(agent="quick")
    cut("its agent is paused", "waitfor go", paused)

    def limited(t):
        h.wait(t, lambda v: v["task"].get("resumes_at"))
        w.later(3600)
    cut("its account's limit cuts it", "limit 30", limited)

    def other_project(what, project, asked):
        def one():
            t, copy = w.in_two_projects(project)
            does = [f"writenow ../more/{project}/b.txt both b", "say combined", "waitfor go"]
            if asked:
                w.rerun(t, "\n".join(f"oncombine {x}" for x in does))
            n = len(h.task(t)["turns"])
            if asked:
                w.update(t, lambda v: "combined" in says(v))
            else:
                w.run_again(t, "\n".join(does), lambda v: "combined" in says(v))
            h.kill(); h.start()
            h.wait(t, lambda v: len(v["turns"]) == n + 2 and says(v).count("combined") == 2, 60)
            check(w.open(t, copy) == ["b.txt"] and (copy / "b.txt").read_text() == "both b\n", f"{what}: the cut part made one of both there, which is not concluded yet", str(w.open(t, copy)))
            h.go(t)
            v = h.wait(t, lambda v: rested(v) and not v["task"]["line"])
            check(len(v["turns"]) == n + 2 and v["turns"][-1]["state"] == "done" and w.open(t, copy) is None and git(copy, "show", "HEAD:b.txt") == "both b\n",
                  f"{what}: the turn that goes on ends as done, with the two made one", json.dumps([v["turns"][-1], notes(v)[-4:]])[:1500])
            h.ok("POST", f"/api/tasks/{t}/update")
            v = h.wait(t, rested)
            check(len(v["turns"]) == n + 2 and w.open(t, copy) is None, f"{what}: an Update after it has nothing left to ask", json.dumps(notes(v)[-3:]))
            status, said = h.goes_in(t)
            check(status == 200 and git(w.base / f"repo-{w.name}-{project}", "show", "HEAD:b.txt") == "both b\n", f"{what}: and Finish brings it in there", json.dumps([status, said])[:900])
        piece(what, one)
    other_project("in another project, Update's own request", "login", True)
    other_project("in another project, a step's turn", "account", False)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/combining.rs crates/workroom/src/engine/turn/keep_work.rs crates/workroom/src/engine/versions.rs crates/workroom/src/engine/workflows.rs crates/workroom/src/engine/actions/agents.rs
# seconds: 70
def told_on_the_way_ends(base, others):
    """A message, a person's or another agent's, settles the files it changed, may leave the others open and is done, and its
    step does not go on without them. A step's turn settles all that it was shown. And a note with a move to the step the
    item is in is not lost in silence."""
    w = OnTheWay(base, others, "oe")
    h = w.h
    STAYS = "The workflow stopped and waits for you: two versions of files in this task are not combined yet"

    def message():
        t = w.left_open()
        h.prompt(t, "told all\nsay an answer")
        v = h.wait(t, lambda v: "an answer" in says(v) and rested(v))
        told, last = w.told(t)[-1], v["turns"][-1]
        check(last["state"] == "done" and w.open(t) == ["a.txt", "c.txt"], "a message that leaves them alone ends as done, and they stay open", json.dumps(last)[:900])
        check(SHORT in told and MARKED not in told and f"{AT}, read-only" in told and last["prompt"] == "told all\nsay an answer" and "| [The person's message] |  | told all | say an answer" in told,
              "its agent is told in few words, and the conversation shows the message as written", json.dumps([told, last["prompt"]])[:1500])
        kept = [x for x in notes(v) if x.startswith(OPEN[:1].upper() + OPEN[1:] + "a.txt, c.txt. ")]
        check(len(kept) == 1 and "is kept in the task's copy, and is saved once they are" in kept[0], "a note names the files, and says what becomes of what it changed", str(notes(v)[-4:]))

        h.prompt(t, "writenow a.txt both a\nwritenow own.txt more\nsay one of them")
        v = h.wait(t, lambda v: "one of them" in says(v) and rested(v))
        check(v["turns"][-1]["state"] == "done" and w.open(t) == ["c.txt"] and any(OPEN[1:] + "c.txt. " in x for x in notes(v)),
              "one that changes a file and keeps both sides settles that one alone", json.dumps([w.open(t), notes(v)[-4:]])[:900])
        h.prompt(t, "writenow c.txt both c\nsay and the other")
        h.wait(t, lambda v: "and the other" in says(v) and rested(v))
        w.concluded(t, {**BOTH, "own.txt": "more\n"}, "and the last ends the combining, with all that was kept")
    piece("a person's message", message)

    def agents_message():
        t = w.left_open()
        n = len(h.task(t)["turns"])
        h.new_task(h.task(t)["task"]["project_id"], f'wr send_message {{"to": {t}, "text": "told all", "needs_reply": true}}', title="Writes", start=True)
        v = h.wait(t, lambda v: len(v["turns"]) > n and rested(v))
        told, last = w.told(t)[-1], v["turns"][-1]
        check(last["state"] == "done" and w.states(t)[-1] == 3 and SHORT in told and MARKED not in told and w.open(t) == ["a.txt", "c.txt"],
              "another agent's message is told in few words too, and may leave them", json.dumps([last, told])[:2000])
        check("[What started this turn] |  | Started by message " in told and "[The person's message]" not in told and "your message" not in " ".join(notes(v)),
              "and nothing calls it the person's", json.dumps([told, notes(v)[-4:]])[:2000])
    piece("another agent's message", agents_message)

    def step_waits():
        w.on = "tested"
        w.flow("tested", step_yaml("write", "Write", "active", agent="quick", prompt="prompts/write.md", on=WORKS, outcomes={"done": "rest", "fixed": "test"}),
               step_yaml("test", "Test", "active", on={"enter": ["run_check"]}, outcomes={"ok": "rest", "failed": "rest"}),
               step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}))
        t = w.left_open()
        w.on = "ways"
        h.ok("POST", f"/api/projects/{h.task(t)['task']['project_id']}/check-command", {"command": 'test "$(cat own.txt)" = more', "when": "asked"})
        w.run_again(t, "say nothing-yet")
        ran = lambda: [e["detail"]["state"] for e in h.entries("check.run", task=t)]
        head = w.head(t)
        h.prompt(t, "writenow own.txt more\nsay heading\noutcome fixed")
        v = h.wait(t, lambda v: "heading" in says(v) and rested(v))
        check(v["turns"][-1]["state"] == "done" and v["task"]["step"] == "write" and ran() == [] and w.head(t) == head and v["workflow"]["needs_person"],
              "a message that leaves files open is done, but its step does not go on, and nothing tests the old commit", json.dumps([v["turns"][-1], v["task"]["step"], ran()])[:900])
        why = [x for x in notes(v) if x.startswith(STAYS)]
        check(len(why) == 1 and "press Update, or write a message that asks for it" in why[0], "it says why, and what helps", str(notes(v)[-4:]))
        check("what this turn changed is not saved with the task's work yet." in why[0] and "commit" not in why[0], "in words for a person who does not use git", why[0])
        h.prompt(t, f"{COMBINES}\nsay made-one")
        v = h.wait(t, lambda v: "made-one" in says(v) and rested(v))
        check(v["task"]["step"] == "write" and ran() == [] and w.open(t) is None, "the outcome given then is not kept for later", json.dumps([v["task"]["step"], ran()]))
        h.prompt(t, "say on-it-goes\noutcome fixed")
        h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest")
        check(ran() == ["passed"] and git(w.copy(t), "show", "HEAD:own.txt") == "more\n", "once they are one, the step goes on, with all that was changed", str(ran()))
    piece("the step of a message that leaves files open", step_waits)

    def comment():
        t = w.left_open()
        h.move(t, "talks")
        w.does("told all")
        n = len(h.task(t)["turns"])
        h.prompt(t, "say hey")
        v = h.wait(t, lambda v: len(v["turns"]) > n and rested(v))
        last = v["turns"][-1]
        check(last["by"].startswith("workflow:") and last["state"] == "failed" and OPEN + "a.txt, c.txt." in last["outcome"] and MARKED in w.told(t)[-1],
              "a message that starts a step by its list is that step's turn: it is not done while they are open", json.dumps([last, w.told(t)[-1:]])[:1500])
    piece("a message that starts a step", comment)

    def left_alone():
        t = w.left_open()
        v = w.run_again(t,"told all\nwritenow a.txt both a")
        check(v["turns"][-1]["state"] == "failed" and OPEN + "c.txt. Press Finish or Update" in v["turns"][-1]["outcome"] and w.open(t) == ["c.txt"] and v["task"]["step"] == "write",
              "a step's turn that leaves the marks in one fails and names it, and its step does not go on", json.dumps([v["turns"][-1]["outcome"], w.open(t)]))
        t = w.left_open()
        w.rerun(t, WHOLE)
        h.prompt(t, "say an answer")
        h.wait(t, lambda v: "an answer" in says(v) and rested(v))
        check(w.open(t) == ["a.txt", "c.txt"], "files with no marks stay open where a message's turn leaves them alone", str(w.open(t)))
        paths = shown("a.txt")[:2]
        v = w.run_again(t,"told all\nsay looked\n" + "\n".join(f"cat {path}" for path in paths))
        w.concluded(t, FILES, "a step's turn that was shown both versions of them and leaves them as they are, as right, settles them")
        said = says(v)
        check(all(path in w.told(t)[-1] for path in paths) and [x for x in said if x.startswith("cat ") and not x.endswith("OUTCOME: done")][-2:] == [f"cat {path}: {text}" for path, text in zip(paths, ("task", "project"))],
              "its agent is told where each version of them is, and reads it there", json.dumps([w.told(t)[-1], said[-5:]])[:2000])
        check("where it does, leave it" in w.told(t)[-1] and "go on in this same turn with what started it" in w.told(t)[-1] and "| [What started this turn] |  | told all |" in w.told(t)[-1],
              "it is told that it may, that its step's work comes after, and nothing calls that the person's message", w.told(t)[-1][-900:])
    piece("a step's turn that leaves a file alone", left_alone)

    def other_project():
        t, copy = w.in_two_projects()
        name = "../more/login/b.txt"
        h.prompt(t, "told all\nsay an answer")
        v = h.wait(t, lambda v: "an answer" in says(v) and rested(v))
        check(v["turns"][-1]["state"] == "done" and f"not combined yet: {name}. " in w.told(t)[-1] and any(OPEN[1:] + name in x for x in notes(v)) and w.open(t, copy) == ["b.txt"],
              "a message is told of a file in the task's copy of another project, and may leave it", json.dumps([w.told(t)[-1], notes(v)[-3:]])[:1500])
        v = w.run_again(t, "told all")
        check(v["turns"][-1]["state"] == "failed" and OPEN + name in v["turns"][-1]["outcome"] and name in w.told(t)[-1].split("told all")[0] and w.open(t, copy) == ["b.txt"],
              "a step's turn that leaves it alone fails and names it", json.dumps([w.told(t)[-1], v["turns"][-1]["outcome"]])[:1500])
        w.rerun(t, f"writenow {name} whole b")
        h.prompt(t, "say left again")
        v = h.wait(t, lambda v: "left again" in says(v) and rested(v))
        check(v["turns"][-1]["state"] == "done" and w.open(t, copy) == ["b.txt"], "nor does a message's turn settle it there by leaving it alone with no marks left", json.dumps(notes(v)[-4:])[:900])
        v = w.run_again(t, f"writenow {name} both b")
        check(v["turns"][-1]["state"] == "done" and w.open(t, copy) is None and git(copy, "show", "HEAD:b.txt") == "both b\n",
              "and one that makes one of both ends it there", json.dumps(v["turns"][-1])[:900])
    piece("a copy of another project", other_project)

    def same_step():
        t = w.behind()
        before = w.head(t), len(h.task(t)["turns"]), len(h.entries(task=t))
        status, said = h.call("POST", f"/api/tasks/{t}/move", {"step": "rest", "message": NOTE})
        check(status == 409 and '"again": true runs the step again, with your note' in said["error"] and "a message to the task reaches its agent" in said["error"],
              "a move to the step the item is in, with a note, is refused and says both ways on", json.dumps([status, said]))
        check((w.head(t), len(h.task(t)["turns"]), len(h.entries(task=t))) == before, "and changes nothing")
        status, said = h.call("POST", f"/api/tasks/{t}/move", {"step": "rest"})
        check(status == 200 and said["same"] is True, "without a note it is answered as before", json.dumps([status, said]))
    piece("a note to the step the item is in", same_step)
    h.kill(signal.SIGTERM)
