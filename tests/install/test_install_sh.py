"""Tests for scripts/install.sh, run with stand-ins for the two programs: no network, no Rust, no root.

Each test runs the script as a person would, in a home folder of its own, and judges what it left behind."""
import hashlib
import os
import pathlib
import pwd
import re
import shutil
import subprocess
import tarfile
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "install.sh"


def stand_in(path, version):
    """A program that answers --version, and writes every other call's words to a file beside it."""
    path.write_text(
        "#!/bin/sh\n"
        f'if [ "$1" = --version ]; then echo "workroom {version}"; exit 0; fi\n'
        'echo "$@" >> "$(dirname "$0")/calls.txt"\n'
    )
    path.chmod(0o755)


ME, GID = pwd.getpwuid(os.getuid()).pw_name, os.getgid()
# What `getent passwd` and `getent group` say, and whether a folder that group can write in is then the person's own.
OWN_GROUP = {
    "their own": (f"{ME}:x:1:{GID}::/:/bin/sh", f"{ME}:x:{GID}:", True),
    "names only them": (f"{ME}:x:1:{GID}::/:/bin/sh", f"{ME}:x:{GID}:{ME}", True),
    "another member": (f"{ME}:x:1:{GID}::/:/bin/sh", f"{ME}:x:{GID}:other", False),
    "them and another member": (f"{ME}:x:1:{GID}::/:/bin/sh", f"{ME}:x:{GID}:{ME},other", False),
    "another user's first group": (f"{ME}:x:1:{GID}::/:/bin/sh\nother:x:2:{GID}::/:/bin/sh", f"{ME}:x:{GID}:", False),
    "another name": (f"{ME}:x:1:{GID}::/:/bin/sh", f"staff:x:{GID}:", False),
    "not their first group": (f"{ME}:x:1:{GID + 1}::/:/bin/sh", f"{ME}:x:{GID}:", False),
    "they are not listed": (f"other:x:2:{GID + 1}::/:/bin/sh", f"{ME}:x:{GID}:", False),
    "no such group": (f"{ME}:x:1:{GID}::/:/bin/sh", "other:x:0:", False),
    "getent fails": (None, None, False),
}


def stand_in_getent(folder, users, groups):
    """A getent, to be first on PATH, that gives these answers, or fails."""
    path = folder / "getent"
    path.write_text("#!/bin/sh\nexit 2\n" if users is None else
                    f"#!/bin/sh\n[ \"$1\" = passwd ] && echo '{users}' || echo '{groups}'\n")
    path.chmod(0o755)


