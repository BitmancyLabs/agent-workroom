"""The flow check's parts about a Discard pressed again where a task's work can't be saved, each in a Workroom of its own:
`flow.py WORKROOM --only discard_again` runs the first alone. They share the class of flow_unreadable_copy.py, and what is
in flowlib.py."""
import json, pathlib, shutil, signal, sqlite3, stat
from flow_agent_pause import notes
from flow_said_not_lost import piece
from flow_unreadable_copy import by_hand, Copies, lies_in
from flowlib import check, git, idle, new_repo, until


def nested(copy, name="own-repo"):
    """A git repository of its own with no commits: git can't add it."""
    (copy / name).mkdir(); (copy / name / "in.txt").write_text("in\n"); git(copy / name, "init", "-q")


def shut_file(copy):
    (copy / "shut.txt").write_text("nobody\n"); (copy / "shut.txt").chmod(0)


def shut_folder(copy):
    """Beside a new file in a new folder: git warns of the closed one, and would save the rest."""
    (copy / "new" / "shut").mkdir(parents=True); (copy / "new" / "a.txt").write_text("a\n")
    (copy / "new" / "shut" / "in.txt").write_text("in\n"); (copy / "new" / "shut").chmod(0)


def index(copy):
    pathlib.Path(copy, git(copy, "rev-parse", "--git-path", "index").strip()).write_bytes(b"no index")


NAMED = {nested: "'own-repo/'", shut_file: "shut.txt", shut_folder: "the folder 'new/shut' can't be read (Permission denied)", index: "index"}


def opened(at):
    """What was shut has no rights still; then all of it can be read."""
    for f, mode in ((at / "shut.txt", 0o600), (at / "new" / "shut", 0o700)):
        if f.exists():
            check(stat.S_IMODE(f.stat().st_mode) == 0, f"{f.name}: moved with its rights as they were")
            f.chmod(mode)
    return lies_in(at)


def refused(w, t, copies, what, next="iscard the task again and "):
    """The next Discard is refused, names each folder, says what comes next, and changes nothing."""
    def look():
        files = {str(f) for c in copies for f in c.rglob("*")}
        return files | {git(c, "rev-parse", "HEAD") for c in copies} | {f"{len(w.h.task(t)['events'])} events", w.state(t), str(w.places(t))}
    was = look()
    status, said = w.discard(t)
    now = look()
    check(status == 409 and all(f"The task's folder is {c}." in said for c in copies) and next in said and now == was, f"{what}: refused, with the folder's name, and nothing changed", f"{status} {said} Before alone: {sorted(was - now)}, after alone: {sorted(now - was)}"[:1500])
    return said


