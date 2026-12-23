"""The flow check's `left_out` part, in Workrooms of its own: `flow.py WORKROOM --only left_out` runs it alone.
What the parts share is in flowlib.py."""
import pathlib, signal, subprocess
from flowlib import answer_all, check, idle, Workroom

# What a marketing person keeps, in folders that build tools name theirs after as well.
THEIRS = ("target/groups.txt", "build/house.txt", "bin/list.txt", "node_modules/letter.txt", "__pycache__/poem.txt", "shop/target/plan.txt")
# What cargo and npm write.
BUILT = ("tool/target/debug/.fingerprint/app-1/dep", "tool/target/debug/deps/app-1", "tool/node_modules/left/package.json", "tool/node_modules/left/index.js")
OLD_LINES = "__pycache__/\nnode_modules/\n.pytest_cache/\n.mypy_cache/\n/target/\n.DS_Store\n"


def put(top, *files):
    for f in files:
        (top / f).parent.mkdir(parents=True, exist_ok=True); (top / f).write_text(f"{f}\n")


# fits: crates/worktree/src/left_out.rs crates/worktree/src/made_again.rs crates/worktree/src/history.rs crates/workroom/src/engine/kept.rs crates/workroom/src/folders.rs crates/workroom/src/first_project.rs
# seconds: 14
def left_out(base, others):
    """A plain folder is taken in whole, whatever its folders are called; what a real program built stays out and is said
    by name; a folder kept by an older Workroom gets its missing files with the next task, and a task from then takes
    none of them away; a folder that is too big is said when it is checked."""
    try:
        home, folder = base / "h-left-out", base / "Spring campaign"
        put(folder, *THEIRS, *BUILT, "brief.txt", "tool/Cargo.toml")
        has = lambda top, files: [f for f in files if not (top / f).is_file()] == []
        h = Workroom(home).start(); others.append(h)
        seen = h.ok("POST", "/api/projects/check", {"path": str(folder)})
        files = next(c for c in seen["checks"] if c["name"] == "files")["words"]
        check(files.startswith("8 files") and "Left out: tool/node_modules, tool/target (a program made it and can make it again)" in files,
              "checked, the count is of what is taken in, and what a program made is named", files)
        p = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})
        history = pathlib.Path(p["history"])
        saved = lambda: subprocess.run(["git", "--git-dir", str(history), "ls-tree", "-r", "--name-only", "main"], capture_output=True, text=True).stdout.split("\n")[:-1]
        check(sorted(saved()) == sorted([*THEIRS, "brief.txt", "tool/Cargo.toml"]), "as many files are in the history as were counted, and which", saved())
        lines = (history / "info/exclude").read_bytes()
        (history / "info/exclude").write_text("as it was\n")
        said = h.ok("GET", f"/api/projects/{p['id']}/left-out")
        check([g["paths"] for g in said["groups"]] == [["tool/node_modules", "tool/target"]] and "move it out" in said["groups"][0]["own"] and said["cut"] is False,
              "the project says by name what is left out, and what to do about a file of one's own in it", said)
        check((history / "info/exclude").read_text() == "as it was\n", "saying it only reads: the history's list of what to leave out is not written")
        (history / "info/exclude").write_bytes(lines)

        # The history as an older Workroom kept it: those folders in none of its saves, and its lines in the exclude file.
        git = lambda *a: subprocess.run(["git", "--git-dir", str(history), "--work-tree", str(folder), "-c", "user.name=p", "-c", "user.email=p@example.invalid", *a], check=True, capture_output=True, text=True, cwd=folder).stdout
        gone = [f for f in THEIRS if f.split("/")[0] in ("target", "node_modules", "__pycache__")]
        git("rm", "-q", "--cached", "--", *gone); (history / "info/exclude").write_text(OLD_LINES); git("commit", "-q", "-m", "as before")
        def from_then(title):
            t = h.new_task(p, f"writenow {title}.txt ours", title=title, mode="accept-edits")
            return t
        old = from_then("Old")
        # Its copy is made of the older save: the folder's own files are out of the way while it starts, as if never seen.
        aside = base / "aside"; aside.mkdir()
        for f in ("target", "node_modules", "__pycache__"):
            (folder / f).rename(aside / f)
        h.ok("POST", f"/api/tasks/{old}/start"); h.wait(old, lambda v: idle(v) and v["turns"])
        for f in ("target", "node_modules", "__pycache__"):
            (aside / f).rename(folder / f)
        (history / "info/exclude").write_text(OLD_LINES)
        wt = lambda t: pathlib.Path(h.task(t)["task"]["worktree"])
        check(not (wt(old) / "target").exists() and not [f for f in gone if f in saved()], "a task from before has none of the folders left out by name", saved())

        new = from_then("New")
        h.ok("POST", f"/api/tasks/{new}/start"); h.wait(new, lambda v: idle(v) and v["turns"])
        check(has(wt(new), THEIRS) and set(gone) <= set(saved()) and not (wt(new) / "tool/target").exists(),
              "the next task's copy and the history have them, with nothing done by the person", saved())
        status, d = h.finish(new)
        check(status == 200 and has(folder, THEIRS) and (folder / "New.txt").is_file(), "that task finishes", f"{status} {d}")

        # The older task: brought up to date it has them, a turn after that keeps them, and its Finish removes none.
        h.ok("POST", f"/api/tasks/{old}/update")
        check(has(wt(old), THEIRS), "brought up to date, the older task has them")
        n = len(h.task(old)["turns"])
        h.prompt(old, "writenow target/ideas.txt from the agent"); answer_all(h, old); h.wait(old, lambda v: idle(v) and len(v["turns"]) > n)
        status, d = h.finish(old)
        check(status == 200 and has(folder, [*THEIRS, *BUILT, "brief.txt", "Old.txt"]) and (folder / "target/ideas.txt").read_text().strip() == "from the agent",
              "finished, the agent's new file is in the person's folder target, and none of their files is gone", f"{status} {d} {sorted(str(f) for f in folder.rglob('*'))}")

        # A file kept in a folder a program made: the history holds it, and nothing else of that folder comes in with it.
        one = h.new_task(p, "writenow tool/target/report.md first", title="Report", mode="accept-edits", start=True); h.wait(one, lambda v: idle(v) and v["turns"])
        status, d = h.finish(one)
        check(status == 200 and "tool/target/report.md" in saved(), "a task's file in the folder of a program's build is kept", f"{status} {d}")
        put(folder, "tool/target/mine.md")
        two = h.new_task(p, "writenow tool/target/.rustc_info.json {}\nwritenow tool/target/report.md second", title="Build", mode="accept-edits", start=True)
        v = h.wait(two, lambda v: idle(v) and v["turns"])
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check(any("Not saved with the work, as files a program made: tool/target/." in n for n in notes), "a task that built there is told what of its files is not saved", notes)
        status, d = h.finish(two)
        inside = [f for f in saved() if f.startswith("tool/target/")]
        said = h.ok("GET", f"/api/projects/{p['id']}/left-out")["groups"]
        check(status == 200 and inside == ["tool/target/report.md"] and (folder / "tool/target/report.md").read_text().strip() == "second" and has(folder, [*BUILT, "tool/target/mine.md"]),
              "after more tasks the history holds that file alone, with its changes", f"{status} {d} {inside}")
        check([g["paths"] for g in said] == [["tool/node_modules", "tool/target"]], "and the project names the folder still, where the person's new file is left out", said)
        h.kill(signal.SIGTERM)

        # Too big: said when it is checked, before all else, and it can still be added.
        big = base / "Films"
        put(big, "brief.txt"); (big / "Videos").mkdir()
        (big / "Videos/launch.mp4").write_bytes(bytes(3 << 20)); (big / "talk.wav").write_bytes(bytes(1 << 20))
        (big / "shortcut").symlink_to(folder)
        h = Workroom(base / "h-left-out-big", {"WORKROOM_TEST_COPY_BYTES": str(2 << 20), "WORKROOM_TEST_LOOK_MS": "0"}).start(); others.append(h)
        seen = h.ok("POST", "/api/projects/check", {"path": str(big)})
        note = seen["checks"][0]
        check(seen["ok"] and note["name"] == "too big" and note["status"] == "warn" and "more than 2 MB" in note["words"] and "pick one of the folders in it" in note["words"]
              and "Videos (3 MB)" in note["fix"], "a folder that is too big is said first, with its biggest part and what to do", note)
        added = h.ok("POST", "/api/projects", {"path": str(big), "keep_history": True})["id"]
        check(added > 0, "it is a note: the folder can be added")
        said = h.ok("GET", f"/api/projects/{added}/left-out")
        check(said == {"groups": [], "cut": True}, "a look at what is left out that ran out of time says so", said)
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the left-out checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
