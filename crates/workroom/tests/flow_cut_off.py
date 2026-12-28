"""The flow check's parts about a task's folder that was set aside and no longer reaches its project, each in a Workroom of
its own: `flow.py WORKROOM --only cut_off` runs the first alone. They share the class of flow_unreadable_copy.py, and what
is in flowlib.py."""
import json, os, pathlib, shutil, signal, stat, subprocess, tempfile, threading
from flow_agent_pause import notes
from flow_discard_again import nested, refused
from flow_held_nowhere import inner, plain_folder, two_projects
from flow_said_not_lost import piece
from flow_unreadable_copy import by_hand, Copies, gone
from flowlib import check, git, idle, until

CUT = "gitdir: /set-aside-by-workroom\n"
WAS = "Git commands no longer work there; what its .git file held is beside it, in .git-was."
APART = "its history is not in that folder"
BY_FILE = ("-c", "protocol.file.allow=always", "submodule", "--quiet")


def lay_of(folder):
    """Every file and folder in it but the `.git` at its top and what that held: its rights, size, time and number on the
    disk, and its bytes where it can be read."""
    lay = {}
    for f in folder.rglob("*"):
        rel, m = f.relative_to(folder), f.lstat()
        if rel.parts[0] not in (".git", ".git-was"):
            lay[str(rel)] = (m.st_mode, m.st_ino, m.st_mtime_ns, m.st_size) if not f.is_dir() else m.st_mode
            if stat.S_ISREG(m.st_mode) and m.st_mode & 0o400:
                lay[str(rel)] += (f.read_bytes(),)
    return lay


def typed(at, *args):
    """What a person gets who types git there: its code and all it says."""
    p = subprocess.run(["git", "-C", str(at), "-c", "user.name=p", "-c", "user.email=p@example.invalid", *args], capture_output=True, text=True)
    return p.returncode, p.stdout + p.stderr


def names(folder):
    """The git folder a copy's `.git` file names, and the one its project's worktrees share."""
    entry = pathlib.Path(folder, (folder / ".git").read_text().removeprefix("gitdir: ").strip())
    return entry, entry.parent.parent


def again(w, t, text="say back"):
    """Take the task up again, and wait for the end of its turn."""
    n = len(w.h.task(t)["turns"])
    w.h.prompt(t, text)
    return w.h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)


def set_aside(w, t, copies, what):
    """Two presses of Discard: the folder the conversation names then."""
    said = refused(w, t, copies, what)
    status, why = w.discard(t)
    check(status == 200 and w.state(t) == "discarded" and not copies[0].exists(), f"{what}: the second press goes through", why)
    return pathlib.Path((w.places(t) or ["/nowhere"])[-1]), said


def stop_at(w, hook, press):
    """Do `press` with Workroom held at a hook of its tests, stop it there, and start it again without the hook."""
    hold = w.base / f"{w.name}-hold"
    w.h.kill(signal.SIGTERM); w.h.env[hook] = str(hold); w.h.start()
    press(False)
    hold.write_text("")
    def pressed():
        try:
            press(True)
        except OSError:
            pass  # the Workroom it asked is gone
    asked = threading.Thread(target=pressed); asked.start()
    until(lambda: hold.read_text() == "waits", f"Workroom to stop at {hook}")
    w.h.kill(); asked.join(); hold.unlink(); del w.h.env[hook]


