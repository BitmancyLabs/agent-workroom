"""The flow check's parts about what a person said to a step that starts no agent, each in a Workroom of its own: `flow.py
WORKROOM --only said_no_agent` runs the first alone. They share the class here, what flow_said_not_lost.py has, and what is in
flowlib.py."""
import contextlib, json, signal, sqlite3
from flow_agent_pause import notes, WORKS
from flow_said_not_lost import ALONG, FILE, ONE, piece, THREE, Told, TWO
from flowlib import at_gate, check, GATE, git, idle, open_gate, rested, says, step_yaml, until

LINE = f"{ALONG}."
STOPS = "The workflow stopped in the step"
run = lambda *words: f"run_command: {{ run: {json.dumps(words)}, timeout: 300 }}"


class NoAgent(Told):
    """One whose items start in a step `in-STEP`: a message there moves them to STEP, and so does its outcome `go`. They go on
    to `next` and `after` (Quick's) and rest in `rest`."""
    def __init__(self, base, others, name, **more):
        super().__init__(base, others, name, **more)
        agent = {"agent": "quick", "prompt": "prompts/told.md"}
        works = lambda id, to, on=WORKS, **more: step_yaml(id, id.title(), "active", on=on, outcomes={"done": to, **more}, **agent)
        rests = lambda id, on=None, **outcomes: step_yaml(id, id.title(), "waiting", **({"on": on} if on else {}), outcomes=outcomes)
        # Its program is not there; its command ends with a word the step does not have; it waits for the person; it does
        # nothing; its command failed, for which it has no word.
        self.steps = [works("gone", "next", {**WORKS, "enter": [run("no-such-program-here"), "start_agent"]}),
                      rests("word", {"enter": [run("true")]}, other="next"),
                      rests("asks", {"enter": ["wait_for_person"], "comment": ["wait_for_person"]}, go="next", still="silent"),
                      rests("silent", go="next", still="asks"),
                      works("fails", "next", {**WORKS, "enter": [run("false")]}),
                      # These start an agent after something of their own.
                      works("well", "after", {**WORKS, "enter": [run("true"), "start_agent"]}),
                      rests("checked", {"enter": ["run_check"]}, ok="next", failed="rest"),
                      step_yaml("sort", "Sort", "active", on={"enter": ["move_to: desk"]}),
                      # A check that leads to no agent, and one whose word the step does not have.
                      rests("quiet", {"enter": ["run_check"]}, ok="silent", failed="rest"),
                      rests("odd", {"enter": ["run_check"]}, failed="rest"),
                      # What its command said is about one commit, with which it waits for room.
                      rests("stale", {"enter": [run("true")]}, ok="desk", failed="rest"),
                      rests("gate", {"enter": [run("bash", "-c", GATE)]}, ok="rest", failed="rest")]
        starts = [step_yaml(f"in-{id}", f"In {id}", "backlog", on={"comment": [f"move_to: {id}"]}, outcomes={"go": id})
                  for id in ("gone", "word", "asks", "silent", "fails", "well", "checked", "sort", "quiet", "odd", "stale", "end")]
        self.flow("ends", *starts, *self.steps, step_yaml("desk", "Desk", "active", max_items=1, on=WORKS, outcomes={"done": "after"}, **agent),
                  works("next", "after"), works("after", "rest"), step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}))

    def item(self, title, step=None, **more):
        t = self.h.new_task(self.p, "Work.", title=title, workflow="ends", **more)
        if step:
            self.h.move(t, step)
        return t

    def write(self, t, text=ONE, file=True):
        self.h.prompt(t, text, **({"attachments": [{"name": "list.txt", "text": FILE}]} if file else {}))

    def at(self, t, step):
        return self.h.wait(t, lambda v: v["task"]["step"] == step and rested(v) and not v["workflow"]["running"])

    def lines(self, t):
        """The lines of the conversation that say where the person's words go."""
        return [n for n in notes(self.h.task(t)) if ALONG in n]

    def stopped(self, t, what):
        """The one line that says why the workflow stopped, which ends with where the words go."""
        self.h.wait(t, lambda v: rested(v) and v["workflow"]["waiting"] and "The workflow stopped" in json.dumps(notes(v)))
        said = self.lines(t)
        check(len(said) == 1 and said[0].startswith("The workflow stopped") and said[0].endswith(f" {LINE}") and said[0].count(ALONG) == 1,
              f"{what}: the line that says why it stopped ends with where the words go", json.dumps(notes(self.h.task(t)))[-900:])

    def back(self, title, step):
        """An item that two agents worked on before, back in `step`."""
        t = self.item(title, "next", agent="quick")
        self.once(t, f"an item that ran before: {title}", [], [])
        self.h.move(t, step)
        return t


