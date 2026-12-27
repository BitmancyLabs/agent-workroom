"""The flow check's parts about what a person said for an agent that cannot start, each in a Workroom of its own: `flow.py
WORKROOM --only said_refused` runs the first alone. They share the class here, what flow_said_not_lost.py has, and what is
in flowlib.py."""
import json, pathlib, signal
from flow_agent_pause import notes, WORKS
from flow_said_not_lost import ALONG, FILE, ONE, piece, Told, TWO
from flowlib import check, rested, step_yaml

STOPS = "The workflow stopped in the step"


class Refused(Told):
    """One with a step `gone` (Careful reviewer's) whose start is refused while `cause` holds. A message to an item in `in`
    moves it there, as an outcome does; it goes on to `next` and `after` (Quick's) and rests in `rest`."""
    def __init__(self, base, others, name):
        super().__init__(base, others, name)
        self.says_at("gone", "told\noutcome done")
        works = lambda id, agent, prompt, to, on=WORKS: step_yaml(id, id.title(), "active", agent=agent, prompt=f"prompts/{prompt}.md", on=on, outcomes={"done": to})
        self.flow("refused", step_yaml("in", "In", "backlog", on={"comment": ["move_to: gone"]}, outcomes={"changes": "gone"}),
                  works("gone", "careful", "gone", "next"), works("next", "quick", "told", "after"), works("after", "quick", "told", "rest"),
                  # A message to this one starts its agent.
                  works("talk", "careful", "gone", "next", on={**WORKS, "comment": ["start_agent"]}),
                  step_yaml("rest", "Rests", "waiting", outcomes={"done": "end"}))
        agent, prompt = self.root / "agents" / "careful.md", self.root / "prompts" / "gone.md"
        paused = lambda on: self.h.ok("POST", f"/api/projects/{self.p}/pause", {"paused": on})
        whole = (agent.read_text(), prompt.read_text())
        self.causes = {"the step's prompt file is missing": (prompt.unlink, lambda: prompt.write_text(whole[1])),
                       "the agent's file is missing": (agent.unlink, lambda: agent.write_text(whole[0])),
                       "the agent's file is broken": (lambda: agent.write_text("no head at all\n"), lambda: agent.write_text(whole[0])),
                       "the project is paused": (lambda: paused(True), lambda: paused(False))}

    def item(self, title, step="in", **more):
        t = self.h.new_task(self.p, "Work.", title=title, workflow="refused", **more)
        self.h.move(t, step)
        return t

    def ran(self, title):
        """An item that two agents worked on before, back in `in`."""
        t = self.item(title, "next")
        self.once(t, f"an item that ran before: {title}", [], [])
        self.h.move(t, "in")
        return t

    def write(self, t, text, file=False):
        self.h.prompt(t, text, **({"attachments": [{"name": "list.txt", "text": FILE}]} if file else {}))

    def refused(self, t, times=1):
        """The words the conversation has for why the item stopped, once its start was refused."""
        v = self.h.wait(t, lambda v: rested(v) and len([n for n in notes(v) if n.startswith(STOPS)]) == times)
        return [n for n in notes(v) if n.startswith(STOPS)][-1]

    def says_kept(self, t, what, times=1):
        said = self.refused(t, times)
        why = self.h.acted(t, "start_agent")[-1]["detail"]["why"]
        check(said.endswith(f" {ALONG}.") and said.count(ALONG) == 1 and ALONG not in why,
              f"{what}: the line that says why it stopped ends with where the words go", json.dumps([said, why]))


# fits: crates/workroom/src/engine/actions/agents.rs crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/actions/mod.rs
# seconds: 13
def said_refused(base, others):
    """A message with a file for a step whose agent cannot start, for each reason: the next agent is told it once, with its
    file, where the step is run again and where the item is moved on; the one after it is not."""
    w = Refused(base, others, "rf")
    h = w.h
    for why, (cause, mend) in w.causes.items():
        def one():
            again, moved, bare = (w.item(f"{x}: {why}") for x in ("Again", "Moved", "Bare"))
            cause()
            try:
                for t in (again, moved):
                    w.write(t, ONE, file=True)
                    w.says_kept(t, why)
                h.move(bare, "gone")
                said = w.refused(bare)
                check(ALONG not in said, f"{why}: with nothing said, nothing is said to be kept", said)
            finally:
                mend()
            w.rerun(again, step="gone")
            h.move(moved, "next")
            w.once(again, f"{why}, then the step run again", [ONE], [], [], file=True)
            w.once(moved, f"{why}, then a move to another step", [ONE], [], file=True)
        piece(why, one)
    h.kill(signal.SIGTERM)