# fits: crates/worktree/src/cut_off.rs crates/worktree/src/worktrees.rs crates/workroom/src/engine/tidy.rs
# seconds: 25
def cut_off(base, others):
    """Git typed in a folder that was set aside changes nothing in the project, also once the task is taken up again and
    has a new folder. Every file in the old one stays as it was but its `.git`, whose content is kept beside it."""
    w = Copies(base, others, "co")

    def typed_there(t, copy, what):
        by_hand(copy); inner(copy)
        (copy / "shut.txt").write_text("nobody\n"); (copy / "shut.txt").chmod(0)
        link, (_, shared), lay = (copy / ".git").read_bytes(), names(copy), lay_of(copy)
        at, _ = set_aside(w, t, [copy], what)
        check(lay_of(at) == lay, f"{what}: every file is as it was, with its rights", str(sorted(set(lay.items()) ^ set(lay_of(at).items()), key=str))[:600])
        check((at / ".git").read_text() == CUT and (at / ".git-was").read_bytes() == link and any(str(at) in n and WAS in n for n in notes(w.h.task(t))),
              f"{what}: what its .git file held is beside it, and the note says so", str(notes(w.h.task(t))[-2:]))
        again(w, t)
        check(names(copy)[0] == pathlib.Path(link.decode().removeprefix("gitdir: ").strip()), f"{what}: taken up again, the new folder has the entry the old one named")
        look = lambda: (git(base, f"--git-dir={shared}", "for-each-ref"), git(copy, "status", "--porcelain"), git(copy, "ls-files", "--stage"), lay_of(copy))
        was = look()
        (at / "w-new.txt").write_text("by hand\n"); lay = lay_of(at)
        # By its name too: all at once git takes nothing in, for the file nobody may read.
        for args in (("status",), ("add", "-A"), ("add", "w-new.txt"), ("commit", "-m", "by hand"), ("log",), ("init",)):
            code, said = typed(at, *args)
            check(code == 128, f"{what}: git {' '.join(args[:2])} there fails", said)
        typed(shared, "worktree", "repair", str(at))
        check(typed(at, "status")[0] == 128, f"{what}: git worktree repair, typed in the project, doesn't join it again")
        check(look() == was and lay_of(at) == lay, f"{what}: the project's branches, the new folder and the old one are as they were")
        check(typed(at / "own", "log", "--format=%s") == (0, "inner work\n") and typed(at / "own", "status", "--porcelain") == (0, ""), f"{what}: a repository of its own in it works as before")

    piece("a git project", lambda: typed_there(*w.task(), "a git project"))
    piece("a plain folder", lambda: typed_there(*w.task(plain_folder(w, "co-letters")[1]), "a plain folder"))

    def other_project():
        app, login = two_projects(w, "co")
        t, _ = w.task(app, prompt="writenow a.txt a\nwritenow ../more/login/b.txt b", also=[login])
        typed_there(t, w.part(t)[1], "a task's part in another project")
    piece("a task's part in another project", other_project)
    w.h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/tidy.rs crates/worktree/src/cut_off.rs
# seconds: 25
def cut_off_later(base, others):
    """Where Workroom was stopped right after the move, the first look after the start cuts the folder off, and tells of it
    once. So it does with one that an earlier version set aside, which it doesn't tell of again."""
    w = Copies(base, others, "cl")
    h, kept = w.h, w.home / "unreadable-copies"
    t, copy = w.task()
    inner(copy); link = (copy / ".git").read_text(); lay = lay_of(copy)
    stop_at(w, "WORKROOM_TEST_SLOW_ASIDE", lambda held: w.discard(t) if held else refused(w, t, [copy], "a folder to be set aside"))
    at, = kept.iterdir()
    check((at / ".git").read_text() == link and not copy.exists(), "stopped after the move, the folder still has its link")
    w.look()
    whole = lambda: ((at / ".git").read_text(), (at / ".git-was").read_text(), lay_of(at), w.places(t), len(w.records(t)))
    after = whole()
    check(after == (CUT, link, lay, [str(at)], 1), "the first look cuts it off, and the conversation and the record name it once", str(after)[:900])
    check(any("Workroom was stopped" in n and WAS in n for n in notes(h.task(t))), "and the note says where the old content is", str(notes(h.task(t))[-1:]))
    w.look()
    check(whole() == after, "the next look changes nothing", str(whole())[:900])

    # As an earlier version left it; one of a task nobody knows any more; and one that can't be cut off.
    (at / ".git-was").rename(at / ".git")
    other = kept / "t999-5"; other.mkdir(); (other / ".git").write_text(link)
    closed = kept / "t998-5"; closed.mkdir(); (closed / ".git").write_text(link); closed.chmod(0o500)
    w.look()
    check(whole() == after, "a folder an earlier version set aside is cut off at the next look, with no second note", str(whole())[:900])
    check((other / ".git").read_text() == CUT and (other / ".git-was").read_text() == link, "and so is one whose task is gone")
    check((closed / ".git").read_text() == link, "one that can't be cut off holds none of the others up")
    closed.chmod(0o700)
    h.kill(signal.SIGTERM)


