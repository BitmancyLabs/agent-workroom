"""The flow check's parts about work in a task's folder that no commit holds, each in a Workroom of its own: `flow.py WORKROOM
--only held_nowhere` runs the first alone. They share the class of flow_unreadable_copy.py, and what is in flowlib.py."""
import json, os, pathlib, signal, subprocess
from flow_agent_pause import notes
from flow_discard_again import refused
from flow_said_not_lost import piece
from flow_unreadable_copy import Copies, lies_in
from flowlib import check, git, idle, new_repo, until

COMMITS = "is a git repository of its own with commits that are nowhere else"
APART = "its history is not in that folder"
CLOSED = "the folder 'shut' can't be read (Permission denied)"
LINK = "The project has only a link to such a repository."


def inner(copy, name="own"):
    """A git repository of its own with one commit, made by hand."""
    at = copy / name
    at.mkdir(exist_ok=True); (at / "in.txt").write_text("in\n")
    git(at, "init", "-q", "-b", "main"); git(at, "add", "-A"); git(at, "commit", "-q", "-m", "inner work")
    return at


def shut(copy):
    (copy / "shut").mkdir(); (copy / "shut" / "in.txt").write_text("in\n"); (copy / "shut").chmod(0)


def turn(w, t, file):
    """A turn whose end commits what is in the folder."""
    n = len(w.h.task(t)["turns"])
    w.h.prompt(t, f"writenow {file} more")
    w.h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)


def whole(copy):
    """Each file, those of the repositories in it too."""
    return {str(f.relative_to(copy)): f.read_bytes() for f in copy.rglob("*") if f.is_file()}


def plain_folder(w, name):
    folder = w.base / name; folder.mkdir(); (folder / "a.txt").write_text("one\n")
    return folder, w.h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]


def two_projects(w, name):
    login, app = (w.h.ok("POST", "/api/projects", {"path": str(new_repo(w.base / f"repo-{name}-{n}")), "name": n})["id"] for n in ("login", "app"))
    w.h.ok("POST", f"/api/projects/{app}/together", {"projects": [login]})
    return app, login


