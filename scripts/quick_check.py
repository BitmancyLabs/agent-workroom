#!/usr/bin/env python3
"""This repository's quick check: the tests that fit the files a task changed, and no others. It is not the check (`make
ci` and what CI runs): it finds what is easy to find, early, and says what it left out.

It builds once, picks the tests by scripts/quick_check_rules.py, and runs them side by side: those that failed last time
first, then the quickest. Each failure is printed as it happens, and at the end once more with the command that runs that
one test alone. Once something failed it goes on for a few seconds more and then stops, since there is something to fix.
Every test it picked ends as fine, failed or not run; one that did not run is named with why, and the end is then not 0.

Workroom runs it for an agent (docs/quick-check.md) and gives it, in these variables:
  WORKROOM_CHANGED_FILES, WORKROOM_REMOVED_FILES   files that list names, each ended by a zero byte
  WORKROOM_BASE_COMMIT                             the commit the task started from
  WORKROOM_KEPT_DIR                                a folder kept between the task's quick checks
What is kept saves time and decides nothing: the tests of a change can write there too, so it is no proof of anything.
The agent cannot open that folder, so no file in it is named to it. By hand the script asks git what changed since
`main`, keeps what is its own in target/quick-check, and names the files there.

What it builds is in .quick-build at the top of the work, which Workroom keeps between a task's runs as it does every
folder there that git ignores. `--build` fills that folder and does no more: set as the project's command to build ahead
(docs/ready-build.md), it has a new task's first quick check build only what the task changed.

usage: quick_check.py [--pick | --build]     --pick says what it would run, and runs nothing
exit 0 = nothing failed in what it ran, 1 = something failed or does not build, 2 = not all it picked could run
"""
import collections, fnmatch, functools, hashlib, json, os, pathlib, re, shlex, shutil, signal, subprocess, sys, threading, time

ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from flowparts import flow_parts
from quick_check_rules import NEEDS, NEVER, NO_SYSTEMD, RULES, WIDE
from side_by_side import UNLISTED, seconds_of

TESTS = "crates/workroom/tests/"
WEB = "crates/workroom/web/"
APP = "crates/workroom/web-app/"
JOBS = 8
# A test known to take longer than this is left out, and so are the longest when all together would take longer than
# WHOLE side by side (in seconds). Not left out: what failed last time, a test the change itself touches, a test no rule names, and
# the quickest test of each changed file.
LONG = 20
WHOLE = 20
# One that takes no longer than this is never left out for its time.
SHORT = 3
# How long the other tests go on after the first failure.
GO_ON = 10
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
    return [f"unit:{c}" for c in crates(root)] + ["flow:walk", *test_files(root), "web-lib.mjs", "pi-tools.mjs", "types", "install"]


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


def ruled(path, root):
    """The tests the table and the tests' own files name for a file, and whether they know the file: a line for every
    file of a kind does not."""
    of = lambda table: [names.split() for pattern, names in table if fnmatch.fnmatchcase(path, pattern)]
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
        self.must = set()                      # tests that are not left out for their time
        self.unknown = []                      # changed files nothing is known about
        self.orphans = []                      # tests that no rule and no name leads to
        self.lost = {}                         # flow_*.py files whose parts cannot be told: why
        self.touched = []                      # test files the change touches or takes away
        self.not_here = {}                     # test files the change touches that never run here: why


