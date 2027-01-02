"""A usage question without `since` counts this month alone: on Jan 1 just after midnight the answer is empty,
though the turns of December are in the meter (tests/pages-org-apart.mjs ran across that moment and its
December turns were out of the answer). Every question a test asks at the usage address says
`since=2020-01-01`, except the one in flow_budgets.py that shows what no `since` means; the rule does not
see the command line, which takes `--since 2020-01-01` where its answer reads the meter's turns. It sees the
address as `/api/usage...` or as the query `usage?by=...`, and not a page's own `usage?workspace=...`, which
is a view's address, not a question of the meter.
"""

import re
import unittest
from pathlib import Path

TESTS = Path(__file__).resolve().parents[2] / "crates" / "workroom" / "tests"
ASKS = re.compile(r"""/api/usage(?=[?"'`])(?![^"'`]*\bsince=)|usage\?by=(?![^"'`]*\bsince=)""")
MEANS_THIS_MONTH = ("flow_budgets.py", 1)


class UsageSince(unittest.TestCase):
    def test_every_usage_question_says_since(self):
        bad = [f"{path.name}:{at}" for path in sorted(TESTS.glob("*.py")) + sorted(TESTS.glob("*.mjs"))
               if path.name != MEANS_THIS_MONTH[0]
               for at, line in enumerate(path.read_text().splitlines(), 1) if ASKS.search(line)]
        self.assertEqual(bad, [], "say since=2020-01-01: without it the answer is of this month alone, and empty just after midnight on the first")
        said = sum(len(ASKS.findall(line)) for line in (TESTS / MEANS_THIS_MONTH[0]).read_text().splitlines())
        self.assertEqual(said, MEANS_THIS_MONTH[1], "the one question that means this month is no longer the only one without since")

    def test_the_rule_sees_what_it_is_for(self):
        for line in ('h.ok("GET", "/api/usage?by=item")', 'get("/api/usage")', "get(`/api/usage`)", 'at("usage?by=item")'):
            self.assertTrue(ASKS.search(line), line)
        for line in ('h.ok("GET", "/api/usage?by=day&since=2020-01-01")', '"GET /api/usage adds the meter up by account"', 'at("usage?workspace=fairs")'):
            self.assertFalse(ASKS.search(line), line)


if __name__ == "__main__":
    unittest.main()
