"""Tests for scripts/build_page.sh: which Node.js it takes, that one it downloads is checked before anything of it is
used, and that the page is built only when its source is newer. Stand-ins for curl, npm and node; nothing is downloaded."""
import hashlib
import io
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests/install"))
from test_install_sh import OWN_GROUP, stand_in_getent  # noqa: E402
SCRIPT = ROOT / "scripts/build_page.sh"

NPM = """#!/bin/sh
echo "npm $*" >> "$CALLS"
case "$1" in
  ci) rm -rf node_modules; mkdir node_modules ;;
  run) cd .. && for f in ui.js ui-pages.js ui-graph.js ui.css ui-licences.txt; do echo built > "web/$f"; done
       if [ -n "${FAILS:-}" ]; then echo bu > web/ui.js; exit 1; fi
       find web-app web/design web/ui.js web/ui-pages.js web/ui-graph.js web/ui.css web/ui-licences.txt -name node_modules -prune -o -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum > web/ui-source.txt ;;
esac
"""
NODE = '#!/bin/sh\necho "node $0" >> "$CALLS"\necho "%s"\n'
# What the real one is asked for is written down; ARCHIVE is what comes.
CURL = """#!/bin/sh
echo "curl $*" >> "$CALLS"
while [ $# -gt 0 ]; do if [ "$1" = -o ]; then cp "$ARCHIVE" "$2"; fi; shift; done
"""
# Asked of what was run, line by line: the word alone is now and then in the random name of a test's folder.
NPM_RAN = r"(?m)^(the )?npm "
MACHINES = {"x86_64": "x64", "aarch64": "arm64"}


