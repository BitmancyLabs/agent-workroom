#!/usr/bin/env python3
"""The whole flow, driven through the real `workroom start` and real bubblewrap sandboxes, with a stand-in agent
(fake_claude.py) in place of the `claude` program. No model, no network, no sign-in.

It walks what a person does, through the HTTP API: add a project, make a task, start the agent, answer a permission
request and a question, send a follow-up, read the diff, merge; two tasks at once;
stop; kill the program and start it again; resume. After each part it reads what is on disk (the project folder, the
worktrees, the processes, the record) and not only what the API says.

usage: flow.py WORKROOM [--keep] [--jobs N] [--shard K/N] [--only PART|walk]   exit 0 = every check held; last line: count
       --jobs N runs N parts at a time, the first walk among them, each in a process and a Workroom of its own. Each of them,
       and one named with --only, has no network and no certificate authorities, as in a task (scripts/as_in_a_task.py). A
       part that has something to look at with a network too runs a second time with it: --only 'PART with a network'.
       --shard K/N runs share K of N of the later parts (split by the time each says in its file), and the first walk
       only in share 1, so N machines together run every check once.
       `workroom-fence` must lie beside WORKROOM.
"""
import importlib, os, pathlib, shutil, signal, subprocess, sys, tempfile, threading, time, traceback

# Each part is a file of its own beside this one (flow_PART.py, the first walk in flow_walk.py); what they share,
# the check count with it, is in flowlib.py. The folder of this file is where they are found, also under `python3 -P`.
HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(1, str(HERE.parents[2] / "scripts"))
import as_in_a_task, flowlib, second_go
from flowparts import flow_parts
from side_by_side import parse_shard, split
from flowlib import at_most, check, failed, new_repo, part_limit, persons_kept, processes_of, report, TookTooLong, Workroom, WORKROOM
from flow_walk import flow
from flow_adding import adding

# How long the first walk takes in CI, for its time limit (flowlib.part_limit), and how long after a part's own limit
# the runner beside it ends that part from outside.
WALK_SECONDS, AFTER = 75, 120

# The parts after the first walk, found from their own files, and the files in which one cannot be found. Each part
# starts a Workroom of its own, so each can also run alone (`--only NAME`).
LATER, LOST = flow_parts(HERE)


WITH = " with a network"


def file_of(part):
    name = part.removesuffix(WITH)
    return HERE / f"{LATER[name][0] if name in LATER else 'flow_walk'}.py"


def run(part, base, others):
    """Run one of the later parts in this process, for at most its limit. One that stands still says so itself,
    with the place it stood at, and the run goes on."""
    limited(f"the part {part}", limit(part), lambda: getattr(importlib.import_module(LATER[part][0]), part)(base, others))


def limited(what, seconds, work):
    try:
        with at_most(seconds, what):
            work()
    except TookTooLong as late:
        traceback.print_exc(file=sys.stdout)
        check(False, f"{late}; the lines above say where it stood")


def main():
    # `--only NAME` runs one part alone, for whoever is working on it: one of the later parts, or `walk`, the first
    # walk with the adding part that goes on from it.
    asked = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    only = asked.removesuffix(WITH) if asked else None
    if LOST and not only or only and only != "walk" and only not in LATER:
        for name, why in LOST.items():
            print(f"FAILED {name}: {why} (scripts/flowparts.py)")
        if only:
            print(f"FAILED no flow_*.py here has a part {only}")
        return 1
    # Its second run is for what it looks at with a network. Without one that would be looked at in neither, and nobody told.
    if asked and asked.endswith(WITH) and not flowlib.own_address():
        print(f"FAILED {asked}: this machine has no address but its own loopback")
        return 1
    # Once: what it is then run as finds that it is so already.
    if only and not asked.endswith(WITH) and not as_in_a_task.needs_the_network(file_of(only), only) and (words := as_in_a_task.before()):
        sys.stdout.flush()
        os.execvp(words[0], [*words, sys.executable, *sys.argv])
    # Not under the checkout, where a unix socket's path can get too long, and not under /tmp, which the sandbox replaces.
    # `FLOW_FOLDER` is for the tests of this file alone, which start no sandbox and may run where /var/tmp is read-only.
    base = pathlib.Path(tempfile.mkdtemp(prefix="workroom-flow-", dir=os.environ.get("FLOW_FOLDER") or "/var/tmp")).resolve()
    home, repo = base / "h", new_repo(base / "repo")
    h = Workroom(home)
    others = []
    try:
        jobs = int(sys.argv[sys.argv.index("--jobs") + 1]) if "--jobs" in sys.argv else 1
        # `--only PART` is that part and no walk; what it leaves behind is cleared away and counted below like any other.
        parts = [] if only == "walk" else [only] if only else list(LATER)
        walk = only in (None, "walk")
        jobs = 1 if only else jobs
        if "--shard" in sys.argv and not only:
            k, n = parse_shard(sys.argv[sys.argv.index("--shard") + 1])
            parts, walk = split(parts, seconds, n)[k - 1], k == 1
            print(f"flow: share {k} of {n}: {'the first walk and ' if walk else ''}{len(parts)} of {len(LATER)} later parts")
        if jobs > 1:
            both = [part + WITH for part in parts if as_in_a_task.looks_at_the_network_too(file_of(part), part)]
            if both and not flowlib.own_address() and not os.environ.get("CI"):
                print(f"NOT RUN: {', '.join(both)}: this machine has no address but its own loopback, as in a task")
                both = []
            for part in in_parallel(["walk"] * walk + parts + both, jobs):
                part.result()
            again()
            parts, walk = [], False
        if walk:
            def first_walk():
                h.start()
                flow(h, home, repo)
                adding(h, base, home, repo)
            limited("the first walk", part_limit(WALK_SECONDS), first_walk)
        for part in parts:
            run(part, base, others)
        persons_kept(base)
    finally:
        for one in [h] + others:
            if one.proc and one.proc.poll() is None:
                # One that does not end is said and ended the hard way, so that the others and the folder are still
                # cleared away.
                try:
                    one.kill(signal.SIGTERM)
                except subprocess.TimeoutExpired:
                    one.proc.kill()
                    check(False, f"the Workroom of {pathlib.Path(one.home).name} did not end within 10 seconds of being told to stop")
            elif one.proc:
                one.not_refused()
        left = processes_of(base)
        for pid, _ in left:
            try: os.kill(pid, signal.SIGKILL)
            except OSError: pass
        if "--keep" in sys.argv:
            print(f"kept: {base}")
        else:
            shutil.rmtree(base, ignore_errors=True)
    return report(base)


