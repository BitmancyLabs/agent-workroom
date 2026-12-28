"""The flow check's `command_time` part, in a Workroom of its own: `flow.py WORKROOM --only command_time` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/sandbox_room.rs crates/workroom/src/engine/check.rs
import json
from flowlib import check, git, idle, new_repo, Workroom


# seconds: 12
def command_time(base, others):
    """How long a check and a setup may take is the person's to say (machine.command_minutes): one that takes longer is
    ended, and its line names the time they set, not one of Workroom's own. A new number is used from the next check on,
    and with 0 the same check runs to its end."""
    home, repo = base / "h-command-time", new_repo(base / "repo-command-time")
    (repo / "slow.sh").write_text("sleep 4\necho '1 passed'\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "a slow test")
    # The time set, whatever it is, is over after a second and a half (a debug build reads it).
    h = Workroom(home, {"WORKROOM_TEST_COMMAND_MS": "1500"}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh slow.sh", "fix_rounds": 0})
    checks = lambda v: [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]

    t = h.new_task(project, "writenow a.txt one", title="Slow tests", mode="accept-edits", start=True)
    v = h.wait(t, lambda v: idle(v) and checks(v), secs=60)
    end = checks(v)[-1]
    check(end["state"] == "failed" and "it ran longer than 60 minutes and was ended" in end["why"],
          "a check that takes longer than the hour it has when nothing is set is ended, and says so", json.dumps(end)[:500])

    def after(value, n):
        h.ok("POST", "/api/settings", {"key": "machine.command_minutes", "value": value})
        h.ok("POST", f"/api/tasks/{t}/check", {})
        return checks(h.wait(t, lambda v: idle(v) and len(checks(v)) > n, secs=60))[-1]

    end = after("180", 1)
    check(end["state"] == "failed" and "longer than 180 minutes" in end["why"],
          "a new time is used by the next check, with no restart", json.dumps(end)[:500])
    end = after("0", 2)
    check(end["state"] == "passed" and "1 passed" in end.get("output", ""),
          "with 0 the same check takes as long as it needs, and passes", json.dumps(end)[:500])
