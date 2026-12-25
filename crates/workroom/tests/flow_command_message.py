"""The flow check's `command_message` part, in a Workroom of its own: `flow.py WORKROOM --only command_message` runs it
alone. What the parts share is in flowlib.py, and what this shares with the other checks of a workflow's command is in
flow_command_waits.py."""
import contextlib, json, pathlib, sqlite3, time
from flowlib import at_gate, check, git, idle, rested, says, step_yaml, until
from flow_command_waits import bench


# fits: crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/actions/outcomes.rs crates/workroom/src/engine/composer/mod.rs crates/workroom/src/engine/composer/queue.rs crates/workroom/src/db/commands.rs
# seconds: 45
def command_message(base, others):
    """A person's message takes the place of a workflow's command that waits: what they said before, and no agent was
    told, goes with it whichever way it goes on, and the conversation and the record say that the command did not run. A
    command that cannot start once its place comes brings one notification."""
    w = bench(base, others, "cm")
    h, p, flow, new, hold, let_go, stands, began, running, notes, bell, piece, restart = (
        w.h, w.p, w.flow, w.new, w.hold, w.let_go, w.stands, w.began, w.running, w.notes, w.bell, w.piece, w.restart)
    test = 'run_command: { run: ["echo", "tested"], timeout: 60 }'
    flow("words", w.todo, step_yaml("ask", "Asks", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"changes": "go"}),
         step_yaml("go", "Works", "active", on={"enter": [test, "start_agent"]}, outcomes={"failed": "bad", "on": "next"}),
         step_yaml("next", "Next", "active", on={"enter": ["start_agent"]}), w.bad, w.end)
    flow("talk", step_yaml("go", "Talks", "active", on={"comment": [test, "start_agent"]}, outcomes={"failed": "bad", "on": "next"}),
         step_yaml("next", "Next", "active", on={"enter": ["start_agent"]}), w.bad, w.end)
    flow("one", w.todo, step_yaml("build", "Building", "active", on={"enter": ["start_agent"], "turn_end": ["move_to: go"]}),
         step_yaml("go", "Testing", "active", on={"enter": [test]}, outcomes={"ok": "end", "failed": "bad"}), w.bad, w.end)
    write = lambda t, text, *files: h.ok("POST", f"/api/tasks/{t}/prompt", {"text": text, "attachments": [{"name": n, "text": x} for n, x in files]})
    # Everything the agent was given with each turn that asks for it, files and what Workroom says first with it.
    told = lambda t: [x for x in says(h.task(t)) if x.startswith("told: ")]
    gave_way = lambda t: [e["detail"] for e in h.entries("workflow.stop", task=t) if e["detail"].get("by") == "message"]
    lines = lambda t: [n for n in notes(t) if "your message came first" in n]

    def kept(t):
        with contextlib.closing(sqlite3.connect(h.home / "workroom.db")) as con:
            row = con.execute("SELECT data FROM workflow_kept WHERE task_id = ? AND kind = 'command_wait'", (t,)).fetchone()
        return json.loads(row[0])

    def in_order(text, *parts):
        at = [text.find(x) for x in parts]
        return -1 not in at and at == sorted(at) and all(text.count(x) == 1 for x in parts)

    def blue(t):
        h.wait(t, lambda v: v["workflow"]["waiting"] and rested(v))
        h.ok("POST", f"/api/tasks/{t}/outcome", {"word": "changes", "message": "make the title blue"})
        stands(t)
        return t

    def chosen(title):
        """An item whose command waits after the person chose an outcome, with words for the next agent."""
        t = new(title, "words", go="ask")
        return blue(t)

    def written(title):
        """One whose command waits after a message of the person's, with a file."""
        t = new(title, "talk", go=None)
        write(t, "the first words\ntold", ("first.txt", "words of the first file"))
        stands(t)
        return t

    # The agent of an item that never ran is started by its workflow alone: a turn goes before.
    def ran(title):
        t = new(title, "words", "say hello", go="next")
        h.wait(t, lambda v: idle(v) and v["turns"])
        h.move(t, "ask")
        return blue(t)

    def words_go_along():
        holder = hold()
        a, b, moved = ran("An outcome's words"), written("Two messages"), written("Moved on")
        big = len(json.dumps(kept(b)))
        write(a, "and thank you\ntold")
        v = h.wait(a, lambda v: idle(v) and len(v["turns"]) == 2)
        check(in_order(told(a)[-1], "make the title blue", "and thank you"), "what the person said with an outcome goes to the agent with the message that takes the command's place", told(a)[-1])
        check(v["workflow"]["choice"] is None, "and the next agent is not told it again", json.dumps(v["workflow"]["choice"]))
        check(len(lines(a)) == 1 and "`echo tested`" in lines(a)[0] and "Run this step again" in lines(a)[0], "the conversation says in one line which command did not run, and what to do for it", json.dumps(notes(a)))
        check([(d["what"], d["waited"], d["run"]) for d in gave_way(a)] == [("run_command", True, ["echo", "tested"])], "and so does the record", json.dumps(gave_way(a)))
        check(set(kept(a)) == {"n"}, "of what its list carried only the number stays", json.dumps(kept(a))[:300])

        write(b, "the second words\ntold", ("second.txt", "words of the second file"))
        stands(b)
        check(len(json.dumps(kept(b))) > big, "a second message in a step that takes messages waits with the first, for the command of its own list")
        h.ok("POST", f"/api/tasks/{moved}/outcome", {"word": "on"})
        h.wait(moved, lambda v: idle(v) and v["turns"])
        check(in_order(told(moved)[-1], "the first words", "words of the first file"), "an outcome chosen meanwhile takes the message along to the next step's agent", told(moved)[-1])
        let_go(holder)
        h.wait(b, lambda v: idle(v) and v["turns"])
        check(len(h.task(b)["turns"]) == 1 and in_order(told(b)[-1], "the first words", "the second words") and in_order(told(b)[-1], "words of the first file", "words of the second file"),
              "the agent gets both messages and both files, in the order they were written", json.dumps(told(b)))
        check(not began(a) and len(began(b)) == 1, "and only the command of the second message's list ran", json.dumps([began(a), began(b)]))
    piece("a person's earlier words go with the message that takes a command's place", words_go_along)

    def queued_and_refused():
        # Two messages wait behind a turn: the first sets the list off as the turn ends, the second is sent now.
        t = new("Sent from the line", "talk", go=None)
        write(t, "waitfor go")
        h.wait(t, lambda v: v["task"]["state"] == "working")
        holder = hold()
        write(t, "the first words\ntold", ("first.txt", "words of the first file"))
        write(t, "the second words\ntold", ("second.txt", "words of the second file"))
        h.go(t)
        stands(t)
        waits = h.task(t)["queued"]
        check([q["text"] for q in waits] == ["the second words\ntold"], "the second message still waits while the first one's command does", json.dumps(waits))
        h.ok("POST", f"/api/tasks/{t}/queued/{waits[0]['id']}/now")

        # And one that has to wait itself, for a restart.
        late = ran("Waits for a restart")
        h.ok("POST", "/api/restart", {"wait_minutes": 30})
        write(late, "and thank you\ntold")
        check([q["text"] for q in h.task(late)["queued"]] == ["and thank you\ntold"] and running(late) == {} and len(lines(late)) == 1, "a message written while a restart waits takes the place too, and waits", json.dumps(h.task(late)["queued"]))
        h.ok("POST", "/api/restart/cancel")
        h.wait(late, lambda v: idle(v) and len(v["turns"]) == 2)
        check(in_order(told(late)[-1], "make the title blue", "and thank you"), "what was said before goes with it then", told(late)[-1])

        # One that is refused changes nothing.
        no = chosen("Refused")
        was = kept(no)
        status, said = h.call("POST", f"/api/tasks/{no}/prompt", {"text": "not taken"})
        check(status == 409 and running(no).get("waits") is True and kept(no) == was and not lines(no) and not gave_way(no),
              "a message that is refused puts the wait back whole, and nothing says that it took its place", json.dumps([status, said, running(no)]))
        let_go(holder)
        h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2)
        check(in_order(told(t)[-1], "the first words", "the second words") and in_order(told(t)[-1], "words of the first file", "words of the second file"),
              "a waiting message that is sent now takes the first one's words and file along", told(t)[-1])
        h.wait(no, lambda v: idle(v) and v["turns"])
        check(len(began(no)) == 1 and "make the title blue" in h.task(no)["turns"][0]["prompt"] and "not taken" not in h.task(no)["turns"][0]["prompt"], "its command runs, and the agent after it is told what was said before", h.task(no)["turns"][0]["prompt"])
    piece("earlier words go with a message that waits or is refused", queued_and_refused)

    def cannot_start():
        def moved_on(title):
            t = new(title, "one", "say built", go="build")
            stands(t)
            work = pathlib.Path(h.task(t)["task"]["worktree"])
            (work / "more.txt").write_text("more\n"); git(work, "add", "-A"); git(work, "commit", "-q", "-m", "more")
            return t

        def one_notice(t, when):
            h.wait(t, lambda v: v["workflow"]["needs_person"])
            until(lambda: bell(t), f"a notification for the item {when}", 10)
            time.sleep(0.5)  # a second one has the time to come
            check(not began(t) and len(bell(t)) == 1 and "another commit" in bell(t)[0]["body"], f"a command that cannot start once its place comes brings one notification, with why ({when})", json.dumps(bell(t)))
        holder = hold()
        t = moved_on("Changed meanwhile")
        let_go(holder)
        one_notice(t, "with no restart")
        hold("Cut by the restart")
        t = moved_on("Changed before a restart")
        restart()
        one_notice(t, "over a restart")
    piece("a command that cannot start", cannot_start)