# fits: crates/worktree/src/held_nowhere.rs crates/workroom/src/engine/discard_keeps.rs
# seconds: 35
def held_nowhere(base, others):
    """A Discard that would take a repository's own commits with it is refused, names the folder and why, and changes nothing.
    The second press sets the folder aside whole, a submodule with its history too (more of that: flow_cut_off.py)."""
    w = Copies(base, others, "hn")
    h = w.h

    def both_presses(t, copies, at, what):
        said = refused(w, t, [copies], what)
        check(f"the folder '{at}' {COMMITS}" in said, f"{what}: the folder in it is named, and why", said)
        lay = lies_in(copies)
        status, said = w.discard(t)
        aside = pathlib.Path((w.places(t) or ["/nowhere"])[-1])
        check(status == 200 and w.state(t) == "discarded" and not copies.exists() and lies_in(aside) == lay, f"{what}: the second press sets it aside with every file", said)
        check(git(aside / at, "log", "--format=%s").strip() == "inner work" and git(aside / at, "status", "--porcelain") == "", f"{what}: and with that repository's history")

    def git_project():
        t, copy = w.task()
        inner(copy)
        both_presses(t, copy, "own", "a repository that no turn took in")
        t, copy = w.task()
        inner(copy); turn(w, t, "more.txt")
        check(git(copy, "status", "--porcelain") == "" and git(copy, "ls-tree", "HEAD", "own").startswith("160000 "), "a turn takes it in as a link, and git reports nothing")
        both_presses(t, copy, "own", "a repository the task's commits link to")
        t, copy = w.task(prompt="writenow lib/in.txt in")
        inner(copy, "lib")
        both_presses(t, copy, "lib", "a repository made around files the task has")
    piece("a git project", git_project)

    def elsewhere():
        folder, p = plain_folder(w, "hn-letters")
        t, copy = w.task(p)
        inner(copy)
        both_presses(t, copy, "own", "a plain folder's task")
        app, login = two_projects(w, "hn")
        t, own = w.task(app, prompt="writenow a.txt a\nwritenow ../more/login/b.txt b", also=[login])
        part, there = w.part(t)
        inner(there)
        both_presses(t, there, "own", "another project's copy")
        check(not own.exists(), "and the task's own copy goes as ever")
    piece("a plain folder, and another project's copy", elsewhere)

    def submodule():
        lib = base / "hn-lib"; lib.mkdir(); inner(base, "hn-lib"); git(base, "clone", "-q", "--bare", "hn-lib", "hn-lib.git")
        by_file = ("-c", "protocol.file.allow=always", "submodule", "--quiet")
        git(w.repo, *by_file, "add", str(base / "hn-lib.git"), "lib"); git(w.repo, "commit", "-q", "-m", "lib")
        t, copy = w.task()
        git(copy, *by_file, "update", "--init")
        status, said = w.discard(t)
        check(status == 200 and not copy.exists() and not w.places(t), "a submodule at the commit its remote has holds nothing back", said)
        def with_commit():
            t, copy = w.task()
            git(copy, *by_file, "update", "--init")
            # On no branch, as the update leaves it. Named after the task: the same commit made twice in one second is one, and
            # the first is online by the time of the second.
            (copy / "lib" / "new.txt").write_text("new\n"); git(copy / "lib", "add", "-A"); git(copy / "lib", "commit", "-q", "-m", f"new {t}")
            said = refused(w, t, [copy], "a submodule with a commit of its own")
            check(f"the folder 'lib' {COMMITS}. " in said and APART not in said, "it says why", said)
            return t, copy
        t, copy = with_commit()
        status, said = w.discard(t)
        at = pathlib.Path((w.places(t) or ["/nowhere"])[-1])
        check(status == 200 and not copy.exists() and git(at / "lib", "log", "-1", "--format=%s") == f"new {t}\n", "pressed again, it is set aside with its history", said)
        t, copy = with_commit()
        git(copy / "lib", "push", "-q", "origin", "HEAD:refs/heads/new")
        status, said = w.discard(t)
        check(status == 200 and not copy.exists() and git(base / "hn-lib.git", "show", "new:new.txt") == "new\n", "its commit pushed, the next press goes through", said)
        t, copy = with_commit()
        (copy / "lib").rename(base / "hn-taken-out")
        status, said = w.discard(t)
        check(status == 200 and not copy.exists(), "and so it does with the folder taken out", said)
    piece("a submodule", submodule)

    t, copy = w.task()
    (w.repo / ".git" / "info" / "exclude").write_text("ignored/\n")
    (copy / "ignored").mkdir(); inner(copy / "ignored")
    status, said = w.discard(t)
    check(status == 200 and not copy.exists() and not w.places(t), "one the ignore rules leave out holds nothing back, as before", said)
    h.kill(signal.SIGTERM)


