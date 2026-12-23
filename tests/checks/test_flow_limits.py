"""The flow check never waits without end, and says what it waited for.

A Workroom that printed a warning before the line for its page once left a part of the flow check waiting for the end
of that Workroom's output, which does not come while it runs: the run said nothing for twenty minutes and was then
cancelled, with no word on where it stood. So a start that prints something else fails at once with those words, the
one warning a busy machine brings is let through, and every part has a time limit at which it says where it stood."""
# fits: crates/workroom/tests/flow.py crates/workroom/tests/flowlib.py
import contextlib
import io
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
TESTS = ROOT / "crates/workroom/tests"

AT = "Workroom 0.0.1 is at http://127.0.0.1:4321/"
BUSY = ("workroom: warning:\n"
        "  warn  commands       Workroom could not find out whether Claude Code can run commands on this computer: the trial of"
        " a small sandbox inside a sandbox took longer than 10 seconds\n"
        "          The computer may be very busy, or its disk slow. `workroom doctor` tries it again.\n")
CANNOT = ("workroom: warning:\n"
          "  warn  commands       Claude Code can't run commands on this computer.\n"
          "          If Workroom runs in a container, the container may forbid a sandbox inside a sandbox.\n")


def flowlib():
    """The flow check's library. It reads the program's path from the command line when it is first loaded."""
    if "flowlib" not in sys.modules:
        argv, sys.argv = sys.argv, ["flow.py", "/no/such/workroom"]
        sys.path.insert(0, str(TESTS))
        try:
            import flowlib  # noqa: F401
        finally:
            sys.argv = argv
            sys.path.remove(str(TESTS))
    return sys.modules["flowlib"]


def gone(proc):
    """End a stand-in and let go of its output."""
    proc.kill()
    proc.wait()
    if proc.stdout and not proc.stdout.closed:
        proc.stdout.close()


class TestAStart(unittest.TestCase):
    def setUp(self):
        self.lib = flowlib()
        self.folder = pathlib.Path(tempfile.mkdtemp(prefix="flow-limits-"))
        self.started = []
        self.addCleanup(shutil.rmtree, self.folder, ignore_errors=True)
        self.addCleanup(lambda: [gone(w.proc) for w in self.started if w.proc])

    def stand_in(self, prints, then="exec sleep 600"):
        """A Workroom that takes the program for its own a stand-in: it prints `prints`, then lives on."""
        program = self.folder / f"stand-in-{len(self.started)}"
        (self.folder / f"says-{len(self.started)}").write_text(prints)
        program.write_text(f"#!/bin/sh\ncat '{self.folder}/says-{len(self.started)}'\n{then}\n")
        program.chmod(0o755)
        w = self.lib.Workroom(self.folder / "home", accept=False)
        w.program = program
        self.started.append(w)
        return w

    def start(self, w):
        """What the start printed for whoever reads the run, how it ended, and how long it took."""
        said, began, refused = io.StringIO(), time.time(), None
        # With a limit of its own: without the repair this would wait for ever, and so would these checks.
        with contextlib.redirect_stdout(said), self.lib.at_most(15, "the start"):
            try:
                w.start(back=False)
            except SystemExit as e:
                refused = str(e)
        return said.getvalue(), refused, time.time() - began

    def next_line(self, w):
        with self.lib.at_most(10, "reading the line after the first"):
            return w.proc.stdout.readline()

    def test_a_start_that_says_its_page_first_comes_up_and_keeps_its_later_lines(self):
        w = self.stand_in(AT + "\n  home:  somewhere\n")
        said, refused, _ = self.start(w)
        self.assertIsNone(refused)
        self.assertEqual((w.url, said), ("http://127.0.0.1:4321", ""))
        self.assertEqual(self.next_line(w), "  home:  somewhere\n", "a part that reads on still finds the next line")

    def test_a_warning_before_the_page_ends_the_start_at_once_with_its_words(self):
        for name, first in (("its own block", CANNOT), ("one line", "workroom: warning: copilot is left out\n"),
                            ("a second one after the busy machine's", BUSY + "workroom: warning: copilot is left out\n")):
            with self.subTest(name):
                w = self.stand_in(first + AT + "\n")
                said, refused, took = self.start(w)
                self.assertIsNotNone(refused, "the start went on as if nothing had been said")
                self.assertIn("printed something else before the line for its page", refused)
                self.assertIn(first.strip().splitlines()[-1].strip(), refused, "the words it printed are not shown")
                self.assertLess(took, 20, "it waited for the end of a Workroom that lives on")
                self.assertIsNotNone(w.proc.poll(), "the Workroom it started was left running")

    def test_the_warning_of_a_busy_machine_is_let_through_and_said(self):
        w = self.stand_in(BUSY + AT + "\n  home:  somewhere\n")
        said, refused, _ = self.start(w)
        self.assertIsNone(refused)
        self.assertEqual(w.url, "http://127.0.0.1:4321")
        self.assertTrue(said.startswith("note   home: ") and "took longer than 10 seconds" in said, said)
        self.assertNotIn("FAILED", said)
        self.assertEqual(self.next_line(w), "  home:  somewhere\n")

    def test_a_start_that_prints_nothing_ends_at_its_limit(self):
        limit, self.lib.START_LIMIT = self.lib.START_LIMIT, 1
        self.addCleanup(setattr, self.lib, "START_LIMIT", limit)
        w = self.stand_in("")
        said, refused, took = self.start(w)
        self.assertIn("printed no line for its page within 1 seconds", refused or "")
        self.assertLess(took, 20)
        self.assertIsNotNone(w.proc.poll(), "the Workroom it started was left running")

    def test_a_start_that_ends_shows_all_it_said(self):
        w = self.stand_in("workroom start: this machine is not ready for agents:\n  FAIL  bubblewrap     is not installed\n", then="exit 1")
        said, refused, took = self.start(w)
        self.assertIn("it ended", refused or "")
        self.assertIn("bubblewrap     is not installed", refused)
        self.assertLess(took, 20)


