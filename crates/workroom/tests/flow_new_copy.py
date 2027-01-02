"""The flow check's parts about "Go on in a new copy", the press where a task's folder can't be read or is gone, each in a
Workroom of its own: `flow.py WORKROOM --only new_copy` runs the first alone. They share the classes of
flow_copy_unread.py and flow_said_not_lost.py, and what is in flowlib.py."""
import json, pathlib, shutil, signal, sqlite3, threading, time
from flow_agent_pause import notes, WORKS
from flow_copy_unread import ATTACHED, LOOKS, of_git, sentence, Unread
from flow_cut_off import stop_at
from flow_left_behind import DEEP
from flow_said_not_lost import FILE, ONE, piece, Told
from flow_unreadable_copy import broken, by_hand, gone, lies_in
from flowlib import at_gate, check, GATE, git, idle, new_repo, open_gate, record_of, rested, says, step_yaml, until

ANEW = "was made again from the task's last saved work: files that were not saved are not in it."


def missing(copy):
    shutil.rmtree(copy)


def all_of(repo):
    """The branches of a repository."""
    return git(repo, "for-each-ref", "--format=%(refname)", "refs/heads").split()


def says_why(how, copy, whose="folder"):
    """The sentence, where the press helps."""
    if how is missing:
        return (f"This task's {whose} is not there any more: {copy}. \"Go on in a new copy\", in this task's conversation on Workroom's page, "
                "makes it again, and the task goes on from its last saved work")
    return sentence(how, copy, None).replace("This task's folder", f"This task's {whose}")


class Press:
    """What the parts ask of a task, in either class."""
    def press(self, t):
        status, said = self.h.call("POST", f"/api/tasks/{t}/prompt", {"new_copy": True})
        return status, said.get("error", "")

    def rows(self, sql, *values):
        with sqlite3.connect(f"file:{pathlib.Path(self.h.home) / 'workroom.db'}?mode=ro", uri=True) as db:
            return db.execute(sql, values).fetchall()

    def aside(self, t):
        return [e["data"]["set_aside"] for e in self.h.task(t)["events"] if e["kind"] == "note" and e["data"].get("set_aside")]

    def anew(self, t):
        """The lines that say a task goes on in a new copy."""
        return [n for n in notes(self.h.task(t)) if n.startswith("The task goes on in a new copy")]

    def is_new(self, t, how, copy, lay, what):
        """The folder can be read and has the saved work; the old one is whole where the conversation names it, and the task was
        never closed: nobody hears that it was."""
        v, named = self.h.task(t), self.aside(t)
        said = self.anew(t)
        on = git(copy, "rev-parse", "--abbrev-ref", "HEAD").strip()
        check(on == v["task"]["branch"] and len(said) == 1, f"{what}: the folder is there again, on its branch, and it is said once", json.dumps([on, notes(v)[-4:]]))
        if how is missing:
            check(not named and "before" not in said[0], f"{what}: no old folder is named, as there is none", said[0])
        else:
            check(len(named) == 1 and named[0] in said[0] and lies_in(pathlib.Path(named[0])) == lay, f"{what}: the old folder is whole where the conversation says", json.dumps([named, said]))
        bell = [n for n in self.h.ok("GET", "/api/notices")["notices"] if n["task_id"] == t]
        seen = json.dumps([v["events"], bell, self.h.entries(task=t)]).lower()
        check("discarded" not in seen and "task.discard" not in seen, f"{what}: nothing says that the task was discarded", seen[-900:])


class Plain(Press, Unread):
    pass


class Steps(Press, Told):
    def saved(self, title, **more):
        """An item of the workflow `makes` at rest, whose agent saved a file: its number, its folder and its project's."""
        t = self.h.new_task(more.pop("project", self.p), "Work.", title=title, workflow="makes", mode="accept-edits", **more)
        self.h.move(t, "first")
        v = self.h.wait(t, lambda v: rested(v) and v["task"]["step"] == "in" and len(v["turns"]) == 1)
        return t, pathlib.Path(v["task"]["worktree"]), self.base / f"repo-{self.name}-a"

    def asks(self, t):
        return self.h.wait(t, lambda v: rested(v) and v["workflow"]["needs_person"])


