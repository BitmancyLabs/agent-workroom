"""Tests for scripts/quick_check.py: the tests that fit are picked for each kind of file, one that nothing leads to is
never silently left out, and a failure is said before the run ends."""
import contextlib
import fnmatch
import io
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import textwrap
import threading
import time
import unittest
import unittest.mock

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import quick_check as qc
from quick_check_rules import NO_SYSTEMD, RULES, WIDE

APP = "crates/workroom/web-app/src/"
ENGINE = "crates/workroom/src/engine/"


def small_tree(top):
    """A repository with one of each kind, and tests that no rule and no name leads to."""
    files = {
        "crates/workroom/Cargo.toml": 'agent = { path = "../agent" }',
        "crates/agent/Cargo.toml": "",
        "crates/workroom/src/engine/goals.rs": "",
        "crates/workroom/tests/flow_walk.py": "", "crates/workroom/tests/flow_goals.py": "def goals(base, others): pass\n",
        "crates/workroom/tests/flow_brand_new.py": "def brand_new(base, others): pass\n",
        "crates/workroom/tests/flow_forgotten.py": "", "crates/workroom/tests/pages-nobody-knows.mjs": "",
        "crates/workroom/tests/flow_says_so.py": f"# fits: {ENGINE}goals.rs {ENGINE}new*\ndef says_so(base, others): pass\n",
        "crates/workroom/tests/pages-says-so.mjs": f"// What it holds.\n// fits: {ENGINE}goals.rs\n",
        "tests/checks/test_of_something_else.py": "", "scripts/none.py": "",
    }
    for name, text in files.items():
        (top / name).parent.mkdir(parents=True, exist_ok=True)
        (top / name).write_text(text)
    return top


