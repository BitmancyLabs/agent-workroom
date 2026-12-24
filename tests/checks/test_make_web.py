"""Tests for the Makefile's page targets: `npm ci` runs again only when the lock file or Node changed, `make web` and
test-web always build, and page-built only when the page is missing or older than its source. Stand-ins for npm, npx and
node write down each call. scripts/build_page.sh by itself: test_build_page.py."""
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]

NPM = """#!/bin/sh
echo "npm $*" >> "$CALLS"
case "$1" in
  ci) rm -rf node_modules; mkdir node_modules ;;
  run) cat src/*.ts > ../web/ui.js; echo pages > ../web/ui-pages.js; echo graph > ../web/ui-graph.js; echo css > ../web/ui.css; echo licences > ../web/ui-licences.txt
       if [ -n "$EXTRA" ]; then echo extra > "../web/$EXTRA"; fi
       cd .. && find web-app web/design web/ui.js web/ui-pages.js web/ui-graph.js web/ui.css web/ui-licences.txt -name node_modules -prune -o -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum > web/ui-source.txt ;;
esac
"""
NPX = '#!/bin/sh\necho "npx $*" >> "$CALLS"\n'
NODE = '#!/bin/sh\nif [ "$1" = --version ]; then echo "$NODE_VERSION"; fi\n'


class TestMakeWeb(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        t = pathlib.Path(self.tmp.name)
        self.dir, self.calls, stubs = t / "repo", t / "calls", t / "bin"
        stubs.mkdir()
        for name, text in (("npm", NPM), ("npx", NPX), ("node", NODE)):
            (stubs / name).write_text(text)
            (stubs / name).chmod(0o755)
        self.web = self.dir / "crates/workroom/web-app"
        (self.web / "src").mkdir(parents=True)
        (self.dir / "crates/workroom/web/design").mkdir(parents=True)
        (self.dir / "crates/workroom/tests").mkdir(parents=True)
        (self.dir / "scripts").mkdir()
        for name in ("Makefile", ".gitignore", "scripts/build_page.sh"):
            shutil.copy(ROOT / name, self.dir / name)
        (self.web / "package-lock.json").write_text("{}\n")
        (self.web / "src/main.ts").write_text("one\n")
        (self.dir / "crates/workroom/web/design/theme.css").write_text("theme\n")
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_") and k not in ("CI", "MAKEFLAGS")}
        self.env.update(PATH=f"{stubs}:{os.environ['PATH']}", CALLS=str(self.calls), NODE_VERSION="v22.12.0",
                        GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        for args in (["init", "-q"], ["add", "-A"],
                     ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "base"]):
            subprocess.run(["git", *args], cwd=self.dir, env=self.env, check=True, capture_output=True)

    def tearDown(self):
        self.tmp.cleanup()

    def make(self, target, **more):
        self.calls.write_text("")
        r = subprocess.run(["make", "-s", "--no-print-directory", target], cwd=self.dir,
                           env=dict(self.env, **more), capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        return self.calls.read_text().splitlines()

    def test_npm_ci_runs_again_only_when_the_lock_file_or_node_changed(self):
        self.assertIn("npm ci --ignore-scripts --no-audit --no-fund", self.make("web-deps"))
        self.assertEqual(self.make("web-deps"), [])
        (self.web / "package-lock.json").write_text('{"changed": true}\n')
        self.assertIn("npm ci --ignore-scripts --no-audit --no-fund", self.make("web-deps"))
        self.assertEqual(self.make("web-deps"), [])
        self.assertIn("npm ci --ignore-scripts --no-audit --no-fund", self.make("web-deps", NODE_VERSION="v24.0.0"))

    def test_make_web_always_builds(self):
        self.make("web")
        self.assertIn("npm run build", self.make("web"))

    def test_test_web_always_builds(self):
        self.make("test-web")
        self.assertIn("npm run build", self.make("test-web"))

    def test_the_page_is_built_for_the_programs_only_when_its_source_is_newer(self):
        self.assertIn("npm run build", self.make("page-built"))
        self.assertEqual([c for c in self.make("page-built") if c.startswith("npm")], [])
        # The design's theme is read by the build too.
        (self.dir / "crates/workroom/web/design/theme.css").write_text("theme two\n")
        self.assertIn("npm run build", self.make("page-built"))

    def test_a_file_the_build_wrote_that_the_server_does_not_serve_is_refused(self):
        r = subprocess.run(["make", "-s", "--no-print-directory", "test-web"], cwd=self.dir,
                           env=dict(self.env, EXTRA="ui-more.js"), capture_output=True, text=True)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("the server does not serve: crates/workroom/web/ui-more.js", r.stderr)


if __name__ == "__main__":
    unittest.main()
