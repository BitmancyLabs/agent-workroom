"""The flow check's `online_clash` part, in a Workroom of its own: `flow.py WORKROOM --only online_clash` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, time
from flowlib import check, git, idle, new_repo, until, Workroom


# seconds: 15
def online_clash(base, others):
    """Finished work and a newer version online that changed the same file, each in its own way. The project's command
    after Finish cannot send it there, and the task's page says why and offers to have its agent combine the two. The
    task is taken up again, the project stays as it is until the person finishes the result, and then it goes online.
    Nothing of this where a project has no copy online, or where nobody is to look there."""
    h = Workroom(base / "h-oc").start(); others.append(h)
    origin, seed = base / "oc-origin.git", new_repo(base / "oc-seed")
    git(base, "init", "-q", "--bare", "-b", "main", str(origin))
    (seed / "report.txt").write_text("first\n")
    git(seed, "add", "-A"); git(seed, "commit", "-q", "-m", "report")
    git(seed, "push", "-q", str(origin), "main")

    def project(name, command="git push -q origin main"):
        repo = base / name
        git(base, "clone", "-q", str(origin), str(repo))
        pid = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        h.ok("POST", f"/api/projects/{pid}/after-finish", {"command": command})
        return repo, pid

    def online(name, text):
        git(seed, "pull", "-q", "--no-rebase", str(origin), "main")
        (seed / name).write_text(text)
        git(seed, "add", "-A"); git(seed, "commit", "-q", "-m", f"online: {name}")
        git(seed, "push", "-q", str(origin), "main")

    def finished(pid, prompt, title):
        t = h.new_task(pid, prompt, title=title, start=True)
        h.wait(t, idle)
        status, said = h.finish(t)
        check(status == 200, f"{title}: finished", str(said))
        return t

    def notes(t):
        return [e["data"] for e in h.task(t)["events"] if e["kind"] == "note"]

    def ended(t, n=1):
        until(lambda: len(h.entries("task.after_finish", task=t)) >= n, "the command after Finish to end")
        return h.entries("task.after_finish", task=t)[-1]["detail"]["result"]

    def offers(t):
        return [n for n in notes(t) if n.get("base_behind", {}).get("clash")]

    def tip(repo, ref="main"):
        return git(repo, "rev-parse", ref).strip()

    # Two tasks finished here, neither online: the first clashes, and so nothing of the project's can be sent there.
    repo, pid = project("oc-repo")
    h.ok("POST", f"/api/projects/{pid}/after-finish", {"command": "git push -q origin main", "next_waits": False})
    online("report.txt", "the report, as others wrote it\n")
    online("theirs.txt", "only online\n")
    t = finished(pid, "onclash report.txt both together\nwritenow report.txt written here", "Write the report")
    check(ended(t) == "failed", "what clashes with the version online is not sent there")
    said = until(lambda: offers(t), "the page to say why")[0]
    check(said["base_behind"]["clash"] == ["report.txt"] and said["base_behind"]["task"] == t and "changed the same file as the work finished here, in its own way: report.txt." in said["text"]
          and "main" not in said["text"] and "origin" not in said["text"],
          "the finished task's page says that the two have to be combined, in plain words", json.dumps(said))
    other = finished(pid, "writenow mine.txt x", "Something else")
    ended(other); time.sleep(1.5)
    check(offers(other) == [], "a finished task that changed none of these files says nothing of it", json.dumps(notes(other))[-600:])

    before = tip(repo)
    status, asked = h.call("POST", f"/api/projects/{pid}/update-base", {"task": t})
    clash = asked.get("api", {}).get("clash", {})
    check(status == 409 and clash.get("combine") == {"task": t, "title": "Write the report", "under_way": False} and tip(repo) == before,
          "the question names the finished task whose agent can combine the two", json.dumps(asked))
    status, said = h.call("POST", f"/api/projects/{pid}/update-base", {"task": t, "combine": other})
    check(status == 409 and h.task(other)["task"]["state"] == "merged", "no other finished task is taken up for it", str(said))

    done = h.ok("POST", f"/api/projects/{pid}/update-base", {"task": t, "combine": t})
    check(done.get("combines") == t and "is taken up again: its agent combines the work finished here with the newest version." in done["said"],
          "asked for, the finished task is taken up again", json.dumps(done))
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2 and v["turns"][-1]["state"] == "done")
    wt = pathlib.Path(v["task"]["worktree"])
    asked = v["turns"][-1]["prompt"]
    check("as it is online now, into your task's branch" in asked and "these files have conflicts: report.txt." in asked and "taken up again only for this" in asked,
          "its agent is told what it has before it", asked[:900])
    check((wt / "report.txt").read_text() == "both together\n" and (wt / "theirs.txt").exists() and (wt / "mine.txt").exists(),
          "its copy has the two combined, all that was finished here and all that is online")
    check(tip(repo) == before and (repo / "report.txt").read_text() == "written here\n" and not git(repo, "status", "--porcelain").strip(),
          "the project is as it was: the person has not looked yet")
    changed = {f["path"] for f in h.ok("GET", f"/api/tasks/{t}/diff").get("files", [])}
    check("theirs.txt" not in changed and {"report.txt", "mine.txt"} <= changed, "what is shown is what would be new online", str(changed))
    update = h.entries("task.update", task=t)
    check(len(update) == 1 and update[0]["actor"] == "person" and update[0]["detail"].get("online") == "origin/main" and update[0]["detail"]["conflicts"] == ["report.txt"],
          "the record says who asked and what clashed", json.dumps(update))
    status, asked = h.call("POST", f"/api/projects/{pid}/update-base", {})
    check(status == 409 and asked["api"]["clash"]["combine"] == {"task": t, "title": "Write the report", "under_way": True},
          "asked from anywhere else meanwhile, the page points to that task", json.dumps(asked))
    status, said = h.call("POST", f"/api/projects/{pid}/update-base", {"combine": t})
    check(status == 409 and "combines the two already" in said.get("error", ""), "and does not begin a second time", str(said))

    status, said = h.finish(t)
    h.wait(t, lambda v: v["task"]["state"] == "merged")
    check(ended(t, 2) == "done" and tip(origin) == tip(repo) and git(origin, "show", "main:report.txt") == "both together\n"
          and git(origin, "show", "main:theirs.txt") == "only online\n" and git(origin, "show", "main:mine.txt") == "x\n",
          "finished, it goes online with everything else that waited here", f"{status} {said}")
    time.sleep(1)
    check(len(offers(t)) == 1 and h.ok("POST", f"/api/projects/{pid}/update-base", {}).get("moved") is False,
          "nothing is left to combine, and nothing says so", json.dumps(notes(t))[-900:])

    # The same where the line of finished work waits for the command, and so stands still for the one that failed: the
    # task it failed for goes in again without that being asked about.
    h.ok("POST", f"/api/projects/{pid}/after-finish", {"command": "git push -q origin main", "next_waits": True})
    online("report.txt", "rewritten by others\n")
    t2 = finished(pid, "onclash report.txt both again\nwritenow report.txt second here", "Second round")
    ended(t2); until(lambda: offers(t2), "the second offer")
    h.ok("POST", f"/api/projects/{pid}/update-base", {"combine": t2})
    h.wait(t2, lambda v: idle(v) and len(v["turns"]) == 2)
    status, said = h.finish(t2)
    check(ended(t2, 2) == "done" and git(origin, "show", "main:report.txt") == "both again\n",
          "where the line stands still for what clashed, the combined work goes in all the same", f"{status} {said}")

    # Discarded: the project keeps what was finished, and the same is offered as before.
    online("report.txt", "rewritten once more\n")
    t3 = finished(pid, "onclash report.txt again\nwritenow report.txt third here", "Third round")
    ended(t3); until(lambda: offers(t3), "the third offer")
    before = tip(repo)
    h.ok("POST", f"/api/projects/{pid}/update-base", {"combine": t3})
    h.wait(t3, lambda v: idle(v) and len(v["turns"]) == 2)
    h.ok("POST", f"/api/tasks/{t3}/discard")
    status, asked = h.call("POST", f"/api/projects/{pid}/update-base", {})
    check(tip(repo) == before and (repo / "report.txt").read_text() == "third here\n" and status == 409,
          "discarded, the project is as it was", json.dumps(asked))

    # Finished more than once, its agent still knows what it changed the first time.
    again, again_id = project("oc-again")
    online("report.txt", "and once more\n")
    t4 = finished(again_id, "onclash report.txt all of it\nwritenow report.txt fourth here", "Fourth round")
    ended(t4)
    h.prompt(t4, "writenow other.txt x"); h.wait(t4, lambda v: idle(v) and len(v["turns"]) == 2)
    h.finish(t4); ended(t4, 2)
    status, asked = h.call("POST", f"/api/projects/{again_id}/update-base", {})
    check(status == 409 and (asked["api"]["clash"]["combine"] or {}).get("task") == t4, "a task that was finished twice can combine what it did first", json.dumps(asked))

    # Work that no task of this project made has no agent that knows it: the question is the one without that answer.
    own, own_id = project("oc-own", "")
    (own / "report.txt").write_text("by hand\n"); git(own, "commit", "-q", "-am", "by hand")
    online("report.txt", "and online\n")
    status, asked = h.call("POST", f"/api/projects/{own_id}/update-base", {})
    check(status == 409 and asked["api"]["clash"]["combine"] is None, "work done by hand offers no agent", json.dumps(asked))

    # No copy online, and a project that is not to look there.
    alone = new_repo(base / "oc-alone")
    alone_id = h.ok("POST", "/api/projects", {"path": str(alone)})["id"]
    h.ok("POST", f"/api/projects/{alone_id}/after-finish", {"command": "false"})
    folder = base / "oc-folder"; folder.mkdir(); (folder / "a.txt").write_text("a\n")
    folder_id = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]
    h.ok("POST", f"/api/projects/{folder_id}/after-finish", {"command": "false"})
    quiet, quiet_id = project("oc-quiet")
    online("report.txt", "newer still\n")
    seen = tip(quiet, "refs/remotes/origin/main")
    h.ok("POST", "/api/settings", {"key": "base.check_remote", "value": "off"})
    tasks = [finished(p, "writenow report.txt mine", f"In {n}") for n, p in (("no copy online", alone_id), ("a plain folder", folder_id), ("not looking", quiet_id))]
    check([ended(x) for x in tasks] == ["failed"] * 3, "their commands fail")
    time.sleep(1.5)
    check(all(not any(n.get("base_behind") for n in notes(x)) for x in tasks) and tip(quiet, "refs/remotes/origin/main") == seen,
          "with no copy online, in a plain folder and with the look turned off, nothing is offered and nothing fetched")
    status, said = h.call("POST", f"/api/projects/{alone_id}/update-base", {"combine": tasks[0]})
    check(status == 409 and "no copy online" in said.get("error", "") and h.task(tasks[0])["task"]["state"] == "merged",
          "asked for all the same, it is refused", str(said))
    check(h.ok("GET", "/api/record/verify")["ok"], "the record still checks")
