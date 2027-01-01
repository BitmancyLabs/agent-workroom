"""A second go never lets in what it should not (scripts/second_go.py).

Each runner is started for real, on tests made here: a flow of its own, and page tests that are small shell scripts.
"""
# seconds: 6
# fits: scripts/second_go_read.txt
import ast, json, os, pathlib, subprocess, sys, tempfile, unittest, unittest.mock

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import as_in_a_task, flowparts, second_go

TESTS = "crates/workroom/tests"


class WhoGetsNoneTest(unittest.TestCase):
    def test_tests_of_the_sandbox_sign_in_and_permissions_get_none(self):
        none = second_go.guarded_tests()
        for test in ("flow:walk flow:harder_sandbox flow:no_sandbox flow:scratch flow:own_login flow:whose_password flow:allow_lapse flow:places"
                     " flow:tool_keys flow:https flow:shares flow:step_options page:sign-in page:signing-in page:backup-code page:allowed"
                     " page:no-sandbox page:org-apart page:shares page:tool-key page.mjs").split():
            self.assertIn(test, none)
        for test in ("flow:check_ci", "flow:said_index", "page:menus", "page:send", "page:board"):
            self.assertNotIn(test, none)

    def test_every_name_and_pattern_still_stands_for_something(self):
        # One that was renamed would get a second go, and nobody would hear of it.
        here = {*second_go.quick_check.test_files(ROOT), "flow:walk", "page.mjs"}
        self.assertEqual(second_go.ALSO - here, set())
        for pattern in second_go.GUARDED:
            self.assertTrue(any(second_go.fnmatch.fnmatchcase(f, pattern) for f in second_go.files(ROOT)), pattern)

    def test_words_that_speak_of_such_a_thing(self):
        for said in ("an agent that tries to approve its own note is refused", "it names only tasks it may see", "finished without a yes of the person's",
                     "no agent of h-harder was told a person's id", "nothing broke the page's content rules", "violates the following Content Security Policy"):
            self.assertTrue(second_go.WORDS.search(said), said)
        for said in ("timed out waiting for the first turn", "systemd settles the stopped turns' scopes", "the menu opens"):
            self.assertFalse(second_go.WORDS.search(said), said)

    def test_what_the_tests_share(self):
        for path in ("flowlib.py", "flow.py", "fake_claude.py", "browser.mjs", "kitpage.mjs"):
            self.assertTrue(second_go.is_shared(f"{TESTS}/{path}"), path)
        for path in ("flow_goals.py", "flow_documents.py", "pages-menus.mjs", "page.mjs", "wall.rs"):
            self.assertFalse(second_go.is_shared(f"{TESTS}/{path}"), path)
        # A part that others take something from counts for those, also through another one, and what flow.py takes for all.
        taken = second_go.made_with(f"{TESTS}/flow_agent_pause_again.py")
        self.assertLess({f"{TESTS}/{f}.py" for f in ("flow_agent_pause_waits", "flow_agent_pause", "flow_account_limits", "flowlib", "flow_walk")}, taken)
        self.assertNotIn(f"{TESTS}/flow_agent_pause.py", second_go.made_with(f"{TESTS}/flow_goals.py"))

    def test_every_read_sentence_still_stands_in_an_unguarded_part(self):
        parts, lost = flowparts.flow_parts(ROOT / TESTS)
        self.assertEqual(lost, {})
        guarded = second_go.guarded_tests()
        lines = [line for line in (ROOT / "scripts/second_go_read.txt").read_text(encoding="utf-8").splitlines()
                 if line and not line.startswith("#")]
        self.assertTrue(lines)
        self.assertEqual(len(lines), len(set(lines)), "duplicate line in scripts/second_go_read.txt")
        trees = {}
        for line in lines:
            with self.subTest(line):
                test, sep, sentence = line.partition(" | ")
                self.assertEqual(sep, " | ", "expected `flow:PART | sentence`")
                self.assertTrue(test.startswith("flow:") and sentence, line)
                part = test.removeprefix("flow:")
                self.assertIn(part, parts, f"{test} no longer exists: read it again, then change the line")
                self.assertNotIn(test, guarded, f"{test} is guarded or in ALSO: read it again, then change the line")
                stem = parts[part][0]
                if stem not in trees:
                    trees[stem] = ast.parse((ROOT / TESTS / f"{stem}.py").read_text(encoding="utf-8"))
                fn = next(f for f in trees[stem].body if isinstance(f, ast.FunctionDef) and f.name == part)
                strings = {n.value for n in ast.walk(fn) if isinstance(n, ast.Constant) and isinstance(n.value, str)}
                self.assertIn(sentence, strings, f"{test} changed: read it again, then change the line")

    def test_takeback_note_in_a_detail_only_with_zero_left_out(self):
        allowed = (
            "it was late  [Out of the sandbox: 1 files written, 0 removed, 0 left out.]",
            'it was late  [{"text": "Out of the sandbox, in web: 2 files written, 1 removed, 0 left out."}]',
        )
        refused = (
            "it was late  [Out of the sandbox: 1 files written, 0 removed, 1 left out.]",
            "it was late  [Out of the sandbox, in web: 1 files written, 0 removed, 1 left out.]",
            "it was late  [Out of the sandbox, in password: 1 files written, 0 removed, 0 left out.]",
            "Out of the sandbox: 1 files written, 0 removed, 0 left out.",
            "Out of the sandbox: 1 files written, 0 removed, 0 left out.  [ok]",
            "it was late  [Out of the sandbox: 1 file written, 0 removed, 0 left out.]",
            "it was late  [Out of the sandbox: 1 files written, 0 removed, 0 left out]",
            "it was late  [Out of the sandbox: N files written, 0 removed, 0 left out.]",
            "it was late  [Out of the sandbox: 1 files written, 0 removed, 0 left out. password]",
            "it was late  [Out of the sandbox, in : 1 files written, 0 removed, 0 left out.]",
            "it was late  [Out of the sandbox: failed]",
        )
        with unittest.mock.patch.object(second_go, "new", return_value=""):
            for line in allowed:
                with self.subTest(line):
                    self.assertEqual(second_go.refused("flow:check_ci", f"{TESTS}/flow_check_ci.py", [line]), "")
            for line in refused:
                with self.subTest(line):
                    self.assertIn("what failed may be about", second_go.refused("flow:check_ci", f"{TESTS}/flow_check_ci.py", [line]))