def pick(changed, removed, root=ROOT, failed=()):
    """The tests that fit the changed files. Nothing is left out here."""
    tests, users, got = all_tests(root), crates(root), Picked()
    add = lambda test, why: got.why.setdefault(test, []).append(why)
    for path in [*changed, *removed]:
        if is_test(path):
            got.touched.append(path)
            if path in NEVER and path in changed:
                got.not_here[path] = NEVER[path]
        own = own_test(path, tests, root)
        of_table, known = ruled(path, root)
        found = own + same_name(path, tests) + of_table
        # The files of this crate and its users: a change there can break any of their unit tests.
        crate = path.split("/")[1] if path.startswith("crates/") and path.endswith(".rs") else None
        if crate in users:
            found += [f"unit:{c}" for c in sorted(users[crate])]
        if not known and not own and not same_name(path, tests) and path not in NEVER:
            got.unknown.append(path)
            got.must.add("flow:walk")
            found += [f"unit:{c}" for c in users] + ["flow:walk"]
        for test in found:
            if test in tests and path not in got.why.get(test, []):
                add(test, path)
        got.must.update(own)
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
    """The tests to run of those picked, and those left out for their time, longest first."""
    # The unit tests are the first thing to know after a change to Rust, and the page's types after one to the page.
    must = got.must | {t for t in got.why if t.startswith("unit:") or t in ("types", "install")}
    files = {path for of in got.why.values() for path in of}
    for path in files:
        real = [t for t, of in got.why.items() if path in of and t.startswith(("flow:", "page:"))]
        if real:
            must.add(min(real, key=lambda t: (seconds(t), t)))
    run, out = [], []
    total = sum(seconds(t) for t in must if t in got.why)
    for test in sorted(got.why, key=lambda t: (seconds(t), t)):
        if test in must:
            run.append(test)
        elif seconds(test) > long or seconds(test) > SHORT and (total + seconds(test)) / jobs > whole:
            out.append(test)
        else:
            total += seconds(test)
            run.append(test)
    return run, out[::-1]


def in_order(tests, seconds, failed, unfinished):
    """Those that failed last time first, then those it was stopped before, then the quickest."""
    return sorted(tests, key=lambda t: (0 if t in failed else 1 if t in unfinished else 2, seconds(t), t))


# What it keeps from run to run.

class Folder:
    """A folder kept between runs, with small files of JSON in it."""

    def __init__(self, folder):
        self.dir = pathlib.Path(folder)

    def read(self, name, otherwise):
        try:
            return json.loads((self.dir / name).read_text())
        except (OSError, ValueError):
            return otherwise

    def write(self, name, value):
        new = self.dir / f"{name}.new"
        new.write_text(json.dumps(value))
        new.replace(self.dir / name)


class Kept(Folder):
    """What the last runs found: which tests failed, which it was stopped before, and how long each took on this
    machine."""

    def __init__(self, folder, only_read=False, by_hand=False):
        super().__init__(folder)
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

    def seconds(self, test):
        return self.state["seconds"].get(test, self.known.get(test, UNLISTED))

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

def files_of(root):
    """What the programs are built from, but the page's source, which is built apart."""
    r = subprocess.run(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", "crates", "docs", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml"],
                       cwd=root, capture_output=True)
    return sorted({n for n in os.fsdecode(r.stdout).split("\0") if n and not n.startswith((APP, TESTS + "flow", TESTS + "page")) and (root / n).is_file()})


def digest(data):
    return hashlib.sha256(data).hexdigest()


class Stamps:
    """The times of the files as the last build saw them. Cargo goes by a file's time, and each run gets a new copy of
    the work, so a file that is as it was is given the time it had, and one that changed the time of now. Only in a copy
    that is thrown away afterwards. They are kept beside what was built."""

    def __init__(self, kept, root=ROOT):
        self.kept, self.root, self.old = kept, root, kept.read("stamps.json", {})
        self.now = {n: digest((root / n).read_bytes()) for n in files_of(root)}
        # build.rs reads this folder whole, so the folders' own times count too.
        news = root / "crates/workroom/src/news"
        for d in [news, *(p for p in news.glob("*") if p.is_dir())]:
            self.now[d.relative_to(root).as_posix()] = digest("\0".join(sorted(p.name for p in d.iterdir())).encode())
        self.changed = [n for n, h in self.now.items() if self.old.get(n, [None])[0] != h]
        self.gone = [n for n in self.old if n not in self.now]

    def only_page(self):
        """Did nothing but the page's built files change since the last build? Then the programs need no building."""
        return bool(self.old) and not self.gone and all(n.startswith(WEB) for n in self.changed)

    def set(self, page_served):
        for name, (was, at) in self.old.items():
            if name in self.now and (self.now[name] == was or page_served):
                os.utime(self.root / name, ns=(at, at))
        if self.old and not page_served:
            for name in self.changed:
                os.utime(self.root / name)
            # A build that is stopped leaves some of these built: until one ends well, they count as changed.
            self.kept.write("stamps.json", {n: v for n, v in self.old.items() if n in self.now and n not in self.changed})

    def built(self):
        self.kept.write("stamps.json", {n: [h, (self.root / n).stat().st_mtime_ns] for n, h in self.now.items()})