def libraries(w, repo):
    """Submodules in the project, each from a repository beside it: `lib`, which has one in it, `deep/two` under another
    name, and `plain`, where nobody works."""
    w.base.joinpath(f"{w.name}-from").mkdir()
    made = {}
    for name in ("further", "lib", "two", "plain"):
        inner(made.setdefault("at", w.base / f"{w.name}-from"), name)
        if name == "lib":
            git(made["at"] / name, *BY_FILE, "add", str(made["at"] / "further.git"), "further"); git(made["at"] / name, "commit", "-q", "-m", "further")
        git(made["at"], "clone", "-q", "--bare", name, f"{name}.git")
    for name, at in (("lib", "lib"), ("other-name", "deep/two"), ("plain", "plain")):
        git(repo, *BY_FILE, "add", "--name", name, str(made["at"] / f"{at.rsplit('/')[-1]}.git"), at)
    git(repo, "commit", "-q", "-m", "libraries")


def with_commits(w, folders, project=None):
    """A task whose folder has its submodules, with a commit on no branch in each of `folders`."""
    t, copy = w.task(project)
    git(copy, *BY_FILE, "update", "--init", "--recursive")
    for folder in folders:
        (copy / folder / "new.txt").write_text("new\n"); git(copy / folder, "add", "new.txt"); git(copy / folder, "commit", "-q", "-m", f"new in {folder}")
    return t, copy


ALL = ("lib/further", "lib", "deep/two")


def has_commits(at, what, folders=ALL):
    said = {f: typed(at / f, "log", "-1", "--format=%s") for f in folders}
    check(said == {f: (0, f"new in {f}\n") for f in folders}, f"{what}: git log in each submodule shows its commit", str(said))


