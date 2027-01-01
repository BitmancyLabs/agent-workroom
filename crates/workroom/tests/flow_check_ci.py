"""The flow check's `check_ci` part, in a Workroom of its own: `flow.py WORKROOM --only check_ci` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, re, shutil, subprocess
from flowlib import check, git, idle, new_repo, record_of, step_yaml, until, workflow_yaml, Workroom

# A stand-in for gh, for the repository acme/widget only: the checks of a commit pushed to the remote, read from the
# remote itself (a "page" job that fails while calc.txt says "bug", is cancelled while it says "cancel"). At the first
# look only "lint" has a run and its suite is still going, as on GitHub while a job waits on another; at the next
# every run has ended. A failed job's log is long (more than gh's answers are cut to) with GitHub's times at the start
# of each line; its last line is a step the stand-in agent takes (it writes calc.txt fixed).
FAKE_GH = r"""#!/usr/bin/env python3
import json, os, re, subprocess, sys
remote, state = os.environ["FAKE_GH_REMOTE"], os.environ["FAKE_GH_STATE"]
args = sys.argv[1:]
with open(os.environ["FAKE_GH_LOG"], "a") as f:
    f.write(json.dumps(args) + "\n")
path = args[2] if args[:2] == ["api", "--paginate"] else args[1] if args[:1] == ["api"] else ""
m = re.match(r"repos/acme/widget/commits/([0-9a-f]+)/check-(runs|suites)\?per_page=100$", path)
if m and args[3:4] == ["--jq"]:
    sha, what = m.groups()
    seen = os.path.join(state, sha)
    looks = int(open(seen).read()) if os.path.exists(seen) else 0
    if what == "runs":
        looks += 1
        open(seen, "w").write(str(looks))
    calc = subprocess.run(["git", "-C", remote, "show", sha + ":calc.txt"], capture_output=True, text=True).stdout
    if "lintbug" in calc:
        # lint fails at once while page runs on, never ending by itself: GitHub Actions jobs of run 77.
        if what == "runs":
            print("21\tlint\tcompleted\tfailure\thttps://github.com/acme/widget/actions/runs/77/job/21\t100\t160\t5")
            print("22\tpage\tin_progress\t\thttps://github.com/acme/widget/actions/runs/77/job/22\t100\t0\t5")
        else:
            print("in_progress")
        sys.exit(0)
    if "endless" in calc:
        # page runs on, never ending by itself: a job of run 88.
        print("in_progress" if what == "suites" else "31\tpage\tin_progress\t\thttps://github.com/acme/widget/actions/runs/88/job/31\t100\t0\t5")
        sys.exit(0)
    page = "failure" if "bug" in calc else "cancelled" if "cancel" in calc else "success"
    runs = [(11, "lint", "completed", "success", 100)] + ([(12, "page", "completed", page, 100)] if looks >= 2 else [])
    if "cancelecho" in calc and looks >= 2:
        # A job that only says whether all the others passed: it began when the cancelled one was over, and failed.
        runs.append((13, "all", "completed", "failure", 165))
    if what == "runs":
        for i, name, status, end, began in runs:
            print(f"{i}\t{name}\t{status}\t{end}\thttps://ci.example/{i}\t{began}\t{began + (60 if began == 100 else 3)}\t5")
    else:
        print("completed" if looks >= 2 else "in_progress")
    sys.exit(0)
if args == ["api", "-X", "POST", "repos/acme/widget/actions/runs/77/cancel"]:
    if os.path.exists(os.path.join(state, "refuse-cancel")):
        sys.stderr.write("gh: Resource not accessible by personal access token (HTTP 403)\n")
        sys.exit(1)
    print("{}")
    sys.exit(0)
if re.match(r"repos/acme/widget/actions/runs\?head_sha=[0-9a-f]+&per_page=100$", path):
    # Run 88 goes on, and 89, another workflow's, waits for its first job; 87 has ended. With a file "late" there, as
    # right after a push: no run yet at the first look, only 88 at the second.
    late = os.path.join(state, "late")
    looks = int(open(late).read()) if os.path.exists(late) else 2
    if looks < 2:
        open(late, "w").write(str(looks + 1))
    print(["", "88\tqueued", "87\tcompleted\n88\tin_progress\n89\tqueued"][looks])
    sys.exit(0)
