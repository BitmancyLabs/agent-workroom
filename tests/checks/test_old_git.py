"""Nothing here uses what git learned after 2.34, which Ubuntu 22.04 has: the oldest system Workroom runs on. CI runs only the
worktree crate's tests with that git, so a newer word in another test or a stand-in fails on such a computer alone."""
# seconds: 1
import pathlib, re, subprocess, unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
# What it learned later, and a word on what to use.
LATER = {
    r"merge-tree\W+--write-tree|merge-tree\W+--name-only": "git 2.38 merges with merge-tree; merge in a folder of its own (crates/workroom/tests/fake_gh_pulls.py, clashes)",
    r"worktree\W+list\W+(--porcelain\W+)?-z\b": "git 2.36 has worktree list -z",
    r"worktree\W+add\W[^\n]*--orphan": "git 2.42 has worktree add --orphan",
}


class OldGit(unittest.TestCase):
    def test_no_newer_words_of_git(self):
        listed = subprocess.run(["git", "ls-files", "-z", "crates", "scripts"], cwd=ROOT, capture_output=True, text=True, check=True)
        found = []
        for name in filter(lambda n: n.endswith((".rs", ".py", ".sh", ".mjs")), listed.stdout.split("\0")):
            path = ROOT / name
            text = path.read_text(errors="replace") if path.is_file() else ""
            # What is only said in a comment runs nothing.
            text = re.sub(r"(?m)^\s*(//|#).*$", "", text)
            for words, instead in LATER.items():
                for m in re.finditer(words, text):
                    found.append(f"{name}:{text.count(chr(10), 0, m.start()) + 1}: {instead}")
        self.assertEqual(found, [])

    def test_it_sees_one(self):
        for line in ['["git", "-C", d, "merge-tree", "--write-tree", a]', "git worktree list --porcelain -z", 'git("worktree", "add", "--orphan", at)']:
            self.assertTrue(any(re.search(w, line) for w in LATER), line)


if __name__ == "__main__":
    unittest.main()
