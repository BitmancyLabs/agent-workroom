#!/usr/bin/env python3
"""This repository's quick check: the tests that fit the files a task changed, and no others. It is not the check (`make
ci` and what CI runs): it finds what is easy to find, early, and says what it left out.

It builds once, picks the tests by scripts/quick_check_rules.py, those nearest to the change first and as many as fit in
its time, and runs them side by side. What fails is printed as it happens and, once nothing else of it runs any more, run
again by itself: only what fails twice is a failure, printed with the command that runs that one test alone. What passed
by itself is named, as a test to mend. Every test it picked ends as fine, failed or not run, and each that did not run is
named with why: the time was used up, or this place lacks what the test needs (neither is a fault of the work), or
something went wrong, and then the end is not 0.

Workroom runs it for an agent (docs/quick-check.md) and gives it, in these variables:
  WORKROOM_CHANGED_FILES, WORKROOM_REMOVED_FILES   files that list names, each ended by a zero byte
  WORKROOM_BASE_COMMIT                             the commit the task started from
  WORKROOM_KEPT_DIR                                a folder kept between the task's quick checks
What is kept saves time and decides nothing: the tests of a change can write there too, so it is no proof of anything.
The agent cannot open that folder, so no file in it is named to it. By hand the script asks git what changed since
`main`, keeps what is its own in target/quick-check, and names the files there.

It builds in target/, with the settings every other cargo command here has, so that nothing is built twice. Workroom keeps
that folder between a task's runs as it does every folder at the top of the work that git ignores. `--build` fills it and
does no more: set as the project's command to build ahead (docs/ready-build.md), it has a new task's first quick check
build only what the task changed.

usage: quick_check.py [--pick | --build]     --pick says what it would run, and runs nothing
exit 0 = nothing failed twice in what it ran, 1 = something failed or does not build, 2 = nothing ran, or something broke off;
when nothing ran only because this place lacks what the tests need, that is no fault of the work: 0, and it says so
"""
import collections, contextlib, fnmatch, functools, hashlib, json, os, pathlib, re, shlex, shutil, signal, subprocess, sys, threading, time

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from flowparts import flow_parts
from quick_check_rules import LACKS, NEEDS, NEVER, NEVER_FOR_LACK, NO_SYSTEMD, RULES, WIDE
import in_memory
import quick_check_units as units
from side_by_side import SECONDS, UNLISTED, seconds_of

TESTS = "crates/workroom/tests/"
WEB = "crates/workroom/web/"
APP = "crates/workroom/web-app/"
JOBS = 8
# It picks tests until together they take WHOLE seconds side by side (as their files say it, in CI; beside other tasks'
# work it is about twice that). One that takes longer than LONG is only picked when the change touches it.
LONG = 20
WHOLE = 30
# One that takes no longer than this is never left out for its time.
SHORT = 3
# How long the tests go on after the programs are built, in seconds. What still runs then is stopped and named; only what
# failed last time, the test files the change itself touches and the unit tests of `workroom` go on, for LAST at most.
# Those take 53 to 66 seconds on a computer of 12 processors with little else to do: beside an update that is being built
# or another task's check they would be cut half way. The unit tests of any other package stop at LIMIT whoever wrote
# them, unless some of that package failed last time.
LIMIT = 70
LAST = 240
# How long all second runs together take at most, in seconds. What has no second run by then stays a failure.
AGAIN = 45
# How much of what failed is printed, in characters: of all together, and of one test. An agent gets the last 12000 of
# all that is printed here.
DETAILS, DETAIL = 6000, 2000
# Folders and file names too general to tie a file to a test by name.
GENERAL = {"src", "engine", "api", "lib", "mod", "main", "tests", "pages", "views", "task", "shell", "app", "ui", "chat", "index", "components"}
TEXT = dict(text=True, errors="replace")


@functools.cache
def key(name):
    return re.sub("[^a-z0-9]", "", name.lower())


# What there is to run.

@functools.cache
def test_files(root):
    """Each test that has a file of its own, by the name quick_check_rules.py uses, and that file."""
    found = {f"flow:{part}": root / TESTS / f"{file}.py" for part, (file, _) in flow_parts(root / TESTS)[0].items()}
    found.update({f"page:{p.stem[6:]}": p for p in sorted((root / TESTS).glob("pages-*.mjs"))})
    found.update({f"checks:{p.stem[5:]}": p for p in sorted((root / "tests/checks").glob("test_*.py"))})
    return found


@functools.cache
def said_in_tests(root):
    """The lines `# fits: FILE...` (`// fits:` in a page test) of the tests' own files, as RULES has them."""
    return [(pattern, test) for test, path in test_files(root).items()
            for line in re.findall(r"^(?:#|//) fits: (.+)$", path.read_text(errors="replace"), re.M) for pattern in line.split()]


def crates(root):
    """Each crate and the crates of this repository that use it, directly or not."""
    uses = {}
    for toml in sorted(root.glob("crates/*/Cargo.toml")):
        uses[toml.parent.name] = set(re.findall(r'path = "\.\./([\w-]+)"', toml.read_text()))
    found = {}
    for name in uses:
        users, more = {name}, True
        while more:
            more = {c for c, of in uses.items() if of & users} - users
            users |= more
        found[name] = users
    return found


def all_tests(root):
    """Every test the quick check could pick, by the names quick_check_rules.py uses."""
    never = {f"page:{pathlib.PurePosixPath(p).stem[6:]}" for p in NEVER if p.startswith(TESTS + "pages-")}
    files = [t for t in test_files(root) if t not in never]
    return [f"unit:{c}" for c in crates(root)] + ["flow:walk", *files, "web-lib.mjs", "pi-tools.mjs", "types", "install"]


def same_name(path, tests):
    """The tests that carry a file's name, or its folder's: engine/goals.rs and flow:goals, page:goals."""
    p = pathlib.PurePosixPath(path)
    if not (path.startswith("crates/") and "/src/" in path or path.startswith("scripts/")):
        return []
    names = {key(n) for n in (p.name.split(".")[0], p.parent.name) if n.lower() not in GENERAL}
    return [t for t in tests if ":" in t and not t.startswith("unit:") and key(t.split(":")[1]) in names]


def own_test(path, tests, root):
    """The test a file is, when it is one."""
    p = pathlib.PurePosixPath(path)
    if path.startswith(TESTS) and p.name.startswith("flow_") and p.suffix == ".py":
        # A file may hold more than one part (flow_workflows.py), so what it defines is looked at as well.
        text = (root / path).read_text(errors="replace") if (root / path).is_file() else ""
        names = {p.stem[5:], *re.findall(r"^def (\w+)\(", text, re.M)}
        return [f"flow:{n}" for n in sorted(names) if f"flow:{n}" in tests]
    if path.startswith(TESTS) and p.name.startswith("pages-"):
        return [t for t in [f"page:{p.stem[6:]}"] if t in tests]
    if path.startswith("tests/checks/test_"):
        return [t for t in [f"checks:{p.stem[5:]}"] if t in tests]
    return [p.name] if path.startswith(TESTS) and p.name in ("web-lib.mjs", "pi-tools.mjs") else []


