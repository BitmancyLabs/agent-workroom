"""Only the person's own request puts a change of an agent's notes or skills in place.

An agent suggests (`suggest_note`, `suggest_skill`); the person approves, on the page. A skill goes through the same
functions as a note, so what is held here holds for both. So the functions that write a note, or decide a suggestion,
are called from the page's routes and from the two files they are in, and nowhere else: not from the server that answers
an agent's tools, from messages, workflows, hooks or the coordinator. What a call can do is tested by
`crates/workroom/tests/flow_agent_notes.py` and `flow_agent_skills.py`; this reads the source, so that a new way in is
seen when it is written.

It looks at three ways: the functions that decide, by name; the SQL that writes the two tables, in every text of the
source; and the files that both know where agents' files are and write or remove files at all, with what they do it with.
Each is a list of what is there today. A new line in one is no fault: it is a place to look at, and then to add here.

What it cannot see: a path to the notes that is put together without any of the names below, SQL whose table's name comes
from somewhere else than a text of the source, and what a function listed here does with what it is given.
"""

import re
import unittest
from collections import Counter
from pathlib import Path

from test_module_loops import NOT_CODE, code_of

SRC = Path(__file__).resolve().parents[2] / "crates" / "workroom" / "src"

ROUTES = "api/routes.rs"
NOTES = "engine/agent_notes.rs"
LEARNED = "agent_files/learned.rs"
SKILL_FILES = "agent_files/skills.rs"
SUGGESTIONS = "engine/suggestions.rs"
TRIALS = "engine/trials.rs"
AGENTS = "engine/agents_page.rs"
ORGS = "engine/orgs.rs"
PUT_BACK = "database/put_back.rs"

# Each function that changes something, with the files that may call it.
MAY_CALL = {
    "approve_suggestion": {ROUTES},
    "dismiss_suggestion": {ROUTES},
    # A trial of a suggestion uses the agent's plan twice, and tells one attempt words nobody approved: only the person
    # starts one, on the page. What it tells is worked out for the trial alone.
    "start_trial": {ROUTES},
    "tasks_to_try": {ROUTES},
    "words_to_try": {TRIALS},
    "tell_for_trial": {TRIALS},
    "add_agent_note": {ROUTES},
    "change_agent_note": {ROUTES},
    "remove_agent_note": {ROUTES},
    "undo_agent_note": {ROUTES},
    "change_note": {NOTES, SUGGESTIONS},
    "put_note": {NOTES},
    "note_change_done": {NOTES},
    "decide_suggestion": {NOTES, SUGGESTIONS},
    "make_note_change": {NOTES},
    "note_change_failed": {NOTES},
    "forget_note_change": {NOTES},
    # What the person had asked for and a stop cut: gone on with at a start, and nowhere else.
    "finish_cut_note_change": {NOTES},
    "end_cut_note_change": {NOTES},
    "finish_cut_note_changes": {"engine/track.rs"},
    # Writes down a change that is in place already, before notes are looked at or told: it writes no file.
    "keep_note_changes": {NOTES, "engine/new_task.rs", "engine/actions/agents.rs"},
}

# SQL that writes one of the two tables: how often each file has it.
WRITES_ROWS = {
    (SUGGESTIONS, "insert", "suggestions"): 1,
    (NOTES, "update", "suggestions"): 1,
    (NOTES, "insert", "note_changes"): 1,
    (NOTES, "update", "note_changes"): 1,
    (NOTES, "delete", "note_changes"): 1,
    # A copy of the database put back, by the person in a terminal: what waits goes where nobody can say for whom.
    (PUT_BACK, "delete", "suggestions"): 1,
    # And changes that were under way in the copy are not gone on with.
    (PUT_BACK, "delete", "note_changes"): 1,
    # A copy from before agents had skills is given the column that says which changes are of one.
    (PUT_BACK, "alter", "note_changes"): 1,
}
# A table's name alone, from which SQL can be made; or a key of an answer (the page's state, the settings).
NAMES_A_TABLE = {
    PUT_BACK,
    "db.rs",  # the list of columns that a database is given
    "engine/reading.rs",
    ROUTES,
    "uid.rs",  # gives each row the id it has everywhere, and writes no other column
    # Which organization a suggestion is in: a request's path, the state's list, and the row read by its number.
    "api/place.rs",
    "api/apart.rs",
    "engine/placing.rs",
    "api/key_notice.rs",
    "engine/key_sent.rs",
    "engine/trials_view.rs",  # puts on each of the state's list how its last trial stands, and only reads the table
    "engine/whose_move.rs",  # counts the state's list among what waits for the person, and asks the table nothing
}

