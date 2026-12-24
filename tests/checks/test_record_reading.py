# fits: crates/workroom/src/engine/record_look.rs crates/workroom/src/engine/reading.rs crates/workroom/src/consent/mod.rs crates/ledger/src/record.rs crates/workroom/src/record.rs crates/workroom/src/database/put_back.rs crates/ledger/src/waiting.rs
"""The record is looked through a line at a time: `ledger::record::each_line` and `last_matching`.

The record grows for as long as Workroom is used, and the page looks through it whenever somebody opens a task or the
Overview. A look that read the whole file and kept every entry took the record's size several times over on each ask,
and the running program never gave that memory back. So in the code of the program that runs, whatever names the
record's file reads no file whole; the engine's readings (`Engine::record_last`, `record_each`, `record_entries`) and
"Before you start" go through the two functions above. The commands a person runs by hand and that end (`workroom
record`, putting a database back) may: they are listed with their reason. The package that writes and checks the
record (`crates/ledger`) reads no file whole, but for the small one listed.

It goes by names and by three ways of reading a file whole: a path that is called something else, or a reading that
gathers every line itself, gets by. What a look holds is measured by `crates/ledger/tests/lines_memory.rs` and
`crates/store/tests/since_memory.rs`.
"""

import re
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parents[2] / "crates" / "workroom" / "src"
LEDGER = SRC.parents[1] / "ledger" / "src"

# Read whole by a command that a person runs and that ends, not by the program that serves the page.
BY_HAND = {
    "record.rs": "`workroom record` prints, checks or copies the record once and ends",
    "database/put_back.rs": "putting a database back reads the record once, while Workroom is stopped",
}

# In the package that keeps the record: files, by their path in it, that read another file than the record.
NOT_THE_RECORD = {
    "waiting.rs": "the steps that wait to be written are a small file of their own, emptied as they go in",
}

NAMES = re.compile(r"\brecord_file\b")
WHOLE = re.compile(r"\bread_to_string\s*\(|\bfs::read\s*\(|\bread_to_end\s*\(")


def without_tests(text: str) -> str:
    return re.split(r"#\[cfg\(test\)\]\s*(?:pub\(\w+\) )?mod tests\s*\{", text)[0]


def is_test(rel: str) -> bool:
    return bool(re.search(r"(^|/)tests(\.rs$|/)|_tests\.rs$", rel))


def reads_whole(text: str) -> list[str]:
    """The whole-file reads of a source text that names the record's file; none when it does not name it."""
    text = without_tests(text)
    if not NAMES.search(text):
        return []
    return [line.strip() for line in text.splitlines() if WHOLE.search(line) and not line.lstrip().startswith("//")]


def faults() -> dict[str, list[str]]:
    found = {}
    for file in sorted(SRC.rglob("*.rs")):
        rel = file.relative_to(SRC).as_posix()
        if is_test(rel) or rel in BY_HAND:
            continue
        if lines := reads_whole(file.read_text("utf-8")):
            found[rel] = lines
    return found


class RecordReading(unittest.TestCase):
    def test_nothing_that_names_the_records_file_reads_a_file_whole(self):
        self.assertEqual(
            faults(),
            {},
            "read the record with ledger::record::each_line or last_matching (Engine::record_last, record_each)",
        )

    def test_the_package_that_keeps_the_record_reads_no_file_whole(self):
        for file in sorted(LEDGER.rglob("*.rs")):
            if file.relative_to(LEDGER).as_posix() in NOT_THE_RECORD:
                continue
            lines = without_tests(file.read_text("utf-8")).splitlines()
            whole = [line.strip() for line in lines if WHOLE.search(line) and not line.lstrip().startswith("//")]
            self.assertEqual(whole, [], f"crates/ledger/src/{file.name}: read it a line or a piece at a time")

    def test_the_readings_go_through_the_line_reader(self):
        for rel in ("engine/record_look.rs", "consent/mod.rs"):
            text = without_tests((SRC / rel).read_text("utf-8"))
            self.assertTrue("ledger::record::last_matching(" in text, f"{rel} no longer reads through last_matching")
        ledger = (LEDGER / "record.rs").read_text("utf-8")
        body = re.search(r"\nfn each_raw\(.*?\n}\n", ledger, re.S)[0]
        self.assertTrue("read_until(" in body and not WHOLE.search(body), "each_raw reads a line at a time")
        # Each to the end of the function and no further: one at the file's top level, one a method.
        for name, body in (
            ("each_line", re.search(r"\npub fn each_line\(.*?\n}\n", ledger, re.S)[0]),
            ("holds", re.search(r"\n    pub fn holds\(.*?\n    }\n", ledger, re.S)[0]),
        ):
            self.assertTrue("each_raw(" in body and "\nfn " not in body[1:], f"{name} reads through each_raw")

    def test_every_file_listed_as_by_hand_is_there_and_still_needs_it(self):
        for rel in BY_HAND:
            with self.subTest(rel):
                self.assertTrue(reads_whole((SRC / rel).read_text("utf-8")), "take it off the list")
        for name in NOT_THE_RECORD:
            with self.subTest(name):
                self.assertTrue(WHOLE.search(without_tests((LEDGER / name).read_text("utf-8"))), "take it off the list")

    def test_a_whole_read_beside_the_records_file_is_found(self):
        was = (
            "fn record_lines(&self) {\n"
            "    let path = crate::paths::record_file(&self.home);\n"
            "    let text = std::fs::read_to_string(&path);\n}\n"
        )
        self.assertEqual(reads_whole(was), ["let text = std::fs::read_to_string(&path);"])
        self.assertEqual(len(reads_whole("fn f(record_file: &Path) { let b = fs::read(record_file); }")), 1)
        self.assertEqual(len(reads_whole("let f = record_file(h);\nfile.read_to_end(&mut all);")), 1)

    def test_other_reads_and_tests_are_let_be(self):
        self.assertEqual(reads_whole("let text = std::fs::read_to_string(&settings);"), [])
        self.assertEqual(reads_whole("let f = record_file(h);\n// once it did fs::read(f)\nlet n = thread::spawn(f);"), [])
        in_test = "fn a() {}\n#[cfg(test)]\nmod tests {\n let t = std::fs::read_to_string(record_file(h));\n}\n"
        self.assertEqual(reads_whole(in_test), [])
        self.assertTrue(is_test("engine/tests.rs") and is_test("consent/tests/mod.rs") and is_test("engine/finish_line_tests.rs"))
        self.assertFalse(is_test("engine/reading.rs"))


if __name__ == "__main__":
    unittest.main()
