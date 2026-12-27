"""Which unit tests of the crate `workroom` the quick check runs (scripts/quick_check.py), when all of them take minutes.

Most of them take next to nothing, and all of those run every time. The rest stand in the few modules of SECONDS, where
each test sets up a Workroom of its own (a test there that sets up nothing is named with QUICK, and runs every time too). Of these it takes the ones nearest to the change, until their time is used up:
those that failed last time, those the change writes or edits, those of the changed files, and then those of the files
that use what a changed file defines, the ones that use most of it first.

Uses are read from the text and not from the compiler: a name counts when only one file defines it.
"""
import collections, functools, re

SRC = "crates/workroom/src/"
# How long one test takes, in seconds, by the beginning of its name; the longest that fits counts, and QUICK where none
# does. Measured with 12 tests at a time beside other tasks' work, which is how a quick check runs. A wrong number only
# makes the picking uneven: what is left out is always named.
QUICK = 0.1
SECONDS = {
    "api::tests::": 2, "db::folders::": 4, "db::tests::": 10, "db::tries::": 7, "database::tests::": 14, "database::said_index_tests::": 13,
    "engine::tests::": 3, "engine::account_users::": 6, "engine::acting::": 9, "engine::actions::between::": 4,
    "engine::actions::command_wait::": 6, "engine::aside_tests::": 5, "engine::chats::": 8, "engine::composer::tests::": 3,
    "engine::composer::queue::": 5, "engine::disk_room::": 6, "engine::find_said::": 7, "engine::finish_combine::": 14,
    "engine::finish_command::": 11, "engine::finish_line::tests::": 15, "engine::memory_watch::": 2, "engine::model_server::tests::": 1,
    "engine::parts::tests::": 5, "engine::reach::": 9, "engine::ready::tests::": 2, "engine::ready::cargo_tests::": 5, "engine::said_upkeep::": 12,
    "engine::saved::": 10, "engine::services::table::": 3, "engine::space::": 2, "engine::standing::": 5,
    "engine::starts_after::": 1, "engine::stopping::": 5, "engine::together::": 8, "engine::tries::": 8, "engine::turn::tests::": 3,
    "engine::turn_line::": 5, "engine::waits::": 10, "engine::who_runs::": 5, "engine::whose_move::": 9, "page_reads::": 3,
    "project_folder::": 2, "recorder::": 2, "rows::": 3, "said_index::tests::": 6, "task_cli::client::": 3, "track::tests::": 5, "uid::": 4,
    "web::page::": 1,
    # The few that take longest.
    "database::said_index_tests::a_database_put_aside_with_broken_pages_of_the_index_goes_back": 180,
    "engine::said_upkeep::tests::the_same_places_are_found_with_the_index_and_without_it": 145,
    "engine::finish_line::tests::a_stop_at_any_point_of_going_in_puts_the_work_in_once_and_runs_what_follows_once": 81,
    "engine::finish_line::tests::faults::a_half_done_change_stays_known_and_can_be_taken_back_whatever_became_of_its_task": 80,
    "engine::finish_line::tests::a_stop_with_the_projects_folder_away_at_the_next_start_leaves_out_nothing_that_follows": 73,
    "said_index::tests::whatever_is_damaged_events_are_written_and_it_is_built_again": 64,
    "engine::finish_line::tests::faults::work_that_is_in_is_never_said_not_to_be_when_the_write_after_it_fails": 57,
    "engine::finish_line::tests::faults::a_finish_brought_to_its_end_again_while_its_entry_waits_has_one_entry": 57,
    "said_index::tests::the_parts_that_writes_add_are_merged_by_the_upkeep": 56,
    # Two in a slow module that set up nothing: they read the source of every file for a call that only a few places
    # may make, so a change far from their module can break them. Rated quick, they run every time.
    "engine::finish_line::tests::nothing_but_the_persons_requests_finishes_work_or_moves_the_line": QUICK,
    "engine::finish_line::tests::closing_a_task_has_no_call_that_brings_work_in": QUICK,
}
# All that are picked take this long together at most, one after another: divided by the tests that run at a time, their
# time by the clock. And none that takes longer than ONE is picked, but for those the change edits and those that failed
# last time.
WHOLE, ONE = 240, 40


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


def tests_of(path, tests, files):
    """The tests in a file and in the files of its own that hold only tests (`finish_line_tests.rs`)."""
    module = files.get(path)
    if module is None:
        return []
    begin = f"{module}::tests::" if module else "tests::"
    return [t for t in tests if t.startswith(begin) or file_of(t, files) == path]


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


def pick(tests, changed, edited, failed, root, whole=WHOLE, one=ONE):
    """Of `tests`, all there are: those to run, and those left out. `edited`: the names, without their module, of the
    tests the change writes or edits, by file. `failed`: those that failed last time."""
    files = modules(root)
    mine = [t for t in tests if t.rsplit("::", 1)[-1] in edited.get(file_of(t, files), ())]
    first = dict.fromkeys([*(t for t in failed if t in set(tests)), *mine])
    near = [tests_of(path, tests, files) for path in changed]
    near += [tests_of(path, tests, files) for path in users_of(changed, root)]
    run = [*first, *(t for t in tests if seconds(t) == QUICK and t not in first)]
    taken, total = set(run), sum(map(seconds, run))
    for test in dict.fromkeys(t for some in near for t in sorted(some, key=seconds)):
        if test not in taken and seconds(test) <= one and total + seconds(test) <= whole:
            taken.add(test)
            total += seconds(test)
    return [t for t in tests if t in taken], [t for t in tests if t not in taken]


def by_module(tests):
    """`engine::finish_line 12, uid 5`: how many tests of each module."""
    count = collections.Counter(re.split(r"::tests::|::(?=\w+$)", t)[0] for t in tests)
    return ", ".join(f"{module} {n}" for module, n in count.most_common())
