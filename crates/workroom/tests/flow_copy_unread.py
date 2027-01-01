"""The flow check's parts about a task whose folder git can't read before its agent works, each in a Workroom of its own:
`flow.py WORKROOM --only copy_unread` runs the first alone. They share the classes of flow_unreadable_copy.py and
flow_said_not_lost.py, and what is in flowlib.py."""
import contextlib, json, pathlib, shutil, signal, time
from flow_agent_pause import notes, WORKS
from flow_said_not_lost import FILE, ONE, piece, Told
from flow_unreadable_copy import broken, by_hand, Copies, gone, lies_in
from flowlib import check, idle, new_repo, rested, says, step_yaml, until

ATTACHED = {"attachments": [{"name": "list.txt", "text": "words of the file"}]}
# How long it is watched that nothing starts: the clock is looked at every second here.
LOOKS = 2.5


def away(copy):
    """The project is moved away for a while."""


@contextlib.contextmanager
def unread(how, copy, repo):
    """The folder can't be read inside this, and is as it was after it, where it is still there."""
    git, there, moved = copy / ".git", (copy / ".git").read_text(), repo.with_name(f"{repo.name}-away")
    if how is away:
        repo.rename(moved)
    how(copy)
    try:
        yield
    finally:
        if how is away:
            moved.rename(repo)
        elif copy.is_dir():
            git.write_text(there)


def sentence(how, copy, repo, refused=False):
    """`refused`: where what was asked for does not wait, so nothing of it goes on by itself."""
    if how is away:
        return f"The project's folder can't be read. It was at {repo}. Put it back, " + ("then try again" if refused else "and what waits here goes on by itself")
    return (f"This task's folder can't be read as a git copy any more: {copy}. Nothing in it was changed. \"Go on in a new copy\", "
            "in this task's conversation on Workroom's page, sets it aside whole, and the task goes on from its last saved work")


def of_git(v):
    """What a person reads without opening Details has none of git's words, and Details has few."""
    return [e["data"] for e in v["events"] if e["kind"] == "note"
            and (any(x in e["data"].get("text", "") for x in ("git diff", "usage:", "fatal:", "not a git repository")) or len(e["data"].get("output") or "") > 600)]


class Unread(Copies):
    """One whose clock is looked at every second."""
    def __init__(self, base, others, name):
        super().__init__(base, others, name)
        self.h.kill(signal.SIGTERM)
        (base / f"{name}-clock").write_text("0")
        self.h.env["WORKROOM_TEST_CLOCK_FILE"] = str(base / f"{name}-clock")
        self.h.start()

    def again(self):
        self.h.kill(signal.SIGTERM); self.h.start()

    def told(self, t, how, copy):
        return [n for n in notes(self.h.task(t)) if sentence(how, copy, self.repo) in n]

    def stays(self, t, turns, what):
        """Nothing starts, neither at the next looks nor after a restart."""
        time.sleep(LOOKS)
        self.again()
        time.sleep(LOOKS)
        v = self.h.task(t)
        check(len(v["turns"]) == turns, f"{what}: no turn starts by itself, also after a restart", json.dumps([v["turns"][-1], notes(v)[-3:]])[:1500])
        return v


