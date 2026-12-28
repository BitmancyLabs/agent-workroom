"""The flow check's parts about a task's folder that git can't read, each in a Workroom of its own:
`flow.py WORKROOM --only unreadable_copy` runs the first alone. What the parts share is here and in flowlib.py."""
import json, os, pathlib, shutil, signal, sqlite3, stat, tempfile, threading
from flow_agent_pause import notes
from flow_said_not_lost import piece
from flowlib import check, git, idle, new_repo, says, until, Workroom

NOWHERE = "gitdir: /nowhere/.git/worktrees/gone\n"


def lies_in(copy):
    """Every file in a folder but its `.git`, and what that held before the folder was set aside, as its bytes."""
    return {str(f.relative_to(copy)): f.read_bytes() for f in copy.rglob("*") if f.is_file() and f.relative_to(copy).parts[0] not in (".git", ".git-was")}


def by_hand(copy):
    """Files in a task's folder that are nowhere else: one the ignore rules leave out, one that is no text, one deeper."""
    (copy / "deep" / "er").mkdir(parents=True, exist_ok=True)
    (copy / ".env").write_text("TOKEN=mine\n")
    (copy / "raw.bin").write_bytes(bytes(range(256)))
    (copy / "deep" / "er" / "own.txt").write_text("nowhere else\n")


def gone(copy):
    (copy / ".git").unlink(missing_ok=True)


def broken(copy):
    (copy / ".git").write_text(NOWHERE)


class Copies:
    """A Workroom with one project, and tasks whose folders are made unreadable."""
    def __init__(self, base, others, name):
        self.base, self.name, self.made = base, name, 0
        self.repo = new_repo(base / f"repo-{name}")
        (self.repo / ".gitignore").write_text(".env\n"); git(self.repo, "add", "-A"); git(self.repo, "commit", "-q", "-m", "rules")
        self.home = base / f"h-{name}"
        # What a removal of Workroom's own left: the look at finished tasks that follows the start ends by deleting it.
        self.first = self.home / "worktrees" / ".t1.removing-0"
        self.first.mkdir(parents=True)
        self.h = Workroom(self.home).start(); others.append(self.h)
        self.p = self.h.ok("POST", "/api/projects", {"path": str(self.repo)})["id"]

    def task(self, project=None, **more):
        """A task at rest whose agent wrote a file: its number and its folder."""
        self.made += 1
        prompt = more.pop("prompt", f"writenow w{self.made}.txt work")
        t = self.h.new_task(project or self.p, prompt, title=f"Work {self.made}", mode="accept-edits", start=True, **more)
        v = self.h.wait(t, lambda v: idle(v) and v["turns"])
        return t, pathlib.Path(v["task"]["worktree"])

    def part(self, t):
        with sqlite3.connect(f"file:{self.home / 'workroom.db'}?mode=ro", uri=True) as db:
            id, copy = db.execute("SELECT id, worktree FROM tasks WHERE part_of = ?", (t,)).fetchone()
        return id, pathlib.Path(copy)

    def leftover(self, copy):
        """What a removal left at the place of a finished task's copy, before Workroom gave such a folder another name. Not
        before the first look at finished tasks is over: it would take the folder as soon as it is there."""
        until(lambda: not self.first.exists(), "the first look at finished tasks to be over")
        assert not copy.exists(), copy
        copy.mkdir(); by_hand(copy)

    def places(self, t):
        return [e["data"]["set_aside"] for e in self.h.task(t)["events"] if e["kind"] == "note" and e["data"].get("set_aside")]

    def records(self, t):
        """The record's entries of folders set aside, of a task or of its part in another project."""
        return [e["detail"] for e in self.h.entries("work.problem") if e["subject"] == f"task/{t}" and e["detail"]["what"] == "set aside"]

    def is_aside(self, t, lay, what, row=None, before=0):
        """The conversation names one folder more, and it holds all that lay in the copy; so does the record."""
        named, said = self.places(t), " ".join(notes(self.h.task(t)))
        at = pathlib.Path(named[-1]) if len(named) == before + 1 else None
        kept = self.home / "unreadable-copies"
        check(at and at.parent == kept and stat.S_IMODE(kept.stat().st_mode) == 0o700 and str(at) in said and lies_in(at) == lay,
              f"{what}: every file is, byte for byte, in the folder the conversation names", json.dumps([named, sorted(lay), said[-600:]]))
        recorded = self.records(row or t)
        check(at and recorded and recorded[-1]["folder"] == str(at) and recorded[-1]["why"], f"{what}: the record names it too", json.dumps(recorded))
        # With another project's copy set aside, the task's own may well be removed.
        check(row or "worktree is removed" not in said.split("set aside")[-1], f"{what}: nothing says that it was removed", said[-600:])
        return at

    def look(self):
        """Start again and wait for the daily look to be over: it ends by deleting what a removal of Workroom's own left."""
        self.h.kill(signal.SIGTERM)
        self.made += 1
        left = self.home / "worktrees" / f".t1.removing-{self.made}"
        left.mkdir(parents=True); (left / "half.txt").write_text("x")
        self.h.start()
        until(lambda: not left.exists(), "the leftover of a removal to be deleted")

    def discard(self, t):
        status, said = self.h.call("POST", f"/api/tasks/{t}/discard")
        return status, said.get("error", "")

    def plain_discard(self, t, copy, what):
        """Discard a task whose folder can be read, and take it up again: nobody hears of a folder set aside before that."""
        (copy / "late.txt").write_text("late\n")
        status, said = self.discard(t)
        turns = len(self.h.task(t)["turns"])
        self.h.prompt(t, "holds back on its branch, with the work it had then.\nholds not saved")
        v = self.h.wait(t, lambda v: idle(v) and len(v["turns"]) == turns + 1)
        person = [n for n in notes(v) if n.startswith("Reopened.")][-1]
        agent = [x.rsplit(": ", 1)[-1] for x in says(v) if x.startswith("the message holds ")]
        check(status == 200 and (copy / "late.txt").exists() and person.endswith(", with the work it had when the task was discarded.")
              and agent == ["yes", "no"],
              f"an ordinary Discard {what}: taken up again, neither the person nor the agent hears of the old folder", json.dumps([said, person, agent]))

    def state(self, t):
        return self.h.task(t)["task"]["state"]