# The files that name the folders of what an agent learned, by the functions that give them or act on them: those of both
# kinds together, and under them each kind's own.
FOLDER = {
    "learned": {
        "place": {NOTES},
        "file": {NOTES},
        "remove_folders": {NOTES, AGENTS, ORGS},
        "kept": {AGENTS, ORGS},
    },
    # A new note is given a name that is free in the folder.
    "notes": {"folder": {LEARNED, NOTES}, "beside": {SKILL_FILES}, "remove_folders": {LEARNED}},
    "skills": {"folder": set(), "place": {LEARNED}, "remove_folders": {LEARNED}},
}

# The files that know the folder of the agents and write or remove files, and with what.
WRITES_FILES = {
    NOTES: {"write_file", "record_written", "remove_recorded", "fs::remove_file"},
    "agent_files.rs": {"write_file", "write_atomic"},
    "agent_files/notes.rs": {"OpenOptions", "fs::remove_dir"},  # opened to read
    SKILL_FILES: {"fs::remove_dir"},
    AGENTS: {"remove_recorded"},
    ORGS: {"record_written", "remove_recorded", "fs::remove_dir"},
    "engine/goals.rs": {"remove_org_file"},
    "engine/prompts.rs": {"record_written", "remove_recorded"},
    "goals.rs": {"write_file"},
    "orgs.rs": {"write_atomic"},
    "workflows/files.rs": {"write_atomic"},
    # An organization's workflow files: of the agents' files it uses only how the line `workspace:` is read.
    "engine/workflows.rs": {"record_written", "remove_recorded", "fs::remove_file", "fs::remove_dir"},
    # A workspace's own file, in an organization's `workspaces/`: of the agents' files they use only how a header, a line
    # and an id are read.
    "workspaces.rs": {"write_atomic"},
    "engine/workspaces.rs": {"record_written", "remove_recorded", "fs::remove_dir"},
}

ROWS = re.compile(
    r"""\b(?:(INSERT)(?:\s+OR\s+\w+)?\s+INTO|(REPLACE)\s+INTO|(UPDATE)(?:\s+OR\s+\w+)?|(DELETE)\s+FROM|(ALTER)\s+TABLE
    |(DROP)\s+TABLE(?:\s+IF\s+EXISTS)?)\s+(?:\{?\w*\}?\.)?["'`\[\\]*(suggestions|note_changes)\b""",
    re.I | re.X,
)
KNOWS = re.compile(r"\b(?:agents_of\b|places\s*\(|agent_files\s*::)")
WRITES = re.compile(
    r"\b(?:fs\s*::\s*(?:write|rename|copy|remove_\w+|hard_link|soft_link)|File\s*::\s*(?:create\w*|options)|OpenOptions"
    r"|symlink(?:at)?|write_atomic|write_file|remove_recorded|remove_org_file|record_written)\b"
)


def calls(code: str, name: str) -> int:
    """How often a function is used, its own definition left out."""
    return len(re.findall(rf"\b{name}\b", code)) - len(re.findall(rf"\bfn\s+{name}\b", code))


def texts_of(text: str) -> list[str]:
    """The texts in Rust source, without their quotes, each in one line. Comments are none, nor is the test module."""
    out = []
    for m in NOT_CODE.finditer(text):
        if re.search(r"#\[cfg\(test\)\]\s*(?:pub\(crate\) )?mod tests\s*\{", text[: m.start()][-4000:]):
            break
        if m[0].startswith(("//", "/*", "'")):
            continue
        out.append(re.sub(r"\\?\s*\n\s*", " ", re.sub(r'^b?r?#*"|"#*$', "", m[0])))
    return out


def rows_written(texts: list[str]) -> Counter:
    return Counter(
        (next(w for w in m.groups()[:6] if w).lower(), m[7].lower()) for text in texts for m in ROWS.finditer(text)
    )


def files_written(code: str) -> set[str]:
    return {re.sub(r"\s", "", w) for w in WRITES.findall(code)}


def folder_used(code: str, name: str, of: str = "notes") -> bool:
    """By `notes::NAME`, or by a `use` that takes it, or everything, out of `notes` (or another module, `of`)."""
    taken = "".join(re.findall(rf"\b{of}\s*::\s*(\{{[^;]*|\*)", code))
    return bool(re.search(rf"\b{of}\s*::\s*{name}\b", code) or re.search(rf"\b{name}\b|\*", taken))


