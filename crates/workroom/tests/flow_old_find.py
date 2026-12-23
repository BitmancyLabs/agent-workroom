"""The flow check's `old_find` part, in a Workroom of its own: `flow.py WORKROOM --only old_find` runs it alone.
What the parts share is in flowlib.py."""
from flowlib import answer_all, check, git, new_repo, Workroom


# fits: crates/agent/src/guards.rs crates/workroom/src/engine/turn/keep_work.rs
# seconds: 12
def old_find(base, others):
    """What looks like a sign-in token holds back a file only when it is new in it: the person reads which file and
    which line, never the find. An ordinary name that holds a token's beginning holds back nothing. In an update that both
    sides must be combined in, only what the project still has counts as there before."""
    h = Workroom(base / "h-find").start(); others.append(h)
    repo = new_repo(base / "repo-find")
    # Put together here, so that no scan of this repository stops on it.
    token = "gh" + "p_" + "Ab3dE6gH9k" * 3 + "Xy12Zq"
    name = "test_a_command_weighs_what_its_test_file_took"
    (repo / "old.txt").write_text(f"first\nkey = {token}\nlast\n")
    (repo / "names.py").write_text(f"def {name}():\n    return 1\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "files")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    def turn(title, prompt):
        v = answer_all(h, h.new_task(p, prompt, title=title, start=True))
        wt, notes = v["task"]["worktree"], [e["data"]["text"] for e in v["events"] if e["kind"] == "note"]
        return v["turns"][-1], notes, lambda f: git(wt, "show", f"HEAD:{f}"), token in str(v)

    last, notes, has, shown = turn("Around it", "bash sed -i 's/first/FIRST/; s/last/LAST/' old.txt; sed -i 's/return 1/return 2/' names.py")
    check(last["state"] == "done" and has("old.txt").strip() == f"FIRST\nkey = {token}\nLAST" and "return 2" in has("names.py"),
          "work on the other lines of a file that held such text before is kept, and so is a file with an ordinary name in it",
          f"{last} {notes}")
    said = [n for n in notes if "sign-in token" in n]
    check(len(said) == 1 and said[0].startswith("Kept, though ") and "old.txt (line 2: ghp_\u2026)" in said[0] and not shown,
          "it is said, with the file and the line and without the find", str(notes))

    last, notes, has, shown = turn("One more", "bash sed -i 's/first/FIRST/; s/^key = \\(.*\\)/&\\nmore = \\1/' old.txt; echo fine > other.txt")
    check(last["state"] == "failed" and "were not kept: old.txt (line 3: ghp_\u2026)" in last["outcome"] and not shown
          and has("old.txt").startswith("first\n") and has("other.txt").strip() == "fine",
          "the same text on one more line is new: that file is put back, the rest is kept, and the outcome names the line",
          f"{last} {notes}")

    def combined(title, main):
        """A task and then the project (`main`, its new text) change the last line of old.txt; the agent keeps both sides."""
        t = h.new_task(p, "bash sed -i '$s/.*/the task was here/' old.txt", title=title, start=True)
        answer_all(h, t)
        (repo / "old.txt").write_text(main); git(repo, "commit", "-q", "-a", "-m", title)
        h.ok("POST", f"/api/tasks/{t}/update"); answer_all(h, t)
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "bash sed -i '/^<<<<<<<\\|^=======\\|^>>>>>>>/d' old.txt"}); v = answer_all(h, t)
        wt = v["task"]["worktree"]
        return v["turns"][-1], git(wt, "show", "HEAD:old.txt"), git(wt, "log", "-1", "--format=%P").split()

    last, text, parents = combined("Both changed", f"first\nkey = {token}\nthe project was here\n")
    check(last["state"] == "done" and len(parents) == 2 and token in text and "the task" in text and "the project" in text,
          "in an update, a line that the project still has is kept", f"{last} {parents}")

    last, text, parents = combined("Taken out", "first\nthe key is gone\n")
    check(last["state"] == "failed" and len(parents) == 1 and "were not kept: old.txt (line 2: ghp_\u2026)" in last["outcome"],
          "a line that the project took out meanwhile does not come back with the task's side", f"{last} {parents}")