# fits: crates/workroom/src/engine/tidy.rs crates/workroom/src/engine/tasks.rs crates/workroom/src/engine/unkeep.rs crates/workroom/src/engine/parts_worktrees.rs crates/workroom/src/engine/discard_keeps.rs
# seconds: 60
def unreadable_copy(base, others):
    """A task's folder that git can't read is set aside wherever Workroom meets it, never deleted: the conversation and the
    record say where it is, and the task goes on."""
    w = Copies(base, others, "uc")
    h = w.h

    def discarded():
        for how in (gone, broken):
            t, copy = w.task()
            by_hand(copy); how(copy); lay = lies_in(copy)
            status, said = w.discard(t)
            check(status == 200 and w.state(t) == "discarded" and not copy.exists(), f"Discard, .git {how.__name__}: it goes through", said)
            at = w.is_aside(t, lay, f"Discard, .git {how.__name__}")
            check(f"What was saved of its work before stays in the project, on the branch {h.task(t)['task']['branch']} " in notes(h.task(t))[-1],
                  f"Discard, .git {how.__name__}: the last line speaks of the work saved before, not of the folder's files", notes(h.task(t))[-1])
        h.prompt(t, "say back")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        check(any(n.startswith("Reopened.") and str(at) in n for n in notes(v)) and copy.is_dir(), "taken up again, the person is told where the folder from before is", str(notes(v)[-4:]))
        t, copy = w.task()
        by_hand(copy); lay = lies_in(copy)
        away = w.repo.with_name("moved-away"); w.repo.rename(away)
        try:
            first, why = w.discard(t)
            check(first == 409 and f"The project's folder can't be read. It was at {w.repo}" in why and str(copy) in why and lies_in(copy) == lay and not w.places(t) and w.state(t) == "idle",
                  "Discard, the project moved away: the first press moves nothing, and says why", why)
            status, said = w.discard(t)
        finally:
            away.rename(w.repo)
        last = [n for n in notes(h.task(t)) if n.startswith("Task discarded.")][-1]
        at = w.is_aside(t, lay, "Discard, the project moved away")
        check(status == 200 and str(at) in last and f"The project's folder {w.repo} could not be read" in last and "stays in the project" not in last,
              "Discard, the project moved away: the last line says only what is known", last or said)
    piece("Discard", discarded)

    def taken_up():
        for how in (gone, broken):
            t, copy = w.task()
            status, _ = h.finish(t)
            w.leftover(copy); how(copy); lay = lies_in(copy)
            if how is broken:
                away = w.repo.with_name("moved-away"); w.repo.rename(away)
                try:
                    refused, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "writenow again.txt x"})
                finally:
                    away.rename(w.repo)
                check(refused == 409 and lies_in(copy) == lay and not w.places(t), "with the project moved away it is refused, and the folder is as it was", json.dumps(said))
            h.prompt(t, "writenow again.txt again")
            v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
            check(status == 200 and v["turns"][-1]["state"] == "done" and (copy / "again.txt").exists() and not (copy / "raw.bin").exists(),
                  f"taken up again, .git {how.__name__}: its agent does a turn in a new copy", json.dumps(v["turns"][-1]))
            w.is_aside(t, lay, f"taken up again, .git {how.__name__}")
        w.plain_discard(t, copy, "after a folder set aside when it was taken up again")
    piece("a finished task taken up again", taken_up)

    def keep_undone():
        folder = base / "uc-letters"; folder.mkdir(); (folder / "a.txt").write_text("one\n")
        p = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]
        for how in (gone, broken):
            t, copy = w.task(p, prompt=f"writenow {how.__name__}.txt work")
            work = folder / f"{how.__name__}.txt"
            assert h.finish(t)[0] == 200 and work.exists()
            w.leftover(copy); how(copy); lay = lies_in(copy)
            # Where it can't be moved, nothing in the person's folder changes. And while that folder is away, neither.
            copy.chmod(0o500)
            status, said = h.call("POST", f"/api/tasks/{t}/unkeep")
            copy.chmod(0o700)
            check(status == 409 and str(copy) in said["error"] and work.exists() and lies_in(copy) == lay, "a folder that can't be moved: the keep stays, and it is said why", json.dumps(said))
            away = folder.with_name("uc-away"); folder.rename(away)
            status, said = h.call("POST", f"/api/tasks/{t}/unkeep")
            away.rename(folder)
            check(status == 409 and lies_in(copy) == lay and not w.places(t), "while the person's folder is away it is refused, and the task's is as it was", json.dumps(said))
            status, said = h.call("POST", f"/api/tasks/{t}/unkeep")
            check(status == 200 and said["copy_back"] and not work.exists() and (copy / work.name).read_text() == "work\n" and w.state(t) == "idle",
                  f"a keep undone, .git {how.__name__}: the task has its work again", json.dumps(said))
            w.is_aside(t, lay, f"a keep undone, .git {how.__name__}")
        w.plain_discard(t, copy, "after a folder set aside when its keep was undone")
    piece("a keep undone", keep_undone)

    def other_project():
        repo = new_repo(base / "repo-uc-login")
        login = h.ok("POST", "/api/projects", {"path": str(repo), "name": "login"})["id"]
        app = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-uc-app")), "name": "app"})["id"]
        h.ok("POST", f"/api/projects/{app}/together", {"projects": [login]})
        t, own = w.task(app, prompt="writenow a.txt a\nwritenow ../more/login/b.txt b", also=[login])
        part, copy = w.part(t)
        by_hand(copy); gone(copy); lay = lies_in(copy)
        status, said = w.discard(t)
        check(status == 200 and w.state(t) == "discarded" and not copy.exists() and not own.exists(), "another project's copy, at Discard: it goes through", said)
        w.is_aside(t, lay, "another project's copy, at Discard", part)
        w.leftover(copy); broken(copy); lay = lies_in(copy)
        h.prompt(t, "writenow ../more/login/c.txt c")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        check(v["turns"][-1]["state"] == "done" and (copy / "c.txt").exists() and (copy / "b.txt").exists(), "a discarded task taken up again has a new copy there, with its work", json.dumps(v["turns"][-1]))
        w.is_aside(t, lay, "another project's copy, a discarded task taken up again", part, before=1)
        assert h.finish(t)[0] == 200
        w.leftover(copy); gone(copy); lay = lies_in(copy)
        h.prompt(t, "writenow ../more/login/d.txt d")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3)
        check(v["turns"][-1]["state"] == "done" and (copy / "d.txt").exists(), "and so has a finished one", json.dumps(v["turns"][-1]))
        w.is_aside(t, lay, "another project's copy, a finished task taken up again", part, before=2)
    piece("another project's copy", other_project)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/tidy.rs crates/workroom/src/engine/disk_room.rs