# fits: crates/workroom/src/engine/copy_unread.rs crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/composer/mod.rs crates/workroom/src/engine/turn/begin.rs
# seconds: 50
def copy_unread(base, others):
    """Messages to a task whose folder can't be read start no turn and wait, over a restart too. Once the project is back
    they go by themselves; else after a Discard and one message more. Each reaches the agent once, in the order written."""
    w = Unread(base, others, "cu")
    h = w.h

    def messages(how):
        name = how.__name__
        t, copy = w.task()
        by_hand(copy)
        saved = next(copy.glob("w*.txt")).name
        with unread(how, copy, w.repo):
            lay = lies_in(copy)
            h.prompt(t, "say m-one\nholds words of the file", **ATTACHED)
            h.prompt(t, "say m-two")
            v = w.stays(t, 1, f"messages, {name}")
            check([q["text"].split("\n")[0] for q in v["queued"]] == ["say m-one", "say m-two"], f"messages, {name}: both wait, in their order", json.dumps(v["queued"]))
            check(len(w.told(t, how, copy)) == 1 and not of_git(v), f"messages, {name}: the conversation says it once, without git's words", json.dumps([notes(v), of_git(v)])[:2000])
            waits = v["task"]["waits"] or {}
            check(waits.get("words") == "waits for its folder", f"messages, {name}: the task says what it waits for", json.dumps(waits))
            check(lies_in(copy) == lay and not w.places(t), f"messages, {name}: nothing is moved")
            if how is not away:
                status, said = w.discard(t)
                at = w.is_aside(t, lay, f"messages, {name}, Discard")
                check(status == 200, f"messages, {name}: Discard goes through", said)
                w.stays(t, 1, f"messages, {name}, after Discard")
                h.prompt(t, "say m-three")
        words = ["m-one", "m-two"] + ["m-three"] * (how is not away)
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 1 + len(words))
        heard = says(v)
        check([x for x in heard if x.startswith("m-")] == words and "the message holds words of the file: yes" in heard,
              f"messages, {name}: each reaches the agent once, in the order written, with its file", json.dumps(heard))
        check((copy / saved).read_text() == "work\n" and (how is away or lies_in(at) == lay), f"messages, {name}: the work saved before is in its folder")

    for how in (gone, broken, away):
        piece(f"messages, {how.__name__}", lambda: messages(how))

    def missing():
        t, copy = w.task()
        shutil.rmtree(copy)
        h.prompt(t, "say m-one")
        v = w.stays(t, 1, "a folder that is not there")
        said = [n for n in notes(v) if f"This task's folder is not there any more: {copy}. \"Go on in a new copy\", in this task's conversation on Workroom's page, makes it again" in n]
        check(len(said) == 1 and len(v["queued"]) == 1, "a folder that is not there: it is said once, and the message waits", json.dumps(notes(v)[-3:]))
        status, why = w.discard(t)
        h.prompt(t, "say m-two")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
        check(status == 200 and [x for x in says(v) if x.startswith("m-")] == ["m-one", "m-two"] and copy.is_dir(), "after a Discard both go, in a new folder", json.dumps([why, says(v)]))
        # One that has no folder on purpose hears nothing of it.
        assert h.finish(t)[0] == 200
        h.prompt(t, "say m-three")
        v = h.wait(t, lambda v: v["task"]["state"] != "working" and len(v["turns"]) == 4)
        check(sum("is not there any more" in n for n in notes(v)) == 1, "a finished task gets a new folder with a message, as before", json.dumps(notes(v)[-4:]))
    piece("a folder that is not there", missing)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/copy_unread.rs crates/workroom/src/engine/recover.rs crates/workroom/src/engine/rest.rs crates/workroom/src/engine/turn/keep_work.rs crates/workroom/src/engine/turn/keep_parts.rs
