"""Tests for scripts/version.py: Workroom's version number, raised one at a time (docs/versioning.md)."""
import datetime
import importlib.util
import io
import os
import pathlib
import subprocess
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from unittest import mock

ROOT = pathlib.Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("version", ROOT / "scripts" / "version.py")
ver = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ver)

DAY = datetime.date(2026, 3, 4)


def cargo(version):
    return ('[workspace]\nmembers = ["crates/*"]\n\n[workspace.package]\n'
            f'version = "{version}"\nedition = "2021"\n\n[workspace.dependencies.other]\nversion = "{version}"\n')


def lock(version, third_party=None):
    """Two crates of our own, one from a registry, and one kept in a folder outside crates/ (no source line)."""
    third_party = third_party or version
    return ('version = 4\n\n[[package]]\nname = "agent"\n' f'version = "{version}"\n'
            'dependencies = [\n "plain",\n]\n\n'
            f'[[package]]\nname = "plain"\nversion = "{third_party}"\n'
            'source = "registry+https://example.invalid/index"\nchecksum = "00"\n\n'
            f'[[package]]\nname = "patched"\nversion = "{third_party}"\n\n'
            f'[[package]]\nname = "workroom"\nversion = "{version}"\n')


def log(version):
    return ("# Changelog\n\nIntro.\n\n## Unreleased\n\n- Older note,\n  wrapped.\n\n"
            f"## {version} - 2026-01-01\n\n- First.\n")


