#!/usr/bin/env python3
"""A stand-in for gh, for the repository acme/widget only. Every pushed commit has one workflow run with two jobs, "lint"
(passes) and "page", and what calc.txt says decides how "page" goes:
  flaky         fails with a line that names a file the commit does not change; asked to run once more, it passes
  flakytwice    the same, and it fails the second time too
  named         fails with a line that names calc.txt, which the commit changes
  refused       fails like flaky, and the ask to run it once more is refused
  nolog         fails, and its log cannot be read
  before        passed, and the run is at its second time already (asked before a restart of Workroom)
  beforefailed  failed like flaky, and the run is at its second time already
  gap           asked once more a moment ago (before a restart of Workroom): the run waits to begin, and the list
                holds only what passed; then it goes as after any ask, and passes
  held          "page" runs for as long as the file `hold` is in the state folder, then it passes: it ended at the
                time the file `ended` there holds (seconds since 1970), or just now where there is none
  waits         GitHub has made the run and does not begin it while the file `wait` is in the state folder: the commit
                has no check and no check suite, and its run reads "pending"; then both jobs pass. A run that was
                cancelled meanwhile, or while the file `gone` is there, has ended and has no check either. While the
                file `refuse-runs` is there, the question which runs the commit has is refused; while `refuse-cancel`
                is, the ask to cancel its run, for lack of permission
  line          "page" has the status that the file `status` in the state folder holds (`queued`, `in_progress`), and has
                passed where there is none; while it holds `none`, the run goes on and "page" is not in the list yet.
                While it holds `unbegun`, there is no check at all. While it holds `stuck`, the run is over and "page"
                says `in_progress` with the conclusion `success` and an end: GitHub's run that is over while a job still
                says it runs.
                While the file `lint-fails` is there, "lint" has failed. The run can be cancelled, as that of `waits`
  norun         the project's CI does not run on the pushed branch: no check, no check suite and no run
The second time it fails in another test than the first time.
After the ask it goes as on GitHub, one step at each look at the commit's checks: first nothing has changed (the old
list, the run ended at its first time); then the list is empty and the run waits, still at its first time; then the
run goes on at its second time while the list is the old one once more, as a list that lags would be; then every job
is there again under a new number, those that passed as ended from the start (a job that waits on "page" has no check
yet); then that job, "all", is there and the run has ended.

Used by flow_check_ci_again.py, flow_check_ci_reads_on.py, flow_check_ci_waits.py and pages-check-ci-again.mjs, each of
which puts it on the PATH as `gh`."""
import json, os, re, subprocess, sys
remote, state = os.environ["FAKE_GH_REMOTE"], os.environ["FAKE_GH_STATE"]
args = sys.argv[1:]
with open(os.environ["FAKE_GH_LOG"], "a") as f:
    f.write(json.dumps(args) + "\n")
post = args[:3] == ["api", "-X", "POST"]
path = args[3] if post else args[2] if args[:2] == ["api", "--paginate"] else args[1] if args[:1] == ["api"] else ""

def kept(name, value=None):
    file = os.path.join(state, name)
    if value is not None:
        open(file, "w").write(json.dumps(value))
    return json.load(open(file)) if os.path.exists(file) else None

def run_of(sha):
    # The commit's workflow run: its number, what calc.txt says, and how many looks there were since the ask.
    run = kept("sha-" + sha)
    if run is None:
        calc = subprocess.run(["git", "-C", remote, "show", sha + ":calc.txt"], capture_output=True, text=True).stdout.strip()
        run = {"id": 500 + len(os.listdir(state)), "calc": calc, "asked": calc.startswith("before") or calc == "gap",
               "looks": 9 if calc.startswith("before") else 1 if calc == "gap" else 0}
        kept("sha-" + sha, run); kept("run-%d" % run["id"], sha)
    return run

