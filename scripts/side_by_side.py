#!/usr/bin/env python3
"""Run commands side by side, a few at a time, and print each one's output whole, under its own heading, when it ends.

Each command is one argument, split as a shell would split it (no shell runs it). The exit code is 0 when every command
ended with 0; otherwise the failed ones are listed at the end and the exit code is 1.

The longest commands start first. How long a test takes, in seconds in CI, rounded, is said in the test's own file, in a
line `// seconds: N` (`# seconds: N` in Python); a wrong number makes the split uneven, never a test skipped. With
--shard K/N the commands are split in N shares of about the same time and only share K runs, so N machines together run
each command exactly once.

A page test (a command that names a .mjs file under crates/workroom/tests) has no network but the loopback and no certificate authorities, as in a task,
unless its own file says that it needs them (as_in_a_task.py).

With --second-go, where CI asks for it (second_go.py), a page test that failed runs once more at the end, alone; one that
holds then counts as held and is named on the run's page.

usage: side_by_side.py [--jobs N] [--shard K/N] [--second-go] COMMAND...
"""
import concurrent.futures, os, re, shlex, subprocess, sys, threading, time
import as_in_a_task

SECONDS = re.compile(r"^(?:#|//) seconds: (\d+)$", re.M)
# The time a test that does not say one counts as.
UNLISTED = 5


def parse_shard(text):
    """K/N as (K, N), with 1 <= K <= N."""
    k, _, n = text.partition("/")
    k, n = int(k), int(n)
    if not 1 <= k <= n:
        raise ValueError(f"--shard {text}: K must be from 1 to N")
    return k, n


def split(names, weight, n):
    """Split names in n lists of about the same total weight: the heaviest first, each to the list that has least so
    far (the first such list on a tie). The same names and weights always give the same lists; every name is in
    exactly one of them."""
    shares, totals = [[] for _ in range(n)], [0] * n
    for name in sorted(names, key=lambda x: (-weight(x), x)):
        i = totals.index(min(totals))
        shares[i].append(name)
        totals[i] += weight(name)
    return shares


def seconds_of(path):
    """The seconds a test's file says."""
    with open(path, errors="replace") as f:
        said = SECONDS.search(f.read())
    return int(said[1]) if said else UNLISTED


def command_weight(command):
    """A command's seconds: those of the first test file among its words. unittest's `discover -s FOLDER -p FILE` names
    its file by the folder it is in."""
    words = shlex.split(command)
    folder = words[words.index("-s") + 1] if "discover" in words and "-s" in words else ""
    return next((seconds_of(os.path.join(folder, w)) for w in words if w.endswith((".mjs", ".py"))), UNLISTED)


def place(command):
    """What goes before a command so that a page test runs as in a task."""
    page = next((w for w in shlex.split(command) if re.search(r"(^|/)crates/workroom/tests/[^/]+\.mjs$", w)), None)
    return as_in_a_task.before() if page and not as_in_a_task.needs_the_network(page) else []


PRINTING = threading.Lock()


def one(command):
    """Run a command and print its output whole. Gives the command, its exit code and its output."""
    began = time.time()
    r = subprocess.run(place(command) + shlex.split(command), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    with PRINTING:
        print(f"---- {command} ({time.time() - began:.0f} s, exit code {r.returncode})\n{r.stdout}", end="", flush=True)
    return command, r.returncode, r.stdout


def run_all(commands, jobs):
    """What `one` gives for each command, `jobs` at a time, begun in their order."""
    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        return list(pool.map(one, commands))


def main(argv):
    jobs, shard, again = 4, None, False
    while argv[:1] and argv[0] in ("--jobs", "--shard", "--second-go"):
        if argv[0] == "--second-go":
            again, argv = True, argv[1:]
            continue
        flag, value, argv = argv[0], argv[1], argv[2:]
        if flag == "--jobs":
            jobs = max(1, int(value))
        else:
            shard = parse_shard(value)
    if not argv:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    if shard:
        argv = split(argv, command_weight, shard[1])[shard[0] - 1]
    argv = sorted(argv, key=lambda c: -command_weight(c))
    failed = [(c, output) for c, code, output in run_all(argv, jobs) if code != 0]
    if again and failed:
        failed = second_go(failed, one)
    # Each command that failed, with the checks it said failed again below it: the end of a long run's output is
    # often all that is kept (a CI log's last lines, Workroom's check), and it should name what to fix.
    for c, output in failed:
        print(f"side_by_side: FAILED {c}" + (" (run it by hand with scripts/as_in_a_task.py before it, as here)" if place(c) else ""), file=sys.stderr)
        for line in failed_lines(output):
            print(f"  {line}", file=sys.stderr)
    return 1 if failed else 0


def second_go(failed, one):
    """`failed` without the page tests that hold when they run once more (second_go.py)."""
    import second_go
    page = lambda command: next(w for w in shlex.split(command) if w.endswith(".mjs"))
    name = lambda path: re.sub(r"^pages-(.*)\.mjs$", r"page:\1", os.path.basename(path))
    by_name = {name(page(c)): c for c, _ in failed}
    # All that failed. One that broke off before it could say so has its reason in its last lines.
    said = {name(page(c)): failed_lines(output, most=len(output)) or output.splitlines()[-10:] for c, output in failed}
    held = set()
    for test in second_go.may("page", by_name, lambda test: second_go.refused(test, page(by_name[test]), said[test])):
        if one(by_name[test])[1] == 0:
            held.add(by_name[test])
            second_go.tell(test, "; ".join(said[test]))
    return [(c, output) for c, output in failed if c not in held]


def failed_lines(output, most=20, width=300):
    """The lines of a command's output that say a check failed (`FAILED ...`), at most `most`, each cut to `width`."""
    found = [line.strip()[:width] for line in output.splitlines() if line.lstrip().startswith("FAILED ")]
    return found[:most] + ([f"... and {len(found) - most} more"] if len(found) > most else [])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