class Build:
    """One build of the programs and the unit tests together. `programs` is set as soon as the programs are there, which
    is before the unit tests are linked, and `over` once all of it has ended. Errors and warnings are a line each; all
    cargo said is in `output/build.txt`."""
    PROGRAMS = {"workroom", "workroom-fence"}

    def __init__(self, kept, env, done):
        self.kept, self.out, self.env, self.done = kept, kept.said / "build.txt", env, done
        self.programs, self.over = threading.Event(), threading.Event()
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
                                 cwd=ROOT, env=self.env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=out, **TEXT)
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
                        if not missing:
                            self.built = True
                            self.programs.set()
            self.good = p.wait() == 0
            if not self.good and not self.errors:
                self.errors = {line: line for line in [line for line in said.read().splitlines() if line.strip()][-6:]}
            out.write("\n".join(rendered))
        if self.good:
            self.done()
        elif self.built:
            say_errors("FAILED: the unit tests do not build", self.errors, self.out, self.kept, BUILD_AGAIN)

    def hear(self, said):
        at = next((s for s in said.get("spans", []) if s.get("is_primary")), None)
        line = (f"{at['file_name']}:{at['line_start']}:{at['column_start']}: " if at else "") + said["message"]
        if said["level"] == "error" and not said["message"].startswith("aborting due to"):
            self.errors[line] = said.get("rendered") or line
        elif said["level"] == "warning" and at:
            self.warnings[line] = None
        return said.get("rendered") or ""


# What is built is in here (`target`), with its files' times: at the top of the work, where Workroom keeps it.
BUILT = ".quick-build"
BUILD = "cargo build --offline --locked --workspace"
BUILD_AGAIN = "cargo test --no-run --offline --locked --workspace"
PAGE_AGAIN = f"cd {APP} && npm run build"


def build_env(target):
    return {**os.environ, "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_TARGET_DIR": str(target)}


def build_ahead(root=ROOT):
    """Build all a quick check builds, in the folder it builds in, and run nothing. The exit code."""
    builds = Folder(root / BUILT)
    builds.dir.mkdir(exist_ok=True)
    stamps = Stamps(builds, root)
    stamps.set(False)
    code = subprocess.run(BUILD_AGAIN.split(), cwd=root, env=build_env(builds.dir / "target"), stdin=subprocess.DEVNULL).returncode
    if code == 0:
        stamps.built()
    return code


def say_errors(what, errors, out, kept, again):
    """`errors`: each in a line, with all that was said of it. The first ones whole, then the line of each other."""
    whole = [part for text in list(errors.values())[:3] for part in text.splitlines() if part.strip()]
    lines = [kept.details(whole)] + [f"    {line[:300]}" for line in list(errors)[3:15]]
    more = f"\n    ... and {len(errors) - 15} more" if len(errors) > 15 else ""
    say(f"{what}: {len(errors)} error{'s' if len(errors) != 1 else ''}\n" + "\n".join(line for line in lines if line)
        + f"{more}{kept.whole(out)}\n    to run it again: {again}")


