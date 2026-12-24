"""The flow check's `finish_commands` part, in a Workroom of its own: `flow.py WORKROOM --only finish_commands` runs it
alone. What the parts share is in flowlib.py."""
from flowlib import check, idle, new_repo, until, Workroom


# fits: crates/workroom/src/engine/finish_command* crates/workroom/src/engine/after_finish.rs
# seconds: 20
def finish_commands(base, others):
    """The project's own commands after Finish, one at a time: the next finished task goes in only when the command of
    the one before it has ended well, also when Workroom was stopped meanwhile; one that failed stops the line until it
    is run again. The second command runs once for all that were finished together, and is told which."""
    try:
        repo, wrote, go, bad = new_repo(base / "repo-fc"), base / "fc-wrote", base / "fc-go", base / "fc-bad"
        h = Workroom(base / "h-fc", {"WORKROOM_RULES_EDITS": "allow"}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        after = lambda **body: h.ok("POST", f"/api/projects/{project}/after-finish", body)
        lines = lambda: wrote.read_text().splitlines() if wrote.exists() else []
        view = lambda t: h.task(t)["task"]
        words = lambda t: (view(t)["finish_line"] or {}).get("words", "")
        standing = lambda t: h.ok("GET", f"/api/tasks/{t}/status")["standing"]

        def works(*files):
            made = [h.new_task(project, f"writenow {f} x", title=f"Write {f}", start=True) for f in files]
            for t in made:
                h.wait(t, lambda v: idle(v) and v["turns"])
            return made

        # It lists what is in the folder, so another task's work in it would show.
        see = f"while [ ! -e {go} ]; do sleep 0.1; done; [ ! -e {bad} ] || exit 5; echo \"$WORKROOM_TASK: $(ls fc-*)\" | tr '\\n' ' ' >> {wrote}; echo >> {wrote}"
        a, b, c, d = works("fc-a.txt", "fc-b.txt", "fc-c.txt", "fc-d.txt")
        after(command=see)
        h.finish(a)
        status, said = h.finish(b)
        check(status == 200 and said["in_line"] and words(b) == "In line to finish: waits for the step after Finish of \u201cWrite fc-a.txt\u201d",
              "the next one waits for the command of the one before it, and says so", str(said))
        h.kill()
        h.start()
        check(view(b)["state"] == "idle" and view(b)["finish_line"]["waits_for"] == "runs" and standing(a) == "finishing", "also after Workroom was stopped", words(b))
        go.write_text("")
        until(lambda: len(lines()) == 2, "both commands to run", secs=30)
        check(lines()[0].split() == [f"{a}:", "fc-a.txt"] and lines()[1].split() == [f"{b}:", "fc-a.txt", "fc-b.txt"], "each saw its own work and what was in before it", str(lines()))
        until(lambda: standing(b) == "finished", "the second to be finished")

        # One that fails holds the line for the person; run again, it lets it go on.
        bad.write_text("")
        h.finish(c)
        until(lambda: standing(c) == "finished", "the third's command to fail")
        h.finish(d)
        until(lambda: view(d)["finish_line"]["still"], "the line to stand still")
        check("did not go well" in view(d)["finish_line"]["why"] and view(d)["finish_line"]["waits_for"] == "ended", "one that failed stops the line, which says why", str(view(d)["finish_line"]))
        bad.unlink()
        h.ok("POST", f"/api/tasks/{d}/finish-line/run-again")
        h.wait(d, lambda v: v["task"]["state"] == "merged")
        until(lambda: standing(d) == "finished", "the fourth's command to end")
        check([x.split(":")[0] for x in lines()] == [str(a), str(b), str(c), str(d)], "run again well, the line goes on by itself", str(lines()))

        # Once for all that were finished together, and one finished meanwhile is in the next.
        wrote.unlink(); go.unlink()
        after(command="", group=f"while [ ! -e {go} ]; do sleep 0.1; done; echo \"$WORKROOM_TASKS\" >> {wrote}; echo \"$WORKROOM_TITLES\" >> {wrote}")
        one, two, three = works("fc-1.txt", "fc-2.txt", "fc-3.txt")
        h.ok("POST", f"/api/projects/{project}/pause", {})
        h.finish(one); h.finish(two)
        h.ok("POST", f"/api/projects/{project}/pause", {"paused": False})
        for t in (one, two):
            h.wait(t, lambda v: v["task"]["state"] == "merged")
        until(lambda: h.entries("project.after_group_start"), "the command for both to start")
        h.finish(three)
        check(words(three) == "In line to finish: waits for the step for all that was finished together" and standing(one) == "finishing", "a finish meanwhile waits", words(three))
        go.write_text("")
        until(lambda: len(lines()) == 5, "both runs", secs=30)
        check(lines() == [f"{one} {two}", "Write fc-1.txt", "Write fc-2.txt", str(three), "Write fc-3.txt"], "one run for two tasks, and the next for the one finished meanwhile", str(lines()))
        until(lambda: standing(three) == "finished" and len(h.entries("project.after_group_end")) == 2, "the end of both in the record")
        told = lambda t: sum("for all that was finished together ended well" in e["data"].get("text", "") for e in h.task(t)["events"] if e["kind"] == "note")
        check([told(t) for t in (one, two, three)] == [1, 1, 1], "each task's conversation says how it ended, once")

        # Where the line does not wait for it, what is finished while it runs goes in, and is in one more run. Workroom
        # stopped in between loses none of them, and runs none twice.
        wrote.unlink(); go.unlink()
        after(command="", group=f"while [ ! -e {go} ]; do sleep 0.1; done; [ ! -e {bad} ] || exit 5; echo \"$WORKROOM_TASKS $(git ls-tree --name-only $WORKROOM_MERGE_COMMIT | grep -c fc-free)\" >> {wrote}", group_waits=False)
        free = works("fc-free-1.txt", "fc-free-2.txt", "fc-free-3.txt", "fc-free-4.txt")
        h.finish(free[0])
        until(lambda: len(h.entries("project.after_group_start")) == 3, "the command for the first to start")
        for t in free[1:3]:
            h.finish(t)
            h.wait(t, lambda v: v["task"]["state"] == "merged")
        check([standing(t) for t in free[:3]] == ["finishing"] * 3, "two more go in while it runs, and theirs is still to come")
        h.kill()
        h.start()
        bad.write_text("")
        go.write_text("")
        until(lambda: len(h.entries("project.after_group_end")) == 4, "both runs to fail", secs=30)
        bad.unlink()
        h.finish(free[3])
        h.wait(free[3], lambda v: v["task"]["state"] == "merged")
        until(lambda: [standing(t) for t in free] == ["finished"] * 4 and lines(), "all four to be finished")
        check(lines() == [" ".join(map(str, free)) + " 4"], "one that failed stopped nobody, and the next was for its tasks too, on the commit that holds them all", str(lines()))
        h.kill()
    except Exception as e:
        check(False, "the commands after Finish could not be followed to their end", f"{type(e).__name__}: {str(e)[:300]}")