class Picks(unittest.TestCase):
    def test_the_tests_that_fit_are_picked_for_each_kind_of_file(self):
        for path, fits in {
            ENGINE + "goals.rs": "unit:workroom flow:goals page:goals",
            ENGINE + "probe.rs": "unit:workroom flow:local_models page:local-models",
            ENGINE + "turn/stream.rs": "unit:workroom flow:walk flow:live_stream",
            "crates/agent/src/pi.rs": "unit:agent unit:workroom flow:pi_flow pi-tools.mjs",
            "crates/worktree/src/merge.rs": "unit:worktree unit:workroom flow:combine",
            "crates/proxy/src/server.rs": "unit:proxy unit:agent unit:workroom flow:local_models",
            APP + "pages/Goals.tsx": "types web-lib.mjs page:goals",
            APP + "views/settings/ProjectSettingsDialog.tsx": "types page:settings-search page:quick-check",
            "crates/workroom/web/signin.html": "page:sign-in",
            "crates/workroom/tests/flow_workflows.py": "flow:workflows flow:blank_endings",
            "crates/workroom/tests/pages-bell.mjs": "page:bell",
            "crates/workroom/tests/web-lib.mjs": "web-lib.mjs",
            "crates/workroom/tests/fake_acp.py": "flow:acp_flow flow:pi_flow",
            "tests/checks/test_version.py": "checks:version",
            "scripts/version.py": "checks:version",
            "docs/workflows.md": "unit:workroom checks:repo_address",
            "docs/changes/a-note.md": "checks:changelog",
            "Makefile": "checks:make_ci",
        }.items():
            with self.subTest(path):
                got = qc.pick([path], [])
                self.assertLessEqual(set(fits.split()), set(got.why), path)
                self.assertEqual(got.unknown, [])

    def test_a_page_change_gets_no_unit_tests_and_a_removed_file_counts_too(self):
        self.assertNotIn("unit:workroom", qc.pick([APP + "pages/Goals.tsx"], []).why)
        self.assertIn("flow:goals", qc.pick([], [ENGINE + "goals.rs"]).why)

    def test_a_file_no_rule_knows_is_said_and_gets_the_unit_tests_and_the_first_walk(self):
        got = qc.pick(["something/two words.xyz"], [])
        self.assertEqual(got.unknown, ["something/two words.xyz"])
        run, _ = qc.shorten(got, lambda t: 500)
        self.assertLessEqual({"flow:walk", "unit:workroom", "unit:agent"}, set(run), "whatever time they take")

    def test_a_new_file_that_only_a_line_for_every_file_of_a_kind_matches_is_not_known(self):
        for path in (ENGINE + "brand_new.rs", "scripts/brand_new.py", APP + "brandNew.ts", APP + "lib/brandNew.ts", APP + "views/BrandNew.tsx"):
            with self.subTest(path):
                got = qc.pick([path], [])
                self.assertEqual(got.unknown, [path])
                run, _ = qc.shorten(got, lambda t: 500)
                self.assertLessEqual({"flow:walk", "unit:workroom", "unit:agent"}, set(run))

    def test_every_file_that_is_here_is_known(self):
        files = [n for n in subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\0") if n]
        self.assertEqual(qc.pick(files, []).unknown, [], "add a line to scripts/quick_check_rules.py for each")

    def test_each_kind_of_the_fences_tests_runs_and_the_two_that_cannot_are_named(self):
        made = [{"manifest_path": "/x/crates/fence/Cargo.toml", "profile": {"test": True}, "executable": f"/t/{name}", "target": {"kind": [kind]}}
                for name, kind in (("fence", "lib"), ("workroom_fence", "bin"), ("brand_new", "test"))]
        with tempfile.TemporaryDirectory() as d, unittest.mock.patch.dict(os.environ):
            os.environ.pop("XDG_RUNTIME_DIR", None)
            ran = [command for command, _ in qc.commands_of("unit:fence", "", made, qc.Kept(d))]
            self.assertEqual([c[0] for c in ran], ["/t/fence", "/t/workroom_fence", "/t/brand_new"])
            self.assertEqual(qc.without_systemd("unit:fence"), [n for n in ran[0] if n in NO_SYSTEMD["unit:fence"][0]])
        self.assertIn("unit:fence", qc.pick(["crates/fence/tests/brand_new.rs"], []).why)
        for names, files in NO_SYSTEMD.values():
            text = "".join((ROOT / f).read_text() for f in files)
            self.assertEqual([n for n in names if f"fn {n}(" not in text], [], "they are still there by that name")

    def test_a_changed_test_that_never_runs_here_is_named(self):
        for path in ("crates/workroom/tests/page.mjs", "crates/fence/tests/live.py", "tests/install/service_live.py"):
            self.assertIn(path, qc.pick([path], []).not_here)
        # `install` runs the files called test_*.py beside it, not this one.
        self.assertNotIn("install", qc.pick(["tests/install/service_live.py"], []).why)
        self.assertIn("install", qc.pick(["tests/install/test_install_sh.py"], []).why)

    def test_every_test_a_rule_names_is_there_and_every_test_there_is_led_to(self):
        tests = set(qc.all_tests(ROOT))
        self.assertEqual([(p, n) for p, names in RULES + WIDE for n in names.split() if n != "none" and n not in tests], [])
        got = qc.pick([], [])
        self.assertEqual((got.orphans, got.lost), ([], {}), "say in each one's own file which files it fits: `# fits: FILE...`")
        files = qc.sources_of(ROOT)
        self.assertEqual([said for said in qc.said_in_tests(ROOT) if not (ROOT / said[0]).exists() and not fnmatch.filter(files, said[0])], [], "it fits a file that is not here")

    def test_a_new_test_file_no_rule_knows_always_runs_and_is_never_left_out_for_its_time(self):
        with tempfile.TemporaryDirectory() as d:
            root = small_tree(pathlib.Path(d))
            got = qc.pick(["crates/workroom/src/engine/goals.rs"], [], root)
            new = {"flow:brand_new", "page:nobody-knows", "checks:of_something_else"}
            self.assertEqual(set(got.orphans), new)
            run, out = qc.shorten(got, lambda t: 500)
            self.assertLessEqual(new, set(run))
            self.assertEqual(list(got.lost), ["flow_forgotten.py"], "a file with no part is said")
            self.assertLessEqual({"flow:says_so", "page:says-so"}, set(got.why), "a test's own file says which files it fits")
            got = qc.pick([ENGINE + "newest.rs"], [], root)
            self.assertEqual((got.unknown, "flow:says_so" in got.why, "page:says-so" in got.why), ([], True, False))

    def test_what_is_left_out_for_its_time_is_said_and_the_quickest_test_of_each_file_stays(self):
        got = qc.pick([ENGINE + "goals.rs", APP + "pages/Board.tsx"], [], failed=["flow:links"])
        took = {"flow:goals": 400, "page:goals": 300, "page:board": 200, "flow:links": 600}
        run, out = qc.shorten(got, lambda t: took.get(t, 1))
        self.assertLessEqual({"page:goals", "page:board", "flow:links", "unit:workroom"}, set(run))
        self.assertEqual(out, ["flow:goals"])
        self.assertEqual(set(run) | set(out), set(got.why), "nothing picked goes missing without a word")

    def test_what_failed_last_time_runs_first_then_the_quickest(self):
        took = {"a": 9, "b": 2, "c": 5, "d": 1, "e": 3}
        self.assertEqual(qc.in_order("abcde", took.get, {"a": []}, ["c"]), ["a", "c", "d", "b", "e"])

    def test_a_change_that_edits_a_test_already_there_is_told_apart_from_a_new_one(self):
        with tempfile.TemporaryDirectory() as d:
            env = {**os.environ, "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_SYSTEM": "/dev/null"}
            git = lambda *a: subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *a], cwd=d, env=env, check=True, capture_output=True, text=True).stdout.strip()
            git("init", "-q")
            old, new, source = "tests/checks/test_old one.py", "tests/checks/test_new.py", "crates/a/src/sums.rs"
            moved, shared = "crates/a/src/other.rs", "crates/a/src/shared.rs"
            top = pathlib.Path(d)

            def write(path, text):
                (top / path).parent.mkdir(parents=True, exist_ok=True)
                (top / path).write_text(text)

            rust = ("fn add() {}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n    const N: i32 = 1;\n\n    #[test]\n    fn it_adds() {\n        assert_eq!(1, 1);\n    }\n\n"
                    "    #[test]\n    fn it_stays() {\n        if true {\n        }\n    }\n}\n")
            one = "#[test]\nfn it_moves() {\n    assert!(true);\n}\n"
            write(old, "x"); write(source, rust); write(shared, rust); write(moved, "#[cfg(test)]\nmod tests {\n" + textwrap.indent(one, "    ") + "}\n")
            git("add", "-A"); git("commit", "-q", "-m", "one")
            base = git("rev-parse", "HEAD")
            with unittest.mock.patch.object(qc, "ROOT", top):
                self.assertEqual(qc.edited([old, new], [], base), [old])
                # In Rust a test stands in the file it tests. More code and a test more edit none that was there.
                write(source, rust.replace("fn add() {}", "fn add() -> i32 {\n    2\n}").replace("    #[test]\n    fn it_stays", "    #[test]\n    fn it_is_new() {}\n\n    #[test]\n    fn it_stays"))
                self.assertEqual(qc.edited([source], [], base), [])
                write(source, rust.replace("assert_eq!(1, 1)", "assert_eq!(2, 2)"))
                write(shared, rust.replace("N: i32 = 1", "N: i32 = 2"))
                self.assertEqual(qc.edited([source, shared], [], base), [f"{source} (it_adds)", f"{shared} (what its tests share)"])
                write(source, rust.replace("    #[test]\n    fn it_adds", "    #[ignore]\n    #[test]\n    fn it_adds"))
                self.assertEqual(qc.edited([source], [], base), [f"{source} (it_adds)"])
                # Taken away with its file; or only moved.
                self.assertEqual(qc.edited([], [moved], base), [f"{moved} (it_moves)"])
                write(source, rust.replace("    #[test]\n    fn it_adds", textwrap.indent(one, "    ") + "\n    #[test]\n    fn it_adds"))
                self.assertEqual(qc.edited([source], [moved], base), [])


