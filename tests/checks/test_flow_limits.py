# seconds: 25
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
import signal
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

    def test_a_start_that_cannot_run_commands_as_root_names_the_way_to_run_as_a_user(self):
        from unittest import mock
        # Another warning has another cause: root is not blamed for it.
        other = "workroom: warning:\n  the agent hermes is left out\n"
        for uid, first, named in ((0, CANNOT, True), (1000, CANNOT, False), (0, other, False)):
            with self.subTest(uid=uid, first=first), mock.patch.object(self.lib.os, "geteuid", return_value=uid):
                _, refused, _ = self.start(self.stand_in(first + AT + "\n"))
                self.assertIsNotNone(refused, "the start went on as if nothing had been said")
                self.assertEqual("scripts/as_user.sh" in refused, named, refused)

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
        self.assertIn("it did not print the line for its page within 1 seconds", refused or "")
        self.assertLess(took, 20)
        self.assertIsNotNone(w.proc.poll(), "the Workroom it started was left running")

    def test_a_start_that_stops_after_the_busy_warning_is_said_to_be_late_not_to_have_said_something_else(self):
        limit, self.lib.START_LIMIT = self.lib.START_LIMIT, 1
        self.addCleanup(setattr, self.lib, "START_LIMIT", limit)
        w = self.stand_in(BUSY)
        said, refused, took = self.start(w)
        self.assertIn("it did not print the line for its page within 1 seconds", refused or "")
        self.assertNotIn("something else", refused)
        self.assertIn("took longer than 10 seconds", refused, "what it had printed until then is not shown")

    def test_a_line_that_comes_after_the_limit_is_shown_and_not_blamed(self):
        limit, self.lib.START_LIMIT = self.lib.START_LIMIT, 1
        self.addCleanup(setattr, self.lib, "START_LIMIT", limit)
        w = self.stand_in(AT + "\n", then="exec sleep 600")
        w.program.write_text(w.program.read_text().replace("#!/bin/sh\n", "#!/bin/sh\nsleep 2\n"))
        said, refused, took = self.start(w)
        self.assertIn("it did not print the line for its page within 1 seconds", refused or "")
        self.assertNotIn("something else", refused)

    def test_a_start_that_ends_shows_all_it_said(self):
        w = self.stand_in("workroom start: this machine is not ready for agents:\n  FAIL  bubblewrap     is not installed\n", then="exit 1")
        said, refused, took = self.start(w)
        self.assertIn("it ended (1). It printed: ", refused or "")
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
        self.assertEqual(str(late.exception), "the part stuck did not end within 0.3 seconds")
        before = signal.getsignal(signal.SIGALRM)
        with lib.at_most(0.2, "one that ends in time"):
            self.assertIsNot(signal.getsignal(signal.SIGALRM), before)
        self.assertIs(signal.getsignal(signal.SIGALRM), before, "what an alarm did before is not put back")
        time.sleep(0.6)  # an alarm left behind would go off here

    def test_a_record_is_read_while_its_last_entry_is_being_written(self):
        self.addCleanup((folder := tempfile.TemporaryDirectory()).cleanup)
        record = pathlib.Path(folder.name) / "ledger.ndjson"
        whole = '{"action":"note","said":"grün"}\n'.encode()
        for cut in range(len(whole)):
            record.write_bytes(whole + whole[:cut])
            self.assertEqual([e["action"] for e in flowlib().whole_entries(record)], ["note"], cut)
        # A damaged line before the last is not passed over.
        record.write_bytes(whole[:9] + b"\n" + whole)
        with self.assertRaises(ValueError):
            flowlib().whole_entries(record)

    def test_the_limit_is_not_an_error_a_part_may_catch(self):
        self.assertFalse(issubclass(flowlib().TookTooLong, Exception))

    def test_a_parts_limit_is_many_times_its_own_time_and_well_below_a_whole_run(self):
        lib = flowlib()
        asked = os.environ.pop("FLOW_PART_LIMIT", None)
        self.addCleanup(lambda: os.environ.pop("FLOW_PART_LIMIT", None) if asked is None else os.environ.update(FLOW_PART_LIMIT=asked))
        self.assertEqual([lib.part_limit(n) for n in (1, 60, 70, 75, 300)], [480, 480, 560, 600, 600])
        os.environ["FLOW_PART_LIMIT"] = "7.5"
        self.assertEqual(lib.part_limit(60), 7.5)
        for wrong in ("0", "-3", "soon", "nan"):
            os.environ["FLOW_PART_LIMIT"] = wrong
            with self.subTest(wrong), self.assertRaises(SystemExit):
                lib.part_limit(60)

    def run_parts(self, parts, *args, env=None):
        """flow.py as it is, in a folder with every file it needs and the parts given here in place of its own. Gives
        what it printed, its exit code, the seconds it took, and a word that only what these parts start carries."""
        top = pathlib.Path(tempfile.mkdtemp(prefix="flow-limits-"))
        self.addCleanup(shutil.rmtree, top, ignore_errors=True)
        tests = top / "crates/workroom/tests"
        tests.mkdir(parents=True)
        (top / "scripts").symlink_to(ROOT / "scripts")
        for f in TESTS.iterdir():
            if f.name == "flow.py":
                shutil.copy(f, tests / f.name)
            elif f.suffix == ".py":
                (tests / f.name).symlink_to(f)
        for name, body in parts.items():
            (tests / f"flow_{name}.py").write_text(body.replace("TOKEN", top.name))
        began = time.time()
        r = subprocess.run([sys.executable, str(tests / "flow.py"), "/bin/true", *args], capture_output=True, text=True,
                           timeout=90, env={**os.environ, "FLOW_FOLDER": str(top), **(env or {})})
        # What it says first where no sandbox can be made (scripts/as_in_a_task.py) is no word of the run.
        said = "".join(line for line in r.stderr.splitlines(True) if not line.startswith("as_in_a_task: "))
        return r.stdout + said, r.returncode, time.time() - began, top.name

    def left(self, token):
        return subprocess.run(["pgrep", "-f", f"time.sleep\\(600\\).*{token}"], capture_output=True, text=True).stdout

    def test_a_part_that_stands_still_says_where_and_leaves_nothing_behind(self):
        # As many parts are written: every error of a piece becomes a failed check and the part goes on. The limit
        # must not end as one of those.
        out, code, took, token = self.run_parts({"stuck": (
            "import subprocess, sys\n\n\n# seconds: 1\ndef stuck(base, others):\n"
            "    print('ok     it began', flush=True)\n"
            "    for piece in (1, 2):\n"
            "        try:\n"
            "            waits = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(600)', str(base), 'TOKEN'], stdout=subprocess.PIPE)\n"
            "            waits.stdout.read()\n"
            "        except Exception as e:\n"
            "            print(f'FAILED a piece could not run to its end: {e}', flush=True)\n")},
            "--only", "stuck", env={"FLOW_PART_LIMIT": "2"})
        self.assertLess(took, 60)
        self.assertEqual(code, 1, out)
        self.assertIn("ok     it began\n", out, "what the part had printed until then is lost")
        self.assertIn("FAILED the part stuck did not end within 2 seconds; the lines above say where it stood", out)
        self.assertIn("waits.stdout.read()", out, "it does not say where the part stood")
        self.assertNotIn("a piece could not run to its end", out, "the part took the limit for an error of its own and went on")
        self.assertTrue(out.rstrip().splitlines()[-1].startswith("flow: 0 of 1 checks held"), out)
        self.assertEqual(self.left(token), "", "what the part had started was left running")

    def test_a_workroom_that_does_not_end_when_told_is_said_before_the_count_and_fails_the_part(self):
        out, code, took, token = self.run_parts({"deaf": (
            "import signal, subprocess, sys\nfrom flowlib import check, Workroom\n\n\n# seconds: 1\ndef deaf(base, others):\n"
            "    w = Workroom(base / 'h-deaf', accept=False)\n"
            "    w.proc = subprocess.Popen([sys.executable, '-c', 'import signal, time; signal.signal(signal.SIGTERM, signal.SIG_IGN);"
            " print(1, flush=True); time.sleep(600)', 'TOKEN'], stdout=subprocess.PIPE)\n"
            "    w.proc.stdout.readline()\n"
            "    others.append(w)\n"
            "    check(True, 'the one check of this part holds')\n")}, "--only", "deaf")
        lines = out.rstrip().splitlines()
        self.assertEqual(code, 1, out)
        self.assertIn("FAILED the Workroom of h-deaf did not end within 10 seconds of being told to stop", lines)
        self.assertTrue(lines[-1].startswith("flow: 1 of 2 checks held"), out)
        self.assertEqual(self.left(token), "", "the Workroom that would not end was left running")


if __name__ == "__main__":
    unittest.main()
