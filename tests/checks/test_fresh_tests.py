"""A new or changed test runs several times before it goes in (scripts/fresh_tests.py).

The script is started for real in a repository made here, with a stand-in for flow.py and for node: no Workroom.
"""
import os, sys, unittest

from test_second_go import ROOT, TESTS, Runners
import fresh_tests
from fresh_tests import FLOW, PAGE, Test

PART = "def {0}(base, others): pass\n"


class FreshTest(Runners):
    def setUp(self):
        super().setUp()
        self.write("scripts/fresh_tests.py", (ROOT / "scripts/fresh_tests.py").read_text())
        # Each test is a shell script of its name beside the repository's; a page test is one itself.
        self.write(f"{TESTS}/flow.py", f"import os, sys\nos.execvp('sh', ['sh', '{self.top}/' + sys.argv[sys.argv.index('--only') + 1]])\n")
        self.write("bin/node", '#!/bin/sh\nexec sh "$1"\n')
        (self.repo / "bin/node").chmod(0o755)
        for name in ("old", "gone", "same"):
            self.write(f"{TESTS}/flow_{name}.py", PART.format(name))
            self.write(f"{TESTS}/pages-{name}.mjs", "")
        self.write(f"{TESTS}/kitpage.mjs", "")
        self.write(f"{TESTS}/flowlib.py", "")
        self.base = self.commit()
        self.base_is(self.base)

    def fresh(self, *words, **more):
        return self.run_it("", "scripts/fresh_tests.py", *words, path=f"{self.repo}/bin:", more=more)

    def part(self, name, script):
        self.write(f"{TESTS}/flow_{name}.py", PART.format(name))
        (self.top / name).write_text(script)

    def test_which_tests_are_picked(self):
        self.write(f"{TESTS}/flow_old.py", "# changed\n" + PART.format("old"))
        self.write(f"{TESTS}/flow_two.py", PART.format("two") + PART.format("more"))
        self.write(f"{TESTS}/pages-old.mjs", "# changed\n")
        self.write(f"{TESTS}/page.mjs", "")
        for name in ("flow_gone.py", "pages-gone.mjs"):
            (self.repo / TESTS / name).unlink()
        self.write(f"{TESTS}/kitpage.mjs", "// changed\n")
        self.commit()
        self.assertEqual(self.fresh("--list"), 0, self.said)
        self.assertEqual(self.said.split(), ["old", "two", "more", "page.mjs", "pages-old.mjs"])
        # In a clone there is no event of GitHub's: it compares with origin/main.
        self.assertEqual(self.fresh("--list", GITHUB_EVENT_PATH=""), 1, self.said)
        self.git("update-ref", "refs/remotes/origin/main", self.base)
        self.assertEqual(self.fresh("--list", GITHUB_EVENT_PATH=""), 0, self.said)
        self.assertEqual(len(self.said.split()), 5, self.said)

    def test_where_nothing_fits_or_nothing_can_be_told(self):
        self.write(f"{TESTS}/flowlib.py", "# changed\n")
        self.commit()
        self.assertEqual((self.fresh("workroom"), self.said), (0, "no flow part or page test is new or changed\n"))
        self.write(f"{TESTS}/flow_walk.py", "")
        self.commit()
        self.assertEqual(self.fresh("workroom"), 0)
        self.assertIn("the change alters the first walk, which is not tried here\n", self.said)
        self.write(f"{TESTS}/flow_wrong.py", PART.format("other"))
        self.commit()
        self.assertEqual(self.fresh("workroom"), 1)
        self.assertIn("FAILED flow_wrong.py: no part wrong in it", self.said)
        self.base_is("d" * 40)
        self.assertEqual(self.fresh("workroom"), 1)
        self.assertIn("FAILED: what the change alters cannot be told", self.said)

    def test_one_that_fails_on_its_third_run_fails_the_whole(self):
        run = f'mkdir "{self.runs}/$$" && n=$(ls "{self.runs}" | wc -l)\n'
        self.part("look_back", run + '[ "$n" -ne 3 ] || { echo "FAILED it came late  [after $$ s]"; exit 1; }\n')
        self.write(f"{TESTS}/pages-menus.mjs", 'echo "ok     it opens"\n')
        self.commit()
        # One at a time, so that exactly one run is the third.
        self.write("scripts/fresh_tests.py", (ROOT / "scripts/fresh_tests.py").read_text().replace("FLOW, PAGE = 5, 2", "FLOW, PAGE = 1, 2"))
        self.assertEqual(self.fresh("workroom"), 1, self.said)
        self.assertIn("\nlook_back held 9 of 10 times\n  FAILED it came late (1 of 10 times)\npages-menus.mjs held 10 of 10 times\n", self.said)
        self.assertIn("not bad luck", self.said)
        self.assertEqual(len(os.listdir(self.runs)), 10, "no second go")

    def test_what_did_not_run_or_broke_off_did_not_hold(self):
        self.part("broken", "echo it is not there; exit 3\n")
        self.write(f"{TESTS}/pages-menus.mjs", 'echo "menus: NOT RUN, there is no Chromium or Chrome on this machine"\n')
        self.commit()
        self.assertEqual(self.fresh("workroom"), 1, self.said)
        self.assertIn("\nbroken held 0 of 10 times\n  no check said FAILED; its last lines: it is not there (10 of 10 times)\n", self.said)
        self.assertIn("\npages-menus.mjs held 0 of 10 times\n", self.said)


class HowOftenTest(unittest.TestCase):
    def test_ten_times_or_as_often_as_fits(self):
        short, long = Test("short", "", 5, True, FLOW), Test("long", "", 60, False, PAGE)
        self.assertEqual(fresh_tests.choose([short, long])[1:], (10, []))
        # Two at once: seven runs of two tests of 60 s are 420 s, and eight are 480 s.
        self.assertEqual(fresh_tests.choose([long, long._replace(name="other")])[1], 8)
        self.assertEqual(fresh_tests.choose([short._replace(name=f"n{i}", seconds=90) for i in range(8)])[1], 3)

    def test_where_three_times_do_not_fit_the_new_ones_come_first_then_the_shortest(self):
        tests = [Test(f"{'new' if new else 'changed'}-{s}", "", s, new, PAGE) for new in (False, True) for s in (100, 60, 90)]
        picked, times, left = fresh_tests.choose(tests)
        self.assertEqual([t.name for t in picked], ["new-60", "new-90", "new-100", "changed-60"])
        self.assertEqual(([t.name for t in left], times), (["changed-90", "changed-100"], 3))