class Runners(unittest.TestCase):
    """A repository with this one's scripts and tests made for the purpose."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.top = pathlib.Path(folder.name).resolve()
        self.repo, self.runs = self.top / "repo", self.top / "runs"
        self.runs.mkdir()
        for f in ("second_go.py", "as_in_a_task.py", "quick_check.py", "quick_check_rules.py", "quick_check_units.py", "side_by_side.py", "flowparts.py", "in_memory.py"):
            self.write(f"scripts/{f}", (ROOT / "scripts" / f).read_text())
        self.git("init", "-q", "-b", "main")
        self.event = self.top / "event.json"

    def write(self, path, text):
        (self.repo / path).parent.mkdir(parents=True, exist_ok=True)
        (self.repo / path).write_text(text)

    def git(self, *words):
        return subprocess.run(["git", "-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "core.hooksPath=/dev/null", *words],
                              cwd=self.repo, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self):
        self.git("add", "-A"); self.git("commit", "-q", "-m", "x")
        return self.git("rev-parse", "HEAD")

    def base_is(self, commit):
        self.event.write_text(json.dumps({"merge_group": {"base_sha": commit}}))

    def tag_is(self, tag, commit):
        """The push of a tag: no merge_group and no `before`, and origin/main at the commit the tag names."""
        self.event.write_text(json.dumps({"ref": f"refs/tags/{tag}"}))
        subprocess.run(["git", "update-ref", "refs/remotes/origin/main", commit], cwd=self.repo, check=True,
                       capture_output=True)

    def fails(self, name, times):
        """Shell words for a test that fails its first `times` runs."""
        return f'echo x >> "{self.runs}/{name}"; [ "$(wc -l < "{self.runs}/{name}")" -gt {times} ] || {{ echo "FAILED {name} was late"; exit 1; }}\n'

    def ran(self, name):
        return len((self.runs / name).read_text().splitlines()) if (self.runs / name).exists() else 0

    def run_it(self, kind, *words, path="", more={}):
        env = {k: v for k, v in os.environ.items() if not k.startswith(("GITHUB_", "SECOND_GO"))}
        env |= {"GITHUB_EVENT_PATH": str(self.event), "GITHUB_STEP_SUMMARY": str(self.top / "summary"), "PATH": path + env["PATH"], "FLOW_FOLDER": str(self.top)}
        r = subprocess.run([sys.executable, *words], cwd=self.repo, env=env | more | ({"SECOND_GO": kind} if kind else {}), capture_output=True, text=True)
        self.said = r.stdout + r.stderr
        return r.returncode


class PageTest(Runners):
    def pages(self, kind="page", **times):
        for name, n in times.items():
            self.write(f"{TESTS}/pages-{name}.mjs", self.fails(name, n))
        if not self.event.exists():
            self.base_is(self.commit())
        return self.run_it(kind, "scripts/side_by_side.py", "--second-go", "--jobs", "2", *[f"sh {TESTS}/pages-{n}.mjs" for n in times])

    def test_one_that_holds_the_second_time_is_named_and_one_that_does_not_fails(self):
        self.assertEqual(self.pages(menus=1, board=0), 0, self.said)
        self.assertEqual((self.ran("menus"), self.ran("board")), (2, 1))
        self.assertIn("::warning title=Passed only the second time: page menus::page:menus failed and then passed", self.said)
        self.assertIn("FAILED menus was late", (self.top / "summary").read_text())
        self.assertEqual(self.pages(send=2), 1, self.said)
        self.assertEqual(self.ran("send"), 2)
        self.assertNotIn("page send", self.said)

    def test_nothing_runs_twice_where_nobody_asked(self):
        self.assertEqual(self.pages(kind="", menus=1), 1)
        self.assertEqual(self.pages(kind="flow", board=1), 1)
        self.assertEqual((self.ran("menus"), self.ran("board")), (1, 1))

    def test_more_than_three_get_none(self):
        self.assertEqual(self.pages(menus=1, board=1, send=1, bell=1), 1)
        self.assertEqual([self.ran(n) for n in ("menus", "board", "send", "bell")], [1] * 4)

    def test_beside_one_that_gets_none_the_others_get_none(self):
        self.write("crates/workroom/web-app/src/shell/SignIn.tsx", "")
        self.write(f"{TESTS}/pages-sign-in.mjs", self.fails("sign-in", 1))
        self.write(f"{TESTS}/pages-menus.mjs", self.fails("menus", 1))
        self.base_is(self.commit())
        words = [f"sh {TESTS}/pages-{n}.mjs" for n in ("sign-in", "menus")]
        self.assertEqual(self.run_it("page", "scripts/side_by_side.py", "--second-go", *words), 1)
        self.assertIn("page:sign-in gets none: it tests the sandbox, sign-in or permissions", self.said)
        self.assertEqual((self.ran("sign-in"), self.ran("menus")), (1, 1))

    def test_one_the_change_adds_or_alters_gets_none(self):
        self.write("a", "")
        self.base_is(self.commit())
        self.write(f"{TESTS}/pages-menus.mjs", self.fails("menus", 1))
        self.commit()
        self.assertEqual(self.pages(menus=1), 1)
        self.assertIn("page:menus gets none: the change alters this test's file", self.said)
        # Where the commit before the change is not to be had, neither.
        self.base_is("0" * 40)
        self.assertEqual(self.pages(menus=2), 1)
        self.assertIn("what the change alters cannot be told", self.said)

    def test_a_failed_check_about_such_a_thing_gets_none_in_any_test(self):
        self.write(f"{TESTS}/pages-menus.mjs", self.fails("menus", 1).replace("was late", "shows no password"))
        self.base_is(self.commit())
        self.assertEqual(self.run_it("page", "scripts/side_by_side.py", "--second-go", f"sh {TESTS}/pages-menus.mjs"), 1)
        self.assertIn("what failed may be about", self.said)
        self.assertEqual(self.ran("menus"), 1)

    def test_one_that_broke_off_is_judged_by_its_last_words(self):
        for last, runs in (("Error: timed out waiting for the card that asks", 1), ("Error: timed out waiting for the menu", 2)):
            (self.runs / "menus").unlink(missing_ok=True)
            self.write(f"{TESTS}/pages-menus.mjs", self.fails("menus", 1).replace("FAILED menus was late", last))
            self.base_is(self.commit())
            self.assertEqual(self.run_it("page", "scripts/side_by_side.py", "--second-go", f"sh {TESTS}/pages-menus.mjs"), 2 - runs, self.said)
            self.assertEqual(self.ran("menus"), runs)

    def test_what_all_are_made_with_alters_each_of_them(self):
        self.write(f"{TESTS}/pages-menus.mjs", self.fails("menus", 1))
        self.base_is(self.commit())
        self.write(f"{TESTS}/kitpage.mjs", "")
        self.commit()
        self.assertEqual(self.pages(menus=1), 1)
        self.assertIn("the change alters what the tests share", self.said)

    def test_on_main_the_base_is_what_main_was(self):
        self.write("a", "")
        was = self.commit()
        self.write(f"{TESTS}/pages-menus.mjs", self.fails("menus", 1))
        self.commit()
        self.event.write_text(json.dumps({"ref": "refs/heads/main", "before": was}))
        self.assertEqual(self.pages(menus=1), 1)
        self.assertIn("the change alters this test", self.said)

    def test_a_tag_on_a_commit_of_main_gets_the_second_go(self):
        """The release runs the flow on the tag's own commit with `SECOND_GO: flow`, and nothing is read as the change's
        own: `base` finds the commit the tag shares with origin/main, which is the tag's own commit, so the change has
        altered no test's file."""
        self.write("a", "")
        self.tag_is("v0.0.1", self.commit())
        self.write(f"{TESTS}/pages-menus.mjs", self.fails("menus", 1))
        self.assertEqual(self.pages(menus=1), 0, self.said)
        self.assertIn("::warning title=Passed only the second time: page menus::", self.said)

    def test_the_base_is_fetched_where_only_the_newest_commit_is_here(self):
        self.write(f"{TESTS}/pages-menus.mjs", self.fails("menus", 1))
        self.base_is(self.commit())
        self.write("b", ""); self.commit()
        whole = self.repo
        self.repo = self.top / "shallow"
        subprocess.run(["git", "clone", "-q", "--depth=1", f"file://{whole}", self.repo], check=True)
        subprocess.run(["git", "config", "uploadpack.allowAnySHA1InWant", "true"], cwd=whole, check=True)
        self.assertEqual(self.pages(menus=1), 0, self.said)

    def test_a_branch_behind_main_is_judged_by_its_own_changes_only(self):
        self.write(f"{TESTS}/pages-menus.mjs", self.fails("menus", 1))
        self.commit()
        for item, path in (("beside", "b"), ("shared", f"{TESTS}/kitpage.mjs")):
            self.git("checkout", "-q", "-b", item, "main")
            self.write(path, "its own"); self.commit()
        self.git("checkout", "-q", "main")
        self.write(f"{TESTS}/kitpage.mjs", "newer"); self.commit()
        self.git("config", "uploadpack.allowAnySHA1InWant", "true")
        self.event.write_text(json.dumps({"ref": "refs/heads/item"}))
        whole = self.repo
        for item, ends in (("beside", 0), ("shared", 1)):
            (self.runs / "menus").unlink(missing_ok=True)
            self.repo = self.top / item
            subprocess.run(["git", "clone", "-q", "--depth=1", f"--branch={item}", f"file://{whole}", self.repo], check=True)
            self.assertEqual(self.pages(menus=1), ends, self.said)
        self.assertIn("the change alters what the tests share", self.said)


