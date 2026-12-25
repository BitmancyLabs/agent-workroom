"""A page test loads its page again with `reload` of browser.mjs, which waits for the page that comes.

For some ms after a reload is asked for, the page that is about to go still answers. A test that asks for the reload by
itself and then waits for something that the old page shows too goes on at once, and looks next at a page with nothing
in it yet: the walk through the organization switcher failed that way now and then.
"""

import re
import unittest
from pathlib import Path

TESTS = Path(__file__).resolve().parents[2] / "crates" / "workroom" / "tests"
BY_ITSELF = re.compile(r"""location\.reload\(|["'`]Page\.reload["'`]""")


class Reloads(unittest.TestCase):
    def test_only_the_browsers_helper_loads_a_page_again(self):
        own = [f"{path.name}:{at}" for path in sorted(TESTS.glob("*.mjs")) if path.name != "browser.mjs"
               for at, line in enumerate(path.read_text().splitlines(), 1) if BY_ITSELF.search(line)]
        self.assertEqual(own, [], "use `await b.reload()`, or `b.reload(READY)` for a page without the usual frame")

    def test_the_rule_sees_both_ways_to_ask(self):
        for line in ('await b.evaluate("location.reload()")', 'await b.send("Page.reload", {})'):
            self.assertTrue(BY_ITSELF.search(line), line)
        self.assertFalse(BY_ITSELF.search("await b.reload();"))


if __name__ == "__main__":
    unittest.main()