# fits: crates/worktree/src/held_nowhere.rs crates/workroom/src/engine/tidy.rs crates/workroom/src/engine/finish_parts.rs crates/workroom/src/engine/done.rs crates/workroom/src/engine/disk_room.rs
# seconds: 45
def held_nowhere_finish(base, others):
    """A Finish brings the work in as ever, and the copy stays where a folder in it is in no commit: the note names it and
    why. The later looks leave it alone too, until the person has taken that folder out."""
    w = Copies(base, others, "hf")
    h = w.h
    stay = {}

    def stays(t, copy, why, what, link=False):
        lay, said = whole(copy), " ".join(notes(h.task(t))[-2:])
        check(why in said and (LINK in said) == link, f"{what}: the note names the folder and why", said)
        stay[what] = (copy, lay)

    def finished(t, work, what):
        status, said = h.finish(t)
        check(status == 200 and work.exists(), f"{what}: the work is in the project", json.dumps(said))

    def git_project():
        t, copy = w.task()
        inner(copy); turn(w, t, "linked.txt")
        finished(t, w.repo / "linked.txt", "a repository taken in as a link")
        stays(t, copy, f"Its worktree stays: the folder 'own' {COMMITS}. {LINK}", "a repository taken in as a link", link=True)
        stay["out"] = t, copy
        t, copy = w.task()
        inner(copy, "other")
        finished(t, w.repo / f"w{w.made}.txt", "a repository no turn took in")
        stays(t, copy, f"Its worktree stays: the folder 'other' {COMMITS}.", "a repository no turn took in")
        check(git(w.repo, "ls-tree", "main", "other") == "", "and the project has not even a link to that one, so none is told of")
        t, copy = w.task(prompt="writenow lib/in.txt in")
        inner(copy, "lib")
        finished(t, w.repo / "lib" / "in.txt", "a repository around the task's files")
        stays(t, copy, f"Its worktree stays: the folder 'lib' {COMMITS}.", "a repository around the task's files")
        t, copy = w.task()
        shut(copy)
        finished(t, w.repo / f"w{w.made}.txt", "a closed folder")
        stays(t, copy, f"Its worktree stays: {CLOSED}.", "a closed folder")
        t, copy = w.task(prompt="say nothing changed")
        shut(copy)
        status, said = h.finish(t)
        check(status == 200 and w.state(t) == "done", "a task that changed nothing is closed", json.dumps(said))
        stays(t, copy, f"stays, at {copy}: {CLOSED}.", "a task that changed nothing")
    piece("a git project", git_project)

    def elsewhere():
        folder, p = plain_folder(w, "hf-letters")
        for how, why in ((inner, f"the folder 'own' {COMMITS}."), (shut, f"{CLOSED}.")):
            t, copy = w.task(p)
            how(copy)
            finished(t, folder / f"w{w.made}.txt", f"a plain folder ({how.__name__})")
            stays(t, copy, f"stays, at {copy}: {why}", f"a plain folder ({how.__name__})")
        app, login = two_projects(w, "hf")
        for wrote in (True, False):
            what = f"another project, {'with' if wrote else 'without'} work"
            t, own = w.task(app, prompt=f"writenow a{wrote}.txt a" + ("\nwritenow ../more/login/b.txt b" if wrote else ""), also=[login])
            _, there = w.part(t)
            shut(there)
            finished(t, base / "repo-hf-app" / f"a{wrote}.txt", what)
            until(lambda: CLOSED in " ".join(notes(h.task(t))), f"{what}: the note", 20)
            check(any("login" in n and CLOSED in n for n in notes(h.task(t))) and not own.exists(), f"{what}: the note names the project, the folder and why, and the task's own copy goes", str(notes(h.task(t))[-3:]))
            stay[what] = there, whole(there)
    piece("a plain folder, and another project's copy", elsewhere)

    def looks():
        t, linked = stay.pop("out")
        still = lambda when: check(all(whole(copy) == lay and any((copy / d).is_dir() for d in ("own", "other", "lib", "shut")) for copy, lay in stay.values()), f"{when}, every such copy is there with all its files", str([k for k, (c, lay) in stay.items() if not c.exists() or whole(c) != lay]))
        w.look()
        still("after the look that follows a start")
        clock = base / "hf-clock"; clock.write_text("0")
        h.env.update({"WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_MACHINE_FREE_DISK": "1", "WORKROOM_TEST_FREE_BYTES": str(50 << 20)})
        # A cache beside the repository, which that look moves out of a finished task's copy: so it is seen to have looked.
        (w.repo / ".git" / "info" / "exclude").write_text("__pycache__/\n")
        cache = linked / "__pycache__"; cache.mkdir(); (cache / "a.cpython-312.pyc").write_bytes(b"x")
        # Both looks go by the machine's own clock, and are made after each start.
        clock.write_text(str(3 * 24 * 3600))
        w.look()
        until(lambda: not cache.exists(), "the look at the room on the disk")
        still("with the disk short and the clock three days on")
        (linked / "own").rename(base / "hf-taken-out")
        w.look()
        check(not linked.exists() and any("Its worktree is removed" in n for n in notes(h.task(t))), "once the person took the folder out, the next look removes the copy", str(notes(h.task(t))[-1:]))
    piece("the later looks", looks)
    for copy, _ in stay.values():
        if (copy / "shut").exists():
            (copy / "shut").chmod(0o700)
            check((copy / "shut" / "in.txt").read_text() == "in\n", "what was in the closed folder is there")
    h.kill(signal.SIGTERM)