def page_state():
    """The page's source and what was built from it, as one word."""
    of = [p for p in sorted((ROOT / APP).rglob("*")) if "node_modules" not in p.relative_to(ROOT / APP).parts and p.is_file()]
    of += sorted(p for p in (ROOT / WEB).rglob("*") if p.is_file())
    return digest("".join(f"{p.relative_to(ROOT)} {digest(p.read_bytes())}\n" for p in of).encode())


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
    """Build the page from its source: None when that went well, or what to say. Says so when the files in the work were
    not what the source builds, which the check refuses."""
    if kept.read("page.json", None) == page_state():
        return None
    outs = [ROOT / WEB / n for n in ("ui.js", "ui-graph.js", "ui.css", "ui-licences.txt")]
    were = [digest(p.read_bytes()) if p.is_file() else "" for p in outs]
    r = subprocess.run(["npm", "run", "build"], cwd=ROOT / APP, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, **TEXT)
    out = kept.said / "page-build.txt"
    out.write_text(r.stdout)
    if r.returncode:
        lines = [line.strip() for line in r.stdout.splitlines() if re.search("error|✗|refused", line, re.I)]
        return [{line: line for line in lines or r.stdout.splitlines()[-6:]}, out]
    stale = [p.name for p, was in zip(outs, were) if digest(p.read_bytes()) != was]
    if stale:
        return stale
    kept.write("page.json", page_state())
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
        self.lock = threading.Lock()

    def go(self, tell):
        """Run it to its end; how it ended: `ok`, `failed`, `stopped` or `not run`, with `why`. A failure it printed
        counts whatever it ended with. `tell` hears the first failures."""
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
                last, ran = collections.deque(maxlen=3), None
                for line in self.lines(printed):
                    if line.strip():
                        last.append(line.rstrip())
                    if m := self.NOT_RUN.match(line):
                        if m.group(1):
                            self.why = m.group(2).strip() or "it said so itself"
                        else:
                            self.parts.append(line.strip())
                    if m := re.match(r"Ran (\d+) tests? in ", line):
                        ran = int(m.group(1))
                    # Python's unittest ends with 0 also when it skipped all it found.
                    elif ran is not None and (m := self.ALL_FINE.match(line)):
                        skipped = int(m.group(1) or 0)
                        if skipped >= ran:
                            self.why = f"all of its tests were skipped ({skipped})" if skipped else "it holds no test"
                    if "--exact" not in command and (m := re.match(r"test result: \w+\. (\d+) passed", line)):
                        self.passed += int(m.group(1))
                    if self.SAID.match(line) and not self.stopped:
                        self.failed.append(line.strip())
                        self.told += 1
                        if self.told <= 3:
                            tell(self, [line.strip()])
                        elif self.told == 4:
                            tell(self, ["... and more"])
                if self.process.returncode == -signal.SIGKILL and not self.stopped and not self.failed:
                    self.why = "it was killed, as the system does when memory runs out"
                elif self.process.returncode and not self.stopped:
                    bad = True
                    if not self.failed:
                        tell(self, list(last) or [f"it ended with {self.process.returncode} and printed nothing"])
        return "failed" if bad or self.failed else "stopped" if self.stopped else "not run" if self.why else "ok"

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


def commands_of(test, program, made, kept):
    """What to run for a test: commands, each with the folder it runs in."""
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
    # The unit tests that failed last time alone, before all of them.
    return [([m["executable"], "--exact", *again, *left], cwd) for m in of if again] + [([m["executable"], *left], cwd) for m in of]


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
        names = list(dict.fromkeys(line.split()[1] for line in said if line.startswith("test ")))[:8]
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


