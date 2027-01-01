"""Tests for tests/install/archive_install.sh (with a stand-in docker), narrow_apparmor_fix.py, and nightly.yml."""
import os, pathlib, re, subprocess, sys, tempfile, unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tests" / "install" / "archive_install.sh"
NIGHTLY = ROOT / ".github" / "workflows" / "nightly.yml"
sys.path.insert(0, str(ROOT / "tests" / "install"))
import narrow_apparmor_fix

FAKE_DOCKER = r"""#!/usr/bin/env bash
echo "$*" >> "$CALLS"
[ "$1" != "${FAIL_ON:-}" ] || { echo "stand-in failure on $1" >&2; exit 1; }
case "$1" in
  run|cp|rm) exit 0 ;;
  exec)
    shift 2
    [ "${1:-}" = su ] || exit 0
    shift 4
    case "$1" in
      umask) echo "${TEST_UMASK:-0002}" ;;
      *'workroom --version'*) echo "${TEST_VERSION:-workroom 0.1.0}" ;;
      *'printf x >>'*)
        mkdir -p "$FAKE_HOME/given"
        printf '#!/bin/sh\nprintf "%%s\\n" "${TEST_REFUSAL-workroom-0.1.0-x86_64-linux.tar.gz does not match its SHA256SUMS line}" >&2\nexit 1\n' > "$FAKE_HOME/given/install.sh"
        cd "$FAKE_HOME" && exec bash -c "$1" ;;
    esac
    exit 0 ;;
esac
exit 1
"""


def jobs_of(text):
    out, name = {}, None
    lines = text.splitlines()
    for line in lines[lines.index("jobs:") + 1:]:
        m = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", line)
        if m:
            name, out[m.group(1)] = m.group(1), []
        elif line and not line.startswith(" "):
            break
        elif name:
            out[name].append(line)
    return {k: "\n".join(v) for k, v in out.items()}