# fits: crates/worktree/src/cut_off.rs crates/worktree/src/held_nowhere.rs crates/workroom/src/engine/discard_keeps.rs
# seconds: 35
def cut_off_submodules(base, others):
    """The history of each submodule is moved into its folder before a task's folder is set aside. Where Workroom is stopped
    after that, the folder is in use as before, and no agent is handed any of it."""
    w = Copies(base, others, "cs")
    h = w.h
    libraries(w, w.repo)

    def moved():
        t, copy = with_commits(w, ALL)
        entry, shared = names(copy)
        at, said = set_aside(w, t, [copy], "submodules with commits of their own")
        check(all(f"the folder '{f}' is a git repository of its own with" in said for f in ("lib", "deep/two")) and APART not in said, "each is named, and nothing is said of a history elsewhere", said)
        has_commits(at, "set aside")
        check(typed(at / "plain", "status", "--porcelain") == (0, "") and typed(at / "deep/two", "status", "--porcelain") == (0, ""), "and in one with no work of its own git works too")
        check(not entry.exists() and not (shared / "workroom-submodules").exists() and "in these submodules" not in " ".join(notes(h.task(t))), "nothing of them is left in the project")
        again(w, t)
        git(copy, *BY_FILE, "update", "--init", "--recursive")
        look = lambda: [git(copy / f, "rev-parse", "HEAD") + git(copy / f, "status", "--porcelain") for f in (*ALL, "plain")] + [git(copy, "status", "--porcelain")]
        was = look()
        for f in (*ALL, "plain"):
            check(typed(at / f, "commit", "--allow-empty", "-m", "by hand")[0] == 0, f"a commit typed in the old {f}")
        check(look() == was, "taken up again with its submodules, the new folder sees none of that", str(was))
    piece("submodules", moved)

    def unread():
        for named in (True, False):
            t, copy = with_commits(w, ALL)
            what = "a folder git can't read" + ("" if named else ", stopped before with the settings taken out")
            entry, shared = names(copy)
            if not named:
                for m in ("lib", "other-name"):
                    git(base, "config", "-f", str(entry / "modules" / m / "config"), "--unset", "core.worktree")
            gone(copy)
            status, said = w.discard(t)
            at = pathlib.Path((w.places(t) or ["/nowhere"])[-1])
            check(status == 200 and (at / "lib").is_dir(), f"{what}: it is set aside", said)
            has_commits(at, what, ALL if named else ("lib/further", "lib"))
            # One whose name is not its folder can't be found then: its history stays with the project.
            stays, note = shared / "workroom-submodules" / at.name, " ".join(notes(h.task(t)))
            if named:
                check(not stays.exists() and "in these submodules" not in note, f"{what}: nothing stays with the project")
            else:
                check(f"What was committed in these submodules is not in it, but in {stays}: other-name." in note and typed(stays / "other-name", "log", "-1", "--format=%s") == (0, "new in deep/two\n"),
                      f"{what}: the one that can't be found is with the project, and the note says where", note[-900:])
            git(w.repo, "worktree", "prune")
            v = again(w, t, "writenow back.txt back")
            check(v["turns"][-1]["state"] == "done" and (copy / "back.txt").exists() and (named or stays.is_dir()), f"{what}: the task is taken up again")
    piece("a folder git can't read", unread)

    def stopped():
        t, copy = with_commits(w, ALL)
        entry, _ = names(copy)
        stop_at(w, "WORKROOM_TEST_SLOW_HISTORIES", lambda held: w.discard(t) if held else refused(w, t, [copy], "a folder in use"))
        h.start()
        check(copy.is_dir() and (copy / "lib" / ".git" / "HEAD").is_file() and w.state(t) == "idle", "stopped before the folder was moved, the histories are in it, and it is in use")
        has_commits(copy, "in use")
        # What a stop between the swap and its end leaves there: the link file.
        (entry / "modules" / "lib").write_text("gitdir: ../../nowhere\n")
        v = again(w, t, "writenow more.txt more")
        work = h.home / "sessions" / f"s{v['turns'][-1]['session_id']}" / "work"
        handed = [str(f.relative_to(work)) for f in work.rglob("*") if f.relative_to(work).parts[0] != ".git"]
        check("lib/new.txt" in handed and not [f for f in handed if {".git", "objects", "HEAD"} & set(f.split("/"))], "a turn: the agent is handed the submodules' files and nothing of their histories", str(handed)[:900])
        tree = git(copy, "ls-tree", "-r", "HEAD")
        check(git(copy, "show", "HEAD:more.txt") == "more\n" and all(f"160000 commit {git(copy / f, 'rev-parse', 'HEAD').strip()}\t{f}\n" in tree for f in ("lib", "deep/two")) and ".git/" not in tree and git(copy / "deep/two", "status", "--porcelain") == "" and git(copy / "lib", "status", "--porcelain") == " M further\n",
              "its commit has the links and nothing of the histories, and a submodule sees only the new commit of the one in it", tree)
        (w.repo / "newer.txt").write_text("x\n"); git(w.repo, "add", "newer.txt"); git(w.repo, "commit", "-q", "-m", "newer")
        h.ok("POST", f"/api/tasks/{t}/update")
        check((copy / "newer.txt").exists(), "an Update brings the newest in")
        git(w.repo, "worktree", "prune")
        at, _ = set_aside(w, t, [copy], "the next Discard after that")
        has_commits(at, "in the end")
        again(w, t)

        t, copy = with_commits(w, ("lib",))
        stop_at(w, "WORKROOM_TEST_SLOW_HISTORIES", lambda held: w.discard(t) if held else refused(w, t, [copy], "one to be finished"))
        h.start()
        status, said = h.finish(t)
        check(status == 200 and (w.repo / f"w{w.made}.txt").exists() and copy.is_dir() and "the folder 'lib' is a git repository of its own with commits" in " ".join(notes(h.task(t))), "a Finish brings the work in and leaves the folder for the submodule", json.dumps(said))
        has_commits(copy, "after the Finish", ("lib",))
    piece("stopped before the move", stopped)

    def cant_move():
        t, copy = with_commits(w, ("lib",))
        gone(copy); copy.chmod(0o500)
        status, said = w.discard(t)
        copy.chmod(0o700)
        check(status == 409 and str(copy) in said and w.state(t) == "idle", "a folder that can't be moved stays, and it is said why", said)
        has_commits(copy, "and the histories are there", ("lib",))
    piece("a move that fails", cant_move)
    h.kill(signal.SIGTERM)


