"""The flow check's `left_behind` part, in a Workroom of its own: `flow.py WORKROOM --only left_behind` runs it alone.
What the parts share is in flowlib.py; what a stop of Workroom does to such work is in flow_left_behind_cut.py."""
import os, pathlib, re, signal, sqlite3, subprocess
from flow_agent_pause import notes
from flow_said_not_lost import piece
from flowlib import check, git, idle, new_repo, Workroom, WORKROOM

DEEP = "helper p=$(printf 'd/%.0s' $(seq 1 110)); mkdir -p \"$p\"; echo x > \"${p}f.txt\""
SHUT = "helper mkdir shut && echo in > shut/in.txt && chmod 000 shut"
# What is said once work is still outside, and what never is where all of it came back.
LEFT = "Not all of what the agent wrote was brought back"


def holds(copy, file):
    """Whether the last commit of a task's folder has this file."""
    return subprocess.run(["git", "-C", str(copy), "cat-file", "-e", f"HEAD:{file}"], capture_output=True).returncode == 0


def place(text):
    """The folder that such a sentence names."""
    return pathlib.Path(re.search(r"Those files are in (\S+)\.(?: |$)", text)[1])


def moved_to(view):
    """The folder the conversation says the files were moved to, the last time it did."""
    return pathlib.Path([re.search(r"is kept in (\S+)\. ", n)[1] for n in notes(view) if "is kept in" in n][-1])


class Left:
    def __init__(self, base, others, name):
        repo = new_repo(base / f"repo-{name}")
        (repo / "docs").mkdir(); (repo / "docs" / "a.txt").write_text("a\n"); (repo / "page.txt").write_text("page\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a folder")
        self.repo, self.base = repo, base
        self.h = Workroom(base / f"h-{name}").start(); others.append(self.h)
        self.p = self.h.ok("POST", "/api/projects", {"path": str(repo), "name": name})["id"]

    def task(self, prompt="writenow first.txt first", **more):
        t = self.h.new_task(self.p, prompt, title="Left behind", mode="accept-edits", start=True, **more)
        v = self.h.wait(t, lambda v: idle(v) and v["turns"])
        return t, pathlib.Path(v["task"]["worktree"])

    def turn(self, t, text):
        n = len(self.h.task(t)["turns"])
        self.h.prompt(t, text)
        return self.h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)

    def left(self, t):
        return self.h.ok("GET", f"/api/tasks/{t}/diff")["left_behind"]

    def mark(self, t):
        with sqlite3.connect(f"file:{self.h.home / 'workroom.db'}?mode=ro", uri=True) as db:
            return db.execute("SELECT work_pending FROM sessions WHERE task_id = ? AND role = 'author'", (t,)).fetchone()[0]

    def again(self):
        self.h.kill(signal.SIGTERM); self.h.start()

    def cli(self, *args):
        env = {**self.h.env, "WORKROOM_PORT": self.h.url.rsplit(":", 1)[1], "PATH": f"{pathlib.Path(WORKROOM).parent}:{self.h.env['PATH']}"}
        r = subprocess.run([WORKROOM, "task", *map(str, args)], env=env, text=True, capture_output=True, timeout=60)
        return r.returncode, r.stdout + r.stderr


