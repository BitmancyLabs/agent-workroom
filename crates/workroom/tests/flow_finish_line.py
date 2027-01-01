"""The flow check's `finish_line` part, in a Workroom of its own: `flow.py WORKROOM --only finish_line` runs it alone.
What the parts share is in flowlib.py."""
import http.client, json, pathlib, subprocess, time, urllib.error
from flowlib import at_gate, check, GATE, git, idle, new_repo, open_gate, open_gates_until, until, Workroom, WORKROOM

GIT_WORDS = ("git", "commit", "branch", "merge", "queue", "conflict", "base", "worktree")


# fits: crates/workroom/src/engine/finish_line* crates/worktree/src/cut.rs crates/workroom/src/task_cli/*
# seconds: 55
def finish_line(base, others):
    """Finished work goes into its project one after the other, by itself. The person presses Finish and walks away: a
    task with others ahead takes its place, one whose check runs waits for it, one that clashes is sent back and the next
    pass it. Every place survives a restart, and work Workroom was cut in the middle of goes in once. The command line
    says the same as the page."""
    try:
        cut, clock = base / "fl-cut", base / "fl-clock"
        clock.write_text("0")
        cfg = base / "fl-settings" / "config.toml"
        cfg.parent.mkdir()
        h = Workroom(base / "h-fl", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_CLOCK_FILE": str(clock),
                                     "WORKROOM_TEST_FINISH_CUT_FILE": str(cut)}).start(); others.append(h)
        env = {**h.env, "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}

        def begin(*args):
            # A start takes another port here, so it is asked each time.
            port = h.url.rsplit(":", 1)[1]
            return subprocess.Popen([WORKROOM, "task", *map(str, args), "--port", port], env=env, cwd=base, text=True,
                                    stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

        def ended(p, secs=90):
            out, err = p.communicate(timeout=secs)
            return p.returncode, out + err

        run = lambda *args: ended(begin(*args))
        line = lambda t: h.task(t)["task"]["finish_line"]
        ahead = lambda *tasks: [(line(t) or {}).get("ahead") for t in tasks]
        state = lambda t: h.task(t)["task"]["state"]
        act = lambda t, what: h.call("POST", f"/api/tasks/{t}/finish-line/{what}")

        def works(project, **files):
            """One task for each title: `title=(file, text)`, its work done."""
            made = {t: h.new_task(project, f"writenow {f} {text}", title=t, mode="accept-edits", start=True) for t, (f, text) in files.items()}
            for t in made.values():
                h.wait(t, lambda v: idle(v) and v["turns"])
            return made.values()

        def stand_behind(project, first, *rest):
            """The project is paused with `first`, whose check just passed, at the head of its line, and `rest` behind."""
            h.ok("POST", f"/api/projects/{project}/check-command", {"command": GATE, "fix_rounds": 0})
            h.ok("POST", f"/api/tasks/{first}/check")
            check_of = lambda v: v["check"] and v["check"]["state"] == "running" and f"c{v['check']['id']}"
            gate = check_of(h.wait(first, check_of))  # its own: another task's check may stand at its gate too
            at_gate(h, gate)  # it runs until the gate is opened, however long the Finish and the pause take
            status, waits = h.finish(first)
            h.ok("POST", f"/api/projects/{project}/pause", {})
            open_gate(h, gate)
            h.wait(first, lambda v: v["check"]["state"] == "passed")
            answers = [h.finish(t) for t in rest]
            # The checks that follow when the project goes on have nobody at a gate.
            h.ok("POST", f"/api/projects/{project}/check-command", {"command": "true", "fix_rounds": 0})
            return status, waits, answers

        repo = new_repo(base / "repo-fl")
        p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

        # Nothing ahead: at once, as ever, and nothing stands anywhere.
        only, = works(p, Only=("only.txt", "x"))
        status, done = h.finish(only)
        check(status == 200 and done["merge_commit"] and "in_line" not in done and state(only) == "merged" and line(only) is None
              and not h.entries(prefix="finish.line"), "with nothing ahead a Finish goes in at once, as before", json.dumps(done)[:300])

        # A check that runs is waited for; then one that passed stands first, and the others behind it.
        a, b, c, d = works(p, Letter=("a.txt", "letters"), Other=("a.txt", "others"), Photos=("c.txt", "photos"), Bills=("d.txt", "bills"))
        status, waits, ((_, second),) = stand_behind(p, a, b)
        check(status == 200 and waits["in_line"] and waits["finish_line"]["words"] == "In line to finish: waits for its check",
              "a Finish while its check runs is a success that says it waits for it", json.dumps(waits)[:300])
        check(second["finish_line"]["words"] == "In line to finish: 1 ahead of it"
              and second["finish_line"]["why"] == "The line stands still while the project is paused", "one behind says its place and why nothing moves", json.dumps(second))
        code, said = run("finish", c)
        check(code == 0 and "In line to finish: 2 ahead of it" in said and "It goes in by itself" in said and f"task wait {c}" in said,
              "on the command line a Finish that waits is done, not an error", f"{code} {said}")
        code, said = run("finish", d)
        check(code == 0 and ahead(a, b, c, d) == [0, 1, 2, 3], "all stand in one line, in the order they were finished", said)
        code, shown = run("show", c, "--json")
        check(json.loads(shown)["standing"] == "line_to_finish" and json.loads(shown)["finish_line"]["ahead"] == 2, "its status says it for a program too", shown[:400])

        # The person moves it.
        check(act(d, "first")[0] == 200 and ahead(d, a, b, c) == [0, 1, 2, 3], "one can be let go first")
        check(act(d, "out")[0] == 200 and line(d) is None and act(d, "out")[0] == 409, "one can be taken out, once")

        # Workroom stops with two waiting, and stops again in the middle of the first one's going in.
        h.kill()
        h.start()
        check(ahead(a, b, c) == [0, 1, 2], "a restart keeps every place", str([line(t) for t in (a, b, c)]))
        cut.write_text("committed")
        try:
            h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
        except (urllib.error.URLError, OSError, http.client.HTTPException):
            pass  # it may end before it answers
        h.proc.wait(timeout=30)
        merges = lambda t: git(repo, "log", "--first-parent", "--format=%s", "main").count(f"Merge task T{t}:")
        check(merges(a) == 1 and merges(c) == 0 and not cut.exists(), "Workroom was cut with the first one's work just in", str(merges(a)))
        h.start()
        h.wait(c, lambda v: v["task"]["state"] == "merged")
        h.wait(a, lambda v: v["task"]["state"] == "merged")
        check((merges(a), merges(b), merges(c)) == (1, 0, 1) and len(h.entries("task.merge", task=a)) == 1,
              "after it each went in once, with one entry in the record", str((merges(a), merges(b), merges(c))))
        # Its agent is asked to combine the two first (`flow_finish_combine.py`); this one does not.
        until(lambda: line(b)["state"] == "left", "the one that clashes to leave")
        # Its place says so first; the conversation follows.
        until(lambda: any("Left the line" in e["data"].get("text", "") for e in h.task(b)["events"] if e["kind"] == "note"), "the conversation to say it")
        left = line(b)
        check(left["state"] == "left" and left["kind"] == "clash" and "a.txt" in left["words"] and state(b) == "idle"
              and (repo / "a.txt").read_text().strip() == "letters" and (repo / "c.txt").exists(),
              "the one that clashes left with the reason, and the next one passed it", json.dumps(left))
        check(h.ok("GET", f"/api/tasks/{b}/status?wait=20")["standing"] == "sent_back", "and its status says so too")

        # Sent back, it is the agent's to combine, with the button there is; then the person finishes it again.
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})
        h.ok("POST", f"/api/tasks/{b}/update")
        check(line(b) is None, "asked to combine, it is not one that was sent back any more")
        h.wait(b, idle)

        # A message while it waits, and a check that fails.
        e, f = works(p, Late=("e.txt", "late"), Wrong=("f.txt", "wrong"))
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{GATE}; exit 1", "fix_rounds": 0})
        for t in (e, f):
            h.ok("POST", f"/api/tasks/{t}/check")
            until(lambda: (h.task(t)["check"] or {}).get("state") == "running", "the check to run")
        check(run("finish", e)[0] == 0 and run("finish", f)[0] == 0 and line(e) and line(f), "a finish waits for a check that runs on the command line too")
        h.ok("POST", f"/api/tasks/{e}/prompt", {"text": "say more"})
        check(line(e) is None, "a message takes a task out of the line")
        waiting = begin("wait", f, "--timeout", "60")
        open_gates_until(h, lambda: waiting.poll() is not None, "the wait to end with the check")
        code, said = ended(waiting)
        check(code == 1 and line(f)["words"] == "Left the line: its check did not pass" and not (repo / "f.txt").exists() and run("finish", f)[0] == 1,
              "one whose check fails leaves with the reason, and is not finished on the command line without a word", f"{code} {said} {line(f)}")

        # A plain folder, in words without git.
        family = base / "Family"
        family.mkdir()
        (family / "menu.txt").write_text("monday: soup\n")
        k = h.ok("POST", "/api/projects", {"path": str(family), "keep_history": True})["id"]
        g, m, n = works(k, Monday=("menu.txt", "noodles"), Tuesday=("menu.txt", "tacos"), Shopping=("list.txt", "beans"))
        _, _, answers = stand_behind(k, g, m, n)
        check([s for s, _ in answers] == [200, 200] and ahead(g, m, n) == [0, 1, 2], "in a plain folder they stand in line the same", json.dumps(answers)[:400])
        waiting = [begin("wait", t, "--timeout", "60") for t in (m, n)]
        check(run("wait", g, "--timeout", "1")[0] == 4, "a wait goes on while the task stands in line")
        h.ok("POST", f"/api/projects/{k}/pause", {"paused": False})
        h.wait(n, lambda v: v["task"]["state"] == "merged")
        ends = [ended(w) for w in waiting]
        check(ends[0][0] == 3 and "Left the line" in ends[0][1] and ends[1][0] == 0 and "finished" in ends[1][1],
              "a wait ends when the work is in, or says that it was sent back", str(ends))
        words = [line(m)["words"], *(a["finish_line"]["words"] for _, a in answers)]
        words += [x["data"]["text"] for t in (g, m, n) for x in h.task(t)["events"] if x["kind"] == "note" and "ine" in x["data"].get("text", "") and "line" in x["data"]["text"]]
        check(state(g) == "merged" and line(m)["state"] == "left" and (family / "menu.txt").read_text().strip() == "noodles" and (family / "list.txt").exists()
              and not [w for w in words if any(g in w.lower().split() for g in GIT_WORDS)],
              "there too the one that clashes is passed, and nothing of it is said in git's words", json.dumps(words))

        # A project that follows a copy online which cannot be reached now, and a file of the person's own in the way.
        origin, own = base / "fl-origin.git", base / "fl-online"
        git(repo, "clone", "-q", "--bare", str(repo), str(origin))
        git(base, "clone", "-q", str(origin), str(own))
        o = h.ok("POST", "/api/projects", {"path": str(own)})["id"]
        s, = works(o, Notes=("notes.txt", "notes"))
        h.ok("POST", "/api/settings", {"key": "base.check_remote", "value": "update"})
        git(own, "remote", "set-url", "origin", str(base / "fl-not-there.git"))
        (own / "notes.txt").write_text("mine\n")
        stand_behind(o, s)
        asked = lambda: len(h.entries("task.base_fetch_failed", task=s))
        before = asked()
        h.ok("POST", f"/api/projects/{o}/pause", {"paused": False})
        until(lambda: line(s)["still"], "the line to stand still")
        seen = set()
        for _ in range(60):
            seen.add(line(s)["state"])
            time.sleep(0.1)
        check(asked() - before <= 1 and seen == {"waits"} and len(h.entries("finish.line.still", task=s)) == 1,
              "while the line stands still for an edit, the looks ask nothing online and write nothing", f"{asked() - before} {seen}")
        (own / "notes.txt").unlink()
        h.wait(s, lambda v: v["task"]["state"] == "merged")
        check(asked() - before <= 1 and (own / "notes.txt").read_text().strip() == "notes", "the edit gone, it goes in by itself", str(asked() - before))

        # Workroom stops just after a task was finished, and the project's folder is not there when it starts again.
        ran, far, away = base / "fl-ran", base / "repo-fl-far", base / "fl-away"
        z = h.ok("POST", "/api/projects", {"path": str(new_repo(far))})["id"]
        h.ok("POST", f"/api/projects/{z}/after-finish", {"command": f"echo ran >> '{ran}'"})
        x, = works(z, Far=("far.txt", "far"))
        cut.write_text("merged")
        try:
            h.finish(x)
        except (urllib.error.URLError, OSError, http.client.HTTPException):
            pass  # it may end before it answers
        h.proc.wait(timeout=30)
        far.rename(away)
        h.start()
        owed = lambda: [n for n in h.task(x)["events"] if n["kind"] == "note" and "cannot be read now" in n["data"].get("text", "")]
        until(owed, "the task to say that the folder cannot be read")
        time.sleep(7)  # longer than two looks at the line
        code, said = run("show", x)
        check(not ran.exists() and len(owed()) == 1 and "What follows could not be done yet: the project's folder" in said
              and run("wait", x, "--timeout", "1")[0] == 4,
              "with the project's folder away after a stop, the command after Finish waits, and the task says why, once", f"{code} {said}")
        away.rename(far)
        code, said = run("wait", x, "--timeout", "60")
        time.sleep(7)
        check(code == 0 and ran.read_text() == "ran\n" and line(x) is None and (far / "far.txt").exists()
              and len(h.entries("task.merge", task=x)) == 1, "the folder back, the command runs by itself, once, and a wait ends after it", f"{code} {said}")
        h.kill()
    except (AssertionError, KeyError, TypeError, subprocess.TimeoutExpired) as err:
        check(False, "the finish line flow goes through", f"{type(err).__name__}: {err}")