def is_test(path):
    name = pathlib.PurePosixPath(path).name
    return (path.startswith(TESTS) and (name.startswith(("flow_", "pages-")) or name in ("web-lib.mjs", "pi-tools.mjs", "page.mjs", "phone.mjs"))
            or path.startswith(("tests/checks/test_", "tests/install/test_")) or path.startswith("crates/") and path.endswith(".rs") and "/tests" in path
            or path in NEVER and "/tests/" in f"/{path}")


@functools.cache
def fits(pattern):
    """What says whether a path fits a pattern: fnmatch itself keeps only the last few hundred, and there are more."""
    return re.compile(fnmatch.translate(pattern)).match


def ruled(path, root):
    """The tests the table and the tests' own files name for a file, and whether they know the file: a line for every
    file of a kind does not."""
    of = lambda table: [names.split() for pattern, names in table if fits(pattern)(path)]
    known = of(RULES + said_in_tests(root))
    return [n for names in known + of(WIDE) for n in names if n != "none"], bool(known)


@functools.cache
def sources_of(root):
    """The source files that are here, which a test may share its name with."""
    found = []
    for top in ("crates", "scripts"):
        for at, folders, names in os.walk(root / top):
            folders[:] = [f for f in folders if f != "node_modules"]
            found += [(pathlib.Path(at) / n).relative_to(root).as_posix() for n in names if n.endswith((".rs", ".ts", ".tsx", ".py"))]
    return found


class Picked:
    def __init__(self):
        self.why = collections.OrderedDict()   # a test: the files it was picked for
        self.near = {}                         # a test: how near it is to the change, 0 the nearest
        self.must = set()                      # tests that are not left out for their time
        self.own = set()                       # test files the change itself writes
        self.unknown = []                      # changed files nothing is known about
        self.orphans = []                      # tests that no rule and no name leads to
        self.lost = {}                         # flow_*.py files whose parts cannot be told: why
        self.touched = []                      # test files the change touches or takes away
        self.not_here = {}                     # test files the change touches that never run here: why


def pick(changed, removed, root=ROOT, failed=()):
    """The tests that fit the changed files. Nothing is left out here."""
    tests, users, got = all_tests(root), crates(root), Picked()

    def add(test, why, near=0):
        got.why.setdefault(test, []).append(why)
        got.near[test] = min(near, got.near.get(test, near))

    for path in [*changed, *removed]:
        if is_test(path):
            got.touched.append(path)
            if path in NEVER and path in changed:
                got.not_here[path] = NEVER[path]
        own = own_test(path, tests, root)
        of_table, known = ruled(path, root)
        named = same_name(path, tests)
        # A line for this one file is nearer than one for a whole folder, and that nearer than one for a kind of file.
        exact = {t for pattern, names in RULES + said_in_tests(root) if pattern == path for t in names.split()}.union(named)
        wide = {t for pattern, names in WIDE if fits(pattern)(path) for t in names.split()}
        found = own + named + of_table
        # The files of this crate and its users: a change there can break any of their unit tests.
        crate = path.split("/")[1] if path.startswith("crates/") and path.endswith(".rs") else None
        if crate in users:
            found += [f"unit:{c}" for c in sorted(users[crate])]
        if not known and not own and not named and path not in NEVER:
            got.unknown.append(path)
            got.must.add("flow:walk")
            found += [f"unit:{c}" for c in users] + ["flow:walk"]
        for test in found:
            if test in tests and path not in got.why.get(test, []):
                add(test, path, 0 if test in own else 1 if test in exact else 3 if test in wide or test not in of_table else 2)
        got.own.update(own)
    # A test file nothing leads to is run until it says what it fits: left out, nobody would ever hear of it here.
    led = {t for _, names in RULES + WIDE + said_in_tests(root) for t in names.split()} | {f"unit:{c}" for c in users}
    led.update(t for s in sources_of(root) for t in same_name(s, tests))
    got.orphans = [t for t in tests if t not in led]
    for test in got.orphans:
        add(test, "no rule names it")
    got.lost = flow_parts(root / TESTS)[1]
    for test in failed:
        if test in tests:
            add(test, "it failed last time")
    got.must.update([*got.orphans, *(t for t in failed if t in tests)])
    return got


def shorten(got, seconds, long=LONG, whole=WHOLE, jobs=JOBS):
    """The tests to run of those picked, as many as fit in the time, and those left out for it, longest first."""
    # The unit tests are the first thing to know after a change to Rust, and the page's types after one to the page.
    must = [t for t in got.why if t in got.must or t.startswith("unit:") or t in ("types", "install") or seconds(t) <= SHORT]
    # For each changed file its nearest test, the quickest of those; then by nearness.
    order, short = lambda t: (got.near[t], seconds(t), t), lambda t: t in got.own or seconds(t) <= long
    of_file = {}
    for test in sorted(got.why, key=order):
        if test.startswith(("flow:", "page:")) and short(test):
            for path in got.why[test]:
                of_file.setdefault(path, test)
    run = dict.fromkeys(must)
    # The unit tests have a time of their own (quick_check_units.py).
    total = sum(seconds(t) for t in must if not t.startswith("unit:"))
    for test in dict.fromkeys([*sorted(got.own & set(got.why), key=order), *sorted(set(of_file.values()), key=order), *sorted(got.why, key=order)]):
        if test not in run and short(test) and total + seconds(test) <= whole * jobs:
            run[test] = None
            total += seconds(test)
    return [t for t in got.why if t in run], sorted((t for t in got.why if t not in run), key=lambda t: (-seconds(t), t))


def in_order(tests, seconds, failed, unfinished):
    """Those that failed last time first, then those it was stopped before. Of the rest the quickest and the longest by
    turns: the quick ones say soon what is wrong, and the long ones have to begin early to end in time."""
    first = sorted((t for t in tests if t in failed or t in unfinished), key=lambda t: (t not in failed, seconds(t), t))
    rest, mixed = collections.deque(sorted((t for t in tests if t not in first), key=lambda t: (seconds(t), t))), []
    while rest:
        mixed.append(rest.pop() if len(mixed) % 2 else rest.popleft())
    return first + mixed


# What it keeps from run to run.

class Kept:
    """A folder kept between runs, with small files of JSON in it. What the last runs found: which tests failed, which it
    was stopped before, and how long each took on this machine."""

    def __init__(self, folder, only_read=False, by_hand=False):
        self.dir = pathlib.Path(folder)
        self.by_hand, self.room = by_hand, DETAILS
        self.said = self.dir / "output"
        if not only_read:
            shutil.rmtree(self.said, ignore_errors=True)
            self.said.mkdir(parents=True)
        self.state = self.read("state.json", {})
        for name, empty in (("failed", {}), ("unfinished", []), ("seconds", {})):
            self.state.setdefault(name, empty)
        self.known = {f"flow:{part}": seconds for part, (_, seconds) in flow_parts(ROOT / TESTS)[0].items()}
        self.known.update({test: seconds_of(path) for test, path in test_files(ROOT).items() if test.startswith("page:")})
        # Those of tests/checks take a second or two, but for the few that say otherwise.
        self.known.update({test: int(said[1]) if (said := SECONDS.search(path.read_text(errors="replace"))) else 2
                           for test, path in test_files(ROOT).items() if test.startswith("checks:")})

    def read(self, name, otherwise):
        try:
            return json.loads((self.dir / name).read_text())
        except (OSError, ValueError):
            return otherwise

    def write(self, name, value):
        new = self.dir / f"{name}.new"
        new.write_text(json.dumps(value))
        new.replace(self.dir / name)

    def seconds(self, test):
        """The least that is known: what its file says, or what it took here. A busy machine takes many times as long, and
        a test must not be left out for that the next time."""
        return min((times[test] for times in (self.state["seconds"], self.known) if test in times), default=UNLISTED)

    def whole(self, out):
        """Where the whole output is, for who can open it: an agent's sandbox does not show this folder."""
        return f"\n    whole output: {out}" if self.by_hand else ""

    def details(self, lines, from_end=False):
        """As many of `lines` as there is room for, whole ones, from the first on or up to the last."""
        got, left = [], min(self.room, DETAIL)
        for line in reversed(lines) if from_end else lines:
            line = f"    {line.rstrip()[:600]}"
            if len(line) + 1 > left:
                break
            got.append(line)
            left -= len(line) + 1
            self.room -= len(line) + 1
        return "\n".join(got[::-1] if from_end else got)


