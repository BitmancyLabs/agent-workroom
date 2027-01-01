"""The flow check's `command_said` part, in a Workroom of its own: `flow.py WORKROOM --only command_said` runs it alone.
What the parts share is in flowlib.py, and what this shares with the other checks of a workflow's command is in
flow_command_waits.py."""
import json
from flowlib import check, idle, new_repo, rested, says, step_yaml
from flow_command_waits import bench

BLUE, FIRST, FILE = "make the title blue", "the first words", "words of the first file"


# fits: crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/actions/outcomes.rs crates/workroom/src/engine/turn/mod.rs crates/workroom/src/engine/turn/begin.rs
# seconds: 60
def command_said(base, others):
    """What the person said before a workflow's command that waits is not lost when they stop the wait or move the item:
    the next agent is told it once, with what was attached, and the one after it is not."""
    w = bench(base, others, "cs")
    h, p, flow, new, stands, began, notes, restart = (
        w.h, w.p, w.flow, w.new, w.stands, w.began, w.notes, w.restart)
    held = []

    def hold(**where):
        held.append(w.hold(**where))
        return held[-1]

    def let_go(t):
        held.remove(t)
        w.let_go(t)

    def piece(what, do):
        """One that breaks off lets go of the command it holds, so that the next ones have their place."""
        w.piece(what, do)
        while held:
            w.piece(f"{what}: the place is let go", lambda: let_go(held[-1]))

    run = lambda word: f'run_command: {{ run: ["echo", "{word}"], timeout: 60 }}'
    test, on = [run("tested"), "start_agent"], {"failed": "bad", "on": "next"}
    ask = step_yaml("ask", "Asks", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"changes": "go"})
    after = [step_yaml("next", "Next", "active", on={"enter": ["start_agent"]}), step_yaml("rest", "Rests", "waiting"), w.bad, w.end]
    flow("words", w.todo, ask, step_yaml("go", "Works", "active", on={"enter": test}, outcomes=on), *after)
    flow("talk", ask, step_yaml("go", "Talks", "active", on={"enter": test, "comment": test}, outcomes=on), *after)
    # Its list for a message is another one than the list that waits, and the step it waits in starts nothing on entering.
    flow("other", w.todo, step_yaml("go", "Works", "active", on={"enter": test, "comment": [run("another"), "start_agent"]}, outcomes=on), *after)
    flow("quiet", ask, step_yaml("go", "Talks", "active", on={"comment": test}, outcomes=on), *after)

    write = lambda t, text, *files: h.prompt(t, text, attachments=[{"name": n, "text": x} for n, x in files])
    chooses = lambda t, word, **more: h.ok("POST", f"/api/tasks/{t}/outcome", {"word": word, **more})
    flow_of = lambda t: h.task(t)["workflow"]
    lines = lambda t: [n for n in notes(t) if "your message came first" in n]
    turns = lambda t: len(h.task(t)["turns"])

    def ran(title, workflow):
        """An item an agent worked on before, at rest in a step that asks the person."""
        t = new(title, workflow, "say hello", go="next")
        h.wait(t, lambda v: idle(v) and v["turns"] and rested(v))
        h.move(t, "ask")
        h.wait(t, lambda v: v["workflow"]["waiting"] and rested(v))
        return t

    def blue(title, workflow="words"):
        """One whose command waits after an outcome with words."""
        t = ran(title, workflow)
        chooses(t, "changes", message=f"{BLUE}\ntold")
        stands(t)
        return t

    def written(title):
        """One whose command waits after a message with a file."""
        t = ran(title, "talk")
        h.move(t, "rest")
        h.move(t, "go")
        stands(t)
        write(t, f"{FIRST}\ntold", ("first.txt", FILE))
        stands(t)
        return t

    def stop(t):
        h.ok("POST", f"/api/tasks/{t}/stop")
        return flow_of(t)["why"]

    def once(t, what, *parts, before=1):
        """The next agent is told each of `parts` once, in this order, and the one after it none of them."""
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) > before and rested(v), secs=60)
        told = [x for x in says(v) if x.startswith("told: ")]
        last = told[-1] if told else ""
        at = [last.find(x) for x in parts]
        check(len(v["turns"]) == before + 1 and -1 not in at and at == sorted(at) and all(last.count(x) == 1 for x in parts), what, json.dumps([len(v["turns"]), told]))
        h.move(t, "rest")
        write(t, "thanks\ntold")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) > before + 1 and rested(v), secs=60)
        last = [x for x in says(v) if x.startswith("told: ")][-1]
        check("thanks" in last and not any(x in last for x in parts), f"{what}: the agent after it is not told it again", last)

    # The three ways on after a Stop.
    def goes_on(t, how):
        if how == "a new message":
            write(t, "go on\ntold")
        elif how == "Run this step again":
            h.move(t, "go", again=True)
        else:
            h.move(t, "next")
    WAYS = ["a new message", "Run this step again", "a move"]

    def stopped():
        holder = hold()
        words, files = [blue(f"Words, {x}") for x in WAYS], [written(f"File, {x}") for x in WAYS]
        why = [stop(t) for t in words + files]
        check(all("you stopped its wait" in x and x.endswith("What you wrote before goes to the agent that starts next") for x in why),
              "an item whose wait was stopped says that what was written before is not lost", json.dumps(why))
        # Stopped, run again and stopped again.
        twice = [blue("Words, two stops"), written("File, two stops")]
        for t in twice:
            stop(t)
            h.move(t, "go", again=True)
            stands(t)
            stop(t)
        let_go(holder)
        for t, how in [*zip(words, WAYS), (twice[0], "a move")]:
            goes_on(t, how)
        for t, how in [*zip(files, WAYS), (twice[1], "a new message")]:
            goes_on(t, how)
        for t, how in zip(words, WAYS):
            once(t, f"after a stop, an outcome's words reach the next agent with {how}", BLUE)
        for t, how in zip(files, WAYS):
            once(t, f"after a stop, a message and its file reach the next agent with {how}", FIRST, FILE)
        once(twice[0], "an outcome's words outlast two stops", BLUE)
        once(twice[1], "a message and its file outlast two stops", FIRST, FILE)
    piece("words outlast a stop", stopped)

    def in_order():
        """An outcome's words, then a message that takes them back: the newest stands last in the prompt."""
        holder = hold()
        green = "no, green after all"

        def both(title):
            t = blue(title, "talk")
            write(t, f"{green}\ntold", ("first.txt", FILE))
            stands(t)
            return t
        stops = [both(f"In order, {x}") for x in WAYS]
        for t in stops:
            stop(t)
        # The other way round: the note of a move comes after the message that waited.
        noted = written("In order, a note last")
        h.move(noted, "go", again=True, message="and a note")
        stands(noted)
        stop(noted)
        # And without a stop.
        further = both("In order, another message")
        write(further, "or grey\ntold")
        stands(further)
        let_go(holder)
        for t, how in zip(stops, WAYS):
            goes_on(t, how)
        h.move(noted, "next")
        for t, how in zip(stops, WAYS):
            last = ["go on"] if how == "a new message" else []
            once(t, f"after a stop, the newest words stand last with {how}", BLUE, green, *last, FILE)
        once(noted, "after a stop, a move's note stands after the message before it", FIRST, "and a note", FILE)
        once(further, "after another message, the newest words stand last", BLUE, green, "or grey", FILE)
    piece("the order in which words were said", in_order)

    def refused_and_restarted():
        # In a project of its own: a pause stops the commands that run in the paused one.
        holder = hold(project=h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-cs-holder"))})["id"])
        t, closed, later = written("Refused"), written("Closed meanwhile"), blue("Closed, with words")
        for x in (t, closed, later):
            stop(x)
            h.move(x, "rest")
        h.ok("POST", f"/api/projects/{p}/pause")
        status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "not taken"})
        h.ok("POST", f"/api/projects/{p}/pause", {"paused": False})
        check(status == 409 and turns(t) == 1, "a message is refused in a paused project", json.dumps([status, said]))
        let_go(holder)
        restart()
        # A message that waits itself, for a restart that waits for a command that runs, does not have it yet.
        holder = hold()
        h.ok("POST", "/api/restart", {"wait_minutes": 30})
        write(t, "and thank you\ntold", ("second.txt", "words of the second file"))
        check([q["text"] for q in h.task(t)["queued"]] == ["and thank you\ntold"], "the next message waits for a restart", json.dumps(h.task(t)["queued"]))
        h.ok("POST", "/api/restart/cancel")
        let_go(holder)
        once(t, "a refused message, a restart and a message that waited lose nothing", FIRST, "and thank you", FILE, "words of the second file")

        for x in (closed, later):
            h.ok("POST", f"/api/tasks/{x}/discard")
            write(x, "a new round\ntold")
            v = h.wait(x, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
            last = [s for s in says(v) if s.startswith("told: ")][-1]
            check("a new round" in last and not any(s in last for s in (FIRST, FILE, BLUE)), "what was kept goes with the round it was of: an item taken up again is not told it", last)
    piece("words outlast a refusal and a restart, not the item's end", refused_and_restarted)

    def moved():
        holder = hold()
        plain, noted, chosen, still = [blue(f"Moved, {x}") for x in ("no note", "a note", "another outcome", "to a step with no agent")]
        h.move(plain, "next")
        h.move(noted, "rest", message="look at the footer too\ntold")
        kept = flow_of(noted)["choice"]
        check(kept["message"] == "look at the footer too\ntold" and BLUE in kept["earlier"] and BLUE not in kept["message"], "the item shows what the person said last as the last, and what they said before beside it", json.dumps(kept))
        write(noted, "go on")
        chooses(chosen, "on", message="and then go on\ntold")
        h.move(still, "rest")
        check(flow_of(still)["choice"]["message"] == f"{BLUE}\ntold", "a move to a step that starts no agent keeps the words", json.dumps(flow_of(still)["choice"]))
        write(still, "go on")
        once(plain, "a move during the wait takes an outcome's words along", BLUE)
        once(noted, "with the move's own note, the earlier words come first", BLUE, "look at the footer too")
        once(chosen, "and so with another outcome's words", BLUE, "and then go on")
        once(still, "moved on to a step with no agent, the words reach the agent that starts later", BLUE)

        both = ran("Both", "quiet")
        chooses(both, "changes", message=BLUE)
        h.wait(both, rested)
        write(both, f"{FIRST}\ntold", ("first.txt", FILE))
        stands(both)
        h.move(both, "next")
        once(both, "a message that waited goes along with its file, and an outcome's words with it", BLUE, FIRST, FILE)
        let_go(holder)
    piece("words outlast a move", moved)

    def advice():
        holder = hold()
        same, other = written("The same command"), new("Another command", "other")
        check(len(lines(same)) == 1 and "did not run" in lines(same)[0] and "Run this step again" not in lines(same)[0], "a message that sets the same command off says that it did not run, with no advice to run it", json.dumps(lines(same)))
        write(same, "more words")
        stands(same)
        gave_way = [e["detail"]["run"] for e in h.entries("workflow.stop", task=same) if e["detail"].get("by") == "message"]
        check(len(lines(same)) == 2 and not any("Run this step again" in x for x in lines(same)) and gave_way == [["echo", "tested"]] * 2, "and so does each further one, in the record too", json.dumps([lines(same), gave_way]))
        stands(other)
        write(other, "more words")
        stands(other)
        check(len(lines(other)) == 1 and lines(other)[0].endswith("Run this step again to run it."), "where a message sets off another command, the advice stays", json.dumps(lines(other)))
        let_go(holder)
        h.wait(same, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
        check(len(began(same)) == 1, "the same command runs once", json.dumps(began(same)))
    piece("the advice to run the step again", advice)

    def nothing_said():
        holder = hold()
        t = ran("Nothing said", "words")
        h.move(t, "go")
        stands(t)
        why = stop(t)
        check(why == "you stopped its wait for a place for its command, which did not run" and flow_of(t)["choice"] is None, "with nothing said before, a stop says what it said", why)
        h.move(t, "next")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2 and rested(v))
        check("The person" not in v["turns"][1]["prompt"], "and the next agent is told nothing more", v["turns"][1]["prompt"])
        h.move(t, "rest", message="an older note")
        h.move(t, "next")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3 and rested(v))
        check(v["turns"][2]["prompt"].count("an older note") == 1, "with no command that waited, a move without a note keeps an older one", v["turns"][2]["prompt"])
        let_go(holder)
    piece("nothing said before", nothing_said)