def run_all(order, commands, env, kept, jobs=JOBS, go_on=GO_ON, late=None):
    """Run the tests of `order`, `jobs` at a time, first to last, and say each failure as it happens. Those of `late`
    ({test: something to wait for}) take their turn once that is there. Returns {test: how it ended}, the runs, and
    {test: why it did not run}."""
    ends, runs, why, began, first = {}, {}, {}, {}, threading.Event()
    lock, room = threading.Condition(), threading.Semaphore(jobs)

    def tell(run, lines):
        say(f"FAILED {run.test}\n" + "\n".join(f"    {line[:600]}" for line in lines) + kept.whole(run.out))
        first.set()

    def one(test):
        # Whatever goes wrong with a test here, it did not run, and is named with why.
        try:
            ends[test] = its_end(test)
        except Exception as e:
            ends[test] = "failed" if test in runs and runs[test].failed else "not run"
            why[test] = f"it could not be run: {e}"
        if ends[test] == "not run":
            say(f"NOT RUN {test}: {why[test]}")

    def its_end(test):
        if late and test in late:
            late[test].wait()
        with room:
            if first.is_set() and time.time() > stop_at():
                return "stopped"
            run = Run(test, commands(test), env, kept.said / f"{re.sub('[^A-Za-z0-9_.-]', '-', test)}.txt")
            with lock:
                runs[test], began[test] = run, time.time()
            if not run.commands:
                why[test] = "there is no program of its tests"
                return "not run"
            end = run.go(tell)
            took = time.time() - began[test]
            if end == "ok":
                # The least it took: a busy machine makes a test slow once, and must not have it left out from then on.
                kept.state["seconds"][test] = min(round(took, 1), kept.state["seconds"].get(test, took))
                say(f"nothing failed in {test} ({took:.0f} s)" + "".join(f"\n    but a part of it was not run: {p[:300]}" for p in run.parts))
            elif end == "failed" and (said := told(run, kept)):
                say(f"what {test} said:\n{said}")
            elif end == "not run":
                why[test] = run.why
            return end

    since = {}

    def stop_at():
        return since.setdefault("at", time.time() + go_on)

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
        if first.is_set() and time.time() > stop_at():
            for run in list(runs.values()):
                if ends.get(run.test) is None:
                    run.stop()
        time.sleep(0.05)
    return ends, runs, why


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

    builds = Folder(ROOT / BUILT) if given else kept
    builds.dir.mkdir(exist_ok=True)
    if given:
        shutil.rmtree(kept.dir / "target", ignore_errors=True)  # where it built before: some GB in a task begun then
    env = {**build_env(builds.dir / "target"), "PYTHONUNBUFFERED": "1"}
    bad = [f"{name}: {because}" for name, because in got.lost.items()]
    for line in bad:
        say(f"FAILED {line}")
    of_page = [p for p in [*changed, *removed] if p.startswith((APP, WEB))]
    no_page = "npm is not here" if not shutil.which("npm") else ""
    said = None
    try:
        if not no_page and not packages(kept, given):
            no_page = "the page's packages are not here (make web-deps)"
        if of_page and not no_page:
            said = build_page(kept)
    except (OSError, subprocess.CalledProcessError) as e:
        no_page = f"npm could not do its work: {e}"
    if of_page and not no_page:
        if said and isinstance(said[0], dict):
            say_errors("the page does not build", *said, kept, PAGE_AGAIN)
            return finish(kept, order, dict.fromkeys(order, "stopped"), {}, ["the page does not build"], why)
        if said:
            bad.append(f"{', '.join(said)} in the work is not what the page's source builds")
            say(f"FAILED {bad[-1]}: run `make web` and keep what it writes. The tests below use the page built now")
        else:
            say("the page builds, and its built files are up to date")
    elif no_page:
        without = {t: no_page for t in order if t in ("types", "web-lib.mjs", "pi-tools.mjs")}
        if of_page:
            without["the page's build"] = no_page
        order = [t for t in order if t not in without]
        why.update(without)
        if without:
            say(f"not run: {', '.join(without)}: {no_page}")

    programs, unit = any(t.startswith(("flow:", "page:")) for t in order), [t for t in order if t.startswith("unit:")]
    build = None
    if programs or unit:
        served = False
        if given:
            stamps = Stamps(builds)
            # The page alone changed: the program is left as it is and reads the page from the work. One test changes the
            # page inside the program, so it needs the program built.
            served = stamps.only_page() and bool(stamps.changed) and "page:updated" not in order
            stamps.set(served)
        if served:
            env["WORKROOM_TEST_WEB_DIR"] = str(ROOT / WEB)
        build = Build(kept, env, stamps.built if given and not served else lambda: None)
        build.programs.wait()
        if build.why:
            # What needs no program still runs.
            say(f"nothing is built: {build.why}")
            why.update({t: build.why for t in order if t.startswith(("flow:", "page:", "unit:"))})
            order = [t for t in order if t not in why]
        elif not build.built:
            say_errors("it does not build", build.errors, build.out, kept, BUILD_AGAIN)
            return finish(kept, order, dict.fromkeys(order, "stopped"), {}, ["it does not build"], why)
        else:
            say("the programs build" + (" (nothing but the page changed, so they were not built again)" if served else ""))
    program = str(builds.dir / "target/debug/workroom")

    def commands(test):
        if test in unit and not build.good:
            raise RuntimeError("the unit tests were not built")
        return commands_of(test, program, build.tests if build else [], kept)

    ends, runs, late_why = run_all(order, commands, env, kept, jobs=JOBS, late={t: build.over for t in unit})
    why.update(late_why)
    if build and not build.why:
        build.over.wait()
        if not build.good and not build.why:
            bad.append(f"the unit tests do not build. To run it again: {BUILD_AGAIN}")
        elif build.warnings:
            say(f"it builds with {len(build.warnings)} warnings, which the check refuses:\n    " + "\n    ".join(line[:300] for line in list(build.warnings)[:4]) + kept.whole(build.out))
    return finish(kept, order, ends, runs, bad, why)


