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
NAMES = r'"(?:HOME|XDG_(?:CONFIG|DATA|STATE)_HOME|WORKROOM_HOME|WORKROOM_CONFIG)"'
# Read straight from the environment, however `env` was brought in.
READS = re.compile(rf"\bvar(?:_os)?\(\s*{NAMES}|\bhome_dir\(")
# Named at all. Given to the shared reader is right, and so is giving one to a program that is started.
NAMED = re.compile(NAMES)
RIGHT = re.compile(rf"(?:\bfolder_var\(|\bkept_from_tests\(|\.env\(|\.env_remove\(|\bname == )\s*{NAMES}")

READS_ALLOWED = {
    "crates/basics/src/paths.rs": "the one reader",
    "crates/fence/tests/cases/session_cases.rs": "tests the sandbox, which hides the real home folder",
    "crates/chat-agent/src/lib.rs": "a program of its own, which is given its variables (`var` is an argument)",
}
# These name the variables without looking for Workroom's folders by them.
NAMED_ALLOWED = {
    **READS_ALLOWED,
    "crates/agent/src/mcp.rs": "refuses them for a tool server",
    "crates/fence/src/bwrap.rs": "what a sandbox is given",
    "crates/fence/src/env.rs": "what a sandbox is given",
    "crates/settings/src/table.rs": "the list of settings",
    "crates/workroom/src/engine/after_finish.rs": "what a command after Finish is given",
    "crates/workroom/src/engine/session/env.rs": "the folder an agent program is given",
    "crates/workroom/src/service.rs": "what the service file holds",
    "crates/worktree/src/clone.rs": "what git is given, for its own settings",
    "crates/worktree/src/merge.rs": "what git is given, for its own settings",
}


def sources():
    for f in sorted((ROOT / "crates").rglob("*.rs")):
        name = f.relative_to(ROOT).as_posix()
        if "/target/" not in name:
            yield name, f.read_text()


def named(text):
    return [m[0] for m in NAMED.finditer(RIGHT.sub("", text))]


class RealFolders(unittest.TestCase):
    def test_the_variables_that_say_where_they_are_have_one_reader(self):
        found = []
        for name, text in sources():
            if name not in READS_ALLOWED:
                found += [f"{name}: {m[0]}" for m in READS.finditer(text)]
            if name not in NAMED_ALLOWED and "/tests/" not in name:
                found += [f"{name}: {what}" for what in named(text)]
        self.assertEqual(found, [], "use basics::paths::folder_var or user_home (in the program: crate::paths)")

    def test_every_file_let_through_still_needs_it(self):
        texts = dict(sources())
        self.assertEqual([n for n in READS_ALLOWED if not READS.search(texts.get(n, ""))], [])
        self.assertEqual([n for n in NAMED_ALLOWED if not named(texts.get(n, ""))], [])

    def test_the_search_finds_the_ways_to_read_one(self):
        for text in ('std::env::var_os("HOME")', 'env::var(\n    "XDG_DATA_HOME"', 'var_os("HOME")', "env::home_dir()"):
            self.assertTrue(READS.search(text), text)
        # A function of the file's own around the environment: this is how the settings were read by unit tests.
        for text in ('set("HOME").map(', 'for name in ["HOME", "PATH"]', 'const H: &str = "WORKROOM_HOME";'):
            self.assertTrue(named(text), text)
        for text in ('folder_var("HOME")', '.env("HOME", dir)', 'kept_from_tests("WORKROOM_HOME")'):
            self.assertEqual(named(text), [], text)


if __name__ == "__main__":
    unittest.main()