# seconds: 50
def copy_unread_cut(base, others):
    """A turn that a restart cut in a folder that can't be read then: it is kept, and goes on by itself once it can, before a
    message beside it. A folder that breaks while the agent works: the same sentence, not git's words."""
    w = Unread(base, others, "cc")
    h = w.h

    def begun(t, n):
        return h.wait(t, lambda v: len(v["turns"]) == n and says(v).count("begun") == n - 1)

    def cut(how):
        name = how.__name__
        t, copy = w.task()
        h.prompt(t, "say begun\nwaitfor go\nsay cut-ran")
        begun(t, 2)
        h.kill(signal.SIGTERM)
        with unread(how, copy, w.repo):
            h.start()
            h.prompt(t, "say beside")
            time.sleep(LOOKS)
            v = w.stays(t, 2, f"a cut turn, {name}")
            said = notes(v)
            told = [n for n in said if (f"can't be read. It was at {w.repo}" if how is away else f"can't be read as a git copy any more: {copy}") in n]
            check(len(told) == 1 and "was not committed" in told[0] and not of_git(v), f"a cut turn, {name}: it is said once, without git's words", json.dumps([said, of_git(v)])[:2000])
            check(any("by itself once git can read the task's folder" in n for n in said) and not any("could not start again" in n for n in said),
                  f"a cut turn, {name}: it is said when it goes on, and no try is counted", json.dumps(said[-4:]))
        begun(t, 3)
        h.go(t)
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 4)
        check([x for x in says(v) if x in ("cut-ran", "beside")] == ["cut-ran", "beside"] and not w.places(t),
              f"a cut turn, {name}: the folder can be read again, and it goes on first, the message after it", json.dumps(says(v)))

    for how in (gone, broken, away):
        piece(f"a cut turn, {how.__name__}", lambda: cut(how))

    def dropped():
        t, copy = w.task()
        h.prompt(t, "say begun\nwaitfor go")
        begun(t, 2)
        h.kill(signal.SIGTERM)
        with unread(gone, copy, w.repo):
            h.start()
            status, said = w.discard(t)
            w.stays(t, 2, "a cut turn, after Discard")
            h.prompt(t, "say anew")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
        check(status == 200 and says(v)[-1] == "anew", "a cut turn, after Discard: only the person's own message goes", json.dumps([said, says(v)]))
    piece("a cut turn, then Discard", dropped)

    def breaks():
        for how in (gone, away):
            t, copy = w.task()
            h.prompt(t, "writenow late.txt late\nsay begun\nwaitfor go")
            begun(t, 2)
            with unread(how, copy, w.repo):
                h.go(t)
                v = h.wait(t, lambda v: v["task"]["state"] != "working" and v["turns"][-1]["state"] == "failed")
                last = [n for n in notes(v) if n.startswith("Not committed: ")]
                check(len(last) == 1 and "can't be read" in last[0] and not of_git(v) and "usage:" not in v["turns"][-1]["outcome"] and (copy / "late.txt").exists(),
                      f"a folder that breaks while the agent works, {how.__name__}: the same sentence, and the work is in the folder", json.dumps([notes(v)[-3:], v["turns"][-1]])[:2000])
    piece("a folder that breaks while the agent works", breaks)

    def locked():
        """The folder is well, and another thing keeps git from saving: that is what is said."""
        t, copy = w.task()
        h.prompt(t, "writenow late.txt late\nsay begun\nwaitfor go")
        begun(t, 2)
        lock = pathlib.Path((copy / ".git").read_text().split(": ", 1)[1].strip()) / "index.lock"
        lock.write_text("")
        h.go(t)
        v = h.wait(t, lambda v: v["task"]["state"] != "working" and v["turns"][-1]["state"] == "failed")
        last = [n for n in notes(v) if n.startswith("Not committed: ")]
        check(len(last) == 1 and "index.lock" in last[0] and "can't be read" not in last[0], "a lock file in git's folder: the sentence itself names it", json.dumps([notes(v)[-3:], v["turns"][-1]])[:2000])
        lock.unlink()
    piece("a lock file", locked)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/copy_unread.rs crates/workroom/src/engine/actions/agents.rs crates/workroom/src/engine/actions/mod.rs