class TestVersion(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = pathlib.Path(self.tmp.name)
        for name in ("agent", "workroom"):
            (self.root / "crates" / name).mkdir(parents=True)
            (self.root / "crates" / name / "Cargo.toml").write_text(
                f'[package]\nname = "{name}"\nversion.workspace = true\n\n[[bin]]\nname = "{name}-other"\n')
        (self.root / "docs" / "changes").mkdir(parents=True)
        (self.root / "docs" / "changes" / "README.md").write_text("# not a note\n")
        self.at("0.0.1")

    def at(self, version):
        (self.root / "Cargo.toml").write_text(cargo(version))
        (self.root / "Cargo.lock").write_text(lock(version))
        (self.root / "CHANGELOG.md").write_text(log(version))
        self.note()

    def note(self):
        (self.root / "docs" / "changes" / "new.md").write_text("- New.\n")

    def files(self):
        return {str(p.relative_to(self.root)): p.read_text() for p in self.root.rglob("*") if p.is_file()}

    def run_it(self, fn, *args):
        with redirect_stderr(io.StringIO()) as err, redirect_stdout(io.StringIO()):
            return fn(self.root, *args), err.getvalue()

    def refused(self, why):
        before = self.files()
        code, err = self.run_it(ver.next_version, DAY)
        self.assertEqual(code, 1)
        self.assertIn(why, err)
        self.assertEqual(self.files(), before, "a refusal changes nothing")

    def test_the_repositorys_own_version_agrees_everywhere(self):
        with redirect_stderr(io.StringIO()) as err:
            code = ver.check(ROOT)
        self.assertEqual(code, 0, err.getvalue())

    def test_only_the_last_number_goes_up_by_one_with_no_rollover(self):
        for old, new in (("0.0.1", "0.0.2"), ("0.0.9", "0.0.10"), ("0.0.99", "0.0.100"), ("0.0.999", "0.0.1000")):
            with self.subTest(old):
                self.at(old)
                self.assertEqual(self.run_it(ver.next_version, DAY), (0, ""))
                # The other table's version in Cargo.toml, and the crates that are not ours, stay as they were.
                self.assertEqual((self.root / "Cargo.toml").read_text(),
                                 cargo(old).replace(f'"{old}"\nedition', f'"{new}"\nedition'))
                self.assertEqual((self.root / "Cargo.lock").read_text(), lock(new, third_party=old))
                self.assertEqual(self.run_it(ver.check), (0, ""))

    def test_the_new_section_holds_the_notes_and_what_was_unreleased(self):
        self.assertEqual(self.run_it(ver.next_version, DAY), (0, ""))
        self.assertEqual((self.root / "CHANGELOG.md").read_text(), log("0.0.1").replace(
            "## Unreleased\n\n", "## Unreleased\n\n## 0.0.2 - 2026-03-04\n\n- New.\n"))
        self.assertEqual([p.name for p in (self.root / "docs" / "changes").iterdir()], ["README.md"])
        # And again the next day, from an empty "Unreleased".
        self.note()
        self.assertEqual(self.run_it(ver.next_version, DAY + datetime.timedelta(days=1)), (0, ""))
        self.assertIn("## Unreleased\n\n## 0.0.3 - 2026-03-05\n\n- New.\n\n## 0.0.2 - 2026-03-04\n\n- New.\n- Older",
                      (self.root / "CHANGELOG.md").read_text())

    def test_the_date_is_todays_in_utc(self):
        before = datetime.datetime.now(datetime.timezone.utc).date()
        self.assertEqual(self.run_it(ver.next_version), (0, ""))
        after = datetime.datetime.now(datetime.timezone.utc).date()
        version, date = ver.sections((self.root / "CHANGELOG.md").read_text())[0]
        self.assertEqual(version, "0.0.2")
        self.assertIn(date, (before.isoformat(), after.isoformat()))

    def test_no_notes_waiting_is_refused(self):
        (self.root / "docs" / "changes" / "new.md").unlink()
        self.refused("no note is waiting")

    def test_a_bad_note_is_refused(self):
        (self.root / "docs" / "changes" / "bad.md").write_text("no dash\n")
        self.refused("bad.md: does not start with")

    def test_a_second_version_on_one_day_is_refused(self):
        self.assertEqual(self.run_it(ver.next_version, DAY), (0, ""))
        self.note()
        self.refused("at most one version a day")

    def test_0_1_0_is_never_made_by_the_script(self):
        self.assertEqual(ver.SERIES, "0.0", "a maintainer's own decision; change this line with it")
        # The line changed alone, or the number changed alone: refused, not brought into step.
        with mock.patch.object(ver, "SERIES", "0.1"):
            self.refused("Cargo.toml says 0.0.1, but scripts/version.py says Workroom is on 0.1")
        for version in ("0.1.0", "1.0.0"):
            self.at(version)
            self.refused(f"Cargo.toml says {version}, but scripts/version.py says Workroom is on 0.0")

    def test_check_says_where_the_places_disagree(self):
        (self.root / "Cargo.lock").write_text(lock("0.0.1").replace('"workroom"\nversion = "0.0.1"',
                                                                    '"workroom"\nversion = "0.0.7"'))
        code, err = self.run_it(ver.check)
        self.assertEqual(code, 1)
        self.assertIn("Cargo.lock says 0.0.7 for workroom, Cargo.toml says 0.0.1", err)
        self.assertNotIn("agent", err)
        self.at("0.1.0")
        code, err = self.run_it(ver.check)
        self.assertEqual(code, 1)
        self.assertIn("is on 0.0 (SERIES)", err)

    def test_check_asks_for_one_section_for_the_version_the_newest_one(self):
        for text, said in ((log("0.0.10"), "has no section for 0.0.1,"),
                           (log("0.0.1") + "\n## 0.0.1 - 2026-01-02\n", "has 2 sections for 0.0.1,"),
                           (log("0.0.1") + "\n## 0.0.10 - 2026-01-02\n", "a section for 0.0.10, newer")):
            with self.subTest(said):
                (self.root / "CHANGELOG.md").write_text(text)
                code, err = self.run_it(ver.check)
                self.assertEqual(code, 1)
                self.assertIn(said, err)

    def test_versions_compare_as_numbers_not_as_text(self):
        self.assertGreater(ver.parts("0.0.10"), ver.parts("0.0.9"))
        self.assertGreater(ver.parts("0.0.100"), ver.parts("0.0.99"))
        for text in ("0.0", "0.0.01", "0.0.1-rc1", "v0.0.1"):
            with self.subTest(text), self.assertRaises(ver.Wrong):
                ver.parts(text)

    def test_the_release_workflow_gives_the_flow_tests_a_second_go(self):
        """On the machine that builds the release, as in the merge queue and the nightly run."""
        text = (ROOT / ".github" / "workflows" / "release.yml").read_text()
        self.assertEqual(text.count("SECOND_GO: flow"), 1, "the release's flow tests get a second go by that one line")

    def test_the_release_workflow_finds_a_section_whose_heading_has_a_date(self):
        """The workflow's own two lines that read the changelog, run as they stand there."""
        lines = [s.strip() for s in (ROOT / ".github" / "workflows" / "release.yml").read_text().split("\n")]
        find = [s.removesuffix("\\") for s in lines if s.startswith("grep ") and "CHANGELOG.md" in s]
        notes = [s for s in lines if s.startswith("awk ") and "CHANGELOG.md" in s]
        self.assertEqual((len(find), len(notes)), (1, 1), "the workflow reads the changelog another way now")
        self.at("0.0.9")
        self.assertEqual(self.run_it(ver.next_version, DAY), (0, ""))

        def bash(script, version):
            return subprocess.run(["bash", "-c", script], cwd=self.root,
                                  env={"PATH": os.environ["PATH"], "version": version, "TAG": f"v{version}"}).returncode

        self.assertEqual(bash(find[0], "0.0.10"), 0)
        self.assertNotEqual(bash(find[0], "0.0.1"), 0, "0.0.10's section is not 0.0.1's")
        self.assertEqual(bash(notes[0], "0.0.10"), 0)
        self.assertEqual((self.root / "notes.md").read_text(), "\n- New.\n- Older note,\n  wrapped.\n\n")


if __name__ == "__main__":
    unittest.main()