class AgentNotes(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.code, cls.texts, cls.whole = {}, {}, {}
        for f in SRC.rglob("*.rs"):
            name = f.relative_to(SRC)
            if "tests" in name.parts or name.name.endswith("tests.rs"):
                continue
            text = f.read_text(encoding="utf-8")
            cls.code[str(name)], cls.texts[str(name)] = code_of(text), texts_of(text)
            # Without the comments that take a line and the test module, with its texts.
            text = re.sub(r"(?m)^\s*//.*$", "", text)
            cls.whole[str(name)] = re.split(r"#\[cfg\(test\)\]\s*(?:pub\(crate\) )?mod tests\s*\{", text)[0]

    def test_only_the_persons_request_changes_a_note(self):
        for name, may in MAY_CALL.items():
            using = {file for file, code in self.code.items() if calls(code, name) > 0}
            self.assertEqual(using, may, f"{name} is called from here")

    def test_the_tool_of_an_agent_reaches_no_function_that_decides(self):
        body = self.code[SUGGESTIONS]
        tool = body[body.index("fn suggestions_call"):body.index("fn open_suggestion(")]
        for name in MAY_CALL:
            self.assertEqual(calls(tool, name), 0, name)

    def test_what_became_of_a_suggestion_and_a_change_is_written_here_alone(self):
        found = {(f, *what): n for f, texts in self.texts.items() for what, n in rows_written(texts).items()}
        self.assertEqual(found, WRITES_ROWS)
        alone = {f for f, texts in self.texts.items() if {"suggestions", "note_changes"} & {t.strip() for t in texts}}
        self.assertEqual(alone, NAMES_A_TABLE)

    def test_the_folder_of_notes_is_written_in_one_place(self):
        for module, names in FOLDER.items():
            for name, may in names.items():
                using = {f for f, code in self.code.items() if folder_used(code, name, module)}
                self.assertEqual(using, may, f"{module}::{name} is used here")
        # The folder's own name in a path.
        for folder in ("notes", "skills"):
            path = re.compile(rf"""(?:join|push)\(\s*"{folder}["/]|"[^"\n]*/{folder}(?:/[^"\n]*)?\"""")
            self.assertEqual({f for f, text in self.whole.items() if path.search(text)}, {f"agent_files/{folder}.rs"})

    def test_who_knows_the_agents_folder_and_writes_files_is_known(self):
        found = {
            f: files_written(code)
            for f, code in self.code.items()
            if files_written(code) and (KNOWS.search(code) or f.startswith("agent_files"))
        }
        self.assertEqual(found, WRITES_FILES)
        # In the file of the notes: one function that writes (its name and the call in it), called by a change and by
        # taking a failed one back, and one removal.
        count = Counter(re.sub(r"\s", "", w) for w in WRITES.findall(self.code[NOTES]))
        self.assertEqual(count, {"write_file": 4, "record_written": 1, "remove_recorded": 1, "fs::remove_file": 1})

    def test_each_way_around_would_be_seen(self):
        for sql in (
            "UPDATE suggestions SET state = 'approved'",
            "update or ignore main.suggestions set state = 'approved'",
            "INSERT OR REPLACE INTO {then}.suggestions (id) VALUES (1)",
            "REPLACE INTO note_changes VALUES (1)",
            'DELETE FROM \\"suggestions\\"',
            "DROP TABLE IF EXISTS note_changes",
            "CREATE TRIGGER t AFTER INSERT ON tasks BEGIN UPDATE suggestions SET state = 'approved'; END",
        ):
            for source in (f'exec(c, "{sql}")', f'exec(c, r#"{sql}"#)', 'exec(c, "' + sql.replace(" ", " \\\n   ") + '")'):
                self.assertEqual(sum(rows_written(texts_of(source)).values()), 1, source)
        for sql in ("SELECT * FROM suggestions", "UPDATE tasks SET note = 'suggestions'", "UPDATE suggestions_seen SET a = 1"):
            self.assertFalse(rows_written([sql]), sql)
        self.assertEqual(texts_of('// "UPDATE suggestions"\nf("a");\n#[cfg(test)]\nmod tests { g("b"); }'), ["a"])
        for code in ("std::fs::write(p, t)", "fs :: rename(a, b)", "File::create_new(p)", "OpenOptions::new()", "write_atomic(p, t, o)"):
            self.assertTrue(files_written(code), code)
        self.assertFalse(files_written("std::fs::read_to_string(p)"))
        for code in ("notes::folder(a, b)", "use crate::agent_files::notes::{self, folder};", "use agent_files::notes::*;"):
            self.assertTrue(folder_used(code, "folder"), code)
        self.assertFalse(folder_used("use notes::{self, read}; notes::told(&all)", "folder"))


if __name__ == "__main__":
    unittest.main()
