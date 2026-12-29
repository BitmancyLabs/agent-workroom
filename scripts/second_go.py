"""Which tests CI may run once more after they failed, and how it says that one passed only then.

A test that fails by chance threw whole changes out of the merge queue, each with 20 to 40 minutes of everybody's
waiting behind it. So where CI says `SECOND_GO=flow` or `page`, flow.py or side_by_side.py (for the page tests) runs what
failed once more, alone, at the end of the same job. A test that fails again fails the job, as ever. One that passes does
not, and the run's page then carries a warning that names it: a fault to repair, in the test or in Workroom.

No second go, so the job fails at once:
- where more than MOST tests of a job failed: that is no chance;
- for a test of the sandbox, of sign-in and keys, or of what an agent or a person may do (GUARDED, and what is in ALSO);
- for a check whose own words speak of such a thing (WORDS), in whatever test it stands, except for a flow check whose
  whole sentence stands for that part in scripts/second_go_read.txt (read and not about such a thing; whoever read the
  check may add a line there, with the second reader looking at each new line), and Workroom's own `Out of the sandbox`
  note with `0 left out` in a check's detail;
- for a test whose file, or anything it is made with, the change itself alters: a new test that fails now and then is not
  let in;
- where any of this cannot be told.
Nowhere else is anything run twice: not on a developer's computer, not in the quick check, and no unit test. Those rarely
fail by chance, and hundreds of them are about permissions with nothing that tells which.
"""
import fnmatch, functools, json, os, pathlib, re, subprocess
import quick_check

ROOT = pathlib.Path(__file__).resolve().parents[1]
MOST = 3
SRC, ENGINE, APP = "crates/workroom/src/", "crates/workroom/src/engine/", "crates/workroom/web-app/src/"

# The files whose tests get no second go. Which tests those are is read from what fits a file (quick_check.py): the lines
# `# fits:` of the tests, quick_check_rules.py, and a file and a test of the same name.
GUARDED = [
    # The sandbox and the network out of it.
    "crates/fence/*", "crates/proxy/*", "crates/agent/src/wall.rs", "crates/agent/src/guards.rs", "crates/settings/src/sandbox_off.rs",
    SRC + "sandbox_tools.rs", SRC + "machine_checks.rs", ENGINE + "no_sandbox.rs", ENGINE + "scratch.rs",
    # Who is let in, and with which key or sign-in.
    "crates/signin/*", "crates/agent/src/keys.rs", SRC + "password.rs", SRC + "signins.rs", SRC + "people.rs", SRC + "keys*", SRC + "hooks.rs",
    SRC + "https*", SRC + "api/gate.rs", SRC + "api/secure.rs", SRC + "api/apart.rs", SRC + "api/place.rs", SRC + "api/key_notice.rs", SRC + "web/sign_in.rs", "crates/workroom/web/signin.*", ENGINE + "account_keys.rs",
    ENGINE + "copilot_login.rs", ENGINE + "key_sent.rs", ENGINE + "services/key.rs", ENGINE + "services/connect.rs",
    APP + "shell/SignIn.tsx", APP + "lib/signin.ts", APP + "views/settings/SigningIn.tsx", APP + "views/settings/BackupCode.tsx",
    # What an agent may do, what it reaches, and what the person accepted.
    "crates/agent/src/rules/*", "crates/agent/src/mcp.rs", SRC + "consent/*", ENGINE + "gate.rs", ENGINE + "access.rs", ENGINE + "allowed.rs",
    ENGINE + "asking.rs", ENGINE + "lapses.rs", ENGINE + "reach.rs", ENGINE + "shares.rs", ENGINE + "placing.rs", ENGINE + "before_start.rs",
    ENGINE + "git_view.rs", ENGINE + "setup.rs",
]
# What a check that failed says when it is about who may do or see what. Too many get none by it rather than too few.
WORDS = re.compile(r"sandbox|fence|sign[-_ ]?(?:ed[-_ ])?(?:in|out)|sign(?:s|ed|ature)|log(?:ged)?[-_ ]?in|passwords?|tokens?|secrets?|keys?|permi|"
                   r"\ballow|_allow|refus|forbid|may[-_ ]not|must[-_ ]not|cannot|private|owner|person's id|no agent|whose|other organi|other_org|"
                   r"wall|escape|outside|hidden|leak|network|proxy|never|"
                   r"read[-_ ]only|only[-_ ]reads|no[-_ ]link|(?:\b|_)may(?:\b|_)|approv|(?:\b|_)asks?(?:\b|_)|without a yes|has[-_ ]no[-_ ]|"
                   r"content rules|violates", re.I)
