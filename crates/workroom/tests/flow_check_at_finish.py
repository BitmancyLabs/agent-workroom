"""The flow check's `check_at_finish` part, in a Workroom of its own: `flow.py WORKROOM --only check_at_finish` runs it
alone. What the parts share is in flowlib.py."""
import contextlib, json, pathlib, subprocess
from flowlib import at_gate, check, GATE, idle, new_repo, open_gate, open_gates_until, until, Workroom, WORKROOM

# The check of all the work, at a gate: it fails where a file says so.
ALL = GATE + "\n! grep -rqs --include='*.txt' wrong ."


# fits: crates/workroom/src/engine/finish_line.rs crates/workroom/src/engine/finish_combine.rs crates/workroom/src/task_cli/mod.rs
# seconds: 30
def check_at_finish(base, others):
    """The line of finished work in a project whose check waits for Finish. Two that no check has looked at each get
    their own. A restart in the middle of a check has it run again. Work that clashes is combined first and checked once,
    shown or not. The quick check taken away changes nothing of what goes in. On the command line a second `finish` does
    not look past a check that failed meanwhile, and `--anyway` does once the task has left. Work that went in although
    its check had not passed on it says so."""
    h = Workroom(base / "h-at-finish").start(); others.append(h)
    port = lambda: h.url.rsplit(":", 1)[1]

    def project(name):
        repo = new_repo(base / name)
        p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": ALL, "quick": "echo looked", "when": "finish", "fix_rounds": 0})
        return repo, p

    def cli(*args):
        ran = subprocess.run([WORKROOM, "task", *map(str, args), "--port", port()], env=h.env, cwd=base, capture_output=True, text=True, timeout=60)
        return ran.returncode, ran.stdout + ran.stderr

    def made(p, *prompts):
        """Tasks whose work only the quick check has looked at."""
        tasks = [h.new_task(p, prompt, title="Page", mode="accept-edits", start=True) for prompt in prompts]
        for t in tasks:
            h.wait(t, lambda v: idle(v) and (v["quick_check"] or {}).get("state") == "nothing")
        return tasks

    ran = lambda t: [e["detail"]["state"] for e in h.entries("check.run", task=t)]
    line = lambda t: h.task(t)["task"]["finish_line"]
    state = lambda t: h.task(t)["task"]["state"]
    merged = lambda t: h.wait(t, lambda v: v["task"]["state"] == "merged")

    # Two in the line, and no check has looked at either. Workroom is killed in the middle of the first one's check.
    repo, p = project("repo-af-two")
    a, b = made(p, "writenow a.txt one", "writenow b.txt two")
    first = h.ok("GET", f"/api/tasks/{a}/diff")["check_first"]
    said = [h.finish(t)[1] for t in (a, b)]
    check(first is True and all(s.get("in_line") and s["finish_line"]["words"] == "In line to finish: waits for its check" for s in said),
          "two finished tasks that no check has looked at both wait for theirs, and the question before Finish knew it", json.dumps(said)[:500])
    at_gate(h, "c*")
    check(not (repo / "a.txt").exists() and not (repo / "b.txt").exists(), "nothing went in meanwhile")
    h.kill(); h.start()
    check([line(t)["state"] for t in (a, b)] == ["waits", "waits"], "a restart in the middle of the check keeps their places", json.dumps([line(a), line(b)]))

    def both_in():
        """Open each gate a check of the two stands at, in whatever order they come."""
        for gate in (pathlib.Path(h.home) / "checks").glob("c*/work/at-gate"):
            with contextlib.suppress(OSError):  # the folder of a run that ended was taken away meanwhile
                (gate.parent / "go").write_text("")
        return state(a) == state(b) == "merged"

    until(both_in, "both to be in", 60)
    check([ran(t)[-1] for t in (a, b)] == ["passed", "passed"] and [ran(t).count("passed") for t in (a, b)] == [1, 1],
          "each went in with a check of its own, run again after the restart", json.dumps([ran(a), ran(b)]))

    # Work that clashes: combined first, and checked once. It is shown to the person, and in a project that lets it in, not.
    for goes_in in (False, True):
        repo, p = project(f"repo-af-clash-{goes_in}")
        h.ok("POST", f"/api/projects/{p}/after-combine", {"goes_in": goes_in}) if goes_in else None
        a, b = made(p, "writenow a.txt one", "onclash a.txt one and two\nwritenow a.txt two")
        h.finish(a); open_gate(h, "c*"); merged(a)
        code, said = h.finish(b)
        check(code == 200 and (said["finish_line"] or {}).get("state") == "combines" and ran(b) == [], "work that clashes goes to its agent before any check of it", json.dumps(said)[:500])
        if goes_in:
            at_gate(h, "c*")
            check(state(b) != "merged" and (repo / "a.txt").read_text().strip() == "one", "combined work that goes in unseen waits for its check", json.dumps(line(b)))
        else:
            h.wait(b, lambda v: idle(v) and (v["task"]["finish_line"] or {}).get("kind") == "combined")
            check(ran(b) == [], "what was combined is shown to the person, with no check yet", json.dumps(line(b)))
            h.finish(b)
        open_gate(h, "c*"); merged(b)
        check(ran(b) == ["passed"] and (repo / "a.txt").read_text().strip() == "one and two", "and it is checked once, as it goes in", json.dumps([ran(b), (repo / "a.txt").read_text()]))

    # The quick check is taken away while a task waits, and before another one is finished.
    repo, p = project("repo-af-gone")
    a, b = made(p, "writenow a.txt one", "writenow b.txt two")
    h.finish(a); at_gate(h, "c*")
    got = h.ok("POST", f"/api/projects/{p}/check-command", {"command": ALL, "quick": ""})
    check(got["check_when"] == "finish" and state(a) == "idle" and line(a)["state"] == "waits", "with the quick check gone the task in line still waits for its check", json.dumps(line(a)))
    open_gate(h, "c*"); merged(a)
    h.prompt(b, "writenow b.txt more")
    v = h.wait(b, lambda v: idle(v) and len(v["turns"]) == 2)
    code, said = h.finish(b)
    check(code == 200 and said.get("in_line") and not (repo / "b.txt").exists() and v["check"] is None, "nothing ran after the turn, and Finish has the work checked all the same", json.dumps(said)[:300])
    open_gate(h, "c*"); merged(b)
    check(ran(a) == ran(b) == ["passed"], "both went in with a check that passed", json.dumps([ran(a), ran(b)]))
    saved = h.ok("POST", f"/api/projects/{p}/check-command", {"command": ALL, "quick": "", "when": "finish"})
    check(saved["check_when"] == "finish", "the settings can be saved as they are")

    # On the command line: a failure that came while the task stood in line is not looked past.
    repo, p = project("repo-af-twice")
    (a,) = made(p, "writenow a.txt wrong")
    code, said = cli("finish", a)
    check(code == 0 and "waits for its check" in said, "finish waits for the check it started", f"{code} {said}")
    at_gate(h, "c*")
    # Paused, the line does not move: the failure is there, and the task has not left for it yet.
    h.ok("POST", f"/api/projects/{p}/pause", {})
    open_gate(h, "c*")
    until(lambda: (h.task(a)["check"] or {}).get("state") == "failed", "the check to fail")
    stood = line(a)["state"]
    again = cli("finish", a, "--anyway")
    h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
    until(lambda: (line(a) or {}).get("state") == "left" or state(a) == "merged", "the line to look at it")
    check(stood == "waits" and state(a) == "idle" and not (repo / "a.txt").exists() and line(a)["words"] == "Left the line: its check did not pass",
          "finished again after its check failed in the line, it leaves the line and does not go in", json.dumps([stood, again, line(a)]))
    code, said = cli("finish", a)
    check(code == 1 and "its check did not pass" in said and state(a) == "idle", "with the reason known, finish refuses it", f"{code} {said}")
    code, said = cli("finish", a, "--anyway")
    if "Going into main now" in said:  # the line was still at the end of its look: it goes in a moment later
        until(lambda: state(a) == "merged", "it to go in")
        said = cli("show", a)[1]
    check(code == 0 and state(a) == "merged" and ran(a) == ["failed"], "and --anyway finishes it, with no other check", f"{code} {said} {ran(a)}")
    note = lambda t: [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note" and "Merged " in e["data"].get("text", "")][-1]
    went = lambda t: h.entries("task.merge", task=t)[-1]["detail"].get("check")
    check("its work is in the project, although its check failed." in said, "the command says that it went in although its check failed", said)
    check(went(a) == {"id": h.task(a)["check"]["id"], "state": "failed", "current": True} and note(a).endswith("It was finished although its check failed."),
          "so do the record and the conversation", json.dumps([went(a), note(a)]))
    check(went(b) is None and "check" not in note(b) and "although" not in cli("show", b)[1], "of work whose check passed on it nothing is said", json.dumps([went(b), note(b)]))

    # Finished with the page's own route: a check that failed on this version, and one that failed on an earlier one.
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "exit 1", "quick": "", "when": "asked", "fix_rounds": 0})
    for more, words in ((False, "failed"), (True, "has not run since an earlier version, where it failed")):
        c = h.new_task(p, f"writenow c{more}.txt one", title="Page", mode="accept-edits", start=True)
        h.wait(c, idle)
        never = h.ok("GET", f"/api/tasks/{c}/diff").get("not_passed")
        h.ok("POST", f"/api/tasks/{c}/check")
        h.wait(c, lambda v: idle(v) and (v["check"] or {}).get("state") == "failed")
        if more:
            h.prompt(c, f"writenow c{more}.txt two")
            h.wait(c, lambda v: idle(v) and len(v["turns"]) == 2)
        asked = h.ok("GET", f"/api/tasks/{c}/diff")["not_passed"]
        code, _ = h.finish(c); merged(c)
        check(never is None and code == 200 and asked["words"] == words and note(c).endswith(f"It was finished although its check {words}.")
              and (went(c)["state"], went(c)["current"]) == ("failed", not more), f"finished on the page, it says that its check {words}", json.dumps([never, asked, note(c), went(c)]))

    # A check of the version before still runs, and one of this version comes after it: Finish waits for that, and it can
    # still keep the work out. So the question does not say that the work goes in all the same.
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": GATE + "\nexit 1", "quick": "", "when": "turn", "fix_rounds": 0})
    c = h.new_task(p, "writenow queued.txt one", title="Page", mode="accept-edits", start=True)
    at_gate(h, "c*")
    h.prompt(c, "writenow queued.txt two")
    v = h.wait(c, lambda v: idle(v) and len(v["turns"]) == 2)
    asked = h.ok("GET", f"/api/tasks/{c}/diff")
    _, said = h.finish(c)
    open_gates_until(h, lambda: (line(c) or {}).get("state") == "left", "the check of this version to send the work back")
    check((v["check"]["state"], v["check"]["current"]) == ("running", False) and asked.get("not_passed") is None and said.get("in_line")
          and not (repo / "queued.txt").exists(), "while a check of this version is still to come, the question does not say that the work goes in all the same",
          json.dumps([v["check"], asked.get("not_passed"), said])[:600])
