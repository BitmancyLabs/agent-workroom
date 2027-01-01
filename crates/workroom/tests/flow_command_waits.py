"""The flow check's `command_waits` part, in a Workroom of its own: `flow.py WORKROOM --only command_waits` runs it alone.
What the parts share is in flowlib.py, and what this shares with flow_command_cut.py is here."""
import contextlib, json, pathlib, signal, sqlite3, time
from types import SimpleNamespace
from flowlib import at_gate, check, GATE, git, idle, new_repo, open_gate, rested, says, step_yaml, until, workflow_yaml, Workroom


def shell(words):
    return json.dumps(["bash", "-c", words])


def bench(base, others, name, one=True):
    """A Workroom whose machine has one place for heavy commands (`one`), a project, and what the checks look at."""
    cfg = base / f"{name}-settings" / "config.toml"
    cfg.parent.mkdir(parents=True)
    limit = lambda on: cfg.write_text('[machine]\ncommands = "1"\n' if on else "")
    limit(one)
    h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_MACHINE_COMMAND_MEMORY": "0"}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-{name}"))})["id"]
    flow = lambda id, *steps: h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml(id, steps[0].split("id: ")[1].split("\n")[0], *steps)})
    todo, end = step_yaml("todo", "To do", "backlog"), step_yaml("end", "End", "done")
    bad = step_yaml("bad", "Went wrong", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"on": "end"})
    # Holds the machine's one place until its gate is opened.
    flow("hold", todo, step_yaml("go", "Holds", "active", on={"enter": [f"run_command: {{ run: {shell(GATE)}, timeout: 300 }}"]}, outcomes={"ok": "end", "failed": "bad"}), bad, end)

    running = lambda t: h.task(t)["workflow"]["running"] or {}
    # The commands that began, and how each that ended did.
    began = lambda t: [e["data"] for e in h.task(t)["events"] if e["kind"] == "workflow" and e["data"].get("result") == "running"]
    ended = lambda t: [e["detail"] for e in h.acted(t, "run_command")]
    results = lambda t: [d["result"] for d in ended(t)]
    notes = lambda t: [e["data"].get("text", "") for e in h.task(t)["events"] if e["kind"] == "note"]
    bell = lambda t: [n for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == t]

    def stands(t):
        """The item's command waits for its place."""
        until(lambda: running(t).get("action") == "run_command" and h.task(t)["task"]["command_waits"], f"the command of item {t} to wait for its place", 30, 0.05)

    def new(title, workflow, prompt="nothing", project=None, go="go"):
        t = h.new_task(project or p, prompt, title=title, workflow=workflow)
        if go:
            h.move(t, go)
        return t

    def hold(title="Holds the place", project=None):
        t = new(title, "hold", project=project)
        at_gate(h, f"t{t}", "commands")
        return t

    def let_go(t):
        open_gate(h, f"t{t}", "commands")
        h.wait(t, lambda v: v["task"]["step"] == "end" and rested(v))

    def restart(how=signal.SIGTERM, meanwhile=None, back=True):
        """End Workroom so, do something while it is stopped, and start it again."""
        h.kill(how)
        if meanwhile:
            with contextlib.closing(sqlite3.connect(h.home / "workroom.db")) as con:
                meanwhile(con); con.commit()
        h.start(back)

    def piece(what, do):
        """One piece of a part: one that cannot run to its end fails and leaves the others to run."""
        try:
            do()
        except Exception as e:
            check(False, what, f"{type(e).__name__}: {str(e)[:900]}")

    return SimpleNamespace(**locals())