# fits: crates/workroom/src/engine/actions/mod.rs crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/actions/outcomes.rs
# seconds: 20
def said_no_agent(base, others):
    """A message with a file, and an outcome with words, for a step whose list ends without an agent: the agent that starts
    next is told them once, with the file, and the one after it is not. The conversation says once that a message is kept."""
    w = NoAgent(base, others, "na")
    h = w.h
    for step, flags, how in (("gone", True, "its command's program does not exist"), ("fails", True, "its command failed, and it has no word for that"),
                             ("word", False, "its command ends with a word it does not have"),
                             ("asks", False, "it only waits for the person"), ("silent", False, "it does nothing on entering")):
        def one():
            wrote, chose, bare = (w.item(f"{x}: {how}", f"in-{step}") for x in ("A message", "An outcome", "Nothing said"))
            w.write(wrote)
            w.outcome(chose, ONE, "go")
            w.outcome(bare, word="go")
            for t in (wrote, chose, bare):
                w.at(t, step)
            if flags:
                w.stopped(wrote, f"a message, {how}")
                w.stopped(chose, f"an outcome's words, {how}")
            else:
                until(lambda: w.lines(wrote), "the line that says that the message is kept")
                check(w.lines(wrote) == [LINE], f"a message, {how}: a line of its own says once where it goes", json.dumps(w.lines(wrote)))
                check(w.lines(chose) == [], f"an outcome's words, {how}: they stand with the choice, and nothing more is said", json.dumps(w.lines(chose)))
            check(w.lines(bare) == [], f"nothing said, {how}: nothing is said to be kept", json.dumps(w.lines(bare)))
            h.move(wrote, "next")
            # Another step that starts none, with an outcome that brings no words, or a move that does not.
            if step in ("asks", "silent"):
                w.outcome(chose, word="still")
                w.at(chose, "silent" if step == "asks" else "asks")
            h.move(chose, "next")
            w.once(wrote, f"a message with a file, {how}", [ONE], [], file=True)
            w.once(chose, f"an outcome's words, {how}", [ONE], [])
        piece(how, one)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/actions/project_check.rs crates/workroom/src/engine/actions/room.rs crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/words_kept.rs crates/workroom/src/engine/actions/closing.rs