# Saying things.

BEGAN = time.time()
SAYING = threading.Lock()


def say(text):
    """One line, or a few, with how long after the start they came. Printed at once: whoever reads sees it now."""
    with SAYING:
        print(f"[{time.time() - BEGAN:5.1f} s] {text}", flush=True)


def names_of(tests):
    """Test names put together by kind: `flow: goals, kept; page: board`."""
    kinds = collections.OrderedDict()
    for t in tests:
        kind, _, name = t.rpartition(":")
        kinds.setdefault(kind, []).append(name)
    return "; ".join((f"{kind}: " if kind else "") + ", ".join(names) for kind, names in kinds.items())


# Building once.

# Cargo goes by the times of the files, and target/ is built in by others too: the agent's own commands, the build made
# ahead. So the files keep the times they come with. Workroom gives them (engine/ready.rs, `settle`): a file that is as the
# last run of any kind saw it has the time it had then, and one that changed, or was put back, a later one than all that was
# built. A list of times that only this script kept would not know of a build between two quick checks, and would have a file
# that was put back pass for older than what was built before that.

def digest(data):
    return hashlib.sha256(data).hexdigest()


class Page:
    """The page's built files in web/ as they are now, with their times and the folder's, to be put back. git ignores them,
    and build.rs puts them into the program when that folder is newer than what it put there before. The page that a quick
    check builds is thrown away with its copy of the work, and its tests read it from the folder. So cargo is shown the
    folder as the agent has it: the program is not built again for that page, nor kept with it inside."""

    def __init__(self, root=ROOT):
        self.web = root / WEB
        self.names = [line[len(WEB) + 1:] for line in (root / ".gitignore").read_text().splitlines() if line.startswith("/" + WEB)]
        there = [self.web / n for n in self.names if (self.web / n).is_file()]
        self.files = {p.name: (p.read_bytes(), p.stat().st_mtime_ns) for p in there}
        self.at = self.web.stat().st_mtime_ns

    def put(self):
        for name in self.names:
            path = self.web / name
            if name in self.files:
                text, at = self.files[name]
                path.write_bytes(text)
                os.utime(path, ns=(at, at))
            else:
                path.unlink(missing_ok=True)
        os.utime(self.web, ns=(self.at, self.at))


def age_page(root=ROOT):
    """Make all in web/ older than any build, so that cargo does not build the program for a change there: the tests read it
    from the folder. Only in a copy that is thrown away: the next run has the real times, and then it is built. Returned:
    the time each had, to be put back, or Workroom takes the files for ones this run changed (docs/ready-build.md)."""
    were = {path: path.lstat().st_mtime_ns for path in [root / WEB, *(root / WEB).rglob("*")]}
    for path in were:
        os.utime(path, (1, 1), follow_symlinks=False)
    return were


def drop_old_builds(root=ROOT):
    """A task, or a build made ahead, from when this script built in a folder of its own, .quick-build, and the others in
    target/ with all debug details. Nothing uses either any more: with both gone, target/ is built once from nothing."""
    if (root / OLD_BUILT).is_dir():
        shutil.rmtree(root / OLD_BUILT, ignore_errors=True)
        shutil.rmtree(root / "target/debug", ignore_errors=True)
        say("removed what was built before builds had one folder and no debug details: this once, everything is built again")


class Build:
    """One build of the programs and the unit tests together. `programs` is set as soon as the programs are there, which
    is before the unit tests are linked, and `over` once all of it has ended. Errors and warnings are a line each; all
    cargo said is in `output/build.txt`."""
    PROGRAMS = {"workroom", "workroom-fence"}

    def __init__(self, kept, env, root=ROOT):
        self.kept, self.out, self.env, self.root = kept, kept.said / "build.txt", env, root
        self.programs, self.over = threading.Event(), threading.Event()
        self.program = ""  # where `workroom` is
        self.good, self.built, self.tests, self.errors, self.warnings = False, False, [], {}, {}
        self.why = ""  # why there is no build, when it could not be tried
        try:
            threading.Thread(target=self.go, daemon=True).start()
        except RuntimeError as e:
            self.cannot(e)

    def cannot(self, e):
        self.why = f"cargo could not be started: {e}"
        self.over.set()
        self.programs.set()

    def go(self):
        # Whatever happens here, those who wait for the build hear that it is over.
        try:
            self.build()
        except Exception as e:
            self.good = False
            return self.cannot(e)
        self.over.set()
        self.programs.set()

    def build(self):
        missing = set(self.PROGRAMS)
        with open(self.out, "w") as out, open(self.out, errors="replace") as said:
            p = subprocess.Popen([*BUILD_AGAIN.split(), "--message-format", "json"],
                                 cwd=self.root, env=self.env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=out, **TEXT)
            rendered = []
            for line in p.stdout:
                try:
                    m = json.loads(line)
                except ValueError:
                    continue
                if m.get("reason") == "compiler-message":
                    rendered.append(self.hear(m["message"]))
                elif m.get("reason") == "compiler-artifact" and m.get("executable"):
                    if m["profile"]["test"]:
                        self.tests.append(m)
                    else:
                        missing.discard(m["target"]["name"])
                        if m["target"]["name"] == "workroom":
                            self.program = m["executable"]
                        if not missing:
                            self.built = True
                            self.programs.set()
            p.stdout.close()
            self.good = p.wait() == 0
            if not self.good and not self.errors:
                self.errors = {line: line for line in [line for line in said.read().splitlines() if line.strip()][-6:]}
            out.write("\n".join(rendered))
        if self.built and not self.good:
            say_errors("FAILED: the unit tests do not build", self.errors, self.out, self.kept, BUILD_AGAIN)

    def hear(self, said):
        at = next((s for s in said.get("spans", []) if s.get("is_primary")), None)
        line = (f"{at['file_name']}:{at['line_start']}:{at['column_start']}: " if at else "") + said["message"]
        if said["level"] == "error" and not said["message"].startswith("aborting due to"):
            self.errors[line] = said.get("rendered") or line
        elif said["level"] == "warning" and at:
            self.warnings[line] = None
        return said.get("rendered") or ""


