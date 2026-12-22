"""scripts/cc-lld: links with Rust's own linker where it can, and as plain `cc` everywhere else."""

import os
import pathlib
import subprocess
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parents[2] / "scripts" / "cc-lld"
# A C compiler that says what it was asked for. The second refuses the linker, as one that does not know it does.
CC = '#!/bin/sh\necho "cc $*"\n'
OLD_CC = '#!/bin/sh\nfor a; do [ "$a" = -fuse-ld=lld ] && exit 1; done\necho "cc $*"\n'


class CcLld(unittest.TestCase):
    def run_with(self, cc: str, own_linker: bool) -> tuple[str, str]:
        with tempfile.TemporaryDirectory() as t:
            top = pathlib.Path(t)
            files = {"bin/cc": cc}
            if own_linker:
                files |= {"rust/rust-lld": "#!/bin/sh\n", "rust/gcc-ld/ld.lld": "#!/bin/sh\n"}
            for name, text in files.items():
                (top / name).parent.mkdir(parents=True, exist_ok=True)
                (top / name).write_text(text)
                (top / name).chmod(0o755)
            # Only the shell itself is outside: no `rust-lld` of the machine is found.
            env = {"PATH": f"{top}/rust:{top}/bin"}
            ran = subprocess.run(["/bin/sh", str(SCRIPT), "-o", "a b"], env=env, capture_output=True, text=True)
            self.assertEqual((ran.returncode, ran.stderr), (0, ""))
            return ran.stdout.strip(), f"-B{top}/rust/gcc-ld"

    def test_it_uses_the_linker_that_comes_with_rust(self):
        said, folder = self.run_with(CC, own_linker=True)
        self.assertEqual(said, f"cc {folder} -fuse-ld=lld -o a b")

    def test_without_that_linker_it_is_plain_cc(self):
        self.assertEqual(self.run_with(CC, own_linker=False)[0], "cc -o a b")

    def test_with_a_compiler_that_cannot_use_it_it_is_plain_cc(self):
        self.assertEqual(self.run_with(OLD_CC, own_linker=True)[0], "cc -o a b")

    def test_cargo_can_start_it_and_reads_its_kind_from_its_name(self):
        self.assertTrue(os.access(SCRIPT, os.X_OK))
        self.assertTrue(SCRIPT.name.startswith("cc"))
        config = (SCRIPT.parents[1] / ".cargo" / "config.toml").read_text()
        self.assertIn('[target.aarch64-unknown-linux-gnu]\nlinker = "scripts/cc-lld"', config)


if __name__ == "__main__":
    unittest.main()
