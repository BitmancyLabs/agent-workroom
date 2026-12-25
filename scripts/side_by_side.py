#!/usr/bin/env python3
"""Run commands side by side, a few at a time, and print each one's output whole, under its own heading, when it ends.

Each command is one argument, split as a shell would split it (no shell runs it). The exit code is 0 when every command
ended with 0; otherwise the failed ones are listed at the end and the exit code is 1.

The longest commands start first. How long a test takes, in seconds in CI, rounded, is said in the test's own file, in a
line `// seconds: N` (`# seconds: N` in Python); a wrong number makes the split uneven, never a test skipped. With
--shard K/N the commands are split in N shares of about the same time and only share K runs, so N machines together run
each command exactly once.

usage: side_by_side.py [--jobs N] [--shard K/N] COMMAND...
"""
import concurrent.futures, os, re, shlex, subprocess, sys, threading, time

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


def main(argv):
    jobs, shard = 4, None
    while argv[:1] and argv[0] in ("--jobs", "--shard"):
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
    lock = threading.Lock()

    def one(command):
        began = time.time()
        r = subprocess.run(shlex.split(command), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        with lock:
            print(f"---- {command} ({time.time() - began:.0f} s, exit code {r.returncode})\n{r.stdout}", end="", flush=True)
        return command, r.returncode, failed_lines(r.stdout)

    with concurrent.futures.ThreadPoolExecutor(jobs) as pool:
        ended = list(pool.map(one, argv))
    failed = [(c, lines) for c, code, lines in ended if code != 0]
    # Each command that failed, with the checks it said failed again below it: the end of a long run's output is
    # often all that is kept (a CI log's last lines, Workroom's check), and it should name what to fix.
    for c, lines in failed:
        print(f"side_by_side: FAILED {c}", file=sys.stderr)
        for line in lines:
            print(f"  {line}", file=sys.stderr)
    return 1 if failed else 0


def failed_lines(output, most=20, width=300):
    """The lines of a command's output that say a check failed (`FAILED ...`), at most `most`, each cut to `width`."""
    found = [line.strip()[:width] for line in output.splitlines() if line.lstrip().startswith("FAILED ")]
    return found[:most] + ([f"... and {len(found) - most} more"] if len(found) > most else [])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
