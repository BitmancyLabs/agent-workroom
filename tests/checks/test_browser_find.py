"""The page checks find a Chromium that can start: Ubuntu's stand-in for the chromium snap is passed over where the snap
is not there (as in a sandbox), and a check that finds nothing else says what to do.
"""
import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
BROWSER = ROOT / "crates/workroom/tests/browser.mjs"
STUB = """#!/bin/sh
if ! [ -x /snap/bin/chromium ]; then
    echo "Command '$0' requires the chromium snap to be installed." >&2
    exit 1
fi
exec /snap/bin/chromium "$@"
"""


@unittest.skipUnless(shutil.which("node"), "no node on this machine")
class SnapStub(unittest.TestCase):
    def node(self, script, env=None):
        got = subprocess.run([shutil.which("node"), "--input-type=module", "-e", script], capture_output=True, text=True,
                             env={**os.environ, **(env or {})}, timeout=60)
        self.assertEqual(got.returncode, 0, got.stderr)
        return json.loads(got.stdout)

    def test_the_snaps_stand_in_is_passed_over_where_the_snap_is_not(self):
        with tempfile.TemporaryDirectory() as d:
            d = pathlib.Path(d)
            (d / "chromium-browser").write_text(STUB)
            (d / "chromium-browser").chmod(0o755)
            (d / "real").write_text("#!/bin/sh\nexec true\n")
            missing, there = str(d / "no-snap"), "/bin/sh"
            said = self.node(f"""
                import {{ snapStub }} from {json.dumps(str(BROWSER))};
                console.log(JSON.stringify([
                  snapStub({json.dumps(str(d / "chromium-browser"))}, {json.dumps(missing)}),
                  snapStub({json.dumps(str(d / "chromium-browser"))}, {json.dumps(there)}),
                  snapStub({json.dumps(str(d / "real"))}, {json.dumps(missing)}),
                  snapStub({json.dumps(str(d / "none"))}, {json.dumps(missing)}),
                ]));""")
            self.assertEqual(said, [True, False, False, False])

    def test_with_only_the_stand_in_the_check_says_what_to_do(self):
        if os.access("/snap/bin/chromium", os.X_OK):
            self.skipTest("this machine has the chromium snap, so its stand-in starts it")
        with tempfile.TemporaryDirectory() as d:
            d = pathlib.Path(d)
            (d / "chromium-browser").write_text(STUB)
            (d / "chromium-browser").chmod(0o755)
            said = self.node(f"""
                import {{ openBrowser }} from {json.dumps(str(BROWSER))};
                try {{ await openBrowser({json.dumps(str(d / "profiles"))}); console.log(JSON.stringify("started")); }}
                catch (e) {{ console.log(JSON.stringify(e.message)); process.exit(0); }}""",
                env={"PATH": str(d), "HOME": str(d), "PLAYWRIGHT_BROWSERS_PATH": ""})
            self.assertIn("Ubuntu's stand-in for the chromium snap", said)
            self.assertIn("npx playwright install chromium", said)


if __name__ == "__main__":
    unittest.main()