def build_programs(kept, env, as_given, served, root=ROOT):
    """A build whose programs are there, or could not be built; its unit tests may still be under way. `as_given`: the page
    as the agent has it, in a copy of the work that is thrown away. `served`: the tests read web/ from the folder."""
    built, were = Page(root), {}
    if as_given:
        as_given.put()
        if served:
            were = age_page(root)
    build = Build(kept, env, root)
    build.programs.wait()
    if as_given:
        for path, at in were.items():
            os.utime(path, ns=(at, at), follow_symlinks=False)
        built.put()
    return build


OLD_BUILT = ".quick-build"
# These build the same as the project's other cargo commands, so give neither a setting (CARGO_..., RUSTFLAGS, a variable
# build.rs reads) that those have not: each would build all of it again after the other.
BUILD = "cargo build --offline --locked --workspace"
BUILD_AGAIN = "cargo test --no-run --offline --locked --workspace"
PAGE_AGAIN = f"cd {APP} && npm run build"


def build_ahead(root=ROOT):
    """Build all a quick check builds, in the folder it builds in, and run nothing. The exit code."""
    drop_old_builds(root)
    return subprocess.run(BUILD_AGAIN.split(), cwd=root, stdin=subprocess.DEVNULL).returncode


def say_errors(what, errors, out, kept, again):
    """`errors`: each in a line, with all that was said of it. The first ones whole, then the line of each other."""
    whole = [part for text in list(errors.values())[:3] for part in text.splitlines() if part.strip()]
    lines = [kept.details(whole)] + [f"    {line[:300]}" for line in list(errors)[3:15]]
    more = f"\n    ... and {len(errors) - 15} more" if len(errors) > 15 else ""
    say(f"{what}: {len(errors)} error{'s' if len(errors) != 1 else ''}\n" + "\n".join(line for line in lines if line)
        + f"{more}{kept.whole(out)}\n    to run it again: {again}")


def page_is_fresh():
    """Is the page built, and from its source as it is now?"""
    return subprocess.run([ROOT / "scripts/build_page.sh", "--fresh"], capture_output=True).returncode == 0


def packages(kept, copy):
    """The page's packages from the kept folder: read from a copy made a moment ago, a build takes ten times as long."""
    here = ROOT / APP / "node_modules"
    if not here.is_dir():
        return False
    if copy:
        want = digest((ROOT / APP / "package-lock.json").read_bytes())
        there = kept.dir / "packages"
        if kept.read("packages.json", None) != want or not (there / "node_modules").is_dir():
            shutil.rmtree(there, ignore_errors=True)
            there.mkdir()
            subprocess.run(["cp", "-a", str(here), str(there / "node_modules")], check=True)
            kept.write("packages.json", want)
        # A real folder with a link to each package: the build of the styles reads every file git does not ignore, and
        # a link in the folder's place would not be ignored as the folder is.
        aside = here.with_name("node_modules.aside")
        here.rename(aside)
        here.mkdir()
        aside.rename(here / ".aside")
        for package in (there / "node_modules").iterdir():
            (here / package.name).symlink_to(package)
    return True


def build_page(kept):
    """Build the page from its source: None when that went well, or its errors and where all it said is."""
    r = subprocess.run(["npm", "run", "build"], cwd=ROOT / APP, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, **TEXT)
    out = kept.said / "page-build.txt"
    out.write_text(r.stdout)
    if r.returncode:
        lines = [line.strip() for line in r.stdout.splitlines() if re.search("error|✗|refused", line, re.I)]
        return [{line: line for line in lines or r.stdout.splitlines()[-6:]}, out]
    return None


# Running.

class Run:
    """One test as it runs: its commands one after another, all it prints in a file, a failure said as it is printed."""
    SAID = re.compile(r"^\s*(FAILED |FAIL: |ERROR: |test .* \.\.\. FAILED$|.*error TS\d+)")
    # `pages-x: NOT RUN, there is no Chromium` is said of the whole test, which then ends with 0; `NOT RUN: ...` of one
    # part of it.
    NOT_RUN = re.compile(r"^([\w.-]+: )?NOT RUN\b[,:]? *(.*)")
    # The last line of Python's unittest when nothing failed, with how many tests it skipped.
    ALL_FINE = re.compile(r"^(?:OK|NO TESTS RAN)(?: \((?:.*\b)?skipped=(\d+).*\)| \(.*\))?$")

    def __init__(self, test, commands, env, out):
        self.test, self.commands, self.env, self.out = test, commands, env, out
        self.process, self.stopped, self.failed, self.told, self.passed = None, False, [], 0, 0
        self.why, self.parts = "", []  # why it did not run, and what it said of a part of it that did not
        self.lacks = False  # it did not run because of what this place has not
        self.fine = set()  # the unit tests that passed
        self.broke = False  # a program of unit tests ended by itself before it had run them all
        self.lock = threading.Lock()

    def go(self, tell):
        """Run it to its end; how it ended: `ok`, `failed`, `stopped`, `not run` or `lacks`, with `why`. A failure
        it printed counts whatever it ended with, unless each one says that this place lacks something (LACKS): then it
        is `lacks`, as is a test that says so itself. `tell` hears the first failures."""
        bad = False
        with open(self.out, "w") as file, open(self.out, errors="replace") as printed:
            for command, cwd in self.commands:
                with self.lock:
                    if self.stopped:
                        break
                    try:
                        self.process = subprocess.Popen(command, cwd=cwd, env=self.env, stdin=subprocess.DEVNULL, stdout=file,
                                                        stderr=subprocess.STDOUT, start_new_session=True)
                    except OSError as e:
                        self.why = f"{pathlib.Path(command[0]).name} could not be started: {e.strerror or e}"
                        break
                last, ran, whole_way = collections.deque(maxlen=3), None, False
                for line in self.lines(printed):
                    if line.strip():
                        last.append(line.rstrip())
                    if m := self.NOT_RUN.match(line):
                        if m.group(1):
                            self.why, self.lacks = m.group(2).strip() or "it said so itself", True
                        else:
                            self.parts.append(line.strip())
                    if m := re.match(r"Ran (\d+) tests? in ", line):
                        ran = int(m.group(1))
                    # Python's unittest ends with 0 also when it skipped all it found.
                    elif ran is not None and (m := self.ALL_FINE.match(line)):
                        skipped = int(m.group(1) or 0)
                        if skipped >= ran:
                            self.why = f"all of its tests were skipped ({skipped})" if skipped else "it holds no test"
                            self.lacks = True
                    whole_way = whole_way or line.startswith("test result: ")
                    # Those that failed last time run before all of them: they are counted there.
                    whole = "--exact" not in command or all("--exact" in c for c, _ in self.commands if c[0] == command[0])
                    if whole and (m := re.match(r"test result: \w+\. (\d+) passed", line)):
                        self.passed += int(m.group(1))
                    if m := re.match(r"test (\S+) \.\.\. ok$", line):
                        self.fine.add(m.group(1))
                    if self.SAID.match(line) and not self.stopped:
                        self.failed.append(line.strip())
                        if lacking(line):
                            continue
                        self.told += 1
                        if self.told <= 3:
                            tell(self, [line.strip()])
                        elif self.told == 4:
                            tell(self, ["... and more"])
                if self.test.startswith("unit:") and self.process.returncode and not whole_way and not self.stopped:
                    self.broke = True
                if self.process.returncode == -signal.SIGKILL and not self.stopped and not self.failed:
                    self.why = "it was killed, as the system does when memory runs out"
                elif self.process.returncode and not self.stopped:
                    bad = True
                    if not self.failed:
                        tell(self, list(last) or [f"it ended with {self.process.returncode} and printed nothing"])
        if self.failed and all(map(lacking, self.failed)):
            self.why = f"{lacking(self.failed[0])}. Nothing else in it failed"
            return "lacks"
        return "failed" if bad or self.failed else "stopped" if self.stopped else "ok" if not self.why else "lacks" if self.lacks else "not run"

    def lines(self, printed):
        """What the process prints, line by line, until it has ended. Read from its file and not from a pipe: a program
        that a test started and left behind would hold a pipe open long after the test."""
        part = ""
        while True:
            over = self.process.poll() is not None
            part += printed.read()
            *whole, part = part.split("\n")
            yield from whole
            if over:
                if part:
                    yield part
                return
            time.sleep(0.03)

    def stop(self):
        with self.lock:
            self.stopped = True
            p = self.process
        if p is None or p.poll() is not None:
            return
        # An interrupt first: the flow stops the Workrooms it started and removes their folders.
        for sent in (signal.SIGINT, signal.SIGKILL):
            try:
                os.killpg(p.pid, sent)
            except OSError:
                return
            try:
                p.wait(timeout=3)
            except subprocess.TimeoutExpired:
                continue


