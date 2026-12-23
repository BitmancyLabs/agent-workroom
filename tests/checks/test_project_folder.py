"""One place knows the folder a project works in: `crates/workroom/src/project_folder.rs`.

A project will have several folders one day. Then the columns that say where its work is (`path`, `base_branch`,
`history`) leave the table `projects`, and whatever reads them there by itself breaks, in SQL and in JSON rows without a
word from the compiler. So everything asks the project (`project.folder()`, `.base_branch()`, `.history()`, `.is_kept()`)
or a function of that file. The fields of the typed row are closed to others by the compiler; this holds the rest to it.
"""

import re
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parents[2] / "crates" / "workroom" / "src"

# The place itself, the typed row it is asked of, what makes, moves and puts back the tables, and the command that reads
# the page server's answers, whose names stay.
FREE = ("project_folder.rs", "rows.rs", "db.rs", "database/", "task_cli/")

COLUMN = r"(?:path|base_branch|history)"
# A string of Rust; comments and characters are matched too, so that a quote in one starts no string.
TOKEN = re.compile(r'''//[^\n]*|/\*.*?\*/|'(?:\\.|[^'\\])'|r(#*)"(?P<raw>.*?)"\1|"(?P<plain>(?:\\.|[^"\\])*)"''', re.S)
WHOLE_ROW = re.compile(r"\bSELECT\s+(?:\w+\.)?\*", re.I)
PROJECTS = re.compile(r"\b(?:FROM|JOIN)\s+projects\b(?:\s+(?:AS\s+)?(?!WHERE\b|ON\b|ORDER\b|LEFT\b|JOIN\b|GROUP\b|LIMIT\b)(\w+))?", re.I)
JSON_READ = re.compile(
    rf'''\b(?:p|\w*project)\s*\[\s*"{COLUMN}"\s*\]|\btext\(\s*&?(?:p|\w*project)\s*,\s*"{COLUMN}"|\[\s*"(?:base_branch|history)"\s*\]'''
)


def without_tests(text: str) -> str:
    return re.split(r"#\[cfg\(test\)\]\s*(?:pub\(\w+\) )?mod tests\s*\{", text)[0]


def sql_faults(query: str) -> bool:
    """Whether a query reads or writes a project's folder by the table's own columns."""
    if re.search(r"\bINTO\s+projects\b", query, re.I):
        return True
    if m := re.search(r"\bUPDATE\s+projects\s+SET\b(.*)", query, re.I | re.S):
        return bool(re.search(rf"\b{COLUMN}\b", m[1]))
    found = PROJECTS.search(query)
    if not found:
        return False
    if WHOLE_ROW.search(query):
        return True
    joined = re.search(r"\bJOIN\b", query, re.I)
    name = found[1] or "projects"
    return bool(re.search(rf"\b{name}\.{COLUMN}\b" if joined else rf"\b{COLUMN}\b", query))


def faults(text: str) -> list[str]:
    code = without_tests(text)
    found = [m[0] for m in TOKEN.finditer(code) if sql_faults(m["raw"] or m["plain"] or "")]
    bare = re.sub(r"//[^\n]*", "", code)
    return found + [m[0] for m in JSON_READ.finditer(bare)]


class ProjectFolder(unittest.TestCase):
    def test_nothing_else_reads_a_projects_folder_by_itself(self):
        read = 0
        for file in sorted(SRC.rglob("*.rs")):
            where = file.relative_to(SRC).as_posix()
            if where.startswith(FREE) or "tests" in where:
                continue
            read += 1
            found = faults(file.read_text(encoding="utf-8"))
            said = "\n".join(f"  {' '.join(f.split())}" for f in found)
            self.assertEqual(
                found,
                [],
                f"{where} reads where a project's work is by itself:\n{said}\n"
                "Ask the project (`project.folder()`, `.base_branch()`, `.history()`, `.is_kept()`), or read whole rows "
                "with a function of project_folder.rs.",
            )
        self.assertGreater(read, 100, "the program's files were not found")


class Reader(unittest.TestCase):
    def test_other_ways_are_found(self):
        for code in (
            '"SELECT * FROM projects WHERE id = ?1"',
            '"SELECT id, path FROM projects"',
            '"SELECT id FROM projects WHERE path = ?1"',
            '"SELECT t.id, p.base_branch FROM tasks t \\\n JOIN projects p ON p.id = t.project_id"',
            'r#"SELECT p.* FROM projects p"#',
            '"INSERT INTO projects (name) VALUES (?1)"',
            '"UPDATE projects SET base_branch = ?1 WHERE id = ?2"',
            'project["path"].as_str()',
            'p["path"]',
            'text(&project, "path")',
            'row["base_branch"]',
        ):
            self.assertTrue(faults(f"fn f() {{ {code}; }}"), code)

    def test_what_is_not_a_projects_folder_is_left_alone(self):
        for code in (
            '"SELECT id, name FROM projects ORDER BY id"',
            '"SELECT t.id, f.path, p.name FROM files f JOIN projects p ON p.id = f.project_id"',
            '"UPDATE projects SET lead_on = ?1 WHERE id = ?2"',
            '"SELECT * FROM tasks"',
            'body["path"].as_str()',
            'project["check_command"]',
            "project.folder()",
            '// "SELECT * FROM projects"',
            'x; #[cfg(test)]\nmod tests { fn t() { "SELECT * FROM projects"; }',
        ):
            self.assertEqual(faults(f"fn f() {{ {code}; }}"), [], code)


if __name__ == "__main__":
    unittest.main()
