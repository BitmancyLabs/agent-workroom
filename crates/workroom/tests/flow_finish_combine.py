"""The flow check's `finish_combine` part, in a Workroom of its own: `flow.py WORKROOM --only finish_combine` runs it
alone. What the parts share is in flowlib.py."""
import json, pathlib, subprocess
from flowlib import check, idle, new_repo, until, Workroom, WORKROOM

GIT_WORDS = ("git", "commit", "branch", "merge", "queue", "conflict", "base", "worktree")


# fits: crates/workroom/src/engine/finish_combine* crates/workroom/src/engine/finish_line.rs
# seconds: 30
def finish_combine(base, others):
    """Finished work that clashes when its turn comes goes to its agent, and those behind it go in meanwhile. The person
    is shown the result and finishes it, or, where the project says so, it goes in by itself. A restart in the middle
    changes nothing of that."""
    try:
        cfg = base / "fb-settings" / "config.toml"
        cfg.parent.mkdir()
        h = Workroom(base / "h-fb", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        env = {**h.env, "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}
        line = lambda t: h.task(t)["task"]["finish_line"]
        state = lambda t: h.task(t)["task"]["state"]
        notes = lambda t: [e["data"].get("text", "") for e in h.task(t)["events"] if e["kind"] == "note"]

        def wait(task):
            port = h.url.rsplit(":", 1)[1]
            ran = subprocess.run([WORKROOM, "task", "wait", str(task), "--timeout", "60", "--port", port], env=env, cwd=base,
                                 text=True, stdin=subprocess.DEVNULL, capture_output=True, timeout=90)
            return ran.returncode, ran.stdout + ran.stderr

        def three(project, file, clash):
            """One changes `file`, the next changes it too and is told what to do when they clash, the third another one.
            They stand in line in that order, and the project is paused. Only the first one's check takes long enough to
            finish it and pause meanwhile, and none starts by itself after a turn: a second one of the first task's
            would let the others go in before it."""
            h.ok("POST", f"/api/projects/{project}/check-command", {"command": ""})
            prompts = [f"writenow {file} first", f"{clash}\nwritenow {file} second", f"writenow {project}-{file}-more third"]
            made = [h.new_task(project, p, title=t, mode="accept-edits", start=True) for t, p in zip(("One", "Two", "Three"), prompts)]
            for t in made:
                h.wait(t, lambda v: idle(v) and v["turns"])
            h.ok("POST", f"/api/projects/{project}/check-command", {"command": f"if grep -qsx first {file}; then sleep 6; fi", "fix_rounds": 0})
            h.ok("POST", f"/api/tasks/{made[0]}/check")
            until(lambda: (h.task(made[0])["check"] or {}).get("state") == "running", "the check to run")
            for t in made:
                status, said = h.finish(t)
                assert status == 200 and said.get("in_line"), said
                if t == made[0]:
                    h.ok("POST", f"/api/projects/{project}/pause", {})
                    h.wait(t, lambda v: v["check"]["state"] == "passed")
            return made

        goes_on = lambda project: h.ok("POST", f"/api/projects/{project}/pause", {"paused": False})

        repo = new_repo(base / "repo-fb")
        p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

        # Shown first, as every project does it until the person says otherwise.
        one, two, three_ = three(p, "a.txt", "onclash a.txt first and second")
        goes_on(p)
        code, said = wait(two)
        check(code == 3 and "Combined with newer work in main: look at it, then finish it" in said,
              "a wait ends when its agent combined it and its check passed: it is the person's to look at", f"{code} {said}")
        # Its place says so first; the record and the conversation follow.
        until(lambda: any("Combined with newer work in main" in n for n in notes(two)), "the conversation to say it")
        turns = h.task(two)["turns"]
        check(state(one) == state(three_) == "merged" and len(turns) == 2 and (repo / "a.txt").read_text().strip() == "first",
              "its agent combined it with no press of anybody's, the others went in, and nothing of it did", str(len(turns)))
        check(line(two)["kind"] == "combined" and h.task(two)["check"]["state"] == "passed" and h.task(two)["check"]["current"]
              and [len(h.entries(f"finish.line.{a}", task=two)) for a in ("combines", "combined", "left")] == [1, 1, 0]
              and any("Its agent combines the two" in n and "You see the result before it goes in" in n for n in notes(two)),
              "its check ran on the combined work, and the record and the conversation say what happened", json.dumps(line(two)))
        status, done = h.goes_in(two)
        check(status == 200 and state(two) == "merged" and (repo / "a.txt").read_text().strip() == "first and second",
              "finished again, both are in", json.dumps(done)[:300])

        # An agent that does not combine them: it is the person's, with the reason.
        _, two, last = three(p, "b.txt", "say hello")
        goes_on(p)
        code, said = wait(two)
        check(code == 3 and "Left the line: newer work in main changed the same file: b.txt. Its agent did not combine the two versions" in said
              and line(two)["kind"] == "clash" and wait(last)[0] == 0, "one its agent does not combine is sent back with both reasons", f"{code} {said}")

        # A plain folder, where combined work goes in by itself; Workroom is stopped while the agent is at it.
        family = base / "Family-fb"
        family.mkdir()
        (family / "menu.txt").write_text("monday: soup\n")
        k = h.ok("POST", "/api/projects", {"path": str(family), "keep_history": True})["id"]
        kept = h.ok("POST", f"/api/projects/{k}/after-combine", {"goes_in": True})
        check(kept["after_combine"] == "goes_in" and len(h.entries("project.after_combine")) == 1, "the person can say that combined work goes in by itself")
        _, two, last = three(k, "menu.txt", "onclash menu.txt first and second\noncombine waitfor go")
        goes_on(k)
        h.wait(two, lambda v: v["task"]["state"] == "working")
        check(line(two)["state"] == "combines" and "its agent combines it with newer work in your folder" in line(two)["words"], "while its agent is at it, it says so", json.dumps(line(two)))
        h.wait(last, lambda v: v["task"]["state"] == "merged")
        h.kill()
        h.start()
        check(line(two)["state"] == "combines", "a restart keeps its place", json.dumps(line(two)))
        h.go(two)
        code, said = wait(two)
        check(code == 0 and state(two) == "merged" and (family / "menu.txt").read_text().strip() == "first and second",
              "after a restart in the middle its agent goes on, and it goes in by itself", f"{code} {said} {line(two)} {notes(two)[-4:]}")
        words = [n for n in notes(two) if "ombine" in n and "gent" in n and "line" in n]
        check(words and not [w for w in words if any(g in w.lower().split() for g in GIT_WORDS)], "nothing of it is said in git's words", json.dumps(words))
        h.kill()
    except (AssertionError, KeyError, TypeError, subprocess.TimeoutExpired) as err:
        check(False, "the combining flow goes through", f"{type(err).__name__}: {err}")