# Tests of the same things that no line ties to such a file.
ALSO = set("""page.mjs page:agent-notes page:leads flow:walk flow:acp_flow flow:agent_notes flow:agent_notes_cut flow:agent_notes_kinds
    flow:agent_notes_unended flow:agent_notes_whole flow:aside flow:backups flow:first_install flow:git_view flow:hermes_flow flow:lead_choices flow:model_chat
    flow:orgs flow:own_words flow:own_words_alone flow:own_words_between flow:past_task
    flow:pi_flow flow:renewal flow:same_files flow:step_options flow:task_setup flow:team_project flow:venv_links page:allow-line page:ask-card
    page:commands page:drafts page:needs page:own-words page:own-words-alone page:own-words-waits page:orgs page:plan page:task-setup page:team page:team-project page:trial page:triggers""".split())


def asked(kind):
    """Whether this run gives tests of a kind a second go: `flow` or `page`. One kind a job, so that no test that
    starts one of the runners itself gets one with it."""
    return os.environ.get("SECOND_GO") == kind


@functools.cache
def files(root):
    """The files under `crates/`, as git has them."""
    said = subprocess.run(["git", "-C", root, "ls-files", "-z", "crates"], capture_output=True, text=True, check=True).stdout
    return [f for f in said.split("\0") if f]


def is_guarded(path):
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in GUARDED)


@functools.cache
def guarded_tests(root=ROOT):
    """The flow parts and page tests that get no second go."""
    tests = quick_check.all_tests(root)
    found = set(ALSO)
    for path in filter(is_guarded, files(root)):
        found.update(quick_check.same_name(path, tests), quick_check.ruled(path, root)[0])
    return found


def git(root, *words):
    return subprocess.run(["git", "-C", root, *words], capture_output=True, text=True, timeout=60)


@functools.cache
def base(root=ROOT):
    """The commit the change is set against: in the merge queue the group before it, on main what main was before the
    push, elsewhere main, as far as the change has it. None where it cannot be had."""
    commit = lambda name: git(root, "rev-parse", "-q", "--verify", f"{name}^{{commit}}").stdout.strip()
    try:
        with open(os.environ["GITHUB_EVENT_PATH"]) as f:
            event = json.load(f)
        known = event["before"] if event.get("ref") == "refs/heads/main" else event.get("merge_group", {}).get("base_sha")
        # Most jobs have the newest commit alone, and then the base alone is fetched too.
        found = commit(known or "refs/remotes/origin/main")
        if not found and git(root, "fetch", "-q", "--depth=1", "origin", known or "refs/heads/main").returncode == 0:
            found = commit("FETCH_HEAD")
        if not found:
            return None
        shared = lambda: git(root, "merge-base", found, "HEAD").stdout.strip()
        if known:
            return shared() or found
        # A branch that is behind main shares an older commit with it: set against main's newest, all that main got since
        # would count as the change's own. So the history of both is fetched, further back only where that did not reach.
        for depth in () if shared() else (30, 300):
            git(root, "fetch", "-q", f"--depth={depth}", "origin", found, git(root, "rev-parse", "HEAD").stdout.strip())
            if shared():
                break
        return shared() or None
    except (KeyError, OSError, ValueError, subprocess.TimeoutExpired):
        return None


TESTS = "crates/workroom/tests/"


@functools.cache
def altered(root=ROOT):
    """The files that the change adds, alters or takes away; None where that cannot be told."""
    if (since := base(root)) is None:
        return None
    said = git(root, "diff", "--name-only", "--no-renames", "-z", since, "HEAD")
    return {f for f in said.stdout.split("\0") if f} if said.returncode == 0 else None