def lacking(line):
    """Why a failure is this place's and not the work's, when it is: the place has not got something, and the failure
    says that it missed that."""
    return next((why for there, words, why in LACKS if words in line and not os.path.exists(there)), "")


def commands_of(test, program, made, kept, near=None):
    """What to run for a test: commands, each with the folder it runs in. `near` picks of the unit tests of `workroom`,
    given all their names: those to begin with, and the others."""
    kind, _, name = test.rpartition(":")
    if kind == "flow":
        return [([sys.executable, TESTS + "flow.py", program, "--only", name], ROOT)]
    if kind == "page":
        return [(["node", f"{TESTS}pages-{name}.mjs", program], ROOT)]
    if kind == "checks":
        return [([sys.executable, "-m", "unittest", "discover", "-s", "tests/checks", "-p", f"test_{name}.py"], ROOT)]
    if test == "install":
        return [([sys.executable, "-m", "unittest", "discover", "-s", "tests/install", "-p", "test_*.py"], ROOT)]
    if test == "types":
        return [(["npx", "tsc", "-p", ".", "--incremental", "--tsBuildInfoFile", str(kept.dir / "types.json")], ROOT / APP)]
    if kind != "unit":
        return [(["node", TESTS + test], ROOT)]
    of = [m for m in made if pathlib.Path(m["manifest_path"]).parent.name == name and m["profile"]["test"]]
    again = [line.split()[1] for line in kept.state["failed"].get(test, []) if line.startswith("test ")]
    cwd = ROOT / "crates" / name
    left = [word for t in without_systemd(test) for word in ("--skip", t)]
    if name == "workroom" and near:
        main = [m for m in of if m["target"]["name"] == name]
        # The other files of tests take a few seconds together.
        begin, then = [], []
        for m in main:
            for some, commands in zip(near(names_in(m["executable"], cwd)), (begin, then)):
                commands += [([m["executable"], "--exact", *some], cwd)] if some else []
        return begin + [([m["executable"]], cwd) for m in of if m not in main] + then
    # The unit tests that failed last time alone, before all of them.
    return [([m["executable"], "--exact", *again, *left], cwd) for m in of if again] + [([m["executable"], *left], cwd) for m in of]


def names_in(program, cwd):
    """The names of all the tests in a program of unit tests."""
    said = subprocess.run([program, "--list", "--format", "terse"], cwd=cwd, capture_output=True, check=True, **TEXT).stdout
    return [line.removesuffix(": test") for line in said.splitlines() if line.endswith(": test")]


def failed_units(run):
    return list(dict.fromkeys(line.split()[1] for line in run.failed if line.startswith("test ")))


def commands_again(test, run):
    """What to run for the second run of a test that failed: of unit tests only those that failed, one after another.
    When their program broke off, nobody knows how the others end: then all of them."""
    names = failed_units(run) if test.startswith("unit:") and not run.broke else []
    if not names:
        return run.commands
    return [([program, "--exact", "--test-threads=1", *names], cwd) for program, cwd in dict.fromkeys((c[0], cwd) for c, cwd in run.commands)]


def without_systemd(test):
    """The tests of `test` that cannot run here, as there is no systemd of this person's."""
    return NO_SYSTEMD[test][0] if test in NO_SYSTEMD and not os.environ.get("XDG_RUNTIME_DIR") else []


def again(test, run=None):
    """The command that runs this one test again, from the top of the work, with nothing built yet; of unit tests and
    those of tests/checks, only the ones that failed."""
    kind, _, name = test.rpartition(":")
    said = run.failed if run else []
    if kind == "flow":
        return f"{BUILD} && python3 {TESTS}flow.py target/debug/workroom --only {name}"
    if kind == "page":
        return f"{BUILD} && node {TESTS}pages-{name}.mjs target/debug/workroom"
    if kind == "unit":
        names = failed_units(run)[:8] if run else []
        return f"cargo test --offline --locked -p {name}" + (" -- --exact " + shlex.join(names) if names else "")
    if kind == "checks":
        names = list(dict.fromkeys(m.group(1) for line in said if (m := re.match(r"(?:FAIL|ERROR): (test_\w+) \(", line))))[:8]
        return f"python3 -m unittest discover -s tests/checks -p test_{name}.py" + "".join(f" -k {n}" for n in names)
    return {"install": "python3 -m unittest discover -s tests/install -p 'test_*.py'",
            "types": f"cd {APP} && npx tsc -p ."}.get(test, f"node {TESTS}{test}")


def told(run, kept):
    """What a failed test said, once it has ended: of unit tests what each printed as it failed, else the end of it."""
    lines, found = [line for line in run.out.read_text(errors="replace").splitlines() if line.strip()], []
    for i, line in enumerate(lines):
        if " panicked at " in line:
            more = next((n for n, l in enumerate(lines[i + 1:i + 16]) if l.startswith(("note: ", "---- ", "failures:", "thread "))), 15)
            found += [l for l in lines[i:i + 1 + more] if l not in found]
    if found:
        return kept.details(found)
    return kept.details([line for line in lines if not line.startswith("ok ")][-40:], from_end=True)


def env_of(test, env, memory):
    # The unit tests look at the page inside their program, which may be older than the one in the folder.
    if test.startswith("unit:"):
        env = {name: value for name, value in env.items() if name != "WORKROOM_TEST_WEB_DIR"}
    return in_memory.env(env, memory if test == f"unit:{in_memory.CRATE}" else None)


