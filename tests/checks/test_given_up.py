"""Tests for scripts/given_up.py, against a registry of its own on 127.0.0.1."""
import collections
import contextlib
import datetime
import http.server
import importlib.util
import io
import json
import os
import pathlib
import subprocess
import tempfile
import threading
import unittest
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("given_up", ROOT / "scripts" / "given_up.py")
gu = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gu)

TODAY = datetime.date(2026, 3, 1)
OLD = {"node_modules/old": {"version": "1.0.0"}}


class Registry(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        s = self.server
        s.asked[self.path] += 1
        name, _, version = self.path[1:].rpartition("/")
        if name == "silent":
            s.over.wait(60)
            return
        if name == "down" or name == "shaky" and s.asked[self.path] < 3:
            return self.send_error(503)
        answer = {"name": name, "version": version, "deprecated": {"old": "use new", "@a/b": "moved to @a/c"}.get(name, "")}
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps({} if name == "empty" else answer).encode())


class TestGivenUp(unittest.TestCase):
    def setUp(self):
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Registry)
        self.server.asked, self.server.over = collections.Counter(), threading.Event()
        threading.Thread(target=self.server.serve_forever, args=(0.02,), daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.addCleanup(self.server.over.set)
        # A proxy this machine is set to use has no part in it.
        for patch in (mock.patch.object(gu, "PAUSE", 0), mock.patch.dict(os.environ, {"no_proxy": "*"})):
            patch.start()
            self.addCleanup(patch.stop)

    def run_it(self, packages, allowed=()):
        """How it ends, and what it prints."""
        with tempfile.TemporaryDirectory() as d, contextlib.redirect_stdout(io.StringIO()) as out:
            lock, exceptions = pathlib.Path(d, "lock.json"), pathlib.Path(d, "allowed.json")
            lock.write_text(json.dumps({"packages": packages}))
            exceptions.write_text(json.dumps(allowed))
            code = gu.main(f"http://127.0.0.1:{self.server.server_port}", lock, exceptions, TODAY)
        return code, out.getvalue()

    def test_marked_releases_and_who_brings_them(self):
        code, out = self.run_it({
            "": {"dependencies": {"fine": "1"}, "devDependencies": {"old": "1"}},
            "node_modules/fine": {"version": "2.0.0", "dependencies": {"@a/b": "3", "old": "1"}},
            "node_modules/fine/node_modules/@a/b": {"version": "3.0.0"},
            "node_modules/@a/b": {"version": "4.0.0"}, **OLD})
        self.assertEqual(code, 1, out)
        self.assertIn("GIVEN UP old 1.0.0: use new\n  from: fine 2.0.0, we chose it\n", out)
        self.assertIn("GIVEN UP @a/b 3.0.0: moved to @a/c\n  from: fine 2.0.0\n", out)
        self.assertIn("GIVEN UP @a/b 4.0.0: moved to @a/c\n  from: not known\n", out)
        self.assertIn("4 npm releases, 3 given up", out)

    def test_another_name_is_asked_by_its_own(self):
        code, out = self.run_it({"node_modules/alias": {"name": "old", "version": "1.0.0"}})
        self.assertEqual((code, "GIVEN UP old 1.0.0" in out), (1, True), out)

    def test_a_server_that_fails_twice_and_then_answers(self):
        code, out = self.run_it({"node_modules/shaky": {"version": "1.0.0"}, "node_modules/fine": {"version": "1.0.0"}})
        self.assertEqual(code, 0, out)
        self.assertEqual(self.server.asked, {"/shaky/1.0.0": 3, "/fine/1.0.0": 1})

    def test_no_true_answer_is_not_all_is_well(self):
        packages = {f"node_modules/{n}": {"version": "1.0.0"} for n in ("down", "empty", "fine")}
        code, out = self.run_it(packages)
        self.assertEqual(code, 2, out)
        self.assertIn("2 of 3 releases could not be asked", out)
        self.assertEqual(self.server.asked["/down/1.0.0"], 3)
        # One that is known to be given up is still said, and goes first.
        code, out = self.run_it({**packages, **OLD})
        self.assertEqual(code, 1, out)
        self.assertIn("2 of 4 releases could not be asked", out)

    def test_a_server_that_never_answers(self):
        with mock.patch.object(gu, "TIMEOUT", 0.2):
            code, out = self.run_it({"node_modules/silent": {"version": "1.0.0"}})
        self.assertEqual(code, 2, out)
        self.assertIn("NOT ASKED silent 1.0.0: timed out", out)

    def test_exceptions(self):
        def entry(**more):
            return [{"name": "old", "version": "1.0.0", "reason": "no other yet", "until": "2026-03-01", **more}]

        for until in ("2026-03-01", "2026-05-30"):
            code, out = self.run_it(OLD, entry(until=until))
            self.assertEqual(code, 0, out)
            self.assertIn(f"allowed old 1.0.0: use new\n  from: not known\n  exception until {until}: no other yet", out)
        for more, why in (({"until": "2026-02-28"}, "ran out on 2026-02-28"), ({"until": "2026-05-31"}, "more than 90 days"),
                          ({"until": "soon"}, "it needs"), ({"reason": " "}, "it needs")):
            code, out = self.run_it(OLD, entry(**more))
            self.assertEqual(code, 1, out)
            self.assertIn("GIVEN UP old", out)
            self.assertRegex(out, f"REFUSED exception .*{why}")
        code, out = self.run_it(OLD, entry(version="0.9.0"))
        self.assertEqual(code, 1, out)

    def test_files_that_cannot_be_read(self):
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(gu.main(lock=pathlib.Path("/no/such/file")), 2)

    def test_the_rust_half_looks_withdrawals_up_anew(self):
        """cargo-deny reads them from cargo's own copy of the index alone, and only warns where it has none."""
        with tempfile.TemporaryDirectory() as d:
            stand_in, told, scratch = pathlib.Path(d, "cargo-deny"), pathlib.Path(d, "told"), pathlib.Path(d, "scratch")
            scratch.mkdir()
            for ends in (0, 1):
                stand_in.write_text('#!/bin/sh\n[ "$1" = --version ] && exit\n'
                                    f'{{ echo "$@"; ls -A "$CARGO_HOME"; echo "$CARGO_HOME"; }} > "{told}"\nexit {ends}\n')
                stand_in.chmod(0o755)
                env = {**os.environ, "PATH": f"{d}:{os.environ['PATH']}", "TMPDIR": str(scratch), "CARGO_HOME": d}
                p = subprocess.run(["make", "-C", ROOT, "given-up", "PYTHON=true"], env=env, capture_output=True, text=True)
                self.assertEqual(p.returncode != 0, ends != 0, p.stderr)
                args, home = told.read_text().splitlines()  # a home with something in it would be more lines
                self.assertEqual(args, "check -D index-failure advisories")
                self.assertEqual(pathlib.Path(home).parent, scratch)
                self.assertEqual(list(scratch.iterdir()), [], "the home made for the run is taken away")

    def test_the_real_lock_file_says_who_brings_each(self):
        found = gu.releases(json.loads(gu.LOCK.read_text())["packages"])
        self.assertEqual([r for r, by in found.items() if not by], [])


if __name__ == "__main__":
    unittest.main()
