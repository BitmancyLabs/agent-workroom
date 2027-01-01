#!/usr/bin/env python3
# seconds: 6
"""`scripts/as_user.sh`: the tests' command runs as an ordinary user where the shell is root, and in place where not."""
# fits: scripts/as_user.sh

import os
import pathlib
import pwd
import shutil
import stat
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/as_user.sh"


def user():
    """The ordinary user the script takes by itself, or None."""
    try:
        return pwd.getpwuid(1000).pw_name
    except KeyError:
        return None


def root_of_all():
    """Whether this is root, and not of a place that knows no other user (scripts/as_in_a_task.py makes one)."""
    return os.geteuid() == 0 and any(int(line.split()[2]) > 1000 for line in pathlib.Path("/proc/self/uid_map").read_text().splitlines())


def run(*command, **env):
    return subprocess.run([str(SCRIPT), *command], capture_output=True, text=True, timeout=300,
                          env={"PATH": os.environ["PATH"], **env})


class TestNotRoot(unittest.TestCase):
    @unittest.skipIf(os.geteuid() == 0, "this run is root")
    def test_the_command_runs_where_it_is_as_it_is(self):
        got = run("sh", "-c", 'id -u; pwd; echo "$MARK"; exit 7', MARK="kept as it was")
        self.assertEqual(got.returncode, 7, got.stderr)
        self.assertEqual(got.stdout.split("\n")[:3], [str(os.geteuid()), str(ROOT), "kept as it was"])


@unittest.skipUnless(root_of_all() and user(), "needs root and a user with the id 1000")
class TestRoot(unittest.TestCase):
    def setUp(self):
        # Two stand-ins for the built programs: the script copies them and builds nothing.
        self.built = pathlib.Path(tempfile.mkdtemp(prefix="as-user-built-"))
        self.addCleanup(shutil.rmtree, self.built, ignore_errors=True)
        (self.built / "debug").mkdir()
        for name in ("workroom", "workroom-fence"):
            one = self.built / "debug" / name
            one.write_text(f"#!/bin/sh\necho {name}\n")
            one.chmod(0o755)

    def test_it_runs_in_a_copy_the_user_owns_with_a_clean_environment_and_clears_it_away(self):
        got = run("sh", "-c", 'id -u; pwd; echo "$HOME"; target/debug/workroom-fence; test -w crates && echo writes;'
                  ' test -e target/release || echo "no build came along"; ls "$HOME"; echo "[$FLOW_PART_LIMIT][$ROOTS_OWN]";'
                  ' exit 7',
                  CARGO_TARGET_DIR=str(self.built), FLOW_PART_LIMIT="12 'and' \"more\"", ROOTS_OWN="not for the tests")
        self.assertEqual(got.returncode, 7, got.stderr)
        uid, where, home, fence, writes, bare, in_home, env = got.stdout.split("\n")[:8]
        self.assertEqual(in_home, "made-by-as-user.txt", "an empty home: the flow test's look at the home finds no name")
        self.assertEqual((uid, fence, writes, bare), ("1000", "workroom-fence", "writes", "no build came along"))
        self.assertTrue(where.startswith("/var/tmp/workroom-as-user.") and home == where + "/home", got.stdout)
        self.assertEqual(env, "[12 'and' \"more\"][]", "what steers the tests goes along whole, root's own does not")
        self.assertFalse(pathlib.Path(where).exists(), "the copy was left behind")

    def test_the_copy_stays_when_asked_and_its_place_is_said(self):
        got = run("true", CARGO_TARGET_DIR=str(self.built), AS_USER_KEEP="1")
        self.assertEqual(got.returncode, 0, got.stderr)
        where = pathlib.Path(got.stderr.strip().rsplit(" ", 1)[-1])
        self.addCleanup(shutil.rmtree, where, ignore_errors=True)
        self.assertTrue(where.name.startswith("workroom-as-user.") and (where / "Makefile").exists(), got.stderr)
        self.assertEqual(where.stat().st_uid, 1000)
        self.assertEqual(stat.S_IMODE(where.stat().st_mode) & 0o077, 0, "others can read the copy")

    def test_what_is_missing_is_said_and_nothing_runs(self):
        # The script's own `mktemp` tells of a copy: in /var/tmp another run on this machine may make one meanwhile.
        bin, made = self.built / "bin", self.built / "made"
        bin.mkdir()
        (bin / "mktemp").write_text(f'#!/bin/sh\necho "$@" >> {made}\nexit 1\n')
        (bin / "mktemp").chmod(0o755)
        path = {"PATH": f"{bin}:{os.environ['PATH']}"}
        for why, env, words in (("no such user", {"AS_USER": "no-such-user-here"}, "no ordinary user"),
                                ("root named", {"AS_USER": "root"}, "is root too"),
                                ("not built", {"CARGO_TARGET_DIR": "/no/such/build"}, "is not built yet")):
            with self.subTest(why):
                got = run("sh", "-c", "echo ran", **{"CARGO_TARGET_DIR": str(self.built), **env, **path})
                self.assertEqual((got.returncode, got.stdout), (2, ""), got.stderr)
                self.assertIn(words, got.stderr)
        self.assertFalse(made.exists(), "a copy was made all the same")
        # The stand-in is what the script asks: with nothing missing it is called.
        self.assertNotEqual(run("sh", "-c", "echo ran", CARGO_TARGET_DIR=str(self.built), **path).stdout, "ran\n")
        self.assertIn("workroom-as-user.", made.read_text())


if __name__ == "__main__":
    unittest.main()