def run_all(order, commands, env, kept, jobs=JOBS, late=None, limit=None, longer=(), last=LAST, memory=None):
    """Run the tests of `order`, `jobs` at a time, first to last, and say each failure as it happens. Those of `late`
    ({test: something to wait for}) begin once that is there, and their time counts from then. After `limit` seconds
    nothing begins any more and what runs is stopped, but for the tests of `longer`, which have `last` seconds. The unit
    tests of `workroom` have their files in the folder `memory`, where there is one. Returns
    {test: how it ended}, the runs, and {test: why it did not run}."""
    ends, runs, why, began, ready = {}, {}, {}, time.time(), {}
    lock, room = threading.Lock(), threading.Semaphore(jobs)
    over = lambda test: limit is not None and time.time() - ready.get(test, began) > (last if test in longer else limit)

    def tell(run, lines):
        say(f"FAILED {run.test}: it is looked at again, by itself, when the rest has ended\n" + "\n".join(f"    {line[:600]}" for line in lines) + kept.whole(run.out))

    def one(test):
        # Whatever goes wrong with a test here, it did not run, and is named with why.
        try:
            ends[test] = its_end(test)
        except Exception as e:
            ends[test] = "failed" if test in runs and runs[test].failed else "not run"
            why[test] = f"it could not be run: {e}"
        if ends[test] in ("not run", "lacks"):
            say(f"NOT RUN {test}: {why[test]}")

    def its_end(test):
        if late and test in late:
            late[test].wait()
            ready[test] = time.time()
        # What waited for its build takes no place: behind all the others the unit tests would begin when the time is over.
        with contextlib.nullcontext() if late and test in late else room:
            if over(test):
                return "stopped"
            run = Run(test, commands(test), env_of(test, env, memory), kept.said / f"{file_name(test)}.txt")
            started = time.time()
            with lock:
                runs[test] = run
            if not run.commands:
                why[test] = "there is no program of its tests"
                return "not run"
            end = run.go(tell)
            took = time.time() - started
            if end == "ok":
                # The least it took: a busy machine makes a test slow once, and must not have it left out from then on.
                kept.state["seconds"][test] = min(round(took, 1), kept.state["seconds"].get(test, took))
                say(f"nothing failed in {test} ({took:.0f} s)" + "".join(f"\n    but a part of it was not run: {p[:300]}" for p in run.parts))
            elif end in ("not run", "lacks"):
                why[test] = run.why
            return end

    pool = []
    for test in order:
        t = threading.Thread(target=one, args=(test,), daemon=True)
        try:
            t.start()
        except RuntimeError as e:
            ends[test], why[test] = "not run", f"it could not be started: {e}"
            say(f"NOT RUN {test}: {why[test]}")
            continue
        pool.append(t)
        time.sleep(0.002)  # so that they queue in this order
    while any(t.is_alive() for t in pool):
        with lock:
            going = [run for test, run in runs.items() if test not in ends and not run.stopped and over(test)]
        # Side by side, as each may take a few seconds to end.
        stops = [threading.Thread(target=run.stop, daemon=True) for run in going]
        for t in stops:
            t.start()
        for t in stops:
            t.join()
        time.sleep(0.05)
    return ends, runs, why


def file_name(test):
    return re.sub("[^A-Za-z0-9_.-]", "-", test)


def look_again(order, ends, runs, env, kept, most=AGAIN, memory=None):
    """Run each test that failed once more, by itself, the quickest first: nothing else of this quick check runs by now.
    One that passes is no failure: it ends as `once`, or as `stopped` when the time was used up before all of its unit
    tests had run, or as `lacks` when all that fails again is what this place lacks. One that fails again is a failure,
    and so is one there was no time for, or whose second run did not come to its end. Returns
    {test: its first failures} of all or a part that passed by itself, and {test: why nobody knows} of those with no whole
    second run or that lack something."""
    began, once, unsure = time.time(), {}, {}
    for test in sorted((t for t in order if ends.get(t) == "failed" and t in runs), key=lambda t: (kept.seconds(t), t)):
        left, was = most - (time.time() - began), runs[test]
        if left <= 0:
            unsure[test] = "there was no time left to run it again"
        elif was.commands:
            run = Run(test, commands_again(test, was), env_of(test, env, memory), kept.said / f"{file_name(test)}-again.txt")
            clock = threading.Timer(left, run.stop)
            clock.start()
            end = run.go(lambda *_: None)
            clock.cancel()
            names = failed_units(was) if test.startswith("unit:") else []
            if run.stopped:
                unsure[test] = f"its second run was stopped after {left:.0f} s"
            elif end == "ok" and set(names) <= run.fine:
                ends[test], once[test] = "stopped" if names and was.stopped else "once", was.failed or ["it did not end well"]
                say(f"{test} failed once, passed by itself: no failure, but a test to mend")
                continue
            elif end == "lacks" and run.failed:
                ends[test], once[test], unsure[test] = "lacks", [line for line in was.failed if not lacking(line)] or ["it did not end well"], run.why
                say(f"{test}: what failed once passed by itself. NOT RUN {test}: {run.why}")
                continue
            elif end == "failed":
                run.passed, runs[test] = was.passed, run
                run.stopped = bool(names) and was.stopped  # some of its unit tests had no run at all
                if some := [line for line in was.failed if names and line.split()[1] in run.fine]:
                    once[test] = some
                run.fine |= was.fine
                say(f"FAILED {test} again, by itself" + (f". What it said:\n{said}" if (said := told(run, kept)) else ""))
                continue
            else:
                unsure[test] = f"its second run did not come to its end: {run.why or 'not each of them ran'}"
        said = told(was, kept)
        say(f"FAILED {test}, and {unsure.get(test, 'it cannot be run again')}" + (f". What it said:\n{said}" if said else ""))
    return once, unsure


def by_hand():
    """What changed since `main`, for a person who runs this in their clone."""
    git = lambda *words: os.fsdecode(subprocess.run(["git", *words], cwd=ROOT, capture_output=True, check=True).stdout)
    base = git("merge-base", "HEAD", "main").strip()
    status = git("diff", "--name-status", "--no-renames", "-z", base).split("\0")
    there = {n for how, n in zip(status[::2], status[1::2]) if how != "D"}
    there |= {n for n in git("ls-files", "--others", "--exclude-standard", "-z").split("\0") if n}
    return sorted(there), sorted({n for how, n in zip(status[::2], status[1::2]) if how == "D"} - there), base


# Tests the change edits that were there before it.

def rust_tests(text, all_of_it):
    """The tests in a Rust file, each by its name with all of its text, and the other lines of its test parts: what the
    tests share. `all_of_it`: the whole file is for tests. It goes by the layout `cargo fmt` gives."""
    lines, tests, shared, inside, i = text.splitlines(), {}, [], None, 0
    pad = lambda line: line[:len(line) - len(line.lstrip())]
    while i < len(lines):
        line, end = lines[i], i
        while end < len(lines) and lines[end].lstrip().startswith("#["):
            end += 1
        marks = [mark.strip() for mark in lines[i:end]]
        if any(re.match(r"#\[(\w+::)*test\b", mark) for mark in marks):
            while end < len(lines) and not re.match(r"\s*(pub )?(async )?fn ", lines[end]):
                end += 1
            if end == len(lines):
                break
            name, last = re.search(r"fn (\w+)", lines[end]).group(1), end
            if not lines[end].rstrip().endswith("}"):
                while last + 1 < len(lines) and lines[last] != pad(lines[end]) + "}":
                    last += 1
            tests[name] = tests.get(name, "") + "\n".join(lines[i:last + 1])
            i = last + 1
            continue
        if inside is None and "#[cfg(test)]" in marks and end < len(lines) and re.match(r"\s*(pub )?mod \w+ \{$", lines[end]):
            inside, i = pad(lines[end]), end + 1
            continue
        if inside is not None and line == inside + "}":
            inside = None
        elif (inside is not None or all_of_it) and line.strip() and not line.lstrip().startswith(("//", "use ")):
            shared.append(line.strip())
        i += 1
    return tests, shared