def makes(w, saves="writenow saved.txt earlier"):
    """A workflow whose steps write, read and try, and say what they were told."""
    w.says_at("saves", f"{saves}\noutcome done")
    w.says_at("told", "told all\noutcome done")
    step = lambda id, prompt="told", **more: step_yaml(id, id.title(), "active", agent="quick", prompt=f"prompts/{prompt}.md", on=WORKS, outcomes={"done": "in"}, **more)
    w.flow("makes", step_yaml("in", "In", "backlog"), step("first", "saves"), step("writes"), step("reads", access="read"), step("tries", access="try"),
           step("shows", access="read", show="[diff]"),
           step_yaml("runs", "Runs", "active", on={"enter": ['run_command: { run: ["echo", "tested"], timeout: 60 }']}, outcomes={"passed": "in"}))


# fits: crates/workroom/src/engine/tasks.rs crates/workroom/src/engine/parts_worktrees.rs crates/workroom/src/engine/copy_unread.rs crates/workroom/src/engine/new_copy.rs
# seconds: 30
def new_copy_forgotten(base, others):
    """A folder that is gone and that git has forgotten too: a step says so, and never begins a second copy from the newest
    files, without the task's earlier work. The press makes the folder again with that work."""
    w = Steps(base, others, "nf")
    h = w.h
    makes(w)

    def step(to):
        t, copy, repo = w.saved(f"Forgotten {to}")
        branches, before = all_of(repo), h.task(t)["task"]["branch"]
        missing(copy); git(repo, "worktree", "prune")
        h.move(t, to)
        v = w.asks(t)
        check(says_why(missing, copy) in v["workflow"]["why"] and len(v["turns"]) == 1 and not copy.exists() and not of_git(v),
              f"{to}: it does not start, and says that the folder is gone", json.dumps([v["workflow"]["why"], len(v["turns"])]))
        sessions = w.rows("SELECT COUNT(*) FROM sessions WHERE task_id = ?", t)[0][0]
        check(v["task"]["branch"] == before and all_of(repo) == branches and sessions == 1,
              f"{to}: the branch is the same, none is left over, and there is one session", json.dumps([v["task"]["branch"], branches, all_of(repo), sessions]))
        status, why = w.press(t)
        ran = lambda v: v["turns"][1:] and v["task"]["step"] == "in" if to != "runs" else any(e["data"].get("result") == "ok" for e in v["events"] if e["kind"] == "workflow" and e["data"]["action"] == "run_command")
        v = h.wait(t, lambda v: rested(v) and ran(v))
        check(status == 200 and (copy / "saved.txt").read_text() == "earlier\n" and v["task"]["branch"] == before, f"{to}: after the press the file saved before is there, and the step has run", why)

    for to in ("writes", "reads", "tries", "runs"):
        piece(f"a forgotten folder, {to}", lambda: step(to))

    def projects():
        login = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-nf-login")), "name": "login"})["id"]
        h.ok("POST", f"/api/projects/{w.p}/together", {"projects": [login]})
        w.says_at("saves", "writenow saved.txt earlier\nwritenow ../more/login/other.txt theirs\noutcome done")
        (base / f"repo-{w.name}-a" / ".git" / "info" / "exclude").write_text(".env\n")
        for how in (missing, broken):
            name = f"the second project's folder, {how.__name__}"
            t, own, _ = w.saved(f"In login {how.__name__}", also=[login])
            (id, copy, branch), = w.rows("SELECT id, worktree, branch FROM tasks WHERE part_of = ?", t)
            copy, repo = pathlib.Path(copy), base / "repo-nf-login"
            branches = all_of(repo)
            by_hand(own); lay = lies_in(own)
            by_hand(copy); theirs = lies_in(copy)
            how(copy); git(repo, "worktree", "prune")
            h.move(t, "writes")
            v = w.asks(t)
            row = w.rows("SELECT branch FROM tasks WHERE id = ?", id)
            check(says_why(how, copy, "copy of login") in v["workflow"]["why"] and len(v["turns"]) == 1 and row == [(branch,)] and all_of(repo) == branches,
                  f"{name}: the sentence names that project, and no branch is left over", json.dumps([v["workflow"]["why"], row, branches, all_of(repo)]))
            status, why = w.press(t)
            h.wait(t, lambda v: rested(v) and v["task"]["step"] == "in" and len(v["turns"]) == 2)
            check(status == 200 and (copy / "other.txt").read_text() == "theirs\n" and lies_in(own).items() >= lay.items() and "a new copy of login," in w.anew(t)[0],
                  f"{name}: after the press its file is there again, and the healthy folder has all it had, ignored and not committed", json.dumps([why, w.anew(t)]))
            old = w.aside(t)
            check([lies_in(pathlib.Path(x)) for x in old] == ([] if how is missing else [theirs]) and all(x in w.anew(t)[0] for x in old), f"{name}: only that one is set aside, where there was one", json.dumps(old))
    piece("two projects", projects)
    h.kill(signal.SIGTERM)


