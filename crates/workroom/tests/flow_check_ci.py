"""The flow check's `check_ci` part, in a Workroom of its own: `flow.py WORKROOM --only check_ci` runs it alone.
What the parts share is in flowlib.py."""
import json, os, pathlib, subprocess
from flowlib import check, git, idle, new_repo, record_of, Workroom

# A stand-in for gh: the checks of a commit pushed to the remote, read from the remote itself (a failing "page" job
# while calc.txt says "bug"), and a failed job's log, with GitHub's times at the start of each line. The log's last
# line is a step the stand-in agent takes (it writes calc.txt fixed).
FAKE_GH = r'''#!/usr/bin/env python3
import json, os, re, subprocess, sys
remote = os.environ["FAKE_GH_REMOTE"]
args = sys.argv[1:]
with open(os.environ["FAKE_GH_LOG"], "a") as f:
    f.write(json.dumps(args) + "\n")
path = args[1] if args[:1] == ["api"] else ""
m = re.match(r"repos/\{owner\}/\{repo\}/commits/([0-9a-f]+)/check-runs", path)
if m:
    calc = subprocess.run(["git", "-C", remote, "show", m.group(1) + ":calc.txt"], capture_output=True, text=True).stdout
    bad = "bug" in calc
    print(json.dumps({"total_count": 2, "check_runs": [
        {"id": 11, "name": "lint", "status": "completed", "conclusion": "success", "html_url": "https://ci.example/11"},
        {"id": 12, "name": "page", "status": "completed", "conclusion": "failure" if bad else "success", "html_url": "https://ci.example/12"}]}))
    sys.exit(0)
if re.match(r"repos/\{owner\}/\{repo\}/actions/jobs/12/logs", path):
    print("2026-12-21T00:20:21.0252745Z ok     the menu opens")
    print("2026-12-21T00:20:22.0000000Z FAILED tests/test_calc.py::test_add - assert 3 == 4")
    print("2026-12-21T00:20:23.0000000Z writenow calc.txt fixed")
    sys.exit(0)
sys.stderr.write("not faked: " + " ".join(args) + "\n")
sys.exit(1)
'''


def check_ci(base, others):
    """A project can have its check run in its own CI: Workroom pushes the commit's files as the person (not the
    agent) to `workroom-check/tN` on the project's remote, waits for the commit's checks, and reads a failed job's
    log for what failed; the result is kept and sent back to the agent as a local check's is, and the agent's fix is
    checked in CI again. Only the person turns it on, and the record says so."""
    remote = base / "remote-check-ci.git"
    subprocess.run(["git", "init", "-q", "--bare", "-b", "main", str(remote)], check=True)
    repo = new_repo(base / "repo-check-ci")
    git(repo, "config", "user.name", "The Person"); git(repo, "config", "user.email", "person@example.invalid")
    git(repo, "remote", "add", "origin", str(remote)); git(repo, "push", "-q", "origin", "main")
    git(repo, "branch", "--set-upstream-to=origin/main", "main")
    fake = base / "fake-gh-bin"; fake.mkdir()
    (fake / "gh").write_text(FAKE_GH); (fake / "gh").chmod(0o755)
    calls = base / "fake-gh-calls"
    h = Workroom(base / "h-check-ci", extra_env={"PATH": f"{fake}:{os.environ['PATH']}", "FAKE_GH_REMOTE": str(remote),
                                                  "FAKE_GH_LOG": str(calls)}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    status, said = h.call("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", "in_ci": "yes"})
    check(status == 400, "in_ci is true or false; anything else is refused", str(said))
    got = h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", "in_ci": True})
    check(got["check_ci"] == "github" and any(e["actor"] == "person" for e in h.entries("project.check_ci")),
          "the person turns on the check in the project's CI, and the record says so", str(got.get("check_ci")))
    checks = lambda v: [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]

    t = h.new_task(project, "writenow calc.txt bug", title="Calc in CI", mode="accept-edits", start=True)
    v = h.wait(t, lambda v: idle(v) and len(checks(v)) >= 2 and checks(v)[-1]["state"] == "passed", secs=120)
    first, last = checks(v)[0], checks(v)[-1]
    check(first["state"] == "failed" and "in the project's CI, 1 of 2 checks did not pass (page)" in first["why"]
          and "1 test failed: tests/test_calc.py::test_add" in first["why"] and first["failing"] == ["tests/test_calc.py::test_add"],
          "a failed job of the project's CI is the check's failure, with the test its log names", json.dumps(first)[:700])
    check("to workroom-check/t1 on origin" in first["output"] and "2026-12-21T" not in first["output"],
          "the check's output says where the commit was pushed, and the job's log is read without its times", first["output"][-800:])
    fix = [e["data"] for e in v["events"] if e["kind"] == "prompt" and e["data"].get("by") == "workroom"]
    check(len(fix) == 1 and "- tests/test_calc.py::test_add" in fix[0]["text"],
          "the failure in CI goes back to the agent as a local one does", json.dumps(fix)[:500])
    pushed = git(remote, "log", "-1", "--format=%an <%ae>|%T", "workroom-check/t1").strip()
    head = pathlib.Path(v["task"]["worktree"])
    tree = git(head, "rev-parse", "HEAD^{tree}").strip()
    check(last["state"] == "passed" and pushed == f"The Person <person@example.invalid>|{tree}",
          "the agent's fix passes in CI: what was pushed has the task commit's files, by the person, not the agent",
          f"{pushed} vs {tree}")
    asked = [json.loads(line) for line in calls.read_text().splitlines()]
    check(all(a[0] == "api" for a in asked) and any("actions/jobs/12/logs" in a[1] for a in asked),
          "Workroom only reads from gh: the commit's checks and the failed job's log", json.dumps(asked)[:400])
    # Off again: the check runs on this machine.
    got = h.ok("POST", f"/api/projects/{project}/check-command", {"command": "sh check.sh", "in_ci": False})
    check(got["check_ci"] == "" and len(record_of(h, t, "check.run")) >= 2, "turned off, the check runs here again", str(got.get("check_ci")))
