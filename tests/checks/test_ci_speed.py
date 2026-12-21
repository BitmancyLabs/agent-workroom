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
        self.assertEqual(weight("node crates/workroom/tests/pages-layout-narrow.mjs target/debug/workroom"), DURATIONS["page"]["pages-layout-narrow.mjs"])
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
        self.assertIn("needs: [tested, names, lint, flow, page, phone, old-git]", checks)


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