def told(v):
    return [x for x in says(v) if x.startswith("told: ")]


# fits: crates/workroom/src/engine/new_copy.rs crates/workroom/src/engine/copy_unread.rs crates/workroom/src/engine/turn/begin.rs
# seconds: 30
def new_copy(base, others):
    """One press makes the folder again from the last saved work, and what waited goes by itself, once and in order. The old
    folder is whole where the conversation names it. The first turn is told what is not in the new one, the next is not."""
    w = Plain(base, others, "nc")
    h = w.h

    def messages(how):
        name = f"messages, {how.__name__}"
        t, copy = w.task()
        saved = next(copy.glob("w*.txt")).name
        by_hand(copy); lay = lies_in(copy)
        how(copy)
        h.prompt(t, "told all\nsay m-one\nholds words of the file", **ATTACHED)
        h.prompt(t, "told all\nsay m-two")
        v = h.task(t)
        check(any(n == says_why(how, copy) + "." for n in notes(v)) and "Go on in a new copy" in v["task"]["waits"]["why"], f"{name}: the conversation names the press, and so does why it waits", json.dumps([notes(v)[-2:], v["task"]["waits"]]))
        status, why = w.press(t)
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
        heard = says(v)
        check(status == 200 and [x for x in heard if x.startswith("m-")] == ["m-one", "m-two"] and "the message holds words of the file: yes" in heard,
              f"{name}: each goes by itself, once and in order, in a turn of its own, with its file", json.dumps([why, heard])[:1500])
        one, two = told(v)
        at = "The folder from before is gone." if how is missing else f"The folder from before is at {w.aside(t)[0]}, outside your sandbox"
        check(one.count(ANEW) == 1 and at in one and ANEW not in two, f"{name}: the first turn is told what is not in it and where the old folder is, the second is not", json.dumps([one, two])[:1500])
        check((copy / saved).read_text() == "work\n" and not (copy / ".env").exists(), f"{name}: the folder has the last saved work")
        w.is_new(t, how, copy, lay, name)

    for how in (gone, broken, missing):
        piece(f"messages, {how.__name__}", lambda: messages(how))
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/new_copy.rs crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/not_kept.rs crates/workroom/src/engine/rest.rs crates/workroom/src/engine/discard_keeps.rs crates/workroom/src/engine/archive.rs
# seconds: 30
def new_copy_cut(base, others):
    """After the press a cut turn goes on once, before a message beside it, and is not told that what it had written was kept.
    With nothing waiting no turn starts."""
    w = Plain(base, others, "nk")
    h = w.h
    hold = base / "nk-hold"
    h.env["WORKROOM_TEST_WAITED_TURN_HOLD"] = str(hold)
    looked = base / "nk-looked"
    h.env["WORKROOM_TEST_CUT_LOOKED_HOLD"] = str(looked)

    def cut(how, on_its_way=False, between=False):
        name = f"a cut turn{' on its way' if on_its_way else ' looked at already' if between else ''}, {how.__name__}"
        t, copy = w.task()
        h.prompt(t, "told all\nsay begun\nwaitfor go\nsay cut-ran")
        h.wait(t, lambda v: "begun" in says(v))
        h.kill(signal.SIGTERM)
        how(copy)
        h.start()
        h.prompt(t, "say beside")
        h.wait(t, lambda v: any("once git can read the task's folder" in n for n in notes(v)))
        if on_its_way:
            # A look has read what the turn is to be told, and the press comes before it starts.
            hold.write_text("")
            until(lambda: hold.read_text() == "waits", "a look to take the turn up")
        if between:
            # A look has refused the turn, and the press comes before the same look sends the messages that wait.
            looked.write_text("")
            until(lambda: looked.read_text() == "waits", "a look to have passed the turn")
        status, why = w.press(t)
        hold.unlink(missing_ok=True); looked.unlink(missing_ok=True)
        h.wait(t, lambda v: len(v["turns"]) == 3 and says(v).count("begun") == 2)
        h.go(t)
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 4)
        check(status == 200 and [x for x in says(v) if x in ("cut-ran", "beside")] == ["cut-ran", "beside"], f"{name}: it goes on once, before the message beside it", json.dumps([why, says(v)])[:1500])
        again = told(v)[-1]
        check(again.count(ANEW) == 1 and "you had written so far was kept" not in again and "Go on from where you were" in again, f"{name}: it is told what is not there, and not that its work was kept", again[:1500])

    for how in (gone, broken, missing):
        piece(f"a cut turn, {how.__name__}", lambda: cut(how))
    piece("a cut turn on its way", lambda: cut(gone, on_its_way=True))
    piece("a cut turn that a look has passed", lambda: cut(gone, between=True))

    def nothing():
        t, copy = w.task()
        gone(copy)
        status, said = h.call("POST", f"/api/tasks/{t}/check")
        h.ok("POST", f"/api/tasks/{t}/archive", {})
        status, why = w.press(t)
        time.sleep(LOOKS)
        v = h.task(t)
        check(status == 200 and len(v["turns"]) == 1 and not v["task"]["waits"] and not v["task"]["archived_ts"], "nothing waits: the folder is there, no turn starts, and the task waits for nothing", json.dumps([why, v["task"]["waits"]]))
        check(w.press(t)[0] == 200 and len(w.anew(t)) == 1, "a press where every folder is well changes nothing")
        check(h.call("POST", f"/api/tasks/{t}/prompt", {"new_copy": True, "text": "say no"})[0] == 400 and h.call("POST", f"/api/tasks/{t}/prompt", {"new_copy": "yes"})[0] == 400, "the press takes nothing beside it")
        h.prompt(t, "/compact")
        h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        h.prompt(t, "told all")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
        check(ANEW in told(v)[-1] and not any(ANEW in x for x in says(v)[:-1] if x != told(v)[-1]), "after a command of the agent's own, the next turn is told", json.dumps(says(v))[:1500])
        old = w.aside(t)[0]
        check(w.discard(t)[0] == 200, "it is discarded later")
        h.prompt(t, "told all")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 4)
        back = [n for n in notes(v) if n.startswith("Reopened.")]
        check(len(back) == 1 and old not in back[0] and old not in told(v)[-1] and ANEW not in told(v)[-1], "taken up again, neither the person nor the agent hears of the folder that the press set aside", json.dumps([back, told(v)[-1]])[:1500])
    piece("nothing waits", nothing)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/new_copy.rs crates/workroom/src/engine/copy_unread.rs crates/workroom/src/engine/actions/agents.rs crates/workroom/src/engine/actions/mod.rs crates/workroom/src/engine/workflows.rs
