#!/usr/bin/env python3
# seconds: 2
"""`scripts/as_in_a_task.py`: the flow parts and the page tests have no network and no certificate authorities, as a test
that a task's quick check runs has not, unless their own file says that they need them."""
# fits: scripts/as_in_a_task.py scripts/side_by_side.py scripts/quick_check_rules.py crates/workroom/tests/flow.py Makefile

import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
import as_in_a_task
import in_memory
import quick_check
import quick_check_rules

SCRIPT = str(ROOT / "scripts/as_in_a_task.py")
CERTS = "/etc/ssl/certs"
# What a test finds there, in a line.
LOOK = f"""
import os, socket
away = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
try: away.connect(("192.0.2.1", 9)); net = "network"
except OSError: net = "no network"
here = socket.create_server(("127.0.0.1", 0)); socket.create_connection(here.getsockname()).close()
print(net, "authorities" if os.path.exists("{CERTS}") or "SSL_CERT_FILE" in os.environ or "SSL_CERT_DIR" in os.environ else "no authorities", os.getuid(), os.path.exists({SCRIPT!r}))
"""


def can():
    """Whether this place can be made so (a container's root often may not), or is so already."""
    env = {k: v for k, v in os.environ.items() if k != "CI"}
    r = subprocess.run([sys.executable, SCRIPT, "true"], capture_output=True, text=True, env=env)
    return r.returncode == 0 and "run with this computer's network" not in r.stderr


