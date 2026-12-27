"""Which unit tests of the crate `workroom` the quick check runs (scripts/quick_check.py), when all of them take minutes.

Nine in ten take next to nothing, and all of those run every time: a change can break a test of a file it is far from.
The rest are those of SECONDS, most of them of how work is finished (a test there that is quick all the same is named
with QUICK). Of these it takes the ones nearest to the change, until their time is used up: those that failed last time,
those the change writes or edits, those of the changed files, and then those of the files that use what a changed file
defines, the ones that use most of it first.

Uses are read from the text and not from the compiler: a name counts when only one file defines it.
"""
import collections, functools, re

SRC = "crates/workroom/src/"
# How long one test takes, in seconds, by the beginning of its name; the longest that fits counts, and QUICK where none
# does. Measured with 12 tests at a time and their files in memory (in_memory.py), which is how a quick check runs them. A
# module stands here when its tests take over a second and a half in the middle of them; a new one need not. A wrong number
# only makes the picking uneven: what is left out is always named.
QUICK = 0.3
SECONDS = {
    "engine::finish_combine::": 2, "engine::finish_command::": 2, "engine::finish_line::tests::": 3, "engine::finish_pull::": 4,
    "engine::publish::sent::": 6, "engine::pull_failed::": 4, "engine::pull_key::": 2, "engine::pull_rules::": 5, "engine::pull_text::": 2,
    "engine::ready::cargo_tests::": 5, "task_cli::client::": 2,
    # The few that take longest.
    "engine::finish_line::tests::a_stop_at_any_point_of_going_in_puts_the_work_in_once_and_runs_what_follows_once": 25,
    "engine::finish_line::tests::faults::a_half_done_change_stays_known_and_can_be_taken_back_whatever_became_of_its_task": 23,
    "engine::said_upkeep::tests::the_same_places_are_found_with_the_index_and_without_it": 21,
    "engine::finish_line::tests::a_stop_with_the_projects_folder_away_at_the_next_start_leaves_out_nothing_that_follows": 21,
    "engine::finish_line::tests::faults::work_that_is_in_is_never_said_not_to_be_when_the_write_after_it_fails": 20,
    "engine::finish_pull::tests::a_stop_at_any_step_opens_no_second_pull_request_and_finishes_once": 19,
    "engine::parts::tests::many_shells_share_what_is_followed": 17,
    "engine::parts::tests::a_pipe_past_what_is_followed_is_judged_by_its_programs": 16,
    "api::tests::what_comes_after_a_refusal_is_dropped_and_not_waited_for_long": 15,
    "api::tests::a_request_that_never_comes_is_late_not_broken": 13,
    "engine::parts::tests::a_loop_over_many_rows_is_judged_and_ends_in_good_time": 13,
    "api::tests::a_request_that_comes_too_slowly_is_let_go": 12,
    "api::tests::a_body_too_large_for_a_hook_that_comes_slowly_is_let_go": 11,
    "engine::memory_watch::tests::real_programs_are_paused_and_go_on_and_none_is_left_paused": 10,
    # Two in a slow module that set up nothing: they read the source of every file for a call that only a few places
    # may make, so a change far from their module can break them. Rated quick, they run every time.
    "engine::finish_line::tests::nothing_but_the_persons_requests_finishes_work_or_moves_the_line": QUICK,
    "engine::finish_line::tests::closing_a_task_has_no_call_that_brings_work_in": QUICK,
}
# All that are picked take this long together at most, one after another: divided by the tests that run at a time, their
# time by the clock. And none that takes longer than ONE is picked, but for those the change edits and those that failed
# last time.
WHOLE, ONE = 650, 18
# Those nearest to the change run before all the others, as many as take this long: on a computer with few processors the
# time is over before all have ended. More would leave processors with nothing to do while the last of them end.
FIRST = 200


def seconds(test):
    return SECONDS[max(fits, key=len)] if (fits := [begin for begin in SECONDS if test.startswith(begin)]) else QUICK


