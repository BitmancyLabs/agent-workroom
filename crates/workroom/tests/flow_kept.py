"""The flow check's `kept` part, in a Workroom of its own: `flow.py WORKROOM --only kept` runs it alone.
What the parts share is in flowlib.py."""
import pathlib, signal
import time
from flowlib import answer_all, check, idle, says, Workroom

GIT_WORDS = ("git", "commit", "branch", "merge", "repository", "worktree")


# seconds: 14
def kept(base, others):
    """A plain folder of someone who has never heard of git: Workroom keeps its history in its own data folder, writes
    nothing into the folder, starts each task from the person's newest files, keeps their edits when a task's work
    comes back, and says all of it without a git word."""
    try:
        home = base / "h-kept"
        family = base / "Family"
        family.mkdir()
        (family / "menu.txt").write_text("monday: soup\n")
        (family / "forms.txt").write_text("field trip\n")
        (family / "~$menu.docx").write_text("an office lock file\n")
        names = lambda: sorted(p.name for p in family.iterdir())
        h = Workroom(home).start(); others.append(h)

        seen = h.ok("POST", "/api/projects/check", {"path": str(family)})
        first = seen["checks"][0]
        check(seen["ok"] and seen["keep"] and first["name"] == "folder" and first["status"] == "pass"
              and not any(w in first["words"].lower() for w in GIT_WORDS) and not (family / ".git").exists(),
              "a plain folder passes the check, is offered to be kept by Workroom in words without git, and checking changes nothing", seen)
        p = h.ok("POST", "/api/projects", {"path": str(family), "keep_history": True})
        history = pathlib.Path(p["history"])
        check(names() == ["forms.txt", "menu.txt", "~$menu.docx"] and history.is_dir() and history.resolve().is_relative_to(home.resolve())
              and p["base_branch"] == "main",
              "added, its history is kept in Workroom's data folder and nothing at all is written into the folder", f"{names()} {p}")

        # The person edits a file, as people do, and never saves anything anywhere else.
        (family / "menu.txt").write_text("monday: soup\ntuesday: tacos\n")
        a = h.new_task(p, "writenow shopping.txt beans", title="Shopping list", mode="accept-edits", start=True)
        va = h.wait(a, lambda v: idle(v) and v["turns"])
        wt = pathlib.Path(va["task"]["worktree"])
        notes = [e["data"].get("text", "") for e in va["events"] if e["kind"] == "note"]
        check((wt / "menu.txt").read_text() == "monday: soup\ntuesday: tacos\n",
              "a task starts from the person's newest files, saved for them first", (wt / "menu.txt").read_text())
        check(any("copy of your folder" in n for n in notes) and not any("Worktree made on branch" in n for n in notes),
              "the task's first note says it works on a copy of the folder, with no git words", notes)

        # What its agent is told: a copy of the person's folder kept by Workroom, with no branch, merge or pull request,
        # so it does not say those words to someone who never used git.
        h.prompt(a, "argv")
        told = " ".join(says(answer_all(h, a)))
        check("a copy of the person's folder" in told and "Keep the work puts your changes into their folder" in told
              and not any(w in told for w in ("git worktree", "task's branch", "base branch", "Push branch", "pull request")),
              "the agent of a plain folder is told of the folder and Keep the work, not of branches, merges or pull requests",
              told[-1500:])

        # Meanwhile the person changes another file. Finish brings the agent's work in and keeps theirs.
        (family / "forms.txt").write_text("field trip: signed\n")
        status, said = h.finish(a)
        check(status == 200 and names() == ["forms.txt", "menu.txt", "shopping.txt", "~$menu.docx"]
              and (family / "shopping.txt").read_text().strip() == "beans" and (family / "forms.txt").read_text() == "field trip: signed\n",
              "finished, the agent's new file is in the folder and the person's own edit made meanwhile is kept; still no .git", f"{status} {said} {names()}")
        saves = h.entries("folder.save")
        check(len(saves) >= 2 and any("task" in s["detail"]["before"] for s in saves) and h.entries("project.keep"),
              "keeping the folder and each save of the person's changes are in the record", saves)

        # Both change the same file: the person's version is never overwritten, and they are told so plainly.
        b = h.new_task(p, "writenow menu.txt monday: pasta", title="Menu", mode="accept-edits", start=True)
        h.wait(b, lambda v: idle(v) and v["turns"])
        (family / "menu.txt").write_text("monday: curry\n")
        status, said = h.finish(b)
        err = said.get("error", "")
        check(status == 409 and "both changed menu.txt" in err and not any(w in err.lower() for w in GIT_WORDS)
              and said.get("api", {}).get("both_changed") == ["menu.txt"]
              and (family / "menu.txt").read_text() == "monday: curry\n" and not (family / ".git").exists(),
              "when both changed a file, the work is not kept until the person chooses, the file is named for the page, "
              "the person's version stays, and the reason has no git word", f"{status} {said}")
        status, said = h.finish(b, choices={"menu.txt": "nonsense"})
        check(status == 400 and (family / "menu.txt").read_text() == "monday: curry\n",
              "a choice that is not mine, agent or both is refused", f"{status} {said}")
        status, said = h.finish(b, choices={"menu.txt": "both"})
        copy = family / "menu (agent's version).txt"
        check(status == 200 and (family / "menu.txt").read_text() == "monday: curry\n" and copy.is_file()
              and copy.read_text().strip() == "monday: pasta",
              "keeping both, the person's file stays where it is and the agent's is saved beside it", f"{status} {said} {names()}")

        # The person changes their mind: the keep is undone, and what they changed since stays.
        (family / "forms.txt").write_text("field trip: signed, paid\n")
        status, said = h.call("POST", f"/api/tasks/{b}/unkeep")
        vb = h.task(b)
        check(status == 200 and not copy.exists() and (family / "menu.txt").read_text() == "monday: curry\n"
              and (family / "forms.txt").read_text() == "field trip: signed, paid\n" and vb["task"]["state"] == "idle"
              and pathlib.Path(vb["task"]["worktree"], "menu.txt").read_text().strip() == "monday: pasta",
              "undone, the agent's work leaves the folder, the person's later change stays, and the task has its work again", f"{status} {said} {names()}")
        status, said = h.call("POST", f"/api/tasks/{b}/unkeep")
        check(status == 409 and h.entries("task.unkeep") and not any(w in said.get("error", "").lower() for w in GIT_WORDS),
              "an undo is in the record, and there is nothing to undo a second time", f"{status} {said}")
        status, said = h.finish(b, choices={"menu.txt": "mine"})
        check(status == 200 and (family / "menu.txt").read_text() == "monday: curry\n" and not copy.exists(),
              "the task's work can be kept again, this time keeping the person's version", f"{status} {said}")

        # The same without a choice: what was undone comes in again, whole, whatever happened before or meanwhile.
        for n, how in enumerate(("at once", "after an update", "undone after a question")):
            trip, more, paid = family / f"trip{n}.txt", family / f"list{n}.txt", f"field trip: signed, paid {n}\n"
            w = h.new_task(p, f"writenow {trip.name} museum\nwritenow {more.name} tickets", title="Trip\nto town", mode="accept-edits", start=True)
            h.wait(w, lambda v: idle(v) and v["turns"])
            first, _ = h.finish(w)
            if n == 2:
                (family / "forms.txt").write_text(paid)
                h.ok("POST", f"/api/tasks/{w}/prompt", {"text": "say what did you do"})
                h.wait(w, lambda v: len(v["turns"]) == 2 and v["task"]["state"] == "merged")
            h.ok("POST", f"/api/tasks/{w}/unkeep")
            gone = not trip.exists() and not more.exists()
            (family / "forms.txt").write_text(paid)
            if n == 1:
                h.ok("POST", f"/api/tasks/{w}/update")
                h.wait(w, idle)
            changed = {f["path"] for f in h.ok("GET", f"/api/tasks/{w}/diff")["files"]}
            status, said = h.finish(w)
            check(first == 200 and gone and changed == {trip.name, more.name} and status == 200 and trip.is_file() and more.is_file()
                  and trip.read_text().strip() == "museum" and more.read_text().strip() == "tickets" and (family / "forms.txt").read_text() == paid,
                  f"undone and kept again, {how}: the work is in the folder whole, beside what the person changed", f"{status} {said} {changed} {names()}")

        # One that had nothing new for the folder has nothing to undo: the last change there is somebody else's.
        (family / "forms.txt").write_text("field trip: my own words\n")
        q = h.new_task(p, "say nothing to do", title="Nothing", mode="accept-edits", start=True)
        h.wait(q, lambda v: idle(v) and v["turns"])
        first, _ = h.finish(q)
        status, said = h.call("POST", f"/api/tasks/{q}/unkeep")
        check(first == 200 and status == 409 and "nothing to undo" in said.get("error", "") and (family / "forms.txt").read_text() == "field trip: my own words\n",
              "an undo of a task that changed nothing takes nothing of the person's out", f"{first} {status} {said}")

        # A file the person keeps out of the saved versions has no copy anywhere. An agent that takes the rule away and
        # makes a file of that name does not get to write over it: the person moves theirs first, and then it goes in.
        (family / ".gitignore").write_text("private.txt\n")
        (family / "private.txt").write_text("mine alone\n")
        o = h.new_task(p, "writenow .gitignore none\nwritenow private.txt the agent's", title="Same name", mode="accept-edits", start=True)
        h.wait(o, lambda v: idle(v) and v["turns"])
        status, said = h.finish(o)
        err = said.get("error", "")
        check(status == 409 and "private.txt in your folder is left out of its saved versions" in err and "Move or rename it first" in err
              and not any(w in err.lower() for w in GIT_WORDS) and (family / "private.txt").read_text() == "mine alone\n"
              and (family / ".gitignore").read_text() == "private.txt\n",
              "work with a file named as one the saved versions leave out is not kept over it, and the reason names it plainly", f"{status} {said}")
        (family / "private.txt").rename(family / "mine.txt")
        status, said = h.finish(o)
        check(status == 200 and (family / "private.txt").read_text().strip() == "the agent's" and (family / "mine.txt").read_text() == "mine alone\n",
              "with the person's file under another name, the same work goes in", f"{status} {said}")

        # After a restart, Workroom still keeps the folder: its history is found again from the database.
        h.kill(signal.SIGTERM)
        h = Workroom(home).start(); others.append(h)
        c = h.new_task(p, "writenow later.txt after the restart", title="Later", mode="accept-edits", start=True)
        h.wait(c, lambda v: idle(v) and v["turns"])
        status, said = h.finish(c)
        check(status == 200 and (family / "later.txt").exists() and (family / "menu.txt").read_text() == "monday: curry\n"
              and not (family / ".git").exists(),
              "after a restart a task of the kept folder starts and finishes as before", f"{status} {said} {names()}")

        # A new folder made on the page is plain too, and is offered to be kept.
        made = h.ok("POST", "/api/projects/new-folder", {"parent": str(base), "name": "Garden plans"})
        fresh = pathlib.Path(made["path"])
        seen = h.ok("POST", "/api/projects/check", {"path": str(fresh)})
        check(fresh.is_dir() and not any(fresh.iterdir()) and seen["keep"] and "branch" not in made,
              "a new folder is made empty, with nothing of git in it, and offered to be kept", f"{made} {seen}")

        # A plain folder has no remote: even with base.check_remote at update, its tasks fetch nothing and say nothing
        # of a base behind one, and Update from the base is refused in plain words.
        h.ok("POST", "/api/settings", {"key": "base.check_remote", "value": "update"})
        d = h.new_task(p, "say hello", title="No remote here", start=True)
        vd = h.wait(d, lambda v: idle(v) and v["turns"])
        time.sleep(2)  # a look at a remote would come on a thread of its own: give it the time it takes
        texts = [e["data"].get("text", "") for e in vd["events"] if e["kind"] == "note"]
        check(not h.entries("task.base_behind", task=d) and not h.entries("task.base_fetch_failed", task=d)
              and not h.entries("project.base_update") and not any("behind" in t or "fetched" in t for t in texts),
              "a kept folder's task never looks at a remote", texts)
        status, said = h.call("POST", f"/api/projects/{p['id']}/update-base", {"task": d})
        check(status == 400 and "plain folder" in said.get("error", "") and not any(w in said.get("error", "").lower() for w in GIT_WORDS),
              "Update from the base is refused for a kept folder, in plain words", f"{status} {said}")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the kept-folder checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
