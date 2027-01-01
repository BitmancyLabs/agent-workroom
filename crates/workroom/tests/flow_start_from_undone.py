"""The flow check's `start_from_undone` part, in a Workroom of its own: `flow.py WORKROOM --only start_from_undone` runs it
alone. Two tasks with a common beginning, one of which is finished and then taken out of the project again."""
import os, subprocess
from flow_finish_online import STAND_IN
from flow_start_from import begin, done, messages, then, there
from flowlib import answer_all, check, git, new_repo, Workroom


def said_by(folder, *args):
    return subprocess.run(["git", "-C", str(folder), *args], capture_output=True, text=True).stdout.strip()


def changed(h, task):
    """The files of a task's Changes."""
    return sorted(f["path"] for f in h.ok("GET", f"/api/tasks/{task}/diff")["files"])


def in_folder(folder):
    return sorted(p.name for p in folder.glob("*.txt"))


def is_in(h, task):
    status = h.goes_in(task)[0]
    h.wait(task, lambda v: v["task"]["state"] == "merged")
    return status == 200


def with_online(base, name):
    """A project whose main is sent to a copy online."""
    repo, online = new_repo(base / name), base / f"{name}.git"
    subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(online)], check=True)
    git(repo, "remote", "add", "origin", str(online))
    git(repo, "push", "-q", "-u", "origin", "main")
    return repo, online


def two(h, project, name, after=False):
    """Two tasks that both began with NAME-both.txt: the first, finished where `after`, and one begun from its second message."""
    first = h.new_task(project, f"writenow {name}-both.txt shared", title=f"Paint {name}", start=True)
    done(h, first)
    message = messages(then(h, first, f"writenow {name}-first.txt first"))[1]
    if after:
        is_in(h, first)
    other = begin(h, first, message, f"writenow {name}-other.txt other", title=f"Other {name}")
    done(h, other)
    return first, other