# fits: crates/workroom/src/engine/not_kept.rs crates/workroom/src/engine/turn/keep_work.rs crates/workroom/src/engine/turn/keep_parts.rs crates/workroom/src/engine/tasks.rs crates/workroom/src/task_cli/mod.rs
# seconds: 30
def left_behind(base, others):
    """Work that can't be brought out of the sandbox, as a folder or a file is closed: the message says who opens it, and
    then all of it comes back. Finish says before it goes in, and after, that not all is in it and where the rest is, and
    Discard says it too. That place holds until the task is taken up again, and then the conversation names the new one."""
    w = Left(base, others, "lb")
    h = w.h

    def failed(t, v, what):
        """What the conversation says of the turn that just failed."""
        turn = max(i for i, n in enumerate(notes(v)) if n.startswith("Agent started: "))
        said = [n for n in notes(v)[turn:] if n.startswith("Not brought back: ")] or [str(v["turns"][-1])]
        work = h.home / "sessions" / f"s{v['turns'][-1]['session_id']}" / "work"
        check(v["turns"][-1]["state"] == "failed" and f"it is still in {work}." in said[0] and "If Workroom restarts first" in said[0] and "smaller" not in said[0],
              f"{what}: the turn fails, and the conversation says where its work is and until when it can come back", str(said))
        return said[0]

    def closed_in_the_task():
        t, copy = w.task()
        # A file is opened there only to compare the two, and that only where they are of one size.
        for shut, prompt in ((copy / "docs", "writenow {}.txt x"), (copy / "page.txt", "writenow page.txt gape\nwritenow {}.txt x")):
            name = f"by-{shut.stem}"
            shut.chmod(0)
            said = failed(t, w.turn(t, prompt.format(name)), f"{shut.name} closed in the task's folder")
            check(f"You can't open {shut}, which is in this task's folder." in said and "then send a message to this task" in said and "Ask the agent" not in said,
                  "it names it, and says that the person opens it", said)
            failed(t, w.turn(t, f"writenow {name}-2.txt x"), "still closed")
            shut.chmod(0o755)
            v = w.turn(t, "say back")
            check(v["turns"][-1]["state"] == "done" and holds(copy, f"{name}.txt") and holds(copy, f"{name}-2.txt") and w.left(t) is None,
                  "opened, the next message brings back the files of both failed turns", str(v["turns"][-1]))
    piece("closed in the task's folder", closed_in_the_task)

    def closed_by_the_agent():
        t, copy = w.task()
        for shut, close in (("shut", SHUT), ("one.txt", "helper echo in > one.txt && chmod 000 one.txt")):
            said = failed(t, w.turn(t, f"writenow with-{shut} x\n{close}"), f"{shut} closed by the agent")
            check(f"In the agent's own copy {shut} is closed. Ask the agent in a message to open it again" in said and "You can't open" not in said,
                  "it names it, and says to ask the agent", said)
            v = w.turn(t, f"helper chmod 755 {shut}")
            check(v["turns"][-1]["state"] == "done" and holds(copy, f"with-{shut}") and holds(copy, "shut/in.txt" if shut == "shut" else shut),
                  "once the agent opened it, all of it is on the branch", str(v["turns"][-1]))
        said = failed(t, w.turn(t, DEEP), "folders too deep")
        check("deep at" in said and "open" not in said.lower() and "Ask the agent" not in said, "another reason gets no advice that does not fit", said)
    piece("closed by the agent", closed_by_the_agent)

    def finished():
        t, _ = w.task()
        check(w.left(t) is None, "with nothing left behind the question before Finish has nothing to say of it")
        w.turn(t, f"writenow more.txt more\n{SHUT}")
        left = w.left(t)
        check(left.startswith(LEFT) and "'" not in left and "shut" in left and (place(left) / "more.txt").read_text() == "more\n", "else it says so, and names the place, where the files are", left)
        code, said = w.cli("finish", t)
        check(code == 1 and left in said and "--anyway" in said and h.task(t)["task"]["state"] == "idle", "workroom task finish refuses with the same words", f"{code} {said}")
        code, said = w.cli("finish", t, "--anyway")
        told = [n for n in notes(h.task(t)) if n.startswith("Merged ")]
        check(code == 0 and h.task(t)["task"]["state"] == "merged" and (w.repo / "first.txt").exists() and not (w.repo / "more.txt").exists(), "with --anyway it finishes, without them", f"{code} {said}")
        check(len(told) == 1 and left in told[0] and "Its worktree is removed" in told[0], "the conversation says it with the finish", str(told))
        w.again()
        check((place(told[0]) / "more.txt").exists(), "after a restart the files are still there")
        v = w.turn(t, "writenow later.txt x")
        at = moved_to(v)
        check(at != place(told[0]) and (at / "more.txt").read_text() == "more\n" and w.left(t) is None, "taken up again, the conversation names the folder they are in now", str(at))
    piece("Finish", finished)

    def only_work():
        t, _ = w.task(f"writenow only.txt x\n{SHUT}")
        left = w.left(t)
        status, said = h.finish(t)
        check(status == 200 and h.task(t)["task"]["state"] == "merged" and (place(left) / "only.txt").exists() and any(left in n for n in notes(h.task(t))),
              "a task that changed nothing else can be finished too, and says it", f"{status} {said}")
        t, _ = w.task("writenow plain.txt x")
        h.finish(t)
        told = [n for n in notes(h.task(t)) if n.startswith("Merged ")]
        check(len(told) == 1 and LEFT not in told[0] and "they are moved" not in told[0], "a Finish of a task whose work all came back says nothing of it", str(told))
    piece("no other work, and none left behind", only_work)

    def discarded():
        t, copy = w.task()
        w.turn(t, f"writenow more.txt more\n{SHUT}")
        left = w.left(t)
        status, said = h.call("POST", f"/api/tasks/{t}/discard")
        told = [n for n in notes(h.task(t)) if n.startswith("Task discarded.")]
        check(status == 200 and not copy.exists() and len(told) == 1 and left in told[0], "Discard goes through at once, and says where the files are", f"{status} {said} {told}")
        w.again()
        check((place(told[0]) / "more.txt").exists(), "after a restart they are there")
        v = w.turn(t, "say up again")
        check((moved_to(v) / "more.txt").read_text() == "more\n", "taken up again, the conversation names the folder they are in now")
        t, _ = w.task()
        h.ok("POST", f"/api/tasks/{t}/discard")
        told = [n for n in notes(h.task(t)) if n.startswith("Task discarded.")]
        check(len(told) == 1 and told[0].endswith("removes it)."), "a Discard with nothing left behind says what it said before", str(told))
    piece("Discard", discarded)

    def two_projects():
        login = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-lb-login")), "name": "login"})["id"]
        h.ok("POST", f"/api/projects/{w.p}/together", {"projects": [login]})
        t, copy = w.task(also=[login])
        shut_there = "writenow ../more/login/b.txt b\nhelper cd ../more/login && mkdir shut && chmod 000 shut"
        v = w.turn(t, f"writenow a.txt a\n{shut_there}")
        said = [n for n in notes(v) if "the work in login could not be brought out" in n]
        check(len(said) == 1 and "In the agent's own copy ../more/login/shut is closed. Ask the agent" in said[0] and "/more/login." in said[0],
              "a folder closed in another project: the same advice, with that project's name and place", str(said))
        check(holds(copy, "a.txt") and w.mark(t).startswith("login: "), "the task's own work came back, and that does not hide that the other's did not", w.mark(t))
        w.turn(t, DEEP)
        mark, left = w.mark(t), w.left(t)
        check("deep at" in mark and "; login: " in mark and "deep at" in left and "login: " in left and place(left).name.startswith("s") and (place(left) / "more" / "login" / "b.txt").exists(),
              "both outside: both are said, and the folder of them all is named", left)
        w.turn(t, "helper rm -rf d")
        check("deep at" not in w.mark(t) and w.mark(t).startswith("login: "), "the task's own back, the other's is still said", w.mark(t))
        w.turn(t, "helper chmod 755 ../more/login/shut")
        check(w.left(t) is None, "and once that is open too, nothing is", str(w.left(t)))
    piece("two projects", two_projects)
