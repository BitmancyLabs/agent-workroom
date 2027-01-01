"""The flow check's parts about what a person said for a turn that never began, each in a Workroom of its own: `flow.py
WORKROOM --only said_not_lost` runs the first alone. They share the class here, what flow_agent_pause.py has, and what is
in flowlib.py."""
import http.client, json, signal, time
from flow_agent_pause import notes, working, WORKS
from flow_agent_pause_waits import Ahead
from flowlib import at_gate, check, GATE, git, idle, new_repo, open_gate, rested, says, step_yaml, until

ONE, TWO, THREE, FILE = "make it blue", "green after all", "pink then", "words of the file"
LAST, END, CHANGED = "and round", "a bit wider", "darker instead"
ALONG = "What you wrote before goes to the agent that starts next"
WROTE = "The person wrote:\n\n"
SILENT = {"done": "next"}


class Told(Ahead):
    """One whose steps' agents say what they were told. An item goes from `work` or `talk` (Careful reviewer's) to `next`
    (Quick's) and rests in `rest`."""
    def __init__(self, base, others, name, **more):
        super().__init__(base, others, name, **more)
        self.says_at("told", "told\noutcome done")
        self.says_at("slow", "told\nsay begun\nwaitfor go\noutcome done")
        works = lambda id, agent, prompt="told", on=WORKS, to="next", **more: step_yaml(id, id.title(), "active", agent=agent, prompt=f"prompts/{prompt}.md", on=on, outcomes={"done": to, **more})
        command = 'run_command: { run: ["echo", "tested"], timeout: 60 }'
        self.flow("steps", works("work", "careful"), works("slow", "careful", "slow"), works("next", "quick", to="rest"),
                  # A message to this one starts its agent.
                  works("talk", "careful", on={**WORKS, "comment": ["start_agent"]}),
                  works("later", "careful", on={**WORKS, "enter": ["wait_for_person"], "comment": ["start_agent"]}),
                  works("stays", "careful", on={"enter": ["start_agent"]}),
                  works("tests", "careful", on={**WORKS, "comment": [command, "start_agent"], "enter": ["wait_for_person"]}),
                  works("blocked", "careful", on={**WORKS, "unblocked": ["move_to: silent"]}),
                  works("desk", "quick", "slow"),
                  # Where an outcome leads to no agent; and where only a message starts one.
                  works("either", "careful", quiet="silent"),
                  works("checks", "careful", on={**WORKS, "enter": [command, "start_agent"]}),
                  works("listens", "careful", on={"comment": ["start_agent"], "turn_end": ["use_outcome"]}, to="rest"),
                  step_yaml("silent", "Silent", "waiting", outcomes=SILENT),
                  step_yaml("asks", "Asks", "waiting", on={"enter": ["wait_for_person"]}, outcomes=SILENT),
                  step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}))

    def item(self, title, step=None, **more):
        t = self.h.new_task(self.p, "Work.", title=title, workflow="steps", **more)
        if step:
            self.h.move(t, step)
        return t

    def rerun(self, t, note="", step="work"):
        """Run the step again, until its new start has begun or stands in the line."""
        n = len(self.h.acted(t, "start_agent"))
        self.h.move(t, step, again=True, **({"message": note} if note else {}))
        until(lambda: len(self.h.acted(t, "start_agent")) > n, f"the step of task {t} to start its agent again")

    def waits(self, title, note=ONE, step="work"):
        """An item whose turn waits for its paused agent with a note."""
        t = self.item(title, step)
        self.held(t)
        self.rerun(t, note, step)
        return t

    def outcome(self, t, note="", word="done"):
        self.h.ok("POST", f"/api/tasks/{t}/outcome", {"word": word, **({"message": note} if note else {})})

    def told(self, t):
        # Said a second time with the outcome behind it, which is no other turn.
        return [x[6:].replace(" | ", "\n") for x in says(self.h.task(t)) if x.startswith("told: ") and not x.endswith("OUTCOME: done")]

    def once(self, t, what, *turns, last="rest", file=False, earlier=0):
        """The item's turns are told these words, a list of them for each turn, once each and in this order; and nothing else
        of what the person said, but that the turn `earlier`, of an agent back in a new conversation, has them as earlier words."""
        self.h.wait(t, lambda v: rested(v) and v["task"]["step"] == last, 60)
        heard = self.told(t)
        if earlier:
            del heard[earlier:earlier + (heard[earlier] == heard[earlier + 1])]  # the agent did what stood in those words again
            heard[earlier], _, block = heard[earlier].partition("The person's earlier words")
            check(all(x in block for x in sum(map(list, turns), [])) and "The person " not in block, f"{what}: then as earlier words", block[:900])
        order = lambda text: [x for _, x in sorted((text.find(x), x) for x in (ONE, TWO, THREE) if x in text)]
        whole = "\n".join(heard)
        check([order(x) for x in heard] == [list(x) for x in turns] and all(whole.count(x) == 1 for x in sum(map(list, turns), []))
              and whole.count(FILE) == int(file), what, json.dumps(heard)[:1500])
        check(WROTE + "The person " not in whole and WROTE + "\n" not in whole and WROTE + WROTE not in whole, f"{what}: no heading too many", json.dumps(heard)[:900])

    def line_says(self, t, start):
        """The last line of the conversation that begins so."""
        return [n for n in notes(self.h.task(t)) if n.startswith(start)][-1]