@functools.cache
def modules(root):
    """Each source file of the crate and the module it is, `` for main.rs. A `#[path = "x.rs"] mod y;` is followed."""
    src, found = root / SRC, {}
    for path in sorted(src.rglob("*.rs")):
        parts = path.relative_to(src).with_suffix("").parts
        found[path] = "::".join(parts[:-1] if parts[-1] == "mod" or parts == ("main",) else parts)
    # Twice, as a file named so may name another.
    for _ in range(2):
        for path, module in list(found.items()):
            for named, name in re.findall(r'^\s*#\[path = "([^"]+)"\]\s*(?:pub(?:\(\w+\))? )?mod (\w+);', path.read_text(errors="replace"), re.M):
                there = (path.parent / named).resolve()
                if there in found:
                    found[there] = f"{module}::{name}" if module else name
    return {path.relative_to(root).as_posix(): module for path, module in found.items()}


def file_of(test, files):
    """The file a test stands in, by the longest module its name begins with."""
    return max((f for f, m in files.items() if not m or test.startswith(m + "::")), key=lambda f: len(files[f]), default="")


def tests_of(path, stand, files):
    """The tests in a file and in the files of its own that hold only tests (`finish_line_tests.rs`). `stand`: the file
    each test stands in."""
    module = files.get(path)
    if module is None:
        return []
    begin = f"{module}::tests::" if module else "tests::"
    return [t for t, file in stand.items() if file == path or t.startswith(begin)]


@functools.cache
def words(root):
    """What each Rust file of the repository defines that no other one does, and all the words of each file of the crate."""
    defines, uses = {}, {}
    for path in sorted(root.glob("crates/*/src/**/*.rs")):
        name, text = path.relative_to(root).as_posix(), path.read_text(errors="replace")
        defines[name] = set(re.findall(r"\b(?:fn|struct|enum|const|static|trait|type) (\w{4,})", text.split("#[cfg(test)]\nmod ")[0]))
        if name.startswith(SRC):
            uses[name] = set(re.findall(r"\w{4,}", text))
    times = collections.Counter(n for names in defines.values() for n in names)
    return {f: {n for n in names if times[n] == 1} for f, names in defines.items()}, uses


def users_of(changed, root):
    """The files of the crate that use what the changed ones define, those that use most of it first."""
    defines, uses = words(root)
    names = set().union(*(defines.get(path, ()) for path in changed))
    count = {f: len(names & used) for f, used in uses.items() if f not in changed}
    return sorted((f for f, n in count.items() if n), key=lambda f: (-count[f], f))


def nearest(tests, changed, edited, failed, root):
    """Of `tests`, those that failed last time and those the change edits; and all that stand in a changed file or in one
    that uses what a changed one defines, the nearest first."""
    files = modules(root)
    # Looked up once: for each file that uses what changed, it took 25 of the 70 seconds the tests have.
    stand = {t: file_of(t, files) for t in tests}
    mine = [t for t, file in stand.items() if t.rsplit("::", 1)[-1] in edited.get(file, ())]
    first = dict.fromkeys([*(t for t in failed if t in stand), *mine])
    near = [tests_of(path, stand, files) for path in changed]
    near += [tests_of(path, stand, files) for path in users_of(changed, root)]
    return first, dict.fromkeys(t for some in near for t in sorted(some, key=seconds))


def in_two(run, changed, edited, failed, root, whole=FIRST):
    """The tests of `run` to begin with, and the others."""
    first, near = nearest(run, changed, edited, failed, root)
    begin, total = dict.fromkeys(first), sum(map(seconds, first))
    for test in near:
        if test not in begin and total + seconds(test) <= whole:
            begin[test] = None
            total += seconds(test)
    return list(begin), [t for t in run if t not in begin]


def pick(tests, changed, edited, failed, root, whole=WHOLE, one=ONE):
    """Of `tests`, all there are: those to run, and those left out. `edited`: the names, without their module, of the
    tests the change writes or edits, by file. `failed`: those that failed last time."""
    first, near = nearest(tests, changed, edited, failed, root)
    run = [*first, *(t for t in tests if seconds(t) == QUICK and t not in first)]
    taken, total = set(run), sum(map(seconds, run))
    for test in near:
        if test not in taken and seconds(test) <= one and total + seconds(test) <= whole:
            taken.add(test)
            total += seconds(test)
    return [t for t in tests if t in taken], [t for t in tests if t not in taken]


def by_module(tests):
    """`engine::finish_line 12, uid 5`: how many tests of each module."""
    count = collections.Counter(re.split(r"::tests::|::(?=\w+$)", t)[0] for t in tests)
    return ", ".join(f"{module} {n}" for module, n in count.most_common())