# seconds: 45
def start_from_undone(base, others):
    """What two tasks began with is counted as in the project only while it is there, and nothing of a turn goes online."""
    h = Workroom(base / "h-start-from-undone").start(); others.append(h)
    pushed(h, base)
    base_set_back(h, base)
    held_online(base, others)
    folder = base / "start-from-family"
    folder.mkdir()
    (folder / "menu.txt").write_text("soup\n")
    kept_undone(h, folder, h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"])


def held_online(base, others):
    """The finished work left main again, and the project's work goes in on GitHub by itself but for some files."""
    github = base / "start-from-github"; (github / "bin").mkdir(parents=True)
    gh = github / "bin" / "gh"
    gh.write_text(f"#!/bin/sh\nexec python3 '{STAND_IN}' '{github}' gh \"$@\"\n"); gh.chmod(0o755)
    repo, online = with_online(base, "repo-start-from-held")
    url = "https://github.com/acme/widget.git"
    git(repo, "remote", "set-url", "origin", url); git(repo, "config", f"url.{online}.insteadOf", url)
    (github / "online.git").symlink_to(online)
    h = Workroom(base / "h-start-from-held", {"PATH": f"{github / 'bin'}:{os.environ['PATH']}"}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    first, other = two(h, project, "held")
    is_in(h, first)
    git(repo, "reset", "-q", "--hard", "origin/main")
    (github / "state").write_text("BLOCKED")
    h.ok("POST", f"/api/projects/{project}/finish-by", {"online": True, "rules": True, "hold": "held-both.txt"})
    goes = h.ok("GET", f"/api/tasks/{other}/diff")["online"]
    check(goes["held"] == "held-both.txt" and not goes["rules"], "a file that a person merges is held, also where both tasks began with it", str(goes))


def pushed(h, base):
    """The branch of a task whose twin is finished: one commit, on one of the project's own."""
    repo, online = with_online(base, "repo-start-from-pushed")
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    first = h.new_task(project, "writenow one.txt first\nwritenow scratch.txt a private thing", title="Paint", start=True)
    done(h, first)
    h.prompt(first, "bash rm scratch.txt"); answer_all(h, first); v = done(h, first)
    other = begin(h, first, messages(v)[1], "writenow three.txt third", title="Other")
    done(h, other)
    h.prompt(other, "bash rm scratch.txt"); answer_all(h, other); done(h, other)
    check(is_in(h, first) and "one.txt" not in changed(h, other), "one of two is finished", str(changed(h, other)))
    git(repo, "push", "-q", "origin", "main")
    shown = h.ok("GET", f"/api/tasks/{other}/publish")
    h.ok("POST", f"/api/tasks/{other}/publish", {"action": "push", "shown": shown["push"]})
    h.wait(other, lambda _: said_by(online, "rev-parse", "--verify", "--quiet", shown["branch"]))
    sent = said_by(online, "rev-list", shown["branch"], "--not", "main").split()
    private = [c for c in sent if said_by(online, "show", f"{c}:scratch.txt")]
    check(len(sent) == 1 and not private, "a push of the other sends one commit, and nothing a turn wrote and took away", f"{sent} {private}")
    check({"one.txt", "three.txt"} <= set(said_by(online, "ls-tree", "--name-only", shown["branch"]).split()), "with all of its files")


def base_set_back(h, base):
    """The base is set back to what is online after the first task went in, and moves on there."""
    repo, _ = with_online(base, "repo-start-from-back")
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    for name, update in (("a", True), ("b", False)):
        for after in (False, True):
            name += "2" if after else ""
            first, other = two(h, project, name, after)
            if not after:
                is_in(h, first)
            check(changed(h, other) == [f"{name}-other.txt"], f"{name}: the change is counted from where the two parted", str(changed(h, other)))
            brought = said_by(repo, "rev-parse", "HEAD")
            git(repo, "reset", "-q", "--hard", "origin/main")
            both = [f"{name}-both.txt", f"{name}-other.txt"]
            check(changed(h, other) == both, f"{name}: once the finished work left main, the beginning is a change again", str(changed(h, other)))
            if name == "b":
                git(repo, "reset", "-q", "--hard", brought)
                check(changed(h, other) == ["b-other.txt"], "and none when it is back")
                git(repo, "reset", "-q", "--hard", "origin/main")
            (repo / f"{name}-newer.txt").write_text("newer\n")
            git(repo, "add", "-A"); git(repo, "commit", "-qm", "newer"); git(repo, "push", "-q", "origin", "main")
            if update:
                h.ok("POST", f"/api/tasks/{other}/update")
                v = done(h, other)
                check({*both, f"{name}-newer.txt"} <= set(there(v)) and changed(h, other) == both, f"{name}: an update leaves the beginning in", f"{there(v)} {changed(h, other)}")
            check(is_in(h, other) and set(both) <= set(in_folder(repo)) and f"{name}-first.txt" not in in_folder(repo),
                  f"{name}: Finish brings the beginning with it", str(in_folder(repo)))
            git(repo, "push", "-q", "origin", "main")


def kept_undone(h, folder, project):
    """A plain folder: the keep of the one task is undone, and the other is kept after that."""
    for name, after in (("open", False), ("after", True)):
        first, other = two(h, project, name, after)
        if not after:
            is_in(h, first)
        both = [f"{name}-both.txt", f"{name}-other.txt"]
        check(changed(h, other) == both[1:], f"{name}: only its own is a change", str(changed(h, other)))
        if after:
            h.prompt(other, "waitfor go")
            h.wait(other, lambda v: v["task"]["state"] == "working")
            status, said = h.call("POST", f"/api/tasks/{first}/unkeep")
            check(status == 409 and f"Other {name}" in said["error"] and f"{name}-both.txt" in in_folder(folder), "nothing is undone while the other's agent works", str(said))
            h.go(other)
            done(h, other)
        h.ok("POST", f"/api/tasks/{first}/unkeep")
        check(both[0] not in in_folder(folder) and changed(h, other) == both, f"{name}: undone, the beginning is the other's own again", str(changed(h, other)))
        v = then(h, other, f"writenow {name}-more.txt more")
        check(set(both) <= set(there(v)), f"{name}: its copy has all of it, and it goes on", str(there(v)))
        check(is_in(h, other) and {*both, f"{name}-more.txt"} <= set(in_folder(folder)), f"{name}: kept, it is in the folder", str(in_folder(folder)))
        check(is_in(h, first) and {f"{name}-first.txt", *both} <= set(in_folder(folder)), f"{name}: and so is the first, kept again", str(in_folder(folder)))
    # Undone before the other begins, and both undone in the order they were kept.
    first = h.new_task(project, "writenow late-both.txt shared", title="Paint late", start=True)
    done(h, first)
    message = messages(then(h, first, "writenow late-first.txt first"))[1]
    is_in(h, first)
    h.ok("POST", f"/api/tasks/{first}/unkeep")
    other = begin(h, first, message, "writenow late-other.txt other", title="Other late")
    done(h, other)
    late = ["late-both.txt", "late-other.txt"]
    check(changed(h, other) == late, "begun after the undoing, it has the beginning as its own", str(changed(h, other)))
    is_in(h, first)
    check(is_in(h, other) and {*late, "late-first.txt"} <= set(in_folder(folder)), "and both are kept", str(in_folder(folder)))
    first, other = two(h, project, "both")
    is_in(h, first), is_in(h, other)
    h.ok("POST", f"/api/tasks/{first}/unkeep"), h.ok("POST", f"/api/tasks/{other}/unkeep")
    check(not [n for n in in_folder(folder) if n.startswith("both-")], "both undone, nothing of them is left", str(in_folder(folder)))
    check(changed(h, other) == ["both-both.txt", "both-other.txt"] and is_in(h, other) and {"both-both.txt", "both-other.txt"} <= set(in_folder(folder)),
          "and the second is kept again with all of it", f"{changed(h, other)} {in_folder(folder)}")
    # One that took in the folder's newest files meanwhile has the beginning as the folder's, and is told that it went.
    first, other = two(h, project, "newer")
    is_in(h, first)
    (folder / "shop.txt").write_text("milk\n")
    h.ok("POST", f"/api/tasks/{other}/update")
    done(h, other)
    h.ok("POST", f"/api/tasks/{first}/unkeep")
    notes = [e["data"].get("text", "") for e in h.task(other)["events"] if e["kind"] == "note"]
    check("was begun on was taken back out of your folder" in notes[-1] and changed(h, other) == ["newer-other.txt"], "one that was brought up to date is told so instead", str(notes[-2:]))
