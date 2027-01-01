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

    def run_script(self, *args, script=SCRIPT, path=None, image=None):
        env = os.environ.copy()
        env.pop("QUICK_START_IMAGE", None)
        if image is not None:
            env["QUICK_START_IMAGE"] = image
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

    SAYS = "On Fedora, `sudo dnf install git gcc` takes the place of the first two lines."

    def fedora_readme(self, says=SAYS, apt="sudo apt-get update\nsudo apt-get install git\n"):
        return f"## Quick start\n```sh\n{apt}curl -fsSL {URL} | sh\n```\n{says}\n```sh\nworkroom start\n```\n## After\n"

    def test_only_fedora_replaces_the_first_two_lines_by_the_readme_s_own_command(self):
        ours = self.run_script("--lines").stdout.splitlines()
        self.assertEqual(self.run_script("--lines", image="debian:13").stdout.splitlines(), ours)
        readme = (ROOT / "README.md").read_text(encoding="utf-8")
        for image in ("fedora:45", "registry.example:5000/library/fedora@sha256:0"):
            r = self.run_script("--lines", image=image)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            lines = r.stdout.splitlines()
            self.assertIn(f"On Fedora, `{lines[0]}` takes", readme)
            self.assertEqual(lines[1:], ours[2:])

    def test_reads_the_sentence_on_fedora_across_line_breaks(self):
        script = self.tree(self.fedora_readme(self.SAYS.replace("dnf install", "dnf\ninstall").replace("the place", "the\nplace")))
        r = self.run_script("--lines", script=script, image="fedora:45")
        self.assertEqual(r.stdout.splitlines(), ["sudo dnf install git gcc", f"curl -fsSL {URL} | sh", "workroom start"])

    def test_refuses_a_sentence_on_fedora_that_does_not_fit(self):
        script = self.tree("")
        readme = script.parents[2] / "README.md"
        for text, said in (
            (self.fedora_readme(says=""), "no longer says: On Fedora"),
            (self.fedora_readme(says="") + self.SAYS, "no longer says: On Fedora"),
            (self.fedora_readme(says=f"{self.SAYS}\n{self.SAYS}"), "more than once"),
            (self.fedora_readme(says=self.SAYS.replace("two", "three")), "does not name two lines"),
            (self.fedora_readme(apt="sudo apt-get install git\n"), "are not the Quick start's apt-get lines"),
            (self.fedora_readme(apt="sudo apt-get update\n" * 3), "are not the Quick start's apt-get lines"),
        ):
            readme.write_text(text, encoding="utf-8")
            r = self.run_script("--lines", script=script, image="fedora:45")
            self.assertEqual(r.returncode, 1, said)
            self.assertIn(said, r.stdout)
            self.assertEqual(self.run_script("--lines", script=script).returncode, 0)

    def prepared(self, image, mask, pam_umask=False):
        """Run with a Docker that does nothing but note its commands and answer as IMAGE's login would."""
        script = self.clean_repo(self.fedora_readme())
        path = self.fake_docker(
            f'echo "$*" >> {self.tmp}/asked\ncase "$*" in\n'
            f'cp*) cat "$3/lines.sh" > {self.tmp}/ran ;;\n'
            f'*"newcomer -c umask") echo {mask} ;;\n*pam_umask*) exit {0 if pam_umask else 1} ;;\nesac')
        r = self.run_script(script=script, path=path, image=image)
        return r, (self.tmp / "asked").read_text(), (self.tmp / "ran").read_text()

    def test_fedora_is_prepared_with_dnf_and_keeps_its_own_mask(self):
        r, asked, ran = self.prepared("fedora:45", "0022")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("A login on fedora:45 has the mask 0022.", r.stdout)
        self.assertIn("dnf -y install sudo util-linux", asked)
        self.assertNotIn("apt-get", asked + ran)
        self.assertIn("\nsudo dnf install git gcc\n", ran)

    def test_debian_is_prepared_with_apt_and_has_the_mask_its_login_gives(self):
        r, asked, ran = self.prepared("debian:13", "0002", pam_umask=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("apt-get install -y sudo", asked)
        self.assertNotIn("dnf", asked + ran)

    def test_refuses_a_mask_that_is_not_the_login_s_own(self):
        r, _, _ = self.prepared("debian:13", "0022", pam_umask=True)
        self.assertEqual(r.returncode, 1)
        self.assertIn("mask is 0022, not the 0002", r.stdout)

    def test_ubuntu_still_has_to_have_its_own_mask_and_says_what_it_said(self):
        r, _, _ = self.prepared(None, "0002")
        self.assertEqual((r.returncode, r.stdout), (0, "The README's Quick start works on a bare ubuntu:24.04.\n"), r.stderr)
        shutil.rmtree(self.tmp / "repo")
        shutil.rmtree(self.tmp / "bin")
        r, _, _ = self.prepared(None, "0022")
        self.assertEqual(r.returncode, 1)
        self.assertIn("not Ubuntu's 0002", r.stdout)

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

    def clean_repo(self, readme=f"## Quick start\n```sh\ncurl -fsSL {URL} | sh\nworkroom start\n```\n"):
        script = self.tree(readme)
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
