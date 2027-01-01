#!/usr/bin/env python3
"""Run the flow parts and page tests that a change adds or alters several times each, many at once.

A test that fails now and then passes once, goes in, and then throws other people's changes out of the merge queue. Most
such faults show on a busy machine. So a test whose own file the change adds or alters runs TIMES times, or as often as
fits in ROOM seconds by what the tests' files say (`seconds: N`), but at least LEAST times; there is no second go. Where
even that does not fit, the tests in new files come first, then the changed ones, shortest first, and the rest is named.

What a change alters is told by second_go.py: its commits, set against main. In a clone that is origin/main as last
fetched, and what is not committed does not count. A helper that many tests share brings none of them in, and the first
walk (flow_walk.py, flow_adding.py) is no part that flowparts.py lists, so it is not tried.

usage: fresh_tests.py WORKROOM     run them; exit code 1 when any failed even once
       fresh_tests.py --list       only print the names of those the change adds or alters
"""
import collections, os, re, shlex, sys, tempfile
import second_go, side_by_side
from flowparts import FIRST_WALK, flow_parts

TIMES, LEAST, ROOM = 10, 3, 8 * 60
# So many at once: the flow parts first, then the page tests, as many as CI runs beside each other.
FLOW, PAGE = 5, 2
Test = collections.namedtuple("Test", "name words seconds new jobs")


def altered():
    """What second_go.altered gives, in a clone too: it reads GitHub's event, and an empty one means `against main`."""
    if os.environ.get("GITHUB_EVENT_PATH"):
        return second_go.altered()
    with tempfile.NamedTemporaryFile("w") as event:
        event.write("{}")
        event.flush()
        os.environ["GITHUB_EVENT_PATH"] = event.name
        try:
            return second_go.altered()
        finally:
            del os.environ["GITHUB_EVENT_PATH"]


def fresh(paths):
    """The tests whose own file is among `paths`."""
    folder = second_go.ROOT / second_go.TESTS
    parts, lost = flow_parts(folder)
    if lost:
        raise SystemExit("\n".join(f"FAILED {name}: {why} (scripts/flowparts.py)" for name, why in lost.items()))
    since = second_go.base(second_go.ROOT)
    new = lambda file: second_go.git(second_go.ROOT, "cat-file", "-e", f"{since}:{second_go.TESTS}{file}").returncode != 0
    mine = lambda file: second_go.TESTS + file in paths
    found = [Test(part, f"{sys.executable} {second_go.TESTS}flow.py WORKROOM --only {part}", seconds, new(f"{stem}.py"), FLOW)
             for part, (stem, seconds) in parts.items() if mine(f"{stem}.py")]
    return found + [Test(f.name, f"node {second_go.TESTS}{f.name} WORKROOM", side_by_side.seconds_of(f), new(f.name), PAGE)
                    for f in sorted(folder.glob("page*.mjs")) if re.match(r"pages-|page\.mjs$", f.name) and mine(f.name)]


def takes(tests, times):
    """The seconds that `times` runs of each test take."""
    whole = 0
    for jobs in (FLOW, PAGE):
        weight = {t.name: t.seconds for t in tests if t.jobs == jobs}
        whole += max(sum(map(weight.get, share)) for share in side_by_side.split(list(weight) * times, weight.get, jobs))
    return whole


def choose(tests):
    """The tests to run, how often each, and those left out."""
    picked, left = [], []
    for test in sorted(tests, key=lambda t: (not t.new, t.seconds, t.name)):
        (picked if takes(picked + [test], LEAST) <= ROOM else left).append(test)
    return picked, max(n for n in range(LEAST, TIMES + 1) if takes(picked, n) <= ROOM), left


def held(code, output):
    """Whether a run held. A page test on a computer without a browser ends with 0, and has looked at nothing."""
    return code == 0 and ": NOT RUN, there is no" not in output


def tell(test, runs):
    """Print how often a test held, and what its failed checks said, each once. Gives whether it held every time."""
    bad = [output for code, output in runs if not held(code, output)]
    print(f"{test.name} held {len(runs) - len(bad)} of {len(runs)} times")
    said = collections.Counter()
    for output in bad:
        # Without the detail behind it, which differs from run to run. One that broke off has its reason at its end.
        lines = [line.partition(" [")[0].rstrip() for line in side_by_side.failed_lines(output, most=len(output))]
        said.update(set(lines) or {"no check said FAILED; its last lines: " + " / ".join(output.split("\n")[-4:]).strip(" /")})
    for line, times in said.most_common():
        print(f"  {line} ({times} of {len(runs)} times)")
    return not bad


def main(argv):
    if len(argv) != 1:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    paths = altered()
    if paths is None:
        print("FAILED: what the change alters cannot be told, so no test was tried (scripts/second_go.py, base). Is main there: git fetch origin main?", file=sys.stderr)
        return 1
    if paths & {second_go.TESTS + name for name in FIRST_WALK}:
        print("the change alters the first walk, which is not tried here", file=sys.stderr)
    tests = fresh(paths)
    if not tests:
        print("no flow part or page test is new or changed", file=sys.stderr)
        return 0
    if argv == ["--list"]:
        print("\n".join(t.name for t in tests))
        return 0
    picked, times, left = choose(tests)
    if left:
        print(f"::notice title=New or changed tests that were not tried::{', '.join(t.name for t in left)}: "
              f"{LEAST} runs of each do not fit in {ROOM // 60} minutes beside the others", flush=True)
    print(f"{times} times each: {', '.join(t.name for t in picked)}", flush=True)
    runs = collections.defaultdict(list)
    for jobs in (FLOW, PAGE):
        command = {t.words.replace("WORKROOM", shlex.quote(argv[0])): t for t in sorted(picked, key=lambda t: -t.seconds) if t.jobs == jobs}
        for words, code, output in side_by_side.run_all([c for c in command for _ in range(times)], jobs):
            runs[command[words]].append((code, output))
    print("---- new and changed tests, several times")
    if all([tell(test, runs[test]) for test in picked]):
        return 0
    print("Unless it says NOT RUN, this is a fault of the test or of Workroom, not bad luck. Find what the test waits for too short or\n"
          "reads too early. Do not make the wait longer before the cause is known (docs/finding-bugs.md, 9).")
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