class TestATimeLimit(unittest.TestCase):
    def test_a_wait_for_a_programs_output_is_ended_and_no_alarm_is_left(self):
        lib = flowlib()
        still = subprocess.Popen(["sleep", "600"], stdout=subprocess.PIPE)
        self.addCleanup(gone, still)
        began = time.time()
        with self.assertRaises(lib.TookTooLong) as late:
            with lib.at_most(0.3, "the part stuck"):
                still.stdout.read()
        self.assertLess(time.time() - began, 10)
        self.assertEqual(str(late.exception), "the part stuck did not end within 0 seconds")
        with lib.at_most(0.2, "one that ends in time"):
            pass
        time.sleep(0.6)  # an alarm left behind would go off here

    def test_a_part_that_stands_still_says_where_and_leaves_nothing_behind(self):
        # flow.py as it is, in a folder with every file it needs and one more part, which never ends.
        with tempfile.TemporaryDirectory(prefix="flow-limits-") as top:
            top = pathlib.Path(top)
            tests = top / "crates/workroom/tests"
            tests.mkdir(parents=True)
            (top / "scripts").symlink_to(ROOT / "scripts")
            for f in TESTS.iterdir():
                if f.name == "flow.py":
                    shutil.copy(f, tests / f.name)
                elif f.suffix == ".py":
                    (tests / f.name).symlink_to(f)
            (tests / "flow_stuck.py").write_text(
                "import subprocess, sys\n\n\n# seconds: 1\ndef stuck(base, others):\n"
                "    print('ok     it began', flush=True)\n"
                "    waits = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(600)', str(base)], stdout=subprocess.PIPE)\n"
                "    waits.stdout.read()\n")
            began = time.time()
            r = subprocess.run([sys.executable, str(tests / "flow.py"), "/bin/true", "--only", "stuck"], capture_output=True,
                               text=True, timeout=60, env={**os.environ, "FLOW_PART_LIMIT": "2"})
            out = r.stdout + r.stderr
            self.assertLess(time.time() - began, 60)
            self.assertEqual(r.returncode, 1, out)
            self.assertIn("FAILED the part stuck did not end within 2 seconds; the lines above say where it stood", out)
            self.assertIn("waits.stdout.read()", out, "it does not say where the part stood")
            self.assertIn("ok     it began\n", out, "what the part had printed until then is lost")
            self.assertIn("flow: 0 of 1 checks held", out)
            left = subprocess.run(["pgrep", "-f", "time.sleep\\(600\\).*workroom-flow-"], capture_output=True, text=True).stdout
            self.assertEqual(left, "", "what the part had started was left running")


if __name__ == "__main__":
    unittest.main()