class Runs(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.kept = qc.Kept(self.dir.name)

    def run_all(self, scripts, order=None, **more):
        """Run the Python texts of `scripts`; what was said, each with when, and what came of it."""
        said = []
        was, qc.say = qc.say, lambda text: said.append((time.time() - began, text))
        began = time.time()
        try:
            commands = lambda t: [([sys.executable, "-u", "-c", scripts[t]] if isinstance(scripts[t], str) else scripts[t], self.dir.name)]
            ends, runs, self.why = qc.run_all(order or list(scripts), commands, dict(os.environ), self.kept, **more)
        finally:
            qc.say = was
        return said, ends, runs, time.time() - began

    def test_a_failure_is_said_before_the_run_ends_and_to_a_person_with_the_file_that_holds_it_all(self):
        self.kept.by_hand = True
        said, ends, runs, took = self.run_all({
            "flow:bad": "import time, sys; print('ok     one'); print('FAILED two is three [x]'); time.sleep(3); sys.exit(1)",
            "flow:good": "import time; time.sleep(3); print('ok')"})
        at, text = next(s for s in said if "FAILED" in s[1])
        self.assertLess(at, 2.5)
        self.assertGreater(took, 2.9)
        self.assertIn("FAILED two is three [x]", text)
        file = pathlib.Path(text.split("whole output: ")[1])
        self.assertIn("ok     one", file.read_text())
        self.assertEqual(ends, {"flow:bad": "failed", "flow:good": "ok"})

    def test_after_a_failure_the_rest_goes_on_for_a_moment_and_then_stops(self):
        said, ends, _, took = self.run_all({"a": "raise SystemExit(3)", "b": "import time; time.sleep(60)", "c": "import time; time.sleep(60)"}, jobs=2, go_on=1)
        self.assertEqual(ends, {"a": "failed", "b": "stopped", "c": "stopped"})
        self.assertLess(took, 20)
        self.assertTrue(any("it ended with 3" in text for _, text in said), said)

    def test_a_program_a_test_leaves_behind_does_not_hold_its_end(self):
        _, ends, _, took = self.run_all({"a": "import subprocess; subprocess.Popen(['sleep', '8']); print('done')"})
        self.assertEqual(ends, {"a": "ok"})
        self.assertLess(took, 6)

    def test_a_test_waits_for_what_it_needs_and_holds_up_no_other(self):
        ready = threading.Event()
        threading.Timer(1, ready.set).start()
        _, ends, runs, took = self.run_all({"unit:x": "print('test result: ok. 7 passed; 0 failed')", "b": "print(1)"}, jobs=1, late={"unit:x": ready})
        self.assertEqual((ends, runs["unit:x"].passed), ({"unit:x": "ok", "b": "ok"}, 7))
        self.assertGreater(took, 0.9)

    def finish(self, order, ends, runs, bad=(), why=None):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            code = qc.finish(self.kept, order, ends, runs, list(bad), why or {})
        return code, out.getvalue()

    def test_an_agent_hears_more_of_each_failure_and_how_to_run_it_again_and_no_file_it_cannot_open(self):
        panic = "thread 'a::b' panicked at crates/x/src/lib.rs:3:5:\\nassertion failed\\n  left: 1\\n right: 2\\nnote: run with"
        scripts = {
            "unit:worktree": f"print('test a::b ... FAILED'); print(\"\"\"{panic}\"\"\"); raise SystemExit(101)",
            "checks:version": "print('FAIL: test_it (test_version.V.test_it)'); print('Traceback'); print('AssertionError: 3 != 4'); raise SystemExit(1)",
            "flow:goals": "print('ok     one'); raise ValueError('the goal is lost')",
            "page:board": "print('FAILED it drags [no]'); raise SystemExit(1)"}
        said, ends, runs, _ = self.run_all(scripts, go_on=60)
        code, end = self.finish(list(scripts), ends, runs)
        told = "\n".join(text for _, text in said) + end
        for part in ("right: 2", "AssertionError: 3 != 4", "the goal is lost", "FAILED it drags [no]",
                     "cargo test --offline --locked -p worktree -- --exact a::b\n",
                     "python3 -m unittest discover -s tests/checks -p test_version.py -k test_it\n",
                     "flow.py target/debug/workroom --only goals\n", "node crates/workroom/tests/pages-board.mjs target/debug/workroom\n"):
            self.assertIn(part, told)
        self.assertEqual(code, 1)
        self.assertNotIn(self.dir.name, told)

    def test_what_is_said_of_many_failures_fits_what_the_agent_gets(self):
        scripts = {f"flow:part_{n}": "for n in range(200): print('a line of what went wrong', n)\nraise SystemExit(1)" for n in range(12)}
        said, ends, runs, _ = self.run_all(scripts, go_on=60)
        _, end = self.finish(list(scripts), ends, runs)
        self.assertLess(sum(len(text) + 12 for _, text in said) + len(end), 11500)
        self.assertEqual(end.count("to run it again: "), 12)

    def test_a_test_that_could_not_be_started_is_named_as_not_run(self):
        said, ends, runs, took = self.run_all({"page:a": ["no-such-program", "x"], "flow:b": "print(1)"})
        self.assertEqual(ends, {"page:a": "not run", "flow:b": "ok"})
        code, end = self.finish(["page:a", "flow:b"], ends, runs, why=self.why)
        self.assertEqual(code, 2)
        self.assertIn("page:a: no-such-program could not be started", end)
        self.assertNotIn("nothing failed", end)
        self.assertIn("page:a", qc.Kept(self.dir.name).state["unfinished"], "it goes first the next time")

    def test_a_test_there_is_no_thread_or_no_program_for_is_named_as_not_run(self):
        with unittest.mock.patch.object(threading.Thread, "start", side_effect=RuntimeError("can't start new thread")):
            _, ends, _, _ = self.run_all({"flow:a": "print(1)"})
        self.assertEqual((ends, "can't start new thread" in self.why["flow:a"]), ({"flow:a": "not run"}, True))
        with contextlib.redirect_stdout(io.StringIO()):
            ends, _, why = qc.run_all(["unit:x"], lambda t: [], dict(os.environ), self.kept)
        self.assertEqual((ends, list(why)), ({"unit:x": "not run"}, ["unit:x"]))

    def test_a_page_test_that_found_no_browser_did_not_run(self):
        _, ends, runs, _ = self.run_all({"page:a": "print('pages-a: NOT RUN, there is no Chromium or Chrome on this machine')"})
        self.assertEqual(ends, {"page:a": "not run"})
        code, end = self.finish(["page:a"], ends, runs, why=self.why)
        self.assertEqual(code, 2)
        self.assertIn("page:a: there is no Chromium", end)
        # One part of a test that says so itself: the rest of it ran.
        said, ends, _, _ = self.run_all({"flow:a": "print('ok     one'); print('NOT RUN: this machine has no address')"})
        self.assertEqual(ends, {"flow:a": "ok"})
        self.assertIn("NOT RUN: this machine has no address", said[-1][1])

    def test_a_python_file_whose_tests_were_all_skipped_did_not_run(self):
        head = "import unittest\nclass T(unittest.TestCase):\n"
        skipped = "    @unittest.skip('no node here')\n    def test_{0}(self): pass\n"
        run = "    def test_run(self): pass\n"
        scripts = {
            "checks:all": head + skipped.format("a") + skipped.format("b") + "unittest.main()",
            "checks:one": head + skipped.format("a") + run + "unittest.main()",
            "checks:none_skipped": head + run + "unittest.main()"}
        _, ends, runs, _ = self.run_all(scripts)
        self.assertEqual(ends, {"checks:all": "not run", "checks:one": "ok", "checks:none_skipped": "ok"})
        code, end = self.finish(list(scripts), ends, runs, why=self.why)
        self.assertEqual(code, 2)
        self.assertIn("not run: checks:all: all of its tests were skipped (2)", end)

    def test_a_test_that_prints_a_failure_failed_whatever_it_ends_with(self):
        _, ends, runs, _ = self.run_all({"flow:a": "print('FAILED two is three')"})
        self.assertEqual(ends, {"flow:a": "failed"})
        self.assertEqual(self.finish(["flow:a"], ends, runs)[0], 1)

    def test_a_test_the_system_killed_did_not_run_to_its_end(self):
        _, ends, _, _ = self.run_all({"flow:a": "import os; os.kill(os.getpid(), 9)"})
        self.assertEqual(ends, {"flow:a": "not run"})
        self.assertIn("killed", self.why["flow:a"])

    def test_a_run_of_nothing_says_so_and_does_not_end_well(self):
        code, end = self.finish([], {}, {})
        self.assertEqual(code, 2)
        self.assertIn("no test was run", end)
        self.assertNotIn("nothing failed", end)

    def project(self):
        """A copy of the project's files: the script makes folders in the project it stands in."""
        top = pathlib.Path(self.dir.name) / "project"
        for name in subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\0"):
            if name and (ROOT / name).is_file():
                (top / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ROOT / name, top / name, follow_symlinks=False)
        subprocess.run(["git", "init", "-q", str(top)], check=True, capture_output=True)
        return top

    def script(self, changed, path):
        """The script itself, as Workroom runs it, for these changed files and with only these folders on the PATH."""
        top, there = self.project(), (ROOT / qc.BUILT).exists()
        self.addCleanup(lambda: self.assertEqual((ROOT / qc.BUILT).exists(), there, "it left its folder in the project itself"))
        lists = pathlib.Path(self.dir.name) / "lists"
        lists.mkdir()
        (lists / "changed").write_bytes(b"".join(os.fsencode(c) + b"\0" for c in changed))
        (lists / "removed").write_bytes(b"")
        env = {**os.environ, "PATH": path, "WORKROOM_CHANGED_FILES": str(lists / "changed"), "WORKROOM_REMOVED_FILES": str(lists / "removed"),
               "WORKROOM_KEPT_DIR": str(pathlib.Path(self.dir.name) / "kept"), "WORKROOM_BASE_COMMIT": ""}
        r = subprocess.run([sys.executable, str(top / "scripts/quick_check.py")], cwd=top, env=env, capture_output=True, text=True, timeout=60)
        return r.returncode, r.stdout + r.stderr

    def test_it_ends_when_cargo_cannot_be_started_and_says_what_did_not_run(self):
        # Git, which it needs before, and nothing else.
        only_git = pathlib.Path(self.dir.name) / "bin"
        only_git.mkdir()
        (only_git / "git").symlink_to(shutil.which("git"))
        code, said = self.script(["crates/ledger/src/lib.rs"], str(only_git))
        self.assertEqual(code, 2, said)
        self.assertIn("cargo could not be started", said)
        self.assertIn("not run: unit:ledger: ", said)
        self.assertNotIn("nothing failed in the", said)

    def test_a_change_nothing_can_test_says_so_and_ends_well(self):
        code, said = self.script(["LICENSE"], os.environ["PATH"])
        self.assertEqual(code, 0, said)
        self.assertIn("no test was run: nothing here can test", said)

    def test_it_never_says_passed_and_remembers_what_failed_until_it_no_longer_does(self):
        _, ends, runs, _ = self.run_all({"flow:a": "print('FAILED x'); raise SystemExit(1)", "flow:b": "print(1)"})
        code, said = self.finish(["flow:a", "flow:b"], ends, runs)
        self.assertEqual(code, 1)
        self.assertIn("flow:a: FAILED x", said)
        self.assertEqual(qc.Kept(self.dir.name).state["failed"], {"flow:a": ["FAILED x"]})
        _, ends, runs, _ = self.run_all({"flow:b": "print(1)"})
        self.finish(["flow:b"], ends, runs)
        self.assertIn("flow:a", qc.Kept(self.dir.name).state["failed"], "a run without it does not clear it")
        _, ends, runs, _ = self.run_all({"flow:a": "print(1)", "flow:b": "print(1)"})
        code, said = self.finish(["flow:a", "flow:b"], ends, runs)
        self.assertEqual((code, qc.Kept(self.dir.name).state["failed"]), (0, {}))
        self.assertIn("nothing failed in the 2 tests I ran", said)
        self.assertNotIn("passed", said)

    def test_what_was_not_run_is_never_counted_as_nothing_failed(self):
        # Also one that was lost on the way, without a word of how it ended.
        for ends in ({"flow:a": "stopped"}, {}):
            code, said = self.finish(["flow:a"], ends, {})
            self.assertEqual(code, 2)
            self.assertNotIn("nothing failed", said)
            self.assertIn("a", said.split("could run")[1])


class Times(unittest.TestCase):
    """Cargo goes by the times of the files, and each run gets a new copy of the work."""

    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.root = pathlib.Path(self.dir.name) / "work"
        for name in ("crates/a/src/lib.rs", "crates/workroom/web/signin.css", "crates/workroom/src/news/one.json"):
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            (self.root / name).write_text("one")
            os.utime(self.root / name, (1000, 1000))
        subprocess.run(["git", "init", "-q", str(self.root)], check=True, capture_output=True)
        self.kept = qc.Kept(pathlib.Path(self.dir.name) / "kept")
        first = qc.Stamps(self.kept, self.root)
        self.assertFalse(first.only_page(), "with nothing built yet, everything is to build")
        first.set(False)
        first.built()

    def at(self, name):
        return (self.root / name).stat().st_mtime

    def write(self, name, text):
        (self.root / name).write_text(text)
        os.utime(self.root / name, (500, 500))  # older than the last build: a copy keeps the time of the change

    def test_a_file_as_it_was_keeps_its_time_and_a_changed_one_is_new(self):
        os.utime(self.root / "crates/workroom/src/news")
        folder = qc.Kept(self.kept.dir).read("stamps.json", {})["crates/workroom/src/news"][1]
        os.utime(self.root / "crates/workroom/web/signin.css")
        self.write("crates/a/src/lib.rs", "two")
        qc.Stamps(self.kept, self.root).set(False)
        self.assertEqual(self.at("crates/workroom/web/signin.css"), 1000)
        self.assertGreater(self.at("crates/a/src/lib.rs"), time.time() - 60)
        self.assertEqual((self.root / "crates/workroom/src/news").stat().st_mtime_ns, folder)

    def test_a_file_put_back_after_a_build_that_did_not_end_is_built_again(self):
        self.write("crates/a/src/lib.rs", "two")
        qc.Stamps(self.kept, self.root).set(False)  # and `built` never comes
        self.write("crates/a/src/lib.rs", "one")
        qc.Stamps(self.kept, self.root).set(False)
        self.assertGreater(self.at("crates/a/src/lib.rs"), time.time() - 60)

    def test_when_only_the_page_changed_the_programs_are_left_as_they_are(self):
        self.write("crates/workroom/web/signin.css", "two")
        stamps = qc.Stamps(self.kept, self.root)
        self.assertTrue(stamps.only_page())
        stamps.set(True)
        self.assertEqual(self.at("crates/workroom/web/signin.css"), 1000)
        self.write("crates/a/src/lib.rs", "two")
        self.assertFalse(qc.Stamps(self.kept, self.root).only_page())

    def test_a_build_made_ahead_is_the_one_the_next_quick_check_goes_on_from(self):
        builds = qc.Folder(self.root / qc.BUILT)
        with unittest.mock.patch.object(qc, "BUILD_AGAIN", "false"):
            self.assertNotEqual(qc.build_ahead(self.root), 0)
        self.assertEqual(builds.read("stamps.json", None), None, "one that failed says of no file that it is built")
        # It builds where a quick check builds, and what it says of the files is what the quick check reads.
        with unittest.mock.patch.object(qc, "BUILD_AGAIN", "mkdir -p .quick-build/target"):
            self.assertEqual(qc.build_ahead(self.root), 0)
        self.assertTrue((builds.dir / "target").is_dir())
        built = self.at("crates/a/src/lib.rs")
        self.write("crates/workroom/web/signin.css", "two")
        os.utime(self.root / "crates/a/src/lib.rs")
        stamps = qc.Stamps(builds, self.root)
        self.assertEqual(stamps.changed, ["crates/workroom/web/signin.css"])
        stamps.set(False)
        self.assertEqual(self.at("crates/a/src/lib.rs"), built)


if __name__ == "__main__":
    unittest.main()
