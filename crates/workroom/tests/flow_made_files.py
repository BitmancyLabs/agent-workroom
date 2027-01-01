"""The flow check's `made_files` part, in a Workroom of its own: `flow.py WORKROOM --only made_files` runs it alone.
What the parts share is in flowlib.py."""
import http.client, pathlib, threading, time
from flowlib import answer_all, at_gate, check, GATE, git, idle, new_repo, open_gate, record_of, until, Workroom

# out.txt: every source on one line, so two changes to the sources always clash in it. list.txt: a line for each, far
# apart, so they never do. Neither can be made right by joining lines.
GEN = """set -e
cat src/*.txt | tr '\\n' ' ' > out.txt
{ echo "a: $(cat src/a.txt)"; for n in 1 2 3 4 5 6 7 8 9; do echo "$n"; done; echo "b: $(cat src/b.txt)"; } > list.txt
"""


# seconds: 40
def made_files(base, others):
    """A project says which files a command writes, and which command. Two tasks that both changed such files go in one
    after the other with no turn of an agent: Workroom combines the rest and runs the command, in a sandbox. Whatever
    goes wrong leaves both sides as they were."""
    home = base / "h-made"
    h = Workroom(home).start(); others.append(h)

    def sources(top):
        (top / "src").mkdir()
        (top / "src" / "a.txt").write_text("a0\n"); (top / "src" / "b.txt").write_text("b0\n")
        (top / "gen.sh").write_text(GEN); (top / "both.txt").write_text("both\n")
        (top / "out.txt").write_text("a0 b0 ")
        (top / "list.txt").write_text("a: a0\n" + "".join(f"{n}\n" for n in range(1, 10)) + "b: b0\n")

    repo = new_repo(base / "repo-made")
    sources(repo); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "sources")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    def says_made(project, files, command):
        return h.call("POST", f"/api/projects/{project}/made-files", {"files": files, "command": command})

    def pair(n, more="", made="out.txt", project=p):
        """Two tasks from the same start: one changes a, the other b, and each the made file."""
        # Finished first, so its words come first; what `more` says is only the second's.
        one = h.new_task(project, f"writenow src/a.txt a{n}\nwritenow {made} a{n} only", title=f"a{n}", mode="accept-edits", start=True)
        two = h.new_task(project, f"writenow src/b.txt b{n}\nwritenow {made} b{n} only" + more, title=f"b{n}", mode="accept-edits", start=True)
        for t in (one, two):
            h.wait(t, lambda v: idle(v) and v["turns"])
        return one, two

    def notes(t):
        return [e["data"] for e in h.task(t)["events"] if e["kind"] == "note"]

    def made_notes(t):
        return [n for n in notes(t) if n.get("made")]

    tip = lambda: git(repo, "rev-parse", "main").strip()
    # By the branch, so that it is told while Workroom is down too.
    branch = {}

    def head(t):
        if t not in branch:
            branch[t] = h.task(t)["task"]["branch"]
        return git(repo, "rev-parse", branch[t]).strip()
    left = lambda: [x.name for x in (home / "made").iterdir()]
    worktrees = lambda: git(repo, "worktree", "list")
    quiet = lambda: until(lambda: not left() and "/made/" not in worktrees(), "the folders beside to be gone", 20)

    # ------------------------------------------------------------------ nothing set: as for any project
    one, two = pair(1)
    check(h.finish(one)[0] == 200, "the first of two tasks goes in")
    was = tip()
    status, d = h.finish(two)
    check(status == 409 and d["api"]["combine"]["files"] == ["out.txt"] and "why" not in d["api"]["combine"] and tip() == was,
          "with nothing set, the second clashes in the made file and its agent is to combine it", f"{status} {d}")

    # ------------------------------------------------------------------ what the person may set
    for files, command, why in (("out.txt", "", "no command"), ("", "sh gen.sh", "no files"), ("../x", "sh gen.sh", "a path out"),
                                ("*.txt", "sh gen.sh", "a pattern"), (".git/config", "sh gen.sh", "git's own files")):
        status, d = says_made(p, files, command)
        check(status == 400 and d["error"], f"made files are refused with {why}", f"{status} {d}")
    status, d = says_made(p, "out.txt\nlist.txt\nnot-yet.txt", "sh gen.sh")
    check(status == 200 and d["not_there"] == ["not-yet.txt"], "set, it says which of them the project does not have", f"{status} {d}")
    d = says_made(p, "out.txt\nlist.txt", "sh gen.sh")[1]
    said = h.entries("project.made_files")
    check(d["made_files"] == "out.txt\nlist.txt" and d["made_command"] == "sh gen.sh" and said[-1]["actor"] == "person",
          "the files and the command are kept, and the record has who set them", f"{d} {said}")

    # ------------------------------------------------------------------ two tasks, one after the other
    turns = len(h.task(two)["turns"])
    status, d = h.finish(two)
    told = made_notes(two)
    check(status == 200 and (repo / "out.txt").read_text() == "a1 b1 " and (repo / "src/b.txt").read_text() == "b1\n",
          "with them set, it goes in: the made file is made of both tasks' sources", f"{status} {d} {(repo / 'out.txt').read_text()!r}")
    check(len(h.task(two)["turns"]) == turns, "no agent was asked")
    check(git(repo, "rev-list", "--count", f"{was}..main").strip() == "1" and git(repo, "rev-parse", "main~1").strip() == was
          and git(repo, "status", "--porcelain") == "", "it is one commit on the project's base, and the folder is clean")
    check(len(told) == 1 and "so Workroom combined the rest and wrote" in told[0]["text"] and "`sh gen.sh`" in told[0]["text"] and "out.txt" in told[0]["text"]
          and "\n" not in told[0]["text"], "the conversation says in one sentence what it did", told)
    r = record_of(h, two, "task.made_files")
    check(len(r) == 1 and r[0]["ok"] and r[0]["at"] == "finish" and r[0]["commit"] == tip(), "the record has the run", r)
    quiet()

    # The same at an update: the branch has both, and the task finishes after it with nothing more to do.
    one, two = pair(2)
    h.finish(one)
    turns = len(h.task(two)["turns"])
    h.ok("POST", f"/api/tasks/{two}/update")
    v = h.wait(two, idle)
    wt = pathlib.Path(v["task"]["worktree"])
    check((wt / "out.txt").read_text() == "a2 b2 " and len(v["turns"]) == turns and v["task"]["update_after"] == ""
          and git(repo, "merge-base", "main", v["task"]["branch"]).strip() == tip(),
          "brought up to date, the task holds both and the file made of both, with no turn", f"{(wt / 'out.txt').read_text()!r} {len(v['turns'])}")
    check([n["made"] for n in made_notes(two)] == ["wrote"] and h.entries("task.update", task=two)[-1]["detail"]["conflicts"] == [],
          "and says so once", made_notes(two))
    ran = len(record_of(h, two, "task.made_files"))
    check(h.finish(two)[0] == 200 and len(record_of(h, two, "task.made_files")) == ran and (repo / "out.txt").read_text() == "a2 b2 ",
          "after it the finish has nothing to write again")

    # Both changed a made file and git can join it: it would match neither, so the command runs all the same.
    one = h.new_task(p, "writenow src/a.txt a3\nedit list.txt a: a2|a: a3 by hand", title="a3", mode="accept-edits", start=True)
    two = h.new_task(p, "writenow src/b.txt b3\nedit list.txt b: b2|b: b3 by hand", title="b3", mode="accept-edits", start=True)
    for t in (one, two):
        h.wait(t, lambda v: v["permissions"] or idle(v) and v["turns"])
        answer_all(h, t)
    h.finish(one)
    status, d = h.finish(two)
    check(status == 200 and (repo / "list.txt").read_text().startswith("a: a3\n") and (repo / "list.txt").read_text().endswith("b: b3\n")
          and len(record_of(h, two, "task.made_files")) == 1,
          "two sides that both changed a made file and do not clash in it: the command writes it all the same", f"{status} {d} {(repo / 'list.txt').read_text()!r}")

    # Only one side changed made files: nothing runs.
    one = h.new_task(p, "writenow alone.txt x", title="alone", mode="accept-edits", start=True)
    h.wait(one, lambda v: idle(v) and v["turns"])
    (repo / "out.txt").write_text("a3 b3, by the project"); git(repo, "commit", "-qam", "out")
    check(h.finish(one)[0] == 200 and record_of(h, one, "task.made_files") == [], "a task that changed no made file runs no command")

    # ------------------------------------------------------------------ another file clashes too
    one, two = pair(4, "\nwritenow both.txt task-side\nonclash both.txt both-sides")
    h.prompt(one, "writenow both.txt main-side")
    h.wait(one, lambda v: idle(v) and len(v["turns"]) == 2)
    h.finish(one)
    was, at = tip(), head(two)
    status, d = h.finish(two)
    check(status == 409 and d["api"]["combine"]["files"] == ["both.txt"] and tip() == was and head(two) == at,
          "another file clashes too: only that one is named, and nothing changed", f"{status} {d}")
    turns = len(h.task(two)["turns"])
    h.ok("POST", f"/api/tasks/{two}/update")
    v = h.wait(two, lambda v: idle(v) and len(v["turns"]) > turns)
    asked = v["turns"][-1]["prompt"]
    check("these files have conflicts: both.txt.\n" in asked and "out.txt" in asked and "written by a command, not by hand" in asked,
          "the agent is asked about that one alone, and told that a command writes the other", asked)
    wt = pathlib.Path(v["task"]["worktree"])
    check((wt / "both.txt").read_text() == "both-sides\n" and (wt / "out.txt").read_text() == "a4 b4 " and len(v["turns"]) == turns + 1
          and v["task"]["made_due"] == "" and v["turns"][-1]["commit_sha"] == head(two),
          "when it is done Workroom writes the made one again, in the turn's own commit", f"{(wt / 'out.txt').read_text()!r} {v['turns'][-1]}")
    check(h.finish(two)[0] == 200 and (repo / "out.txt").read_text() == "a4 b4 " and (repo / "both.txt").read_text() == "both-sides\n", "and it goes in")

    # ------------------------------------------------------------------ a command that fails
    says_made(p, "out.txt\nlist.txt", "echo it is broken; exit 3")
    one, two = pair(5)
    h.finish(one)
    was, at = tip(), head(two)
    status, d = h.finish(two)
    ask = d.get("api", {}).get("combine", {})
    check(status == 409 and ask.get("files") == ["out.txt"] and "it ended with 3" in ask.get("why", "") and tip() == was and head(two) == at
          and git(repo, "status", "--porcelain") == "",
          "a command that fails: nothing changed, the finish goes the way it goes without one, and says why", f"{status} {d}")
    n = made_notes(two)
    check(n and n[-1]["made"] == "failed" and "it is broken" in n[-1]["output"] and "it ended with 3" in n[-1]["text"], "the conversation has why, with what it printed", n)
    turns = len(h.task(two)["turns"])
    h.prompt(two, "onclash out.txt by the agent")
    h.wait(two, lambda v: idle(v) and len(v["turns"]) == turns + 1)
    h.ok("POST", f"/api/tasks/{two}/update")
    v = h.wait(two, lambda v: idle(v) and len(v["turns"]) == turns + 2)
    check("these files have conflicts: out.txt." in v["turns"][-1]["prompt"] and "written by a command" not in v["turns"][-1]["prompt"]
          and (pathlib.Path(v["task"]["worktree"]) / "out.txt").read_text() == "by the agent\n",
          "an update then has the agent combine the made file too, as without a command", v["turns"][-1]["prompt"])
    quiet()
    h.finish(two)

    # A command that ends well and leaves the file alone did not write it.
    says_made(p, "out.txt\nlist.txt", "true")
    one, two = pair(6)
    h.finish(one)
    status, d = h.finish(two)
    check(status == 409 and "it did not write out.txt" in d["api"]["combine"]["why"], "a command that does not write the file is one that failed", f"{status} {d}")
    says_made(p, "out.txt\nlist.txt", "sh gen.sh")
    check(h.finish(two)[0] == 200, "put right, the same task goes in")

    # It fails after the agent combined the rest: the agent is told once, and does not go round for ever.
    says_made(p, "out.txt\nlist.txt", "echo still broken; exit 4")
    one, two = pair(7, "\nwritenow both.txt task-seven\nonclash both.txt seven")
    h.prompt(one, "writenow both.txt main-seven")
    h.wait(one, lambda v: idle(v) and len(v["turns"]) == 2)
    h.finish(one)
    turns = len(h.task(two)["turns"])
    h.ok("POST", f"/api/tasks/{two}/update")
    v = h.wait(two, lambda v: idle(v) and len(v["turns"]) == turns + 2)
    time.sleep(1.5)
    v = h.task(two)
    check(len(v["turns"]) == turns + 2 and "It did not work: it ended with 4" in v["turns"][-1]["prompt"] and v["task"]["made_due"] == ""
          and "This was the second time" in made_notes(two)[-1]["text"],
          "when the command fails after the agent's turn, the agent is asked once to see to it, and then the person is told",
          f"{len(v['turns'])} {v['turns'][-1]['prompt'][:300]} {made_notes(two)}")
    h.ok("POST", f"/api/tasks/{two}/discard")

    # ------------------------------------------------------------------ a command that writes other files
    out = base / "escaped.txt"
    says_made(p, "out.txt\nlist.txt", f"test ! -e .git && sh gen.sh && echo x > stray.txt && echo y > README.md && echo z >> src/a.txt; echo x > {out}; true")
    one, two = pair(8)
    h.finish(one)
    status, d = h.finish(two)
    n = made_notes(two)
    check(status == 200 and (repo / "out.txt").read_text() == "a8 b8 " and not (repo / "stray.txt").exists() and (repo / "README.md").read_text() == "# throwaway\n"
          and (repo / "src/a.txt").read_text() == "a8\n" and git(repo, "status", "--porcelain") == "",
          "a command that writes files it was not asked to: only the named ones come in", f"{status} {d}")
    check(all(f in n[-1]["text"] for f in ("README.md", "src/a.txt", "stray.txt", "left out")) and n[-1]["left_out"] == ["README.md", "src/a.txt", "stray.txt"],
          "and it says which were left out", n)
    check(not out.exists(), "it runs in a sandbox: it writes nothing outside it")

    # ------------------------------------------------------------------ while it runs
    says_made(p, "out.txt\nlist.txt", f"{GATE}; sh gen.sh")
    one, two = pair(9)
    h.finish(one)
    was, at = tip(), head(two)
    said = {}

    def ask(what, t):
        try:
            said[what] = h.call("POST", f"/api/tasks/{t}/{what}", {"head": at} if what == "merge" else {})
        except (OSError, http.client.HTTPException):
            pass  # Workroom was killed before it answered, which is what the restarts below are about
    asks = lambda what, t: threading.Thread(target=ask, args=(what, t), daemon=True)
    asks("update", two).start()
    at_gate(h, "m*", "setups")
    status, d = h.call("POST", f"/api/tasks/{two}/merge", {"head": at})
    check(status == 409 and "is running the command that writes" in d["error"], "a finish meanwhile is refused, and says what runs", f"{status} {d}")
    other = h.new_task(p, "say not held up", title="Beside it", start=True)
    h.wait(other, lambda v: idle(v) and v["turns"])
    check(bool(left()), "other tasks go on meanwhile")
    h.prompt(two, "say after the update")
    check(len(h.task(two)["queued"]) == 1, "a message waits for it")
    answer = h.ok("POST", f"/api/tasks/{two}/stop")
    check(answer == {"ok": True, "stopped": ["made_files"]}, "a stop says that it stopped the command that writes made files", str(answer))
    v = h.wait(two, lambda v: idle(v) and len(v["turns"]) == 2 and not v["queued"])
    until(lambda: "update" in said, "the update's answer")
    check(said["update"][0] == 409 and "you stopped the command" in said["update"][1]["error"] and head(two) == at and tip() == was,
          "stopped, nothing changed, and the message goes", str(said))
    quiet()

    # ------------------------------------------------------------------ Workroom restarts in the middle
    until(lambda: not left(), "rest")
    asks("update", two).start()
    at_gate(h, "m*", "setups")
    time.sleep(0.5)
    h.kill()
    check(head(two) == at and tip() == was, "cut in the middle of an update, nothing changed")
    h.start()
    open_gate(h, "m*", "setups")
    v = h.wait(two, lambda v: idle(v) and any(n.get("made") == "wrote" for n in [e["data"] for e in v["events"] if e["kind"] == "note"]), secs=60)
    wt = pathlib.Path(v["task"]["worktree"])
    check((wt / "out.txt").read_text() == "a9 b9 " and v["task"]["update_after"] == "" and git(wt, "status", "--porcelain") == "",
          "started again, Workroom makes the update by itself", (wt / "out.txt").read_text())
    quiet()
    h.finish(two)

    one, two = pair(10)
    h.finish(one)
    was, at = tip(), head(two)
    asks("merge", two).start()
    at_gate(h, "m*", "setups")
    time.sleep(0.5)
    h.kill()
    check(head(two) == at and tip() == was and git(repo, "status", "--porcelain") == "", "cut in the middle of a finish, nothing went in")
    h.start()
    open_gate(h, "m*", "setups")
    h.wait(two, lambda v: v["task"]["state"] == "merged", secs=60)
    check((repo / "out.txt").read_text() == "a10 b10 " and git(repo, "log", "--format=%s").count(f"Merge task T{two}:") == 1
          and any("it starts again by itself" in n.get("text", "") for n in notes(two))
          and not any("finish it again" in n.get("text", "") for n in notes(two)),
          "started again, it keeps its place in the line of finished work and goes in by itself, once", notes(two))
    quiet()
    says_made(p, "out.txt\nlist.txt", "sh gen.sh")

    # ------------------------------------------------------------------ a plain folder
    folder = base / "Made folder"
    folder.mkdir(); sources(folder)
    k = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]
    says_made(k, "out.txt\nlist.txt", "sh gen.sh")
    one, two = pair(1, project=k)
    status, d = h.finish(one)
    check(status == 200, "a plain folder's first task is kept", f"{status} {d}")
    (folder / "mine.txt").write_text("the person's\n")
    status, d = h.finish(two)
    n = made_notes(two)
    check(status == 200 and (folder / "out.txt").read_text() == "a1 b1 " and (folder / "mine.txt").exists() and not (folder / ".git").exists(),
          "in a plain folder the second goes in too, with the made file of both", f"{status} {d} {(folder / 'out.txt').read_text()!r}")
    check(len(n) == 1 and "This task and your folder had both changed out.txt" in n[0]["text"], "said without a git word", n)
    status, d = h.call("POST", f"/api/tasks/{two}/unkeep")
    check(status == 200 and (folder / "out.txt").read_text() == "a1 only\n", "and it can be undone", f"{status} {d} {(folder / 'out.txt').read_text()!r}")
