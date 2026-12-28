"""The flow check's `check_ci_reads_on` part, in a Workroom of its own: `flow.py WORKROOM --only check_ci_reads_on` runs
it alone. What the parts share is in flowlib.py."""
import json, os, pathlib, shutil, subprocess, time
from flowlib import check, git, idle, new_repo, until, Workroom

# The stand-in for gh that this part puts on the PATH: what it does is said at its top.
STAND_IN = pathlib.Path(__file__).with_name("fake_gh_again.py")
RUNS_AGAIN = "Workroom was restarted before the check had ended: it runs again."
READS_ON = ("Workroom was restarted before the check had ended. The check runs in the project's CI, which does not stop when "
            "Workroom does: Workroom reads on what is there, and does not start the check a second time.")


# fits: crates/workroom/src/engine/check_ci.rs crates/workroom/src/engine/check.rs
# seconds: 25
def check_ci_reads_on(base, others):
    """A check that runs in the project's CI goes on there while Workroom restarts. The check that begins after the
    restart finds the commit it pushed and only reads on: the task says that, not that the check runs again, nothing is
    pushed a second time, and the time the task shows for the check is the whole run's, from when the commit was made
    for the push to when the CI's runs ended, after a second restart too; the record keeps what the check that read on
    itself took. Where the pushed commit is gone from the remote the check does run again, says so, and its time is its
    own. So does one that cannot come to push after the restart."""
    remote = base / "remote-ci-on.git"
    subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(remote)], check=True)
    repo = new_repo(base / "repo-ci-on")
    git(repo, "config", "user.name", "The Person"); git(repo, "config", "user.email", "person@example.invalid")
    url = "https://github.com/acme/widget.git"
    git(repo, "remote", "add", "origin", url); git(repo, "config", f"url.{remote}.insteadOf", url)
    git(repo, "push", "-q", "origin", "main"); git(repo, "branch", "--set-upstream-to=origin/main", "main")
    fake = base / "fake-gh-on-bin"; fake.mkdir()
    shutil.copy(STAND_IN, fake / "gh"); (fake / "gh").chmod(0o755)
    calls, state = base / "fake-gh-on-calls", base / "fake-gh-on-state"; state.mkdir()
    h = Workroom(base / "h-ci-on", extra_env={"PATH": f"{fake}:{os.environ['PATH']}", "FAKE_GH_REMOTE": str(remote),
                                              "FAKE_GH_LOG": str(calls), "FAKE_GH_STATE": str(state),
                                              "WORKROOM_MACHINE_COMMANDS": "1", "WORKROOM_TEST_CI_LOOK_MS": "200"}).start()
    others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", "fix_rounds": 0, "in_ci": True})
    looks = lambda: sum("check-runs" in line for line in calls.read_text().splitlines()) if calls.exists() else 0
    pushed = lambda t: git(remote, "for-each-ref", "--format=%(objectname)", f"refs/heads/workroom-check/t{t}").strip()
    notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
    last = lambda t: h.task(t)["check"] or {}
    run = lambda: h.call("GET", "/api/restart")[1]["run"]

    def restarted(before):
        def up():
            try:
                return run() != before and not h.cut_work()
            except Exception:  # not up yet, or it closed in the middle of an answer
                return False
        until(up, "Workroom to be up again", 60, 0.1)

    def cut(title):
        """A task whose check is being read in the project's CI: the task, its check and the commit that was pushed."""
        t = h.new_task(project, "writenow calc.txt held", title=title, mode="accept-edits", start=True)
        h.wait(t, lambda v: idle(v) and last(t).get("state") == "running", secs=90)
        seen = looks()
        until(lambda: looks() > seen and pushed(t), "the check to read the CI's runs", 60, 0.05)
        return t, last(t), pushed(t)

    def again(t, first):
        """After a restart: the check that began then, once it reads the CI's runs."""
        seen = looks()
        until(lambda: last(t).get("state") == "running" and last(t)["id"] != first["id"] and looks() > seen,
              "the check to begin again after the restart", 60, 0.05)
        return last(t)

    def ended(t, at=None):
        """The CI's run ends (at the time `at`, where one is given), and the check with it."""
        (state / "ended").unlink(missing_ok=True)
        if at is not None:
            (state / "ended").write_text(str(at))
        (state / "hold").unlink()
        until(lambda: last(t).get("state") == "passed", "the check to end", 60, 0.05)
        return last(t), h.task(t)

    # ------------------------------------------------------------------ the pushed commit is there: read on
    (state / "hold").write_text("")
    t, first, commit = cut("Read on")
    # The CI's run is to end three seconds after the commit was made for the push: that time has to be past, and it
    # is what the check's time is measured by, in whole seconds.
    made = int(git(remote, "show", "-s", "--format=%ct", commit))
    until(lambda: time.time() >= made + 3, "three seconds of the CI's run", 30, 0.1)
    before = run()
    h.restart_now({"now": True})
    restarted(before)
    second = again(t, first)
    check(pushed(t) == commit, "a check in the project's CI that a restart cut finds its commit on the remote, and pushes nothing again",
          json.dumps([commit, pushed(t)]))
    # And a second restart, which cuts the check that reads on: the next one reads on as well, from the first one's start.
    before = run()
    h.restart_now({"now": True})
    restarted(before)
    second = again(t, second)
    # Workroom was away, or busy with its restarts, when the CI's run ended.
    end, v = ended(t, at=made + 3)
    said = notes(v)
    check(said.count(READS_ON) == 2 and RUNS_AGAIN not in said and pushed(t) == "",
          "its task says after each restart that the CI did not stop and Workroom reads on, not that the check runs again; "
          "read to its end, the pushed commit is taken off the remote", json.dumps([said, pushed(t)]))
    check(f"pushed as {commit[:10]}" in end["output"] and "by an earlier check of the same files" in end["output"],
          "and the check's output says that an earlier check pushed the commit it read", end["output"][:400])
    # The last check's own time, in whole seconds and at the most.
    own = (end["ended_ts"] - second["started_ts"] + 1) * 1000
    ran = until(lambda: [e["detail"]["duration_ms"] for e in h.entries("check.run", task=t)], "the check to stand in the record")
    check(end["id"] == second["id"] and 3000 <= end["duration_ms"] <= max(3000, own) and len(ran) == 1 and ran[0] <= own,
          "the time the task shows is the whole run's: from when the commit was made for the push to when the CI's runs "
          "ended, not to when Workroom read them; the record keeps what the last check itself took",
          json.dumps([made, second["started_ts"], end["ended_ts"], end["duration_ms"], ran]))

    # ------------------------------------------------------------------ the pushed commit is gone: run again
    (state / "hold").write_text("")
    t, first, commit = cut("Run again")
    # The time before the restart must be long enough to tell it from the second check's own.
    until(lambda: time.time() >= first["started_ts"] + 3, "three seconds of the check", 30, 0.1)
    git(repo, "push", "-q", "origin", f":refs/heads/workroom-check/t{t}")
    before = run()
    h.restart_now({"now": True})
    restarted(before)
    second = again(t, first)
    end, v = ended(t)
    said = notes(v)
    own = (end["ended_ts"] - second["started_ts"] + 1) * 1000
    check(said.count(RUNS_AGAIN) == 1 and READS_ON not in said and "by an earlier check" not in end["output"] and end["state"] == "passed",
          "where the commit is gone from the remote, the check pushes it and runs again, and its task says so", json.dumps([said, end["output"][:300]]))
    check(end["ended_ts"] - first["started_ts"] >= 3 and end["duration_ms"] <= own, "and its time is its own",
          json.dumps([first["started_ts"], second["started_ts"], end["ended_ts"], end["duration_ms"]]))

    # ------------------------------------------------------------------ it cannot push after the restart
    # The person's push check refuses every push from now on: the check that begins after the restart ends there.
    (state / "hold").write_text("")
    t, first, commit = cut("Refused after the restart")
    git(repo, "push", "-q", "origin", f":refs/heads/workroom-check/t{t}")
    hook = repo / ".git" / "hooks" / "pre-push"
    hook.write_text("#!/bin/sh\necho 'push-check: refused' >&2\nexit 1\n"); hook.chmod(0o755)
    try:
        before = run()
        h.restart_now({"now": True})
        restarted(before)
        until(lambda: last(t)["id"] != first["id"] and last(t).get("state") == "error", "the check after the restart to end", 60, 0.05)
        said = notes(h.task(t))
    finally:
        hook.unlink(); (state / "hold").unlink()
    check(said.count(RUNS_AGAIN) == 1 and READS_ON not in said,
          "a check that the restart cut and that cannot be pushed again still has its task say that it began again",
          json.dumps([said, last(t).get("why")]))
