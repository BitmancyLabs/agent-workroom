# seconds: 13
"""Tests for scripts/quick_check.py: the tests that fit are picked for each kind of file, one that nothing leads to is
never silently left out, and a failure is said before the run ends, and is one only when it comes twice."""
# seconds: 20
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
import quick_check_units as units
from quick_check_rules import LACKS, NO_SYSTEMD, RULES, WIDE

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

    def test_the_picking_stops_at_its_time_takes_the_nearest_first_and_names_what_it_left_out(self):
        got = qc.pick([ENGINE + "goals.rs", APP + "pages/Board.tsx", "crates/workroom/tests/flow_links.py"], [], failed=["flow:walk"])
        took = {"flow:goals": 9, "page:goals": 12, "page:board": 8, "flow:links": 70, "flow:walk": 600, "page:frame": 7, "page:one-workspace": 250}
        seconds = lambda t: took.get(t, 1)
        # What failed last time counts as well, and what takes a second or two always runs.
        quick = sum(1 for t in got.why if t not in took and not t.startswith("unit:"))
        run, out = qc.shorten(got, seconds, whole=600 + quick + 70 + 8 + 9, jobs=1)
        self.assertEqual({t for t in run if t in took}, {"flow:walk", "flow:links", "page:board", "flow:goals"}, "a long one only when the change writes it")
        self.assertLessEqual({"page:goals", "page:one-workspace"}, set(out))
        self.assertEqual((set(run) | set(out), set(run) & set(out)), (set(got.why), set()), "nothing picked goes missing without a word")
        self.assertNotIn("flow:goals", qc.shorten(got, lambda t: 70 if t == "flow:goals" else seconds(t), whole=2000, jobs=1)[0], "one that is too long by itself")

    def test_a_test_that_took_long_on_a_busy_machine_is_not_left_out_the_next_time(self):
        with tempfile.TemporaryDirectory() as d:
            kept = qc.Kept(d)
            said = kept.known["flow:check_fix"]
            kept.state["seconds"].update({"flow:check_fix": said + 60, "flow:walk": 0.5, "web-lib.mjs": 9})
            self.assertEqual([kept.seconds(t) for t in ("flow:check_fix", "flow:walk", "web-lib.mjs")], [said, 0.5, 9])

    def test_of_a_change_of_many_files_no_more_is_picked_than_fits(self):
        kept = qc.Kept("/nowhere", only_read=True)
        run, out = qc.shorten(qc.pick([s for s in qc.sources_of(ROOT) if s.startswith(ENGINE)], []), kept.seconds)
        long = [kept.seconds(t) for t in run if kept.seconds(t) > qc.SHORT and not t.startswith("unit:")]
        self.assertGreater(len(out), 50)
        self.assertLessEqual(sum(long), qc.WHOLE * qc.JOBS)

    def test_what_failed_last_time_runs_first_then_the_quickest_and_the_longest_by_turns(self):
        took = {"a": 9, "b": 2, "c": 5, "d": 1, "e": 3, "f": 4}
        self.assertEqual(qc.in_order("abcdef", took.get, {"a": []}, ["c"]), ["a", "c", "d", "f", "b", "e"])

    def test_of_the_slow_unit_tests_those_nearest_to_the_change_run_and_the_quick_ones_always(self):
        with tempfile.TemporaryDirectory() as d:
            root = pathlib.Path(d)
            files = {"near.rs": "pub fn only_here() {}\n", "user.rs": "fn f() { only_here() }\n", "far.rs": "fn g() {}\n", "quick.rs": "",
                     "engine/mod.rs": '#[cfg(test)]\n#[path = "near_tests.rs"]\nmod tests;\n', "engine/near_tests.rs": ""}
            for name, text in files.items():
                (root / units.SRC / name).parent.mkdir(parents=True, exist_ok=True)
                (root / units.SRC / name).write_text(text)
            tests = [f"{m}::tests::{n}" for m in ("engine", "far", "near", "quick", "user") for n in ("one", "two")]
            slow = {f"{m}::": 10 for m in ("engine", "far", "near", "user")}
            pick = lambda *more, **left: units.pick(tests, *more, root, **left)
            with unittest.mock.patch.object(units, "SECONDS", {**slow, "near::tests::two": 50}):
                run, out = pick([units.SRC + "near.rs"], {}, [], whole=31)
                self.assertEqual(run, ["near::tests::one", "quick::tests::one", "quick::tests::two", "user::tests::one", "user::tests::two"])
                self.assertEqual(sorted(run + out), sorted(tests), "what is left out is known")
                self.assertNotIn("user::tests::two", pick([units.SRC + "near.rs"], {}, [], whole=25)[0])
                # What the change writes and what failed last time run whatever they take, and a file named by a path is that module.
                self.assertIn("near::tests::two", pick([units.SRC + "near.rs"], {units.SRC + "near.rs": {"two"}}, [], whole=25)[0])
                self.assertIn("far::tests::one", pick([units.SRC + "near.rs"], {}, ["far::tests::one", "gone::tests::x"], whole=0)[0])
                self.assertIn("engine::tests::one", pick([units.SRC + "engine/near_tests.rs"], {}, [])[0])

    def test_the_unit_tests_nearest_to_the_change_begin_and_each_is_counted_once(self):
        with tempfile.TemporaryDirectory() as d:
            root = pathlib.Path(d)
            (root / units.SRC).mkdir(parents=True)
            for name, text in {"near.rs": "pub fn only_here() {}\n", "user.rs": "fn f() { only_here() }\n", "far.rs": "", "also.rs": ""}.items():
                (root / units.SRC / name).write_text(text)
            tests = [f"{m}::tests::{n}" for m in ("also", "far", "near", "user") for n in ("one", "two")]
            begin, then = units.in_two(tests, [units.SRC + "near.rs"], {}, ["far::tests::two"], root, whole=4 * units.QUICK + 0.01)
            self.assertEqual(begin, ["far::tests::two", "near::tests::one", "near::tests::two", "user::tests::one"])
            self.assertEqual(then, ["also::tests::one", "also::tests::two", "far::tests::one", "user::tests::two"])
            program = root / "workroom"
            program.write_text(f"#!{sys.executable}\nimport sys\nif '--list' in sys.argv: print(*(f'{{t}}: test' for t in {tests}), sep='\\n')\n"
                               "else:\n    for t in sys.argv[2:]: print('test', t, '... ok')\n    print(f'test result: ok. {len(sys.argv[2:])} passed')\n")
            program.chmod(0o755)
            made = [{"manifest_path": "/x/crates/workroom/Cargo.toml", "profile": {"test": True}, "target": {"name": "workroom"}, "executable": str(program)}]
            commands = qc.commands_of("unit:workroom", "", made, qc.Kept(d), lambda names: (begin, then) if names == tests else None)
            self.assertEqual([c[2:] for c, _ in commands], [begin, then])
            run = qc.Run("unit:workroom", commands, dict(os.environ), root / "said")
            self.assertEqual((run.go(lambda *_: None), run.passed, run.fine), ("ok", 8, set(tests)))

    def test_each_slow_module_and_test_that_is_named_is_there(self):
        files = units.modules(ROOT)
        for begin in units.SECONDS:
            name = begin.removesuffix("::").removesuffix("::tests")
            file = units.file_of(begin + "x" if begin.endswith("::") else begin, files)
            with self.subTest(begin):
                self.assertTrue(files[file] and (files[file] in (name, f"{name}::tests") if begin.endswith("::") else f"fn {name.rsplit('::', 1)[1]}(" in (ROOT / file).read_text()))

    def test_a_test_that_reads_every_source_file_runs_for_a_change_far_from_its_module(self):
        # It failed a full check for a change in another file, which the quick check had passed (a new caller of what
        # only a person's request may call).
        guards = [t for t in units.SECONDS if t.startswith("engine::finish_line::tests::")
                  and t.endswith(("finishes_work_or_moves_the_line", "has_no_call_that_brings_work_in"))]
        self.assertEqual(len(guards), 2)
        slow = "engine::finish_line::tests::a_stop_at_any_point_of_going_in_puts_the_work_in_once_and_runs_what_follows_once"
        run, out = units.pick([*guards, slow], [units.SRC + "engine/acp.rs"], {}, [], ROOT, whole=0)
        self.assertEqual((run, out), (guards, [slow]))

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