m = re.match(r"repos/acme/widget/commits/([0-9a-f]+)/check-(runs|suites)\?per_page=100$", path)
if m and args[3:4] == ["--jq"]:
    sha, what = m.groups()
    run = run_of(sha)
    if run["asked"] and what == "runs":
        run["looks"] += 1
        kept("sha-" + sha, run)
    calc, n, i = run["calc"], run["looks"], run["id"] * 100
    page = lambda job: f"https://github.com/acme/widget/actions/runs/{run['id']}/job/{job}"
    there = lambda name: os.path.exists(os.path.join(state, name))
    if calc == "norun" or (calc == "waits" and (there("wait") or there("gone") or kept("cancelled-%d" % run["id"]))):
        sys.exit(0)
    if calc == "waits":
        if what == "runs":
            for job, name in ((i + 1, "lint"), (i + 2, "page")):
                print(f"{job}\t{name}\tcompleted\tsuccess\t{page(job)}\t100\t160\t5")
        else:
            print("completed")
        sys.exit(0)
    if calc == "line":
        status = open(os.path.join(state, "status")).read() if there("status") else "completed"
        if status == "unbegun":
            sys.exit(0)
        if what == "suites":
            print("completed" if status in ("completed", "stuck") else "queued")
            sys.exit(0)
        print(f"{i + 1}\tlint\tcompleted\t{'failure' if there('lint-fails') else 'success'}\t{page(i + 1)}\t100\t160\t5")
        if status != "none":
            done = status in ("completed", "stuck")
            say = "in_progress" if status == "stuck" else status
            print(f"{i + 2}\tpage\t{say}\t" + ("success\t" if done else "\t") + f"{page(i + 2)}\t100\t{160 if done else 0}\t5")
        sys.exit(0)
    if calc == "held":
        going = os.path.exists(os.path.join(state, "hold"))
        if what == "runs":
            import time
            ended = kept("ended") or int(time.time())
            print(f"{i + 1}\tlint\tcompleted\tsuccess\t{page(i + 1)}\t100\t160\t5")
            print(f"{i + 2}\tpage\t" + ("in_progress\t\t" if going else "completed\tsuccess\t") + f"{page(i + 2)}\t100\t{0 if going else ended}\t5")
        else:
            print("in_progress" if going else "completed")
        sys.exit(0)
    if not run["asked"] or n in (1, 3):
        jobs = [(i + 1, "lint", "success"), (i + 2, "page", "failure")]
    elif n == 2:
        jobs = [(i + 1, "lint", "success")] if calc == "gap" else []
    else:
        again = "failure" if calc in ("flakytwice", "beforefailed") else "success"
        jobs = [(i + 11, "lint", "success"), (i + 12, "page", again)] + ([(i + 13, "all", again)] if n >= 5 else [])
    if what == "runs":
        for job, name, end in jobs:
            print(f"{job}\t{name}\tcompleted\t{end}\t{page(job)}\t100\t160\t5")
    elif jobs:
        print("completed")
    sys.exit(0)
m = re.match(r"repos/acme/widget/actions/runs\?head_sha=([0-9a-f]+)&per_page=100$", path)
if m and run_of(m.group(1))["calc"] in ("waits", "line", "norun"):
    # The commit's workflow runs, as Workroom's own filter prints them: a number and how far the run is.
    run = run_of(m.group(1))
    there = lambda name: os.path.exists(os.path.join(state, name))
    if there("refuse-runs"):
        sys.stderr.write("gh: Server Error (HTTP 502)\n")
        sys.exit(1)
    if run["calc"] != "norun":
        going = there("wait" if run["calc"] == "waits" else "status") and not there("gone") and not kept("cancelled-%d" % run["id"])
        print("%d\t%s" % (run["id"], "pending" if going else "completed"))
    sys.exit(0)
m = re.match(r"repos/acme/widget/actions/runs/(\d+)/cancel$", path)
if m and post and run_of(kept("run-" + m.group(1)))["calc"] in ("waits", "line"):
    if os.path.exists(os.path.join(state, "refuse-cancel")):
        sys.stderr.write("gh: Resource not accessible by personal access token (HTTP 403)\n")
        sys.exit(1)
    kept("cancelled-" + m.group(1), True)
    print("{}")
    sys.exit(0)
m = re.match(r"repos/acme/widget/actions/runs/(\d+)(/rerun-failed-jobs)?$", path)
if m:
    sha = kept("run-" + m.group(1))
    run = run_of(sha)
    if m.group(2) and post:
        if run["calc"] == "refused":
            sys.stderr.write("gh: Resource not accessible by personal access token (HTTP 403)\n")
            sys.exit(1)
        run["asked"] = True
        kept("sha-" + sha, run)
        print("{}")
    elif not run["asked"] or run["looks"] <= 2:
        print("1\t" + ("queued" if run["looks"] == 2 else "completed"))
    else:
        print("2\t" + ("completed" if run["looks"] >= 5 else "in_progress"))
    sys.exit(0)
m = re.match(r"repos/acme/widget/actions/jobs/(\d+)/logs$", path)
if m:
    calc = run_of(kept("run-" + m.group(1)[:-2]))["calc"]
    if calc == "nolog":
        sys.stderr.write("gh: Not Found (HTTP 404)\n")
        sys.exit(1)
    print("2026-12-21T00:20:21.0252745Z ok     the menu opens")
    if calc == "named":
        print("2026-12-21T00:20:22.0000000Z FAILED tests/test_calc.py::test_add - calc.txt says named")
    elif m.group(1).endswith("12") or m.group(1).endswith("13"):
        print("2026-12-21T00:20:22.0000000Z FAILED tests/test_net.py::test_send - refused")
    else:
        print("2026-12-21T00:20:22.0000000Z FAILED tests/test_net.py::test_fetch - timed out")
    sys.exit(0)
sys.stderr.write("not faked: " + " ".join(args) + "\n")
sys.exit(1)