def finish(kept, order, ends, runs, bad, why):
    """Say how it went, keep what the next run needs to know, and give the exit code. Each test of `order` ended as
    fine, failed or stopped, or it did not run; `why` also names what was picked and never came to be tried."""
    by = lambda how: [t for t in order if ends.get(t) == how]
    failed, stopped, fine = by("failed"), by("stopped"), by("ok")
    unrun = {t: why.get(t, "nothing says why") for t in order if t not in failed + stopped + fine}
    unrun.update({t: because for t, because in why.items() if t not in order})
    state = kept.state
    state["failed"] = {**{t: v for t, v in state["failed"].items() if t not in fine}, **{t: runs[t].failed[:50] for t in failed}}
    state["unfinished"] = stopped + [t for t in unrun if t in order]
    kept.write("state.json", state)
    unit = sum(runs[t].passed for t in fine if t.startswith("unit:"))
    others = len([t for t in fine if not t.startswith("unit:")])
    ran = f"{unit + others} tests I ran ({unit} unit tests, {others} other test files)"
    lines = [f"    not run: {t}: {because[:300]}" for t, because in list(unrun.items())[:12]]
    lines += [f"    and not run: {names_of(list(unrun)[12:])}"] if len(unrun) > 12 else []
    lines += [f"    stopped or not started: {names_of(stopped)}"] if stopped else []
    if failed or bad:
        said = [f"    {line}" for line in bad]
        said += [f"    {t}: {(runs[t].failed or ['it did not end well'])[0][:300]}{kept.whole(runs[t].out)}\n        to run it again: {again(t, runs[t])}" for t in failed]
        say("something failed:\n" + "\n".join(said + lines))
        return 1
    if lines:
        say("not all it picked could run:\n" + "\n".join(lines) + (f"\nNo failure in the {ran}" if unit + others else "\nNo test was run"))
        return 2
    if not unit + others:
        say(f"no test was run: {names_of(order) + ' held none' if order else 'all that fits this change was left out, as listed above'}")
        return 2
    say(f"nothing failed in the {ran}. This is not the check: what was left out is listed above")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
