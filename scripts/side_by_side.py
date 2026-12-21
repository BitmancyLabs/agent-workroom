#!/usr/bin/env python3
"""Run commands side by side, a few at a time, and print each one's output whole, under its own heading, when it ends.

Each command is one argument, split as a shell would split it (no shell runs it). The exit code is 0 when every command
ended with 0; otherwise the failed ones are listed at the end and the exit code is 1.

With --durations FILE (a JSON object of name: seconds, or of such objects under KEY when given as FILE:KEY), the
longest commands start first: a command's name is the file name of the first of its words that the table lists. With
--shard K/N as well, the commands are split in N shares of about the same time and only share K runs, so N machines
together run each command exactly once.

usage: side_by_side.py [--jobs N] [--durations FILE[:KEY]] [--shard K/N] COMMAND...
"""
import concurrent.futures, json, os, shlex, subprocess, sys, threading, time

# The time a name the table does not list counts as.
UNLISTED = 5


def read_durations(spec):
    """The name: seconds table that spec (FILE or FILE:KEY) names."""
    path, _, key = spec.partition(":")
    with open(path) as f:
        table = json.load(f)
    return table[key] if key else table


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


def command_weight(durations):
    """A function giving a command's seconds from the table: the first of its words whose file name is listed."""
    def weight(command):
        for word in shlex.split(command):
            name = os.path.basename(word)
            if name in durations:
                return durations[name]
        return UNLISTED
    return weight


def main(argv):
    jobs, durations, shard = 4, None, None
    while argv[:1] and argv[0] in ("--jobs", "--durations", "--shard"):
        flag, value, argv = argv[0], argv[1], argv[2:]
        if flag == "--jobs":
            jobs = max(1, int(value))
        elif flag == "--durations":
            durations = read_durations(value)
        else:
            shard = parse_shard(value)
    if not argv:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    if durations is not None:
        weight = command_weight(durations)
        if shard:
            argv = split(argv, weight, shard[1])[shard[0] - 1]
        argv = sorted(argv, key=lambda c: -weight(c))
    elif shard:
        print("side_by_side: --shard needs --durations", file=sys.stderr)
        return 2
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