def seconds(part):
    """How long a part took in CI, so the slowest start first and the shares of --shard take about the same time."""
    name = part.removesuffix(WITH)
    return LATER[name][1] if name in LATER else WALK_SECONDS


def limit(part):
    """How long a part may take before it is ended and says where it stood (flowlib.part_limit)."""
    return part_limit(seconds(part))


def in_parallel(parts, jobs):
    """Run `parts`, `jobs` at a time, each as its own `flow.py WORKROOM --only PART`. Each part's lines are
    printed whole when it ends, and its checks are counted here. Returns one future for each part."""
    import concurrent.futures
    order = sorted(parts, key=lambda p: -seconds(p))

    def one(part):
        checks, said = ENDED[part] = alone(part)
        with PRINTING:
            flowlib.checks += checks
            failed.extend(f"{part}: {why}" for why in said)

    pool = concurrent.futures.ThreadPoolExecutor(jobs)
    futures = [pool.submit(one, p) for p in order]
    pool.shutdown(wait=False)
    return futures


# What each part that ran in a process of its own came to: how many checks, and what those that failed said. And whose turn it is
# to print and to count.
ENDED, PRINTING = {}, threading.Lock()
BROKE_OFF = "ended with exit code"


def alone(part):
    """Run one part as its own `flow.py WORKROOM --only PART` and print its lines whole. Returns how many checks it made
    and what each that failed said."""
    extra = ["--keep"] if "--keep" in sys.argv else []
    began = time.time()
    # The part ends itself at its limit and says where it stood. Should even that not happen, it is ended from
    # here a while later, and what it printed until then is shown.
    try:
        r = subprocess.run([sys.executable, __file__, WORKROOM, "--only", part, *extra], capture_output=True, text=True,
                           timeout=limit(part) + AFTER)
        out, err, code = r.stdout, r.stderr, r.returncode
    except subprocess.TimeoutExpired as late:
        text = lambda b: b.decode(errors="replace") if isinstance(b, bytes) else b or ""
        out, err, code = text(late.stdout), text(late.stderr), None
    lines = out.splitlines()
    checks = sum(1 for line in lines if line.startswith(("ok     ", "FAILED ")))
    said = [line[7:] for line in lines if line.startswith("FAILED ")]
    with PRINTING:
        print(f"---- {part} ({time.time() - began:.0f} s)\n" + out + err, end="", flush=True)
        # What the runner itself finds wrong with a part is a check of its own, so that the count stays right.
        if code is None:
            print(f"FAILED {part}: its output had not ended {AFTER} seconds after its limit (the part, or something it left"
                  " running, was still there), and it was ended from outside", flush=True)
            return checks + 1, said + [f"its output had not ended {AFTER} seconds after its limit"]
        if code != 0 and not said:
            # The end of the traceback says what it waited for, or could not have.
            last = " / ".join(line.strip() for line in (err or out).splitlines()[-3:])
            return checks + 1, [f"{BROKE_OFF} {code} before any check failed: {last}"]
    return checks, said


def again():
    """Where CI asks for it (second_go.py): the parts that failed run once more, one after another with nothing beside
    them. One that holds this time counts as held, and is named on the run's page. The first walk gets none."""
    bad = {f"flow:{part}": part for part, (_, said) in ENDED.items() if said}
    for test in second_go.may("flow", bad, lambda test: second_go.refused(test.removesuffix(WITH), f"crates/workroom/tests/{file_of(bad[test]).name}", ENDED[bad[test]][1])):
        part = bad[test]
        checks, first = ENDED[part]
        checks_now, now = alone(part)
        # It must have made its checks this time. One that broke off before counts that as a check of its own.
        if now or checks_now < max(1, checks - first[-1].startswith(BROKE_OFF)):
            continue
        flowlib.checks += checks_now - checks
        failed[:] = [line for line in failed if line not in [f"{part}: {why}" for why in first]]
        second_go.tell(test, first[0])


if __name__ == "__main__":
    sys.exit(main())
