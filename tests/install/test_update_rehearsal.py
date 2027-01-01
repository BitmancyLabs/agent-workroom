"""Tests for tests/install/update_rehearsal.py, with this checkout's debug build on both sides: that a rehearsal passes,
and that it fails, and says of what, when the new side loses something."""
import os, pathlib, re, shutil, subprocess, sys, tempfile, unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tests" / "install" / "update_rehearsal.py"
PROGRAM = ROOT / "target" / "debug" / "workroom"
sys.path.insert(0, str(SCRIPT.parent))
import update_rehearsal

# A "new" Workroom that does something to the database before it starts, and is this one in all else.
WRAPPER = """#!{python}
import os, sqlite3, sys
args = sys.argv[1:]
at = args.index("--home") + 1
{first}
os.execv({program!r}, [{program!r}, *args])
"""
WORDS = """if args[0] == "start":
    with sqlite3.connect(args[at] + "/workroom.db") as c:
        c.execute("DELETE FROM events WHERE kind = 'say' AND task_id = (SELECT id FROM tasks WHERE title = 'At rest')")
        c.execute("UPDATE tasks SET prompt = prompt || char(10) || 'say more' WHERE title = 'Not started'")
    c.close()"""
# Not a loss: the database as one from before it had a version, so that this start changes it and copies it first.
OLDER = """if args[0] == "start":
    c = sqlite3.connect(args[at] + "/workroom.db")
    c.executescript("DROP TABLE database_log; PRAGMA user_version = 0;")
    c.close()"""


class OlderBuildsTest(unittest.TestCase):
    def test_the_list_is_read_and_printed(self):
        builds = update_rehearsal.older_builds((SCRIPT.parent / "older_builds.txt").read_text())
        self.assertEqual([version for _, version, _ in builds][:2], [0, 1])
        r = subprocess.run([sys.executable, SCRIPT, "--list"], capture_output=True, text=True)
        self.assertEqual((r.returncode, r.stdout.split()), (0, [commit for commit, _, _ in builds]))

    def test_a_bad_line_is_refused(self):
        good = "a" * 64 + " 2 a release"
        self.assertEqual(update_rehearsal.older_builds(f"# why\n\n{good}\n"), [("a" * 64, 2, "a release")])
        for bad in ("a" * 8 + " 2 cut short", "a" * 64 + " two a word", "a" * 64 + " 2", "main 2 a branch"):
            with self.subTest(bad), self.assertRaisesRegex(ValueError, "line 2 "):
                update_rehearsal.older_builds(f"{good}\n{bad}\n")
        with self.assertRaisesRegex(ValueError, "no commit"):
            update_rehearsal.older_builds("# nothing\n")


class RehearsalTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not (PROGRAM.exists() and PROGRAM.with_name("workroom-fence").exists()):
            subprocess.run(["cargo", "build", "--locked", "--workspace"], cwd=ROOT, check=True)

    def setUp(self):
        self.folder = pathlib.Path(tempfile.mkdtemp(prefix="wr-", dir=os.environ.get("FLOW_FOLDER") or "/var/tmp"))
        self.addCleanup(shutil.rmtree, self.folder, ignore_errors=True)

    def rehearse(self, first=None):
        """(exit code, what it printed, its FAILED lines) with this build as the new one, wrapped to do `first`."""
        new = PROGRAM
        if first:
            new = self.folder / "new"
            new.write_text(WRAPPER.format(python=sys.executable, program=str(PROGRAM), first=first))
            new.chmod(0o755)
        r = subprocess.run([sys.executable, SCRIPT, "--old", PROGRAM, "--old-tests", ROOT / "crates/workroom/tests", "--new", new],
                           env={**os.environ, "FLOW_FOLDER": str(self.folder)}, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        return r.returncode, r.stdout, re.findall(r"^FAILED (.*)", r.stdout, re.M)

    def left(self):
        return list(self.folder.glob("update-*"))

    def test_the_same_build_on_both_sides_passes_and_keeps_no_copy(self):
        code, said, bad = self.rehearse()
        self.assertEqual((code, bad), (0, []), said)
        for line in ("no copy of the database was kept without a change", "a follow-up works", "Finish works", "a first start works",
                     "`workroom record verify` says that the record is intact", "the way back is not needed"):
            self.assertIn(f"ok     {line}", said)
        self.assertEqual(self.left(), [], "nothing is left of one that passed")

    def test_where_a_copy_was_made_the_way_back_is_gone(self):
        code, said, bad = self.rehearse(OLDER)
        self.assertEqual((code, bad), (0, []), said)
        new, _, back = said.partition("--- back: ")
        self.assertIn("ok     `workroom database put-back` goes back to the copy", new)
        self.assertIn('ok     the task "At rest" has its title and state  [At rest: idle, was idle]', back)

    def test_the_tasks_whose_words_are_gone_or_changed_are_named(self):
        code, said, bad = self.rehearse(WORDS)
        self.assertEqual((code, [line.split("  [")[0] for line in bad]),
                         (1, [f'the task "{name}" has all its words' for name in ("At rest", "Not started")]), said)
        self.assertEqual([said.count(f"left in {folder.resolve()}\n") for folder in self.left()], [1], said)


if __name__ == "__main__":
    unittest.main()
