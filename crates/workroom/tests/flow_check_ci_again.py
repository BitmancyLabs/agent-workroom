"""The flow check's `check_ci_again` part, in a Workroom of its own: `flow.py WORKROOM --only check_ci_again` runs it
alone. What the parts share is in flowlib.py."""
import json, os, pathlib, shutil, subprocess
from flowlib import check, git, idle, new_repo, Workroom

# The stand-in for gh that this part puts on the PATH: what it does is said at its top.
STAND_IN = pathlib.Path(__file__).with_name("fake_gh_again.py")


# fits: crates/workroom/src/engine/check_ci.rs
# seconds: 25
def check_ci_again(base, others):
    """A project whose check runs in its CI can have the CI run what failed once more before the check counts as
    failed. Off, as it is unless the person turns it on, a failure is the check's failure at once. On: a failure whose
    lines name no file the commit changes is run once more, and when it passes then the check has passed and says what
    failed the first time; when it fails again the check has failed and says both; one whose lines name a changed file
    or whose lines cannot be read is not run again; nor is anything when GitHub refuses the ask, or when it was run
    once more already. A reading
    that begins after the ask, as after a restart of Workroom, waits for the run it finds."""
    remote = base / "remote-ci-again.git"
    subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(remote)], check=True)
    repo = new_repo(base / "repo-ci-again")
    git(repo, "config", "user.name", "The Person"); git(repo, "config", "user.email", "person@example.invalid")
    url = "https://github.com/acme/widget.git"
    git(repo, "remote", "add", "origin", url); git(repo, "config", f"url.{remote}.insteadOf", url)
    git(repo, "push", "-q", "origin", "main"); git(repo, "branch", "--set-upstream-to=origin/main", "main")
    fake = base / "fake-gh-again-bin"; fake.mkdir()
    shutil.copy(STAND_IN, fake / "gh"); (fake / "gh").chmod(0o755)
    calls, state = base / "fake-gh-again-calls", base / "fake-gh-again-state"; state.mkdir()
    h = Workroom(base / "h-ci-again", extra_env={"PATH": f"{fake}:{os.environ['PATH']}", "FAKE_GH_REMOTE": str(remote),
                                                 "FAKE_GH_LOG": str(calls), "FAKE_GH_STATE": str(state),
                                                 "WORKROOM_MACHINE_COMMANDS": "1", "WORKROOM_TEST_CI_LOOK_MS": "200"}).start()
    others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    # No round back to the agent: this part is about what the check says.
    setting = lambda **more: h.call("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", "fix_rounds": 0, **more})
    got = setting(in_ci=True)[1]
    check(got["check_ci"] == "github" and got["check_ci_again"] == "", "a project that turns on the check in its CI has "
          "nothing run once more unless it says so", json.dumps([got.get("check_ci"), got.get("check_ci_again")]))
    asked = lambda: [json.loads(line) for line in calls.read_text().splitlines()] if calls.exists() else []
    asks = lambda since: [a[3].split("/")[-1] for a in asked()[since:] if a[:3] == ["api", "-X", "POST"]]

    def ends(words):
        """A task whose agent writes `words` into calc.txt: how its check ended, and what gh was asked to do meanwhile."""
        since = len(asked())
        t = h.new_task(project, f"writenow calc.txt {words}", title=f"Calc says {words}", mode="accept-edits", start=True)
        done = lambda v: [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]
        v = h.wait(t, lambda v: idle(v) and done(v), secs=90)
        return done(v)[-1], asks(since)

    end, posts = ends("flaky")
    check(end["state"] == "failed" and "1 of 2 checks did not pass (page)" in end["why"] and posts == []
          and "once more" not in end["why"] + end["output"],
          "with the setting off, a failed check of the CI is the check's failure and nothing is run again",
          json.dumps([end, posts])[:900])

    status, said = setting(ci_again="yes")
    check(status == 400, "ci_again is true or false; anything else is refused", str(said))
    got = setting(ci_again=True)[1]
    setting(ci_again=False); setting(ci_again=True)
    said = [e["detail"].get("where", "") for e in h.entries("project.check_ci")]
    check(got["check_ci_again"] == "once" and got["check_ci"] == "github" and "runs what failed once more" in said[-1]
          and said[-2] == "the project's CI on GitHub, with nothing run once more" and len(said) == 4,
          "the person has the project's CI run what failed once more, and the record says so, and says so when they turn it off",
          json.dumps([got.get("check_ci_again"), said]))

    end, posts = ends("flaky")
    check(end["state"] == "passed" and posts == ["rerun-failed-jobs"], "a failure whose lines name no file the commit "
          "changes is run once more, once, and the check passes when it passes then: not while the list of checks is "
          "empty right after the ask, and not while a job that waits on it has no check yet",
          json.dumps([end, posts])[:900])
    check(end["why"] == "only the second time. The first time, 1 check did not pass (page), and the project's CI ran it once more"
          and "tests/test_net.py::test_fetch - timed out" in end["output"] and "== page: failure" in end["output"]
          and "3 checks ran: lint success, page success, all success" in end["output"],
          "the check's reason says that it passed the second time and what failed the first time, and its output keeps "
          "the lines of the first failure", json.dumps(end)[:900])

    end, posts = ends("flakytwice")
    check(end["state"] == "failed" and posts == ["rerun-failed-jobs"]
          and "in the project's CI, 1 of 2 checks did not pass (page)" in end["why"]
          and "That was the second time: the first time, 1 check did not pass (page), and the project's CI ran it once more" in end["why"]
          and "1 test failed: tests/test_net.py::test_send" in end["why"] and end["failing"] == ["tests/test_net.py::test_send"]
          and "test_fetch" not in end["output"] and "1 check did not pass (page). No line of it names a file this commit changes" in end["output"],
          "what fails the second time too is the check's failure as soon as it fails, asked once more only once: its "
          "reason says both times, and the tests that failed are those of the second time, not the first time's too",
          json.dumps([end["why"], end["failing"], posts, end["output"]])[:1500])

    end, posts = ends("named")
    check(end["state"] == "failed" and posts == [] and "1 of 2 checks did not pass (page)" in end["why"]
          and "Not run once more: the lines of page name calc.txt, which this commit changes." in end["output"]
          and end["output"].count("== page: failure") == 1,
          "a failure whose lines name a file the commit changes is the check's failure at once: nothing is run again, "
          "the output says why, and the failed job's lines are in it once", json.dumps([end, posts])[:900])

    end, posts = ends("nolog")
    check(end["state"] == "failed" and posts == [] and "Not run once more: Workroom could not read what failed in page." in end["output"]
          and end["output"].count("== page: failure") == 1,
          "nor is a failure whose lines could not be read: nothing says that it is not the change's", json.dumps([end, posts])[:900])

    end, posts = ends("refused")
    check(end["state"] == "failed" and posts == ["rerun-failed-jobs"] and "1 of 2 checks did not pass (page)" in end["why"]
          and "Not run once more: GitHub did not take the ask." in end["output"] and "HTTP 403" in end["output"],
          "when GitHub refuses the ask the failure stands, and the output says what GitHub said", json.dumps([end, posts])[:900])
    check(end["output"].count('needs the permission "Actions: Read and write" for acme/widget') == 1,
          "and it names, once, the permission that the key gh uses lacks", json.dumps(end["output"])[:1500])

    end, posts = ends("before")
    check(end["state"] == "passed" and posts == [] and end["why"].startswith("only the second time. The first time, some checks did not pass"),
          "a check read after its run was asked once more by a Workroom that restarted meanwhile still says that it "
          "passed the second time", json.dumps([end, posts])[:900])
    end, posts = ends("gap")
    check(end["state"] == "passed" and posts == [] and end["why"].startswith("only the second time. The first time, some checks did not pass")
          and "3 checks ran: lint success, page success, all success" in end["output"],
          "nor does such a check pass while the run asked once more has not begun and GitHub lists only what passed: "
          "it waits for that run's end", json.dumps([end, posts])[:900])
    end, posts = ends("beforefailed")
    check(end["state"] == "failed" and posts == [] and "Not run once more: it had been run once more already" in end["output"],
          "and what failed the second time is not asked a third time", json.dumps([end, posts])[:900])
