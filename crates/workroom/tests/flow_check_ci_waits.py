"""The flow check's `check_ci_waits` part, in Workrooms of its own: `flow.py WORKROOM --only check_ci_waits` runs it
alone. What the parts share is in flowlib.py."""
import json, os, pathlib, shutil, subprocess
from flowlib import check, git, idle, new_repo, until, Workroom

# The stand-in for gh that this part puts on the PATH: what it does is said at its top.
STAND_IN = pathlib.Path(__file__).with_name("fake_gh_again.py")
NOT_BEGUN = ("The check has not begun yet: GitHub has it, and waits there for a free machine or for an earlier run to "
             "end. Workroom waits with it.")
CI_WAITS = ("None of the check's jobs is running on GitHub now: what is left of the check waits there, as a rule for a free "
            "machine or for other runs to go first. Workroom waits with it, and does not count this as time the check runs.")
NO_START = "no check of the project's CI started on the pushed commit"


# fits: crates/workroom/src/engine/check_ci.rs crates/workroom/src/engine/check.rs
# seconds: 36
def check_ci_waits(base, others):
    """GitHub makes a commit's workflow run at once and begins it when a machine is free and no earlier run of the
    branch goes first: until then the commit has no check. A check that finds none when the time for a start is over
    asks for the commit's runs: with one that has not ended it waits on, its task says so once, and it ends as the run
    does. With no run at all the project's CI does not run on the branch, and the check says that, as before. A run
    that ends without a check (cancelled before it began) and a GitHub that does not say which runs there are end the
    check with errors of their own. A job in the list that has no machine yet is waited for too, and the task says that
    once. A wait for a machine that outlasts its limit, and a job that runs for longer than a check may, end the check
    with an error that says which it was, and the run is cancelled, so that it holds no later check."""
    def room(name, env):
        remote = base / f"remote-{name}.git"
        subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(remote)], check=True)
        repo = new_repo(base / f"repo-{name}")
        git(repo, "config", "user.name", "The Person"); git(repo, "config", "user.email", "person@example.invalid")
        url = "https://github.com/acme/widget.git"
        git(repo, "remote", "add", "origin", url); git(repo, "config", f"url.{remote}.insteadOf", url)
        git(repo, "push", "-q", "origin", "main"); git(repo, "branch", "--set-upstream-to=origin/main", "main")
        fake = base / f"fake-gh-{name}-bin"; fake.mkdir()
        shutil.copy(STAND_IN, fake / "gh"); (fake / "gh").chmod(0o755)
        calls, state = base / f"fake-gh-{name}-calls", base / f"fake-gh-{name}-state"; state.mkdir()
        h = Workroom(base / f"h-{name}", extra_env={"PATH": f"{fake}:{os.environ['PATH']}", "FAKE_GH_REMOTE": str(remote),
                                                    "FAKE_GH_LOG": str(calls), "FAKE_GH_STATE": str(state),
                                                    "WORKROOM_MACHINE_COMMANDS": "1", "WORKROOM_TEST_CI_LOOK_MS": "100", **env}).start()
        others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", "fix_rounds": 0, "in_ci": True})
        return h, project, calls, state

    said = lambda calls: [json.loads(line) for line in calls.read_text().splitlines()] if calls.exists() else []
    asked = lambda calls: sum(any("actions/runs?head_sha=" in a for a in call) for call in said(calls))
    notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]

    # The time for a start is over at once: every look that finds no check asks for the commit's runs.
    h, project, calls, state = room("ci-waits", {"WORKROOM_TEST_CI_START_MS": "1"})
    last = lambda t: h.task(t)["check"] or {}

    # ------------------------------------------------------------------ GitHub has the run and has not begun it
    (state / "wait").write_text("")
    t = h.new_task(project, "writenow calc.txt waits", title="Waits for a machine", mode="accept-edits", start=True)
    h.wait(t, lambda v: idle(v) and last(t).get("state") == "running", secs=90)
    until(lambda: asked(calls) >= 3, "three looks at the commit's runs", 60, 0.05)
    v = h.task(t)
    check(last(t).get("state") == "running" and notes(v).count(NOT_BEGUN) == 1,
          "a check whose run GitHub has made and not begun waits on when the time for a start is over, and its task says "
          "once what it waits for", json.dumps([last(t).get("state"), last(t).get("why"), notes(v)]))
    (state / "wait").unlink()
    until(lambda: last(t).get("state") in ("passed", "failed", "error"), "the check to end", 60, 0.05)
    end, v = last(t), h.task(t)
    check(end["state"] == "passed" and "has not begun it" in end["output"] and notes(v).count(NOT_BEGUN) == 1,
          "once GitHub begins the run the check reads it to its end, and its output keeps that it waited",
          json.dumps([end["state"], end.get("why"), end["output"][:400]]))
    check(not any("cancel" in a for call in said(calls) for a in call), "nothing was cancelled on the way")

    # ------------------------------------------------------------------ no run at all
    seen = asked(calls)
    t = h.new_task(project, "writenow calc.txt norun", title="No run", mode="accept-edits", start=True)
    until(lambda: last(t).get("state") in ("passed", "failed", "error"), "the check to end", 90, 0.05)
    end = last(t)
    check(end["state"] == "error" and NO_START in end.get("why", "") and "must run on pushes" in end["why"] and asked(calls) > seen
          and NOT_BEGUN not in notes(h.task(t)),
          "with no run of the commit at all the check still ends by saying that the project's CI does not run on the branch",
          json.dumps([end["state"], end.get("why")]))

    def waiting(title):
        """A task whose check waits for GitHub to begin its run, and has said so."""
        (state / "wait").write_text("")
        t = h.new_task(project, "writenow calc.txt waits", title=title, mode="accept-edits", start=True)
        h.wait(t, lambda v: NOT_BEGUN in notes(v) and last(t).get("state") == "running", secs=90)
        return t

    def over(t):
        until(lambda: last(t).get("state") in ("passed", "failed", "error"), "the check to end", 60, 0.05)
        return last(t)

    # ------------------------------------------------------------------ the run ends without a check
    t = waiting("Cancelled before it began")
    (state / "gone").write_text("")
    try:
        end = over(t)
    finally:
        (state / "gone").unlink(); (state / "wait").unlink()
    check(end["state"] == "error" and "ended the commit's run without a check" in end.get("why", "") and NO_START not in end["why"],
          "a run that ends before it began, as one that a newer run of the branch replaces, ends the check with an error "
          "that says so, not with the words for a CI that does not run on the branch", json.dumps([end["state"], end.get("why")]))

    # ------------------------------------------------------------------ GitHub does not say which runs there are
    t = waiting("GitHub does not answer")
    (state / "refuse-runs").write_text("")
    try:
        end = over(t)
    finally:
        (state / "refuse-runs").unlink(); (state / "wait").unlink()
    check(end["state"] == "error" and "runs could not be read" in end.get("why", "") and NO_START not in end["why"],
          "and where GitHub does not say which runs the commit has, asked a few times, the check says that, and does not "
          "take it for no run", json.dumps([end["state"], end.get("why")]))

    # ------------------------------------------------------------------ the run has begun, and its jobs wait for a machine
    cancels = lambda: [call for call in said(calls) if call[:3] == ["api", "-X", "POST"] and call[3].endswith("/cancel")]
    looks = lambda: sum(any("/check-runs?" in a for a in call) for call in said(calls))

    # The run is not begun at first; then its first job has ended, which no look saw run, and the next one waits.
    (state / "status").write_text("unbegun")
    t = h.new_task(project, "writenow calc.txt line", title="A job waits for a machine", mode="accept-edits", start=True)
    h.wait(t, lambda v: NOT_BEGUN in notes(v), secs=90)
    (state / "status").write_text("queued")
    h.wait(t, lambda v: CI_WAITS in notes(v), secs=90)
    seen = looks()
    until(lambda: looks() >= seen + 3, "three more looks", 60, 0.05)
    told = notes(h.task(t))
    check(last(t)["state"] == "running" and told.count(CI_WAITS) == 1 and told.count(NOT_BEGUN) == 1,
          "while what is left of a check waits for a free machine its task says so once, also after it said that the check had not begun", json.dumps([told, last(t)])[:900])
    (state / "lint-fails").write_text("")
    end = over(t)
    check(end["state"] == "failed" and "A check failed, so Workroom did not wait for the rest and stopped what still ran: page" in end["output"]
          and len(cancels()) == 1, "a job that fails decides at once, and stops the one that waits", json.dumps(end)[:900])
    (state / "lint-fails").unlink()

    # ------------------------------------------------------------------ a run that is over while one job still says it runs
    (state / "status").write_text("stuck")
    t = h.new_task(project, "writenow calc.txt line", title="GitHub left one job running", mode="accept-edits", start=True)
    end = over(t)
    (state / "status").unlink()
    check(end["state"] == "passed", "GitHub's run that ended while one job still says it runs ends the check, and it is not "
          "waited for until the whole time for a check is over", json.dumps(end)[:900])
    (state / "status").write_text("queued")

    # ------------------------------------------------------------------ the wait for a machine outlasts its limit
    h, project, calls, state = room("ci-waits-out", {"WORKROOM_TEST_CI_START_MS": "1", "WORKROOM_TEST_CI_WAIT_MS": "1500",
                                                     "WORKROOM_TEST_CI_LINE_MS": "1500"})
    for status, why, output in (
            ("queued", "the rest of them (page) did not get one. That is the line at the CI", "stopped what still waited: page"),
            ("none", "the rest of them did not get one. That is the line at the CI", "The check was stopped, and with it what still ran"),
            ("in_progress", "of running (page still running)", "stopped what had not ended: page")):
        before = len(cancels())
        (state / "status").write_text(status)
        t = h.new_task(project, "writenow calc.txt line", title=f"Given up: {status}", mode="accept-edits", start=True)
        end = over(t)
        check(end["state"] == "error" and why in end["why"] and output in end["output"] and len(cancels()) == before + 1
              and notes(h.task(t)).count(CI_WAITS) == (status != "in_progress") and NOT_BEGUN not in notes(h.task(t))
              and ("still running" in end["why"]) == (status == "in_progress"),
              f"a check given up while its last job is at “{status}” says what was the matter, and the run is cancelled", json.dumps(end)[:900])
    (state / "wait").write_text("")
    t = h.new_task(project, "writenow calc.txt waits", title="Waits too long", mode="accept-edits", start=True)
    until(lambda: (h.task(t)["check"] or {}).get("state") in ("passed", "failed", "error"), "the check to give up", 90, 0.05)
    end, v = h.task(t)["check"], h.task(t)
    cancelled = cancels()[before + 1:]
    check(end["state"] == "error" and "had not begun the commit's run after" in end.get("why", "") and NO_START not in end["why"]
          and "behind other runs that go first" in end["why"] and notes(v).count(NOT_BEGUN) == 1 and CI_WAITS not in notes(v),
          "a run that GitHub does not begin within the time for a wait ends the check with an error that says what it waited for",
          json.dumps([end["state"], end.get("why"), notes(v)]))
    check(len(cancelled) == 1, "and the run is cancelled, so that it holds no later check of the branch", json.dumps(cancelled))
    (state / "refuse-cancel").write_text("")
    t = h.new_task(project, "writenow calc.txt waits", title="May not be cancelled", mode="accept-edits", start=True)
    until(lambda: (h.task(t)["check"] or {}).get("state") in ("passed", "failed", "error"), "the check to give up", 90, 0.05)
    end = h.task(t)["check"]
    check(end["state"] == "error" and "could not stop the run there" in end["why"]
          and end["why"].count('needs the permission "Actions: Read and write" for acme/widget') == 1,
          "where the key gh uses may not cancel it, the error names the permission that the key lacks", json.dumps(end)[:1500])