def tests_written(changed, base):
    """The Rust tests that the change adds or edits, by file."""
    found = {}
    for path in (p for p in changed if base and p.endswith(".rs") and (ROOT / p).is_file()):
        was = subprocess.run(["git", "cat-file", "blob", f"{base}:{path}"], cwd=ROOT, capture_output=True)
        before = rust_tests(was.stdout.decode(errors="replace"), False)[0] if was.returncode == 0 else {}
        found[path] = {name for name, body in rust_tests((ROOT / path).read_text(errors="replace"), False)[0].items() if before.get(name) != body}
    return found


def edited(changed, removed, base):
    """What the change edits or takes away of the tests that were there before it: a test file by its name, and in Rust,
    where a test stands in the file it tests, the tests. A test that only moved is not named."""
    if not base:
        return []
    found, rust = [], {}
    for path in [*changed, *removed]:
        if not path.endswith(".rs") and not is_test(path):
            continue
        was = subprocess.run(["git", "cat-file", "blob", f"{base}:{path}"], cwd=ROOT, capture_output=True)
        if was.returncode == 0:
            if path.endswith(".rs"):
                rust[path] = rust_tests(was.stdout.decode(errors="replace"), is_test(path))
            else:
                found.append(path)
    text = lambda path: (ROOT / path).read_text(errors="replace") if (ROOT / path).is_file() else ""
    now = {path: rust_tests(text(path), is_test(path)) for path in changed if path.endswith(".rs")}
    none = ({}, [])
    # What is new in a file and was in another one before has moved there.
    came = {pair for p, (tests, _) in now.items() for pair in tests.items() if pair not in rust.get(p, none)[0].items()}
    lines_came = {line for p, (_, shared) in now.items() for line in shared if line not in rust.get(p, none)[1]}
    for path, (tests, shared) in rust.items():
        tests_now, shared_now = now.get(path, none)
        names = [name for name, body in tests.items() if tests_now.get(name) != body and (name, body) not in came]
        if any(line not in shared_now and line not in lines_came for line in shared):
            names.append("what its tests share")
        if names:
            found.append(f"{path} ({', '.join(names[:6])}{f' and {len(names) - 6} more' if len(names) > 6 else ''})")
    return found


def main(argv):
    if argv not in ([], ["--pick"], ["--build"]):
        print(__doc__.strip(), file=sys.stderr)
        return 2
    if argv == ["--build"]:
        return build_ahead()
    given = "WORKROOM_CHANGED_FILES" in os.environ
    if given:
        listed = lambda name: [os.fsdecode(n) for n in pathlib.Path(os.environ[name]).read_bytes().split(b"\0") if n]
        changed, removed, base = listed("WORKROOM_CHANGED_FILES"), listed("WORKROOM_REMOVED_FILES"), os.environ.get("WORKROOM_BASE_COMMIT", "")
    else:
        changed, removed, base = by_hand()
    kept = Kept(os.environ["WORKROOM_KEPT_DIR"] if given else ROOT / "target/quick-check", only_read=bool(argv), by_hand=not given)
    if not changed and not removed:
        say("this task has changed no file yet: nothing to look at")
        return 0
    failed_before, before = kept.state["failed"], kept.state["unfinished"]
    got = pick(changed, removed, failed=failed_before)
    run, long_ones = shorten(got, kept.seconds)
    # Why something that was picked, or that the change touches, does not run here. All of it is named again at the end.
    why = {t: NEEDS[t][1] for t in run if t in NEEDS and not os.path.exists(NEEDS[t][0])}
    order = in_order([t for t in run if t not in why], kept.seconds, failed_before, before)
    why.update(got.not_here)
    skipped = {t: without_systemd(t) for t in order if without_systemd(t)}
    for test, names in skipped.items():
        if set(NO_SYSTEMD[test][1]) & set(changed):
            why[f"{test} {', '.join(names)}"] = "they need a systemd of this person's, which is not here"

    say(f"{len(changed)} changed and {len(removed)} removed files. Picked {len(order)}, in this order: {names_of(order) or 'nothing'}")
    again = [t for t in order if t in failed_before]
    notes = []
    if again:
        notes.append(f"failed last time, so first: {names_of(again)}")
    for path in got.unknown:
        notes.append(f"no rule knows {path!r}: for it, the unit tests and the first walk of the flow (scripts/quick_check_rules.py takes a line for it)")
    if got.orphans:
        notes.append(f"nothing says which files these tests fit, so they run every time until a line `# fits: FILE...` (`//` in a page test) in their own file does: {names_of(got.orphans)}")
    were = edited(changed, removed, base)
    if were:
        notes.append(f"this change edits tests that were there before it: {', '.join(were)}. Say so, and why, when you report")
    for test, because in why.items():
        notes.append(f"not run: {test}: {because}")
    for test, names in skipped.items():
        notes.append(f"left out of {test}, as they need a systemd of this person's: {', '.join(names)}")
    if long_ones:
        notes.append("left out for their time: " + ", ".join(f"{names_of([t])} ({kept.seconds(t):.0f} s)" for t in long_ones))
    rest = [t for t in all_tests(ROOT) if t not in got.why]
    notes.append(f"left out, as no changed file leads to them: {names_of(rest)}")
    notes.append("never here: " + "; ".join(f"{t} ({why})" for t, why in NEVER.items()))
    for note in notes:
        say(note)
    if argv:
        return 0
    if not got.why and not why and not got.lost:
        say(f"no test was run: nothing here can test what this change holds ({', '.join([*changed, *removed][:5])}{' and more' if len(changed) + len(removed) > 5 else ''})")
        return 0

    shutil.rmtree(kept.dir / "target", ignore_errors=True)  # where it built before, some GB
    if given:
        drop_old_builds()
    env = {**os.environ, "PYTHONUNBUFFERED": "1"}
    bad = [f"{name}: {because}" for name, because in got.lost.items()]
    for line in bad:
        say(f"FAILED {line}")
    of_page = [p for p in [*changed, *removed] if p.startswith((APP, WEB))]
    # These look at the built page, which git does not keep.
    by_page = [t for t in order if t.startswith("page:") or t == "web-lib.mjs"]
    page_there, as_given = page_is_fresh(), Page()
    no_page = "npm is not here" if not shutil.which("npm") else ""
    said, broke = None, False
    try:
        if not no_page and not packages(kept, given):
            no_page = "the page's packages are not here (make web-deps)"
        if (of_page or by_page) and not no_page and not page_there:
            said = build_page(kept)
            page_there = not said
    except (OSError, subprocess.CalledProcessError) as e:
        no_page, broke = f"npm could not do its work: {e}", True
    if said:
        say_errors("the page does not build", *said, kept, PAGE_AGAIN)
        return finish(kept, order, dict.fromkeys(order, "stopped"), {}, ["the page does not build"], why)
    if of_page and not no_page:
        say("the page builds")
    if no_page:
        without = {t: no_page for t in order if t in ("types", "pi-tools.mjs") or t in by_page and not page_there}
        if of_page and not page_there:
            without["the page's build"] = no_page
        broke = broke and bool(without)
        order = [t for t in order if t not in without]
        why.update(without)
        if without:
            say(f"not run: {', '.join(without)}: {no_page}")

    if "unit:workroom" in order:
        written = tests_written(changed, base)
    programs, unit = any(t.startswith(("flow:", "page:")) for t in order), [t for t in order if t.startswith("unit:")]
    build = None
    if programs or unit:
        if page_there:
            env["WORKROOM_TEST_WEB_DIR"] = str(ROOT / WEB)
        # The unit tests look at the page's files inside the program, the page tests at those in the folder. In a clone the
        # files are the person's own: there cargo sees them as they are.
        build = build_programs(kept, env, as_given if given else None, page_there and not unit)
        if build.why:
            # What needs no program still runs.
            say(f"nothing is built: {build.why}")
            why.update({t: build.why for t in order if t.startswith(("flow:", "page:", "unit:"))})
            order = [t for t in order if t not in why]
        elif not build.built:
            say_errors("it does not build", build.errors, build.out, kept, BUILD_AGAIN)
            return finish(kept, order, dict.fromkeys(order, "stopped"), {}, ["it does not build"], why)
        else:
            say("the programs build")
    program = build.program if build else ""

    def commands(test):
        if test in unit and not build.good:
            raise RuntimeError("the unit tests were not built")
        return commands_of(test, program, build.tests if build else [], kept, near)

    def near(names):
        run, out = units.pick(names, [*changed, *removed], written, failed_before_units, ROOT)
        say(f"unit:workroom: {len(run)} of its {len(names)} tests, all the quick ones and of the slow ones those nearest to the change"
            + (f". {len(out)} are left for the full check: {units.by_module(out)}" if out else ""))
        asked["unit:workroom"] = run
        return units.in_two(run, [*changed, *removed], written, failed_before_units, ROOT)

    asked = {}
    failed_before_units = [line.split()[1] for line in failed_before.get("unit:workroom", []) if line.startswith("test ")]
    longer = {t for t in order if t in failed_before or t in got.own or t == "unit:workroom"}
    with in_memory.folder() as memory:
        ends, runs, late_why = run_all(order, commands, env, kept, jobs=JOBS, late={t: build.over for t in unit}, limit=LIMIT, longer=longer, memory=memory)
        why.update(late_why)
        began = time.time()
        once, unsure = look_again(order, ends, runs, env, kept, memory=memory)
        took = time.time() - began
    if build and not build.why:
        build.over.wait()
        if not build.good and not build.why:
            bad.append(f"the unit tests do not build. To run it again: {BUILD_AGAIN}")
        elif build.warnings:
            say(f"it builds with {len(build.warnings)} warnings, which the check refuses:\n    " + "\n    ".join(line[:300] for line in list(build.warnings)[:4]) + kept.whole(build.out))
    return finish(kept, order, ends, runs, bad, why, once, unsure, took, cannot=broke or bool(build and build.why), asked=asked)