class OverOnce:
    """A limit of time for run_all that is over once something has happened, and not after some seconds."""

    def __init__(self, happened, mark=None):
        self.happened, self.mark = happened, mark

    def __lt__(self, seconds):
        over = self.happened()
        if over and self.mark:
            self.mark.touch()
        return over


class Runs(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.kept = qc.Kept(self.dir.name)

    def run_all(self, scripts, order=None, **more):
        """Run the Python texts of `scripts`; what was said, each with when, and what came of it."""
        said = self.said = []
        was, qc.say = qc.say, lambda text: said.append((time.time() - began, text))
        began = time.time()
        try:
            commands = lambda t: [([sys.executable, "-u", "-c", scripts[t]] if isinstance(scripts[t], str) else scripts[t], self.dir.name)]
            ends, runs, self.why = qc.run_all(order or list(scripts), commands, dict(os.environ), self.kept, **more)
        finally:
            qc.say = was
        return said, ends, runs, time.time() - began

    def has_printed(self, test, text):
        out = self.kept.said / f"{qc.file_name(test)}.txt"
        return out.exists() and out.read_text().endswith(text)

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

    def again(self, ends, runs, **more):
        """The second runs: what was said, and what came of it."""
        with contextlib.redirect_stdout(io.StringIO()) as out:
            once, unsure = qc.look_again(list(ends), ends, runs, dict(os.environ), self.kept, **more)
        return out.getvalue(), once, unsure

    # Fails the first time and never again.
    FLAKY = "import os\nif os.path.exists('was'): raise SystemExit(print('ok     x'))\nopen('was', 'w')\nprint('FAILED x within 100 ms [142]')\nraise SystemExit(1)"

    def test_what_fails_and_then_passes_by_itself_is_no_find_and_is_named(self):
        said, ends, runs, _ = self.run_all({"page:send": self.FLAKY, "flow:b": "import time; time.sleep(1); open('ended', 'w')"})
        self.assertTrue(any("FAILED page:send: it is looked at again" in text and "142" in text for _, text in said), "said at once")
        self.assertEqual(ends, {"page:send": "failed", "flow:b": "ok"}, "the rest goes on to its end")
        told, once, unsure = self.again(ends, runs)
        self.assertEqual((ends["page:send"], list(once), unsure), ("once", ["page:send"], {}))
        code, end = self.finish(["page:send", "flow:b"], ends, runs, once=once)
        self.assertEqual(code, 0)
        self.assertIn("failed once, passed by itself: page:send: FAILED x within 100 ms [142]", end)
        self.assertIn(f"they take {qc.AGAIN} s at most", end)
        self.assertEqual(qc.Kept(self.dir.name).state["failed"], {})

    def test_what_fails_twice_is_a_find_with_what_the_second_run_said(self):
        count = "import os; n = len(os.listdir('.')); open(f'run{n}', 'w'); print('FAILED x', os.path.exists('second')); open('second', 'w'); raise SystemExit(1)"
        _, ends, runs, _ = self.run_all({"flow:a": count})
        told, once, unsure = self.again(ends, runs)
        self.assertEqual((ends, once, unsure), ({"flow:a": "failed"}, {}, {}))
        self.assertIn("FAILED flow:a again, by itself", told)
        self.assertIn("FAILED x True", told)
        code, end = self.finish(["flow:a"], ends, runs)
        self.assertEqual(code, 1)
        self.assertIn("flow:a: FAILED x True", end)

    def test_of_the_unit_tests_only_those_that_failed_run_again_and_each_counts_for_itself(self):
        program = pathlib.Path(self.dir.name) / "tests"
        program.write_text(f"#!{sys.executable}\n" + textwrap.dedent("""\
            import sys
            asked = [a for a in sys.argv[1:] if not a.startswith("--")]
            open("asked", "a").write(" ".join(asked) + "\\n")
            bad = ["m::real"] if asked else ["m::busy", "m::real"]
            for t in asked or ["m::busy", "m::fine", "m::real"]: print("test", t, "...", "FAILED" if t in bad else "ok")
            print("test result: FAILED. 1 passed")
            sys.exit(101)
            """))
        program.chmod(0o755)
        _, ends, runs, _ = self.run_all({"unit:workroom": [str(program)]})
        _, once, unsure = self.again(ends, runs)
        self.assertEqual((program.parent / "asked").read_text().splitlines(), ["", "m::busy m::real"])
        self.assertEqual((ends, once, unsure), ({"unit:workroom": "failed"}, {"unit:workroom": ["test m::busy ... FAILED"]}, {}))
        code, end = self.finish(["unit:workroom"], ends, runs, once=once)
        self.assertEqual(code, 1)
        self.assertIn("-- --exact m::real\n", end)
        self.assertIn("failed once, passed by itself: unit:workroom: test m::busy", end)

    def unit_program(self, all_of_them):
        """A program of unit tests: `all_of_them` is what it does when it is asked for no test by name; each it is asked
        for by name passes, but for m::real."""
        program = pathlib.Path(self.dir.name) / "tests"
        program.write_text(f"#!{sys.executable}\n" + textwrap.dedent("""\
            import os, sys, time
            asked = [a for a in sys.argv[1:] if not a.startswith("--")]
            if not asked:
                print("test m::fine ... ok\\ntest m::busy ...", "ok" if os.path.exists("was") else "FAILED", flush=True)
            """) + "    " + all_of_them + textwrap.dedent("""
            for t in asked: print("test", t, "...", "FAILED" if t == "m::real" else "ok")
            print("test result: ok. 1 passed")
            sys.exit(101 if "m::real" in asked else 0)
            """))
        program.chmod(0o755)
        return {"unit:x": [str(program)]}

    def test_unit_tests_stopped_for_their_time_are_named_though_what_failed_passes_by_itself(self):
        for failed, code in (("m::busy", 0), ("m::real", 1)):
            with self.subTest(failed):
                also = f"print('test {failed} ... FAILED', flush=True); time.sleep(600)"
                # The time is over once both failures are said, however long that takes: printed is not yet read.
                _, ends, runs, _ = self.run_all(self.unit_program(also), limit=OverOnce(lambda: any(f"test {failed} ... FAILED" in text for _, text in self.said)))
                self.assertEqual(ends, {"unit:x": "failed"})
                _, once, unsure = self.again(ends, runs)
                self.assertEqual(ends, {"unit:x": "failed" if code else "stopped"})
                self.assertIn("test m::busy ... FAILED", once["unit:x"])
                got, end = self.finish(["unit:x"], ends, runs, once=once, unsure=unsure)
                self.assertEqual(got, code)
                self.assertIn("left for the full check, as the time was used up: unit: x", end)
                self.assertIn("failed once, passed by itself: unit:x: test m::busy", end)
                # Of those picked by name it says how many did not end: what passed and what failed did.
                asked = {"unit:x": ["m::busy", "m::fine", "m::real", "n::tests::late", "n::tests::later"], "unit:y": ["a"]}
                end = self.finish(["unit:x"], ends, runs, once=once, unsure=unsure, asked=asked)[1]
                self.assertIn(f"    of unit:x {3 - code} of the 5 tests it picked did not end: n 2" + ("" if code else ", m 1") + "\n", end + "\n")
                self.assertNotIn("unit:y", end)
                self.assertEqual(qc.Kept(self.dir.name).state["unfinished"], ["unit:x"])

    def test_unit_tests_that_broke_off_run_again_whole_whatever_failed_before(self):
        # They break off each time: found, though the one that failed before that passes by itself.
        for how in ("os.abort()", "os.kill(os.getpid(), 9)", "os._exit(3)"):
            with self.subTest(how):
                _, ends, runs, _ = self.run_all(self.unit_program(how))
                _, once, _ = self.again(ends, runs)
                self.assertEqual((ends, once), ({"unit:x": "failed"}, {}))
        # Once: then all of them ran the second time.
        _, ends, runs, _ = self.run_all(self.unit_program(
            "if not os.path.exists('was'): open('was', 'w'); os.abort()"))
        _, once, unsure = self.again(ends, runs)
        self.assertEqual((ends, list(once), unsure), ({"unit:x": "once"}, ["unit:x"], {}))

    def test_a_second_run_that_finds_no_such_test_proves_nothing(self):
        _, ends, runs, _ = self.run_all({"unit:x": "import sys; print('test a::b ... FAILED'); sys.exit(1)"})
        runs["unit:x"].commands = [(["true"], self.dir.name)]
        _, once, unsure = self.again(ends, runs)
        self.assertEqual((ends, once, list(unsure)), ({"unit:x": "failed"}, {}, ["unit:x"]))

    def test_the_second_runs_have_a_bound_and_what_has_none_stays_a_failure_and_says_so(self):
        slow = "import os, time\nif os.path.exists('{0}'): time.sleep(60)\nopen('{0}', 'w'); print('FAILED {0}'); raise SystemExit(1)"
        _, ends, runs, _ = self.run_all({"flow:a": slow.format("a"), "flow:b": slow.format("b")})
        began = time.time()
        _, once, unsure = self.again(ends, runs, most=1)
        self.assertLess(time.time() - began, 20)
        self.assertEqual((ends, once), ({"flow:a": "failed", "flow:b": "failed"}, {}))
        self.assertIn("stopped", unsure["flow:a"])
        self.assertIn("no time left", unsure["flow:b"])
        self.assertIn("no time left to run it again", self.finish(["flow:a", "flow:b"], ends, runs, unsure=unsure)[1])

    def test_when_the_time_is_used_up_the_rest_is_stopped_and_named_and_is_no_failure(self):
        long = "import time; print('test a::b ... ok'); time.sleep(600)"
        # The time is over once flow:a has ended and unit:b has said what passed. What the change writes ends only after that.
        over = OverOnce(lambda: "flow:a" in self.kept.state["seconds"] and self.has_printed("unit:b", "ok\n"), pathlib.Path(self.dir.name) / "over")
        own = "import os, time\nwhile not os.path.exists('over'): time.sleep(0.05)"
        _, ends, runs, _ = self.run_all({"flow:a": "print(1)", "unit:b": long, "flow:own": own, "flow:c": long, "flow:d": long}, jobs=4, limit=over, longer={"flow:own"})
        self.assertEqual(ends, {"flow:a": "ok", "unit:b": "stopped", "flow:own": "ok", "flow:c": "stopped", "flow:d": "stopped"}, "what the change writes goes on")
        code, end = self.finish(["flow:a", "flow:own", "flow:c", "flow:d", "unit:b"], ends, runs)
        self.assertEqual(code, 0)
        self.assertIn("left for the full check, as the time was used up: flow: c, d; unit: b", end)
        self.assertIn("the 3 tests I ran (1 unit tests, 2 other", end, "the unit tests that had ended count")

    def test_only_the_unit_tests_of_the_large_crate_have_their_files_in_memory_the_second_time_too(self):
        where = "import os; print('FAILED in', os.environ.get('TMPDIR')); raise SystemExit(1)"
        was = os.environ.get("TMPDIR")
        _, ends, runs, _ = self.run_all({"unit:workroom": where, "unit:fence": where, "flow:a": where}, memory="/in-memory")
        self.assertEqual({t: r.failed[0].split()[-1] for t, r in runs.items()}, {"unit:workroom": "/in-memory", "unit:fence": str(was), "flow:a": str(was)})
        self.again(ends, runs, memory="/in-memory")
        self.assertIn("/in-memory", runs["unit:workroom"].failed[0])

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

    def test_what_waited_for_its_build_begins_at_once_though_every_place_is_taken(self):
        ready = threading.Event()
        ready.set()
        b = "import os, time\nwhile not os.path.exists('begun'): time.sleep(0.05)"
        _, ends, _, _ = self.run_all({"b": b, "c": b, "unit:x": "open('begun', 'w')"}, jobs=1, late={"unit:x": ready}, limit=10)
        self.assertEqual(ends, {"b": "ok", "c": "ok", "unit:x": "ok"})

    def finish(self, order, ends, runs, bad=(), why=None, **more):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            code = qc.finish(self.kept, order, ends, runs, list(bad), why or {}, **more)
        return code, out.getvalue()

    def test_an_agent_hears_more_of_each_failure_and_how_to_run_it_again_and_no_file_it_cannot_open(self):
        panic = "thread 'a::b' panicked at crates/x/src/lib.rs:3:5:\\nassertion failed\\n  left: 1\\n right: 2\\nnote: run with"
        scripts = {
            "unit:worktree": f"print('test a::b ... FAILED'); print(\"\"\"{panic}\"\"\"); raise SystemExit(101)",
            "checks:version": "print('FAIL: test_it (test_version.V.test_it)'); print('Traceback'); print('AssertionError: 3 != 4'); raise SystemExit(1)",
            "flow:goals": "print('ok     one'); raise ValueError('the goal is lost')",
            "page:board": "print('FAILED it drags [no]'); raise SystemExit(1)"}
        said, ends, runs, _ = self.run_all(scripts)
        for test, run in runs.items():
            run.commands = [([sys.executable, "-u", "-c", scripts[test]], self.dir.name)]
        with unittest.mock.patch.object(qc, "commands_again", lambda test, run: run.commands):
            second, once, unsure = self.again(ends, runs)
        code, end = self.finish(list(scripts), ends, runs)
        told = "\n".join(text for _, text in said) + second + end
        for part in ("right: 2", "AssertionError: 3 != 4", "the goal is lost", "FAILED it drags [no]",
                     "cargo test --offline --locked -p worktree -- --exact a::b\n",
                     "python3 -m unittest discover -s tests/checks -p test_version.py -k test_it\n",
                     "flow.py target/debug/workroom --only goals\n", "node crates/workroom/tests/pages-board.mjs target/debug/workroom\n"):
            self.assertIn(part, told)
        self.assertEqual(code, 1)
        self.assertNotIn(self.dir.name, told)

    def test_what_is_said_of_many_failures_fits_what_the_agent_gets(self):
        scripts = {f"flow:part_{n}": "for n in range(200): print('a line of what went wrong', n)\nraise SystemExit(1)" for n in range(12)}
        said, ends, runs, _ = self.run_all(scripts)
        second, _, _ = self.again(ends, runs)
        _, end = self.finish(list(scripts), ends, runs)
        self.assertLess(sum(len(text) + 12 for _, text in said) + len(second) + len(end), 11500)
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
        self.assertEqual(ends, {"page:a": "lacks"})
        code, end = self.finish(["page:a"], ends, runs, why=self.why)
        self.assertEqual(code, 0, "what this place lacks is no fault of the work")
        self.assertIn("tests nothing", end)
        self.assertIn("page:a: there is no Chromium", end)
        code, end = self.finish(["page:a", "flow:b"], {**ends, "flow:b": "ok"}, runs, why=self.why)
        self.assertEqual(code, 0)
        self.assertIn("not run: page:a: there is no Chromium", end)
        # One part of a test that says so itself: the rest of it ran.
        said, ends, _, _ = self.run_all({"flow:a": "print('ok     one'); print('NOT RUN: this machine has no address')"})
        self.assertEqual(ends, {"flow:a": "ok"})
        self.assertIn("NOT RUN: this machine has no address", said[-1][1])

    def test_a_failure_that_says_what_this_sandbox_lacks_is_none_and_only_there_and_only_then(self):
        there, words, why = LACKS[0]
        script = f"print('ok     one'); print('FAILED a key is sent  [{words} to check with]'); raise SystemExit(1)"
        gone, here = str(pathlib.Path(self.dir.name) / "gone"), self.dir.name
        for place, more, ends_as in ((gone, "", "lacks"), (here, "", "failed"), (gone, "print('FAILED another'); ", "failed")):
            with unittest.mock.patch.object(qc, "LACKS", [(place, words, why)]):
                said, ends, runs, _ = self.run_all({"flow:no_sandbox": more + script, "flow:b": "print(1)"})
            self.assertEqual(ends, {"flow:no_sandbox": ends_as, "flow:b": "ok"})
            self.assertEqual(any("FAILED" in text for _, text in said), ends_as == "failed")
            code, end = self.finish(list(ends), ends, runs, why=self.why)
            self.assertEqual((code, f"not run: flow:no_sandbox: {why}" in end), (0, True) if ends_as == "lacks" else (1, False))
        self.assertTrue(any(words in f.read_text() for f in (ROOT / "crates/proxy/src").glob("*.rs")), "Workroom still says it so")

    def test_what_fails_once_beside_what_this_sandbox_lacks_is_no_failure_and_both_are_named(self):
        _, words, why = LACKS[0]
        lacks = f"print('FAILED a key is sent  [{words} to check with]')\n"
        with unittest.mock.patch.object(qc, "LACKS", [(str(pathlib.Path(self.dir.name) / "gone"), words, why)]):
            _, ends, runs, _ = self.run_all({"flow:no_sandbox": lacks + self.FLAKY.replace("print('ok     x')", "1")})
            self.assertEqual(ends, {"flow:no_sandbox": "failed"})
            _, once, unsure = self.again(ends, runs)
        self.assertEqual((ends, once), ({"flow:no_sandbox": "lacks"}, {"flow:no_sandbox": ["FAILED x within 100 ms [142]"]}))
        code, end = self.finish(list(ends), ends, runs, once=once, unsure=unsure)
        self.assertEqual(code, 0)
        self.assertIn(f"not run: flow:no_sandbox: {why}", end)
        self.assertIn("failed once, passed by itself: flow:no_sandbox: FAILED x within", end)

    def test_a_python_file_whose_tests_were_all_skipped_did_not_run(self):
        head = "import unittest\nclass T(unittest.TestCase):\n"
        skipped = "    @unittest.skip('no node here')\n    def test_{0}(self): pass\n"
        run = "    def test_run(self): pass\n"
        scripts = {
            "checks:all": head + skipped.format("a") + skipped.format("b") + "unittest.main()",
            "checks:one": head + skipped.format("a") + run + "unittest.main()",
            "checks:none_skipped": head + run + "unittest.main()"}
        _, ends, runs, _ = self.run_all(scripts)
        self.assertEqual(ends, {"checks:all": "lacks", "checks:one": "ok", "checks:none_skipped": "ok"})
        code, end = self.finish(list(scripts), ends, runs, why=self.why)
        self.assertEqual(code, 0)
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
        for name in subprocess.run(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\0"):
            if name and (ROOT / name).is_file():
                (top / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ROOT / name, top / name, follow_symlinks=False)
        subprocess.run(["git", "init", "-q", str(top)], check=True, capture_output=True)
        return top

    def script(self, changed, path, folder=None):
        """The script itself, as Workroom runs it, for these changed files and with only these folders on the PATH."""
        top = self.project()
        if folder:
            (top / folder).mkdir()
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

    def test_packages_that_cannot_be_copied_are_no_matter_to_a_change_that_needs_no_page(self):
        # npm is there, and no `cp` for its packages.
        few = pathlib.Path(self.dir.name) / "bin"
        few.mkdir()
        for name in ("git", "npm"):
            (few / name).symlink_to(shutil.which("git"))
        code, said = self.script(["docs/changes/new.md"], str(few), folder=qc.APP + "node_modules")
        self.assertIn("nothing failed in checks:changelog", said)
        self.assertEqual(code, 0, said)

    def test_a_change_nothing_can_test_says_so_and_ends_well(self):
        code, said = self.script(["LICENSE"], os.environ["PATH"])
        self.assertEqual(code, 0, said)
        self.assertIn("no test was run: nothing here can test", said)

    def test_a_test_left_out_for_its_length_is_no_lack_of_this_place(self):
        code, said = self.script([qc.TESTS + "page.mjs"], os.environ["PATH"])
        # A change to page.mjs picks checks:usage_since (WIDE), which runs and passes; page.mjs itself is left out for its length.
        self.assertEqual(code, 0, said)
        self.assertIn(f"not run: {qc.TESTS}page.mjs: ", said)
        self.assertNotIn("lacks", said)
        # That one of them needs a systemd is this place's.
        live = "tests/install/service_live.py"
        code, said = self.finish([], {}, {}, why={live: qc.NEVER[live]})
        self.assertEqual((code, "lacks" in said), (0, True))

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
            self.assertIn("flow: a" if ends else "flow:a", said)


class Times(unittest.TestCase):
    """One folder for all that cargo builds here: the quick check's builds and the agent's own go on from each other, and
    none takes what was built before a change for built after it. With the real cargo, in a small project."""

    LIB, CSS, PAGE = "crates/workroom/src/lib.rs", "crates/workroom/web/signin.css", "crates/workroom/web/ui.js"
    PLAIN, TESTS = "cargo build --offline --workspace", "cargo build --offline --workspace --tests"

    def setUp(self):
        if not shutil.which("cargo"):
            self.skipTest("no cargo here")
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.top = pathlib.Path(self.dir.name)
        self.work, self.target = self.top / "work", self.top / "kept-target"
        main = 'fn main() { println!("{} {} {}", workroom::n(), include_str!("../web/signin.css"), include_str!(concat!(env!("OUT_DIR"), "/page"))); }'
        self.files = {
            "Cargo.toml": '[workspace]\nresolver = "2"\nmembers = ["crates/*"]\n',
            "rust-toolchain.toml": (ROOT / "rust-toolchain.toml").read_text(),
            ".gitignore": (ROOT / ".gitignore").read_text(),
            "crates/workroom/Cargo.toml": '[package]\nname = "workroom"\nversion = "0.0.1"\nedition = "2021"\n[[bin]]\nname = "workroom-fence"\npath = "src/fence.rs"\n[[bin]]\nname = "workroom"\npath = "src/main.rs"\n',
            # As the real one does: the folder is what it runs again for, and the page as it is there goes into the program.
            "crates/workroom/build.rs": 'fn main() { println!("cargo::rerun-if-changed=web"); let p = std::fs::read_to_string("web/ui.js").unwrap_or("none".into()); '
                                        'std::fs::write(std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("page"), p).unwrap(); }\n',
            self.LIB: "pub fn n() -> &'static str { \"one\" }\n", "crates/workroom/src/main.rs": main, "crates/workroom/src/fence.rs": "fn main() {}\n",
            # With a test beside them, `cargo test` builds the programs too.
            "crates/workroom/tests/one.rs": "#[test]\nfn one() {}\n",
            self.CSS: "blue",
        }
        self.given = {}  # as Workroom's list of the last run: what was in each file, and the time it was given
        self.kept = qc.Kept(self.top / "kept")

    def lib(self, word):
        self.files[self.LIB] = f"pub fn n() -> &'static str {{ \"{word}\" }}\n"

    def run_in_copy(self, build):
        """A run as Workroom makes it: a new copy of the work, each file with the time it had when it is as the last run
        saw it, or else a new one (engine/ready.rs), and target/ as the last run left it. What the program then says, and
        whether anything was compiled."""
        shutil.rmtree(self.work, ignore_errors=True)
        for name, text in self.files.items():
            path = self.work / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        folder = {f"{self.work / 'crates/workroom/web'}": sorted(n for n in self.files if "/web/" in n)}
        now = {**self.files, **folder}
        self.given = {n: self.given[n] if self.given.get(n, [None])[0] == what else (what, time.time_ns()) for n, what in now.items()}
        for name, (_, at) in self.given.items():
            os.utime(self.work / name, ns=(at, at))
        if self.target.exists():
            self.target.rename(self.work / "target")
        env = {k: v for k, v in os.environ.items() if not k.startswith("CARGO_") or k == "CARGO_HOME"}
        said = build({**env, "CARGO_TERM_COLOR": "never"})
        out = subprocess.run([self.work / "target/debug/workroom"], capture_output=True, text=True, check=True).stdout.strip()
        (self.work / "target").rename(self.target)
        return out, "Compiling" in said

    def cargo(self, command):
        def build(env):
            r = subprocess.run(command.split(), cwd=self.work, env=env, capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stderr)
            return r.stderr
        return self.run_in_copy(build)

    def quick(self, page=None, served=False):
        """The quick check's build; `page`: it built that page before."""
        def build(env):
            as_given = qc.Page(self.work)
            if page:
                (self.work / self.PAGE).write_text(page)
            with unittest.mock.patch.object(qc, "BUILD_AGAIN", "cargo test --no-run --offline --workspace"):
                b = qc.build_programs(self.kept, env, as_given, served, self.work)
                b.over.wait()
            self.assertTrue(b.good, b.errors)
            self.assertEqual(pathlib.Path(b.program), self.work / "target/debug/workroom")
            if page:
                self.assertEqual((self.work / self.PAGE).read_text(), page, "the page tests find the page that was built")
            return b.out.read_text()
        return self.run_in_copy(build)

    def test_a_change_put_back_is_built_again_whoever_built_in_between(self):
        self.assertEqual(self.quick(), ("one blue none", True))
        for between in (self.PLAIN, self.TESTS):
            self.lib("two")
            self.assertEqual(self.cargo(between), ("two blue none", True))
            self.lib("one")
            self.assertEqual(self.quick(), ("one blue none", True), "what is tested is not what was built before it was put back")
        # The other way round, and with a build between that the change stopped.
        self.lib("two")
        self.assertEqual(self.quick(), ("two blue none", True))
        self.lib("one")
        self.assertEqual(self.cargo(self.PLAIN), ("one blue none", True))
        text, self.files[self.LIB] = self.files[self.LIB], "no Rust"
        with self.assertRaises(AssertionError):
            self.cargo(self.PLAIN)
        (self.work / "target").rename(self.target)
        self.files[self.LIB] = text
        self.assertEqual(self.quick(), ("one blue none", True))

    def test_nothing_is_built_twice(self):
        self.quick()
        for build in (lambda: self.cargo(self.PLAIN), lambda: self.cargo(self.TESTS), self.quick, lambda: self.quick(page="new")):
            self.assertEqual(build(), ("one blue none", False))

    def test_a_page_the_quick_check_built_stays_out_of_the_program(self):
        self.quick()
        self.lib("two")
        self.assertEqual(self.quick(page="new"), ("two blue none", True))
        self.files[self.CSS] = "red"  # build.rs runs again for this
        self.assertEqual(self.quick(page="new"), ("two red none", True))
        # A page of the agent's own is in the program, as in any build, and the one built over it is not.
        self.files[self.PAGE] = "the agent's"
        self.assertEqual(self.quick(page="new"), ("two red the agent's", True))
        self.assertEqual(self.cargo(self.PLAIN), ("two red the agent's", False))

    def test_a_change_the_page_tests_read_from_the_folder_builds_nothing_until_another_build_needs_it(self):
        self.quick()
        self.files[self.CSS] = "red"
        self.assertEqual(self.quick(page="new", served=True), ("one blue none", False))
        self.assertEqual(self.quick(page="new", served=True), ("one blue none", False))
        self.assertEqual(self.cargo(self.TESTS), ("one red none", True))
        self.files[self.CSS] = "blue"
        self.assertEqual(self.quick(page="new", served=True), ("one red none", False))
        self.assertEqual(self.quick(), ("one blue none", True))

    def test_what_was_built_in_two_folders_goes_once(self):
        root = self.top / "old"
        for name in (".quick-build/target/debug/workroom", "target/debug/workroom", "target/quick-check/state.json"):
            (root / name).parent.mkdir(parents=True)
            (root / name).write_text("")
        with unittest.mock.patch.object(qc, "BUILD_AGAIN", "mkdir -p target/debug/new"), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(qc.build_ahead(root), 0)
            self.assertEqual(sorted(p.relative_to(root).as_posix() for p in root.glob("*/*")), ["target/debug", "target/quick-check"])
            (root / "target/debug/built since").write_text("")
            self.assertEqual(qc.build_ahead(root), 0)
        self.assertTrue((root / "target/debug/built since").is_file(), "what is built after that stays")
        with unittest.mock.patch.object(qc, "BUILD_AGAIN", "false"):
            self.assertNotEqual(qc.build_ahead(root), 0)

    def test_every_crate_is_built_with_the_same_features_with_the_tests_and_without_them(self):
        """Else `cargo build` and `cargo build --tests` each build it, and all that uses it, in the one folder."""
        def features(edges):
            r = subprocess.run(["cargo", "tree", "--offline", "--locked", "--workspace", "-e", edges, "--prefix", "none", "-f", "{p}|{f}"],
                               cwd=ROOT, capture_output=True, text=True)
            if r.returncode:
                self.skipTest(f"cargo has not all packages here: {r.stderr[-200:]}")
            return {line.removesuffix(" (*)") for line in r.stdout.splitlines() if line}
        self.assertEqual(features("normal,build") - features("normal,build,dev"), set(),
                         "give the entry under [dev-dependencies] the features the others have")


if __name__ == "__main__":
    unittest.main()