if args[:3] == ["api", "-X", "POST"] and re.match(r"repos/acme/widget/actions/runs/8[89]/cancel$", args[3]):
    if os.path.exists(os.path.join(state, "refuse-cancel")):
        sys.stderr.write("gh: Resource not accessible by personal access token (HTTP 403)\n")
        sys.exit(1)
    print("{}")
    sys.exit(0)
if path == "repos/acme/widget/actions/jobs/21/logs":
    print("2026-12-21T00:20:22.0000000Z FAILED tests/test_lint.py::test_style - line too long")
    print("2026-12-21T00:20:22.1000000Z ##[error]Process completed with exit code 1.")
    for i in range(30):
        print(f"2026-12-21T00:20:23.{i:07d}Z [command]/usr/bin/git config --local --unset-all part.{i}")
    print("2026-12-21T00:20:24.0000000Z Cleaning up orphan processes")
    sys.exit(0)
if path == "repos/acme/widget/actions/jobs/12/logs":
    print("2026-12-21T00:20:21.0252745Z ok     the menu opens")
    print("2026-12-21T00:20:22.0000000Z FAILED tests/test_calc.py::test_add - assert 3 == 4")
    for i in range(3000):
        print(f"2026-12-21T00:20:22.{i:07d}Z   compiling part {i} of the page, which says nothing about how it went")
    print("2026-12-21T00:20:23.0000000Z writenow calc.txt fixed")
    sys.exit(0)
