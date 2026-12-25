"""The flow check's `trials` part, in a Workroom of its own: `flow.py WORKROOM --only trials` runs it alone. What is
refused is in flow_trials_refused.py. What the parts share is in flowlib.py."""
import json, threading
import flow_agent_skills as skills
from flow_agent_notes import Agents, suggest
from flowlib import answer_all, check, git, idle, new_repo, says, until, Workroom

WORDS = "Measure the stock twice."


class Trials(Agents):
    """And what the person tries before they decide."""

    def offer(self, s):
        return self.h.ok("GET", f"/api/suggestions/{s['id']}/trial")

    def body(self, s, task, **other):
        """As the card sends it: the words it shows, or `other` ones."""
        seen = {} if s["action"] == "remove" else {"text": s["text"]}
        return {"task": task, **seen, **({} if s["now"] is None else {"was": s["now"]}), **other}

    def ask(self, s, task, headers=None, **other):
        return self.h.call("POST", f"/api/suggestions/{s['id']}/trial", self.body(s, task, **other), headers)

    def start(self, s, task, **other):
        """The trial and its two tasks: first the agent as it is, then with the suggestion."""
        status, made = self.ask(s, task, **other)
        assert status == 200, made
        return made, [x["task"] for x in made["attempts"]]

    def ended(self, tasks):
        return ["\n".join(says(answer_all(self.h, t))) for t in tasks]

    def said_last(self, t):
        """What a task's last turn has said, once its agent has said what it was told (`argv`); empty before."""
        events = self.h.task(t)["events"]
        last = max(i for i, e in enumerate(events) if e["kind"] == "prompt")
        said = "\n".join(says({"events": events[last:]}))
        return said if "Be careful." in said else ""

    def state(self, t):
        return self.h.task(t)["task"]["state"]

    def discarded(self, tasks):
        until(lambda: [self.state(t) for t in tasks] == ["discarded"] * 2, "both attempts to be discarded")

    def page(self, made):
        return self.h.ok("GET", f"/api/projects/{self.project}/tries/{made['id']}")


def agents_in(base, name, **more):
    """Ada, Ben and Looker in a Workroom of their own with one project."""
    cfg = base / f"{name}-settings" / "config.toml"
    agents = cfg.parent / "agents"
    agents.mkdir(parents=True)
    for who, extra in (("Ada", ""), ("Ben", ""), ("Looker", "suggests: org\n")):
        (agents / f"{who.lower()}.md").write_text(f"---\nname: {who}\nkind: claude\n{extra}---\nBe careful.\n")
    h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(cfg), **more}).start()
    repo = new_repo(base / f"repo-{name}")
    return Trials(h, h.ok("POST", "/api/projects", {"path": str(repo)})["id"]), agents, repo


