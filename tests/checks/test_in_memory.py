"""Tests for scripts/in_memory.py: where the unit tests have their files."""
import pathlib
import sys
import tempfile
import unittest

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

    def test_with_no_memory_or_too_little_the_files_stay_where_they_were(self):
        for memory, room in ((self.top / "none", 0), (self.top, 1 << 62)):
            with in_memory.folder(memory, room) as made:
                self.assertIsNone(made)
        self.assertEqual(in_memory.env({"TMPDIR": "/x", "A": "b"}, None), {"TMPDIR": "/x", "A": "b"})
        self.assertEqual(in_memory.env({"TMPDIR": "/x", "A": "b"}, "/m"), {"TMPDIR": "/m", "A": "b"})


if __name__ == "__main__":
    unittest.main()
