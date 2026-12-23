#!/usr/bin/env python3
"""The whole flow, driven through the real `workroom start` and real bubblewrap sandboxes, with a stand-in agent
(fake_claude.py) in place of the `claude` program. No model, no network, no sign-in.

It walks what a person does, through the HTTP API: add a project, make a task, start the agent, answer a permission
request and a question, send a follow-up, read the diff, merge; two tasks at once;
stop; kill the program and start it again; resume. After each part it reads what is on disk (the project folder, the
worktrees, the processes, the record) and not only what the API says.

usage: flow.py WORKROOM [--keep] [--jobs N] [--shard K/N] [--only PART|walk]   exit 0 = every check held; last line: count
       --jobs N runs the later parts N - 1 at a time beside the first walk, each in a process and a Workroom of its own.
       --shard K/N runs share K of N of the later parts (split by the time each says in its file), and the first walk
       only in share 1, so N machines together run every check once. A share without the walk runs N parts at a time.
       `workroom-fence` must lie beside WORKROOM.
"""
import importlib, os, pathlib, shutil, signal, subprocess, sys, tempfile, time, traceback

# Each part is a file of its own beside this one (flow_PART.py, the first walk in flow_walk.py); what they share,
# the check count with it, is in flowlib.py. The folder of this file is where they are found, also under `python3 -P`.
HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(1, str(HERE.parents[2] / "scripts"))
import flowlib
from flowparts import flow_parts
from side_by_side import parse_shard, split
from flowlib import at_most, check, failed, new_repo, processes_of, report, TookTooLong, Workroom, WORKROOM
from flow_walk import flow
from flow_adding import adding

# The parts after the first walk, found from their own files, and the files in which one cannot be found. Each part
# starts a Workroom of its own, so each can also run alone (`--only NAME`).
LATER, LOST = flow_parts(HERE)


def run(part, base, others):
    getattr(importlib.import_module(LATER[part][0]), part)(base, others)


def main():
    # `--only NAME` runs one part alone, for whoever is working on it: one of the later parts, or `walk`, the first
    # walk with the adding part that goes on from it.
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    if LOST and not only or only and only != "walk" and only not in LATER:
        for name, why in LOST.items():
            print(f"FAILED {name}: {why} (scripts/flowparts.py)")
        if only:
            print(f"FAILED no flow_*.py here has a part {only}")
        return 1
    # Not under the checkout, where a unix socket's path can get too long, and not under /tmp, which the sandbox replaces.
    base = pathlib.Path(tempfile.mkdtemp(prefix="workroom-flow-", dir="/var/tmp")).resolve()
    home, repo = base / "h", new_repo(base / "repo")
    h = Workroom(home)
    others = []
    try:
        if only and only != "walk":
            # A part that stands still says so itself, with the place it stood at, while the rest of the run goes on.
            try:
                with at_most(limit(only), f"the part {only}"):
                    run(only, base, others)
            except TookTooLong as late:
                traceback.print_exc(file=sys.stdout)
                check(False, f"{late}; the lines above say where it stood")
            return report(base)
        jobs = int(sys.argv[sys.argv.index("--jobs") + 1]) if "--jobs" in sys.argv else 1
        parts = [] if only else list(LATER)
        walk = True
        if "--shard" in sys.argv and not only:
            k, n = parse_shard(sys.argv[sys.argv.index("--shard") + 1])
            parts, walk = split(parts, seconds, n)[k - 1], k == 1
            print(f"flow: share {k} of {n}: {'the first walk and ' if walk else ''}{len(parts)} of {len(LATER)} later parts")
        slots = jobs - 1 if walk else jobs
        beside = in_parallel(parts, slots) if jobs > 1 else None
        if walk:
            h.start()
            flow(h, home, repo)
            adding(h, base, home, repo)
        if beside is not None:
            for part in beside:
                part.result()
        else:
            for part in parts:
                run(part, base, others)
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
    return LATER[part][1]


def limit(part):
    """How long a part may take before it is ended and says where it stood: many times what it takes in CI, since a
    machine that runs other work beside it is slower, and far below the time a whole run is given. FLOW_PART_LIMIT
    (seconds) sets another one, for a machine that is slower still."""
    return float(os.environ.get("FLOW_PART_LIMIT") or max(480, 8 * seconds(part)))


def in_parallel(parts, jobs):
    """Run `parts`, `jobs` at a time, each as its own `flow.py WORKROOM --only PART` beside the first walk, which goes on
    in this process. Each part's lines are printed whole when it ends, and its checks are counted here. Returns one
    future for each part."""
    import concurrent.futures, threading
    lock = threading.Lock()
    order = sorted(parts, key=lambda p: -seconds(p))
    extra = ["--keep"] if "--keep" in sys.argv else []

    def one(part):
        began = time.time()
        # The part ends itself at its limit and says where it stood. Should even that not happen, it is ended from
        # here a while later, and what it printed until then is shown.
        try:
            r = subprocess.run([sys.executable, __file__, WORKROOM, "--only", part, *extra], capture_output=True, text=True,
                               timeout=limit(part) + 120)
            out, err, code = r.stdout, r.stderr, r.returncode
        except subprocess.TimeoutExpired as late:
            text = lambda b: b.decode(errors="replace") if isinstance(b, bytes) else b or ""
            out, err, code = text(late.stdout), text(late.stderr), None
        lines = out.splitlines()
        with lock:
            print(f"---- {part} ({time.time() - began:.0f} s)\n" + out + err, end="", flush=True)
            flowlib.checks += sum(1 for line in lines if line.startswith(("ok     ", "FAILED ")))
            failed.extend(f"{part}: {line[7:]}" for line in lines if line.startswith("FAILED "))
            if code is None:
                print(f"FAILED {part} did not end, and was ended from outside", flush=True)
                failed.append(f"{part}: did not end, and was ended from outside")
            elif code != 0 and not any(line.startswith("FAILED ") for line in lines):
                failed.append(f"{part}: ended with exit code {code} before any check failed")

    pool = concurrent.futures.ThreadPoolExecutor(jobs)
    futures = [pool.submit(one, p) for p in order]
    pool.shutdown(wait=False)
    return futures


if __name__ == "__main__":
    sys.exit(main())