# fits: crates/worktree/src/held_nowhere.rs crates/worktree/src/lib.rs crates/worktree/src/left_out.rs
# seconds: 25
def held_nowhere_starts_nothing(base, others):
    """The settings of a repository in a task's folder may name programs. None is started: not by the page's list of changes,
    nor a turn's end, an Update, a Finish or a Discard."""
    w = Copies(base, others, "hs")
    h = w.h
    mark, program = base / "hs-mark", base / "hs-program"
    program.write_text(f"#!/bin/sh\necho x >> '{mark}'\ncat\n"); program.chmod(0o755)

    def quiet(what):
        check(not mark.exists(), f"{what}: nothing was started")

    def trap():
        t, copy = w.task(prompt="writenow .gitmodules [submodule \"own\"] path=own")
        own = inner(copy); turn(w, t, "linked.txt")
        (copy / ".gitmodules").write_text('[submodule "own"]\n\tpath = own\n\turl = x\n\tignore = none\n')
        for key in ("core.fsmonitor", "filter.x.clean"):
            git(own, "config", key, str(program))
        (own / ".gitattributes").write_text("* filter=x\n"); (own / "in.txt").write_text("IN\n")
        return t, copy

    t, copy = trap()
    git(copy, "status")
    check(mark.exists(), "a git that goes into the repository does start one"); mark.unlink()
    h.ok("GET", f"/api/tasks/{t}"); h.ok("GET", f"/api/tasks/{t}/diff")
    quiet("the list of changes")
    turn(w, t, "again.txt")
    check(git(copy, "show", "HEAD:again.txt") == "more\n", "a turn's work is committed")
    quiet("a turn's end")
    (w.repo / "new.txt").write_text("new\n"); git(w.repo, "add", "-A"); git(w.repo, "commit", "-q", "-m", "newer")
    h.ok("POST", f"/api/tasks/{t}/update")
    check((copy / "new.txt").exists(), "an Update brings the newest in")
    quiet("an Update")
    status, said = h.finish(t)
    named = "whose settings name programs, so nobody looked for unsaved work in it"
    check(status == 200 and (w.repo / "again.txt").exists() and copy.exists() and named in notes(h.task(t))[-1], "a Finish names the repository and leaves the copy", json.dumps(said) + str(notes(h.task(t))[-1:]))
    quiet("a Finish")
    t, copy = trap()
    check(named in refused(w, t, [copy], "a Discard"), "a Discard names it too")
    status, said = w.discard(t)
    check(status == 200 and len(w.places(t)) == 1, "and the second press sets the folder aside", said)
    quiet("a Discard")
    h.kill(signal.SIGTERM)


# fits: crates/worktree/src/held_nowhere.rs crates/workroom/src/engine/finish_pull.rs
# seconds: 12
def held_nowhere_online(base, others):
    """Finished through a pull request, the copy stays for such a repository too, and the note names it."""
    there = base / "ho-github"; (there / "bin").mkdir(parents=True)
    stand_in, gh = pathlib.Path(__file__).with_name("fake_gh_pulls.py"), there / "bin" / "gh"
    gh.write_text(f"#!/bin/sh\nexec python3 '{stand_in}' '{there}' gh \"$@\"\n"); gh.chmod(0o755)
    w = Copies(base, others, "ho")
    h, repo, url = w.h, w.repo, "https://github.com/acme/widget.git"
    git(base, "init", "-q", "--bare", "-b", "main", str(there / "online.git"))
    git(repo, "config", "user.name", "Pat"); git(repo, "config", "user.email", "pat@example.invalid")
    git(repo, "remote", "add", "origin", url); git(repo, "config", f"url.{there / 'online.git'}.insteadOf", url)
    git(repo, "push", "-q", "-u", "origin", "main")
    h.kill(signal.SIGTERM)
    h.env.update({"PATH": f"{there / 'bin'}:{os.environ['PATH']}", "WORKROOM_MACHINE_COMMANDS": "1", "WORKROOM_TEST_PULL_LOOK_MS": "200"}); h.start()
    h.ok("POST", f"/api/projects/{w.p}/finish-by", {"online": True})
    t, copy = w.task()
    inner(copy); turn(w, t, "linked.txt")
    standing = lambda: h.ok("GET", f"/api/tasks/{t}/status")["standing"]
    until(lambda: standing() == "ready", "the task to be ready")
    status, said = h.finish(t, online="acme/widget")
    until(lambda: standing() == "online", "the pull request to be open")
    pull = json.loads((there / "pulls.json").read_text())[0]["number"]
    subprocess.run(["python3", str(stand_in), str(there), "merge", str(pull), "squash", "ann"], check=True)
    h.wait(t, lambda v: v["task"]["state"] == "merged")
    said = " ".join(notes(h.task(t)))
    check((repo / "linked.txt").exists() and "was merged online" in said and f"the folder 'own' {COMMITS}. {LINK}" in said, "merged online, the work is in the project, and the note names the folder and why", said[-600:])
    check(git(copy / "own", "log", "--format=%s").strip() == "inner work", "and the copy is there with that repository's history")
    h.kill(signal.SIGTERM)
