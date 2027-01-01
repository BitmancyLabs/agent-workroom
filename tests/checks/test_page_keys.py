"""Every key the page has is in its one list, `lib/keys.ts`, which Keyboard in Settings shows and Ctrl K reads.

A key heard by a listener of its own would work and be in no list, and nobody could change it or switch it off. So a file
of the page that listens for keys on the whole window, or asks whether Ctrl, Alt or Cmd is held, is refused unless it is
in `KNOWN`, with why it is no key that belongs in the list. A new key goes into `KEYS` (or, when it can never change, into
`FIXED`) and is heard with `useKey`.
"""

import re
import unittest
from pathlib import Path

SRC = Path(__file__).resolve().parents[2] / "crates" / "workroom" / "web-app" / "src"

# Copies of the design kit: not changed here, and what they listen for the page does not use.
COPIES = ("components/workbench/",)

LISTENS = re.compile(r"""(?:window|document)\.addEventListener\(\s*["']key""")
HELD = re.compile(r"\b(?:ctrlKey|metaKey|altKey)\b")

KNOWN = {
    "lib/keys.ts": "the list itself, and its one listener",
    "shell/Shell.tsx": "Escape (FIXED): closes what is open on top",
    "shell/Beside.tsx": "Escape (FIXED): puts the page beside aside; and a click with Ctrl held",
    "task/useDetails.ts": "Escape (FIXED): closes the details",
    "task/SessionPane.tsx": "whether a hand moves the conversation",
    "lib/beside.ts": "Ctrl Enter (FIXED) and a click with Ctrl held: beside",
    "pages/Project.tsx": "Ctrl Enter (FIXED): sends",
    "pages/CardPanel.tsx": "Ctrl Enter (FIXED): sends",
    "task/Sides.tsx": "Ctrl Enter (FIXED): sends",
    "task/MarkLines.tsx": "the arrows and Enter (FIXED), in the list of a change's lines; with Ctrl held they are the browser's own",
    "task/MarkWords.tsx": "the arrows and Enter (FIXED), in a document that is drawn; with Ctrl held they are the browser's own",
    "task/MarkCells.tsx": "the arrows and Enter (FIXED), in a table that is drawn; with Ctrl held they are the browser's own",
    "pages/Board.tsx": "a click with Ctrl held is the browser's own",
}


def hears(code: str) -> bool:
    return bool(LISTENS.search(code) or HELD.search(code))


class PageKeys(unittest.TestCase):
    def test_every_key_is_in_the_list(self):
        files = {str(f.relative_to(SRC)): f.read_text(encoding="utf-8") for f in [*SRC.rglob("*.ts"), *SRC.rglob("*.tsx")]}
        found = {name for name, code in files.items() if hears(code) and not name.startswith(COPIES)}
        self.assertEqual(found - set(KNOWN), set(), "a key heard outside lib/keys.ts: put it in its list, and hear it with useKey")
        self.assertEqual(set(KNOWN) - found, set(), "listed here, and hears no key any more: take the line out")

    def test_every_key_that_can_be_changed_is_heard(self):
        code = (SRC / "lib" / "keys.ts").read_text(encoding="utf-8")
        ids = re.search(r"export type KeyId = ([^;]+);", code)
        self.assertIsNotNone(ids)
        page = "\n".join(f.read_text(encoding="utf-8") for f in [*SRC.rglob("*.ts"), *SRC.rglob("*.tsx")] if f.name != "keys.ts")
        for key in re.findall(r'"(\w+)"', ids[1]):
            self.assertRegex(page, rf'\b(?:useKey|isKey)\("{key}"', f"{key} is in the list, and nothing does it")

    def test_a_listener_is_seen(self):
        self.assertTrue(hears('window.addEventListener("keydown", f)'))
        self.assertTrue(hears("if (e.ctrlKey) go()"))
        self.assertFalse(hears('useKey("next", f)'))


if __name__ == "__main__":
    unittest.main()