# fits: crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/actions/command.rs crates/workroom/src/engine/actions/status.rs crates/workroom/src/engine/actions/mod.rs
# seconds: 60
def command_waits(base, others):
    """A workflow's command that waits for its place on the machine is not lost by a restart, and holds the item as
    little as the wait for the project's check does: after a restart it runs once and the list goes on from it, and a
    stop, a move, an outcome or a message that comes first takes its place."""
    w = bench(base, others, "cw")
    h, p, flow, new, hold, let_go, stands, began, ended, results, running, piece, restart = (
        w.h, w.p, w.flow, w.new, w.hold, w.let_go, w.stands, w.began, w.ended, w.results, w.running, w.piece, w.restart)
    runs = lambda words: f"run_command: {{ run: {json.dumps(words)}, timeout: 60 }}"
    on = {"ok": "end", "failed": "bad"}
    flow("one", w.todo, step_yaml("build", "Building", "active", on={"enter": ["start_agent"], "turn_end": ["move_to: go"]}),
         step_yaml("go", "Testing", "active", on={"enter": [runs(["echo", "ran"])]}, outcomes=on), w.bad, w.end)
    agent = lambda trigger, first: step_yaml("go", "Testing", "active", on={trigger: [first, runs(["echo", "second"]), "start_agent"]}, outcomes={"failed": "bad"})
    flow("two", w.todo, agent("enter", runs(["bash", "-c", GATE + "; echo the first"])), w.bad, w.end)
    flow("talk", step_yaml("go", "Talks", "active", on={"comment": [runs(["echo", "noted"]), "start_agent"]}), w.end)
    # A message to an item of this one is taken also in a paused project: it starts no agent.
    flow("noted", w.todo, step_yaml("go", "Testing", "active", on={"enter": [runs(["echo", "ran"])], "comment": ["wait_for_person"]}, outcomes=on), w.bad, w.end)
    step = lambda t: h.task(t)["task"]["step"]
    done = lambda t: h.wait(t, lambda v: v["task"]["step"] == "end" and rested(v), secs=60)
    built = lambda title: new(title, "one", "say built", go="build")

    # The four ways a person takes over an item whose command waits, and what each leaves.
    def takeovers(project=None):
        items = [new(f"Taken over by {how}", "one", project=project) for how in ("a stop", "a move", "an outcome")]
        items.append(new("Taken over by a message", "noted", project=project) if project else built("Taken over by a message"))
        for t in items:
            stands(t)
        return items

    def take_over(items):
        stop, move, outcome, message = items
        h.ok("POST", f"/api/tasks/{stop}/stop")
        h.ok("POST", f"/api/tasks/{move}/move", {"step": "todo"})
        h.ok("POST", f"/api/tasks/{outcome}/outcome", {"word": "failed"})
        h.ok("POST", f"/api/tasks/{message}/prompt", {"text": "say heard you"})
        left = [h.task(t)["workflow"] for t in items]
        return [f["running"] and f["running"]["action"] for f in left], left

    # ------------------------------------------------------------------ over a restart
    def over_a_restart():
        two = new("Two commands", "two")
        at_gate(h, f"t{two}", "commands")
        holder = new("Holds the place", "hold"); stands(holder)
        open_gate(h, f"t{two}", "commands")
        at_gate(h, f"t{holder}", "commands")
        stands(two)
        one = new("One command", "one"); stands(one)
        talk = new("Written to", "talk", go=None)
        h.ok("POST", f"/api/tasks/{talk}/prompt", {"text": "say heard the message", "attachments": [{"name": "list.txt", "text": "the attached words"}]})
        stands(talk)
        moves = h.task(two)["workflow"]["moves"]
        restart()

        def once():
            v = done(one)
            check(results(one) == ["ok"] and len(began(one)) == 1 and not v["workflow"]["needs_person"],
                  "a command that waited for its place at a restart runs once after it, and the item follows its result", json.dumps([results(one), v["workflow"]["why"]]))

        def the_second():
            v = h.wait(two, lambda v: idle(v) and v["turns"], secs=30)
            told = v["turns"][0]["prompt"]
            kept = [(d["trigger"], d["principal"], d["by"]) for d in ended(two)]
            check(results(two) == ["ok", "ok"] and len(began(two)) == 2 and "the first" in told and "`echo second` ran" in told and told.index("the first") < told.index("`echo second` ran"),
                  "the list goes on at the second command, the first is not run again, and the agent after them is told what both said", json.dumps([results(two), told]))
            check(len(set(kept)) == 1 and kept[0] == ("enter", "person", "move") and v["workflow"]["moves"] == moves,
                  "what set the list off and the count of moves are as they were", json.dumps([kept, v["workflow"]["moves"], moves]))

        def the_message():
            v = h.wait(talk, lambda v: idle(v) and v["turns"], secs=30)
            check("heard the message" in says(v) and "list.txt" in json.dumps([e for e in v["events"] if e["kind"] == "prompt"]) and results(talk) == ["ok"],
                  "the message that set the list off reaches the agent after the restart, with what was attached", json.dumps(v["events"])[-900:])
        piece("one command that waited goes on after a restart", once)
        piece("the second command of a list goes on after a restart", the_second)
        piece("a person's message goes on after a restart", the_message)
    piece("a waiting command goes on after a restart", over_a_restart)

    # ------------------------------------------------------------------ taken over
    def taken_over():
        holder = hold()
        items = takeovers()
        left, flows = take_over(items)
        check(all(a != "run_command" for a in left), "a stop, a move, an outcome and a message each end the wait", json.dumps(left))
        check(flows[0]["needs_person"] and "you stopped" in flows[0]["why"], "an item whose wait was stopped waits for the person, who is told that they did it", flows[0]["why"])
        let_go(holder)
        h.wait(items[3], lambda v: idle(v) and "heard you" in says(v))
        after = new("Comes after them", "one"); done(after)
        check([began(t) for t in items] == [[], [], [], []] and [step(t) for t in items[:3]] == ["go", "todo", "bad"],
              "and the command does not run once the place is free", json.dumps([[len(began(t)), step(t)] for t in items]))
    piece("a person takes over an item whose command waits", taken_over)

    def paused_and_taken_over():
        q = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-cw-q"))})["id"]
        holder = hold()
        items = takeovers(q)
        left = new("Left alone", "one", project=q); stands(left)
        h.ok("POST", f"/api/projects/{q}/pause")
        restart()
        until(lambda: h.task(holder)["workflow"]["needs_person"], "the command that held the place to be left to the person")
        time.sleep(1.5)  # a command that would start in a paused project has the time to
        check([len(began(t)) for t in items + [left]] == [0] * 5 and running(left).get("waits") is True,
              "in a paused project no command starts after a restart, and the item still says that it waits", json.dumps([running(t) for t in items + [left]]))
        take_over(items)
        h.ok("POST", f"/api/projects/{q}/pause", {"paused": False})
        done(left)
        time.sleep(1)
        check(results(left) == ["ok"] and len(began(left)) == 1, "it runs once when the project goes on", json.dumps(results(left)))
        check([len(began(t)) for t in items] == [0] * 4, "and not where a stop, a move, an outcome or a message came first", json.dumps([[len(began(t)), step(t)] for t in items]))
    piece("a paused project holds a waiting command back", paused_and_taken_over)

    # ------------------------------------------------------------------ what holds it back, and what ends it
    def held_back():
        holder = hold()
        old, slow, moved, stays = new("Older", "one"), built("Comes back slowly"), built("Branch moved"), new("Kept in place", "one")
        for t in (old, slow, moved, stays):
            stands(t)

        def said(ask):
            """What is answered once the turn before the command is over: until then the answer is to try again."""
            answer = ask()
            return None if "try again in a moment" in answer[1].get("error", "") else answer
        over = "the turn before the waiting command to be over"
        refused = until(lambda: said(lambda: h.call("POST", f"/api/tasks/{stays}/discard")), over), until(lambda: said(lambda: h.finish(moved, secs=0)), over)
        check([r[0] for r in refused] == [409, 409] and all("wait for it, or stop it" in r[1]["error"] for r in refused) and not began(stays),
              "Finish and Discard are refused while a command waits, and say to wait or to stop it", str(refused))
        work = pathlib.Path(h.task(moved)["task"]["worktree"])
        (work / "more.txt").write_text("more\n"); git(work, "add", "-A"); git(work, "commit", "-q", "-m", "more")

        def meanwhile(con):
            # As an earlier version left it, whose command may have run: no word that it waits.
            f = json.loads(con.execute("SELECT flow FROM tasks WHERE id = ?", (old,)).fetchone()[0])
            f["running"].pop("waits", None)
            con.execute("UPDATE tasks SET flow = ? WHERE id = ?", (json.dumps(f, separators=(",", ":")), old))
            # And a turn of the item that the end cut, whose work takes a while to come back.
            con.execute("UPDATE turns SET state = 'running', cut_why = 'to see it' WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?)", (slow,))
            # The write that would take the word away from this one fails.
            con.execute(f"CREATE TRIGGER stays BEFORE UPDATE OF flow ON tasks WHEN OLD.id = {stays} AND json_extract(OLD.flow, '$.running.waits') "
                        "AND json_extract(NEW.flow, '$.running.waits') IS NULL BEGIN SELECT RAISE(ABORT, 'the disk is full'); END")
        h.env["WORKROOM_TEST_SLOW_BRING_BACK"] = f"{slow}:15000"
        restart(meanwhile=meanwhile, back=False)
        until(lambda: h.task(moved)["workflow"]["needs_person"], "the item whose branch moved to be looked at")
        check(h.cut_work() == 1 and not began(slow) and running(slow).get("waits") is True, "while the item's cut work is brought back its command waits", json.dumps(running(slow)))
        why = h.task(moved)["workflow"]["why"]
        check(not began(moved) and "another commit" in why, "a command whose item is at another commit by then does not start, and the item says so", why)
        f = h.task(old)["workflow"]
        check(f["needs_person"] and not began(old), "a mark that does not say that the command waited runs nothing and waits for the person", json.dumps(f)[:400])
        done(slow)
        check(results(slow) == ["ok"], "it runs once the work is back", json.dumps(results(slow)))
        time.sleep(1.5)
        check(not began(stays) and running(stays).get("waits") is True, "where the write that says that it starts fails, it does not start", json.dumps(running(stays)))
        with contextlib.closing(sqlite3.connect(h.home / "workroom.db")) as con:
            con.execute("DROP TRIGGER stays"); con.commit()
        done(stays)
        check(results(stays) == ["ok"] and len(began(stays)) == 1, "and once it can be written, the command runs once", json.dumps(results(stays)))
        h.env.pop("WORKROOM_TEST_SLOW_BRING_BACK")
    piece("what holds a waiting command back", held_back)

    # ------------------------------------------------------------------ while a restart waits
    def comes_due_meanwhile():
        w.limit(False)
        h.ok("POST", f"/api/projects/{p}/check-command", {"command": f"{GATE}; echo checked", "when": "asked"})
        view = lambda: h.call("GET", "/api/restart")[1]

        def meanwhile(title):
            """A command that comes due while a restart waits for a project's check."""
            c = h.new_task(p, "writenow a.txt a\nsay wrote", title=f"{title}, checked", mode="accept-edits", start=True)
            h.wait(c, lambda v: idle(v) and v["turns"])
            h.ok("POST", f"/api/tasks/{c}/check")
            gate = f"c{h.task(c)['check']['id']}"
            at_gate(h, gate)
            h.ok("POST", "/api/restart", {"wait_minutes": 30})
            t = new(title, "one")
            time.sleep(3)  # one that would start has the time to
            told = h.task(t)["task"]["command_waits"] or {}
            check(not began(t) and "restart" in told.get("words", ""), f"{title}: a command that comes due while a restart waits does not start, and says why", json.dumps([len(began(t)), told]))
            return t, gate
        t, gate = meanwhile("Called off")
        h.ok("POST", "/api/restart/cancel")
        done(t)
        check(results(t) == ["ok"], "called off, it runs then", json.dumps(results(t)))
        open_gate(h, gate)
        t, gate = meanwhile("Restarted")
        before = view()["run"]
        open_gate(h, gate)

        def up():
            try:
                return view()["run"] != before and not h.cut_work()
            except Exception:
                return False
        until(up, "Workroom to have started again", 60, 0.1)
        done(t)
        check(results(t) == ["ok"] and len(began(t)) == 1, "and it runs once after the restart", json.dumps(results(t)))
    piece("a command that comes due while a restart waits", comes_due_meanwhile)