def finish(kept, order, ends, runs, bad, why, once=None, unsure=None, took=0, cannot=False, asked=None):
    """Say how it went, keep what the next run needs to know, and give the exit code. Each test of `order` ended as
    `ok`, `once` (it failed, and passed by itself), `failed`, `stopped` (the time was used up) or `lacks` (this place has
    not what it needs), or something went wrong with it; `why` also names what was picked and never came to be tried, for
    something this place lacks unless `cannot`. `once` and `unsure` are what look_again gave, `took` its seconds. `asked`: the
    unit tests that were picked by name, by package."""
    once, unsure = once or {}, unsure or {}
    by = lambda how: [t for t in order if ends.get(t) == how]
    failed, stopped, lacks, fine = by("failed"), by("stopped"), by("lacks"), [t for t in order if ends.get(t) in ("ok", "once")]
    wrong = [t for t in order if t not in failed + stopped + lacks + fine]
    unrun = {t: why.get(t) or unsure.get(t, "nothing says why") for t in lacks + wrong}
    # Of these unit tests one failed twice, and others were never begun or not ended.
    cut = [t for t in failed if t.startswith("unit:") and runs[t].stopped]
    unrun.update({t: because for t, because in why.items() if t not in order})
    state = kept.state
    state["failed"] = {**{t: v for t, v in state["failed"].items() if t not in fine}, **{t: runs[t].failed[:50] for t in failed}}
    state["unfinished"] = stopped + cut + wrong
    kept.write("state.json", state)
    unit = sum(max(runs[t].passed, len(runs[t].fine)) for t in fine + stopped if t.startswith("unit:") and t in runs)
    others = len([t for t in fine if not t.startswith("unit:")])
    ran = f"{unit + others} tests I ran ({unit} unit tests, {others} other test files)"
    lines = [f"    failed once, passed by itself: {t}: {'; '.join(said[:3])[:400]}" for t, said in once.items()]
    lines += [f"    not run: {t}: {because[:300]}" for t, because in list(unrun.items())[:12]]
    lines += [f"    and not run: {names_of(list(unrun)[12:])}"] if len(unrun) > 12 else []
    lines += [f"    {'left for the full check, as the time was used up' if runs else 'not started'}: {names_of(stopped + cut)}"] if stopped or cut else []
    for test, names in (asked or {}).items():
        if test in stopped + cut and (left := [t for t in names if t not in {*runs[test].fine, *failed_units(runs[test])}]):
            lines.append(f"    of {test} {len(left)} of the {len(names)} tests it picked did not end: {units.by_module(left)}")
    lines += [f"    the second runs took {took:.0f} s; together they take {AGAIN} s at most"] if once or failed and runs else []
    if failed or bad:
        said = [f"    {line}" for line in bad]
        said += [f"    {t}: {(runs[t].failed or ['it did not end well'])[0][:300]}" + (f" ({unsure[t]})" if t in unsure else "")
                 + f"{kept.whole(runs[t].out)}\n        to run it again: {again(t, runs[t])}" for t in failed]
        say("something failed:\n" + "\n".join(said + lines))
        return 1
    more = "\n" + "\n".join(lines) if lines else ""
    if wrong or cannot:
        say(f"not all it picked could run:{more}" + (f"\nNo failure in the {ran}" if unit + others else "\nNo test was run"))
        return 2
    by_choice = set(unrun) & set(NEVER) - NEVER_FOR_LACK
    if not unit + others and unrun and not stopped and not by_choice:
        say(f"no test ran to its end, as this place lacks what those that fit this change need. That is no failure, and tests nothing either:{more}")
        return 0
    if not unit + others:
        say(f"no test was run: {names_of(order) + ' held none' if order and not lines else 'all that fits this change was left out, as listed above'}{more}")
        return 2
    say(f"nothing failed in the {ran}. This is not the check: what was left out is listed above{' and here:' if more else ''}{more}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
