"""CI's shortcuts never leave a check out.

CI splits the flow and the page tests between runners (`--shard K/N`), and the merge queue does not test again a tree
that already passed every job in its pull request's CI (scripts/ci_tested_tree.py). Both only save time: every part and
file runs in exactly one share, and the queue skips only for an artifact of a run of this repository, for the head
commit it holds, on the very same tree.
"""
import importlib.util
import json
import pathlib
import re
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
TESTS = ROOT / "crates/workroom/tests"


def load(path, name):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


side_by_side = load(ROOT / "scripts/side_by_side.py", "side_by_side")
tested_tree = load(ROOT / "scripts/ci_tested_tree.py", "ci_tested_tree")
DURATIONS = json.loads((TESTS / "durations.json").read_text())


def flow_parts():
    """LATER of flow.py, read as text: importing flow.py would import every part."""
    text = (TESTS / "flow.py").read_text()
    block = re.search(r"^LATER = \[(.*?)\]", text, re.M | re.S).group(1)
    return re.findall(r'"(\w+)"', block)


def page_files():
    return ["page.mjs"] + sorted(p.name for p in TESTS.glob("pages-*.mjs"))


class SharesTest(unittest.TestCase):
    def check_split(self, names, table):
        weight = lambda n: table.get(n, side_by_side.UNLISTED)
        for n in (1, 2, 3):
            shares = side_by_side.split(names, weight, n)
            self.assertEqual(len(shares), n)
            together = [x for share in shares for x in share]
            self.assertEqual(sorted(together), sorted(names), "a name left out or run twice")
            self.assertEqual(shares, side_by_side.split(list(reversed(names)), weight, n), "the split depends on order")
        a, b = side_by_side.split(names, weight, 2)
        total = sum(map(weight, names))
        self.assertLess(abs(sum(map(weight, a)) - sum(map(weight, b))), max(map(weight, names)) + 1, (total, a, b))

    def test_the_flow_parts_split_in_shares_that_hold_each_once(self):
        self.check_split(flow_parts(), DURATIONS["flow"])

    def test_the_page_files_split_in_shares_that_hold_each_once(self):
        self.check_split(page_files(), DURATIONS["page"])

    def test_the_table_names_only_parts_and_files_that_exist(self):
        self.assertEqual(sorted(set(DURATIONS["flow"]) - set(flow_parts())), [])
        self.assertEqual(sorted(set(DURATIONS["page"]) - set(page_files())), [])

    def test_a_command_weighs_what_its_test_file_took(self):
        weight = side_by_side.command_weight(DURATIONS["page"])
        self.assertEqual(weight("node crates/workroom/tests/pages-layout.mjs target/debug/workroom"), DURATIONS["page"]["pages-layout.mjs"])
        self.assertEqual(weight("node crates/workroom/tests/pages-new-one.mjs target/debug/workroom"), side_by_side.UNLISTED)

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


TREE, HEAD, REPO_ID = "a" * 40, "b" * 40, 7


def artifact(**change):
    a = {"name": "passed-tree-" + TREE, "expired": False,
         "workflow_run": {"id": 1, "head_sha": HEAD, "repository_id": REPO_ID, "head_repository_id": REPO_ID}}
    run = change.pop("run", {})
    a.update(change)
    a["workflow_run"].update(run)
    return a


def api_with(artifacts, tree=TREE, head=HEAD):
    def api(path):
        if "/git/commits/" in path:
            return {"tree": {"sha": tree}}
        if "/pulls/" in path:
            return {"head": {"sha": head}}
        if "/actions/artifacts" in path:
            return {"artifacts": artifacts}
        return {"id": REPO_ID}
    return api


QUEUE = {"GITHUB_EVENT_NAME": "merge_group", "GITHUB_REPOSITORY": "o/r", "GITHUB_SHA": "c" * 40,
         "GITHUB_REF": "refs/heads/gh-readonly-queue/main/pr-343-" + "d" * 40}


class TestedTreeTest(unittest.TestCase):
    def test_the_queue_skips_a_tree_its_pull_requests_ci_passed(self):
        skip, tree, why = tested_tree.decide(QUEUE, api_with([artifact()]))
        self.assertTrue(skip, why)
        self.assertEqual(tree, TREE)

    def test_the_queue_tests_in_full_when_anything_differs(self):
        cases = {
            "another tree (main moved)": api_with([artifact(name="passed-tree-" + "e" * 40)]),
            "no artifact": api_with([]),
            "an expired one": api_with([artifact(expired=True)]),
            "a run of another head commit": api_with([artifact(run={"head_sha": "f" * 40})]),
            "a run from a fork": api_with([artifact(run={"head_repository_id": 99})]),
            "a run of another repository": api_with([artifact(run={"repository_id": 99})]),
        }
        for what, api in cases.items():
            with self.subTest(what):
                skip, _, why = tested_tree.decide(QUEUE, api)
                self.assertFalse(skip, why)

    def test_a_pull_request_always_runs_in_full(self):
        env = dict(QUEUE, GITHUB_EVENT_NAME="pull_request")
        self.assertFalse(tested_tree.decide(env, api_with([artifact()]))[0])

    def test_a_queue_branch_without_a_pull_request_number_runs_in_full(self):
        env = dict(QUEUE, GITHUB_REF="refs/heads/gh-readonly-queue/main/something")
        self.assertFalse(tested_tree.decide(env, api_with([artifact()]))[0])

    def test_main_after_the_queue_does_not_test_again(self):
        env = dict(QUEUE, GITHUB_EVENT_NAME="push", GITHUB_REF="refs/heads/main")
        self.assertTrue(tested_tree.decide(env, api_with([]))[0])

    def test_a_push_to_another_branch_runs_in_full(self):
        env = dict(QUEUE, GITHUB_EVENT_NAME="push", GITHUB_REF="refs/heads/workroom-check/t12")
        self.assertFalse(tested_tree.decide(env, api_with([artifact()]))[0])

    def test_the_pull_request_number_is_read_from_the_queue_branch(self):
        self.assertEqual(tested_tree.pull_number("refs/heads/gh-readonly-queue/main/pr-343-5258d67051e24017b12a42c76faa370e3b975be8"), 343)
        self.assertIsNone(tested_tree.pull_number("refs/heads/main"))


class WorkflowTest(unittest.TestCase):
    def test_the_pull_request_run_names_the_tree_only_after_every_job_passed(self):
        text = (ROOT / ".github/workflows/ci.yml").read_text()
        checks = text[text.index("\n  checks:"):text.index("\n  secrets:")]
        self.assertLess(checks.index("Every part of make ci passed"), checks.index("passed-tree-"))
        self.assertIn("needs: [tested, lint, flow, page, phone, old-git]", checks)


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
