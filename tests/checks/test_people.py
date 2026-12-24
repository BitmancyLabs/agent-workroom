"""A row that a person's step makes says which person.

Which person a request is from is answered in one place (`api/mod.rs`), and what is kept of a step has that person's id in
`person_id` (`crates/workroom/src/people.rs`). A row written without it would name nobody, and nothing would say so. This
refuses a new write of such a row that leaves the id out, the name of the field written anywhere but in `people.rs`, `db.rs`
and in queries, and one more place that takes the person who runs the computer for whoever acts.
"""

import re
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parents[2] / "crates" / "workroom" / "src"

# Every table that keeps a person, as `db.rs` adds the column. `note_changes` had it from the start; `suggestions` too, but
# there it says who decided, which nobody has when the row is made.
KEEP = set(re.findall(r'\(\s*"(\w+)",\s*"person_id",', (SRC / "db.rs").read_text("utf-8"))) | {"note_changes"}
INSERT = re.compile(r"\bINSERT\s+(?:OR\s+\w+\s+)?INTO\s+(\w+)\s*\(([^)]*)\)([^\"]*)")
# What an agent asks for waits for a person: they are written down with their answer.
ASKED = {"permissions": "'pending'", "shares": "'asked'"}
# Who runs this computer: the engine reads it, a request is theirs, and so is what a schedule or a hook makes.
OWN = {"api/mod.rs", "engine/mod.rs", "engine/new_task.rs", "engine/opening.rs"}


def without_the_person(text: str) -> list[str]:
    """The tables that `text` writes a row of without saying which person."""
    text = re.sub(r"\\\n\s*", "", text)
    # A list of columns that has a name of its own.
    named = dict(re.findall(r'\bconst (\w+): &str = "([^"]*)";', text))
    text = re.sub(r"\{(\w+)\}", lambda m: named.get(m[1], m[0]), text)
    return [
        table
        for table, columns, rest in INSERT.findall(text)
        if table in KEEP and "person_id" not in columns and ASKED.get(table, '"') not in rest
    ]


def program() -> dict[str, str]:
    """Each file of the program with its text, without the tests in it."""
    found = {}
    for file in sorted(SRC.rglob("*.rs")):
        where = file.relative_to(SRC).as_posix()
        if "tests" not in where:
            text = file.read_text("utf-8")
            found[where] = re.split(r"#\[cfg\(test\)\]\s*(?:pub\(\w+\) )?mod tests\s*\{", text)[0]
    return found


class People(unittest.TestCase):
    def setUp(self):
        self.program = program()
        self.assertGreater(len(self.program), 100, "the program's files were not found")

    def test_every_row_of_a_step_says_which_person(self):
        self.assertLessEqual({"tasks", "turns", "queued", "permissions", "rules", "shares", "finish_line"}, KEEP)
        wrong = {where: tables for where, text in self.program.items() if (tables := without_the_person(text))}
        self.assertEqual(wrong, {}, "written without person_id: use people::at_hand or Engine::person_for")

    def test_whose_task_it_is_is_asked_before_the_database_is_held(self):
        # Both ask the database, which one caller holds at a time: inside its closure the thread waits for itself, for ever.
        asks = re.compile(r"params!\[[^\]]*\b(?:person_for|person_of_task|persons_of_new_task)\(")
        wrong = [where for where, text in self.program.items() if asks.search(text)]
        self.assertEqual(wrong, [], "ask Engine::person_for before self.db(..), not in its params")

    def test_the_field_is_named_in_one_place(self):
        wrong = [w for w, text in self.program.items() if '"person_id"' in text and w not in ("people.rs", "db.rs")]
        self.assertEqual(wrong, [], "use people::FIELD, and people::of to read it from a row")

    def test_who_runs_the_computer_is_asked_in_few_places(self):
        wrong = [w for w, text in self.program.items() if re.search(r"\bown_person\b", text) and w not in OWN]
        self.assertEqual(wrong, [], "who does a step is people::at_hand or Engine::person_for")


class Reader(unittest.TestCase):
    def test_a_write_without_the_person_is_found(self):
        for query, found in (
            ('"INSERT OR REPLACE INTO turns (id, \\\n   prompt) VALUES (1, 2)"', ["turns"]),
            ('"INSERT INTO shares (id, state) VALUES (1, \'allowed\')"', ["shares"]),
            ('"INSERT INTO shares (id, state) VALUES (1, \'asked\')"', []),
            ('"INSERT INTO turns (id, person_id) VALUES (1, 2)"', []),
            ('const ALL: &str = "id, by"; "INSERT INTO turns ({ALL}) SELECT 1"', ["turns"]),
            ('const ALL: &str = "id, person_id"; "INSERT INTO turns ({ALL}) SELECT 1"', []),
            ('"INSERT INTO events (id) VALUES (1)"', []),
        ):
            self.assertEqual(without_the_person(query), found, query)


if __name__ == "__main__":
    unittest.main()