sys.stderr.write("not faked: " + " ".join(args) + "\n")
sys.exit(1)
"""


def check_ci(base, others):
    """A project can have its check run in its own CI: Workroom pushes the commit's files as the person (not the
    agent) to `workroom-check/tN` on the project's GitHub remote, waits for the commit's checks (and for its suites,
    so a job that waits on another is not missed), reads a failed job's log for what failed, and deletes the branch;
    the result is kept and sent back to the agent as a local check's is, and the agent's fix is checked in CI again. A
    run the code cannot have caused to end (cancelled) is an error for the person, not sent to the agent; a commit that
    changes .github/ is never pushed. Only the person turns it on, and the record says so."""
    remote = base / "remote-check-ci.git"
    subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(remote)], check=True)
    repo = new_repo(base / "repo-check-ci")
    git(repo, "config", "user.name", "The Person"); git(repo, "config", "user.email", "person@example.invalid")
    # The remote is a repository on GitHub, as its address says; git is pointed at the local one in its place.
    url = "https://github.com/acme/widget.git"
    git(repo, "remote", "add", "origin", url); git(repo, "config", f"url.{remote}.insteadOf", url)
    git(repo, "push", "-q", "origin", "main"); git(repo, "branch", "--set-upstream-to=origin/main", "main")
    fake = base / "fake-gh-bin"; fake.mkdir()
    (fake / "gh").write_text(FAKE_GH); (fake / "gh").chmod(0o755)
    calls, state = base / "fake-gh-calls", base / "fake-gh-state"; state.mkdir()
    h = Workroom(base / "h-check-ci", extra_env={"PATH": f"{fake}:{os.environ['PATH']}", "FAKE_GH_REMOTE": str(remote),
                                                  "FAKE_GH_LOG": str(calls), "FAKE_GH_STATE": str(state),
                                                  "WORKROOM_MACHINE_COMMANDS": "1"}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    status, said = h.call("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", "in_ci": "yes"})
    check(status == 400, "in_ci is true or false; anything else is refused", str(said))
    got = h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", "in_ci": True})
    check(got["check_ci"] == "github" and any(e["actor"] == "person" for e in h.entries("project.check_ci")),
          "the person turns on the check in the project's CI, and the record says so", str(got.get("check_ci")))
    checks = lambda v: [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]
    fixes = lambda v: [e["data"] for e in v["events"] if e["kind"] == "prompt" and e["data"].get("by") == "workroom"]
    branches = lambda: git(remote, "for-each-ref", "--format=%(refname)", "refs/heads/workroom-check").strip()

    t = h.new_task(project, "writenow calc.txt bug", title="Calc in CI", mode="accept-edits", start=True)
    v = h.wait(t, lambda v: idle(v) and len(checks(v)) >= 2 and checks(v)[-1]["state"] == "passed", secs=150)
    first, last = checks(v)[0], checks(v)[-1]
    check(first["state"] == "failed" and "in the project's CI, 1 of 2 checks did not pass (page)" in first["why"]
          and "1 test failed: tests/test_calc.py::test_add" in first["why"] and first["failing"] == ["tests/test_calc.py::test_add"],
          "a failed job of the project's CI is the check's failure, with the test its log names, though every run "
          "seen at the first look had passed (a job waiting on another had none yet)", json.dumps(first)[:700])
    check("to workroom-check/t1 on origin (https://github.com/acme/widget.git)" in first["output"]
          and "2026-12-21T" not in first["output"] and first["output"].rstrip().endswith("writenow calc.txt fixed"),
          "the check's output says where the commit was pushed, and the end of the job's long log is read, without "
          "its times", first["output"][-800:])
    fix = fixes(v)
    check(len(fix) == 1 and "- tests/test_calc.py::test_add" in fix[0]["text"],
          "the failure in CI goes back to the agent as a local one does", json.dumps(fix)[:500])
    sha = re.search(r"pushed as ([0-9a-f]{10})", last["output"])
    pushed = git(remote, "log", "-1", "--format=%an <%ae>|%T", sha.group(1)).strip() if sha else ""
    head = pathlib.Path(v["task"]["worktree"])
    tree = git(head, "rev-parse", "HEAD^{tree}").strip()
    check(last["state"] == "passed" and pushed == f"The Person <person@example.invalid>|{tree}",
          "the agent's fix passes in CI: what was pushed has the task commit's files, by the person, not the agent",
          f"{pushed} vs {tree}")
    check(branches() == "", "once a check is read, its branch is deleted from the remote", branches())
    asked = [json.loads(line) for line in calls.read_text().splitlines()]
    check(all(a[0] == "api" for a in asked) and any("actions/jobs/12/logs" in " ".join(a) for a in asked)
          and all("repos/acme/widget/" in " ".join(a) for a in asked),
          "Workroom only reads from gh, from the repository the remote's address names: the commit's checks, its "
          "suites and the failed job's log", json.dumps(asked)[:400])

    # A run the commit's code did not end (cancelled) is the person's to look at, not a failure for the agent.
    t2 = h.new_task(project, "writenow calc.txt cancel", title="Cancelled in CI", mode="accept-edits", start=True)
    v = h.wait(t2, lambda v: idle(v) and checks(v), secs=90)
    end = checks(v)[-1]
    check(end["state"] == "error" and "page cancelled" in end["why"] and "nothing was sent to the agent" in end["why"]
          and not fixes(v), "a cancelled run in CI is an error for the person, and nothing goes to the agent",
          json.dumps(end)[:500])

    # So is a job that only says whether all the others passed and failed because one was cancelled: it is no failure
    # of the commit's code either, and its log is not read.
    before = len(calls.read_text().splitlines())
    t2b = h.new_task(project, "writenow calc.txt cancelecho", title="Cancelled in CI, and said twice", mode="accept-edits", start=True)
    v = h.wait(t2b, lambda v: idle(v) and checks(v), secs=90)
    end = checks(v)[-1]
    asked = [json.loads(line) for line in calls.read_text().splitlines()[before:]]
    check(end["state"] == "error" and "1 of 3 checks did not run to an end (page cancelled), and 1 failed once the "
          "others were over (all), which Workroom takes to be only a report of that: nothing was sent to the agent" in end["why"]
          and not fixes(v) and not any("/logs" in " ".join(a) for a in asked),
          "a job that failed only because another was cancelled is no failed check: the person is told, nothing goes "
          "to the agent", json.dumps(end)[:500])
    check("== all: ended 3 s after it began" in end["output"] and "https://ci.example/13" in end["output"],
          "what was taken for the report of a cancelled check is shown with its page, in case it failed for a reason "
          "of its own", end["output"][-500:])

    # One failed job decides the check: the agent hears at once, not when the slowest job has ended too, and what still
    # runs of that commit's workflow is stopped. Here page would never end by itself.
    t4 = h.new_task(project, "writenow calc.txt lintbug", title="Fails fast in CI", mode="accept-edits", start=True)
    v = h.wait(t4, lambda v: checks(v), secs=60)
    end = checks(v)[0]
    asked = [json.loads(line) for line in calls.read_text().splitlines()]
    check(end["state"] == "failed" and "1 of 2 checks did not pass (lint)" in end["why"] and "page stopped" in end["output"]
          and "stopped what still ran: page" in end["output"] and "test_style" in end["output"]
          and ["api", "-X", "POST", "repos/acme/widget/actions/runs/77/cancel"] in asked,
          "a failed job ends the check at once, with its log, and the commit's runs that still go are stopped",
          json.dumps(end)[:700])
    # The failure goes back to the agent, whose turn changes nothing here, so nothing is checked again.
    v = h.wait(t4, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
    told = fixes(v)[0]["text"]
    check(all("The last lines up to the end of the step that failed:" in s and "##[error]Process completed with exit code 1." in s
              and "unset-all" not in s and "orphan processes" not in s for s in (end["output"], told)),
          "what is kept of a failed job, and what its agent is sent, ends where the failed step ended, not with the "
          "clean-up after it", json.dumps([end["output"], told])[:1500])

    # Where GitHub does not let Workroom stop the rest, the output does not say that it was stopped: it goes on there,
    # and the permission the key lacks is named.
    (state / "refuse-cancel").write_text("")
    t4b = h.new_task(project, "writenow calc.txt lintbug", title="Fails fast, and the rest cannot be stopped", mode="accept-edits", start=True)
    v = h.wait(t4b, lambda v: checks(v), secs=60)
    (state / "refuse-cancel").unlink()
    end = checks(v)[0]
    check(end["state"] == "failed" and "did not wait for the rest.\nWorkroom could not stop page. What was not stopped may go on in the project's CI" in end["output"]
          and "page not waited for" in end["output"] and "stopped what still ran" not in end["output"] and "page stopped" not in end["output"]
          and end["output"].count('needs the permission "Actions: Read and write" for acme/widget') == 1,
          "where the key may not stop what still runs, the output says that it goes on and is not read, and names the permission",
          json.dumps(end)[:900])
    h.wait(t4b, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)

    # A commit that changes .github/ (what the CI runs, and gives a run) is never pushed.
    before = len(calls.read_text().splitlines())
    sent = git(remote, "count-objects", "-v")
    t3 = h.new_task(project, "writenow .github/workflows/more.yml on: push", title="Workflow change", mode="accept-edits", start=True)
    v = h.wait(t3, lambda v: idle(v) and checks(v), secs=60)
    end = checks(v)[-1]
    check(end["state"] == "error" and ".github/workflows/more.yml" in end["why"] and "not pushed" in end["why"]
          and not fixes(v) and len(calls.read_text().splitlines()) == before and git(remote, "count-objects", "-v") == sent,
          "a commit that changes .github/ is not pushed to CI, and the check says why", json.dumps(end)[:500])

    # Off again: the next check runs on this machine.
    got = h.ok("POST", f"/api/projects/{project}/check-command", {"command": "true", "in_ci": False})
    ran = len(record_of(h, t, "check.run"))
    h.prompt(t, "writenow other.txt more")
    v = h.wait(t, lambda v: idle(v) and len(record_of(h, t, "check.run")) > ran, secs=60)
    here = record_of(h, t, "check.run")[-1]
    # The record is written before the check's closing event: wait for that event too, or the view read above may
    # still end with the check before it (the one that ran in CI).
    v = h.wait(t, lambda v: checks(v) and checks(v)[-1]["check"] == here["check"], secs=30)
    check(got["check_ci"] == "" and here["in_ci"] is False and here["state"] == "passed"
          and "project's CI" not in checks(v)[-1]["output"] and record_of(h, t, "check.run")[0]["in_ci"] is True,
          "turned off, the check runs on this machine again, and the record says where each one ran", json.dumps(here))

    # On again, with a commit on the local base that is not on the remote (a Finish not yet pushed, by the agent): the
    # check pushes the task's files on the remote's base, so that commit does not go along.
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", "in_ci": True})
    (repo / "local-only.txt").write_text("not pushed\n"); git(repo, "add", "-A")
    git(repo, "-c", "user.name=Agent", "-c", "user.email=agent@example.invalid", "commit", "-q", "-m", "a turn of the agent's")
    local_only = git(repo, "rev-parse", "HEAD").strip()
    remote_main = git(remote, "rev-parse", "main").strip()
    t4 = h.new_task(project, "writenow calc.txt fine", title="On the remote's base", mode="accept-edits", start=True)
    v = h.wait(t4, lambda v: idle(v) and checks(v), secs=90)
    end = checks(v)[-1]
    sha = re.search(r"pushed as ([0-9a-f]{10})", end["output"])
    parent = git(remote, "log", "-1", "--format=%P", sha.group(1)).strip() if sha else ""
    there = subprocess.run(["git", "-C", str(remote), "cat-file", "-e", f"{local_only}^{{commit}}"]).returncode == 0
    check(end["state"] == "passed" and parent == remote_main and not there,
          "the commit pushed for the check sits on the remote's base: a commit of the local base not on the remote "
          "does not go along", json.dumps([end["state"], parent, remote_main, there]))

    # A check in the project's CI takes no place among this machine's heavy commands: it ends while the only place is taken.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(
        "long", "one", step_yaml("one", "One", "active", on={"enter": ['run_command: { run: ["sleep", "300"], timeout: 400 }']}, outcomes={"ok": "end", "failed": "end"}),
        step_yaml("end", "End", "done"))})
    long = h.new_task(project, "nothing", title="Long", workflow="long")
    h.wait(long, lambda v: any(e["kind"] == "workflow" and e["data"].get("result") == "running" for e in v["events"]))
    t6 = h.new_task(project, "writenow calc.txt fine too", title="Beside a long command", mode="accept-edits", start=True)
    v = h.wait(t6, lambda v: idle(v) and checks(v), secs=60)
    check(checks(v)[-1]["state"] == "passed" and h.task(long)["workflow"]["busy"],
          "a check in CI does not wait for this machine's one place for a heavy command", json.dumps(checks(v)[-1])[:500])
    h.ok("POST", f"/api/tasks/{long}/stop")

    # The project's own pre-push check refuses: the check says so in one line, and what it said is below.
    hook = repo / ".git" / "hooks" / "pre-push"
    # It names every commit's address, as a person's push check does: none of that is in the line, all of it below.
    lines = "".join(f"echo '  commit {i:012x} author: [identity] an address that is not on your list (not shown)' >&2\n" for i in range(30))
    hook.write_text("#!/bin/sh\necho 'push-check: refused, nothing was pushed (acme/widget is public).' >&2\n" + lines
                    + "echo 'Change the commits (git commit --amend, git rebase) and push again.' >&2\nexit 1\n"); hook.chmod(0o755)
    t5 = h.new_task(project, "writenow calc.txt fine again", title="Refused push", mode="accept-edits", start=True)
    v = h.wait(t5, lambda v: idle(v) and checks(v), secs=90)
    end = checks(v)[-1]
    check(end["state"] == "error" and "\n" not in end["why"] and len(end["why"]) <= 200 and "commit 0" not in end["why"]
          and end["why"] == "your push check on this computer stopped it and nothing was sent: an email address on the commits "
                            "is not on its allowed list. Its words are under Details"
          and end["output"].count("[identity]") == 30,
          "a push the person's own push check refuses is one short plain line, with all its words below", json.dumps(end)[:600])
    asked = h.ok("GET", f"/api/tasks/{t5}/status")["check"]
    check(asked["output"].count("[identity]") == 30 and asked["why"] == end["why"].replace(". Its words are under Details", ""),
          "and the command line, which has no Details, gets those words themselves", json.dumps(asked)[:600])
    hook.unlink()

    # Workroom ended while a check was in CI (an update), which left the check's branch on the remote. The next check of
    # that task takes it away and pushes a new one: a push check that refuses to rewrite any branch has nothing to refuse.
    hook.write_text("#!/bin/sh\nwhile read -r _ new ref old; do\n  case $new in *[!0]*) ;; *) continue;; esac\n  case $old in *[!0]*) ;; *) continue;; esac\n"
                    "  git merge-base --is-ancestor $old $new || { echo \"push-check: this would rewrite $ref\" >&2; exit 1; }\ndone\n")
    hook.chmod(0o755)
    t6 = h.new_task(project, "writenow calc.txt fine once more", title="Left over", mode="accept-edits")
    left = git(repo, "commit-tree", "HEAD^{tree}", "-p", remote_main, "-m", "a check cut off").strip()
    git(repo, "push", "-q", "origin", f"{left}:refs/heads/workroom-check/t{t6}")
    h.ok("POST", f"/api/tasks/{t6}/start")
    v = h.wait(t6, lambda v: idle(v) and checks(v), secs=90)
    end = checks(v)[-1]
    check(end["state"] == "passed" and branches() == "",
          "a branch that a cut-off check left on the remote is taken away first, never written over",
          json.dumps([end["state"], end["why"], end["output"][-600:], branches()]))
    # One left there with the very files to check is that check, still going: it is read, and nothing is pushed again.
    left = git(repo, "commit-tree", f"{v['task']['branch']}^{{tree}}", "-p", remote_main, "-m", "a check cut off").strip()
    git(repo, "push", "-q", "origin", f"{left}:refs/heads/workroom-check/t{t6}")
    before = len(checks(v)); h.ok("POST", f"/api/tasks/{t6}/check")
    v = h.wait(t6, lambda v: idle(v) and len(checks(v)) > before, secs=90)
    end = checks(v)[-1]
    check(end["state"] == "passed" and f"pushed as {left[:10]}" in end["output"] and branches() == "",
          "the runs of a cut-off check of the same files are read on, not started again",
          json.dumps([end["state"], end["why"], left, end["output"][:300], branches()]))
    hook.unlink()

    # A check in CI is stopped as one here is: by the step it runs in, whose agent wants changes, and by the person. What
    # still runs of the commit is cancelled, here page, which would never end by itself.
    for name, says in (("build", "outcome done"), ("read", "waitfor go\nmd The end is weak.\noutcome changes"), ("look", "md Fine.\noutcome approve")):
        h.ok("POST", "/api/orgs/default/prompts", {"path": f"prompts/ci-{name}.md", "text": says + "\n"})
    reads = lambda id, name, **more: step_yaml(id, name, "active", prompt=f"prompts/ci-{id}.md", access="read", beside="[run_check]",
        on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "ready", "changes": "ready", "failed": "ready"}, **more)
    for id, step in (("ci-read", reads("read", "Reading", stop_rest_on="[changes]")), ("ci-look", reads("look", "Looking"))):
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, "todo", step_yaml("todo", "To do", "backlog"),
            step_yaml("build", "Building", "active", prompt="prompts/ci-build.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]},
                      outcomes={"done": id[3:]}), step,
            step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "end"}), step_yaml("end", "End", "done"))})
    cancels = lambda since: sorted(a[3].split("/")[-2] for a in map(json.loads, calls.read_text().splitlines()[since:]) if a[:3] == ["api", "-X", "POST"])

    def stopped(title, flow, stop=None):
        """A task whose reader reads beside the check. The one who wants changes says so once Workroom has looked at the
        commit's runs: said before anything was pushed, it would leave nothing in CI to cancel."""
        since = len(calls.read_text().splitlines())
        t = h.new_task(project, "writenow calc.txt endless", title=title, workflow=flow)
        h.move(t, "build")
        if stop:
            h.wait(t, stop, secs=60)
            h.ok("POST", f"/api/tasks/{t}/check/stop")
        else:
            until(lambda: any("/check-runs?" in line for line in calls.read_text().splitlines()[since:]), "Workroom to look at the commit's runs", secs=60)
            h.go(t)
        v = h.wait(t, lambda v: checks(v), secs=60)
        return v, checks(v)[-1], since
    v, end, since = stopped("The reader wants changes", "ci-read")
    check(end["state"] == "stopped" and cancels(since) == ["88", "89"] and "with it what still ran of this commit" in end["output"]
          and v["task"]["step"] == "ready" and branches() == "",
          "a reader who wants changes ends the check beside it in the project's CI too: the commit's runs that still go are cancelled",
          json.dumps([end, cancels(since), v["task"]["step"], branches()])[:900])
    v, end, since = stopped("The person stops it", "ci-look", lambda v: (v["workflow"]["running"] or {}).get("said") and v["workflow"]["can_stop_check"])
    check(end["state"] == "error" and end["why"] == "a person stopped it" and cancels(since) == ["88", "89"] and branches() == "",
          "Stop the check ends one in the project's CI", json.dumps([end, cancels(since), branches()])[:900])
    (state / "refuse-cancel").write_text("")
    v, end, since = stopped("The key may not stop it", "ci-look", lambda v: (v["workflow"]["running"] or {}).get("said") and v["workflow"]["can_stop_check"])
    (state / "refuse-cancel").unlink()
    check(cancels(since) == ["88", "89"] and "did not let Workroom stop 2 of its runs" in end["output"]
          and end["output"].count('needs the permission "Actions: Read and write" for acme/widget') == 1,
          "where the key gh uses may not stop the runs, the output names the permission it lacks, once for both",
          json.dumps([end, cancels(since)])[:1500])

    # Stopped right after the push, when the commit's runs are not all there yet: the one that shows up later is
    # cancelled too.
    (state / "late").write_text("0")
    since = len(calls.read_text().splitlines())
    t = h.new_task(project, "writenow calc.txt endless", title="Stopped right after the push", mode="accept-edits", start=True)
    until(branches, "the check's branch on the remote", secs=60, every=0.02)
    h.ok("POST", f"/api/tasks/{t}/check/stop")
    v = h.wait(t, lambda v: checks(v), secs=60)
    end = checks(v)[-1]
    check(end["why"] == "a person stopped it" and cancels(since) == ["88", "89"] and branches() == "",
          "a run that shows up only after the stop is cancelled as well", json.dumps([end, cancels(since), branches()])[:900])
    (state / "late").unlink()

    # A cut-off check left its branch, and the next one is stopped before it comes to push: the runs left there are
    # that check's own, so they are cancelled and the branch goes. git is held in its fetch meanwhile.
    left = git(repo, "commit-tree", f"{v['task']['branch']}^{{tree}}", "-p", remote_main, "-m", "a check cut off").strip()
    git(repo, "push", "-q", "origin", f"{left}:refs/heads/workroom-check/t{t}")
    held, there = state / "hold-fetch", state / "in-fetch"
    held.write_text("")
    (fake / "git").write_text(f"""#!/bin/sh
if [ "$1" = fetch ]; then : > '{there}'; while [ -e '{held}' ]; do sleep 0.1; done; fi
exec '{shutil.which("git")}' "$@"
"""); (fake / "git").chmod(0o755)
    before, since = len(checks(v)), len(calls.read_text().splitlines())
    h.ok("POST", f"/api/tasks/{t}/check")
    until(there.exists, "the check to fetch", secs=30)
    h.ok("POST", f"/api/tasks/{t}/check/stop")
    held.unlink()
    v = h.wait(t, lambda v: len(checks(v)) > before, secs=60)
    (fake / "git").unlink()
    end = checks(v)[-1]
    check(end["why"] == "a person stopped it" and cancels(since) == ["88", "89"] and branches() == ""
          and "with it what still ran of this commit" in end["output"],
          "stopped before it pushes, a check ends the runs that a cut-off one left, and their branch",
          json.dumps([end, cancels(since), branches()])[:900])
