"""The flow check's `left_behind_cut` part, in a Workroom of its own: `flow.py WORKROOM --only left_behind_cut` runs it
alone. What it shares with flow_left_behind.py is there."""
import signal, sqlite3
from flow_agent_pause import notes
from flow_left_behind import holds, LEFT, Left, moved_to, place
from flow_said_not_lost import piece
from flowlib import check, git, idle, new_repo, says, until

SAID_BACK = ("was brought back.", "was brought back,", "had written was kept", "it had written was brought back")


# fits: crates/workroom/src/engine/recover.rs crates/workroom/src/engine/not_kept.rs crates/workroom/src/engine/notices.rs crates/workroom/src/engine/turn/keep_parts.rs
# seconds: 40
def left_behind_cut(base, others):
    """Workroom is stopped in the middle of a turn, and at the next start what that turn wrote can't be brought back,
    whatever the reason. It is never said to be back, the agent is not told that it is, and nothing empties the folder it
    is in: not the agent that goes on by itself, not another stop, not a Finish or a Discard."""
    w = Left(base, others, "lc")
    h = w.h

    def db(step):
        con = sqlite3.connect(h.home / "workroom.db", timeout=20)
        con.execute(step); con.commit(); con.close()

    def shut(work):
        (work / "shut").mkdir(); (work / "shut").chmod(0)

    def deep(work):
        (work / "/".join(["d"] * 110)).mkdir(parents=True)

    def at_work(t, prompt):
        """A turn of the task that wrote its file and goes on, and the folder it works in."""
        n = len(says(h.task(t)))
        h.prompt(t, prompt)
        # Once it said something, its conversation is known.
        sid = h.wait(t, lambda v: len(says(v)) > n)["turns"][-1]["session_id"]
        work = h.home / "sessions" / f"s{sid}" / "work"
        until((work / "cut.txt").exists, "the agent to have written its file")
        return work

    def stopped(t, meanwhile=lambda: None):
        """Workroom stopped, and started again so that the person stops the task before its agent goes on."""
        h.kill(signal.SIGTERM)
        meanwhile()
        hold = base / "lc-hold"; hold.write_text("")
        h.env["WORKROOM_TEST_SLOW_BRING_BACK"] = f"{t}:{hold}"
        h.start(back=False)
        h.ok("POST", f"/api/tasks/{t}/stop")
        del h.env["WORKROOM_TEST_SLOW_BRING_BACK"]
        hold.unlink()
        return h.wait(t, idle)

    def goes_on(what, close, reason):
        t, copy = w.task()
        n = len(h.task(t)["turns"])
        # One that waits for the person's answer as it is cut, too.
        waits = "ask Which one?|This|That" if close is deep else "waitfor go"
        work = at_work(t, f"writenow cut.txt half\n{waits}\nsay done")
        if close is deep:
            h.wait(t, lambda v: v["permissions"])
        close(work)
        # Its start is put off, so that another stop falls between: the mark has to be there by then.
        db("CREATE TRIGGER put_off AFTER INSERT ON resume_after_limit BEGIN UPDATE resume_after_limit SET at = at + 100000 WHERE session_id = NEW.session_id; END")
        h.kill(signal.SIGTERM); h.start()
        check(reason in w.mark(t) and (work / "cut.txt").read_text() == "half\n", f"{what}: before the agent goes on it is written down that its work is still outside", w.mark(t))
        h.kill(); h.start()
        db("DROP TRIGGER put_off"); db("UPDATE resume_after_limit SET at = 0")
        v = h.wait(t, lambda v: len(v["turns"]) == n + 2 and (v["permissions"] or (v["turns"][-1]["state"] == "running" and any("is kept in" in x for x in notes(v)))))
        told = notes(v)
        cut = [x for x in told if x.startswith("Workroom was restarted while this turn")][-1]
        check(any("could not be brought back" in x and reason in x for x in told) and LEFT in cut and "by itself" in cut and not any(s in x for x in told for s in SAID_BACK),
              f"{what}: the conversation says that it did not come back, and nowhere that it did", str(told))
        prompt = v["turns"][-1]["prompt"]
        check("could not bring back all you had written" in prompt and "was kept" not in prompt, f"{what}: nor is the agent told so", prompt[:400])
        at = moved_to(v)
        check((at / "cut.txt").read_text() == "half\n", f"{what}: the turn's own file is in the folder that the conversation names", str(at))
        h.ok("POST", f"/api/tasks/{t}/stop"); h.wait(t, idle)
        h.ok("POST", f"/api/tasks/{t}/discard")
    piece("a closed folder", lambda: goes_on("a closed folder", shut, "Permission denied"))
    piece("folders too deep", lambda: goes_on("folders too deep", deep, "deep at"))

    def ended():
        for end in ("Finish", "Discard"):
            t, _ = w.task(f"writenow first-{end}.txt x")
            shut(at_work(t, "writenow cut.txt half\nwaitfor go"))
            v = stopped(t)
            left = w.left(t)
            check(v["turns"][-1]["state"] == "interrupted" and left and (place(left) / "cut.txt").exists(), f"stopped before its agent went on, {end} is told of its work", str(left))
            status, said = h.finish(t) if end == "Finish" else h.call("POST", f"/api/tasks/{t}/discard")
            check(status == 200 and any(left in x for x in notes(h.task(t))[-2:]) and (place(left) / "cut.txt").read_text() == "half\n", f"after {end} the file is in the folder that the conversation names", f"{status} {said}")
    piece("Finish and Discard", ended)

    def came_back():
        t, copy = w.task()
        (copy / "docs").chmod(0)
        w.turn(t, "writenow failed.txt x")
        check(w.left(t), "a turn whose work did not come back")
        at_work(t, "writenow cut.txt half\nwaitfor go")
        (copy / "docs").chmod(0o755)
        v = stopped(t)
        check(holds(copy, "failed.txt") and holds(copy, "cut.txt") and w.left(t) is None, "when it comes back at a start, nothing is said to be missing any more", str(notes(v)[-3:]))
        h.ok("POST", f"/api/tasks/{t}/discard")
        check(LEFT not in notes(h.task(t))[-1], "nor at its Discard")
        t, copy = w.task()
        w.turn(t, "writenow failed.txt x\nhelper mkdir shut && chmod 000 shut")
        h.kill(signal.SIGTERM); h.start()
        v = w.turn(t, "say on")
        check((moved_to(v) / "failed.txt").exists(), "after a restart the next message does as the failed turn's message said: the files are in a folder the conversation names", str(notes(v)[-3:]))
    piece("back at a start", came_back)

    def left_out():
        t, copy = w.task()
        at_work(t, "writenow cut.txt half\nwaitfor go\nwritenow page.txt agent\nleak key.txt")
        # Changed by hand meanwhile: the agent's version of this file is left out as the others come back.
        (copy / "page.txt").write_text("by hand\n")
        # Its end can't be written, as where Workroom is stopped just before that: the turn still counts as running.
        db("CREATE TRIGGER no_end BEFORE UPDATE OF state ON turns WHEN OLD.state = 'running' BEGIN SELECT RAISE(ABORT, 'not yet'); END")
        h.go(t)
        until(lambda: " files were left out of a take-back" in w.mark(t), "the turn's files to be taken back, but for one")
        v = stopped(t, lambda: db("DROP TRIGGER no_end"))
        check(v["turns"][-1]["state"] == "interrupted" and holds(copy, "cut.txt") and " files were left out of a take-back" in (w.left(t) or "") and not any(s in notes(v)[-1] for s in SAID_BACK),
              "cut as it ended, with a file left out: the rest is back, and that file is still said to be outside", f"{w.left(t)} {notes(v)[-3:]}")
        v = w.turn(t, "say on")
        check((moved_to(v) / "page.txt").read_text() == "agent\n", "and the next message keeps it, in the folder the conversation names", str(notes(v)[-3:]))
    piece("a file left out", left_out)

    def two_projects():
        login = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-lc-login")), "name": "login"})["id"]
        h.ok("POST", f"/api/projects/{w.p}/together", {"projects": [login]})
        for both in (False, True):
            t, copy = w.task(f"writenow one-{both}.txt x", also=[login])
            work = at_work(t, "writenow ../more/login/b.txt half\nwritenow cut.txt half\nwaitfor go")
            shut(work.parent / "more" / "login")
            if both:
                deep(work)
            v = stopped(t)
            mark, left = w.mark(t), w.left(t)
            check("login: " in mark and ("deep at" in mark) == both and holds(copy, "cut.txt") != both, "the task's own work and another project's are each said" if both else "the task's own came back, and the other project's is said", mark)
            check(place(left) == work.parent and (place(left) / "more" / "login" / "b.txt").read_text() == "half\n" and not any(s in x for x in notes(v)[-4:] for s in SAID_BACK),
                  "the folder of them all is named, with the files, and nothing says that all is back", f"{left} {notes(v)[-4:]}")
            v = w.turn(t, "say on")
            check((moved_to(v) / "more" / "login" / "b.txt").exists(), "and the next message keeps them", str(moved_to(v)))
    piece("two projects", two_projects)