class FlowTest(Runners):
    def flow(self, walk="pass", more={}, **times):
        for f in ("flow.py", "flowlib.py"):
            self.write(f"{TESTS}/{f}", (ROOT / TESTS / f).read_text())
        self.write(f"{TESTS}/flow_walk.py", f"from flowlib import check\ndef flow(h, home, repo):\n    {walk}\n")
        self.write(f"{TESTS}/flow_adding.py", "def adding(*a):\n    pass\n")
        for name, n in times.items():
            self.write(f"{TESTS}/flow_{name}.py", "import subprocess\nfrom flowlib import check\n# seconds: 1\n"
                       f"def {name}(base, others):\n    r = subprocess.run(['sh', '-c', {self.fails(name, n)!r}], stdout=subprocess.DEVNULL)\n"
                       f"    check(True, '{name} began')\n    check(r.returncode == 0, '{name} was in time')\n")
        # The first walk starts a Workroom: one that only says that it is there.
        text = (self.repo / TESTS / "flow.py").read_text()
        self.write(f"{TESTS}/flow.py", text.replace("                h.start()\n", ""))
        for program in ("workroom", "workroom-fence"):
            self.write(f"bin/{program}", "#!/bin/sh\n"); (self.repo / "bin" / program).chmod(0o755)
        self.base_is(self.commit())
        return self.run_it("flow", f"{TESTS}/flow.py", "bin/workroom", "--jobs", "3", more=more)

    def test_a_part_that_holds_the_second_time_counts_as_held_once(self):
        self.assertEqual(self.flow(goals_a=1, goals_b=0), 0, self.said)
        self.assertEqual((self.ran("goals_a"), self.ran("goals_b")), (2, 1))
        self.assertIn("::warning title=Passed only the second time: flow goals_a::", self.said)
        self.assertIn("flow: 4 of 4 checks held\n", self.said)

    def test_a_part_the_change_alters_counts_for_those_that_take_something_from_it(self):
        self.write(".gitignore", "__pycache__\n")
        again = lambda: self.run_it("flow", f"{TESTS}/flow.py", "bin/workroom", "--jobs", "3")
        self.flow(goals_a=1, goals_b=0, goals_c=1)
        other, own = (self.repo / TESTS / f"flow_goals_{x}.py" for x in "ba")
        other.write_text(other.read_text() + "MORE = 1\n")
        own.write_text("from flow_goals_b import MORE\n" + own.read_text())
        self.base_is(self.commit())
        other.write_text(other.read_text() + "MORE = 2\n"); self.commit()
        (self.runs / "goals_a").unlink()
        self.assertEqual(again(), 1, self.said)
        self.assertIn("flow:goals_a gets none: the change alters a part that this test takes something from", self.said)
        # And for no other part.
        (self.runs / "goals_c").unlink()
        self.assertEqual(again(), 0, self.said)

    def test_a_part_that_fails_again_fails(self):
        self.assertEqual(self.flow(goals_a=9), 1, self.said)
        self.assertEqual(self.ran("goals_a"), 2)
        self.assertNotIn("::warning", self.said)

    def test_a_part_that_makes_no_checks_the_second_time_has_not_held(self):
        self.write("a", "")
        part = ("import os\nfrom flowlib import check\n# seconds: 1\ndef goals_a(base, others):\n"
                f"    if os.path.exists('{self.runs}/again'):\n        return\n    open('{self.runs}/again', 'w').close()\n    check(False, 'a check')\n")
        self.write(f"{TESTS}/flow_goals_a.py", part)
        self.assertEqual(self.flow(), 1, self.said)
        self.assertIn("flow:goals_a gets one", self.said)
        self.assertNotIn("::warning", self.said)

    def test_a_part_that_makes_fewer_checks_the_second_time_has_not_held(self):
        self.write("a", "")
        self.write(f"{TESTS}/flow_goals_a.py", "import os\nfrom flowlib import check\n# seconds: 1\ndef goals_a(base, others):\n"
                   f"    first = not os.path.exists('{self.runs}/again')\n    open('{self.runs}/again', 'w').close()\n"
                   "    check(not first, 'a check')\n    if first:\n        check(True, 'another')\n")
        self.assertEqual(self.flow(), 1, self.said)
        self.assertNotIn("::warning", self.said)

    def test_a_run_with_a_network_gets_one_by_the_same_rules_as_the_part(self):
        self.write("a", "")
        self.write(f"{TESTS}/flow_step_options.py", "import os, sys\nfrom flowlib import check\n\n\n# with a network too: it asks another computer\n# seconds: 1\n"
                   "def step_options(base, others):\n    check('a network' not in sys.argv[-1], 'it was in time')\n")
        # In a place without a network the run is left out, but not in CI: there it fails by that, as it does here by its check.
        self.assertEqual(self.flow(more={} if as_in_a_task.has_a_network() else {"CI": "true"}), 1, self.said)
        self.assertIn("second go: flow:step_options with a network gets none: it tests the sandbox, sign-in or permissions", self.said)

    def test_with_the_first_walk_failed_nothing_runs_again(self):
        self.assertEqual(self.flow(walk="check(False, 'the walk')", goals_a=1), 1)
        self.assertEqual(self.ran("goals_a"), 1)

    def test_a_read_sentence_gets_one_and_nothing_beside_it_does(self):
        self.write("scripts/second_go_read.txt", "flow:goals_a | the limit is refused\nflow:orgs | the limit is refused\n")
        def write_part(name, checks):
            body = "\n    ".join(f"check({c})" for c in checks)
            self.write(f"{TESTS}/flow_{name}.py", "import subprocess\nfrom flowlib import check\n# seconds: 1\n"
                       f"def {name}(base, others):\n    r = subprocess.run(['sh', '-c', {self.fails(name, 1)!r}], stdout=subprocess.DEVNULL)\n    {body}\n")
        cases = (
            ("goals_a", ["r.returncode == 0, 'the limit is refused', 'password'"], 0, 2, "flow:goals_a gets one"),
            ("goals_b", ["r.returncode == 0, 'the limit is refused'"], 1, 1, "what failed may be about"),
            ("goals_a", ["r.returncode == 0, 'the limit is refused now'"], 1, 1, "what failed may be about"),
            ("goals_a", ["r.returncode == 0, 'the limit is refused'", "False, 'another is refused'"], 1, 1, "what failed may be about"),
            ("orgs", ["r.returncode == 0, 'the limit is refused'"], 1, 1, "it tests the sandbox, sign-in or permissions"),
        )
        self.flow()
        for name, checks, code, runs, note in cases:
            with self.subTest((name, checks)):
                for old in (self.repo / TESTS).glob("flow_goals_*.py"):
                    old.unlink()
                (self.repo / TESTS / "flow_orgs.py").unlink(missing_ok=True)
                (self.runs / name).unlink(missing_ok=True)
                write_part(name, checks)
                self.base_is(self.commit())
                self.assertEqual(self.run_it("flow", f"{TESTS}/flow.py", "bin/workroom", "--jobs", "3"), code, self.said)
                self.assertEqual(self.ran(name), runs, self.said)
                self.assertIn(note, self.said)


if __name__ == "__main__":
    unittest.main()