# fits: crates/worktree/src/cut_off.rs crates/workroom/src/engine/discard_keeps.rs crates/workroom/src/engine/tidy.rs
# seconds: 30
def cut_off_other_disk(base, others):
    """With the project on another disk a submodule's history can't be moved: with work of its own the Discard is refused at
    each press, until that is pushed. In a folder git can't read it is kept in the project, and the note says where."""
    w = Copies(base, others, "cd")
    h = w.h
    disk = next((d for d in map(pathlib.Path, ("/dev/shm", "/tmp")) if d.is_dir() and os.access(d, os.W_OK) and d.stat().st_dev != w.home.stat().st_dev), None)
    if disk is None:
        print("note   this machine has no second disk to write to: a project on another disk was not tried", flush=True)
        h.kill(signal.SIGTERM)
        return
    there = pathlib.Path(tempfile.mkdtemp(dir=disk))
    try:
        repo = there / "repo"
        git(there, "clone", "-q", str(w.repo), "repo"); libraries(w, repo)
        p = h.ok("POST", "/api/projects", {"path": str(repo), "name": "elsewhere"})["id"]

        def pushed():
            t, copy = with_commits(w, ("lib", "deep/two"), p)
            for press in ("first", "second"):
                said = refused(w, t, [copy], f"on another disk, the {press} press", "Commit and push what is in each repository named here, or, if nobody needs it, take its folder out.")
                check(all(f"the folder '{f}' is a git repository" in said for f in ("lib", "deep/two")) and said.count(f"{APART} and can't be moved there: the project is on another disk") == 2 and "set aside" not in said, "it says why, of each", said)
            has_commits(copy, "and nothing is changed", ("lib", "deep/two"))
            for f in ("lib", "deep/two"):
                git(copy / f, "push", "-q", "origin", "HEAD:refs/heads/new")
            status, said = w.discard(t)
            check(status == 200 and not copy.exists() and not w.places(t), "pushed, the next press goes through", said)
        piece("commits of its own", pushed)

        def no_work():
            t, copy = with_commits(w, (), p)
            nested(copy)
            link = (copy / "plain" / ".git").read_text()
            at, _ = set_aside(w, t, [copy], "another reason, and submodules with no work of their own")
            check((at / "plain" / ".git").read_text() == CUT and (at / "plain" / ".git-was").read_text() == link and typed(at / "lib" / "further", "status")[0] == 128, "each submodule is cut off as the folder is, what its .git file held beside it")
            check("in these submodules" not in " ".join(notes(h.task(t))) and not (repo / ".git" / "workroom-submodules").exists(), "and nothing is said of its commits")
        piece("no work of its own", no_work)

        def unread():
            t, copy = with_commits(w, ALL, p)
            entry, shared = names(copy)
            gone(copy)
            status, said = w.discard(t)
            at = pathlib.Path((w.places(t) or ["/nowhere"])[-1])
            stays, note = shared / "workroom-submodules" / at.name, " ".join(notes(h.task(t)))
            check(status == 200 and f"is not in it, but in {stays}: " in note and all(n in note for n in ("lib/further", "other-name")), "a folder git can't read: it is set aside, and the note says where the commits are", said + note[-900:])
            read = {m: typed(stays / m, "log", "-1", "--format=%s")[1] for m in ("lib", "lib/modules/further", "other-name")}
            check(read == {"lib": "new in lib\n", "lib/modules/further": "new in lib/further\n", "other-name": "new in deep/two\n"} and not entry.exists(), "there git log shows them, and the entry is gone", str(read))
            check(typed(at / "lib", "commit", "--allow-empty", "-m", "by hand")[0] == 128, "and the submodules in the folder are cut off")
            v = again(w, t, "writenow back.txt back")
            w.look()
            check(v["turns"][-1]["state"] == "done" and (copy / "back.txt").exists() and (stays / "lib" / "HEAD").is_file(), "the task is taken up again, and after another start they are still there")
        piece("a folder git can't read", unread)
        h.kill(signal.SIGTERM)
    finally:
        shutil.rmtree(there, ignore_errors=True)
