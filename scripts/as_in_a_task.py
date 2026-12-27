#!/usr/bin/env python3
"""Run a test with what a task's sandbox has: no network but this computer's own loopback, and no list of certificate
authorities.

CI's machines have both, and a task that Workroom runs on this repository has neither. A test that needed one passed in
CI, went into main, and then sent back every task whose quick check picked it, for a fault that was not the task's. So the
flow parts and the page tests run like this wherever they run (flow.py, side_by_side.py), and such a test fails before it is in.

A test should do without: it brings an authority of its own (`WORKROOM_EXTRA_ROOTS`) and talks to 127.0.0.1. One that cannot
says so in its own file, above the test, in a line `# needs the network: WHY` (`//` in a page test). It then runs as it is, and
is left out of a task's quick check, or has its failure excused there (NEEDS and LACKS, quick_check_rules.py). A flow part
that holds without one, and looks at something more where there is one, says `# with a network too: WHAT`: it runs both ways.

It takes bubblewrap, as Workroom's own sandbox does. Everything else is as it was: the files, the user, the processes. Where
the person's git signs each commit, it does not for the tests: what signs may be on another computer.

usage: as_in_a_task.py COMMAND...     such as: as_in_a_task.py node crates/workroom/tests/pages-goals.mjs target/debug/workroom
       as_in_a_task.py --crate PROGRAM...    what `make rust` has cargo run each program of unit tests by
"""
import contextlib, functools, os, re, shutil, socket, subprocess, sys

import in_memory

NEEDS = re.compile(r"^(?:#|//) needs the network: \S.*$", re.M)
TOO = re.compile(r"^# with a network too: \S.*$", re.M)
# Where a Linux system keeps its certificate authorities, and what names another place for them (crates/proxy/src/keyed.rs).
AUTHORITIES = ("/etc/ssl", "/etc/pki")
ELSEWHERE = ("SSL_CERT_FILE", "SSL_CERT_DIR")


def said_of(path, part):
    """What the file `path` says: all of it for a page test, for a flow part the comment lines right above it."""
    with open(path, errors="replace") as f:
        text = f.read()
    if part is None:
        return text
    above = re.search(rf"^((?:#.*\n)+)def {re.escape(part)}\(", text, re.M)
    return above[1] if above else ""


def needs_the_network(path, part=None):
    """Whether the test in the file `path` says that it needs one."""
    return bool(NEEDS.search(said_of(path, part)))


def looks_at_the_network_too(path, part):
    """Whether a flow part says that it looks at something more where there is one."""
    return bool(TOO.search(said_of(path, part)))


def has_a_network():
    """Whether this place has more than its own loopback."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
        try:
            s.connect(("192.0.2.1", 9))  # an address nobody has; nothing is sent
        except OSError:
            return False
    return True


def unsigned():
    """The words that have git sign no commit, where the person's settings say that it does."""
    asked = subprocess.run(["git", "config", "--type=bool", "--get", "commit.gpgsign"], capture_output=True, text=True) if shutil.which("git") else None
    if not asked or asked.stdout.strip() != "true":
        return []
    n = int(os.environ.get("GIT_CONFIG_COUNT") or 0)
    return ["--setenv", "GIT_CONFIG_COUNT", str(n + 1), "--setenv", f"GIT_CONFIG_KEY_{n}", "commit.gpgsign", "--setenv", f"GIT_CONFIG_VALUE_{n}", "false"]


def is_so_already():
    """Whether this place has neither, as in a task."""
    return not any(name in os.environ for name in ELSEWHERE) and is_so_but_for_a_variable()


def is_so_but_for_a_variable():
    """Whether this place has no network and no such folder, whatever a variable names."""
    if any(os.path.exists(f"{folder}/{inside}") for folder, inside in (("/etc/ssl", "certs"), ("/etc/pki", "tls"), ("/etc/pki", "ca-trust"))):
        return False
    return not has_a_network()


@functools.cache
def before():
    """The words to put before a command, or none where the place is so already or cannot be made so. In CI that it cannot
    be made so is a failure: the tests would pass there and prove less than they say."""
    if is_so_already():
        return []
    if is_so_but_for_a_variable():
        # An agent's own shell may be such a place, and no sandbox can be made in it.
        return ["env", *(word for name in ELSEWHERE for word in ("-u", name))]
    words = ["bwrap", "--dev-bind", "/", "/", "--unshare-user", "--unshare-net"]
    for folder in AUTHORITIES:
        if os.path.isdir(folder):
            words += ["--tmpfs", folder]
    for name in ELSEWHERE:
        words += ["--unsetenv", name]
    words += unsigned()
    why = "bubblewrap is not installed"
    if shutil.which("bwrap"):
        # It looks around in there: what starts itself again so (flow.py) must find that nothing is left to do.
        tried = subprocess.run([*words, "--", sys.executable, os.path.abspath(__file__), "--is-so"], capture_output=True, text=True)
        if tried.returncode == 0:
            return [*words, "--"]
        why = tried.stderr.strip() or "bubblewrap leaves a network or certificate authorities"
    if os.environ.get("CI"):
        raise SystemExit(f"as_in_a_task: FAILED: a test cannot be run without a network here: {why}")
    print(f"as_in_a_task: run with this computer's network and certificate authorities, which a task does not have: {why}", file=sys.stderr)
    return []


# The crate whose unit tests run as they are: they start sandboxes themselves and judge them from outside.
AS_THEY_ARE = "fence"
# Unit tests that look at something more where this computer has an address on its network, so they run both ways: of these
# programs all (no words), or those with these words in their name.
BOTH_WAYS = {"proxy": [], "workroom": ["on_this_machines_network_address"]}


def unit_tests(command, crate):
    """Run one program of a crate's unit tests. Returns its exit code."""
    words = [] if crate == AS_THEY_ARE else before()
    program = re.sub(r"-[0-9a-f]{16}$", "", os.path.basename(command[0]))
    with in_memory.folder() if program == in_memory.CRATE else contextlib.nullcontext() as memory:
        code = subprocess.run([*words, *command], env=in_memory.env(os.environ, memory)).returncode
    if code or not words or program not in BOTH_WAYS:
        return code
    if not has_a_network():
        # What they look at there would be looked at in neither run.
        print(f"as_in_a_task: {'FAILED' if os.environ.get('CI') else 'NOT RUN'}: {program} once more, with a network: this computer has none", flush=True)
        return int(bool(os.environ.get("CI")))
    print(f"as_in_a_task: {program} once more, with a network", flush=True)
    return subprocess.run([*command, *BOTH_WAYS[program]]).returncode


if __name__ == "__main__":
    if sys.argv[1:2] == ["--crate"]:
        sys.exit(unit_tests(sys.argv[2:], os.environ["CARGO_PKG_NAME"]))
    if not sys.argv[1:]:
        sys.exit(__doc__.strip())
    if sys.argv[1:] == ["--is-so"]:
        sys.exit(not is_so_already())
    os.execvp((command := [*before(), *sys.argv[1:]])[0], command)