# fits: crates/workroom/src/engine/trials.rs crates/workroom/src/engine/trials_view.rs crates/workroom/src/engine/suggestions.rs crates/workroom/src/engine/attempts.rs
# seconds: 30
def trials(base, others):
    """A suggested note, a change, a removal and a skill, each tried before the person decides: the same task twice by the
    same agent from the same version, and only one attempt is told the words. Nothing about the agent changes with it."""
    between = base / "tl-between"
    a, agents, repo = agents_in(base, "tl", WORKROOM_TEST_BETWEEN_ATTEMPTS=str(between))
    h = a.h; others.append(h)
    began = git(repo, "rev-parse", "HEAD").strip()
    first, _ = a.run("ada", "argv", "bash echo counted > stock.txt", title="Count the stock")
    a.more(first, suggest(text=WORDS))
    (repo / "later.txt").write_text("later\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "later")
    s = a.waiting()[0]
    offer = a.offer(s)
    check(offer["from"] == first and offer["why"] == "" and offer["tasks"][0] == {"id": first, "title": "Count the stock", "stepless": False, "ran": None},
          "the card offers the task the suggestion came from first", json.dumps(offer))
    made, t = a.start(s, first)
    asked = [h.wait(x, lambda v: v["permissions"])["permissions"][0]["tool"] for x in t]
    row = [x for x in h.ok("GET", "/api/state")["tasks"] if x.get("try")]
    check(asked == ["Bash"] * 2 and len(row) == 1 and row[0]["title"] == "Trial of a note for Ada" and row[0]["try"]["words"] == "Without the note: asks you · With the note: asks you",
          "each attempt asks for what the first run was allowed, and the two are one row, named for what they are", json.dumps([asked, row])[:900])
    without, with_it = a.ended(t)
    check(WORDS not in without and WORDS in with_it and "Be careful." in without and "Be careful." in with_it,
          "only the second attempt is told the suggested words", json.dumps([without[-600:], with_it[-600:]]))
    bases = {h.task(x)["task"]["base_sha"] for x in t}
    check(bases == {began} and [h.task(x)["task"]["title"] for x in t] == ["Count the stock"] * 2,
          "both start from the version the task started from, though the project has moved on", str(bases))
    # Nothing of the agent's changed, and nobody else is told.
    _, looked = a.run("looker", 'wr agent_notes {"agent": "ada"}', "wr read_session " + json.dumps({"item": t[1]}))
    check(not (agents / "ada").exists() and a.notes("ada")["notes"] == [] and WORDS not in a.told("ada") + a.told("ben") + looked,
          "nothing about the agent changed, and no other task is told the words or can read them there", looked[-900:])
    trial, view = a.waiting()[0]["trial"], a.page(made)
    check(trial["open"] and not trial["runs"] and trial["words"] == "Without the note: done · With the note: done" and trial["text"] == WORDS and trial["task"] == {"id": first, "title": "Count the stock"},
          "the card says how the two stand, which task and which words", json.dumps(trial))
    check([x["name"] for x in view["attempts"]] == ["Without the note", "With the note"] and view["trial"]["text"] == WORDS and view["trial"]["waits"] and not view["try"]["choose"]
          and all(x["changes"]["count"] == 1 and x["used"]["tokens"] is not None for x in view["attempts"]), "and the page has the facts of both", json.dumps(view)[:1200])
    needs = [n for n in h.ok("GET", "/api/notices")["notices"] if "choose" in n["title"]]
    check(needs == [], "the bell does not say that the person can choose", json.dumps(needs))
    started = h.entries("suggestion.try")
    check(len(started) == 1 and started[0]["actor"] == "person" and [started[0]["detail"][k] for k in ("suggestion", "task", "tasks", "text")] == [s["id"], first, t, WORDS]
          and h.entries("try.make") == [], "the record says who started which trial, on which task", json.dumps(started)[:700])

    # The person's own words, in a second trial that takes the first one's place. A restart in the middle.
    slow, _ = a.run("ada", "say on it", title="Slow count")
    held = h.new_task(a.project, "argv\nwaitfor go", title="Held", start=True, agent="ada")
    h.go(held); h.wait(held, idle)
    again, t2 = a.start(s, held, text="My own words.")
    a.discarded(t)
    for x in t2:
        h.wait(x, lambda v: v["turns"] and v["turns"][-1]["state"] == "running")
    status, said = a.ask(s, slow)
    check(status == 409 and "still runs" in said["error"], "a suggestion has one trial at a time", str(said))
    h.kill(); h.start()
    for x in t2:
        # Until it has said how it was started, which is what is read below.
        h.wait(x, lambda v: len(v["turns"]) == 2 and v["turns"][-1]["state"] == "running" and "--setting-sources" in "\n".join(says(v)))
    trial = a.waiting()[0]["trial"]
    check(trial["runs"] and trial["try"] == again["id"] and trial["text"] == "My own words.", "after a restart both go on, and the card says the second trial", json.dumps(trial))
    # What each is told now, after the restart: a turn runs a moment before its agent has said it.
    words = [until(lambda: a.said_last(x), "the agent to say what it was told") for x in t2]
    check("My own words." not in words[0] and "My own words." in words[1] and WORDS not in words[1], "what is tried is the person's own words", json.dumps(words)[-900:])

    # Approved while it still runs.
    status, _ = a.approve(s)
    a.discarded(t2)
    over = until(lambda: [e for e in h.entries("suggestion.try_end") if e["detail"]["try"] == again["id"]], "the end of the trial in the record")
    view = a.page(again)
    check(status == 200 and a.waiting() == [] and WORDS in a.told("ada") and "My own words." not in a.told("ada") and len(over) == 1 and over[0]["actor"] == "person"
          and view["state"] == "none" and view["trial"]["text"] == "My own words." and not view["trial"]["waits"],
          "approved meanwhile, the trial is stopped and discarded, and what it tried stays readable", json.dumps([over, view["trial"]])[:900])

    # A change, and a removal. The agent has the note now.
    note = a.notes("ada")["notes"][0]["id"]
    a.more(first, suggest("change", note=note, text="Measure it three times."))
    s = a.waiting()[0]
    made, t = a.start(s, first)
    without, with_it = a.ended(t)
    check(WORDS in without and "three times" not in without and "three times" in with_it and WORDS not in with_it and [x["name"] for x in a.page(made)["attempts"]] == ["Without the change", "With the change"],
          "a change is tried against the note as it is", json.dumps([without[-500:], with_it[-500:]]))
    a.dismiss(s); a.discarded(t)
    a.more(first, suggest("remove", note=note))
    s = a.waiting()[0]
    made, t = a.start(s, first)
    has, gone = a.ended(t)
    check(WORDS in has and WORDS not in gone and [x["name"] for x in a.page(made)["attempts"]] == ["With the note", "Without it"] and WORDS in a.told("ada"),
          "a removal is tried without the note, and the agent still has it", json.dumps([has[-500:], gone[-500:]]))
    a.dismiss(s); a.discarded(t)

    # A skill, opened by the attempt that has it; then its removal.
    reads, _ = a.run("ada", "argv", skills.read(), title="Clean the list")
    a.more(reads, skills.suggest())
    s = a.waiting()[0]
    _, t = a.start(s, reads)
    without, with_it = a.ended(t)
    check(skills.FOR not in without and skills.STEPS not in without and skills.FOR in with_it and skills.STEPS in with_it and not (agents / "ada" / "skills").exists(),
          "a suggested skill is opened by the attempt that has it, and by no other", json.dumps([without[-600:], with_it[-900:]]))
    a.approve(s); a.discarded(t)
    a.more(reads, skills.suggest("remove"))
    s = a.waiting()[0]
    _, t = a.start(s, reads)
    has, gone = a.ended(t)
    check(skills.STEPS in has and skills.STEPS not in gone and skills.FOR not in gone, "and its removal is tried without it", json.dumps([has[-500:], gone[-500:]]))

    # The agent's file is saved after the first attempt was made and before the second.
    between.write_text("")
    made = []
    asks = threading.Thread(target=lambda: made.append(a.start(s, first)))
    asks.start()
    until(lambda: between.read_text() == "waits", "the first attempt to be made")
    ada = agents / "ada.md"
    ada.write_text(ada.read_text().replace("kind: claude\n", "kind: claude\nmodel: other-model\n").replace("Be careful.", "Be quick."))
    between.unlink()
    asks.join()
    said = a.ended(made[0][1])
    models = [h.task(x)["task"]["model"] for x in made[0][1]]
    check(all("Be careful." in x and "Be quick." not in x for x in said) and models == ["", ""],
          "both are the agent as it was at one moment, also where its file is saved while they are made", json.dumps([models, *(x[-500:] for x in said)]))