class ArchiveInstallScriptTest(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.tmp = pathlib.Path(self.dir.name)
        self.archive = self.tmp / "workroom-0.1.0-x86_64-linux.tar.gz"
        self.sums = self.tmp / "SHA256SUMS"
        self.archive.write_bytes(b"archive")
        self.sums.write_text("00  workroom-0.1.0-x86_64-linux.tar.gz\n")
        self.bin = self.tmp / "bin"
        self.bin.mkdir()
        (self.bin / "docker").write_text(FAKE_DOCKER)
        (self.bin / "docker").chmod(0o755)
        self.calls = self.tmp / "calls.txt"

    def run_script(self, archive=None, **extra):
        env = dict(os.environ, PATH=f"{self.bin}:{os.environ['PATH']}", CALLS=str(self.calls), FAKE_HOME=str(self.tmp / "home"), **extra)
        return subprocess.run([str(SCRIPT), str(archive or self.archive), str(self.sums)], env=env, capture_output=True, text=True, timeout=30)

    def assert_removed_container(self):
        calls = self.calls.read_text().splitlines()
        name = re.search(r"--name (\S+)", next(c for c in calls if c.startswith("run "))).group(1)
        self.assertIn(f"rm -f {name}", calls)

    def test_missing_archive_fails_without_starting_container(self):
        r = self.run_script(archive=self.tmp / "missing.tar.gz")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("no such archive", r.stdout + r.stderr)
        self.assertFalse(self.calls.exists())

    def test_container_step_failure_fails_and_removes_container(self):
        self.assertNotEqual(self.run_script(FAIL_ON="exec").returncode, 0)
        self.assert_removed_container()

    def test_wrong_umask_fails_and_removes_container(self):
        r = self.run_script(TEST_UMASK="0022")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("0002", r.stdout + r.stderr)
        self.assert_removed_container()

    def test_other_refusal_on_changed_archive_fails_and_removes_container(self):
        r = self.run_script(TEST_REFUSAL="some other refusal")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("some other refusal", r.stdout + r.stderr)
        self.assert_removed_container()

    def test_happy_path_runs_via_su_and_removes_container(self):
        r = self.run_script()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("su - newcomer -c", self.calls.read_text())
        self.assert_removed_container()

    def test_the_container_is_started_with_what_docker_args_says(self):
        args = re.search(r"^          DOCKER_ARGS: (.*)$", NIGHTLY.read_text(), re.M).group(1)
        self.assertEqual(args, " ".join(f"--security-opt {what}=unconfined" for what in ("seccomp", "apparmor", "systempaths")))
        self.assertEqual(self.run_script(DOCKER_ARGS=args).returncode, 0)
        started = next(c for c in self.calls.read_text().splitlines() if c.startswith("run "))
        self.assertIn(f" {args} ", started)

    def test_narrow_fix_script_stops_before_broad_fix(self):
        fix = ["The narrow fix:", "  sudo tee /etc/apparmor.d/bwrap > /dev/null <<'EOF'", "  ", "    userns,", "  EOF",
               "  sudo systemctl reload apparmor", "The broad fix:", "  sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0"]
        got = narrow_apparmor_fix.narrow_fix_script(fix)
        self.assertEqual(got, "sudo tee /etc/apparmor.d/bwrap > /dev/null <<'EOF'\n\n  userns,\nEOF\nsudo systemctl reload apparmor")


class NightlyWorkflowTest(unittest.TestCase):
    def setUp(self):
        self.text = NIGHTLY.read_text()
        self.jobs = jobs_of(self.text)

    def test_triggers_and_no_merge_queue(self):
        self.assertNotIn("merge_group", self.text)
        for need in ('cron: "23 7 * * *"', "workflow_dispatch:"):
            self.assertIn(need, self.text)
        paths = next(line for line in self.text.splitlines() if line.strip().startswith("paths:"))
        for need in (".github/workflows/nightly.yml", "tests/install/archive_install.sh", "tests/install/narrow_apparmor_fix.py", "tests/install/service_live.py", "tests/install/quick_start.sh", "scripts/install.sh",
                     "scripts/ci_install_sandbox.sh", "scripts/build_page.sh", "tests/install/install_newest_agents.sh", "tests/install/newest_agents.py",
                     "tests/install/update_rehearsal.py", "tests/install/older_builds.txt", "scripts/given_up.py",
                     "scripts/given_up_allowed.json", "deny.toml"):
            self.assertIn(f'"{need}"', paths)

    def test_no_secrets_or_caches_and_pinned_actions(self):
        for bad in ("secrets.", "rust-cache", "actions/cache"):
            self.assertNotIn(bad, self.text)
        for uses in re.findall(r"uses:\s*(\S+)", self.text):
            self.assertRegex(uses, r"^[^/]+/[^/]+@[0-9a-f]{40}$")
        for name, job in self.jobs.items():
            self.assertIn("timeout-minutes:", job, name)

    def test_only_tell_writes_and_only_on_schedule(self):
        self.assertNotIn(": write", self.text.split("\njobs:", 1)[0])
        for name, job in self.jobs.items():
            if name == "tell":
                self.assertIn("issues: write", job)
                self.assertIn("always() && github.event_name == 'schedule'", job)
                self.assertNotIn("actions/checkout@", job)
            else:
                self.assertNotIn(": write", job, name)
        self.assertIn("retention-days: 3", self.jobs["build"])
        self.assertIn("kernel.apparmor_restrict_unprivileged_userns=0", self.jobs["clean"])
        self.assertNotIn("--privileged", self.text)
        self.assertIn("kernel.apparmor_restrict_unprivileged_userns=1", self.jobs["service"])
        self.assertIn("WORKROOM_SERVICE_TEST: required", self.jobs["service"])

    def test_the_published_quick_start_runs_beside_the_others(self):
        job = self.jobs["quick-start"]
        self.assertIn("run: bash tests/install/quick_start.sh --published", job)
        self.assertIn("run: sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0", job)
        self.assertIn("\n    runs-on: ubuntu-24.04\n    timeout-minutes: 30\n", job)
        self.assertNotRegex(job, r"(?m)^    (needs|if):")

    def test_the_published_quick_start_is_tried_on_three_images(self):
        """The README's Quick start speaks of Debian and of Fedora too, and nothing ran either of them before."""
        job = self.jobs["quick-start"]
        self.assertIn("fail-fast: false", job)
        self.assertIn("image: [ubuntu:24.04, debian:13, fedora:45]", job)
        # The image comes to the script as its own setting, never written into the command.
        self.assertIn("QUICK_START_IMAGE: ${{ matrix.image }}", job)
        self.assertIn("Run the published Quick start on ${{ matrix.image }}", job)
        # Not in the command: a `run: ... --published ${{ matrix.image }}` would hold none of the image's own words.
        self.assertIn("run: bash tests/install/quick_start.sh --published\n", job)

    def test_the_tests_run_on_an_arm64_machine(self):
        job = self.jobs["tests-arm64"]
        self.assertIn("\n    runs-on: ubuntu-24.04-arm\n    timeout-minutes: 75\n", job)
        self.assertIn("\n        run: make -k rust test-fence test-install test-flow", job)
        self.assertNotRegex(job, r"(?m)^    (needs|if):")

    def test_tell_hears_of_every_job(self):
        others = [name for name in self.jobs if name != "tell"]
        self.assertIn(f"    needs: [{', '.join(others)}]\n", self.jobs["tell"])
        results = re.search(r"^          RESULTS: (.*)$", self.jobs["tell"], re.M).group(1)
        self.assertEqual(re.findall(r"needs\.([\w-]+)\.result", results), others)


if __name__ == "__main__":
    unittest.main()