# fits: crates/workroom/src/engine/discard_keeps.rs crates/workroom/src/engine/tasks.rs crates/workroom/src/engine/tidy.rs crates/worktree/src/lib.rs
# seconds: 45
def discard_again(base, others):
    """A Discard that can't save the work is refused, names the folder and says what the next press does. Pressed again with
    the same thing in the way, the folder is set aside with every file in it, and the task is discarded."""
    w = Copies(base, others, "da")
    h = w.h

    def same_again():
        for how, named in NAMED.items():
            t, copy = w.task()
            by_hand(copy); how(copy)
            branch, what = h.task(t)["task"]["branch"], f"work that can't be saved ({how.__name__})"
            tip = git(w.repo, "rev-parse", branch)
            said = refused(w, t, [copy], what)
            check(named in said and said.endswith("that folder is set aside with everything in it, and the task is discarded."), f"{what}: the reason is said, and what the next press does", said)
            status, said = w.discard(t)
            check(status == 200 and w.state(t) == "discarded" and not copy.exists() and len(w.places(t)) == 1, f"{what}: the second press goes through", said)
            at = pathlib.Path(w.places(t)[0])
            lay = opened(at)
            mine = {nested: ("own-repo/in.txt", b"in\n"), shut_file: ("shut.txt", b"nobody\n"), shut_folder: ("new/shut/in.txt", b"in\n"), index: ("raw.bin", bytes(range(256)))}[how]
            check(lay.get(mine[0]) == mine[1] and lay["raw.bin"] == bytes(range(256)) and lay[".env"] == b"TOKEN=mine\n" and lay["deep/er/own.txt"] == b"nowhere else\n",
                  f"{what}: every file is there, byte for byte", str(sorted(lay)))
            w.is_aside(t, lay, what)
            check(any("could not be saved: " in n and named in n and str(at) in n for n in notes(h.task(t))) and named in w.records(t)[-1]["why"],
                  f"{what}: the conversation and the record say why", str(notes(h.task(t))[-2:]))
            check(git(w.repo, "rev-parse", branch) == tip, f"{what}: the branch is as it was")
        h.prompt(t, "say back")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        own = f"w{w.made}.txt"
        check(any(n.startswith("Reopened.") and str(at) in n for n in notes(v)) and git(copy, "rev-parse", "HEAD") == tip and (copy / own).read_text() == "work\n" and not (copy / "raw.bin").exists() and lies_in(at) == lay,
              "taken up again, the branch is back with what was saved before, and the person is told where the folder is", str(notes(v)[-3:]))
    piece("the same thing in the way", same_again)

    def saved_after_all():
        t, copy = w.task()
        shut_folder(copy)
        refused(w, t, [copy], "a folder nobody may read")
        (copy / "new" / "shut").chmod(0o700)
        branch = h.task(t)["task"]["branch"]
        status, said = w.discard(t)
        check(status == 200 and git(w.repo, "show", f"{branch}:new/shut/in.txt") == "in\n" and not w.places(t), "with its rights back, the second press saves the work on the branch and sets nothing aside", said)
        t, copy = w.task()
        (copy / "own.txt").write_text("own\n")
        lock = pathlib.Path(copy, git(copy, "rev-parse", "--git-path", "index.lock").strip()); lock.write_text("")
        said = refused(w, t, [copy], "a git that is still at work")
        check("index.lock" in said and ".." not in said.replace("...", ""), "its reason ends in one full stop", said)
        lock.unlink()
        branch = h.task(t)["task"]["branch"]
        status, said = w.discard(t)
        check(status == 200 and git(w.repo, "show", f"{branch}:own.txt") == "own\n" and not w.places(t), "once that git is gone, the work is saved as ever", said)
        # What the ignore rules leave out goes with the copy, as before, and a turn ends as before.
        t, copy = w.task()
        (w.repo / ".git" / "info" / "exclude").write_text("ignored/\n")
        (copy / "ignored").mkdir(); (copy / "ignored" / "x").write_text("x"); (copy / "ignored").chmod(0)
        status, said = w.discard(t)
        check(status == 200 and not w.places(t) and not copy.exists(), "a folder the ignore rules leave out holds nothing back", said)
    piece("the reason went away", saved_after_all)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/discard_keeps.rs crates/workroom/src/engine/tries.rs