# seconds: 35
def new_copy_steps(base, others):
    """A step that was refused as its folder can't be read runs again with the press: with its instructions and the words
    given with the move, once. A message beside it goes after it, in a turn of its own."""
    w = Steps(base, others, "ns")
    h = w.h
    makes(w)

    def step(how, to):
        name = f"{to}, {how.__name__}"
        t, copy, _ = w.saved(f"Step {name}")
        by_hand(copy); lay = lies_in(copy)
        how(copy)
        h.move(t, to, message=ONE)
        v = w.asks(t)
        said = [n for n in notes(v) if says_why(how, copy) in n]
        check(len(v["turns"]) == 1 and says_why(how, copy) in v["workflow"]["why"] and len(said) == 1 and not of_git(v), f"{name}: it does not start, and the sentence is said once", json.dumps([v["workflow"]["why"], notes(v)[-3:]])[:1500])
        h.prompt(t, "told all", attachments=[{"name": "list.txt", "text": FILE}])
        status, why = w.press(t)
        v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "in" and len(v["turns"]) == 3)
        heard = [x for x in says(v) if x.startswith("told: ") and not x.endswith("OUTCOME: done")]
        check(status == 200 and [x.count(ONE) for x in heard] == [1, 0] and [x.count(ANEW) for x in heard] == [1, 0], f"{name}: it runs again with the words of the move, and the message goes after it", json.dumps([why, heard])[:1800])
        check([x.count(FILE) for x in heard] == [0, 1] and len(w.rows("SELECT 1 FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ? AND t.by LIKE 'workflow:%'", t)) == 2,
              f"{name}: the message has its file, and is a turn of the person's", json.dumps(heard)[:1800])
        w.is_new(t, how, copy, lay, name)

    for how, to in ((gone, "writes"), (broken, "shows"), (missing, "writes"), (gone, "reads")):
        piece(f"{to}, {how.__name__}", lambda: step(how, to))

    def asked():
        """A step that waits for the person, and was not refused, keeps waiting."""
        t = w.item("It waits", "next")
        h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest" and len(v["turns"]) == 1)
        h.move(t, "asks")
        v = h.wait(t, lambda v: rested(v) and v["workflow"]["waiting"])
        before = v["workflow"]["waiting"]
        gone(pathlib.Path(v["task"]["worktree"]))
        status, why = w.press(t)
        time.sleep(LOOKS)
        v = h.task(t)
        check(status == 200 and w.anew(t) and v["workflow"]["waiting"] == before and len(v["turns"]) == 1, "an item that waits for the person waits on", json.dumps([why, v["workflow"]])[:900])
    piece("an item that waits for the person", asked)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/new_copy.rs crates/workroom/src/engine/copy_unread.rs crates/workroom/src/engine/tasks.rs
