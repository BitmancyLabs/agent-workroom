"""CI's shortcuts never leave a check out.

CI splits the flow and the page tests between runners (`--shard K/N`), and a pull request runs only the quick part of
CI: the long jobs run once, in the merge queue, on what lands. Both only save time: every part and file runs in exactly
one share, and nothing reaches main that the queue's run did not test in full.
"""
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
TESTS = ROOT / "crates/workroom/tests"


sys.path.insert(0, str(ROOT / "scripts"))
import side_by_side
from flowparts import flow_parts


def shared_lists(tests):
    """What in a folder of tests every new test would have to add a line to: a table beside them, or parts that flow.py
    names. Until 2026-12 two tasks that each added a test always met there."""
    parts = set(flow_parts(tests)[0])
    named = {a or b for a, b in re.findall(r"""["'](\w+)["']|^from flow_(\w+) import""", (tests / "flow.py").read_text(), re.M)}
    return [p.name for p in sorted(tests.glob("*.json"))] + [f"flow.py: {name}" for name in sorted(parts & named)]


class EachTestIsFoundFromItsOwnFileTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.tests = pathlib.Path(folder.name) / "crates/workroom/tests"
        self.tests.mkdir(parents=True)

    def test_every_flow_file_has_its_parts(self):
        parts, lost = flow_parts(TESTS)
        self.assertEqual(lost, {})
        self.assertEqual((parts["workflows"][0], parts["blank_endings"][0]), ("flow_workflows", "flow_workflows"), "a file may hold two")

    def test_no_shared_list_of_tests_comes_back(self):
        self.assertEqual(shared_lists(TESTS), [], "each test says this in its own file: see AGENTS.md")
        (self.tests / "flow_goals.py").write_text("def goals(base, others): pass\n")
        for text in ("from flow_goals import goals\n", 'LATER = ["goals"]\n'):
            (self.tests / "flow.py").write_text("from flow_walk import flow\n" + text)
            self.assertEqual(shared_lists(self.tests), ["flow.py: goals"])
        (self.tests / "flow.py").write_text("from flow_walk import flow\n")
        (self.tests / "durations.json").write_text("{}")
        self.assertEqual(shared_lists(self.tests), ["durations.json"])

    def test_a_flow_file_whose_part_cannot_be_found_fails_the_run(self):
        for text, why in {
            "": "no part new in it",
            "def newer(base, others): pass\n": "no part new in it",
            "def new(base, others): pass\nnew(1, 2)\n": "no part new in it",
            "def new(base, others:\n": "it cannot be read",
            "# seconds: 9\n\ndef new(base, others): pass\n": "not right above a part",
            "def new(base, others): pass\n# seconds: 9\ndef more(base, others): pass\nA = more\n": "not right above a part",
            "def new(base, others): pass\ndef goals(base, others): pass\n": "its part goals is in flow_goals.py too",
        }.items():
            with self.subTest(text):
                shutil.copytree(ROOT / "scripts", self.tests.parents[2] / "scripts", dirs_exist_ok=True)
                for name in ("flow.py", "flowlib.py", "flow_walk.py", "flow_adding.py", "flow_goals.py"):
                    shutil.copy(TESTS / name, self.tests)
                (self.tests / "flow_new.py").write_text(text)
                r = subprocess.run([sys.executable, str(self.tests / "flow.py"), "no-program", "--shard", "2/3"], capture_output=True, text=True)
                self.assertEqual(r.returncode, 1, r.stderr)
                self.assertRegex(r.stdout, f"^FAILED flow_new.py: .*{re.escape(why)}")