# seconds: 30
def unreadable_copy_looks(base, others):
    """The daily look sets a finished task's unreadable folder aside too, once the project can be read. It still clears what
    a removal of Workroom's own left, without a word, and never what was set aside."""
    w = Copies(base, others, "ul")
    h = w.h
    t, copy = w.task(); assert h.finish(t)[0] == 200
    empty, hollow = w.task(); assert h.finish(empty)[0] == 200
    stuck, fast = w.task(); assert h.finish(stuck)[0] == 200
    w.leftover(copy); broken(copy); lay = lies_in(copy)
    w.leftover(fast); gone(fast); still = lies_in(fast); fast.chmod(0o500)
    hollow.mkdir()

    (w.repo / ".git").rename(w.repo / "git-away")
    w.look()
    check(lies_in(copy) == lay and not w.places(t) and lies_in(fast) == still, "while the project can't be read, the look leaves the folder where it is")
    (w.repo / "git-away").rename(w.repo / ".git")

    w.look()
    at = w.is_aside(t, lay, "the look for finished tasks")
    check(not copy.exists() and not hollow.exists() and not w.places(empty) and not w.records(empty) and "set aside" not in " ".join(notes(h.task(empty))),
          "a folder with nothing in it is deleted, and nothing is said of setting aside", str(notes(h.task(empty))[-2:]))
    w.look()
    stays = [n for n in notes(h.task(stuck)) if "stays where it is" in n]
    check(lies_in(fast) == still and len(stays) == 1 and str(fast) in stays[0] and "ermission denied" in stays[0],
          "one that can't be moved stays with all its files, and after two looks that is said once", str(stays))
    check(at and lies_in(at) == lay, "what was set aside is there after another start and look")
    refused, why = h.call("POST", f"/api/tasks/{stuck}/prompt", {"text": "say hi"})
    check(refused == 409 and str(fast) in why["error"] and lies_in(fast) == still, "taking such a task up again is refused, and says why", json.dumps(why))
    fast.chmod(0o700)
    problems = [d["folder"] for e in h.entries("work.problem") if (d := e["detail"])["what"] == "set aside"]
    check(problems == [str(at)], "no leftover of a removal is in the record", str(problems))

    t, copy = w.task()
    by_hand(copy); gone(copy); lay = lies_in(copy); copy.chmod(0o500)
    status, said = w.discard(t)
    check(status == 409 and str(copy) in said and lies_in(copy) == lay and w.state(t) == "idle", "a Discard whose folder can't be moved is refused, and nothing is deleted", said)
    copy.chmod(0o700)
    t, copy = w.task()
    shutil.rmtree(copy); copy.mkdir()
    status, said = w.discard(t)
    check(status == 200 and not copy.exists() and not w.places(t), "at a Discard an empty folder is deleted without a word of it", said)

    # The folders of tasks on another disk than the rest of Workroom's data: a rename does not go there.
    t, copy = w.task()
    by_hand(copy); gone(copy); lay = lies_in(copy)
    other = next((d for d in map(pathlib.Path, ("/dev/shm", "/tmp")) if d.is_dir() and os.access(d, os.W_OK) and d.stat().st_dev != w.home.stat().st_dev), None)
    if other is None:
        print("note   this machine has no second disk to write to: a folder on another disk was not tried", flush=True)
    else:
        there = pathlib.Path(tempfile.mkdtemp(dir=other)) / "worktrees"
        try:
            shutil.move(w.home / "worktrees", there); (w.home / "worktrees").symlink_to(there)
            status, said = w.discard(t)
            check(status == 409 and "is on another disk than Workroom's own folder" in said and lies_in(copy) == lay and w.state(t) == "idle",
                  "a folder on another disk is not moved or deleted, and it is said in plain words", said)
        finally:
            shutil.rmtree(there.parent)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/tidy.rs