def program(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(0o755)


class TestBuildPage(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        t = pathlib.Path(tmp.name)
        self.repo, self.bin, self.cache, self.calls = t / "repo", t / "bin", t / "cache", t / "calls"
        self.web = self.repo / "crates/workroom/web"
        self.app = self.repo / "crates/workroom/web-app"
        (self.app / "src").mkdir(parents=True)
        (self.web / "design").mkdir(parents=True)
        (self.app / "package-lock.json").write_text("{}\n")
        (self.app / "src/main.ts").write_text("one\n")
        (self.web / "design/theme.css").write_text("theme\n")
        self.version = re.search(r"^NODE=(\S+)$", SCRIPT.read_text(), re.M)[1]
        # First on PATH, so that no Node.js of this machine is found: one that does not start, until a test puts one there.
        program(self.bin / "node", "#!/bin/sh\nexit 127\n")
        program(self.bin / "npm", "#!/bin/sh\necho \"the npm of no Node.js $*\" >> \"$CALLS\"\nexit 127\n")
        program(self.bin / "curl", CURL)
        self.machine("x86_64")

    def machine(self, name):
        program(self.bin / "uname", f"#!/bin/sh\necho {name}\n")

    def archive(self, machine, ours=True):
        """An archive as nodejs.org's, with the stand-ins in it; with `ours` the script expects its sum."""
        name, out = f"node-{self.version}-linux-{MACHINES[machine]}", self.repo / "node.tar.gz"
        with tarfile.open(out, "w:gz") as tar:
            for tool, text in (("node", NODE % self.version), ("npm", NPM)):
                info = tarfile.TarInfo(f"{name}/bin/{tool}")
                info.size, info.mode, info.uid, info.gid = len(text.encode()), 0o775, 1001, 1001  # someone else's
                tar.addfile(info, io.BytesIO(text.encode()))
        text = SCRIPT.read_text()
        if ours:
            text, n = re.subn(rf"^NODE_{machine}=\w+$", f"NODE_{machine}={hashlib.sha256(out.read_bytes()).hexdigest()}", text, flags=re.M)
            self.assertEqual(n, 1)
        program(self.repo / "scripts/build_page.sh", text)
        return out

    def run_script(self, *args, **env):
        self.calls.write_text("")
        if not (self.repo / "scripts/build_page.sh").exists():
            program(self.repo / "scripts/build_page.sh", SCRIPT.read_text())
        r = subprocess.run([str(self.repo / "scripts/build_page.sh"), *args], capture_output=True, text=True, timeout=60,
                           env={"PATH": f"{self.bin}:{os.environ['PATH']}", "HOME": str(self.repo), "XDG_CACHE_HOME": str(self.cache),
                                "CALLS": str(self.calls), "ARCHIVE": str(self.repo / "node.tar.gz"), **env})
        return r, self.calls.read_text()

    def on_path(self, version):
        program(self.bin / "node", NODE % version)
        program(self.bin / "npm", NPM)

    def test_a_fitting_node_that_is_here_is_used_and_nothing_is_downloaded(self):
        for version in ("v22.12.0", "v24.1.0"):
            self.on_path(version)
            (self.web / "ui.js").unlink(missing_ok=True)
            r, calls = self.run_script()
            self.assertEqual(r.returncode, 0, r.stderr)
            self.assertNotIn("curl", calls)
            self.assertIn("npm run build", calls)
            self.assertFalse(self.cache.exists())

    def test_with_no_node_or_one_too_old_the_pinned_one_is_downloaded_once_for_each_kind_of_computer(self):
        for machine, theirs in MACHINES.items():
            for old in (None, "v22.11.0", "v20.19.0", "not a version"):
                with self.subTest(machine=machine, old=old):
                    self.machine(machine)
                    self.archive(machine)
                    shutil.rmtree(self.cache, ignore_errors=True)
                    if old:
                        self.on_path(old)
                    (self.web / "ui.js").unlink(missing_ok=True)
                    r, calls = self.run_script()
                    self.assertEqual(r.returncode, 0, r.stderr)
                    name = f"node-{self.version}-linux-{theirs}"
                    self.assertIn(f"https://nodejs.org/dist/{self.version}/{name}.tar.gz", calls)
                    self.assertIn("--proto =https --proto-redir =https", calls)
                    self.assertEqual([p.name for p in self.cache.glob("workroom/*")], [name], "nothing else is left there")
                    self.assertEqual(list(self.cache.glob("workroom/.node.*")), [])
                    (self.web / "ui.js").unlink()
                    r, calls = self.run_script()
                    self.assertEqual(r.returncode, 0, r.stderr)
                    self.assertNotIn("curl", calls, "the kept one is used")

    def test_nobody_else_can_write_in_the_node_that_is_kept(self):
        self.archive("x86_64")
        was = os.umask(0)
        try:
            r, _ = self.run_script("--packages")
        finally:
            os.umask(was)
        self.assertEqual(r.returncode, 0, r.stderr)
        kept = list(self.cache.rglob("*"))
        self.assertTrue(kept)
        self.assertEqual([p for p in [self.cache, *kept] if p.stat().st_mode & 0o022], [])
        self.assertEqual({p.stat().st_uid for p in kept}, {os.getuid()})

    def test_a_kept_node_that_others_could_have_put_there_is_not_run(self):
        self.archive("x86_64")
        self.run_script("--packages")
        name = f"node-{self.version}-linux-x64"
        for folder in (self.cache / "workroom", self.cache / "workroom" / name):
            folder.chmod(0o777)
            r, calls = self.run_script("--packages")
            self.assertEqual(r.returncode, 1)
            self.assertIn("others can write in", r.stderr)
            self.assertIn(f'chmod go-w "{folder}"', r.stderr)
            self.assertNotRegex(calls, NPM_RAN)
            folder.chmod(0o755)
        self.assertEqual(self.run_script("--packages")[0].returncode, 0)

    def test_a_cache_only_the_persons_own_group_can_write_in_is_taken(self):
        self.archive("x86_64")
        (self.cache / "workroom").mkdir(parents=True)
        (self.cache / "workroom").chmod(0o775)
        for case, (users, groups, own) in OWN_GROUP.items():
            with self.subTest(case):
                stand_in_getent(self.bin, users, groups)
                r, calls = self.run_script("--packages")
                self.assertEqual(r.returncode == 0, own, r.stderr)
                self.assertEqual("others can write in" in r.stderr, not own)
                (self.assertRegex if own else self.assertNotRegex)(calls + r.stdout, r"npm ci")

    def test_the_install_script_holds_the_same_rule_for_the_persons_own_group(self):
        # Two copies on purpose: install.sh is piped into sh, and has nothing beside it.
        rules = [re.findall(r"(?ms)^(?:own_group|our_folder)\(\) \{.*?^\}$", p.read_text()) for p in (SCRIPT, ROOT / "scripts/install.sh")]
        self.assertEqual(len(rules[0]), 2)
        self.assertEqual(rules[0], rules[1])

    def test_only_an_https_address_and_a_whole_cache_path_are_taken(self):
        self.archive("x86_64")
        r, calls = self.run_script(WORKROOM_NODE_URL="http://example.invalid/dist")
        self.assertEqual(r.returncode, 1)
        self.assertIn("only downloaded over https", r.stderr)
        self.assertNotIn("curl", calls)
        r, _ = self.run_script(XDG_CACHE_HOME="cache-here")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertTrue((self.repo / ".cache/workroom").is_dir())
        (self.web / "ui.js").unlink()
        r, _ = self.run_script(XDG_CACHE_HOME="", HOME="home-here")
        self.assertIn("no folder to keep Node.js in", r.stderr)

    def test_git_does_not_keep_the_built_files(self):
        built = [f"crates/workroom/web/{f}" for f in ("ui.js", "ui-pages.js", "ui-graph.js", "ui.css", "ui-licences.txt", "ui-source.txt")]
        r = subprocess.run(["git", "ls-files", "--", *built], cwd=ROOT, capture_output=True, text=True)
        if r.returncode:
            self.skipTest("this is no clone")
        self.assertEqual(r.stdout, "", "a merge put them back: git rm --cached them (AGENTS.md, merge_main.sh)")

    def test_a_download_with_another_sum_is_not_unpacked_or_run(self):
        for machine in MACHINES:
            self.machine(machine)
            self.archive(machine, ours=False)
            r, calls = self.run_script()
            self.assertEqual(r.returncode, 1)
            self.assertIn("is not the one expected", r.stderr)
            self.assertIn("curl", calls)
            self.assertNotIn("node ", calls.replace("node-", ""))
            self.assertNotRegex(calls, NPM_RAN)
            self.assertEqual([p for p in self.cache.rglob("*") if p.is_file()], [])
            self.assertFalse((self.web / "ui.js").exists())

    def test_another_kind_of_computer_is_told_what_to_install(self):
        self.machine("riscv64")
        r, calls = self.run_script()
        self.assertEqual(r.returncode, 1)
        self.assertIn("Install Node.js 22.12 or newer", r.stderr)
        self.assertNotIn("curl", calls)

    def test_every_kind_of_computer_the_install_script_knows_has_a_sum(self):
        known = re.findall(r"(?m)^[\w |]+\) ARCH=(\w+) ;;$", (ROOT / "scripts/install.sh").read_text())
        self.assertEqual(sorted(known), sorted(MACHINES))
        for machine in known:
            self.assertRegex(SCRIPT.read_text(), rf"(?m)^NODE_{machine}=[0-9a-f]{{64}}$")

    def test_it_builds_again_only_when_the_source_or_a_built_file_changed(self):
        self.on_path("v22.12.0")
        self.assertEqual(self.run_script("--fresh")[0].returncode, 1)
        self.assertIn("npm run build", self.run_script()[1])
        self.assertEqual(self.run_script("--fresh")[0].returncode, 0)
        self.assertNotRegex(self.run_script()[1], NPM_RAN)
        for change in (lambda: (self.app / "src/main.ts").write_text("two\n"), lambda: (self.app / "src/new.ts").write_text("new\n"),
                       lambda: (self.app / "src/new.ts").unlink(), lambda: (self.web / "design/theme.css").write_text("two\n"),
                       lambda: (self.web / "ui-graph.js").unlink(), lambda: (self.web / "ui.css").write_text("by hand\n")):
            change()
            self.assertEqual(self.run_script("--fresh")[0].returncode, 1)
            self.assertIn("npm run build", self.run_script()[1])

    def test_no_package_may_run_a_script_of_its_own(self):
        self.on_path("v22.12.0")
        self.assertIn("npm ci --ignore-scripts", self.run_script("--packages")[1])

    def test_a_build_that_fails_is_said(self):
        self.on_path("v22.12.0")
        r, _ = self.run_script(FAILS="yes")
        self.assertEqual(r.returncode, 1)
        self.assertIn("the page could not be built", r.stderr)

    def test_a_page_cut_off_while_it_was_written_is_not_up_to_date(self):
        self.on_path("v22.12.0")
        self.run_script()
        (self.app / "src/main.ts").write_text("two\n")
        self.run_script(FAILS="yes")
        (self.app / "src/main.ts").write_text("one\n")  # as the list of the last whole build says
        self.assertEqual(self.run_script("--fresh")[0].returncode, 1)

    def test_with_types_it_checks_them_and_builds_also_when_up_to_date(self):
        self.on_path("v22.12.0")
        program(self.bin / "npx", '#!/bin/sh\necho "npx $*" >> "$CALLS"\n')
        self.run_script()
        r, calls = self.run_script("--types")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertRegex(calls, r"npx tsc -p \.\nnpm run build")

    def test_a_dry_run_changes_nothing(self):
        r, calls = self.run_script("--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("would download https://nodejs.org/", r.stdout)
        self.assertEqual(calls, "")
        self.assertFalse(self.cache.exists())
        self.assertFalse((self.web / "ui.js").exists())


if __name__ == "__main__":
    unittest.main()
