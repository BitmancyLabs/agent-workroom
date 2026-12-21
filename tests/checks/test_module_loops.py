"""The program's parts depend on one another one way: no loops.

A part is a module of `crates/workroom/src` (`settings`, `orgs`, `engine`), a file or a folder. When part A uses part B
and B, straight or through others, uses A, a change in either can break the other, and neither can be read, tested or
moved alone. A loop is easy to make by accident: a small helper is written where it was first needed, and the next part
that wants it reaches up for it. The cure is nearly always to move the helper to a part of its own below both.

`KNOWN` holds the loops that are there still. A part is never added to it; a loop that is gone is taken out.
"""

import re
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parents[2] / "crates" / "workroom" / "src"

KNOWN = [{"backup", "doctor", "engine", "service"}]

# Strings (plain, raw), the characters that could be read as the start of one, and comments: none holds a use.
NOT_CODE = re.compile(r'''r(#*)".*?"\1|b?"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])'|//[^\n]*|/\*.*?\*/''', re.S)
PATH = re.compile(r"\b(crate|super)((?:\s*::\s*\w+)*)(\s*::\s*\{)?")


def code_of(text: str) -> str:
    """Rust source without its strings, its comments and its test module at the end."""
    code = NOT_CODE.sub(" ", text)
    return re.split(r"#\[cfg\(test\)\]\s*(?:pub\(crate\) )?mod tests\s*\{", code)[0]


def first_words(group: str) -> list[str]:
    """The first word of each path in the braces of a `use`, given the text after the opening brace."""
    words, depth, start = [], 0, True
    for token in re.findall(r"\w+|[{},]", group):
        if token == "{":
            depth += 1
        elif token == "}":
            depth -= 1
            if depth < 0:
                break
        elif token == ",":
            start = start or depth == 0
        elif start and depth == 0:
            words.append(token)
            start = False
    return words


def used_in(code: str, depth: int) -> set[str]:
    """The names at the top of the crate that code uses, by `crate::` or by enough `super::`. `depth` is how many
    modules deep the code's own module is (1: a part itself)."""
    names = set()
    for m in PATH.finditer(code):
        words = [w for w in re.split(r"\s*::\s*", m[2]) if w]
        if m[1] == "super":
            up = 1
            while words and words[0] == "super":
                up, words = up + 1, words[1:]
            if up != depth:
                continue
        if words:
            names.add(words[0])
        elif m[3]:
            names.update(first_words(code[m.end():]))
    return names


def parts_of(src: Path) -> dict[str, set[str]]:
    """Each part with the parts it uses."""
    uses: dict[str, set[str]] = {}
    for file in sorted(src.rglob("*.rs")):
        where = file.relative_to(src).with_suffix("").parts
        if "tests" in where or where[0] in ("main", "test_script"):
            continue
        depth = len(where) - (where[-1] == "mod")
        uses.setdefault(where[0], set()).update(used_in(code_of(file.read_text(encoding="utf-8")), depth))
    return {part: (names & uses.keys()) - {part} for part, names in uses.items()}


def loops_in(uses: dict[str, set[str]]) -> list[set[str]]:
    """The groups of parts that each reach every other of the group."""

    def reach(start: str) -> set[str]:
        seen, todo = set(), [start]
        while todo:
            for name in uses[todo.pop()] - seen:
                seen.add(name)
                todo.append(name)
        return seen

    reached = {part: reach(part) for part in uses}
    groups = []
    for part in sorted(uses):
        group = {other for other in reached[part] if part in reached[other]}
        if group and group not in groups:
            groups.append(group)
    return groups


class ModuleLoops(unittest.TestCase):
    def test_the_parts_of_the_program_make_no_new_loop(self):
        uses = parts_of(SRC)
        self.assertGreater(len(uses), 30, "the program's modules were not found")
        for group in loops_in(uses):
            ways = "\n".join(f"  {a} uses {', '.join(sorted(uses[a] & group))}" for a in sorted(group))
            self.assertTrue(
                any(group <= known for known in KNOWN),
                f"these parts depend on one another in a loop:\n{ways}\n"
                "Move what the lower one needs to a part of its own below both.",
            )

    def test_a_loop_that_is_gone_is_taken_off_the_list(self):
        self.assertEqual([k for k in KNOWN if k not in loops_in(parts_of(SRC))], [])


class Reader(unittest.TestCase):
    def test_uses_are_found_however_they_are_written(self):
        code = code_of(
            'use crate::{agent_files, orgs::{id_ok, root}, yaml::{self, Entry}};\n'
            "use crate::db;\nfn f() { crate::paths::user_home(); super::words::clip(); super::super::far::x() }\n"
            '// crate::in_a_comment::x\nlet s = "crate::in_a_string::x"; let c = \'"\'; let u = "http://a"; crate::after::x();\n'
            "#[cfg(test)]\nmod tests { use crate::only_a_test; }\n"
        )
        self.assertEqual(used_in(code, 1), {"agent_files", "orgs", "yaml", "db", "paths", "words", "after"})
        self.assertEqual(used_in(code, 2), {"agent_files", "orgs", "yaml", "db", "paths", "far", "after"})

    def test_a_loop_through_others_is_found_and_a_line_is_not(self):
        self.assertEqual(loops_in({"a": {"b"}, "b": {"c"}, "c": {"a"}, "d": {"a"}}), [{"a", "b", "c"}])
        self.assertEqual(loops_in({"a": {"b", "c"}, "b": {"c"}, "c": set()}), [])


if __name__ == "__main__":
    unittest.main()
