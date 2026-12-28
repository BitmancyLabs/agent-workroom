"""The flow check's `starts` part, in a Workroom of its own: `flow.py WORKROOM --only starts` runs it alone.
What the parts share is in flowlib.py."""
import shutil, signal, sqlite3, threading, time
from flowlib import check, idle, new_repo, says, until, Workroom

# Files of installed packages in the big task's worktree. How long copying them takes counts for nothing: the start is held
# just before it copies them (`held`). So what these checks see is a start under way; that the copying itself holds nothing
# others need is not seen here.
MANY = 200


# seconds: 40
def starts(base, others):
    """Starts of different tasks do not wait for each other's copying: while a task with many files gets its sandbox,
    another one starts. The task itself is held meanwhile: a second message waits in line and Discard is refused. A
    budget used up, or a pause, while the files were copied still stops the turn. The turns a restart cut start again
    side by side too."""
    try:
        clock = base / "starts-clock"
        clock.write_text("0")  # the look at the clock, which starts cut turns again, is each second
        # While this file is there, the big task's files are not done being copied (`test_slow_start`, by its title).
        held = base / "starts-held"
        h = Workroom(base / "h-starts", {"WORKROOM_TEST_CLOCK_FILE": str(clock), "WORKROOM_TEST_SLOW_START": str(held), "WORKROOM_CONFIG": str(base / "starts-settings" / "config.toml")}).start(); others.append(h)
        repo = new_repo(base / "repo-starts")
        # Kept out of git, as installed packages are.
        (repo / ".git" / "info" / "exclude").write_text("node_modules/\n")
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        # The big one is made first: started one after another, it would go before the others.
        big, small, other = (h.new_task(project, "say ready", title=t, start=True) for t in ("Big, slow start", "Small", "Other"))
        for t in (big, small, other):
            h.wait(t, idle)
        # Stopped, so that each next turn gets a new sandbox with the files copied in.
        h.kill(signal.SIGTERM)
        packages = h.home / "worktrees" / f"t{big}" / "node_modules"
        for n in range(MANY):
            if n % 200 == 0:
                (packages / f"p{n // 200}").mkdir(parents=True)
            (packages / f"p{n // 200}" / f"f{n}.js").write_text("module.exports = 1\n")
        h.start()

        con = sqlite3.connect(h.home / "workroom.db")
        sid = con.execute("SELECT id FROM sessions WHERE task_id = ?", (big,)).fetchone()[0]
        con.close()
        prompts = lambda t: [e["id"] for e in h.task(t)["events"] if e["kind"] == "prompt"]
        answers = {}

        def ask(name, fn):
            def run():
                try:
                    answers[name] = fn()
                except Exception as e:
                    answers[name] = (0, f"{type(e).__name__}: {e}")
            thread = threading.Thread(target=run); thread.start()
            return thread

        def hold(name, text):
            """A message to the big task, given while its files are being copied; `held.unlink()` lets them be done."""
            held.write_text("")
            thread = ask(name, lambda: h.call("POST", f"/api/tasks/{big}/prompt", {"text": text}))
            until(lambda: held.read_text() == "waits", "the big task's files to be on their way", every=0.05)
            return thread

        first = hold("first", "sleep 3\nsay first")
        second = ask("second", lambda: h.call("POST", f"/api/tasks/{big}/prompt", {"text": "say second"}))
        discard = ask("discard", lambda: h.call("POST", f"/api/tasks/{big}/discard"))
        h.prompt(small, "say meanwhile")
        alone = len(prompts(big)) == 1
        check(alone and len(prompts(small)) == 2, "a task starts while another task's start is still under way, its files not copied",
              f"the big task had {len(prompts(big))} turns when the small one had started")
        held.unlink()
        for thread in (first, second, discard):
            thread.join()
        check(answers["first"][0] == 200 and answers["second"][0] == 200 and answers["discard"][0] == 409,
              "a second message and Discard for the task whose files are copied wait for its start, which goes through", str(answers)[:600])
        v = h.wait(big, lambda v: idle(v) and len(v["turns"]) >= 3 and not v["queued"], secs=60)
        check([t["state"] for t in v["turns"]] == ["done"] * 3 and says(v).count("first") == 1 and says(v).count("second") == 1,
              "it gets one turn for each message, one after the other", str([(t["state"], t["prompt"][:40]) for t in v["turns"]]))
        h.wait(small, idle)

        def copying(name):
            """A message to the big task after a stop, given while its files are being copied in again."""
            h.kill(signal.SIGTERM)
            work = h.home / "sessions" / f"s{sid}" / "work"
            shutil.rmtree(work, ignore_errors=True)  # an idle task's old copy: seen again, it is the new one
            h.start()
            return hold(name, "say " + name)

        # Six turns so far today: a budget of seven has room for one of two that start together.
        h.ok("POST", "/api/budgets", {"id": "seven", "scope": "org:default", "measure": "turns", "limit": 7, "period": "total"})
        late = copying("over the budget")
        h.prompt(small, "say the seventh")
        held.unlink()
        late.join()
        status, said = answers["over the budget"]
        check(status == 409 and "the budget for the organization Default (7 turns in all)" in said.get("error", "") and len(h.task(big)["turns"]) == 3 and len(h.task(small)["turns"]) == 3,
              "a turn that started meanwhile and used up the budget keeps the other from starting", str(answers["over the budget"])[:400])
        h.wait(small, idle)
        h.ok("POST", "/api/budgets/seven/remove")
        late = copying("in a paused project")
        h.ok("POST", f"/api/projects/{project}/pause", {})
        held.unlink()
        late.join()
        status, said = answers["in a paused project"]
        check(status == 409 and "is paused" in said.get("error", "") and len(h.task(big)["turns"]) == 3,
              "no turn starts in a project that was paused while the files were copied", str(answers["in a paused project"])[:400])
        h.ok("POST", f"/api/projects/{project}/pause", {"paused": False})

        # A restart that cuts three turns: the small ones go on without waiting for the big one.
        cut = (big, small, other)
        for t in cut:
            h.prompt(t, "sleepfirst 100\nsleep 100")
        before = {t: len(h.wait(t, lambda v: v["turns"][-1]["state"] == "running")["turns"]) for t in cut}
        h.kill(signal.SIGTERM)

        def in_db(*steps):
            """Run each step on the store of a stopped Workroom, and give the rows of the last."""
            con = sqlite3.connect(h.home / "workroom.db")
            for step in steps:
                rows = con.execute(step).fetchall()
            con.commit(); con.close()
            return rows
        # The small ones' work is back first, and they would start first for that alone. So this start only brings the
        # work back, with each turn's start again put off; at the next one all three are due at the first look, the big
        # one first in line: started one after another, it goes before the others.
        in_db("CREATE TRIGGER put_off AFTER INSERT ON resume_after_limit BEGIN "
              "UPDATE resume_after_limit SET at = at + 100000 WHERE session_id = NEW.session_id; END")
        h.start()
        h.kill(signal.SIGTERM)
        line = [r[0] for r in in_db("DROP TRIGGER put_off", "UPDATE resume_after_limit SET at = 0", "SELECT task_id FROM resume_after_limit")]
        check(line == list(cut), "the three cut turns wait to start again, the big task's first in line", str(line))
        # The big one's copying goes on until both others have started: started one after another, they never would.
        held.write_text("")
        h.start()
        # Who has started is told by the turns: a turn's prompt in the conversation is written after the turn, on a busy disk
        # so much later that a task's last one may still be that of the turn before.
        begun = lambda: [t for t in cut if len(h.task(t)["turns"]) > before[t]]
        end = time.time() + 90
        while time.time() < end and not (held.read_text() == "waits" and len(begun()) >= 2):
            time.sleep(0.1)
        copied, first = held.read_text(), begun()
        held.unlink()
        check(copied == "waits" and first == [small, other], "turns a restart cut start again side by side, not one after another's files are copied",
              f"the big task's copying: {copied!r}; started meanwhile: {first}")
        h.wait(big, lambda v: len(v["turns"]) > before[big], secs=90)
        for t in (small, other):
            h.wait(t, lambda v: len(v["turns"]) > before[t], secs=90)
        check([len(h.task(t)["turns"]) - before[t] for t in cut] == [1, 1, 1], "each of them once")
        h.kill(signal.SIGTERM)
    except Exception as e:
        check(False, "the checks of starts side by side could not run to their end", f"{type(e).__name__}: {str(e)[:400]}")