# seconds: 35
def new_copy_refused(base, others):
    """What keeps the press from moving anything: a project that is away, something at work, a branch that is gone or is
    checked out elsewhere. And what may come between: two presses, a copy that can't be made, a first turn never begun."""
    w = Plain(base, others, "nr")
    h = w.h
    stands = lambda t, copy, lay: not w.aside(t) and not w.anew(t) and lies_in(copy) == lay

    def broke(how=gone, **more):
        t, copy = w.task(**more)
        by_hand(copy); lay = lies_in(copy)
        how(copy)
        return t, copy, lay

    def refused(t, copy, lay, has, what):
        status, why = w.press(t)
        check(status == 409 and has in why and "fatal" not in why and stands(t, copy, lay), f"{what}: the press is refused and says why, and nothing is moved", json.dumps([status, why]))

    def away():
        t, copy, lay = broke()
        moved = w.repo.with_name("nr-away"); w.repo.rename(moved)
        try:
            h.prompt(t, "say later")
            refused(t, copy, lay, f"The project's folder can't be read. It was at {w.repo}. Put it back, then try again", "the project is away")
            check(not any("Go on in a new copy" in n for n in notes(h.task(t))), "the project is away: nothing names the press")
        finally:
            moved.rename(w.repo)
        h.wait(t, lambda v: "Go on in a new copy" in notes(v)[-1])
        check(w.press(t)[0] == 200 and h.wait(t, lambda v: "later" in says(v)), "the project is back and the folder is broken still: then the press is named, and helps")
    piece("the project is away", away)

    def at_work():
        t, copy = w.task()
        h.prompt(t, "say begun\nwaitfor go")
        h.wait(t, lambda v: "begun" in says(v))
        by_hand(copy); lay = lies_in(copy); gone(copy)
        refused(t, copy, lay, "a turn is running", "a turn runs")
        h.go(t); h.wait(t, lambda v: v["task"]["state"] != "working")
        h.ok("POST", f"/api/projects/{w.p}/check-command", {"command": GATE})
        t, copy = w.task()
        at_gate(h)
        by_hand(copy); lay = lies_in(copy); gone(copy)
        refused(t, copy, lay, "a check of this task is running", "a check runs")
        open_gate(h)
        h.ok("POST", f"/api/projects/{w.p}/check-command", {"command": ""})
        t, copy = w.task()
        w.discard(t)
        status, why = w.press(t)
        check(status == 409 and "finished or discarded" in why and w.state(t) == "discarded" and not copy.exists(), "a discarded task stays so", why)
    piece("something is at work", at_work)

    def branches():
        t, copy, lay = broke()
        branch = h.task(t)["task"]["branch"]
        ref = git(w.repo, "rev-parse", branch).strip()
        git(w.repo, "update-ref", "-d", f"refs/heads/{branch}")
        refused(t, copy, lay, f"The branch {branch}, which holds this task's saved work, is not in the project any more", "the branch is gone")
        git(w.repo, "update-ref", f"refs/heads/{branch}", ref)
        shutil.rmtree(copy); git(w.repo, "worktree", "prune")
        other = base / "nr-elsewhere"
        git(w.repo, "worktree", "add", "-q", str(other), branch)
        refused(t, copy, {}, f"The branch {branch} is checked out in {other}", "the branch is checked out elsewhere")
        git(w.repo, "worktree", "remove", "--force", str(other))
        check(w.press(t)[0] == 200 and next(copy.glob("w*.txt")).read_text() == "work\n", "once it is free, the press makes the folder")
    piece("the branch", branches)

    def fails():
        """Git can't make the copy, after the old folder was moved: a file of its store that the branch needs is not there."""
        t, copy, lay = broke()
        tree = git(w.repo, "rev-parse", h.task(t)["task"]["branch"] + "^{tree}").strip()
        needs = w.repo / ".git" / "objects" / tree[:2] / tree[2:]
        aside = base / "nr-object"; shutil.move(needs, aside)
        h.prompt(t, "say at-last")
        status, why = w.press(t)
        old = w.aside(t)
        check(status == 409 and len(old) == 1 and old[0] in why and "fatal" not in why and "press \"Go on in a new copy\" again" in why and lies_in(pathlib.Path(old[0])) == lay and not w.anew(t),
              "a copy that can't be made: it is said in plain words, with where the old folder is", json.dumps([status, why, old]))
        shutil.move(aside, needs)
        h.kill(signal.SIGTERM); h.start()
        status, why = w.press(t)
        v = h.wait(t, lambda v: idle(v) and "at-last" in says(v))
        check(status == 200 and w.aside(t) == old and old[0] in w.anew(t)[0] and len(v["turns"]) == 2, "the next press goes on from there, also after a restart, and names the same folder", json.dumps([why, w.anew(t)]))
    piece("a copy that can't be made", fails)

    def twice():
        t, copy, lay = broke()
        h.prompt(t, "say once-only")
        got = []
        both = [threading.Thread(target=lambda: got.append(w.press(t))) for _ in range(2)]
        [x.start() for x in both]; [x.join() for x in both]
        h.wait(t, lambda v: idle(v) and "once-only" in says(v))
        time.sleep(LOOKS)
        v = h.task(t)
        check(200 in [s for s, _ in got] and len(v["turns"]) == 2 and says(v).count("once-only") == 1, "two presses at once: one turn", json.dumps(got))
        w.is_new(t, gone, copy, lay, "two presses at once")
    piece("two presses at once", twice)

    def first():
        """A folder too deep to copy keeps the first turn from starting; then the person takes it out of the project."""
        repo = new_repo(base / "repo-nr-new")
        deep = repo.joinpath(*(["d"] * 110)); deep.mkdir(parents=True); (deep / "f.txt").write_text("x\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a very deep folder")
        p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        tried = []
        for how in (gone, broken, missing):
            t = h.new_task(p, "told all\nsay first-ran", title=f"Never began {how.__name__}")
            assert h.call("POST", f"/api/tasks/{t}/start")[0] != 200
            tried.append((t, how, pathlib.Path(h.task(t)["task"]["worktree"])))
        git(repo, "rm", "-rq", "d"); git(repo, "commit", "-q", "-m", "no deep folder")
        for t, how, copy in tried:
            how(copy)
            status, said = h.call("POST", f"/api/tasks/{t}/start")
            v = h.task(t)
            check(status == 409 and said["error"] == says_why(how, copy) and not v["turns"] and v["task"]["state"] == "new" and not of_git(v),
                  f"a first turn that never began, {how.__name__}: Start says the sentence, without git's words", json.dumps([status, said]))
            status, why = w.press(t)
            v = h.wait(t, lambda v: idle(v) and "first-ran" in says(v))
            check(status == 200 and len(v["turns"]) == 1 and sum(ANEW in x for x in says(v)) == 1, f"a first turn that never began, {how.__name__}: it goes on with the press", json.dumps([why, says(v)]))
    piece("a first turn that never began", first)

    def outside():
        """What a turn wrote could not be brought out of its sandbox: it stays there, with the press too."""
        t, copy = w.task(prompt="writenow important.txt keep-me\n" + DEEP)
        work = pathlib.Path(h.home) / "sessions" / f"s{h.task(t)['sessions'][0]['id']}" / "work" / "important.txt"
        pending = lambda: w.rows("SELECT work_pending FROM sessions WHERE task_id = ? AND role = 'author'", t)[0][0]
        assert pending() and work.read_text() == "keep-me\n"
        gone(copy)
        status, why = w.press(t)
        check(status == 200 and work.read_text() == "keep-me\n" and pending(), "work that lies outside the folder is kept", why)
    piece("work outside the folder", outside)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/new_copy.rs crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/discard_keeps.rs crates/workroom/src/engine/tidy.rs