# seconds: 30
def unreadable_copy_cut(base, others):
    """Workroom is stopped after a folder was set aside and before that was said: the first look after the next start says
    it, once, for a task's own folder and for its copy of another project."""
    w = Copies(base, others, "ux")
    h = w.h
    hold = base / "ux-hold"
    h.kill(signal.SIGTERM); h.env["WORKROOM_TEST_SLOW_ASIDE"] = str(hold); h.start()
    login = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-ux-login")), "name": "login"})["id"]
    h.ok("POST", f"/api/projects/{w.p}/together", {"projects": [login]})

    def cut(t, copy, what, part=None):
        by_hand(copy); broken(copy); lay = lies_in(copy)
        kept = w.home / "unreadable-copies"
        were = set(kept.iterdir()) if kept.exists() else set()
        before = len(w.places(t))
        hold.write_text("")
        def press():
            try:
                w.discard(t)
            except OSError:
                pass  # the Workroom it asked is gone
        asked = threading.Thread(target=press); asked.start()
        until(lambda: hold.read_text() == "waits", "the folder to be moved")
        h.kill(); asked.join(); hold.unlink()
        at, = set(kept.iterdir()) - were
        check(not copy.exists() and lies_in(at) == lay, f"{what}: Workroom is gone, and the folder is moved with all its files", str(at))
        w.look()
        named = w.places(t)
        check(named[before:] == [str(at)], f"{what}: the first look after the start says in the conversation where the folder is", str(named))
        said = [n for n in notes(h.task(t)) if str(at) in n]
        whose = "The task's folder for login was set aside " if part else "The task's folder was set aside "
        check(len(said) == 1 and said[0].startswith(whose) and "Workroom was stopped" in said[0], f"{what}: and whose it is, and why it is said late", str(said))
        check([d["folder"] for d in w.records(part or t)] == [str(at)], f"{what}: so does the record", str(w.records(part or t)))
        w.look()
        check(w.places(t) == named and len(w.records(part or t)) == 1, f"{what}: the next look says nothing more", str(w.places(t)))
        status, why = w.discard(t)
        last = notes(h.task(t))[-1]
        check(status == 200 and w.state(t) == "discarded" and (part or "worktree is removed" not in last), f"{what}: the task can still be discarded, and nothing says that the folder was removed", why or last)

    t, copy = w.task()
    cut(t, copy, "a task's own folder")
    at = (w.places(t) or ["nowhere"])[0]
    h.prompt(t, "say back")
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
    check(v["turns"][-1]["state"] == "done" and copy.is_dir() and any(n.startswith("Reopened.") and at in n for n in notes(v)), "and be taken up again, in a new copy", json.dumps(v["turns"][-1]))
    t, own = w.task(prompt="writenow a.txt a\nwritenow ../more/login/b.txt b", also=[login])
    part, copy = w.part(t)
    cut(t, copy, "a copy of another project", part)
    h.kill(signal.SIGTERM)


