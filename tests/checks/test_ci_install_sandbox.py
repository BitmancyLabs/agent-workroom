"""scripts/ci_install_sandbox.sh ends a download that stands still and tries again. The programs it calls are stand-ins
here: nothing is installed, and no package source of this machine is touched."""
# fits: scripts/ci_install_sandbox.sh
import os
import pathlib
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]

# Runs only what is asked through `timeout` or as apt-get; `rm` and `sysctl` are written down and not done. It writes
# down each call of apt-get before the time limit begins, and has only those stand still that HANGS names: "update:2" is
# the first two updates. The others run without the limit, which a busy machine would reach before they have begun.
SUDO = """#!/bin/bash
case "$1" in timeout | apt-get) ;; *) echo "sudo $*" >> "$CALLS"; exit 0 ;; esac
limit=(); while [ "$1" != apt-get ]; do limit+=("$1"); shift; done
echo "$*" >> "$CALLS"
kind=$2; case "$*" in *--download-only*) kind=download ;; *--no-download*) kind=install ;; esac
n=$(grep -c "^$kind$" "$CALLS.kinds" 2>/dev/null || true)
echo "$kind" >> "$CALLS.kinds"
if [ "$kind" = "${HANGS%%:*}" ] && [ "${n:-0}" -lt "${HANGS##*:}" ]; then exec "${limit[@]}" "$@"; fi
"""
APT = """#!/bin/sh
exec sleep 60
"""


class TestCiInstallSandbox(unittest.TestCase):
    def run_it(self, hangs):
        with tempfile.TemporaryDirectory() as folder:
            folder = pathlib.Path(folder)
            for name, text in (("sudo", SUDO), ("apt-get", APT)):
                (folder / name).write_text(text)
                (folder / name).chmod(0o755)
            calls = folder / "calls"
            env = dict(os.environ, PATH=f"{folder}:{os.environ['PATH']}", CALLS=str(calls), HANGS=hangs, CI_APT_SECONDS="0.5", CI_APT_PAUSE="0")
            done = subprocess.run([ROOT / "scripts/ci_install_sandbox.sh"], env=env, capture_output=True, text=True, timeout=30)
            return done, [c.split()[1] + (" download" if "--download-only" in c else "") for c in calls.read_text().splitlines() if c.startswith("apt-get")]

    def test_nothing_stands_still(self):
        done, calls = self.run_it("none:0")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(calls, ["update", "install download", "install"])

    def test_a_list_that_stands_still_is_read_again(self):
        done, calls = self.run_it("update:1")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(calls, ["update", "update", "install download", "install"])
        self.assertIn("apt-get update failed or took more than 0.5 seconds (try 1 of 3)", done.stdout)

    def test_lists_that_cannot_be_read_leave_it_to_the_install(self):
        done, calls = self.run_it("update:3")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(calls, ["update"] * 3 + ["install download", "install"])

    def test_a_download_that_always_stands_still_ends_the_step(self):
        done, calls = self.run_it("download:3")
        self.assertNotEqual(done.returncode, 0)
        self.assertEqual(calls, ["update"] + ["install download"] * 3)


if __name__ == "__main__":
    unittest.main()