# seconds: 90
def said_no_agent_more(base, others):
    """What waits for something of its own is told once and not kept twice; words outlast a choice without any, a refused move
    and a command that cannot begin; the item's end drops them; and nothing says twice that they are kept."""
    w = NoAgent(base, others, "nb", settings='[machine]\ncommands = "1"\n')
    h = w.h
    h.ok("POST", f"/api/projects/{w.p}/check-command", {"command": "true", "fix_rounds": 0})

    def own():
        well, checked = w.item("A command that ends well", "in-well"), w.item("A check", "in-checked")
        for t in (well, checked):
            w.write(t)
        w.once(well, "a command that ends well, then the agent", [ONE], [], file=True)
        w.once(checked, "a check, then a step with an agent", [ONE], [], file=True)
        check(w.lines(well) + w.lines(checked) == [], "of a message that an agent is told nothing is said to be kept", json.dumps([w.lines(well), w.lines(checked)]))
        quiet, words, odd = w.item("A check, then no agent", "in-quiet"), w.item("The same with words", "in-quiet"), w.item("A check without a way", "in-odd")
        w.write(quiet); w.write(odd); w.outcome(words, ONE, "go")
        for t in (quiet, words):
            w.at(t, "silent")
        until(lambda: w.lines(quiet), "the line that says that the message is kept")
        check(w.lines(quiet) == [LINE] and w.lines(words) == [], "a check that leads to no agent: the message has its line once, an outcome's words none",
              json.dumps([w.lines(quiet), w.lines(words)]))
        w.stopped(odd, "a check whose word the step does not have")
        for t in (quiet, words, odd):
            h.move(t, "next")
        for t, what in ((quiet, "a message, a check and no agent"), (odd, "a message, and a check without a way")):
            w.once(t, what, [ONE], [], file=True)
        w.once(words, "an outcome's words, a check and no agent", [ONE], [])
    piece("what goes on by itself", own)

    def room():
        w.says_at("told", "told\nsay begun\nwaitfor go\noutcome done")
        holder = w.item("Has the desk", "desk")
        w.ran(holder, "begun")
        w.says_at("told", "told\noutcome done")
        t = {k: w.item(k, f"in-{k}") for k in ("sort", "stale")}
        third, silent, asked = w.item("To a third step", "in-sort"), w.item("To a silent step", "in-sort"), w.item("Two, then on", "in-sort")
        for x in (*t.values(), third, silent, asked):
            w.write(x)
            h.wait(x, lambda v: rested(v) and v["task"]["line"])
        check(all(w.lines(x) == [] for x in (*t.values(), third, silent, asked)), "of a message that waits for room nothing is said to be kept")
        h.move(third, "next")
        h.move(silent, "silent")
        said = [n for n in notes(h.task(silent)) if n.startswith("Moved from Sort to Silent")]
        check(len(said) == 1 and said[0].endswith(f" {LINE}") and len(w.lines(silent)) == 1 and w.lines(third) == [],
              "the line of a move to a third step that starts no agent says where the message goes", json.dumps([said, w.lines(third)]))
        w.outcome(silent, TWO, "go")
        h.move(asked, "asks", message=TWO)
        w.at(asked, "asks")
        check(len(w.lines(asked)) == 1, "a step that waits for the person after it does not say it again", json.dumps(w.lines(asked)))
        h.move(asked, "next")
        w.once(third, "a message that waited for room, then a move to a third step", [ONE], [], file=True)
        w.once(silent, "the same by way of a step that starts none, then an outcome with words", [ONE, TWO], [], file=True)
        w.once(asked, "the same with a note", [ONE, TWO], [], file=True)
        # What its move was about is another commit by the time there is room.
        git(h.task(t["stale"])["task"]["worktree"], "commit", "-q", "--allow-empty", "-m", "by hand")
        h.go(holder)
        w.once(t["sort"], "a place in a full step", [ONE], [], file=True)
        w.stopped(t["stale"], "a move that waited for room and is refused")
        h.move(t["stale"], "next")
        w.once(t["stale"], "a move that waited for room and is refused", [ONE], [], file=True)
    piece("room in a step", room)

    def cannot_begin():
        holder = w.item("Holds the place", "gate")
        at_gate(h, f"t{holder}", "commands")
        t, chose, stops = w.item("Another commit", "in-well"), w.item("Another commit, words", "in-well"), w.item("Its check is stopped", "in-checked")
        w.write(t); w.outcome(chose, ONE, "go")
        for x in (t, chose):
            until(lambda: h.task(x)["task"]["command_waits"], "the command to wait for its place")
            git(h.task(x)["task"]["worktree"], "commit", "-q", "--allow-empty", "-m", "by hand")
        w.write(stops)
        until(lambda: (h.task(stops)["workflow"]["running"] or {}).get("action") == "run_check", "the check to be waited for")
        h.ok("POST", f"/api/tasks/{stops}/stop")
        w.stopped(stops, "a check whose wait the person stopped")
        open_gate(h, f"t{holder}", "commands")
        for x, what in ((t, "a message and a command that cannot begin"), (chose, "words and a command that cannot begin")):
            w.stopped(x, what)
        for x in (t, chose, stops):
            h.move(x, "next")
        w.once(t, "a message and a command that cannot begin", [ONE], [], file=True)
        w.once(chose, "words and a command that cannot begin", [ONE], [])
        w.once(stops, "a message and a check whose wait was stopped", [ONE], [], file=True)
    piece("a wait that ends without its command or check", cannot_begin)

    def words():
        t = w.item("Two with words, one without", "in-silent")
        w.outcome(t, ONE, "go"); w.outcome(t, TWO, "still"); w.at(t, "asks"); w.outcome(t, word="go")
        w.once(t, "two outcomes with words, then one without", [ONE, TWO], [])
        three = w.item("Three messages", "in-asks")
        for n, text in enumerate((ONE, TWO, THREE), 1):
            w.write(three, text, file=n == 1)
            until(lambda: len(w.lines(three)) >= n, f"the line of message {n}")
            w.at(three, "asks")
        check(w.lines(three) == [LINE] * 3, "three messages to a step that only waits have a line each", json.dumps(w.lines(three)))
        h.kill(); h.start()
        w.at(three, "asks")
        check(w.lines(three) == [LINE] * 3, "and a restart adds none", json.dumps(w.lines(three)))
        w.outcome(three, word="go")
        w.once(three, "three messages to a step that only waits", [ONE, TWO, THREE], [], file=True)
    piece("words and messages that add up", words)

    def with_message():
        """The turn of a message, in a step that starts none and says nothing of messages."""
        t = w.back("Words, then a message", "in-silent")
        w.outcome(t, ONE, "go")
        h.ok("POST", f"/api/projects/{w.p}/pause", {"paused": True})
        status, said = h.call("POST", f"/api/tasks/{t}/prompt", {"text": "not taken"})
        h.ok("POST", f"/api/projects/{w.p}/pause", {"paused": False})
        check(status == 409 and ONE in (h.task(t)["workflow"]["choice"] or {}).get("message", ""), "a refused message leaves the words kept", json.dumps([status, said]))
        n = len(h.task(t)["turns"])
        w.write(t, f"{TWO}\ntold", file=False)
        v = h.wait(t, lambda v: len(v["turns"]) == n + 1 and idle(v) and rested(v))
        shown = [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt" and e["data"]["by"] == "person"]
        check(shown[-1] == f"{TWO}\ntold" and v["workflow"]["choice"] is None, "the conversation shows the message as it was written", json.dumps(shown))
        h.move(t, "next")
        w.once(t, "an outcome's words, then a message: its turn is told both", [], [], [ONE, TWO], [], [])
        # One that waits for its paused agent while the item goes on to a step of that agent's.
        both = w.back("Words, then a message that waits", "in-silent")
        w.outcome(both, ONE, "go")
        w.pause(agent="quick")
        w.write(both, f"{TWO}\ntold", file=False); w.held(both)
        h.move(both, "next")
        w.again(agent="quick")
        h.wait(both, lambda v: v["task"]["step"] == "rest" and rested(v) and not v["queued"] and TWO in json.dumps(w.told(both)))
        whole = "\n".join(w.told(both))
        check(whole.count(ONE) == 1 and whole.count(TWO) == 1, "words, a message that waits and then a step's start: each is told once", json.dumps(w.told(both))[:1500])
    piece("words that go with the next message", with_message)

    def ends():
        final, closed, came, older = (w.back(x, "in-silent") for x in ("In its last step", "Discarded", "A message ends it", "Closed by an older Workroom"))
        for t in (final, closed):
            w.write(t); w.at(t, "silent")
            w.outcome(t, TWO, "still"); w.at(t, "asks")
            # Where a message goes to the agent.
            w.outcome(t, word="still"); w.at(t, "silent")
        said = {t: len(w.lines(t)) for t in (final, closed)}
        h.move(final, "end", message=THREE)
        h.ok("POST", f"/api/tasks/{closed}/discard")
        h.move(came, "in-end")
        w.write(came)
        h.wait(came, lambda v: v["task"]["step"] == "end" and rested(v))
        h.move(older, "silent")
        h.ok("POST", f"/api/tasks/{older}/discard")
        # As an older Workroom left it: closed, with a choice that no agent was told.
        h.kill(signal.SIGTERM)
        with contextlib.closing(sqlite3.connect(h.home / "workroom.db")) as con:
            con.execute("INSERT OR REPLACE INTO workflow_kept (task_id, kind, data, ts) VALUES (?, 'choice', ?, 1)", (older, json.dumps({"word": "go", "message": ONE})))
            con.commit()
            gone = con.execute("SELECT data FROM workflow_kept WHERE task_id = ? AND kind = 'said_dropped'", (came,)).fetchall()
        check(ONE in str(gone), "a message that itself ends the item is remembered as one that no agent was told", str(gone))
        h.start()
        check(all(len(w.lines(t)) == n for t, n in said.items()) and w.lines(came) == [], "of words that an item's end drops nothing is said")
        for t in (final, closed, came, older):
            n = len(h.task(t)["turns"])
            h.prompt(t, "told")
            h.wait(t, lambda v: len(v["turns"]) > n and rested(v) and idle(v))
            heard = json.dumps(w.told(t))
            check(not any(x in heard for x in (ONE, TWO, THREE, FILE)), "taken up again, its agent is told nothing of the round before", heard[:900])
    piece("the item's end", ends)

    def no_workflow():
        t = h.new_task(w.p, "say hello", title="No workflow of its own", agent="quick", start=True)
        h.wait(t, lambda v: v["turns"] and idle(v))
        w.write(t, f"{ONE}\ntold")
        v = h.wait(t, lambda v: len(v["turns"]) == 2 and idle(v))
        heard = "\n".join(w.told(t))
        check(heard.count(ONE) == 1 and heard.count(FILE) == 1 and w.lines(t) == [], "a task on the built-in workflow is told a message as before", heard[:900])
    piece("a task without a workflow of its own", no_workflow)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/actions/status.rs
# seconds: 25
def said_command_cut(base, others):
    """A command that the end of Workroom cuts, before its step's agent: what the person said stays with the item, which says
    so once, and goes once to the next agent. One that may run again tells it itself."""
    w = NoAgent(base, others, "nc", settings='[machine]\ncommands = "9"\ncommand_memory = "0"\n')
    h = w.h
    h.ok("POST", f"/api/projects/{w.p}/check-command", {"command": "true", "fix_rounds": 0})
    cut = lambda id, more="": step_yaml(id, id.title(), "active", agent="quick", prompt="prompts/told.md", outcomes={"done": "after"},
        on={**WORKS, "enter": [f'run_command: {{ run: {json.dumps(["bash", "-c", GATE])}, timeout: 300{more} }}', "start_agent"]})
    w.flow("cuts", *(step_yaml(f"in-{id}", f"In {id}", "backlog", on={"comment": [f"move_to: {id}"]}, outcomes={"go": id}) for id in ("plain", "safe", "first")),
           cut("plain"), cut("safe", ", run_again_after_restart: true"),
           step_yaml("first", "First", "waiting", on={"enter": ["run_check"]}, outcomes={"ok": "plain", "failed": "rest"}),
           *(step_yaml(id, id.title(), "active", agent="quick", prompt="prompts/told.md", on=WORKS, outcomes={"done": to}) for id, to in (("next", "after"), ("after", "rest"))),
           step_yaml("asks", "Asks", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"done": "next"}), step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}))
    item = lambda title, step: h.new_task(w.p, "Work.", title=title, workflow="cuts", step=f"in-{step}", agent="quick")

    def runs(t, times=1):
        began = lambda: [e for e in h.task(t)["events"] if e["kind"] == "workflow" and e["data"].get("result") == "running"]
        until(lambda: len(began()) == times, f"the command of item {t} to begin {times} times", 60, 0.05)
        at_gate(h, f"t{t}", "commands")

    def killed():
        h.kill(); h.start()

    def asked():
        before = h.ok("GET", "/api/restart")["run"]
        h.restart_now({"now": True})
        def up():
            try:
                return h.ok("GET", "/api/restart")["run"] != before and not h.cut_work()
            except Exception:
                return False
        until(up, "Workroom to have started again", 60, 0.1)

    def says_so(t, what, start="Workroom was restarted while a command"):
        said = w.lines(t)
        check(len(said) == 1 and said[0].startswith(start) and said[0].endswith(f". {LINE}") and said[0].count(ALONG) == 1 and h.task(t)["workflow"]["needs_person"],
              f"{what}: the line that says that it was cut ends with where the words go, once", json.dumps(notes(h.task(t)))[-900:])

    for how, end in (("a restart", asked), ("a kill", killed)):
        def one():
            wrote, writes, checked, safe = (item(f"{x}, {how}", step) for x, step in (("Moved on", "plain"), ("Written to", "plain"), ("After a check", "first"), ("Again", "safe")))
            chose, bare = item(f"An outcome, {how}", "plain"), item(f"Nothing said, {how}", "plain")
            # A message goes to an agent only where one has worked on the item.
            h.move(writes, "next")
            w.once(writes, f"an item that ran before, {how}", [], [])
            h.move(writes, "in-plain")
            for t in (wrote, writes, checked, safe):
                w.write(t)
            w.outcome(chose, ONE, "go"); w.outcome(bare, word="go")
            for t in (wrote, writes, checked, safe, chose, bare):
                runs(t)
            end()
            runs(safe, 2)
            for t, what in ((wrote, "a message"), (checked, "a message, a check and then the command"), (chose, "an outcome's words")):
                says_so(t, f"{what}, {how}")
            check(w.lines(bare) == [] and h.task(bare)["workflow"]["needs_person"] and w.lines(safe) == [], f"{how}: nothing is said to be kept where nothing was said, or the command runs again",
                  json.dumps([w.lines(bare), w.lines(safe)]))
            before = {t: notes(h.task(t)) for t in (wrote, checked, chose, bare)}
            end()
            runs(safe, 3)
            check(all(notes(h.task(t)) == was for t, was in before.items()), f"{how}: a second one adds no line")
            h.move(checked, "asks")
            w.at(checked, "asks")
            check(len(w.lines(checked)) == 1, f"{how}: a step that waits for the person after it does not say it again", json.dumps(w.lines(checked)))
            for t in (wrote, checked, chose):
                h.move(t, "next")
            w.write(writes, f"{TWO}\ntold\noutcome done", file=False)
            open_gate(h, f"t{safe}", "commands")
            for t, what in ((wrote, "then a move"), (checked, "a check before it, then two moves"), (safe, "its command may run again")):
                w.once(t, f"a message with a file, {how}, {what}", [ONE], [], file=True)
            w.once(chose, f"an outcome's words, {how}, then a move", [ONE], [])
            w.once(writes, f"a message with a file, {how}, then another message", [], [], [ONE, TWO], [], file=True)
        piece(f"a command cut by {how}", one)

    def too_often():
        t = item("Cut again and again", "safe")
        w.write(t)
        for n in (1, 2, 3):
            runs(t, n)
            killed()
        says_so(t, "a message, cut three times in a row", "Workroom stopped 3 times")
        h.move(t, "next")
        w.once(t, "a message with a file, its command cut three times in a row", [ONE], [], file=True)
    piece("a command that is cut too often", too_often)
    h.kill(signal.SIGTERM)