class AsInATask(unittest.TestCase):
    def setUp(self):
        self.addCleanup((folder := tempfile.TemporaryDirectory()).cleanup)
        self.top = pathlib.Path(folder.name)

    def test_a_command_has_the_loopback_alone_no_authorities_and_all_else_as_it_was(self):
        if not can():
            self.assertFalse(os.environ.get("CI"), "CI's machines can")
            self.skipTest("this place cannot make a user namespace")
        r = subprocess.run([sys.executable, SCRIPT, sys.executable, "-c", LOOK], capture_output=True, text=True)
        self.assertEqual(r.stdout.strip(), f"no network no authorities {os.getuid()} True", r.stderr)
        # From inside it finds that nothing is left to do, so a flow part does not start itself again and again.
        r = subprocess.run([sys.executable, SCRIPT, sys.executable, "-c",
                            f"import sys; sys.path.insert(0, {str(ROOT / 'scripts')!r}); import as_in_a_task; print(as_in_a_task.before())"], capture_output=True, text=True)
        self.assertEqual(r.stdout.strip(), "[]", r.stderr)

    def test_authorities_that_a_variable_names_are_not_there_either(self):
        if not can():
            self.skipTest("this place cannot make a user namespace")
        for name in ("SSL_CERT_FILE", "SSL_CERT_DIR"):
            env = {k: v for k, v in os.environ.items() if k not in as_in_a_task.ELSEWHERE} | {name: str(self.top)}
            r = subprocess.run([sys.executable, SCRIPT, sys.executable, "-c", LOOK], capture_output=True, text=True, env=env)
            self.assertEqual(r.stdout.strip(), f"no network no authorities {os.getuid()} True", r.stderr)
            # A place with nothing else of the two is not yet as in a task.
            r = subprocess.run([sys.executable, SCRIPT, "/usr/bin/env", f"{name}={self.top}", sys.executable, SCRIPT, "--is-so"], capture_output=True, text=True)
            self.assertEqual(r.returncode, 1, r.stderr)
            # It is made so by taking the variable away, also where no sandbox can be made, as in an agent's own shell.
            r = subprocess.run([sys.executable, SCRIPT, shutil.which("env"), f"{name}={self.top}", f"PATH={self.only('env')}", "CI=true", sys.executable, SCRIPT,
                                sys.executable, "-c", LOOK], capture_output=True, text=True)
            self.assertEqual(r.stdout.strip(), f"no network no authorities {os.getuid()} True", r.stderr)

    def only(self, program):
        """A folder with one program in it, to be the PATH."""
        (folder := self.top / f"only-{program}").mkdir(exist_ok=True)
        if not (at := folder / program).exists():
            at.symlink_to(shutil.which(program))
        return folder

    def test_git_signs_no_commit_there_whatever_the_persons_settings_say(self):
        if not can() or as_in_a_task.is_so_already():
            self.skipTest("this place makes none")
        (self.top / "config").write_text("[commit]\n\tgpgsign = yes\n[user]\n\tname = T\n")
        for more in ({}, {"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "user.name", "GIT_CONFIG_VALUE_0": "U"}):
            env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")} | {"GIT_CONFIG_GLOBAL": str(self.top / "config")} | more
            asked = lambda key: subprocess.run([sys.executable, SCRIPT, "git", "config", "--get", key], cwd=self.top, capture_output=True, text=True, env=env).stdout.strip()
            self.assertEqual((asked("commit.gpgsign"), asked("user.name")), ("false", "U" if more else "T"))

    def test_a_page_test_runs_so_and_one_that_says_why_not_does_not(self):
        if not can():
            self.skipTest("this place cannot make a user namespace")
        tests = self.top / "crates/workroom/tests"
        tests.mkdir(parents=True)
        for name, line in (("pages-a", ""), ("pages-b", "// needs the network: it asks another computer\n"), ("pages-c", "// needs the network:\n")):
            (tests / f"{name}.mjs").write_text(line)
        r = subprocess.run([sys.executable, str(ROOT / "scripts/side_by_side.py"), "--jobs", "1",
                            *[f"{sys.executable} '{self.look()}' crates/workroom/tests/pages-{n}.mjs" for n in "abc"]], cwd=self.top, capture_output=True, text=True)
        found = dict(zip("abc", [line for line in r.stdout.splitlines() if "authorities" in line and "----" not in line]))
        here = subprocess.run([sys.executable, self.look()], capture_output=True, text=True).stdout.strip()
        so = f"no network no authorities {os.getuid()} True"
        # A line that does not say why is none.
        self.assertEqual(found, {"a": so, "b": here, "c": so}, r.stdout + r.stderr)

    def test_a_flow_part_runs_so_and_a_second_time_with_a_network_where_it_says_so(self):
        if not can():
            self.skipTest("this place cannot make a user namespace")
        tests = self.top / "crates/workroom/tests"
        tests.mkdir(parents=True)
        (self.top / "scripts").symlink_to(ROOT / "scripts")
        here = ROOT / "crates/workroom/tests"
        # The first walk starts a Workroom, and there is none here.
        (tests / "flow.py").write_text((here / "flow.py").read_text().replace("                h.start()\n", ""))
        (tests / "flowlib.py").write_text((here / "flowlib.py").read_text())
        look = f"import subprocess, sys\nfrom flowlib import check\nseen = lambda: subprocess.run([sys.executable, {self.look()!r}], capture_output=True, text=True).stdout.strip()\n"
        (tests / "flow_walk.py").write_text(look + "def flow(h, home, repo):\n    check(True, f'walk: {seen()}')\n")
        (tests / "flow_adding.py").write_text("def adding(*a):\n    pass\n")
        for name, line in (("plain", ""), ("must", "# needs the network: it asks another computer\n"), ("too", "# with a network too: it asks another computer\n")):
            (tests / f"flow_{name}.py").write_text(f"{look}\n\n{line}# seconds: 1\ndef {name}(base, others):\n    check(True, f'{name}: {{seen()}}')\n")
        # What is said above one part holds for no other part of the file.
        with (tests / "flow_must.py").open("a") as f:
            f.write("\n\n# seconds: 1\ndef other(base, others):\n    check(True, f'other: {seen()}')\n")
        so = f"no network no authorities {os.getuid()} True"
        with_one = subprocess.run([sys.executable, self.look()], capture_output=True, text=True).stdout.strip()

        def flow(*words, before=(), ci=""):
            r = subprocess.run([*before, sys.executable, str(tests / "flow.py"), "/bin/true", *words], capture_output=True, text=True,
                               env={**os.environ, "FLOW_FOLDER": str(self.top), "CI": ci})
            return r.returncode, r.stdout + r.stderr

        def run(*words):
            code, said = flow(*words)
            self.assertEqual(code, 0, said)
            return sorted(line[7:] for line in said.splitlines() if line.startswith("ok     "))

        # The place this runs in may have no network itself, as a task's.
        second = [f"too: {with_one}"] if with_one.startswith("network") else []
        self.assertEqual(run("--jobs", "2"), sorted([f"walk: {so}", f"plain: {so}", f"must: {with_one}", f"other: {so}", f"too: {so}", *second]))
        self.assertEqual(run("--only", "plain"), [f"plain: {so}"])
        # What it looks at with a network would be looked at by nobody where there is none: that is said, and fails in CI.
        without = (sys.executable, SCRIPT)
        self.assertEqual(flow("--only", "too with a network", before=without), (1, "FAILED too with a network: this machine has no address but its own loopback\n"))
        code, said = flow("--jobs", "2", before=without)
        self.assertEqual((code, "NOT RUN: too with a network: this machine has no address" in said), (0, True), said)
        code, said = flow("--jobs", "2", before=without, ci="true")
        self.assertEqual((code, "FAILED too with a network" in said), (1, True), said)
        if second:
            self.assertEqual(run("--only", "too with a network"), second)

    def look(self):
        (self.top / "look.py").write_text(LOOK)
        return str(self.top / "look.py")

    def test_a_crates_unit_tests_run_so_and_those_that_look_at_the_network_a_second_time(self):
        if not can():
            self.skipTest("this place cannot make a user namespace")
        here = subprocess.run([sys.executable, self.look()], capture_output=True, text=True).stdout.strip()
        so = f"no network no authorities {os.getuid()} True"

        def run(crate, program, code=0):
            (at := self.top / program).write_text(f"#!/bin/sh\n{sys.executable} '{self.look()}' && echo \"asked for: $*\"; exit {code}\n")
            at.chmod(0o755)
            r = subprocess.run([sys.executable, SCRIPT, "--crate", str(at)], capture_output=True, text=True, env=os.environ | {"CARGO_PKG_NAME": crate})
            self.assertEqual(r.returncode, code, r.stderr)
            return [line for line in r.stdout.splitlines() if not line.startswith("as_in_a_task: ")]

        both = not as_in_a_task.is_so_already()
        names = " ".join(as_in_a_task.BOTH_WAYS["workroom"])
        self.assertEqual(run("ledger", "ledger-0123456789abcdef"), [so, "asked for: "])
        self.assertEqual(run("fence", "network-0123456789abcdef"), [here, "asked for: "])
        self.assertEqual(run("proxy", "proxy-0123456789abcdef"), [so, "asked for: "] + [here, "asked for: "] * both)
        self.assertEqual(run("workroom", "workroom-0123456789abcdef"), [so, "asked for: "] + [here, f"asked for: {names}"] * both)
        self.assertEqual(run("workroom", "wall-0123456789abcdef"), [so, "asked for: "])
        # The files of the many tests of `workroom` are in memory, where there is some, and gone afterwards.
        (at := self.top / "workroom-0123456789abcdef").write_text('#!/bin/sh\necho "files: $TMPDIR"; : > "$TMPDIR/left"\n')
        r = subprocess.run([sys.executable, SCRIPT, "--crate", str(at)], capture_output=True, text=True, env=os.environ | {"CARGO_PKG_NAME": "workroom", "TMPDIR": str(self.top)})
        files = pathlib.Path(r.stdout.split("files: ")[1].splitlines()[0])
        with in_memory.folder() as memory:
            self.assertEqual((files.parent, files.exists()) if memory else files, (pathlib.Path(in_memory.MEMORY), False) if memory else self.top)
        # One that failed is not hidden by a second run that holds.
        self.assertEqual(run("proxy", "proxy-0123456789abcdef", code=101), [so, "asked for: "])
        run("proxy", "proxy-0123456789abcdef")
        # With authorities and no network, the second run would look at nothing more: that is said, and fails in CI.
        for ci, code, word in (("true", 1, "FAILED"), ("", 0, "NOT RUN")):
            r = subprocess.run([sys.executable, SCRIPT, "/usr/bin/env", f"SSL_CERT_DIR={self.top}", f"CI={ci}", "CARGO_PKG_NAME=proxy", sys.executable, SCRIPT,
                                "--crate", str(self.top / "proxy-0123456789abcdef")], capture_output=True, text=True)
            self.assertEqual((r.returncode, r.stdout.count("asked for"), f"{word}: proxy once more" in r.stdout), (code, 1, True), r.stdout + r.stderr)

    def test_every_unit_test_that_looks_for_an_address_runs_both_ways(self):
        for crate in sorted((ROOT / "crates").iterdir()):
            words = as_in_a_task.BOTH_WAYS.get(crate.name)
            if crate.name == as_in_a_task.AS_THEY_ARE or words == []:
                continue
            looking, tests = [], []
            for file in crate.glob("**/*.rs"):
                tests += re.findall(r"^ *#\[test\]\n(?: *#\[.*\n)* *fn (\w+)", file.read_text(), re.M)
                # A function's text goes from its name to the next one's.
                for name, text in re.findall(r"^ *(?:pub(?:\([^)]*\))? )?fn (\w+)(.*?)(?=^ *(?:pub(?:\([^)]*\))? )?fn |\Z)", file.read_text(), re.M | re.S):
                    if '"192.0.2.1:9"' in text:
                        looking.append(name)
            self.assertEqual([n for n in looking if not any(w in n for w in words or [])], [], crate.name)
            # The one that looks is a test itself, not something a test calls, and the words still name one: they would
            # otherwise pick no test, and a run of none holds.
            self.assertEqual([n for n in looking if n not in tests], [], crate.name)
            self.assertEqual([w for w in words or [] if not any(w in n for n in looking)], [], crate.name)

    def test_in_ci_a_test_does_not_run_with_a_network_unsaid(self):
        if as_in_a_task.is_so_already():
            self.skipTest("this place is so already")
        for ci, code in (("true", 1), ("", 0)):
            r = subprocess.run([sys.executable, SCRIPT, "/bin/echo", "it ran"], capture_output=True, text=True, env={"PATH": str(self.top), "CI": ci})
            self.assertEqual((r.returncode, "it ran" in r.stdout), (code, not code), r.stderr)
            self.assertIn("bubblewrap is not installed", r.stderr)

    def test_a_test_the_quick_check_leaves_out_for_its_place_says_so_in_its_own_file(self):
        files = quick_check.test_files(ROOT)
        for test, (there, _) in quick_check_rules.NEEDS.items():
            if there == CERTS:
                self.assertTrue(as_in_a_task.needs_the_network(files[test], test.split(":")[1]), test)


if __name__ == "__main__":
    unittest.main()