# fits: crates/workroom/src/engine/actions/agents.rs crates/workroom/src/engine/actions/command_wait.rs crates/workroom/src/engine/actions/outcomes.rs crates/workroom/src/engine/actions/mod.rs crates/workroom/src/engine/words_kept.rs
# seconds: 30
def said_refused_more(base, others):
    """The same for an outcome's words, for a note, for a second message, and for a budget that is used up; an item that ended
    drops them, and a turn that began has told them."""
    w = Refused(base, others, "rm")
    h = w.h
    cause, mend = w.causes["the agent's file is missing"]
    t = {k: w.item(k) for k in ("An outcome", "An outcome, moved", "Two notes")}
    ran = {k: w.ran(k) for k in ("Written after", "Discarded", "In its last step")}
    talk = w.item("Refused twice")
    cause()
    for k in ("An outcome", "An outcome, moved"):
        w.outcome(t[k], ONE, "changes")
        w.says_kept(t[k], k)
    h.move(t["Two notes"], "gone", message=ONE)
    w.says_kept(t["Two notes"], "a note")
    for x in ran.values():
        w.write(x, ONE, file=True)
        w.says_kept(x, "a message to an item that ran before")
    h.move(talk, "talk")
    check(ALONG not in w.refused(talk), "a start with nothing to tell says nothing of it", w.refused(talk))
    w.write(talk, ONE, file=True)
    w.says_kept(talk, "a message where a message starts the agent", 2)
    w.write(talk, TWO)
    w.says_kept(talk, "a second message, refused as well", 3)
    h.ok("POST", f"/api/tasks/{ran['Discarded']}/discard")
    h.move(ran["In its last step"], "end")
    mend()

    w.rerun(t["An outcome"], step="gone")
    h.move(t["An outcome, moved"], "next")
    w.rerun(t["Two notes"], TWO, "gone")
    w.rerun(talk, step="talk")
    w.write(ran["Written after"], f"{TWO}\ntold\noutcome done")
    w.once(t["An outcome"], "an outcome's words, then the step run again", [ONE], [], [])
    w.once(t["An outcome, moved"], "an outcome's words, then a move to another step", [ONE], [])
    w.once(t["Two notes"], "a note, a refused start, then a second note", [ONE, TWO], [], [])
    w.once(talk, "two messages, both refused, then the step run again", [ONE, TWO], [], [], file=True)
    w.once(ran["Written after"], "a refused message, then another once the agent can start", [], [], [ONE, TWO], [], [], file=True, earlier=3)
    for k in ("Discarded", "In its last step"):
        w.write(ran[k], "told")
        h.wait(ran[k], lambda v: len(v["turns"]) >= 3 and rested(v))
        check(ONE not in json.dumps(w.told(ran[k])), f"taken up again, its agent is not told what was kept: {k}", json.dumps(w.told(ran[k]))[:600])

    def budget():
        x = w.ran("Its budget is used up")
        h.ok("POST", "/api/budgets", {"id": "none", "scope": "item", "measure": "turns", "limit": 2, "period": "total"})
        w.write(x, ONE, file=True)
        w.says_kept(x, "a budget that is used up")
        lines = [n for n in notes(h.task(x)) if "is used up" in n]
        check(len(lines) == 2 and all("; then run this step again." in n and "send your message" not in n for n in lines),
              "the budget's line and the one that says why it stopped say to run the step again, and ask for no words", json.dumps(lines))
        # A message in this step has a turn of its own, whose refusal gives it back: it is asked for as before.
        status, said = h.call("POST", f"/api/tasks/{x}/prompt", {"text": TWO})
        check(status == 409 and said["error"].endswith("; then send your message or choose the outcome again."),
              "a message whose own turn is refused is asked for again", json.dumps(said))
        allowed = h.ok("POST", "/api/budgets/none/allow", {"turns": 9, "item": x})["said"]
        check(allowed.endswith(". Run this step again to go on."), "more turns allowed: run the step again", allowed)
        w.rerun(x, step="gone")
        w.once(x, "a budget that is used up, then the step run again", [], [], [ONE], [], [], file=True, earlier=3)
        h.ok("POST", "/api/budgets/none", {"limit": 99})
    piece("a budget that is used up", budget)

    def signed_out():
        """That is said by the turn, which has begun and was told the words. (Workroom starts that very turn once more itself,
        should the sign-in have been renewed meanwhile.)"""
        w.says_at("gone", "told\nauthfail always")
        x = w.item("Signed out")
        w.write(x, ONE, file=True)
        v = h.wait(x, lambda v: rested(v) and len(v["turns"]) == 2 and v["turns"][-1]["state"] == "failed")
        said = json.dumps(notes(v))
        check(ONE in v["turns"][0]["prompt"] and ALONG not in said, "a login that is signed out fails the turn, which has told the words", said[:900])
        w.says_at("gone", "told\noutcome done")
        w.rerun(x, step="gone")
        h.wait(x, lambda v: rested(v) and v["task"]["step"] == "rest")
        after = w.told(x)[2:]
        check(len(after) == 3 and not any(ONE in a or FILE in a for a in after), "and the turns after it are not told them again", json.dumps(after)[:900])
    piece("a login that is signed out", signed_out)

    def too_big():
        x, untold = w.ran("Too big a copy"), w.ran("Too big, with nothing said")
        h.kill(signal.SIGTERM)
        h.env.update(WORKROOM_TEST_COPY_BYTES=str(4 << 20), WORKROOM_TEST_FREE_BYTES=str(1 << 50))
        h.start()
        for t in (x, untold):
            film = pathlib.Path(h.task(t)["task"]["worktree"]) / "film"
            film.mkdir(); (film / "cut.mov").write_bytes(bytes(6 << 20))
        ways = lambda t: [e["data"]["ways"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("ways")][-1]
        remove = "Remove what this task does not need with the buttons below, then "
        fits = "It is small enough for the agent now: "
        clear = lambda t: h.ok("POST", f"/api/tasks/{t}/clear", {"path": "film"}) and w.line_says(t, "You removed")
        w.write(x, ONE, file=True)
        w.says_kept(x, "a copy that is too big")
        h.move(untold, "gone")
        w.refused(untold)
        check(ways(x) == [f"{remove}run this step again."] and ways(untold) == [f"{remove}send your message again."],
              "what to do about it asks for the words again only where they are not kept", json.dumps([ways(x), ways(untold)]))
        said = clear(x), clear(untold)
        check(said[0].endswith(f"{fits}run this step again.") and said[1].endswith(f"{fits}send your message again, or press again what you pressed."),
              "so does the line once it is small enough", json.dumps(said))
        w.rerun(x, step="gone")
        w.once(x, "a copy that was too big, then the step run again", [], [], [ONE], [], [], file=True, earlier=3)
    piece("a copy that is too big", too_big)
    h.kill(signal.SIGTERM)