# fits: crates/worktree/src/lib.rs crates/worktree/src/commit.rs crates/worktree/src/tracking.rs crates/workroom/src/engine/chats.rs
# seconds: 10
def unreadable_copy_in_git(base, others):
    """Workroom's own folder lies in a repository of the person's, as in a home folder whose settings are kept in git. A
    task's folder that has lost its `.git` uses that one for nothing, and what else lies there goes into no commit."""
    around = new_repo(base / "home-in-git")
    (around / "own.txt").write_text("the person's, in no commit\n")
    stands = lambda: [git(around, *a) for a in (("log", "--format=%H", "--all"), ("diff", "--cached", "--name-only"))]
    before = stands()
    w = Copies(around, others, "uc-in-git")
    h = w.h
    t, copy = w.task()
    h.prompt(t, "writenow more.txt more\nsay begun\nwaitfor go")
    h.wait(t, lambda v: "begun" in says(v))
    gone(copy)  # while its agent works: no turn starts in one that is gone before
    h.go(t)
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
    said =" ".join(notes(v))
    check((copy / "more.txt").exists() and stands() == before, "the repository further up has no commit more, and nothing staged", json.dumps([before, stands()]))
    check("Not committed" in said, "and the conversation says that the work was not saved", said[:900])
    lay = lies_in(copy)
    status, why = w.discard(t)
    check(status == 200 and stands() == before, "Discard goes through, and leaves it alone too", why)
    w.is_aside(t, lay, "Discard, inside another repository")
    # The folder of the quick chats is Workroom's own, with its own repository.
    status, chat = h.call("POST", "/api/chats", {"title": "A chat", "prompt": "say hello there"})
    v = h.wait(chat["id"], lambda v: v["turns"] and idle(v)) if status == 200 else {}
    check(v != {} and any("hello there" in x for x in says(v)), "a quick chat begins there too", json.dumps(chat)[:300])
    check(stands() == before and (around / "h-uc-in-git" / "chats" / ".git").is_dir(), "in a repository of its own", json.dumps([before, stands()]))
    # A folder that only lies in a repository is refused as before, with the folder to add.
    (around / "deeper").mkdir()
    status, refused = h.call("POST", "/api/projects", {"path": str(around / "deeper"), "start_tracking": True})
    check(status == 400 and "is inside a repository" in refused["error"], "a folder inside a repository is still no project of its own", json.dumps(refused))