# seconds: 45
def discard_again_is_first(base, others):
    """A press counts as a first one again after another reason, a turn or a restart, a full disk is refused each time, and
    Workroom's own tries set nothing aside. Copies in several projects are named in one refusal."""
    clock = base / "df-clock"
    clock.write_text("0\n")  # its clock is looked at every second
    w = Copies(base, others, "df")
    h = w.h

    def not_the_same():
        t, copy = w.task()
        nested(copy, "1")
        refused(w, t, [copy], "a first press")
        (copy / "1").rename(copy / "2")
        check("'2/'" in refused(w, t, [copy], "another folder in the way, by its number only"), "and that one is named")
        h.kill(signal.SIGTERM); h.start()
        refused(w, t, [copy], "the first press after a restart")
        (copy / "2").rename(base / "df-away")
        h.prompt(t, "writenow more.txt more"); h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        (base / "df-away").rename(copy / "2")
        refused(w, t, [copy], "the first press after another turn")
        status, said = w.discard(t)
        check(status == 200 and (pathlib.Path(w.places(t)[-1]) / "2" / "in.txt").exists(), "and the one after that goes through", said)
    piece("another thing in the way", not_the_same)

    def full():
        t, copy = w.task()
        nested(copy); lay = lies_in(copy)
        refused(w, t, [copy], "with room")
        h.kill(signal.SIGTERM); h.env["WORKROOM_TEST_FREE_BYTES"] = "0"; h.start()
        for press in ("first", "second"):
            said = refused(w, t, [copy], f"a full disk, the {press} press", "Make room, then discard the task again.")
            check("there is no room left on the disk" in said and "set aside" not in said and lies_in(copy) == lay, f"a full disk, the {press} press: room is what is missing", said)
        h.kill(signal.SIGTERM); del h.env["WORKROOM_TEST_FREE_BYTES"]; h.start()
        refused(w, t, [copy], "with room again, the next press")
    piece("a full disk", full)

    def in_two_projects():
        login = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-df-login")), "name": "login"})["id"]
        app = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-df-app")), "name": "app"})["id"]
        h.ok("POST", f"/api/projects/{app}/together", {"projects": [login]})
        t, own = w.task(app, prompt="writenow a.txt a\nwritenow ../more/login/b.txt b", also=[login])
        part, there = w.part(t)
        nested(there)
        said = refused(w, t, [there], "another project's copy")
        check("the work not saved yet in login could not be saved" in said and " in app " not in said, "only the project whose copy can't be saved is named", said)
        shut_folder(own)
        said = refused(w, t, [own, there], "the task's own copy too")
        check(all(x in said for x in ("not saved yet in app could not be saved: the folder 'new/shut'", "not saved yet in login could not be saved: ", "'own-repo/'", "those folders are set aside")),
              "both are named in one refusal, each with its project and its own reason", said)
        status, said = w.discard(t)
        places = [pathlib.Path(p) for p in w.places(t)]
        check(status == 200 and w.state(t) == "discarded" and len(places) == 2 and not own.exists() and not there.exists(), "the second press is enough for both", said or str(places))
        for at in places:
            opened(at)
        check((places[0] / "new" / "shut" / "in.txt").exists() and (places[1] / "own-repo" / "in.txt").exists() and len(w.records(t)) == len(w.records(part)) == 1, "each copy is in a folder of its own, with its files", str(places))
    piece("copies in two projects", in_two_projects)

    def not_chosen():
        h.kill(signal.SIGTERM); h.env["WORKROOM_TEST_CLOCK_FILE"] = str(clock); h.start()
        at = f"/api/projects/{w.p}/tries"
        made = h.ok("POST", at, {"title": "Same work", "prompt": "writenow a.txt x", "mode": "accept-edits", "attempts": [{}, {}]})
        a, b = [x["task"] for x in made["attempts"]]
        h.ok("POST", f"{at}/{made['id']}/start")
        for t in (a, b):
            v = h.wait(t, lambda v: idle(v) and v["turns"])
        copy = pathlib.Path(v["task"]["worktree"])
        nested(copy)
        # Each try to save makes git's lock beside the copy's index, and takes it away.
        beside = pathlib.Path(copy, git(copy, "rev-parse", "--git-path", "index").strip()).parent
        looks = lambda: beside.stat().st_mtime_ns
        h.ok("POST", f"{at}/{made['id']}/keep", {"task": a})
        for n in range(3):
            was = looks()
            until(lambda: looks() != was, f"try {n + 1} of Workroom's own to discard the attempt")
        check(copy.is_dir() and (copy / "own-repo" / "in.txt").exists() and w.state(b) != "discarded" and not w.places(b), "an attempt that was not chosen is still there after three tries of Workroom's own", w.state(b))
        refused(w, b, [copy], "the person's first press on it")
        status, said = w.discard(b)
        check(status == 200 and w.state(b) == "discarded" and (pathlib.Path(w.places(b)[-1]) / "own-repo" / "in.txt").exists(), "and the person's second sets it aside", said)
    piece("an attempt that was not chosen", not_chosen)
    h.kill(signal.SIGTERM)
