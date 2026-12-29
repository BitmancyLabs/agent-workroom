"""Tests for tests/install/quick_start.sh that need no Docker: README parsing, checks and missing Docker."""
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tests" / "install" / "quick_start.sh"
URL = "https://raw.githubusercontent.com/BitmancyLabs/agent-workroom/main/scripts/install.sh"


class QuickStartScript(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp())

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def tree(self, readme):
        """A small copy of the repository holding README.md, scripts/install.sh and tests/install/quick_start.sh."""
        repo = self.tmp / "repo"
        (repo / "scripts").mkdir(parents=True)
        (repo / "tests" / "install").mkdir(parents=True)
        (repo / "README.md").write_text(readme, encoding="utf-8")
        (repo / "scripts" / "install.sh").write_text("#!/bin/sh\n", encoding="utf-8")
        copy = repo / "tests" / "install" / "quick_start.sh"
        shutil.copy2(SCRIPT, copy)
        return copy

    def run_script(self, *args, script=SCRIPT, path=None):
        env = os.environ.copy()
        if path is not None:
            env["PATH"] = path
        return subprocess.run(["bash", str(script), *args], env=env, capture_output=True, text=True, timeout=30)

    def test_reads_only_sh_blocks_in_quick_start_in_order(self):
        readme = (
            "# Title\n## Before\n```sh\necho before\n```\n"
            "## Quick start\nText.\n```sh\n"
            f"sudo apt-get install git\ncurl -fsSL {URL} | sh\n```\n"
            "```bash\necho not-sh\n```\n```text\nnot a command\n```\n"
            "More text.\n```sh\nworkroom setup\nworkroom start\n```\n"
            "## After\n```sh\necho after\n```\n"
        )
        r = self.run_script("--lines", script=self.tree(readme))
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(r.stdout.splitlines(), ["sudo apt-get install git", f"curl -fsSL {URL} | sh", "workroom setup", "workroom start"])

    def test_refuses_readme_without_install_url(self):
        readme = "## Quick start\n```sh\nworkroom setup\nworkroom start\n```\n"
        r = self.run_script("--lines", script=self.tree(readme))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn(URL, r.stdout + r.stderr)
        self.assertIn("found 0", r.stdout + r.stderr)

    def test_refuses_readme_with_install_url_twice(self):
        readme = (
            "## Quick start\n"
            "```sh\n"
            f"curl -fsSL {URL} | sh\n"
            f"curl -fsSL {URL} | sh\n"
            "workroom start\n"
            "```\n"
        )
        r = self.run_script("--lines", script=self.tree(readme))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn(URL, r.stdout + r.stderr)
        self.assertIn("found 2", r.stdout + r.stderr)

    def test_refuses_readme_with_install_url_twice_on_one_line(self):
        readme = (
            "## Quick start\n"
            "```sh\n"
            f"curl -fsSL {URL} | sh && curl -fsSL {URL} | sh\n"
            "workroom start\n"
            "```\n"
        )
        r = self.run_script("--lines", script=self.tree(readme))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn(URL, r.stdout + r.stderr)
        self.assertIn("found 2", r.stdout + r.stderr)

    def test_refuses_readme_whose_last_line_is_not_workroom_start(self):
        readme = (
            "## Quick start\n"
            "```sh\n"
            f"curl -fsSL {URL} | sh\n"
            "workroom setup\n"
            "```\n"
        )
        r = self.run_script("--lines", script=self.tree(readme))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("last line", r.stdout + r.stderr)
        self.assertIn("workroom start", r.stdout + r.stderr)

    def test_this_repo_readme_has_install_url_once_and_ends_with_workroom_start(self):
        r = self.run_script("--lines")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        lines = r.stdout.splitlines()
        self.assertEqual(sum(URL in line for line in lines), 1)
        self.assertEqual(lines[-1], "workroom start")

    def test_fails_when_docker_does_not_answer(self):
        r = self.run_script(path=self.fake_docker("exit 1"))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("Docker does not answer", r.stdout + r.stderr)

    def fake_docker(self, body):
        fakes = self.tmp / "bin"
        fakes.mkdir()
        docker = fakes / "docker"
        docker.write_text(f"#!/bin/sh\n{body}\n", encoding="utf-8")
        docker.chmod(0o755)
        return os.pathsep.join([str(fakes), os.environ.get("PATH", "")])

    def clean_repo(self):
        script = self.tree(f"## Quick start\n```sh\ncurl -fsSL {URL} | sh\nworkroom start\n```\n")
        repo = script.parents[2]
        for args in (["init", "-q"], ["add", "."], ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "init"]):
            subprocess.run(["git", "-C", str(repo), *args], check=True)
        return script

    def test_refuses_uncommitted_changes(self):
        script = self.clean_repo()
        (script.parents[2] / "scripts" / "install.sh").write_text("#!/bin/sh\necho changed\n", encoding="utf-8")
        r = self.run_script(script=script, path=self.fake_docker('[ "$1" = info ]'))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("uncommitted changes", r.stdout + r.stderr)

    def test_reports_container_preparation_failure(self):
        script = self.clean_repo()
        path = self.fake_docker('[ "$1" = info ] && exit 0\n[ "$1" = run ] && { echo "boom from run" >&2; exit 1; }\nexit 0')
        r = self.run_script(script=script, path=path)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("could not prepare the container:", r.stdout + r.stderr)
        self.assertIn("boom from run", r.stdout + r.stderr)


if __name__ == "__main__":
    unittest.main()