# seconds: 50
def copy_unread_steps(base, others):
    """The same in a workflow: a step's start is refused and the item needs the person, a cut turn of a step goes on by
    itself, and a message to a step with a `comment` list waits. So is a step that only reads, but not a message to its agent."""
    w = Told(base, others, "cw")
    h = w.h
    w.flow("reads", step_yaml("in", "In", "backlog"), step_yaml("first", "First", "active", agent="quick", prompt="prompts/told.md", on=WORKS, outcomes={"done": "in"}),
           step_yaml("look", "Look", "active", agent="quick", prompt="prompts/told.md", access="read", on=WORKS, outcomes={"done": "in"}),
           step_yaml("desk", "Desk", "active", agent="quick", prompt="prompts/told.md", access="read", on={"enter": ["start_agent"]}, outcomes={"done": "in"}))

    def ran(title):
        t = w.item(title, "next")
        h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest" and len(v["turns"]) == 1)
        copy = pathlib.Path(h.task(t)["task"]["worktree"])
        return t, copy, w.repo_of(t)

    w.repo_of = lambda t: base / f"repo-{w.name}-a"
    asks = lambda t: h.wait(t, lambda v: rested(v) and v["workflow"]["needs_person"])

    def once(t, at, turns, what, file=False):
        """The words reach the agent once, in this one of its turns. Quick's turn may have them as the person's earlier words."""
        h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest" and len(v["turns"]) == turns, 60)
        heard = [x.partition("The person's earlier words")[0] for x in w.told(t)]
        check([x.count(ONE) for x in heard] == [int(n == at) for n in range(turns)] and "\n".join(heard).count(FILE) == int(file), what, json.dumps(heard)[:1500])

    def step(how):
        name = how.__name__
        t, copy, repo = ran(f"Step {name}")
        with unread(how, copy, repo):
            h.move(t, "work", message=ONE)
            v = asks(t)
            why = v["workflow"]["why"]
            check(len(v["turns"]) == 1 and sentence(how, copy, repo, refused=True) in why and "usage:" not in why and not of_git(v),
                  f"a step, {name}: no turn starts, and the item needs the person with the sentence", json.dumps([v["turns"], why])[:1500])
        w.rerun(t)
        once(t, 1, 3, f"a step, {name}: run again, its agent is told the words once")

    def cut(how):
        name = how.__name__
        t, copy, repo = ran(f"Cut {name}")
        h.move(t, "slow")
        h.wait(t, lambda v: "begun" in says(v))
        h.kill(signal.SIGTERM)
        with unread(how, copy, repo):
            h.start()
            v = asks(t)
            time.sleep(LOOKS)
            v = h.task(t)
            check(len(v["turns"]) == 2 and sentence(how, copy, repo) in v["workflow"]["why"], f"a step's cut turn, {name}: it does not start, and the item needs the person", json.dumps(v["workflow"])[:1500])
        v = h.wait(t, lambda v: len(v["turns"]) == 3 and says(v).count("begun") == 2)
        check(not v["workflow"]["needs_person"], f"a step's cut turn, {name}: it goes on by itself, and the item needs nobody", json.dumps(v["workflow"])[:900])
        h.go(t)
        v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest")
        check(len(v["turns"]) == 4, f"a step's cut turn, {name}: what follows it follows", json.dumps(v["turns"])[:900])

    def comment(how):
        name = how.__name__
        t, copy, repo = ran(f"Comment {name}")
        h.move(t, "later")
        h.wait(t, lambda v: rested(v) and v["workflow"]["waiting"])
        with unread(how, copy, repo):
            h.prompt(t, ONE, attachments=[{"name": "list.txt", "text": FILE}])
            time.sleep(LOOKS)
            v = h.task(t)
            check(len(v["turns"]) == 1 and len(v["queued"]) == 1 and v["task"]["step"] == "later", f"a message to a step with a `comment` list, {name}: it waits", json.dumps([v["turns"], v["queued"]])[:900])
        once(t, 1, 3, f"a message to a step with a `comment` list, {name}: then it goes by itself, once and with its file", file=True)

    for how in (gone, broken, away):
        piece(f"a step, {how.__name__}", lambda: step(how))
        piece(f"a step's cut turn, {how.__name__}", lambda: cut(how))
        piece(f"a comment, {how.__name__}", lambda: comment(how))

    def reads():
        t = h.new_task(w.p, "Work.", title="Reads", workflow="reads")
        h.move(t, "first")
        v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "in" and len(v["turns"]) == 1)
        copy = pathlib.Path(v["task"]["worktree"])
        h.move(t, "desk")
        h.wait(t, lambda v: rested(v) and len(v["turns"]) == 2)
        with unread(broken, copy, w.repo_of(t)):
            h.prompt(t, "say read-one\nwaitfor go")
            h.wait(t, lambda v: "read-one" in says(v))
            h.prompt(t, "say read-two")  # this one waits for that turn, and is sent from the line
            h.go(t)
            v = h.wait(t, lambda v: rested(v) and len(v["turns"]) == 4)
            check([x for x in says(v) if x.startswith("read-")] == ["read-one", "read-two"] and not v["queued"] and not any("can't be read" in n for n in notes(v)),
                  "a message to an agent that only reads goes at once, and so does one that waited for its turn", json.dumps([says(v), v["queued"], notes(v)[-3:]])[:900])
            h.move(t, "look")
            # Its outcome could not be taken: the commit its agent looked at can't be asked for.
            v = asks(t)
            check(len(v["turns"]) == 4 and sentence(broken, copy, None) in v["workflow"]["why"], "a step that only reads does not start, and says the sentence", json.dumps([v["workflow"]["why"], notes(v)[-2:]])[:900])
    piece("a step that only reads", reads)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/copy_unread.rs crates/workroom/src/engine/tasks.rs crates/workroom/src/engine/check.rs crates/workroom/src/engine/discard_keeps.rs