def piece(what, do):
    """One that cannot run to its end fails, and leaves the others to run."""
    try:
        do()
    except Exception as e:
        check(False, what, f"{type(e).__name__}: {str(e)[:900]}")


# fits: crates/workroom/src/engine/actions/agents.rs crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/workflows.rs
# seconds: 45
def said_not_lost(base, others):
    """What a person said for a turn that waits for its paused agent is not lost when they replace that turn or take it
    away: the next agent is told it once, in the order it was said, and the one after it nothing."""
    w = Told(base, others, "nl")
    h = w.h
    w.pause()
    t = {k: w.waits(k) for k in ("Two notes", "No second note", "An outcome", "A move", "A message", "Taken out", "Stopped",
                                 "Silent", "Moved to another agent")}
    for ends in ("Discarded", "In its last step"):
        t[ends] = w.item(ends, "next")
        w.once(t[ends], f"an item that an agent worked on: {ends}", [])
        h.move(t[ends], "work"); w.held(t[ends]); w.rerun(t[ends], ONE)
    w.rerun(t["Two notes"], TWO)
    w.rerun(t["No second note"])
    w.outcome(t["An outcome"], TWO)
    h.move(t["A move"], "next", message=TWO)
    h.move(t["Moved to another agent"], "next")
    h.prompt(t["A message"], f"{TWO}\ntold")
    w.rerun(t["A message"], THREE)
    out = h.ok("POST", f"/api/tasks/{t['Taken out']}/line/out") and w.line_says(t["Taken out"], "You took it out")
    h.ok("POST", f"/api/tasks/{t['Stopped']}/stop")
    stopped = w.line_says(t["Stopped"], "You took it out")
    bare = w.item("Taken out with nothing said", "work")
    w.held(bare)
    h.ok("POST", f"/api/tasks/{bare}/line/out")
    check(ALONG in out and ALONG in stopped and ALONG not in w.line_says(bare, "You took it out"),
          "taken out of the line, it says that what you wrote goes to the next agent, and only where there is something", json.dumps([out, stopped]))
    w.rerun(t["Taken out"], TWO); w.rerun(t["Stopped"])
    h.move(bare, "silent")
    h.move(t["Silent"], "silent", message=TWO)
    check(ALONG in w.line_says(t["Silent"], "Moved from Work to Silent") and ALONG not in w.line_says(bare, "Moved from Work to Silent")
          and ALONG not in w.line_says(t["A move"], "Moved from Work"),
          "so does a move to a step that starts no agent, and no other", w.line_says(t["Silent"], "Moved from"))
    h.move(t["Silent"], "next")
    h.ok("POST", f"/api/tasks/{t['Discarded']}/discard")
    h.move(t["In its last step"], "end")
    w.again()
    w.once(t["Two notes"], "run again with a note, then with another", [ONE, TWO], [])
    w.once(t["No second note"], "run again with a note, then without one", [ONE], [])
    w.once(t["An outcome"], "a note, then an outcome with words", [ONE, TWO])
    w.once(t["A move"], "a note, then a move with a note", [ONE, TWO])
    w.once(t["Moved to another agent"], "a note, then a move to a step of another agent", [ONE])
    w.once(t["Taken out"], "a note, taken out of the line, then run again with another", [ONE, TWO], [])
    w.once(t["Stopped"], "a note, stopped, then run again", [ONE], [])
    w.once(t["Silent"], "a note, a step that does nothing on entering, then one with an agent", [ONE, TWO])
    v = h.wait(t["A message"], lambda v: rested(v) and v["task"]["step"] == "rest" and TWO in json.dumps(w.told(t["A message"])))
    heard = w.told(t["A message"])
    check([[x for x in (ONE, TWO, THREE) if x in told] for told in heard if ONE in told or TWO in told or THREE in told] == [[ONE, THREE], [TWO]]
          and heard[0].find(ONE) < heard[0].find(THREE), "a note, a message and a note: the notes in one turn, then the message", json.dumps(heard)[:1500])

    # An item that ended and is taken up again.
    for name in ("Discarded", "In its last step"):
        h.prompt(t[name], "told\noutcome done")
        h.wait(t[name], lambda v: len(v["turns"]) >= 2 and rested(v))
        check(ONE not in json.dumps(w.told(t[name])), f"taken up again, its agent is not told what was said before: {name}", json.dumps(w.told(t[name]))[:600])

    # The workflow takes the item away; and a start that fails when its time has come.
    def by_workflow():
        blocker = w.new("say done", "Blocks it", agent="quick", start=False)
        w.pause()
        b = w.item("Its blocker ends")
        h.ok("POST", f"/api/tasks/{b}/links", {"task": blocker, "as": "blocked_by"})
        h.move(b, "blocked"); w.held(b); w.rerun(b, ONE, "blocked")
        h.ok("POST", f"/api/tasks/{blocker}/discard")
        h.wait(b, lambda v: v["task"]["step"] == "silent" and v["task"]["line"] is None)
        h.move(b, "next")
        w.once(b, "a note, then a move that the workflow makes", [ONE])
        h.ok("POST", "/api/budgets", {"id": "none", "scope": "item", "measure": "turns", "limit": 1, "period": "total"})
        ran = w.item("Its budget is used up", "next")
        w.once(ran, "one turn uses its budget up", [])
        h.move(ran, "work"); w.held(ran); w.rerun(ran, ONE)
        w.again()
        v = h.wait(ran, lambda v: v["task"]["line"] is None and "could not start" in json.dumps(notes(v)))
        said = [n for n in notes(v) if "could not start" in n][-1]
        check(ALONG in said and "; then run this step again." in said, "a start that failed says that what you wrote is kept, and does not ask for it again", said)
        h.ok("POST", "/api/budgets/none", {"limit": 9})
        h.move(ran, "next")
        w.once(ran, "a note for a start that failed", [], [ONE])
    piece("words for a turn that the workflow or a refusal ends", by_workflow)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/turn/mod.rs crates/workroom/src/engine/turn/begin.rs crates/workroom/src/engine/turn_behind.rs crates/workroom/src/engine/restart.rs