class SharesTest(unittest.TestCase):
    def check_split(self, names, weight):
        for n in (1, 2, 3, 4):
            shares = side_by_side.split(names, weight, n)
            self.assertEqual(len(shares), n)
            together = [x for share in shares for x in share]
            self.assertEqual(sorted(together), sorted(names), "a name left out or run twice")
            self.assertEqual(shares, side_by_side.split(list(reversed(names)), weight, n), "the split depends on order")
        a, b = side_by_side.split(names, weight, 2)
        total = sum(map(weight, names))
        self.assertLess(abs(sum(map(weight, a)) - sum(map(weight, b))), max(map(weight, names)) + 1, (total, a, b))

    def test_the_flow_parts_split_in_shares_that_hold_each_once(self):
        parts, _ = flow_parts(TESTS)
        self.check_split(list(parts), lambda part: parts[part][1])

    def test_the_page_files_split_in_shares_that_hold_each_once(self):
        self.check_split([str(p) for p in [TESTS / "page.mjs", *TESTS.glob("pages-*.mjs")]], side_by_side.seconds_of)

    def test_the_time_of_a_command_comes_from_its_test_file(self):
        with tempfile.TemporaryDirectory() as d:
            for name, text, seconds in (("a.mjs", "// seconds: 62\n// What it holds.\n", 62), ("b.mjs", "// It takes long.\n", side_by_side.UNLISTED)):
                (pathlib.Path(d) / name).write_text(text)
                self.assertEqual(side_by_side.command_weight(f"node {d}/{name} target/debug/workroom"), seconds)
            (pathlib.Path(d) / "test_c.py").write_text("# seconds: 7\n")
            self.assertEqual(side_by_side.command_weight(f"python3 -m unittest discover -s {d} -p test_c.py"), 7)
        self.assertEqual(side_by_side.command_weight("sh no-test"), side_by_side.UNLISTED)

    def test_every_file_of_the_checks_own_tests_runs_once(self):
        r = subprocess.run(["make", "-n", "--no-print-directory", "test-checks"], cwd=ROOT, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(sorted(re.findall(r"-s tests/checks -p (\S+)\"", r.stdout)),
                         sorted(p.name for p in (ROOT / "tests/checks").glob("test_*.py")))

    def test_a_shard_is_one_of_n(self):
        self.assertEqual(side_by_side.parse_shard("2/2"), (2, 2))
        for bad in ("0/2", "3/2", "x"):
            with self.assertRaises(ValueError):
                side_by_side.parse_shard(bad)

    def test_a_failed_command_is_named_last_with_the_checks_it_failed(self):
        out = "ok     one\nFAILED the menu opens [timed out]\n  FAILED   indented too\nnot FAILED here\n"
        self.assertEqual(side_by_side.failed_lines(out), ["FAILED the menu opens [timed out]", "FAILED   indented too"])
        many = "".join(f"FAILED c{i}\n" for i in range(25))
        got = side_by_side.failed_lines(many)
        self.assertEqual(len(got), 21)
        self.assertEqual(got[-1], "... and 5 more")
        self.assertEqual(len(side_by_side.failed_lines("FAILED " + "x" * 400)[0]), 300)
        with tempfile.TemporaryDirectory() as d:
            bad = pathlib.Path(d) / "bad.sh"
            bad.write_text("echo 'FAILED the walk ran to its end'; echo ok; exit 1\n")
            r = subprocess.run([sys.executable, str(ROOT / "scripts/side_by_side.py"), f"sh {bad}"], capture_output=True, text=True)
            self.assertEqual(r.returncode, 1)
            self.assertTrue(r.stderr.endswith(f"side_by_side: FAILED sh {bad}\n  FAILED the walk ran to its end\n"), r.stderr)


class FullRunTest(unittest.TestCase):
    """A change is tested in full once: in the merge queue, on the merged result.

    A pull request runs the quick part (the text and secret checks, lint with the unit tests). Its long jobs are left
    out, and `checks`, which the branch rules require, passes without them there and nowhere a change could reach
    main from. Until 2026-12 a pull request ran everything on every push and the queue ran it again whenever main had
    moved; with many contributors at once that kept every job waiting for a runner."""

    FULL = ("github.event_name == 'merge_group' || github.event_name == 'workflow_dispatch' || "
            "startsWith(github.ref, 'refs/heads/workroom-check/') || "
            "(github.event_name == 'pull_request' && vars.CI_PULL_REQUESTS == 'full')")
    LONG = ["flow", "page", "phone", "old-git", "quick-start"]

    def setUp(self):
        self.text = (ROOT / ".github/workflows/ci.yml").read_text()
        self.jobs = SecretJobsRunNoChangeCodeTest.jobs(self.text)

    @classmethod
    def in_full(cls, event, ref, variable=""):
        """What the condition says for a run, worked out from its own words."""
        words = cls.FULL.replace("||", " or ").replace("&&", " and ")
        words = re.sub(r"startsWith\(([\w.]+), ('[^']*')\)", r"\1.startswith(\2)", words)
        github = type("github", (), {"event_name": event, "ref": ref})
        return eval(words, {"__builtins__": {}}, {"github": github, "vars": type("vars", (), {"CI_PULL_REQUESTS": variable})})

    def test_which_runs_test_in_full(self):
        queue = "refs/heads/gh-readonly-queue/main/pr-343-" + "d" * 40
        self.assertTrue(self.in_full("merge_group", queue))
        self.assertTrue(self.in_full("push", "refs/heads/workroom-check/t12"))
        self.assertTrue(self.in_full("workflow_dispatch", "refs/heads/some-branch"))
        self.assertFalse(self.in_full("pull_request", "refs/pull/343/merge"))
        self.assertFalse(self.in_full("push", "refs/heads/main"), "main after the queue: that tree was tested there")
        self.assertTrue(self.in_full("pull_request", "refs/pull/343/merge", "full"), "a repository with no merge queue")
        self.assertFalse(self.in_full("pull_request", "refs/pull/343/merge", "quick"))

    def test_the_long_jobs_and_the_required_check_carry_that_one_condition(self):
        for name in self.LONG:
            conditions = re.findall(r"^    if: (.*)$", self.jobs[name], re.M)
            self.assertEqual(conditions, ["${{ " + self.FULL + " }}"], name)
            self.assertNotRegex(self.jobs[name], r"(?m)^    needs:", f"{name} waits for another job before it starts")
        self.assertIn("\n          FULL: ${{ " + self.FULL + " }}\n", self.jobs["checks"])
        said = lambda job: any("CI_PULL_REQUESTS" in line for line in job.splitlines() if not line.lstrip().startswith("#"))
        conditional = [n for n, job in self.jobs.items() if said(job)]
        self.assertEqual(conditional, ["lint"] + self.LONG + ["checks"])

    def test_lint_runs_every_time(self):
        self.assertNotRegex(self.jobs["lint"], r"(?m)^    (if|needs):")

    def test_lint_leaves_its_steps_out_only_on_main_after_the_queue(self):
        steps = {re.search(r"- (?:name|uses): (.*)", s).group(1): re.findall(r"(?m)^        if: (.*)$", s)
                 for s in SecretJobsRunNoChangeCodeTest.steps(self.jobs["lint"])}
        look = [name for name, conditions in steps.items() if any("refs/heads/main" in c for c in conditions)]
        self.assertEqual(len(look), 1, look)
        condition = steps.pop(look[0])
        self.assertEqual(condition, ["github.event_name == 'push' && github.ref == 'refs/heads/main' && vars.CI_PULL_REQUESTS != 'full'"])
        # It alone has the name `kept`. Where it does not run it gives no `cache-hit`, so the others run.
        self.assertEqual(self.text.count("        id: kept\n"), 1)
        self.assertIn("        id: kept\n        if: " + condition[0] + "\n", self.jobs["lint"])
        said = {c for conditions in steps.values() for c in conditions}
        self.assertEqual(said, {"github.event_name == 'pull_request'", "steps.kept.outputs.cache-hit != 'true'"})
        self.assertEqual(steps["make hooks public design test-checks test-web rust test-fence test-install licences"],
                         ["steps.kept.outputs.cache-hit != 'true'"])

    def test_the_required_check_waits_for_every_job(self):
        checks = self.jobs["checks"]
        self.assertIn("\n    needs: [names, lint, flow, page, fresh, phone, old-git, quick-start]\n", checks)
        self.assertIn("\n          FRESH: ${{ needs.fresh.result }}\n", checks)
        self.assertIn("\n    if: always()\n", checks)
        for name in self.LONG:
            self.assertRegex(checks, r"\n          LONG: .*\$\{\{ needs\." + name + r"\.result \}\}", name)

    def verdict(self, full, lint="success", long="success success success success success", names="success", ref="refs/heads/x",
                fresh="success", event="push"):
        script = re.search(r"^        run: \|\n((?:          .*\n|\n)+)", self.jobs["checks"] + "\n", re.M).group(1)
        script = "".join(line[10:] if line.strip() else "\n" for line in script.splitlines(True))
        env = {"PATH": "/usr/bin:/bin", "FULL": full, "LINT": lint, "LONG": long, "NAMES": names, "GITHUB_REF": ref,
               "FRESH": fresh, "GITHUB_EVENT_NAME": event}
        # As GitHub runs a step: bash, stopping at the first command that fails.
        return subprocess.run(["bash", "-e", "-c", script], env=env, capture_output=True, text=True).returncode

    def test_in_the_merge_queue_no_job_may_be_left_out(self):
        left_out = "skipped skipped skipped skipped skipped"
        self.assertEqual(self.verdict("true"), 0)
        for what, change in {
            "the long jobs left out": {"long": left_out},
            "one long job left out": {"long": "success success skipped success success"},
            "a long job failed": {"long": "success failure success success success"},
            "a long job stopped": {"long": "success success success success cancelled"},
            "a long job without a result": {"long": "success success success success"},
            "lint failed": {"lint": "failure"},
            "lint left out": {"lint": "skipped"},
            "the private names left out": {"names": "skipped"},
            "the private names failed": {"names": "failure"},
        }.items():
            with self.subTest(what):
                self.assertEqual(self.verdict("true", **change), 1)
        with self.subTest("the condition gave no answer"):
            self.assertEqual(self.verdict("", long=left_out), 1)

    def test_a_pull_request_passes_on_the_quick_part_alone(self):
        left_out = "skipped skipped skipped skipped skipped"
        self.assertEqual(self.verdict("false", long=left_out), 0)
        self.assertEqual(self.verdict("false", long=left_out, lint="failure"), 1)
        self.assertEqual(self.verdict("false", long=left_out, lint="skipped"), 1)
        self.assertEqual(self.verdict("false", long=left_out, names="failure"), 1)
        self.assertEqual(self.verdict("false", long="skipped failure skipped skipped skipped"), 1)

    def test_a_check_branch_passes_without_the_private_names_only(self):
        check = "refs/heads/workroom-check/t12"
        self.assertEqual(self.verdict("true", names="skipped", ref=check), 0)
        self.assertEqual(self.verdict("true", names="failure", ref=check), 1)
        self.assertEqual(self.verdict("true", names="skipped", ref=check, long="skipped skipped skipped skipped skipped"), 1)

    def test_new_and_changed_tests_are_owed_everywhere_but_in_the_queue_and_on_main(self):
        condition, = re.findall(r"^    if: (.*)$", self.jobs["fresh"], re.M)
        self.assertEqual(condition, "${{ github.event_name != 'merge_group' && github.ref != 'refs/heads/main' }}")
        for event, ref, full, owed in (("pull_request", "refs/pull/343/merge", "false", True), ("pull_request", "refs/pull/343/merge", "true", True),
                                       ("push", "refs/heads/workroom-check/t12", "true", True), ("workflow_dispatch", "refs/heads/some-branch", "true", True),
                                       ("merge_group", "refs/heads/gh-readonly-queue/main/pr-343", "true", False), ("push", "refs/heads/main", "false", False)):
            with self.subTest(event=event, ref=ref):
                self.assertEqual(event != "merge_group" and ref != "refs/heads/main", owed)
                said = {r: self.verdict(full, fresh=r, event=event, ref=ref) for r in ("success", "skipped", "failure", "cancelled", "")}
                self.assertEqual(said, {"success": 0, "skipped": int(owed), "failure": 1, "cancelled": 1, "": 1})

    def test_new_and_changed_tests_are_looked_for_before_the_sandbox_and_the_build(self):
        steps = SecretJobsRunNoChangeCodeTest.steps(self.jobs["fresh"])
        at = next(i for i, step in enumerate(steps) if "\n        id: look\n" in step)
        self.assertEqual(at, 2, "after the checkout and scripts/ci_still_wanted.sh")
        self.assertIn("names=$(python3 scripts/fresh_tests.py --list)", steps[at])
        self.assertNotIn("\n        if:", "".join(steps[:at + 1]))
        for step in steps[at + 1:-1]:
            self.assertIn("\n        if: steps.look.outputs.none != 'true'\n", step)
        self.assertIn("run: make test-fresh", steps[-2])

    def test_no_run_vouches_for_another(self):
        """The queue once left out a tree its pull request's run had passed, told by an artifact of that run. A pull
        request's run no longer tests in full, so nothing it keeps may count for the queue."""
        self.assertEqual(self.text.count("upload-artifact@"), 3, "only the pictures of a failed page test are kept")
        self.assertNotIn("download-artifact", self.text)
        self.assertNotIn("tested", self.jobs)
        self.assertFalse((ROOT / "scripts/ci_tested_tree.py").exists())

    def test_the_pictures_of_a_failed_page_test_are_handed_over(self):
        """The folder the tests write to is the one that is kept, only when the job failed, and with no secret or token."""
        nightly = (ROOT / ".github/workflows/nightly.yml").read_text()
        pinned = re.search(r"actions/upload-artifact@\S+", nightly).group()
        for job, name in (("page", "page-pictures-${{ matrix.share }}"), ("phone", "phone-pictures"), ("fresh", "fresh-pictures")):
            with self.subTest(job):
                run, keep = SecretJobsRunNoChangeCodeTest.steps(self.jobs[job])[-2:]
                self.assertIn(f"run: make test-{job}", run)
                folder = re.search(r"WORKROOM_TEST_PICTURES: (.+)", run).group(1)
                self.assertTrue(folder.startswith("${{ runner.temp }}/"), folder)
                for line in ("if: failure()", f"uses: {pinned}", f"name: {name}", f"path: {folder}", "if-no-files-found: ignore", "retention-days: 7"):
                    self.assertRegex(keep, rf"(?m)^ +{re.escape(line)}(  #.*)?$")
                self.assertNotRegex(run + keep, r"secrets\.|github\.token|GITHUB_TOKEN")

    def test_main_is_reached_only_through_the_merge_queue(self):
        """What makes the quick pull request run safe: the rules file asks for the queue and for `checks` in it."""
        rules = {r["type"]: r.get("parameters", {}) for r in json.loads((ROOT / ".github/rulesets/main.json").read_text())["rules"]}
        self.assertIn("merge_queue", rules, "with no merge queue, pull requests must run in full: see docs/publishing.md")
        required = [c["context"] for c in rules["required_status_checks"]["required_status_checks"]]
        self.assertEqual(required, ["checks", "secrets"])
        self.assertIn("merge_group:", self.text)
        self.assertIn("CI_PULL_REQUESTS", (ROOT / "docs/publishing.md").read_text())


class RunNobodyWaitsForTest(unittest.TestCase):
    """A group the merge queue made anew leaves its old jobs behind, and so does a task's check that is over or has a
    newer commit: they end at once, and as failed."""

    def ends(self, event="merge_group", ref="refs/heads/gh-readonly-queue/main/pr-1", repo="there", commit=None):
        with tempfile.TemporaryDirectory() as folder:
            git = ["git", "-c", "commit.gpgsign=false", "-c", "user.name=T", "-c", "user.email=t@example.com", "-C", f"{folder}/there"]
            subprocess.run(["git", "init", "-q", "-b", "gh-readonly-queue/main/pr-1", f"{folder}/there"], check=True)
            subprocess.run([*git, "commit", "-q", "--allow-empty", "-m", "x"], check=True)
            subprocess.run([*git, "branch", "workroom-check/t1"], check=True)
            head = subprocess.run([*git, "rev-parse", "HEAD"], check=True, capture_output=True, text=True).stdout.strip()
            env = {"PATH": os.environ["PATH"], "GITHUB_EVENT_NAME": event, "GITHUB_REF": ref, "GITHUB_SHA": commit or head,
                   "GITHUB_SERVER_URL": f"file://{folder}", "GITHUB_REPOSITORY": repo}
            r = subprocess.run([ROOT / "scripts/ci_still_wanted.sh"], env=env, capture_output=True, text=True)
            return r.returncode, "no longer waits" in r.stdout

    def test_only_a_group_whose_branch_is_gone_is_ended(self):
        gone = "refs/heads/gh-readonly-queue/main/pr-2"
        self.assertEqual(self.ends(), (0, False))
        self.assertEqual(self.ends(ref=gone), (1, True))
        self.assertEqual(self.ends(ref=gone, repo="no-answer"), (0, False), "no answer is no reason to end a run")
        self.assertEqual(self.ends(ref=gone, event="push"), (0, False))

    def test_a_tasks_check_is_ended_once_its_branch_is_gone_or_holds_another_commit(self):
        check, gone = "refs/heads/workroom-check/t1", "refs/heads/workroom-check/t2"
        self.assertEqual(self.ends("push", check), (0, False))
        self.assertEqual(self.ends("push", check, commit="d" * 64), (1, True), "a newer commit of the task")
        self.assertEqual(self.ends("push", gone), (1, True))
        self.assertEqual(self.ends("push", gone, "no-answer"), (0, False), "no answer is no reason to end a run")
        self.assertEqual(self.ends("push", "refs/heads/main", commit="d" * 64), (0, False))

    def line_of(self, event, ref):
        """The group, `cancel-in-progress` and `queue` that ci.yml gives a run, worked out from its own words."""
        words = re.search(r"^concurrency:\n((?:  .*\n)+)", (ROOT / ".github/workflows/ci.yml").read_text(), re.M)[1]
        group, cancel, queue = re.findall(r"(?:group: >-|cancel-in-progress:|queue:)\s+\$\{\{(.*?)\}\}", words, re.S)
        calls = {"startsWith": str.startswith, "endsWith": str.endswith, "format": str.format}
        github = type("github", (), {"event_name": event, "ref": ref})
        worth = lambda w: eval("(" + re.sub(r"!(?!=)", " not ", w.replace("||", " or ").replace("&&", " and ")) + ")",
                               {"__builtins__": {}}, {"github": github, **calls})
        return worth(group), worth(cancel), worth(queue)

    def test_two_full_checks_run_at_once_and_none_that_waits_is_cancelled(self):
        checks = [self.line_of("push", f"refs/heads/workroom-check/t{n}") for n in range(390, 410)]
        self.assertEqual(checks, [("full-check-even", False, "max"), ("full-check-odd", False, "max")] * 10)

    def test_every_other_run_has_a_line_of_its_own(self):
        for event, ref, cancels in (("pull_request", "refs/pull/343/merge", True), ("push", "refs/heads/main", False),
                                    ("merge_group", "refs/heads/gh-readonly-queue/main/pr-343-d8", False),
                                    ("workflow_dispatch", "refs/heads/some-branch", False)):
            with self.subTest(event):
                # GitHub refuses a run that cancels the one in progress and has `queue: max`.
                self.assertEqual(self.line_of(event, ref), (f"ci-{ref}", cancels, "single"))

    def test_an_answer_that_is_empty_or_never_comes_ends_nothing(self):
        text = (ROOT / "scripts/ci_still_wanted.sh").read_text()
        self.assertIn("$(timeout 30 git ls-remote ", text)
        with tempfile.TemporaryDirectory() as folder:
            for says, code in {"exit 0": 0, "echo '<html>'": 0, "exit 2": 0, "exec sleep 9": 0,
                               r"printf 'a\tHEAD\n'": 1, r"printf 'a\tHEAD\nb\trefs/x\n'": 0}.items():
                with self.subTest(says):
                    git, script = pathlib.Path(folder, "git"), pathlib.Path(folder, "script")
                    git.write_text(f"#!/bin/sh\n{says}\n")
                    git.chmod(0o755)
                    script.write_text(text.replace("timeout 30", "timeout 0.5"))
                    env = {"PATH": f"{folder}:{os.environ['PATH']}", "GITHUB_EVENT_NAME": "merge_group", "GITHUB_REF": "refs/x",
                           "GITHUB_SERVER_URL": "https://example.com", "GITHUB_REPOSITORY": "a/b"}
                    self.assertEqual(subprocess.run(["bash", script], env=env, capture_output=True).returncode, code)

    def test_a_fetch_that_stands_still_is_given_up_and_tried_again(self):
        text = (ROOT / ".github/workflows/ci.yml").read_text()
        waits = int(re.search(r"^env:\n(?:  .*\n)*  GIT_HTTP_LOW_SPEED_LIMIT: 1000\n  GIT_HTTP_LOW_SPEED_TIME: (\d+)\n", text, re.M)[1])
        # Twice in the time of the shortest job, with the checkout action's rest of up to 20 seconds after each.
        self.assertLess(2 * (waits + 20), 60 * min(map(int, re.findall(r"timeout-minutes: (\d+)", text))) - 60)

    def test_the_jobs_that_take_minutes_ask_first(self):
        text = (ROOT / ".github/workflows/ci.yml").read_text()
        for job in ("lint", "flow", "page", "fresh", "phone", "old-git", "quick-start"):
            steps = re.search(rf"^  {job}:\n(.*?)(?=^  \S)", text, re.M | re.S)[1].split("\n      - ")[1:]
            after = next(i for i, s in enumerate(steps) if s.startswith("uses: actions/checkout@")) + 1
            self.assertIn("run: scripts/ci_still_wanted.sh", steps[after], job)


class QuickStartRunsWhereItIsTouchedTest(unittest.TestCase):
    """The job `quick-start` ends early only when it is clear that nothing the Quick start is made of has changed."""

    FILES = ["README.md", "scripts/install.sh", "scripts/build_page.sh", "rust-toolchain.toml",
             "tests/install/quick_start.sh", ".github/workflows/ci.yml"]

    def setUp(self):
        job = SecretJobsRunNoChangeCodeTest.jobs((ROOT / ".github/workflows/ci.yml").read_text())["quick-start"]
        self.steps = SecretJobsRunNoChangeCodeTest.steps(job)
        self.look = next(s for s in self.steps if "\n        id: look\n" in s)
        script = re.search(r"^        run: \|\n((?:          .*\n?)+)", self.look, re.M).group(1)
        self.script = "".join(line[10:] for line in script.splitlines(True))
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = pathlib.Path(folder.name)
        self.git("init", "-q", "-b", "main", "there")
        for name in [*self.FILES, "docs/other.md"]:
            self.write(name, "as it was\n")
        self.base = self.commit()
        self.git("checkout", "-q", "-b", "change", at="there")

    def git(self, *args, at="."):
        r = subprocess.run(["git", "-c", "commit.gpgsign=false", "-c", "user.name=T", "-c", "user.email=t@example.com", *args],
                           cwd=self.folder / at, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        return r.stdout.strip()

    def write(self, name, text):
        path = self.folder / "there" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def commit(self):
        self.git("add", "-A", at="there")
        self.git("commit", "-q", "-m", "x", at="there")
        return self.git("rev-parse", "HEAD", at="there")

    def ends_early(self, base):
        """The step as GitHub runs it, in a checkout one commit deep: whether it leaves the rest of the job out."""
        for old in ("here", "output"):
            subprocess.run(["rm", "-rf", self.folder / old], check=True)
        self.git("clone", "-q", "--depth", "1", "--branch", "change", f"file://{self.folder}/there", "here")
        output = self.folder / "output"
        output.touch()
        env = {"PATH": os.environ["PATH"], "BASE": base, "GIT_TERMINAL_PROMPT": "0", "GITHUB_OUTPUT": str(output)}
        r = subprocess.run(["bash", "-e", "-c", self.script], cwd=self.folder / "here", env=env, capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn(output.read_text(), ("", "same=true\n"))
        return output.read_text() != ""

    def test_a_change_to_none_of_the_files_ends_early(self):
        self.write("docs/other.md", "changed\n")
        self.commit()
        self.assertTrue(self.ends_early("refs/heads/main"))
        self.assertTrue(self.ends_early(self.base), "the merge queue names its base by the commit")

    def test_a_change_to_any_of_the_files_runs(self):
        for name in self.FILES:
            with self.subTest(name):
                self.git("reset", "-q", "--hard", self.base, at="there")
                self.write(name, "changed\n")
                self.commit()
                self.assertFalse(self.ends_early("refs/heads/main"))
                self.assertFalse(self.ends_early(self.base))

    def test_a_base_that_is_not_there_runs(self):
        for base in ("d" * 40, "refs/heads/gone"):
            self.assertFalse(self.ends_early(base), base)

    def test_what_the_job_does_with_the_answer(self):
        self.assertIn("\n          BASE: ${{ github.event.merge_group.base_sha || 'refs/heads/main' }}\n", self.look)
        at = self.steps.index(self.look)
        self.assertEqual(at, 2, "after the checkout and scripts/ci_still_wanted.sh")
        self.assertNotIn("\n        if:", "".join(self.steps[:at + 1]))
        for step in self.steps[at + 1:]:
            self.assertIn("\n        if: steps.look.outputs.same != 'true'\n", step)
        self.assertIn("run: sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0", self.steps[-2])
        self.assertIn("run: bash tests/install/quick_start.sh", self.steps[-1])


class CachesAreWrittenFromMainTest(unittest.TestCase):
    """A cache every run reads is written only by a run of main's own files.

    Pull requests, the merge queue and workroom-check/ pushes run code that may be an agent's. GitHub keeps what such
    a run saves to its own branch, but a cache saved on main is restored by every run: so only a push to main saves."""

    MAIN_PUSH = "if: github.event_name == 'push' && github.ref == 'refs/heads/main'"

    def test_only_a_push_to_main_saves_a_cache(self):
        jobs = SecretJobsRunNoChangeCodeTest.jobs((ROOT / ".github/workflows/ci.yml").read_text())
        saving = []
        for name, job in jobs.items():
            for step in SecretJobsRunNoChangeCodeTest.steps(job):
                if "actions/cache/save@" in step or re.search(r"^\s+uses: actions/cache@", step, re.M):
                    saving.append(name)
                    self.assertIn(self.MAIN_PUSH, job, f"{name} saves a cache in a run that is not a push to main")
                if "Swatinem/rust-cache@" in step:
                    save_if = re.search(r"save-if: (.+)", step)
                    self.assertIsNotNone(save_if, f"{name}: rust-cache saves by default; say save-if")
                    self.assertIn(save_if.group(1).strip(), ("false", "${{ github.ref == 'refs/heads/main' }}"), name)
        self.assertEqual(saving, ["webkit-cache"])

    def test_the_phone_job_reads_the_cache_the_main_job_writes(self):
        text = (ROOT / ".github/workflows/ci.yml").read_text()
        jobs = SecretJobsRunNoChangeCodeTest.jobs(text)
        key = lambda job: set(re.findall(r"key: (webkit-\S+.*)", job))
        self.assertEqual(len(key(jobs["webkit-cache"])), 1)
        self.assertEqual(key(jobs["phone"]), key(jobs["webkit-cache"]))
        self.assertIn("actions/cache/restore@", jobs["phone"])
        self.assertNotIn("actions/cache/save@", jobs["phone"])


class SecretJobsRunNoChangeCodeTest(unittest.TestCase):
    """A pull request's own code may be an agent's: a job that holds a secret runs no file of the change.

    Such a job may run only files from a checkout of main, or hand the secret to a reusable workflow of another
    repository pinned to a commit. The change itself may be checked out only into a folder of its own, as data."""

    @staticmethod
    def jobs(text):
        """The jobs of a workflow as {name: text}, read from the text (two-space job keys under `jobs:`)."""
        lines = text.splitlines()
        if "jobs:" not in lines:
            return {}
        out, name = {}, None
        for line in lines[lines.index("jobs:") + 1:]:
            m = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", line)
            if m:
                name = m.group(1)
                out[name] = []
            elif line and not line.startswith(" "):
                break
            elif name:
                out[name].append(line)
        return {k: "\n".join(v) for k, v in out.items()}

    @staticmethod
    def steps(job):
        """Each step of a job as its text."""
        return [s for s in re.split(r"\n(?=      - )", job) if s.lstrip().startswith("- ")]

    def problems(self, job):
        """What lets the job's secret reach code from the change, as a list of reasons (empty: none)."""
        if not re.search(r"secrets\.|secrets: inherit", job):
            return []
        reusable = re.search(r"^    uses: (\S+)", job, re.M)
        if reusable:
            where = reusable.group(1)
            return [] if re.fullmatch(r"[\w.-]+/[\w.-]+/\S+@[0-9a-f]{40}", where) else [f"hands a secret to {where}"]
        trusted, out = [], []
        for step in self.steps(job):
            if "actions/checkout@" in step:
                path = re.search(r"^\s+path: (\S+)", step, re.M)
                if re.search(r"^\s+ref: main\s*$", step, re.M) and path:
                    trusted.append(path.group(1))
                elif not path:
                    out.append("checks the change out into the workspace itself, where a command would run it")
            elif re.search(r"^\s+(- )?uses: \./", step, re.M):
                out.append("runs an action from the change")
        for step in self.steps(job):
            run = re.search(r"^\s+run: ?(.*)$", step, re.M)
            if not run:
                continue
            script = step[run.start():]
            for word in ("make", "npm", "npx", "node", "cargo", "bash", "sh", "source"):
                if re.search(rf"(^|[\s;&|(]){word}\s", script):
                    out.append(f"runs `{word}`")
            for file in re.findall(r"(\S+\.(?:py|sh|mjs|js))\b", script):
                if not any(f"/{p}/" in file or file.startswith(f"{p}/") for p in trusted):
                    out.append(f"runs {file}, which is not main's")
            if re.search(r"(^|\s)\./", script):
                out.append("runs a file by ./")
        return out

    def test_no_job_that_holds_a_secret_runs_the_changes_code(self):
        held = 0
        for path in sorted((ROOT / ".github/workflows").glob("*.yml")):
            text = path.read_text()
            head = text.split("\njobs:", 1)[0]
            self.assertNotIn("secrets.", head, f"{path.name}: a secret outside a job reaches every job")
            for name, job in self.jobs(text).items():
                held += bool(re.search(r"secrets\.|secrets: inherit", job))
                self.assertEqual(self.problems(job), [], f"{path.name}, job {name}")
        self.assertGreaterEqual(held, 2, "the check found no job that holds a secret: it no longer reads the files")

    def test_the_rule_refuses_what_it_should(self):
        co = "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1"
        env = "        env:\n          X: ${{ secrets.X }}\n"
        def job(*steps):
            return "    runs-on: ubuntu-24.04\n    steps:\n" + "".join(steps)
        main = f"      - uses: {co}\n        with:\n          ref: main\n          path: checker\n"
        tree = f"      - uses: {co}\n        with:\n          path: tree\n"
        plain = f"      - uses: {co}\n"
        ok = job(main, tree, "      - name: c\n" + env + '        run: python3 -I "$GITHUB_WORKSPACE/checker/scripts/c.py" tree\n')
        self.assertEqual(self.problems(ok), [])
        self.assertTrue(self.problems(job(plain, "      - name: c\n" + env + "        run: make public\n")))
        self.assertTrue(self.problems(job(main, tree, "      - name: c\n" + env + "        run: python3 tree/scripts/c.py\n")))
        self.assertTrue(self.problems(job(main, tree, "      - name: c\n" + env + "        run: |\n          cd tree && make lint\n")))
        self.assertTrue(self.problems(job(main, tree, "      - uses: ./.github/actions/x\n" + env)))
        self.assertTrue(self.problems("    uses: ./.github/workflows/x.yml\n    secrets: inherit\n"))
        self.assertTrue(self.problems("    uses: o/r/.github/workflows/x.yml@main\n    secrets:\n      a: ${{ secrets.A }}\n"))
        self.assertEqual(self.problems("    uses: o/r/.github/workflows/x.yml@" + "a" * 40 + "\n    secrets:\n      a: ${{ secrets.A }}\n"), [])
        self.assertEqual(self.problems(job(plain, "      - run: make ci\n")), [], "a job with no secret may run anything")


class CheckBranchSecretsTest(unittest.TestCase):
    """A workroom-check/ branch holds an agent's commit, and CI runs its code: no secret or token may reach it."""
    GUARD = "!startsWith(github.ref, 'refs/heads/workroom-check/') && "

    @staticmethod
    def fires_on_check_branches(text):
        """Whether a workflow's `on: push` runs for a workroom-check/ branch (read from the text, the way it is written
        here: `branches: [...]` on one line)."""
        import fnmatch
        lines = text.splitlines()
        if "on:" not in lines:
            return False
        block = []
        for line in lines[lines.index("on:") + 1:]:
            if line and not line.startswith(" "):
                break
            block.append(line)
        push, inside = None, False
        for line in block:
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            if not line.startswith("   "):  # a key of `on:` itself
                inside = line.strip() == "push:"
                if inside:
                    push = []
            elif inside:
                push.append(line.strip())
        if push is None:
            return False
        branches = next((x for x in push if x.startswith("branches:")), None)
        if branches is None:
            return not any(x.startswith("tags:") for x in push)  # a push with no filter runs for every branch
        names = [n.strip().strip("\"'") for n in branches.split("[", 1)[1].rstrip("]").split(",")]
        return any(fnmatch.fnmatch("workroom-check/t1", n.replace("**", "*")) for n in names)

    def test_no_secret_or_token_reaches_a_check_branch(self):
        uses = re.compile(r"\$\{\{([^}]*)\}\}")
        for path in sorted((ROOT / ".github/workflows").glob("*.yml")):
            text = path.read_text()
            if not self.fires_on_check_branches(text):
                continue
            for expression in uses.findall(text):
                if "secrets." in expression or "github.token" in expression:
                    self.assertIn(self.GUARD, expression, f"{path.name}: ${{{{{expression}}}}} reaches workroom-check/ pushes")
            self.assertNotIn("secrets: inherit", text, path.name)

    def test_which_workflows_run_on_check_branches_is_read_right(self):
        self.assertTrue(self.fires_on_check_branches("on:\n  push:\n    branches: [main, \"workroom-check/**\"]\n"))
        self.assertTrue(self.fires_on_check_branches("on:\n  push:\n  pull_request:\n"))
        self.assertFalse(self.fires_on_check_branches("on:\n  push:\n    tags: [\"v*\"]\n  pull_request:\n"))
        self.assertFalse(self.fires_on_check_branches("on:\n  pull_request:\n    types: [opened]\n"))
        self.assertFalse(self.fires_on_check_branches("on:\n  push:\n    branches: [main]\n"))
        self.assertTrue(self.fires_on_check_branches((ROOT / ".github/workflows/ci.yml").read_text()))
