"""Tests for scripts/in_memory.py: where the unit tests have their files."""
import os
import pathlib
import signal
import subprocess
import sys
import tempfile
import unittest
import unittest.mock

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import in_memory


class InMemory(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.top = pathlib.Path(folder.name)

    def test_the_folder_is_there_while_the_tests_run_and_gone_afterwards_also_when_they_break_off(self):
        with self.assertRaises(KeyboardInterrupt):
            with in_memory.folder(self.top, room=0) as made:
                self.assertEqual(pathlib.Path(made).parent, self.top)
                self.assertEqual(pathlib.Path(made).stat().st_mode & 0o777, 0o700, "nobody else reads the tests' files")
                (pathlib.Path(made) / "left").write_text("x")
                raise KeyboardInterrupt
        self.assertEqual(list(self.top.iterdir()), [])

    @unittest.skipIf(os.getuid() == 0, "nothing is shut for root")
    def test_what_a_test_shut_goes_too_and_nothing_that_a_link_leads_to(self):
        (outside := self.top / "outside").mkdir(mode=0o500)
        (memory := self.top / "memory").mkdir()
        with in_memory.folder(memory, room=0) as made:
            (deep := pathlib.Path(made) / "out/deep/shut/more").mkdir(parents=True)
            (deep / "file").write_text("x")
            (pathlib.Path(made) / "link").symlink_to(outside)
            for shut in (deep, deep.parent, deep.parents[1]):
                shut.chmod(0o000)
        self.assertEqual(list(memory.iterdir()), [])
        self.assertEqual(outside.stat().st_mode & 0o777, 0o500)

    def test_what_a_killed_run_left_goes_at_the_next_and_what_another_uses_stays(self):
        hold = f"import sys; sys.path.insert(0, {str(ROOT / 'scripts')!r}); import in_memory\nwith in_memory.folder({str(self.top)!r}, room=0) as made: print(made, flush=True); sys.stdin.read()"
        runs = [subprocess.Popen([sys.executable, "-c", hold], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) for _ in range(3)]
        killed, ended, going = [pathlib.Path(run.stdout.readline().strip()) for run in runs]
        (killed / "left").write_text("x")
        (self.top / "workroom-other").mkdir()
        for run, how in zip(runs, (signal.SIGKILL, signal.SIGTERM)):
            run.send_signal(how)
            run.communicate()
        self.assertTrue(killed.exists() and ended.exists())
        with in_memory.folder(self.top, room=0) as made:
            self.assertEqual({p.name for p in self.top.iterdir()}, {pathlib.Path(made).name, going.name, "workroom-other"})
        runs[2].communicate("")
        self.assertEqual([p.name for p in self.top.iterdir()], ["workroom-other"])

    def test_with_no_memory_or_too_little_the_files_stay_where_they_were(self):
        for memory, room in ((self.top / "none", 0), (self.top, 1 << 62)):
            with in_memory.folder(memory, room) as made:
                self.assertIsNone(made)
        # Where no folder can be held, none is left.
        with unittest.mock.patch.object(in_memory.fcntl, "flock", side_effect=OSError), in_memory.folder(self.top, 0) as made:
            self.assertIsNone(made)
        self.assertEqual(list(self.top.iterdir()), [])
        # The size of the folder is no word on the memory that is free.
        with unittest.mock.patch.object(in_memory, "free_memory", lambda: 1000), in_memory.folder(self.top, 501) as made:
            self.assertIsNone(made)
        self.assertGreater(in_memory.free_memory(), 0)
        self.assertEqual(in_memory.env({"TMPDIR": "/x", "A": "b"}, None), {"TMPDIR": "/x", "A": "b"})
        self.assertEqual(in_memory.env({"TMPDIR": "/x", "A": "b"}, "/m"), {"TMPDIR": "/m", "A": "b"})


if __name__ == "__main__":
    unittest.main()