# seconds: 50
def said_not_lost_room(base, others):
    """The same for a turn that waits for a free place or for a restart, and beside what Workroom asks for itself: the
    words go with the turn that carries the step's start, and with no other that begins before it."""
    w = Told(base, others, "nr", settings='[machine]\nturns = "1"\n')
    h = w.h
    limit = lambda n: w.cfg.write_text(f'[intake]\nschedules = "on"\n[machine]\nturns = "{n}"\n' if n else '[intake]\nschedules = "on"\n')

    def holder(title="Has the place"):
        t = w.new("say begun\nwaitfor go", title, agent="quick")
        w.ran(t, "begun")
        return t
    in_line = lambda t: until(lambda: w.line(t), f"task {t} to wait for room")

    def for_room():
        first = holder()
        t = w.item("Waits for room", "work"); in_line(t)
        w.rerun(t, ONE); w.rerun(t, TWO)
        h.go(first)
        w.once(t, "with one place, a note and then another", [ONE, TWO], [])
    piece("words for a turn that waits for room", for_room)

    # Files both sides changed: combined by the agent that wrote the work, Quick.
    limit(0)
    w.says_at("writes", "onclash both.txt both-sides\nwritenow both.txt task-side\noutcome done")
    w.flow("combines", step_yaml("write", "Write", "active", agent="quick", prompt="prompts/writes.md", on=WORKS, outcomes={"done": "work"}),
           step_yaml("work", "Work", "active", agent="careful", prompt="prompts/told.md", on=WORKS, outcomes={"done": "rest"}),
           step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}))

    def written(name):
        repo = new_repo(base / f"repo-nr-{name}")
        p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        t = h.new_task(p, "Work.", title=name, workflow="combines")
        h.move(t, "write")
        h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest")
        (repo / "both.txt").write_text("main-side\n")
        git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "main-side")
        return t
    asks = lambda x: "these files have conflicts" in x["prompt"]
    noted = lambda x: x["prompt"].count(ONE)

    def alone():
        t = written("alone")
        w.pause()
        h.move(t, "work"); w.held(t); w.rerun(t, ONE)
        n = len(h.task(t)["turns"])
        h.ok("POST", f"/api/tasks/{t}/update")
        v = h.wait(t, lambda v: len(v["turns"]) == n + 1 and idle(v))
        check(asks(v["turns"][-1]) and noted(v["turns"][-1]) == 0, "what Workroom asks for itself is not told the note of the step's turn", v["turns"][-1]["prompt"][:900])
        w.again()
        v = h.wait(t, lambda v: len(v["turns"]) == n + 2 and rested(v))
        check([noted(x) for x in v["turns"][n:]] == [0, 1], "and the step's turn after it is", json.dumps([x["prompt"] for x in v["turns"][n:]])[:1500])
    piece("Workroom's request ahead of the step's turn", alone)

    def stopped_first():
        w.says_at("writes", "onclash both.txt both-sides\noncombine say combines\noncombine waitfor go\nwritenow both.txt task-side\noutcome done")
        t = written("stopped")
        w.pause()
        h.move(t, "work"); w.held(t); w.rerun(t, ONE)
        n = len(h.task(t)["turns"])
        h.ok("POST", f"/api/tasks/{t}/update")
        w.ran(t, "combines")
        # The agent that combines is stopped too, and goes on ahead of the step's start.
        w.pause(agent="quick")
        h.wait(t, idle)
        w.again(agent="quick")
        h.wait(t, lambda v: working(v) and len(v["turns"]) == n + 2 and says(v).count("combines") == 2)
        h.go(t); h.wait(t, idle)
        w.again()
        v = h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest" and noted(v["turns"][-1]))
        check([noted(x) for x in v["turns"][n:]] == [0] * (len(v["turns"]) - n - 1) + [1],
              "a stopped turn that goes on ahead of the step's start is not told its note", json.dumps([x["prompt"] for x in v["turns"][n:]])[:1500])
    piece("a stopped turn ahead of the step's start", stopped_first)
    w.says_at("writes", "onclash both.txt both-sides\nwritenow both.txt task-side\noutcome done")

    def in_its_place():
        t = written("in its place")
        # Not `told` alone, which stops where the step's part begins.
        w.says_at("told", "told all\noutcome done")
        limit(1)
        first = holder("Has the place again")
        h.move(t, "work"); in_line(t); w.rerun(t, ONE)
        n = len(h.task(t)["turns"])
        h.ok("POST", f"/api/tasks/{t}/update")
        until(lambda: any("combin" in x or "both" in x for x in notes(h.task(t))), "Update to ask for the files to be combined")
        h.go(first)
        v = h.wait(t, lambda v: len(v["turns"]) > n and rested(v))
        text = w.told(t)[-1]
        check(len(v["turns"]) == n + 1 and text.count("Workroom merged the branch ") == 1 and text.count(ONE) == 1
              and text.find("Workroom merged the branch ") < text.find(ONE) < text.rfind("told all\n"),
              "the step's turn takes the request's place: one turn does both and is told the note, ahead of the step's part", json.dumps([len(v["turns"]) - n, text])[:2500])
        w.says_at("told", "told\noutcome done")
        limit(0)
    piece("the step's turn in the place of Workroom's request", in_its_place)

    def for_restart():
        limit(0)
        checks = w.project("checks")
        h.ok("POST", f"/api/projects/{checks}/check-command", {"command": GATE, "fix_rounds": 0})
        w.new("writenow a.txt one", "Its check keeps the restart waiting", agent="quick", project=checks, mode="accept-edits")
        at_gate(h, "c*")
        run = h.ok("GET", "/api/restart")["run"]
        h.ok("POST", "/api/restart")
        two, alone, silent = (w.item(x) for x in ("Two notes", "One note", "To a silent step"))
        for t in (two, alone, silent):
            h.move(t, "work", message=ONE)
            until(lambda: "starts once Workroom has restarted" in json.dumps(h.task(t)["task"]), "the turn to be kept for after the restart")
        w.rerun(two, TWO)
        h.move(silent, "silent"); h.move(silent, "next")
        open_gate(h, "c*")

        def another():
            try:
                return h.ok("GET", "/api/restart")["run"] != run
            except (OSError, http.client.HTTPException):
                return False
        until(another, "Workroom to have started again", 60)
        w.once(two, "held back for a restart, a note and then another", [ONE, TWO], [])
        w.once(alone, "held back for a restart, a note", [ONE], [])
        w.once(silent, "held back for a restart, a note and two moves", [ONE])
    piece("words for a turn held back for a restart", for_restart)

    def cut():
        t = w.item("Cut by a restart", "slow")
        w.ran(t, "begun"); h.go(t); h.wait(t, lambda v: v["task"]["step"] == "rest" and rested(v))
        h.move(t, "slow", message=ONE)
        h.wait(t, lambda v: working(v) and says(v).count("begun") == 2)
        h.kill(); h.start()
        n = len(h.task(t)["turns"])
        h.wait(t, lambda v: working(v) and says(v).count("begun") >= 2)
        h.ok("POST", f"/api/tasks/{t}/stop")
        h.wait(t, lambda v: rested(v))
        w.rerun(t, TWO, "slow")
        h.wait(t, lambda v: working(v) and TWO in v["turns"][-1]["prompt"]); w.ran(t, "begun")
        h.go(t)
        h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest")
        new = [x["prompt"] for x in h.task(t)["turns"] if TWO in x["prompt"]]
        ran, earlier = new[0], new[-1].partition("The person's earlier words")[2]  # the last is Quick's, who had the item before
        check(len(new) == 2 and ONE not in ran and [new[1].count(x) for x in (ONE, TWO)] == [earlier.count(x) for x in (ONE, TWO)] == [1, 1],
              "a turn that began and was cut was told: the next is not told it again, and another agent's once, as earlier words", json.dumps([n, new])[:1800])
    piece("words for a turn that a restart cut", cut)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/actions/outcomes.rs crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/turn/mod.rs crates/workroom/src/engine/attached.rs