RUNNERS = ("scripts/second_go.py", "scripts/as_in_a_task.py", "scripts/side_by_side.py", "scripts/flowparts.py")


def is_shared(path):
    """Whether a file is one that all flow parts or page tests are made with: a helper of theirs, or what runs them."""
    name = path[len(TESTS):]
    if not path.startswith(TESTS) or name.endswith(".rs"):
        return path in RUNNERS
    return not re.match(r"flow_|pages-|page\.mjs$", name)


@functools.cache
def made_with(path):
    """The Python files beside it that the flow part in the file `path` runs with: what flow.py and the part import,
    and what those import in turn. A part takes a class or a function from another one here and there."""
    here = {f.stem: f for f in (ROOT / TESTS).glob("*.py")}
    found, ahead = set(), [pathlib.Path(path).stem, "flow"]
    while ahead:
        if (name := ahead.pop()) in here and name not in found:
            found.add(name)
            for line in re.findall(r"^\s*(?:from|import)\s+(.*)", here[name].read_text(errors="replace"), re.M):
                ahead += re.findall(r"\w+", line)
    return {f"{TESTS}{name}.py" for name in found}


def new(path):
    """Why a test in the file `path` counts as one of the change's own; empty when it does not."""
    if altered() is None:
        return "what the change alters cannot be told"
    if path in altered():
        return "the change alters this test's file"
    if any(map(is_shared, altered())):
        return "the change alters what the tests share"
    return "the change alters a part that this test takes something from" if path.endswith(".py") and altered() & made_with(path) else ""


# Workroom's note after a turn (turn/keep_work.rs, turn/keep_parts.rs), only with numbers and 0 left out.
# The folder's name is kept so a sensitive word inside it still refuses.
TAKEBACK = re.compile(r"\bOut of the sandbox(?:, in ([^:\r\n]+))?: \d+ files written, \d+ removed, 0 left out\.")


@functools.cache
def read_list(root=ROOT):
    """The `(test, sentence)` pairs in scripts/second_go_read.txt that were read and are not about permissions."""
    try:
        lines = (root / "scripts/second_go_read.txt").read_text(encoding="utf-8").splitlines()
    except OSError:
        return frozenset()
    return frozenset(tuple(line.split(" | ", 1)) for line in lines if line and not line.startswith("#") and " | " in line)


def speaks_of_it(test, line, read):
    """Whether a failed check's line may be about the sandbox, sign-in or permissions."""
    sentence, has_detail, detail = line.partition("  [")
    if (test, sentence) in read:
        return False
    return bool(WORDS.search(sentence) or (has_detail and WORDS.search(TAKEBACK.sub(lambda m: m.group(1) or "", detail))))


def refused(test, path, said):
    """Why a flow part (`flow:NAME`) or a page test (`page:NAME`, `page.mjs`) in the file `path` gets no second go;
    empty when it gets one. `said` is what its failed checks said."""
    if test in guarded_tests():
        return "it tests the sandbox, sign-in or permissions"
    read = read_list()
    if any(speaks_of_it(test, line, read) for line in said):
        return "what failed may be about the sandbox, sign-in or permissions"
    return new(path)


def may(kind, failed, why_not):
    """The tests that get a second go: all that failed or none, since one that gets none fails the job anyway.
    `why_not` says for each why it gets none."""
    if not asked(kind) or not failed:
        return []
    if len(failed) > MOST:
        print(f"second go: none, {len(failed)} tests failed", flush=True)
        return []
    reasons = {test: why_not(test) for test in failed}
    for test, why in reasons.items():
        print(f"second go: {test} gets " + (f"none: {why}" if why else "one"), flush=True)
    return [] if any(reasons.values()) else list(failed)


def tell(test, said):
    """Say on the run's page that `test` passed only the second time; `said` is what it said the first time."""
    said = " ".join(said.split())[:500] or "it did not say why"
    text = f"{test} failed and then passed, with nothing changed. A fault to repair, in the test or in Workroom. The first time: {said}"
    escaped = text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
    print(f"::warning title=Passed only the second time: {test.replace(':', ' ').replace(',', ' ')}::{escaped}", flush=True)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a") as f:
            f.write(f"- Passed only the second time: `{text.replace('`', ' ')}`\n")
