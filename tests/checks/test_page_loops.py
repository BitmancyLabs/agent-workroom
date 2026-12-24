"""The page's files depend on one another one way: no loops, and no helper that uses a screen.

The sister of test_module_loops.py, for `crates/workroom/web-app/src`. There a part is a module; here it is one file,
since each file of the page imports the others by name. When file A imports file B and B, straight or through others,
imports A, a change in either can break the other, and a screen that has nothing to do with it. An import of only a type
counts too: the file that holds the type cannot be moved or read alone either.

Loops come from a small helper written inside the screen that needed it first (opening a task, in the shell). So the
second rule: a file of `HELPERS` imports nothing of `SCREENS`. The cure for both is to move the helper to a small file
of its own in `lib/`, below everything that uses it.

`KNOWN` holds the loops that are there still: none. A file is never added to it; a loop that is gone is taken out.
"""

import posixpath
import re
import unittest
from pathlib import Path

from test_module_loops import loops_in

SRC = Path(__file__).resolve().parents[2] / "crates" / "workroom" / "web-app" / "src"

KNOWN: list[set[str]] = []

HELPERS = ("lib/", "components/", "hooks/")
SCREENS = ("shell/", "views/", "pages/", "task/", "chat/")

# A name the build points at a file of the page (vite.config.ts and tsconfig.json).
ALIASES = {"sonner": "lib/sonner-shim"}

# `import … from "x"`, `export … from "x"` and `import "x"`, each at the start of a line (so not one in a comment), and
# `import("x")` anywhere.
IMPORT = re.compile(r"""^[ \t]*(?:import|export)\b[^;'"]*?\bfrom\s*["']([^"']+)["']|^[ \t]*import\s*["']([^"']+)["']"""
                    r"""|\bimport\(\s*["']([^"']+)["']""", re.M)


def imports_in(code: str) -> list[str]:
    """What a file imports, as it is written there."""
    return [a or b or c for a, b, c in IMPORT.findall(code)]


def file_of(name: str, by: str, files: set[str]) -> str | None:
    """The file of the page that `by` means by `name`; None for a package, a style sheet or data."""
    if name in ALIASES:
        path = ALIASES[name]
    elif name.startswith("@/"):
        path = name[2:]
    elif name.startswith("."):
        path = posixpath.normpath(posixpath.join(posixpath.dirname(by), name))
    else:
        return None
    if path.endswith((".css", ".json")):
        return None
    for end in ("", ".ts", ".tsx", "/index.ts", "/index.tsx"):
        if path + end in files:
            return path + end
    raise AssertionError(f"{by} imports {name}, which this test cannot find: teach file_of how it is written")


def uses_of(sources: dict[str, str]) -> dict[str, set[str]]:
    """Each file with the files of the page it imports, given each file's text."""
    files = set(sources)
    return {by: {f for name in imports_in(code) if (f := file_of(name, by, files))} - {by} for by, code in sources.items()}


def page() -> dict[str, set[str]]:
    return uses_of({f.relative_to(SRC).as_posix(): f.read_text(encoding="utf-8")
                    for f in sorted(SRC.rglob("*")) if f.suffix in (".ts", ".tsx")})


def upward(uses: dict[str, set[str]]) -> list[str]:
    """Each import of a screen by a helper."""
    return [f"{a} uses {b}" for a in sorted(uses) if a.startswith(HELPERS) for b in sorted(uses[a]) if b.startswith(SCREENS)]


class PageLoops(unittest.TestCase):
    def test_the_files_of_the_page_make_no_new_loop(self):
        uses = page()
        self.assertGreater(len(uses), 100, "the page's files were not found")
        self.assertIn("shell/Shell.tsx", uses["main.tsx"], "the page's imports were not read")
        for group in loops_in(uses):
            ways = "\n".join(f"  {a} uses {', '.join(sorted(uses[a] & group))}" for a in sorted(group))
            self.assertTrue(
                any(group <= known for known in KNOWN),
                f"these files of the page import one another in a loop:\n{ways}\n"
                "Move what the lower one needs to a small file of its own in lib/, below both.",
            )

    def test_a_loop_that_is_gone_is_taken_off_the_list(self):
        self.assertEqual([k for k in KNOWN if k not in loops_in(page())], [])

    def test_no_helper_uses_a_screen(self):
        self.assertEqual(upward(page()), [], "a helper uses a screen: move what it needs to a file of its own in lib/")


class Reader(unittest.TestCase):
    def test_imports_are_found_however_they_are_written(self):
        code = (
            'import { a } from "./one";\nimport type { B } from "../two";\nimport c, {\n  d,\n  e,\n} from "@/three";\n'
            'import "./four";\nexport * from "./five";\nexport { f } from \'./six\';\n'
            'const Lazy = lazy(() => import("./seven"));\n'
            '// import { g } from "./in_a_comment";\nconst s = "taken from"; const t = "./in_a_string";\n'
        )
        self.assertEqual(imports_in(code), ["./one", "../two", "@/three", "./four", "./five", "./six", "./seven"])

    def test_a_name_is_followed_to_its_file(self):
        files = {"lib/a.ts", "lib/sonner-shim.ts", "views/B.tsx", "kit/index.ts"}
        for name, file in {"../lib/a": "lib/a.ts", "@/lib/a": "lib/a.ts", "./B": "views/B.tsx", "@/kit": "kit/index.ts",
                           "sonner": "lib/sonner-shim.ts", "react": None, "./ui.css": None}.items():
            self.assertEqual(file_of(name, "views/C.tsx", files), file, name)
        with self.assertRaises(AssertionError):
            file_of("./gone", "views/C.tsx", files)

    def test_a_loop_and_a_helper_that_uses_a_screen_are_found(self):
        uses = uses_of({"lib/chats.ts": 'import { newTask } from "../views/NewTask";\n',
                        "views/NewTask.tsx": 'import { modelsOf } from "@/task/chatView";\n',
                        "task/chatView.ts": 'import type { Chat } from "../lib/chats";\n'})
        self.assertEqual(loops_in(uses), [{"lib/chats.ts", "views/NewTask.tsx", "task/chatView.ts"}])
        self.assertEqual(upward(uses), ["lib/chats.ts uses views/NewTask.tsx"])


if __name__ == "__main__":
    unittest.main()
