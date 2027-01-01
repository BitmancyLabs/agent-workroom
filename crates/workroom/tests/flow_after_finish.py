"""The flow check's `after_finish` part, in a Workroom of its own: `flow.py WORKROOM --only after_finish` runs it alone.
What the parts share is in flowlib.py."""
import pathlib, signal, time
from flowlib import check, git, idle, new_repo, until, Workroom


# seconds: 12
def after_finish(base, others):
    """A project's command for after Finish: set by the person (too long or for a quick chat refused), run only by a
    Finish, outside Workroom's own process, so one that restarts Workroom is not cut off and the Workroom running when
    it ends says how it ended; a failing one says its code; none runs where none is set."""
    try:
        home, repo = base / "h-after", new_repo(base / "repo-after")
        h = Workroom(home, {"WORKROOM_RULES_EDITS": "allow"}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        status, said = h.call("POST", f"/api/projects/{project}/after-finish", {"command": "x" * 3000})
        check(status == 400 and "at most" in said.get("error", ""), "a command for after Finish that is too long is refused", str(said))
        chats = h.ok("POST", "/api/chats", {"prompt": "say hi"})
        chat_project = h.task(chats["id"])["task"]["project_id"]
        status, said = h.call("POST", f"/api/projects/{chat_project}/after-finish", {"command": "true"})
        check(status == 409, "the quick chats' project takes none", str(said))

        def finished(title, file):
            t = h.new_task(project, f"writenow {file} x", title=title, start=True)
            h.wait(t, idle)
            status, said = h.finish(t)
            check(status == 200, f"{title}: finished", str(said))
            return t

        def notes(t):
            return [e["data"].get("text", "") for e in h.task(t)["events"] if e["kind"] == "note"]

        # None set: nothing runs.
        t0 = finished("Nothing after", "a.txt")
        time.sleep(1)
        check(not any("after Finish" in n for n in notes(t0)) and not h.entries("task.after_finish_start", task=t0),
              "where no command is set, nothing runs after Finish")

        # One that outlives the Workroom that started it: Workroom is stopped while it runs, and the next one says it.
        # It needs bash (pipefail): dash would end at its first words.
        marker = base / "after-marker.txt"
        h.ok("POST", f"/api/projects/{project}/after-finish", {"command": f"set -o pipefail; sleep 3; echo \"$WORKROOM_TASK $WORKROOM_BRANCH\" > {marker}; echo deployed"})
        t1 = finished("Deploy across a restart", "b.txt")
        branch = h.task(t1)["task"]["branch"]
        until(lambda: any("Running this project's own step after Finish" in n for n in notes(t1)), "the start note")
        h.kill(signal.SIGTERM)
        until(lambda: marker.exists(), "the command to finish with no Workroom running", secs=20)
        check(marker.read_text().strip() == f"{t1} {branch}", "the command went on after Workroom stopped, told the task and its branch", marker.read_text())
        h.start()
        until(lambda: any("ended well" in n for n in notes(t1)), "the next Workroom to say how it ended", secs=20)
        ended = [e for e in h.entries("task.after_finish", task=t1)]
        check(len(ended) == 1 and ended[0]["detail"]["result"] == "done" and "deployed" in ended[0]["detail"]["output"],
              "the Workroom that runs when it ends says it once, in the conversation and the record", str(ended))
        h.kill(signal.SIGTERM); h.start()
        time.sleep(1)
        check(len(h.entries("task.after_finish", task=t1)) == 1, "and a later start does not say it again")

        # One that fails says its code and what it printed.
        # A push GitHub refused for want of access is also said in plain words, with how to fix it.
        h.ok("POST", f"/api/projects/{project}/after-finish", {"command":
             "echo broken build >&2; echo 'remote: Permission to acme/app.git denied to someone.' >&2; "
             "echo \"fatal: unable to access 'https://github.com/acme/app/': The requested URL returned error: 403\" >&2; exit 7"})
        t2 = finished("A failing deploy", "c.txt")
        until(lambda: any("(exit code 7)" in n for n in notes(t2)), "the failure to be said")
        n = [x for x in notes(t2) if "(exit code 7)" in x][0]
        check("broken build" in n, "a command that fails says its code and what it printed last", n)
        check("has no write access to acme/app" in n and "signed in as someone" in n and "resource owner is acme" in n
              and n.rstrip().endswith("then press Run it again."),
              "a push GitHub refused for want of access says so in plain words and how to fix it", n)
        check((repo / "c.txt").exists() and git(repo, "log", "-1", "--format=%s").startswith("Merge task"),
              "the work is merged whatever the command does after")

        # Run it again: on the merge of the task's last Finish, with the project's command as it is now.
        merged = h.entries("task.merge", task=t2)[-1]["detail"]["merge_commit"]
        h.ok("POST", f"/api/projects/{project}/after-finish", {"command": ""})
        status, said = h.call("POST", f"/api/tasks/{t2}/after-finish", {})
        check(status == 409 and "no command for after Finish" in said.get("error", ""),
              "with no command set now, running it again is refused and says where to set one", str(said))
        never = h.new_task(project, "say hi", title="Never finished", start=True)
        h.wait(never, idle)
        again_file, gate = base / "after-again.txt", base / "after-again-go"
        h.ok("POST", f"/api/projects/{project}/after-finish",
             {"command": f"until test -e {gate}; do sleep 0.1; done; echo \"$WORKROOM_TASK $WORKROOM_MERGE_COMMIT\" > {again_file}; echo fixed"})
        status, said = h.call("POST", f"/api/tasks/{never}/after-finish", {})
        check(status == 409 and "never finished" in said.get("error", ""), "a task never finished has nothing to run it again on", str(said))
        said = h.ok("POST", f"/api/tasks/{t2}/after-finish", {})
        check(said.get("merge_commit") == merged, "it runs again on the merge the task's Finish made", str(said))
        status, busy = h.call("POST", f"/api/tasks/{t2}/after-finish", {})
        check(status == 409 and "still running" in busy.get("error", ""), "while a run of it has not ended, another is refused", str(busy))
        gate.write_text("")
        until(lambda: any("ended well" in n for n in notes(t2)), "the run again to end", secs=20)
        check(again_file.read_text().strip() == f"{t2} {merged}"
              and any(n.startswith("Running this project's own step after Finish again, on the merge") for n in notes(t2))
              and any(e["detail"].get("again") for e in h.entries("task.after_finish_start", task=t2)),
              "the run again is said in the conversation and the record, with the merge commit of the Finish", again_file.read_text())

        # Runs one right after another (a run again as soon as one that failed at once ended, so in the same second):
        # each has a folder of its own, and each ending is said.
        h.ok("POST", f"/api/projects/{project}/after-finish", {"command": "echo quick; exit 3"})
        for n in range(4):
            before = sum("(exit code 3)" in x for x in notes(t2))
            # How it ended is said a moment before the run counts as over.
            until(lambda: h.call("POST", f"/api/tasks/{t2}/after-finish", {})[0] == 200, "the run before to be over", every=0.02)
            until(lambda: sum("(exit code 3)" in x for x in notes(t2)) == before + 1, f"run {n + 1} of 4 to be said")
        runs = [p.name for p in (home / "after-finish").iterdir() if p.name.startswith(f"t{t2}-")]
        check(sum("(exit code 3)" in x for x in notes(t2)) == 4 and len(runs) == len(set(runs)) == 6,
              "runs one right after another each have a folder of their own and each says how it ended", str(sorted(runs)))
        check(not any("GitHub refused" in x for x in notes(t2) if "(exit code 3)" in x),
              "a failure that is not GitHub's refusal gets no such explanation")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the after Finish checks could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