# seconds: 20
def copy_unread_asked(base, others):
    """Update, Finish and a check by hand say the same sentence. With another project's copy it names that project. Another
    agent's message starts nothing and comes with the next turn."""
    w = Unread(base, others, "ca")
    h = w.h
    h.ok("POST", f"/api/projects/{w.p}/check-command", {"command": "true"})

    def buttons():
        for how in (gone, broken, away):
            t, copy = w.task()
            h.wait(t, lambda v: (v["check"] or {}).get("state") == "passed")
            head = h.ok("GET", f"/api/tasks/{t}/diff")["head"]
            with unread(how, copy, w.repo):
                for what, body in (("update", {}), ("check", {}), ("merge", {"head": head})):
                    status, said = h.call("POST", f"/api/tasks/{t}/{what}", body)
                    check(status == 409 and said["error"] == sentence(how, copy, w.repo, refused=True),f"{what}, {how.__name__}: refused with the sentence", json.dumps([status, said])[:900])
    piece("Update, a check and Finish", buttons)

    def another_agent():
        t, copy = w.task()
        sender, _ = w.task()
        with unread(gone, copy, w.repo):
            h.prompt(sender, f'wr send_message {{"to": {t}, "text": "say it-came", "needs_reply": true}}')
            h.wait(sender, lambda v: idle(v) and len(v["turns"]) == 2)
            time.sleep(LOOKS)
            box = h.ok("GET", f"/api/tasks/{t}/messages")
            check(len(h.task(t)["turns"]) == 1 and box["waiting"] == 1, "another agent's message starts nothing, and waits", json.dumps(box)[:900])
        h.prompt(t, "say next")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        check(says(v).count("it-came") == 1, "it comes with the next turn", json.dumps(says(v)))
    piece("another agent's message", another_agent)

    def other_project():
        repo = new_repo(base / "repo-ca-login")
        login = h.ok("POST", "/api/projects", {"path": str(repo), "name": "login"})["id"]
        app = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-ca-app")), "name": "app"})["id"]
        h.ok("POST", f"/api/projects/{app}/together", {"projects": [login]})
        t, own = w.task(app, prompt="writenow a.txt a\nwritenow ../more/login/b.txt b", also=[login])
        _, copy = w.part(t)
        with unread(away, copy, repo):
            h.prompt(t, "say m-one")
            said = [n for n in notes(h.task(t)) if f"The folder of the project login can't be read. It was at {repo}. Put it back" in n]
            check(len(said) == 1 and len(h.task(t)["turns"]) == 1, "another project that is away is named", json.dumps(notes(h.task(t))[-2:]))
            status, why = w.discard(t)
            check(status == 409 and f"The folder of the project login can't be read. It was at {repo}" in why and own.is_dir() and copy.is_dir(), "the first Discard moves nothing, and names it", why)
        h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        by_hand(copy)
        with unread(broken, copy, repo):
            lay = lies_in(copy)
            h.prompt(t, "say m-two")
            said = [n for n in notes(h.task(t)) if f"This task's copy of login can't be read as a git copy any more: {copy}." in n]
            check(len(said) == 1 and len(h.task(t)["turns"]) == 2, "another project's copy is named by its project", json.dumps(notes(h.task(t))[-2:]))
            status, why = w.discard(t)
            check(status == 200 and not own.exists(), "Discard goes through", why)
            w.is_aside(t, lay, "only that copy is set aside", w.part(t)[0])
            h.prompt(t, "say m-three")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 4)
        check([x for x in says(v) if x.startswith("m-")] == ["m-one", "m-two", "m-three"] and (copy / "b.txt").exists(), "each message once, in new copies with the saved work", json.dumps(says(v)))
    piece("another project's copy", other_project)
    h.kill(signal.SIGTERM)
