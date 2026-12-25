"""No unit test can reach this computer's real Workroom: its settings, its data, its state.

Where they are is worked out from a few variables of the environment, and those are read in one place, `folder_var` in
crates/basics/src/paths.rs, which gives a unit test none of the real ones. A second place that reads them would be a way
around it, so there is none. About ten tests once failed on every computer that has a Workroom with two organizations,
and nowhere else: they had read its settings.
"""
# fits: crates/basics/src/paths.rs
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
READS = re.compile(r'env::var(?:_os)?\(\s*"(HOME|XDG_(?:CONFIG|DATA|STATE)_HOME|WORKROOM_HOME|WORKROOM_CONFIG)"')
# paths.rs is that place. The other tests the sandbox, which hides the real home folder: it has to know where it is.
ALLOWED = {"crates/basics/src/paths.rs", "crates/fence/tests/cases/session_cases.rs"}


class RealFolders(unittest.TestCase):
    def test_the_variables_that_say_where_they_are_have_one_reader(self):
        found = []
        for f in sorted((ROOT / "crates").rglob("*.rs")):
            name = f.relative_to(ROOT).as_posix()
            if name not in ALLOWED and "/target/" not in name:
                found += [f"{name}: {m[1]}" for m in READS.finditer(f.read_text())]
        self.assertEqual(found, [], "use basics::paths::folder_var or user_home (in the program: crate::paths)")

    def test_the_search_finds_such_a_read(self):
        self.assertTrue(READS.search('std::env::var_os("HOME")') and READS.search('env::var(\n    "XDG_DATA_HOME"'))
        self.assertTrue(READS.search((ROOT / "crates/fence/tests/cases/session_cases.rs").read_text()))


if __name__ == "__main__":
    unittest.main()
