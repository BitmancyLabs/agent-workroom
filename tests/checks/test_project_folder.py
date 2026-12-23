"""One place knows the folder a project works in: `crates/workroom/src/project_folder.rs`.

A project will have several folders one day. Then the columns that say where its work is (`path`, `base_branch`,
`history`) leave the table `projects`, and whatever reads them there by itself breaks, in SQL and in JSON rows without a
word from the compiler. So everything asks the project (`project.folder()`, `.base_branch()`, `.history()`, `.is_kept()`)
or a function of that file. The fields of the typed row are closed to others by the compiler; this holds the rest to it, by the names a
project's row usually has: a row called something else gets by.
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
TOKEN = re.compile(
    r"""(?P<note>//[^\n]*|/\*.*?\*/)|'(?:\\.|[^'\\])'|r(#*)"(?P<raw>.*?)"\2|"(?P<plain>(?:\\.|[^"\\])*)\"""", re.S
)
# The table in a query, with the name it goes by there. `{projects}` is `project_folder::ROWS`: read freely, not written.
AFTER = r"(?:WHERE|ON|ORDER|LEFT|INNER|CROSS|JOIN|GROUP|LIMIT|UNION|SET)\b"
TABLE = re.compile(rf"(?:\bFROM|\bJOIN|,)\s*(?:main\.)?projects\b(?:\s+(?:AS\s+)?(?!{AFTER})(\w+))?", re.I)
WRITE = re.compile(r"\bUPDATE\s+(?:main\.)?\{?projects\}?\s+SET\b(.*)", re.I | re.S)
INSERT = re.compile(r"\bINTO\s+(?:main\.)?\{?projects\b", re.I)
# What a project's row is called in the code. The compiler cannot tell it from another JSON value, nor can this.
ROW = r"(?:\b(?:p|r|row|proj|\w*projects?)(?:\[\w+\])?|\brow\(\s*\"projects\"[^;{}]*?\)\??)"
JSON_READ = re.compile(
    rf"""{ROW}\s*\[\s*"{COLUMN}"\s*\]|{ROW}\s*\.\s*(?:get|pointer)\(\s*"/?{COLUMN}"\s*\)"""
    rf"""|\b\w+\(\s*&?(?:p|proj|\w*project)\s*,\s*"{COLUMN}"|\[\s*"(?:base_branch|history)"\s*\]"""
)


def without_tests(text: str) -> str:
    return re.split(r"#\[cfg\(test\)\]\s*(?:pub\(\w+\) )?mod tests\s*\{", text)[0]


def selects(query: str) -> list[str]:
    """The query and each query inside it, every one without those inside it: a bare name belongs to its own."""
    inner = re.compile(r"\(\s*(SELECT\b(?:[^()]|\([^()]*\))*)\)", re.I)
    found = []
    while m := inner.search(query):
        # The innermost first: one that holds another query waits until that one is taken out.
        at = m
        while deeper := inner.search(at[1]):
            at = deeper
        found.append(at[1])
        query = query.replace(at[0], " ", 1)
    return [*found, query]


def sql_faults(query: str) -> bool:
    """Whether a query reads or writes a project's folder by the table's own columns."""
    query = re.sub(r"'[^']*'|\(\s*\*\s*\)", " ", re.sub(r'\\["\n]', " ", query))
    query = re.sub(r"\.\s+", ".", query)
    if INSERT.search(query):
        return True
    if m := WRITE.search(query):
        return bool(re.search(rf"\b{COLUMN}\b", m[1]))
    for m in TABLE.finditer(query):
        if re.search(rf"\b{m[1] or 'projects'}\.(?:\*|{COLUMN}\b)", query):
            return True
    # A bare name beside this table is its column: were it another's too, SQLite would refuse the query.
    return any(
        TABLE.search(one) and re.search(rf"\bSELECT\s+(?:DISTINCT\s+)?\*|,\s*\*|(?<![\w.]){COLUMN}\b(?!\s*\.)", one, re.I)
        for one in selects(query)
    )


def faults(text: str) -> list[str]:
    code = without_tests(text)
    found = [m[0] for m in TOKEN.finditer(code) if sql_faults(m["raw"] or m["plain"] or "")]
    bare = TOKEN.sub(lambda m: " " if m["note"] else m[0], code)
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
            '"SELECT t.id, p.* FROM tasks t JOIN projects p ON p.id = t.project_id"',
            '"SELECT t.id, path FROM tasks t JOIN projects p ON p.id = t.project_id"',
            '"SELECT p.path FROM tasks t, projects p"',
            '"SELECT path FROM main.projects"',
            '"SELECT t.id, (SELECT path FROM projects WHERE id = t.project_id) FROM tasks t"',
            '"SELECT 1 FROM tasks WHERE 1 = (SELECT count(path) FROM projects)"',
            '"SELECT p.\\"path\\" FROM projects p"',
            'format!("UPDATE {projects} SET path = ?1")',
            '"INSERT OR REPLACE INTO projects (path) VALUES (?1)"',
            'of(&project, "base_branch")',
            'row["path"].as_str()',
            'projects[0]["path"]',
            'self.row("projects", id)?["path"]',
            'self.row("projects", int(&t, "project_id"))?["path"]',
            'project.get("path")',
            'project.pointer("/path")',
            '"https://x"; project["path"]',
        ):
            self.assertTrue(faults(f"fn f() {{ {code}; }}"), code)

    def test_what_is_not_a_projects_folder_is_left_alone(self):
        for code in (
            '"SELECT id, name FROM projects ORDER BY id"',
            '"SELECT t.id, f.path, p.name FROM files f JOIN projects p ON p.id = f.project_id"',
            '"UPDATE projects SET lead_on = ?1 WHERE id = ?2"',
            '"SELECT * FROM tasks"',
            '"SELECT t.* FROM tasks t JOIN projects p ON p.id = t.project_id WHERE p.kind = ?1"',
            '"SELECT * FROM tasks WHERE project_id IN (SELECT id FROM projects WHERE kind = ?1)"',
            '"SELECT COUNT(*) AS n FROM projects"',
            'format!("SELECT t.id, p.path FROM tasks t JOIN {projects} p ON p.id = t.project_id")',
            'self.row("tasks", id)?["path"]',
            'body["path"].as_str()',
            'project["check_command"]',
            "project.folder()",
            '// "SELECT * FROM projects"',
            'x; #[cfg(test)]\nmod tests { fn t() { "SELECT * FROM projects"; }',
        ):
            self.assertEqual(faults(f"fn f() {{ {code}; }}"), [], code)


if __name__ == "__main__":
    unittest.main()