# seconds: 40
def said_not_lost_older(base, others):
    """A message that waits in the line, with a note before it and one after it, for an item put where no agent starts: its
    turn is told all of it in the order it was said, and shows as the person wrote it."""
    w = Told(base, others, "no")
    h = w.h
    write = lambda t, text: h.prompt(t, f"{text}\ntold")
    shown = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt" and e["data"]["by"] == "person"]

    def told(t, what, *words, own=TWO):
        """The item's last turn, told these words once each in this order; the conversation has the message alone."""
        v = h.wait(t, lambda v: rested(v) and not v["task"]["line"] and own in json.dumps(shown(v)), 60)
        whole = "\n".join(w.told(t))
        at = [whole.find(x) for x in words]
        check(-1 not in at and at == sorted(at) and all(whole.count(x) == 1 for x in words), what, json.dumps(w.told(t))[:1500])
        return shown(v)

    # Each ran already: a message to an item that never did goes nowhere until its agent was started. Its own agent is the
    # paused one, which takes a message in a step that names none.
    names = ("A move", "An outcome", "Two notes since", "A message since", "Changed", "Between", "Taken back", "Run again since", "To a list")
    t = {k: w.item(k, "stays", agent="careful") for k in (*names, "Written after")}
    for x in t.values():
        h.wait(x, lambda v: v["turns"] and rested(v))
    w.pause()
    for k, x in t.items():
        step = "either" if k == "An outcome" else "work"
        h.move(x, step); w.held(x); w.rerun(x, ONE, step)
    after = t.pop("Written after")
    for k in names:
        h.prompt(t[k], TWO if k == "To a list" else f"{TWO}\ntold")
    for k in ("A move", "A message since", "Changed", "Between", "Taken back"):
        h.move(t[k], "silent", message=THREE)
    w.outcome(t["An outcome"], THREE, "quiet")
    # The step's turn has the newer note too, and is then left with no other word.
    w.rerun(t["Run again since"], THREE)
    h.move(t["Run again since"], "silent")
    h.move(t["Two notes since"], "silent", message=THREE)
    h.move(t["Two notes since"], "asks", message=LAST)
    # In a step whose list for a message starts its agent.
    h.move(t["To a list"], "listens", message=THREE)
    write(t["A message since"], LAST)
    for k in ("Between", "Taken back"):
        write(t[k], LAST)
        h.move(t[k], "asks", message=END)
    waiting = lambda k: h.task(t[k])["queued"]
    h.ok("POST", f"/api/tasks/{t['Taken back']}/queued/{waiting('Taken back')[0]['id']}/drop")
    h.move(after, "silent", message=TWO)
    write(after, THREE)
    # Each waits again before it begins: over a restart for its paused agent, then for room.
    h.kill(); h.start()
    for x in (*t.values(), after):
        w.held(x)
    h.ok("POST", f"/api/tasks/{t['Changed']}/queued/{waiting('Changed')[0]['id']}/edit", {"text": f"{CHANGED}\ntold"})
    check([q["text"] for q in waiting("A move")] == [f"{TWO}\ntold"], "a message that waits keeps the person's own words alone",
          json.dumps(waiting("A move"))[:600])
    w.cfg.write_text('[intake]\nschedules = "on"\n[machine]\nturns = "1"\n')
    holder = w.new("say begun\nwaitfor go", "Has the place", agent="quick")
    w.ran(holder, "begun")
    w.again()
    for x in (*t.values(), after):
        until(lambda: w.line(x).get("for", "paused") != "paused", f"task {x} to wait for room")
    h.go(holder)
    own = told(t["A move"], "a note, a message, then a move with a note", ONE, TWO, THREE)
    check(own == [f"{TWO}\ntold"], "the conversation shows that message as the person wrote it", json.dumps(own))
    told(t["An outcome"], "a note, a message, then an outcome with words", ONE, TWO, THREE)
    told(t["Two notes since"], "a note, a message and two moves with a note", ONE, TWO, THREE, LAST)
    told(t["Changed"], "a note, a message changed while it waits, a move with a note between", ONE, CHANGED, THREE, own=CHANGED)
    told(t["A message since"], "a note, a message, a move with a note, a message", ONE, TWO, THREE, LAST, own=LAST)
    told(t["Between"], "a note, a message, a note, a message, a note", ONE, TWO, THREE, END, LAST, own=LAST)
    told(t["Taken back"], "the same with the first message taken back", ONE, THREE, LAST, END, own=LAST)
    told(t["Run again since"], "a note, a message, run again with a note, then a move without one", ONE, TWO, THREE)
    told(after, "two notes, then a message", ONE, TWO, THREE, own=THREE)
    v = h.wait(t["To a list"], lambda v: rested(v) and v["task"]["step"] == "rest", 60)
    whole = "\n".join(w.told(t["To a list"]))
    check(0 <= whole.find(ONE) < whole.find(TWO) < whole.find(THREE) and all(whole.count(x) == 1 for x in (ONE, TWO, THREE)),
          "a note, a message, a note, where a list of the step starts the agent with the message", json.dumps(w.told(t["To a list"]))[:1500])
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/actions/outcomes.rs crates/workroom/src/engine/actions/mod.rs crates/workroom/src/engine/actions/room.rs crates/workroom/src/engine/turn_behind.rs
# seconds: 50
def said_not_lost_message(base, others):
    """The same for a message with a file, over a restart too; for one that waits with a command or for room in a step; and
    beside a turn that the pause stopped, which is told nothing of what waits behind it: what a step's had been told goes to the
    next, and a message's goes on after it."""
    w = Told(base, others, "nm", settings='[machine]\ncommands = "1"\n')
    h = w.h
    write = lambda t, text: h.prompt(t, text, attachments=[{"name": "list.txt", "text": FILE}])
    w.pause()

    def message(title):
        t = w.item(title, "later")
        write(t, ONE); w.held(t)
        return t
    here, over = message("A file"), message("A file over a restart")
    note = w.waits("A note over a restart")
    h.move(here, "talk", message=TWO); w.held(here)
    until(lambda: len(h.acted(here, "start_agent")) == 2, "the second start to stand in the line")
    h.kill(); h.start()
    h.move(over, "talk", message=TWO); w.rerun(note, TWO)

    # Stopped by the pause, with a newer start of the same step behind it.
    w.again()
    left, twice = w.item("A message's turn stopped, then run again", "stays"), w.item("Told, then stopped", "slow")
    h.wait(left, lambda v: v["turns"] and rested(v))
    h.prompt(left, "say begun\nwaitfor go\nsay message-ran")
    for t in (left, twice):
        w.ran(t, "begun")
    h.ok("POST", f"/api/tasks/{twice}/stop"); h.wait(twice, rested)
    w.rerun(twice, ONE, "slow")
    h.wait(twice, lambda v: working(v) and says(v).count("begun") == 2)
    w.once(here, "a message with a file, then a move with a note", [ONE, TWO], [], file=True)
    w.once(over, "a message with a file, a restart, then a move with a note", [ONE, TWO], [], file=True)
    w.once(note, "a note, a restart, then run again with another", [ONE, TWO], [])
    w.pause()
    for t in (left, twice):
        w.held(t)
    w.rerun(left, ONE, "stays"); w.rerun(twice, TWO, "slow")
    w.again()
    h.wait(twice, lambda v: working(v) and TWO in v["turns"][-1]["prompt"]); h.go(twice)
    texts = lambda v: [x["prompt"] for x in v["turns"]]
    h.wait(left, lambda v: says(v).count("begun") == 2, 60)
    h.go(left)
    v = h.wait(left, lambda v: "message-ran" in says(v) and rested(v), 60)
    # Asked only now: between the step's turn and the message's the item is at rest for a moment only.
    w.once(left, "a message's turn that was stopped, then its step run again with a note", [], [ONE], last="stays")
    check(len(v["turns"]) == 4 and ONE in v["turns"][2]["prompt"] and "say message-ran" in v["turns"][3]["prompt"], "the message's turn goes on after the step's, once", json.dumps(texts(v))[:900])
    v = h.wait(twice, lambda v: rested(v) and v["task"]["step"] == "rest")
    check([(x.count(ONE), x.count(TWO)) for x in texts(v) if ONE in x or TWO in x] == [(1, 0), (1, 1)],
          "a turn that began with a note and was stopped by a pause: the next is told that note and the new one, once each", json.dumps(texts(v))[:900])

    # With a command that waits for its place, moved on with no note.
    w.flow("hold", step_yaml("go", "Holds", "active", on={"enter": [f'run_command: {{ run: {json.dumps(["bash", "-c", GATE])}, timeout: 300 }}']}, outcomes={"ok": "end", "failed": "end"}))
    holds = h.new_task(w.p, "Hold.", title="Holds the place", workflow="hold")
    h.move(holds, "go"); at_gate(h, f"t{holds}", "commands")

    def command(title, step):
        def do():
            t = w.item(title, "tests")
            write(t, ONE)
            until(lambda: h.task(t)["task"]["command_waits"], "the command to wait")
            h.move(t, step); h.wait(t, lambda v: v["task"]["step"] == step)
            h.move(t, "next")
            w.once(t, f"a message that waits with a command, moved to {title}", [ONE], file=True)
        piece(title, do)
    command("a step that does nothing on entering", "silent")
    command("one that only waits for the person", "asks")

    def took_over():
        t = w.item("A message before the command", "stays", agent="careful")
        h.wait(t, lambda v: v["turns"] and rested(v))
        h.move(t, "checks", message=ONE)
        until(lambda: h.task(t)["task"]["command_waits"], "the command to wait")
        w.pause()
        h.prompt(t, f"{TWO}\ntold"); w.held(t)
        h.move(t, "silent", message=THREE)
        w.again()
        h.wait(t, lambda v: len(v["turns"]) == 2 and rested(v))
        w.once(t, "a note, a message that takes the place of a command that waits, then a move with a note", [], [ONE, TWO, THREE], last="silent")
    piece("a message before the command", took_over)
    open_gate(h, f"t{holds}", "commands")

    # For room in another step, and the step the item stands in is run again.
    w.flow("room", step_yaml("in", "In", "backlog", on={"comment": ["move_to: sort"]}),
           step_yaml("sort", "Sorting", "active", on={"enter": ["move_to: full"]}, outcomes={"on": "next"}),
           step_yaml("full", "Full", "waiting", max_items=1), step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}),
           step_yaml("next", "Next", "active", agent="quick", prompt="prompts/told.md", on=WORKS, outcomes={"done": "rest"}))
    h.move(h.new_task(w.p, "Work.", title="Has the place", workflow="room"), "full")

    def room(title, note):
        def do():
            t = h.new_task(w.p, "Work.", title=title, workflow="room"); h.move(t, "in")
            write(t, ONE)
            h.wait(t, lambda v: rested(v) and v["task"]["step"] == "sort" and v["task"]["line"])
            h.move(t, "sort", again=True, **({"message": TWO} if note else {}))
            h.wait(t, lambda v: rested(v) and v["task"]["step"] == "sort" and v["task"]["line"])
            h.move(t, "next")
            w.once(t, f"a message that waits for room, the present step run again {title}, then a move", [ONE, TWO] if note else [ONE], file=True)
        piece(title, do)
    room("with a note", True)
    room("without one", False)
    h.kill(signal.SIGTERM)