class InstallScript(unittest.TestCase):
    def setUp(self):
        self.addCleanup(os.umask, os.umask(0o022))
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        self.home = self.tmp / "home"
        self.home.mkdir()
        self.bin = self.home / ".local" / "bin"
        self.fakes = self.tmp / "fakes"
        self.fakes.mkdir()

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def archive(self, version="0.1.0", arch="x86_64"):
        """An archive laid out as `make dist` lays it out, and a SHA256SUMS file for it."""
        name = f"workroom-{version}-{arch}-linux"
        folder = self.tmp / "build" / name
        folder.mkdir(parents=True)
        stand_in(folder / "workroom", version)
        stand_in(folder / "workroom-fence", version)
        (folder / "LICENSE").write_text("Apache-2.0\n")
        path = self.tmp / f"{name}.tar.gz"
        with tarfile.open(path, "w:gz") as t:
            t.add(folder, arcname=name)
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        sums = self.tmp / "SHA256SUMS"
        sums.write_text(f"{digest}  {path.name}\n")
        return path, sums

    def run_script(self, *words, path_has_bin=False, script=SCRIPT, **more):
        env = {
            "HOME": str(self.home),
            "TMPDIR": str(self.tmp),
            "PATH": os.pathsep.join(
                ([str(self.bin)] if path_has_bin else []) + [str(self.fakes), "/usr/bin", "/bin"]
            ),
            **more,
        }
        return subprocess.run(["sh", str(script), *words], env=env, capture_output=True, text=True, timeout=120)

    def test_an_archive_that_matches_its_sums_is_installed_side_by_side(self):
        archive, sums = self.archive()
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("matches SHA256SUMS", r.stdout)
        for p in ("workroom", "workroom-fence"):
            self.assertTrue(os.access(self.bin / p, os.X_OK), p)
        self.assertIn("Installed: workroom 0.1.0", r.stdout)
        # Not on PATH: the line to add is printed, and the next steps name the program by its path.
        self.assertIn(f'export PATH="{self.bin}:$PATH"', r.stdout)
        self.assertRegex(r.stdout, rf"Next:\n  {self.bin}/workroom start .*\n  {self.bin}/workroom setup ")
        self.assertEqual(list(self.bin.glob(".*.new")), [], "no half-written copy is left")

    def test_an_archive_that_does_not_match_is_refused_and_nothing_is_installed(self):
        archive, sums = self.archive()
        sums.write_text(f"{'0' * 64}  {archive.name}\n")
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("does not match its SHA256SUMS line", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())

    def test_sums_without_a_line_for_the_archive_are_refused(self):
        archive, sums = self.archive()
        sums.write_text(f"{'0' * 64}  workroom-9.9.9-x86_64-linux.tar.gz\n")
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("has no line for", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())

    def test_running_it_again_replaces_the_programs_with_the_new_ones(self):
        old, sums = self.archive("0.1.0")
        self.assertEqual(self.run_script("--archive", str(old), "--sha256sums", str(sums)).returncode, 0)
        new, sums = self.archive("0.2.0")
        r = self.run_script("--archive", str(new), "--sha256sums", str(sums), path_has_bin=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("Installed: workroom 0.2.0", r.stdout)
        # On PATH now: no PATH line, and the next steps say plain `workroom`.
        self.assertNotIn("export PATH", r.stdout)
        self.assertIn("  workroom setup", r.stdout)

    def test_a_dry_run_changes_nothing(self):
        archive, sums = self.archive()
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums), "--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("then mv -f it to", r.stdout)
        self.assertIn("Nothing was changed", r.stdout)
        self.assertFalse(self.bin.exists())

    def test_uninstall_takes_the_programs_out_and_keeps_the_data(self):
        archive, sums = self.archive()
        self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        data = self.home / ".local" / "share" / "workroom"
        data.mkdir(parents=True)
        (data / "workroom.db").write_text("kept")
        r = self.run_script("--uninstall")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertFalse((self.bin / "workroom").exists())
        self.assertFalse((self.bin / "workroom-fence").exists())
        self.assertEqual((data / "workroom.db").read_text(), "kept")
        self.assertIn("Your data and settings are kept", r.stdout)

    def test_uninstall_takes_the_service_out_first(self):
        archive, sums = self.archive()
        self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        unit = self.home / ".config" / "systemd" / "user" / "workroom.service"
        unit.parent.mkdir(parents=True)
        unit.write_text("[Service]\n")
        calls = self.bin / "calls.txt"
        self.run_script("--uninstall")
        # The stand-in wrote its words before it was removed with the folder's programs.
        self.assertEqual(calls.read_text().split("\n")[0], "service uninstall")

    def kept(self):
        """Data, settings, a neighbour's folder in ~/.cache, and what a build leaves in Workroom's folder there."""
        cache = self.home / ".cache" / "workroom"
        built = [cache / "source", cache / "node-v22.24.0-linux-x64", cache / ".node.Ab12Cd"]
        others = [self.home / ".local/share/workroom", self.home / ".config/workroom", self.home / ".cache/neighbour"]
        for folder in built + others:
            folder.mkdir(parents=True)
            (folder / "file").write_bytes(b"x" * 300_000)
        return cache, built, others

    def test_uninstall_says_what_stays_and_how_big_it_is_and_deletes_none_of_it(self):
        _, built, others = self.kept()
        r = self.run_script("--uninstall")
        self.assertEqual(r.returncode, 0, r.stderr)
        for folder in built + others[:2]:
            self.assertRegex(r.stdout, rf"\n  {folder} \(\d+K\)\n")
        for folders in (built, others[:2]):
            self.assertIn("\n  rm -rf " + " ".join(f"'{f}'" for f in folders) + "\n", r.stdout)
        self.assertTrue(all((f / "file").exists() for f in built + others))
        # A size that cannot be read is left out.
        (self.fakes / "du").write_text("#!/bin/sh\necho '4.0K\ttotal'\nexit 1\n")
        (self.fakes / "du").chmod(0o755)
        self.assertIn(f"\n  {built[0]}\n", self.run_script("--uninstall").stdout)

    def test_purge_cache_removes_what_it_was_built_with_and_nothing_else(self):
        cache, built, others = self.kept()
        self.bin.mkdir(parents=True)
        stand_in(self.bin / "workroom", "0.1.0")
        r = self.run_script("--uninstall", "--purge-cache", "--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn(f"would run: rm -rf {built[0]}\n", r.stdout)
        self.assertNotIn("removed", r.stdout)
        self.assertIn("Nothing was changed", r.stdout)
        self.assertTrue(all((f / "file").exists() for f in built + others) and (self.bin / "workroom").exists())
        # Only with --uninstall, and XDG_CACHE_HOME that is no whole path counts as not set.
        self.assertIn("goes with --uninstall", self.run_script("--purge-cache").stderr)
        (cache / "mine").write_text("kept")
        r = self.run_script("--uninstall", "--purge-cache", XDG_CACHE_HOME="some/where")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual([p.name for p in cache.iterdir()], ["mine"])
        self.assertTrue(all((f / "file").exists() for f in others))
        (cache / "mine").unlink()
        built[0].mkdir()
        self.run_script("--uninstall", "--purge-cache")
        self.assertFalse(cache.exists())

    def test_purge_cache_goes_through_no_link(self):
        cache, built, _ = self.kept()
        real = self.tmp / "real"
        for link in (built[0], cache, cache.parent):
            with self.subTest(link.name):
                link.rename(real)
                link.symlink_to(real)
                r = self.run_script("--uninstall", "--purge-cache")
                self.assertEqual(r.returncode, 1, r.stdout)
                self.assertIn(f"{link} is a link", r.stderr)
                self.assertTrue(link.is_symlink() and list(real.rglob("file")))
                # Without the option it says what stays there, how big it is, and a command that removes it.
                r = self.run_script("--uninstall")
                if link == built[0]:
                    self.source_link_is_left_alone(r.stdout, link, real)
                    self.assertNotIn(f"\n  {link}", r.stdout)
                    real.rename(link)
                    continue
                self.assertRegex(r.stdout, rf"\n  {built[0]} \(\d\d\dK\)\n")
                self.remove_as_told(r.stdout.split("built with is kept")[1])
                self.assertEqual([f for f in built if f.exists()], [])
                self.assertEqual(list(real.rglob("file")), [real / "neighbour/file"] if link == cache.parent else [])
                link.unlink()
                real.rename(link)
                shutil.rmtree(self.home)
                self.kept()

    def source_link_is_left_alone(self, text, link, clone):
        """The text says where the link leads; no command in it removes that folder, and the one for the link only the link."""
        self.assertIn(f"{link} is a link to {clone}. That folder may hold work of yours, so it is left alone.\n", text)
        self.assertEqual([line for line in text.splitlines() if "rm " in line and str(clone) in line], [])
        self.remove_as_told(text, "rm '.*")
        self.assertTrue((clone / "file").exists() and not link.is_symlink())

    def remove_as_told(self, text, command="rm -rf '.*"):
        """Run the first removal command in the text, as a person who pastes it would."""
        self.assertNotIn("sudo", text)
        subprocess.run(["sh", "-c", re.search(command, text).group()], check=True, timeout=60)

    def test_data_behind_a_link_is_said_to_be_there_and_the_command_removes_it(self):
        _, _, others = self.kept()
        real = self.tmp / "it's $HOME `here`"  # and the command can be pasted whatever is in the path
        others[0].rename(real)
        others[0].symlink_to(real)
        r = self.run_script("--uninstall")
        self.assertRegex(r.stdout, rf"\n  {others[0]}, a link to {re.escape(str(real))} \(\d\d\dK\)\n")
        self.remove_as_told(r.stdout)
        self.assertFalse(real.exists() or others[0].is_symlink() or others[1].exists())

    def test_purge_cache_leaves_another_users_folder(self):
        _, built, _ = self.kept()
        # The shell's own question, -O, answered no for the source: a test cannot give a folder away.
        script = self.tmp / "install.sh"
        script.write_text(SCRIPT.read_text().replace('[ ! -O "$g" ]', f'[ "$g" = "{built[0]}" ]')
                          .replace('[ ! -O "$real" ]', f'[ "$real" = "{built[0]}" ]'))
        r = self.run_script("--uninstall", script=script)
        self.assertRegex(r.stdout, rf"\n  {built[0]} \(\d+K\)\n(.*\n)*  sudo rm -rf '{built[0]}' ")
        r = self.run_script("--uninstall", "--purge-cache", script=script)
        self.assertEqual(r.returncode, 1, r.stdout)
        self.assertIn(f"{built[0]} belongs to someone else", r.stderr)
        self.assertEqual([f.exists() for f in built], [True, False, False])

    def test_uninstall_with_nothing_there_or_no_whole_home(self):
        r = self.run_script("--uninstall", "--purge-cache")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("No data or settings are in their usual places", r.stdout)
        self.assertNotIn("rm -rf", r.stdout)
        self.kept()
        for home in ("", "home"):
            r = subprocess.run(["sh", str(SCRIPT), "--uninstall", "--purge-cache", "--dir", str(self.bin)], cwd=self.tmp,
                               env={"HOME": home, "PATH": "/usr/bin:/bin"}, capture_output=True, text=True, timeout=60)
            self.assertEqual((r.returncode, "rm -rf" in r.stdout), (0, False), r.stderr)
            self.assertTrue((self.home / ".cache/workroom/source/file").exists())

    def test_service_asks_the_installed_program_to_install_the_service(self):
        archive, sums = self.archive()
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums), "--service")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual((self.bin / "calls.txt").read_text(), "service install\n")

    def test_a_machine_it_is_not_built_for_is_refused(self):
        (self.fakes / "uname").write_text('#!/bin/sh\ncase $1 in -s) echo Linux ;; -m) echo riscv64 ;; esac\n')
        (self.fakes / "uname").chmod(0o755)
        archive, sums = self.archive()
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("no build for riscv64", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())

    def test_from_a_clone_it_builds_that_clone_with_cargo(self):
        for tool in ("cargo", "cc"):
            (self.fakes / tool).write_text("#!/bin/sh\nexit 0\n")
            (self.fakes / tool).chmod(0o755)
        r = self.run_script("--from-source", "--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn(f"Building Workroom from this clone: {ROOT}", r.stdout)
        self.assertIn(f"would run: cd {ROOT} && cargo build --locked --release --workspace", r.stdout)

    def test_without_rust_or_a_compiler_it_says_what_to_install(self):
        # A PATH with no cargo and no cc: the script must name both, and stop before building.
        bare = self.tmp / "bare"
        bare.mkdir()
        for tool in ("sh", "uname", "dirname", "cat", "mkdir", "rm", "mktemp", "basename"):
            found = shutil.which(tool)
            if found:
                (bare / tool).symlink_to(found)
        env = {"HOME": str(self.home), "TMPDIR": str(self.tmp), "PATH": str(bare)}
        # And with no bubblewrap, socat or git where the script looks for them: said at the same stop.
        script = SCRIPT.read_text()
        self.assertIn('"/usr/bin/${p%%:*}"', script)
        script = script.replace('"/usr/bin/${p%%:*}"', f'"{bare}/${{p%%:*}}"')
        r = subprocess.run(["sh", "-s", "--", "--from-source"], input=script, env=env, capture_output=True, text=True, timeout=60)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("rustup", r.stderr)
        self.assertIn("a C compiler", r.stderr)
        self.assertRegex(r.stderr, "to run: .* bubblewrap socat git\n")
        self.assertFalse((self.bin / "workroom").exists())
        # Said before anything is fetched: nothing was cloned for a build that could not run.
        self.assertFalse((self.home / ".cache" / "workroom").exists())

    def fake_curl(self, answer):
        """A curl that says /releases/latest leads to ANSWER, and fails for anything else."""
        (self.fakes / "curl").write_text(
            "#!/bin/sh\n"
            'for a in "$@"; do case $a in */releases/latest) printf %s "' + answer + '"; exit 0 ;; esac; done\n'
            "exit 22\n"
        )
        (self.fakes / "curl").chmod(0o755)
        for tool in ("cargo", "cc"):
            (self.fakes / tool).write_text("#!/bin/sh\nexit 0\n")
            (self.fakes / tool).chmod(0o755)

    def run_piped(self, *words):
        """The script as `curl ... | sh` runs it: from its text, with no file name to find a clone by."""
        env = {"HOME": str(self.home), "TMPDIR": str(self.tmp), "PATH": os.pathsep.join([str(self.fakes), "/usr/bin", "/bin"]),
               "WORKROOM_RELEASES_URL": "https://example.invalid/releases"}
        return subprocess.run(["sh", "-s", "--", *words], input=SCRIPT.read_text(), env=env, capture_output=True,
                              text=True, timeout=60)

    def test_with_a_release_it_downloads_that_release(self):
        self.fake_curl("https://example.invalid/releases/tag/v1.2.3")
        r = self.run_piped("--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("would download https://example.invalid/releases/download/v1.2.3/workroom-1.2.3-", r.stdout)

    def test_only_a_page_that_says_there_is_no_release_leads_to_a_build(self):
        self.fake_curl("https://example.invalid/releases")
        r = self.run_piped("--dry-run")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("There is no release of Workroom yet", r.stdout)
        self.assertIn("cargo build --locked --release --workspace", r.stdout)

    def test_a_lookup_that_fails_stops_and_builds_nothing(self):
        for answer in ("", "https://example.invalid/login?return_to=releases", "https://example.invalid/releases/tag/x"):
            self.fake_curl(answer)
            r = self.run_piped("--dry-run")
            self.assertNotEqual(r.returncode, 0, answer)
            self.assertIn("could not find out whether there is a release", r.stderr)
            self.assertNotIn("cargo build", r.stdout)

    def test_a_folder_others_can_write_in_is_refused(self):
        archive, sums = self.archive()
        self.bin.mkdir(parents=True)
        self.bin.chmod(0o777)
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("others can write in", r.stderr)
        self.assertIn(f'chmod go-w "{self.bin}"', r.stderr)
        self.assertFalse((self.bin / "workroom").exists())
        # Sticky, as /tmp is, only whoever owns a file may replace it.
        self.bin.chmod(0o1777)
        self.assertEqual(self.run_script("--archive", str(archive), "--sha256sums", str(sums)).returncode, 0)

    def test_under_ubuntus_own_mask_what_it_makes_is_closed_to_others(self):
        archive, _ = self.archive()
        os.umask(0o002)
        r = self.run_script("--archive", str(archive))
        self.assertEqual(r.returncode, 0, r.stderr)
        for made in (self.bin.parent, self.bin, self.bin / "workroom", self.bin / "workroom-fence"):
            self.assertEqual(made.stat().st_mode & 0o777, 0o755, made)

    def test_under_ubuntus_own_mask_the_folder_of_the_source_is_closed_to_others(self):
        self.archive()
        built = self.tmp / "build" / "workroom-0.1.0-x86_64-linux"
        self.fake_curl("https://example.invalid/releases")
        (self.fakes / "git").write_text('#!/bin/sh\nfor last; do :; done\n[ "$1" != clone ] || mkdir "$last"\n')
        (self.fakes / "cargo").write_text(f'#!/bin/sh\nmkdir -p target/release && cp "{built}"/workroom* target/release\n')
        (self.fakes / "git").chmod(0o755)
        os.umask(0o002)
        r = self.run_piped()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("Installed: workroom 0.1.0", r.stdout)
        cache = self.home / ".cache" / "workroom"
        self.assertEqual([p.stat().st_mode & 0o777 for p in (cache, cache / "source")], [0o755, 0o755])
        # And it says, in one line, what the build keeps and how to remove it; where ~/.cache is a link too.
        told = rf"The build's own folders are kept \(\S+\) and .* faster. To remove them: rm -rf '{cache}/source'\n"
        self.assertRegex(r.stdout, told)
        cache.parent.rename(self.tmp / "disk")
        cache.parent.symlink_to(self.tmp / "disk")
        shutil.rmtree(cache)
        self.assertRegex(self.run_piped().stdout, told)
        # From the person's own clone: what was compiled, the page's packages, and the Node.js kept in the cache.
        clone, node = self.tmp / "clone", cache / "node-v22.24.0-linux-x64"
        packages = clone / "crates/workroom/web-app/node_modules"
        for folder in (clone / "scripts", packages, node):
            folder.mkdir(parents=True)
        (clone / "Cargo.toml").touch()
        shutil.copy(SCRIPT, clone / "scripts")
        r = self.run_script("--from-source", script=clone / "scripts/install.sh")
        self.assertIn(f"To remove them: rm -rf '{clone}/target' '{packages}' '{node}'\n", r.stdout)
        # Where the source in the cache is a link to that clone, no command removes the clone, and its size is not counted.
        shutil.rmtree(cache / "source")
        shutil.rmtree(node)
        (clone / ".git").mkdir()
        (clone / "file").touch()
        (cache / "source").symlink_to(clone)
        r = self.run_piped()
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertNotIn("folders are kept", r.stdout)
        self.source_link_is_left_alone(r.stdout, cache / "source", clone)

    def test_a_folder_only_the_persons_own_group_can_write_in_is_taken(self):
        archive, _ = self.archive()
        self.bin.mkdir(parents=True)
        for case, (users, groups, own) in OWN_GROUP.items():
            with self.subTest(case):
                stand_in_getent(self.fakes, users, groups)
                (self.bin / "workroom").unlink(missing_ok=True)
                self.bin.chmod(0o775)
                r = self.run_script("--archive", str(archive))
                self.assertEqual((r.returncode == 0, (self.bin / "workroom").exists()), (own, own), r.stderr)
                self.assertEqual("others can write in" in r.stderr, not own)
        # Not when everybody can write in it, nor when an access list (the + of ls) lets someone else in.
        stand_in_getent(self.fakes, *OWN_GROUP["their own"][:2])
        self.bin.chmod(0o777)
        self.assertIn("others can write in", self.run_script("--archive", str(archive)).stderr)
        self.bin.chmod(0o775)
        (self.fakes / "ls").write_text("#!/bin/sh\necho 'drwxrwxr-x+ 2 me me 40 Jan 1 00:00 bin'\n")
        (self.fakes / "ls").chmod(0o755)
        self.assertIn("others can write in", self.run_script("--archive", str(archive)).stderr)
        # BusyBox's ls never shows an access list (and knows no --version): there it cannot be ruled out.
        (self.fakes / "ls").write_text("#!/bin/sh\n[ \"$1\" != --version ] || exit 1\necho 'drwxrwxr-x 2 me me 40 Jan 1 00:00 bin'\n")
        self.assertIn("others can write in", self.run_script("--archive", str(archive)).stderr)

    def test_a_folder_that_is_a_link_is_refused_with_words_that_help(self):
        archive, _ = self.archive()
        (self.home / "programs").mkdir()
        self.bin.parent.mkdir()
        self.bin.symlink_to(self.home / "programs")
        r = self.run_script("--archive", str(archive))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("is a link", r.stderr)
        self.assertNotIn("chmod", r.stderr)

    def test_a_bad_folder_is_refused_before_anything_is_fetched_built_or_written(self):
        archive, sums = self.archive()
        log, work_tmp = self.tmp / "calls.txt", self.tmp / "work_tmp"
        work_tmp.mkdir()
        for tool in ("git", "cargo", "cc", "curl", "wget"):
            (self.fakes / tool).write_text(f'#!/bin/sh\necho "{tool} $*" >> "{log}"\nexit 0\n')
            (self.fakes / tool).chmod(0o755)
        (self.home / "programs").mkdir()
        link = self.home / "link"
        link.symlink_to(self.home / "programs")
        open_dir = self.home / "open"
        open_dir.mkdir()
        open_dir.chmod(0o777)
        other = next((p for p in ("/usr/bin", "/etc", "/")
                      if os.path.isdir(p) and not os.path.islink(p) and os.stat(p).st_uid != os.getuid()), None)
        cases = [("is a link", str(link)), ("others can write in", str(open_dir))]
        if other:
            cases.insert(0, ("belongs to someone else", other))
        modes = [
            ("source", False, ("--from-source",)),
            ("source dry-run", False, ("--from-source", "--dry-run")),
            ("auto", False, ()),
            ("auto dry-run", False, ("--dry-run",)),
            ("release", False, ("--version", "1.2.3")),
            ("release dry-run", False, ("--version", "1.2.3", "--dry-run")),
            ("archive", True, ("--archive", str(archive), "--sha256sums", str(sums))),
            ("archive dry-run", True, ("--archive", str(archive), "--sha256sums", str(sums), "--dry-run")),
        ]
        env = {"HOME": str(self.home), "TMPDIR": str(work_tmp),
               "PATH": os.pathsep.join([str(self.fakes), "/usr/bin", "/bin"]),
               "WORKROOM_RELEASES_URL": "https://example.invalid/releases"}
        for want, folder in cases:
            for label, from_file, words in modes:
                with self.subTest(refusal=want, mode=label):
                    log.unlink(missing_ok=True)
                    shutil.rmtree(self.home / ".cache", ignore_errors=True)
                    cmd = ["sh", str(SCRIPT), *words, "--dir", folder] if from_file else ["sh", "-s", "--", *words, "--dir", folder]
                    r = subprocess.run(cmd, input=None if from_file else SCRIPT.read_text(), env=env,
                                       capture_output=True, text=True, timeout=60)
                    self.assertNotEqual(r.returncode, 0)
                    self.assertEqual(r.stdout, "")
                    self.assertIn(want, r.stderr)
                    self.assertFalse(log.exists(), log.read_text() if log.exists() else "")
                    self.assertEqual(list(work_tmp.iterdir()), [])
                    self.assertFalse((self.home / ".cache").exists())

    def test_a_folder_opened_during_the_build_is_still_refused_before_installing(self):
        self.archive()
        built = self.tmp / "build" / "workroom-0.1.0-x86_64-linux"
        self.fake_curl("https://example.invalid/releases")
        self.bin.mkdir(parents=True)
        self.bin.chmod(0o755)
        (self.fakes / "git").write_text('#!/bin/sh\nfor last; do :; done\n[ "$1" != clone ] || mkdir "$last"\n')
        (self.fakes / "git").chmod(0o755)
        (self.fakes / "cargo").write_text(
            f'#!/bin/sh\nmkdir -p target/release && cp "{built}"/workroom* target/release && chmod 777 "{self.bin}"\n'
        )
        r = self.run_piped()
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("others can write in", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())
        self.assertFalse((self.bin / "workroom-fence").exists())

    def test_a_file_planted_where_a_copy_is_made_is_not_written_through(self):
        archive, sums = self.archive()
        self.bin.mkdir(parents=True)
        target = self.tmp / "target.txt"
        target.write_text("untouched")
        target.chmod(0o600)
        (self.bin / ".workroom.new").symlink_to(target)
        r = self.run_script("--archive", str(archive), "--sha256sums", str(sums))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(target.read_text(), "untouched")
        self.assertEqual(target.stat().st_mode & 0o777, 0o600)

    def test_an_archive_whose_program_is_a_link_is_refused(self):
        archive, sums = self.archive()
        folder = self.tmp / "build" / "workroom-0.1.0-x86_64-linux"
        (folder / "workroom-fence").unlink()
        (folder / "workroom-fence").symlink_to("/bin/sh")
        linked = self.tmp / "linked.tar.gz"
        with tarfile.open(linked, "w:gz") as t:
            t.add(folder, arcname=folder.name)
        r = self.run_script("--archive", str(linked))
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("or it is a link", r.stderr)
        self.assertFalse((self.bin / "workroom").exists())

    def test_a_ref_is_never_read_as_an_option(self):
        r = self.run_script("--from-source", "--ref", "--upload-pack=touch")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("--ref takes a branch or tag name", r.stderr)

    def test_help_names_every_option(self):
        r = self.run_script("--help")
        self.assertEqual(r.returncode, 0)
        for option in ("--dir", "--version", "--from-source", "--archive", "--sha256sums", "--service", "--dry-run", "--uninstall", "--purge-cache"):
            self.assertIn(option, r.stdout)


if __name__ == "__main__":
    unittest.main()
