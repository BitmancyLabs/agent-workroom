"""The flow check's `combine` part, in a Workroom of its own: `flow.py WORKROOM --only combine` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib, time
from flowlib import check, git, idle, new_repo, record_of, says, Workroom


# seconds: 10
def combine(base, others):
    """The project got newer work on the files a task changed. The task's agent brings the newest version in by itself
    (`bring_in_newest`), once its turn ends, and combines the two where both changed the same lines; the person only
    finishes. An agent that left the two uncombined is asked again when Update is pressed again. The project's check
    runs on what an update made, once, and not on a turn that left the task with no change of its own."""
    repo = new_repo(base / "repo-combine")
    h = Workroom(base / "h-combine").start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    # Passes whatever the work is, and says what it saw.
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "cat both.txt README.md"})

    def on_main(name, text):
        (repo / name).write_text(text + "\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", f"main: {name}")

    def head(t):
        return git(pathlib.Path(h.task(t)["task"]["worktree"]), "rev-parse", "HEAD").strip()

    def checked(t):
        """The commits of the task that were checked, in order, once no check runs."""
        h.wait(t, lambda v: idle(v) and (v.get("check") or {}).get("state") != "running")
        return [r["head"] for r in record_of(h, t, "check.run")]

    # A turn that only answers has nothing to check: a failure there would be the base's, sent to the wrong agent.
    asks = h.new_task(p, "say the answer", title="Only a question", start=True)
    h.wait(asks, idle)
    time.sleep(1.0)
    check(checked(asks) == [], "a turn that changed nothing is not checked", str(checked(asks)))

    # The agent brings the newest version in: both changed the same file, and it combines the two.
    t = h.new_task(p, "onclash both.txt both-sides\nwritenow both.txt task-side", title="Combines", start=True)
    h.wait(t, lambda v: idle(v) and v["check"] and v["check"]["state"] == "passed")
    before = checked(t)
    on_main("both.txt", "main-side")
    turns = len(h.task(t)["turns"])
    h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "writenow more.txt x\nwr bring_in_newest {}"})
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= turns + 2 and v["turns"][-1]["state"] != "running")
    updates = [e for e in h.entries("task.update", task=t)]
    check(any("workroom said: The newest version comes into your work copy when this turn ends" in s for s in says(v))
          and len(updates) == 1 and updates[0]["actor"].startswith("agent:") and updates[0]["detail"]["conflicts"] == ["both.txt"],
          "the agent asks for the newest version itself, with no request to the person, and the record names it", json.dumps([says(v)[-4:], updates])[:900])
    wt = pathlib.Path(v["task"]["worktree"])
    check((wt / "both.txt").read_text() == "both-sides\n" and v["turns"][-1]["state"] == "done"
          and git(repo, "merge-base", "main", v["task"]["branch"]).strip() == git(repo, "rev-parse", "main").strip()
          and (repo / "both.txt").read_text() == "main-side\n",
          "both changed the same file: the agent combines the two in its next turn, and the project is as it was", str(v["turns"][-1]))
    h.wait(t, lambda v: v["check"]["state"] == "passed" and len(record_of(h, t, "check.run")) > len(before))
    after = checked(t)[len(before):]
    check(after == [head(t)], "the check runs once, on the combined work, and not on the turn before it", f"{after} {head(t)}")
    status, d = h.finish(t)
    check(status == 200 and (repo / "both.txt").read_text() == "both-sides\n" and (repo / "more.txt").exists(),
          "the person finishes, with no step between", f"{status} {str(d)[:300]}")

    # A file git leaves out of the project is in no commit. A task that makes one of the same name is not finished over it.
    on_main(".gitignore", "local.env")
    (repo / "local.env").write_text("the only copy\n")
    tip = git(repo, "rev-parse", "main")
    own = h.new_task(p, "writenow .gitignore none\nwritenow local.env the-agents", title="Same name", start=True)
    h.wait(own, lambda v: idle(v) and v["check"] and v["check"]["state"] == "passed")
    status, d = h.finish(own)
    check(status == 409 and "local.env in the project folder is in no commit" in str(d) and (repo / "local.env").read_text() == "the only copy\n"
          and git(repo, "rev-parse", "main") == tip,
          "a Finish that would write over a file an ignore rule leaves out is refused, names it, and changes nothing", f"{status} {str(d)[:400]}")
    (repo / "local.env").rename(repo / "mine.txt")
    status, d = h.finish(own)
    check(status == 200 and (repo / "local.env").read_text() == "the-agents\n" and (repo / "mine.txt").read_text() == "the only copy\n",
          "once the person has moved theirs, the same work is finished", f"{status} {str(d)[:300]}")
    (repo / "mine.txt").unlink()

    # A clean update changes what the task holds, so it is checked; one that brings nothing is not.
    t = h.new_task(p, "writenow own.txt x", title="Clean", start=True)
    h.wait(t, lambda v: idle(v) and v["check"] and v["check"]["state"] == "passed")
    n = len(checked(t))
    on_main("other.txt", "newer")
    h.ok("POST", f"/api/tasks/{t}/update")
    h.wait(t, lambda v: len(record_of(h, t, "check.run")) > n)
    got = checked(t)[n:]
    check(got == [head(t)], "after an update that merged cleanly, the project's check runs on the result", f"{got} {head(t)}")
    h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "wr bring_in_newest {}"})
    v = h.wait(t, lambda v: idle(v) and any("already has everything" in e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"))
    time.sleep(1.0)
    check(len(checked(t)) == n + 1, "an update that brought nothing is not checked again", str(checked(t)))

    # Left uncombined, the agent is asked again by the same button, on the files that are left.
    t = h.new_task(p, "writenow both.txt third", title="Left", start=True)
    h.wait(t, lambda v: idle(v) and v["check"] and v["check"]["state"] == "passed")
    on_main("both.txt", "main again")
    h.ok("POST", f"/api/tasks/{t}/update")
    v = h.wait(t, lambda v: idle(v) and v["turns"][-1]["state"] == "failed")
    turns = len(v["turns"])
    status, d = h.call("POST", f"/api/tasks/{t}/update")
    v = h.wait(t, lambda v: idle(v) and len(v["turns"]) > turns and v["turns"][-1]["state"] == "failed")
    check(status == 200 and "it is not concluded yet: these files have conflicts: both.txt" in v["turns"][-1]["prompt"],
          "Update pressed again asks the agent again, where it was refused before", f"{status} {str(d)[:300]} {v['turns'][-1]['prompt'][:300]}")
    h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "writenow both.txt all of it"})
    v = h.wait(t, lambda v: idle(v) and v["turns"][-1]["state"] == "done")
    # Its check may still run: then it goes in by itself once that passed.
    status, _ = h.finish(t)
    h.wait(t, lambda v: v["task"]["state"] == "merged")
    check(status == 200 and (repo / "both.txt").read_text() == "all of it\n", "once combined, the task finishes")