# seconds: 35
def new_copy_between(base, others):
    """The press where Workroom is stopped in the middle of it, where two versions lay half combined in the old folder, with
    the project paused, and in a quick chat."""
    w = Plain(base, others, "nb")
    h = w.h

    def stopped():
        t, copy = w.task()
        by_hand(copy); lay = lies_in(copy)
        broken(copy)
        h.prompt(t, "say after-all")
        stop_at(w, "WORKROOM_TEST_SLOW_ASIDE", lambda held: w.press(t) if held else None)
        there = copy.exists()
        h.start()
        check(not there and not w.anew(t), "stopped after the move: there is no folder yet")
        v = h.wait(t, lambda v: w.aside(t) and "Go on in a new copy" in (v["task"]["waits"] or {}).get("why", ""))
        status, why = w.press(t)
        v = h.wait(t, lambda v: idle(v) and "after-all" in says(v))
        check(status == 200 and len(v["turns"]) == 2, "stopped after the move: the next press goes on from there", json.dumps([why, says(v)]))
        w.is_new(t, broken, copy, lay, "stopped after the move")
    piece("stopped after the move", stopped)

    def combining():
        t, copy = w.task(prompt="writenow README.md mine\noncombine waitfor go")
        (w.repo / "README.md").write_text("theirs\n"); git(w.repo, "commit", "-qam", "theirs")
        h.ok("POST", f"/api/tasks/{t}/update", {})
        h.wait(t, lambda v: len(v["turns"]) == 2 and v["task"]["state"] == "working")
        h.kill(signal.SIGTERM)
        gone(copy)
        h.start()
        h.wait(t, lambda v: any("once git can read the task's folder" in n for n in notes(v)))
        status, why = w.press(t)
        v = h.wait(t, lambda v: any("Press Update again" in n for n in notes(v)))
        time.sleep(LOOKS)
        v = h.task(t)
        check(status == 200 and len(v["turns"]) == 2 and not any("are combined by now" in n for n in notes(v)) and (copy / "README.md").read_text() == "mine\n",
              "two versions half combined in the old folder: no agent is asked any more, and it is said to press Update again", json.dumps([why, notes(v)[-4:]]))
    piece("two versions half combined", combining)

    def paused():
        t, copy = w.task()
        gone(copy)
        h.ok("POST", f"/api/projects/{w.p}/pause", {"paused": True})
        status, why = w.press(t)
        check(status == 409 and "paused" in why and not w.aside(t), "the project is paused: the press is refused, and nothing is moved", json.dumps([status, why]))
        h.ok("POST", f"/api/projects/{w.p}/pause", {"paused": False})
        check(w.press(t)[0] == 200 and w.anew(t), "once it is not, the press helps")
    piece("the project is paused", paused)

    def chat():
        t = h.ok("POST", "/api/chats", {"prompt": "say hi"})["id"]
        copy = pathlib.Path(h.wait(t, lambda v: idle(v) and v["turns"])["task"]["worktree"])
        gone(copy)
        h.prompt(t, "say still-here")
        if not h.task(t)["queued"] and "still-here" not in says(h.task(t)):
            h.wait(t, lambda v: "still-here" in says(v) or v["queued"])
        if h.task(t)["queued"]:
            assert w.press(t)[0] == 200
        v = h.wait(t, lambda v: idle(v) and "still-here" in says(v))
        check(len(v["turns"]) == 2, "a quick chat goes on too", json.dumps(notes(v)[-3:]))
    piece("a quick chat", chat)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/new_copy.rs crates/workroom/src/engine/actions/mod.rs
# seconds: 10
def new_copy_paused(base, others):
    """A step whose agent is paused when the press comes: the folder is made again, and the step starts with the agent."""
    w = Steps(base, others, "np")
    h = w.h
    makes(w)
    t, copy, _ = w.saved("Its agent is paused")
    gone(copy)
    h.move(t, "writes", message=ONE)
    w.asks(t)
    w.pause(agent="quick")
    status, why = w.press(t)
    w.held(t)
    check(status == 200 and len(w.anew(t)) == 1 and len(h.task(t)["turns"]) == 1, "the folder is there, and the step waits for its agent", why)
    w.again(agent="quick")
    v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "in" and len(v["turns"]) == 2)
    heard = [x for x in says(v) if x.startswith("told: ") and not x.endswith("OUTCOME: done")]
    check([x.count(ONE) for x in heard] == [1] and ANEW in heard[0], "then it goes on once, with the words of the move and what it is to know", json.dumps(heard)[:1500])
    h.kill(signal.SIGTERM)
