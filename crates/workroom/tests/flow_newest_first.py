"""The flow check's `newest_first` part, in a Workroom of its own: `flow.py WORKROOM --only newest_first` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib
from flow_agent_pause import notes, Pausing, WORKS
from flowlib import check, git, idle, new_repo, record_of, rested, says, step_yaml


# fits: crates/workroom/src/engine/actions/after_update.rs crates/workroom/src/engine/update_waits.rs
# seconds: 30
def newest_first(base, others):
    """An agent of a step asks for the newest version (`bring_in_newest`) and ends with an outcome that leads to the
    project's check: the newest version is in before the item moves, and the check runs on the merged commit. With a clash
    the item stays in its step until the two are one, over a stop and a restart, and then the outcome counts. An update
    that cannot be made moves nothing. A person's Update still waits for the workflow."""
    w = Pausing(base, others, "nf", holds=("UPDATE_HOLD",))
    h = w.h
    w.says_at("build", "outcome done")
    w.flow("checked",
           step_yaml("build", "Building", "active", agent="quick", prompt="prompts/build.md", on=WORKS, outcomes={"done": "test"}),
           step_yaml("test", "Testing", "active", on={"enter": ["run_check"]}, outcomes={"ok": "ready", "failed": "broken"}),
           step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "end"}),
           step_yaml("broken", "Broken", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "end"}))
    ASKS = "wr bring_in_newest {}\noutcome done"
    at = lambda step: lambda v: rested(v) and v["task"]["step"] == step
    copy = lambda t: pathlib.Path(h.task(t)["task"]["worktree"])
    head = lambda t: git(copy(t), "rev-parse", "HEAD").strip()
    ran = lambda t: [(r["head"], r["state"]) for r in record_of(h, t, "check.run")]

    def broken(name):
        """An item whose check failed by a fault that the project has mended since, in a repository of its own."""
        repo = new_repo(base / f"repo-nf-{name}")
        p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": "cat mended.txt", "when": "asked"})
        w.says_at("build", "writenow both.txt task\noutcome done")
        t = h.new_task(p, "Work.", title=name, workflow="checked")
        h.move(t, "build")
        h.wait(t, at("broken"))
        (repo / "mended.txt").write_text("mended\n")
        return repo, t

    def commit(repo):
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "newer")

    def order(t, since):
        """What the record has of the item's moves and updates after its first `since` entries."""
        acts = [e for e in h.entries(task=t) if e["action"] in ("task.move", "task.update")][since:]
        return [e["detail"].get("to") or "update" for e in acts]

    # Nothing clashes: one turn, one update, and the check of the merged commit.
    repo, t = broken("Clean")
    commit(repo)
    old, turns, since = head(t), len(h.task(t)["turns"]), len(order(t, 0))
    w.says_at("build", ASKS)
    h.move(t, "build")
    v = h.wait(t, lambda v: len(v["turns"]) > turns and (at("ready")(v) or at("broken")(v)))
    check(v["task"]["step"] == "ready" and order(t, since) == ["build", "update", "test", "ready"] and len(v["turns"]) == turns + 1,
          "the newest version that the agent asked for is in before its outcome moves the item", json.dumps([order(t, since), notes(v)[-4:]]))
    check(head(t) != old and ran(t) == [(old, "failed"), (head(t), "passed")], "the check that the outcome leads to runs on the merged commit", json.dumps([ran(t), old, head(t)]))

    # Both changed one file: the item stays where it is until the two are one.
    repo, t = broken("Clash")
    (repo / "both.txt").write_text("project\n")
    commit(repo)
    old, turns, since = head(t), len(h.task(t)["turns"]), len(order(t, 0))
    w.says_at("build", "oncombine say combining\noncombine waitfor go\noncombine writenow both.txt both\n" + ASKS)
    h.move(t, "build")
    v = h.wait(t, lambda v: "combining" in says(v) or at("broken")(v))
    check(v["task"]["step"] == "build" and len(v["turns"]) == turns + 2 and ran(t) == [(old, "failed")],
          "with a clash the item stays in its step while its agent combines the two, and nothing is checked", json.dumps([order(t, since), ran(t)]))
    h.ok("POST", f"/api/tasks/{t}/stop")
    v = h.wait(t, idle)
    h.kill(); h.start()
    v = h.wait(t, idle)
    check(v["task"]["step"] == "build" and v["turns"][-1]["state"] == "stopped" and ran(t) == [(old, "failed")],
          "stopped before they are one, and after a restart, it stays there", json.dumps([order(t, since), v["turns"][-1]["state"]]))
    n = len(v["turns"])
    h.ok("POST", f"/api/tasks/{t}/update")
    h.wait(t, lambda v: len(v["turns"]) > n and says(v).count("combining") > 1)
    h.go(t)
    v = h.wait(t, lambda v: at("ready")(v) or at("broken")(v))
    check(v["task"]["step"] == "ready" and order(t, since)[-2:] == ["test", "ready"] and len(v["turns"]) == n + 1
          and (copy(t) / "both.txt").read_text() == "both\n" and ran(t) == [(old, "failed"), (head(t), "passed")],
          "once they are one the outcome counts, with no further turn, and the check runs on what they became", json.dumps([order(t, since), ran(t), head(t)]))

    # The update cannot be made: the outcome is not followed on the old work.
    repo, t = broken("Not made")
    commit(repo)
    w.says_at("build", "say begun\nwaitfor go\n" + ASKS)
    since = len(order(t, 0))
    h.move(t, "build")
    h.wait(t, lambda v: "begun" in says(v))
    git(repo, "branch", "-m", "main", "away")
    h.go(t)
    v = h.wait(t, lambda v: rested(v) and v["workflow"]["needs_person"] or at("broken")(v))
    git(repo, "branch", "-m", "away", "main")
    check(v["task"]["step"] == "build" and order(t, since) == ["build"] and "it was not brought in" in v["workflow"]["why"],
          "an update that could not be made moves nothing, and the person is told why", json.dumps([order(t, since), v["workflow"]["why"]]))

    # Nor where the project follows a branch online that cannot be reached: nothing new here says nothing of what is there.
    repo, t = broken("Not fetched")
    (repo / "mended.txt").unlink()
    git(base, "clone", "-q", "--bare", str(repo), str(base / "nf-origin.git"))
    git(repo, "remote", "add", "origin", str(base / "nf-origin.git"))
    git(repo, "push", "-q", "-u", "origin", "main")
    git(repo, "remote", "set-url", "origin", str(base / "nf-not-there.git"))
    h.ok("POST", "/api/settings", {"key": "base.check_remote", "value": "update"})
    w.says_at("build", ASKS)
    turns, since = len(h.task(t)["turns"]), len(order(t, 0))
    h.move(t, "build")
    v = h.wait(t, lambda v: len(v["turns"]) > turns and (rested(v) and v["workflow"]["needs_person"] or at("broken")(v)))
    h.ok("POST", "/api/settings", {"key": "base.check_remote", "value": "off"})
    check(v["task"]["step"] == "build" and order(t, since) == ["build"] and "what is new online could not be fetched" in v["workflow"]["why"],
          "a newest version that could not be fetched counts as not brought in", json.dumps([order(t, since), v["workflow"]["why"]]))

    # Nor where the newer version was fetched and cannot come in: it would write over a file of the person's in the folder.
    repo, t = broken("Not moved")
    git(base, "clone", "-q", "--bare", str(repo), str(base / "nf-online.git"))
    git(repo, "remote", "add", "origin", str(base / "nf-online.git"))
    git(repo, "push", "-q", "-u", "origin", "main")
    git(base, "clone", "-q", str(base / "nf-online.git"), str(base / "nf-other"))
    (base / "nf-other" / "mended.txt").write_text("mended online\n")
    commit(base / "nf-other")
    git(base / "nf-other", "push", "-q", "origin", "main")
    h.ok("POST", "/api/settings", {"key": "base.check_remote", "value": "update"})
    w.says_at("build", ASKS)
    turns, since = len(h.task(t)["turns"]), len(order(t, 0))
    h.move(t, "build")
    v = h.wait(t, lambda v: len(v["turns"]) > turns and (rested(v) and v["workflow"]["needs_person"] or at("broken")(v)))
    h.ok("POST", "/api/settings", {"key": "base.check_remote", "value": "off"})
    offers = [e for e in v["events"] if e["kind"] == "note" and e["data"].get("base_behind")]
    check(v["task"]["step"] == "build" and order(t, since) == ["build"] and "could not be brought up to it" in v["workflow"]["why"]
          and len(offers) == 1 and (repo / "mended.txt").read_text() == "mended\n",
          "a newer version online that the project here could not be moved to counts as not brought in, and the person's file is as it was",
          json.dumps([order(t, since), v["workflow"]["why"], len(offers)]))

    # Workroom is killed after the update began and before anything is merged: the next start makes it, and not the check.
    repo, t = broken("Cut")
    commit(repo)
    old, turns, since = head(t), len(h.task(t)["turns"]), len(order(t, 0))
    w.says_at("build", ASKS)
    w.hold["UPDATE_HOLD"].write_text("")
    h.move(t, "build")
    w.held_at("UPDATE_HOLD")
    check(head(t) == old and order(t, since) == ["build"], "while the update is made the item stays in its step", json.dumps(order(t, since)))
    h.kill()
    w.let("UPDATE_HOLD")
    h.start()
    v = h.wait(t, lambda v: len(v["turns"]) > turns and (at("ready")(v) or at("broken")(v)))
    check(order(t, since) == ["build", "update", "test", "ready"] and len(v["turns"]) == turns + 1 and ran(t) == [(old, "failed"), (head(t), "passed")],
          "an update that a stop of Workroom cut is made at the next start, before the outcome counts", json.dumps([order(t, since), ran(t), head(t)]))

    # The person's own Update does not hold the workflow up.
    repo, t = broken("A person's")
    commit(repo)
    w.says_at("build", "say begun\nwaitfor go\noutcome done")
    since = len(order(t, 0))
    h.move(t, "build")
    h.wait(t, lambda v: "begun" in says(v))
    h.ok("POST", f"/api/tasks/{t}/update")
    h.go(t)
    h.wait(t, lambda v: rested(v) and "update" in order(t, since))
    check(order(t, since)[:2] == ["build", "test"], "an Update of the person's is made after the workflow acted on the turn", json.dumps(order(t, since)))
