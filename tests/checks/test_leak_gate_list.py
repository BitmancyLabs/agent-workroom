"""`.leakgate-line-allow` holds the audited false hits of the leak gate a maintainer's push runs (docs/publishing.md).

An entry excuses one exact line of one file. Once that line is edited or moved the entry excuses nothing, and the gate,
which reads the whole tree, refuses every push from that clone. GitHub does not run the gate, so nobody sees it before
then. This says it in the change that edits the line."""
import hashlib
import pathlib
import re
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
LIST = ROOT / ".leakgate-line-allow"
ENTRY = re.compile(r"([0-9a-f]{64}) (\S+) \[([a-z0-9-]+)\] (\S.*)")
# Built by `make web`: its lines change with almost every change to the page, and nobody edits them.
BUILT = "crates/workroom/web/ui"


def line_hashes(path):
    """The SHA-256 of each line as the gate takes it: split at the newline, a carriage return before it dropped."""
    return {hashlib.sha256(line.removesuffix(b"\r")).hexdigest() for line in path.read_bytes().split(b"\n")}


def wrong(root, text):
    """What is wrong with the entries in `text`, for the files under `root`: one sentence each."""
    said, seen, hashes = [], set(), {}
    for n, line in enumerate(text.splitlines(), 1):
        if not line.strip() or line.startswith("#"):
            continue
        m = ENTRY.fullmatch(line)
        if not m:
            said.append(f"line {n} is not `<sha256> <path> [<rule>] <reason>`")
            continue
        digest, rel, rule, _ = m.groups()
        if (digest, rel, rule) in seen:
            said.append(f"line {n} says again what an earlier line says")
        seen.add((digest, rel, rule))
        if rel.startswith(BUILT):
            continue
        if rel not in hashes:
            hashes[rel] = line_hashes(root / rel) if (root / rel).is_file() else set()
        if digest not in hashes[rel]:
            said.append(f"line {n} excuses a line that {rel} no longer has. Take the entry out. If the line was only "
                        "edited or moved, read it as it is now: when it holds no secret and no real address, add its new "
                        "hash (`printf %s 'THE LINE' | sha256sum`), its path and the reason")
    return said


class TestLeakGateList(unittest.TestCase):
    def test_every_entry_excuses_a_line_that_is_there(self):
        said = wrong(ROOT, LIST.read_text(encoding="utf-8"))
        self.assertEqual(said, [], f"{LIST.name}:\n" + "\n".join(said))

    def test_what_is_wrong_is_said(self):
        here = pathlib.Path(__file__).relative_to(ROOT).as_posix()
        first = pathlib.Path(__file__).read_bytes().split(b"\n")[0]
        good = f"{hashlib.sha256(first).hexdigest()} {here} [credential] a reason"
        gone = f"{'0' * 64} {here} [credential] a reason"
        self.assertEqual(wrong(ROOT, f"# a comment\n\n{good}\n"), [])
        self.assertIn("no longer has", wrong(ROOT, gone)[0])
        self.assertIn("no longer has", wrong(ROOT, good.replace(here, "no/such.file"))[0])
        self.assertIn("says again", wrong(ROOT, f"{good}\n{good}")[0])
        self.assertIn("is not", wrong(ROOT, good.replace(" a reason", ""))[0])
        self.assertEqual(wrong(ROOT, gone.replace(here, BUILT + ".js")), [])


if __name__ == "__main__":
    unittest.main()
