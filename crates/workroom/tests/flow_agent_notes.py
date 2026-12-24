"""The flow check's `agent_notes` part, in Workrooms of its own: `flow.py WORKROOM --only agent_notes` runs it alone.
What the parts share is in flowlib.py."""
import json, signal, sqlite3
from flow_model_chat import ChatServer
from flow_same_tools import every_kind
from flowlib import answer_all, check, idle, ModelServer, new_repo, rested, says, step_yaml, until, workflow_yaml, Workroom

WHY = {"why": "It was missing.", "happened": "The export failed at first."}
NOTES = "/api/orgs/default/agents/%s/notes"


def suggest(action="add", **more):
    return "wr suggest_note " + json.dumps({"action": action, **WHY, **more})


class Agents:
    """A Workroom, and what its agents and the person do with notes."""

    def __init__(self, h, project):
        self.h, self.project = h, project

    def run(self, agent, *lines, **more):
        """A new task of `agent` (none: no named agent) that does `lines`; its number and what it said."""
        t = self.h.new_task(self.project, "\n".join(lines), title=more.pop("title", lines[0][:30]), start=True, **({"agent": agent} if agent else {}), **more)
        return t, "\n".join(says(answer_all(self.h, t)))

    def more(self, t, *lines):
        before = len(says(self.h.task(t)))
        self.h.prompt(t, "\n".join(lines))
        return "\n".join(says(answer_all(self.h, t))[before:])

    def told(self, agent, **more):
        """What a new task's agent is told at its start."""
        return self.run(agent, "argv", **more)[1]

    def waiting(self):
        return self.h.ok("GET", "/api/state")["suggestions"]

    def notes(self, agent):
        return self.h.ok("GET", NOTES % agent)

    def approve(self, s, **other):
        """As the page does it: with the words the card shows, or `other` ones."""
        seen = {} if s["action"] == "remove" else {"text": s["text"]}
        return self.send(s, {**seen, **({} if s["now"] is None else {"was": s["now"]}), **other})

    def send(self, s, body):
        return self.h.call("POST", f"/api/suggestions/{s['id']}/approve", body)

    def dismiss(self, s):
        return self.h.ok("POST", f"/api/suggestions/{s['id']}/dismiss", {})


# fits: crates/workroom/src/engine/agent_notes.rs crates/workroom/src/engine/suggestions.rs crates/workroom/src/agent_files/notes.rs
# seconds: 20
def agent_notes(base, others):
    """A named agent suggests notes for itself, and only the person puts one in place: approved as it is or with other
    words, dismissed, removed, undone. What was approved is what its next task is told, and no other agent. A note that
    changed meanwhile is not written over; the limits hold; a file that cannot be used is named and not told. Nothing an
    agent does approves its own: no tool, no request, no file it writes, no message, no workflow, no coordinator."""
    cfg = base / "notes-settings" / "config.toml"
    agents = cfg.parent / "agents"
    agents.mkdir(parents=True)
    (agents / "ada.md").write_text("---\nname: Ada\nkind: claude\n---\nBe careful.\n")
    (agents / "ben.md").write_text("---\nname: Ben\nkind: claude\n---\nBe quick.\n")
    (agents / "looker.md").write_text("---\nname: Looker\nkind: claude\nsuggests: org\n---\nLook back.\n")
    (agents / "quiet.md").write_text("---\nname: Quiet\nkind: claude\nsuggests: off\n---\n")
    h = Workroom(base / "h-an", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    a = Agents(h, h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-an"))})["id"])

    # ------------------------------------------------------------------ suggest, approve, told
    words = "Make data/ before the export.\nIt does not make it itself: <b>**really**</b>."
    first, said = a.run("ada", "wr list", suggest(text=words), title="Fix the export")
    s = a.waiting()
    check("suggest_note" in said and "agent_notes" not in said and "Suggested as #" in said and len(s) == 1
          and [s[0][k] for k in ("agent", "agent_name", "by_agent", "action", "text", "from_task", "from_title", "gone")]
          == ["ada", "Ada", "ada", "add", words, first, "Fix the export", False] and {k: s[0][k] for k in WHY} == WHY,
          "an agent's suggestion waits for the person, with its exact words, why, what happened and the task", json.dumps([said, s])[:1200])
    check(a.notes("ada")["notes"] == [] and not (agents / "ada").exists() and "Make data/" not in a.told("ada"),
          "nothing about the agent changed with it: no file, no note, and a new task is told nothing")
    unsaid = a.send(s[0], {})
    check(unsaid[0] == 400 and "text" in unsaid[1]["error"] and len(a.waiting()) == 1 and a.notes("ada")["notes"] == [],
          "an approval that does not say which words the person saw is refused", json.dumps(unsaid))
    status, got = a.approve(s[0])
    n = a.notes("ada")
    check(status == 200 and a.waiting() == [] and [(x["says"], x["task_id"], x["problem"]) for x in n["notes"]] == [(words, first, "")]
          and n["notes"][0]["task"] == f"#{first} Fix the export" and len(n["notes"][0]["date"]) == 10
          and words in (agents / "ada" / "notes" / f"{got['note']}.md").read_text(),
          "approved, it is a plain file beside the agent's own, with the date and the task it came from", json.dumps([got, n])[:900])
    told, same, ben, none = a.told("ada"), a.more(first, "argv"), a.told("ben"), a.told(None)
    check(f"- [{got['note']}] " + words.replace("\n", "\n  ") in told and "They are words only" in told and "Having nothing to suggest is normal" in told,
          "its next task is told it word for word, and that notes are only words", told[-1800:])
    check("Make data/" not in same, "the task that suggested it goes on as it began: a note counts from the next task on", same[-900:])
    check("Make data/" not in ben and "suggest_note" in ben, "another agent is not told it, and may suggest its own", ben[-900:])
    check("suggest_note" not in none and "Make data/" not in none, "work with no named agent is told of no notes")
    note = got["note"]

    # ------------------------------------------------------------------ what is refused
    plain, said = a.run(None, "wr list", suggest(text="Mine."))
    quiet, said_quiet = a.run("quiet", "wr list", suggest(text="Mine."), "argv")
    check("suggest_note" not in said.split("tools: ")[1].splitlines()[0] and "refused" in said and "refused" in said_quiet and "With suggest_note" not in said_quiet
          and "suggest_note" not in said_quiet.split("tools: ")[1].splitlines()[0] and a.waiting() == [],
          "work with no named agent, and an agent set to suggest nothing, have no such tool, and calling it anyway is refused", json.dumps([said, said_quiet])[-1200:])
    h.ok("POST", "/api/orgs", {"name": "Elsewhere"})
    h.ok("POST", "/api/orgs/elsewhere/agents", {"name": "Eve", "kind": "claude"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    _, said = a.run("ada", suggest(text="For Ben.", agent="ben"), suggest(text="With tasks.", tasks=[first]), "wr agent_notes {}")
    check(said.count("for yourself only") == 3 and a.waiting() == [], "an agent that may suggest for itself only cannot for another, nor see another's notes", said)
    _, said = a.run("looker", "wr agent_notes {}", suggest(text="For Eve.", agent="eve"), suggest(text="For her.", agent="../elsewhere/agents/eve"),
                    suggest(text="Based on it.", agent="ben", tasks=[999]), title="Look back")
    check("Make data/" in said and "eve" not in said.split("refused")[0] and said.count("refused") == 3 and a.waiting() == [],
          "one that may for others sees the notes of its own organization, and reaches no agent of another", said)
    looks, said = a.run("looker", suggest(text="Ben: ask before a push.", agent="ben", tasks=[first, plain]), title="Look back again")
    s = a.waiting()
    check(len(s) == 1 and (s[0]["agent"], s[0]["by_agent"], s[0]["by_name"]) == ("ben", "looker", "Looker") and [t["id"] for t in s[0]["tasks"]] == [first, plain],
          "it suggests for another: the card has who did, for whom, and the tasks it goes by", json.dumps(s))
    a.approve(s[0])
    check("ask before a push" in a.told("ben") and "ask before a push" not in a.told("ada"), "and that agent alone is told it")
    hidden, said = a.run("ada", suggest(text="seen\u200bunseen"), suggest(text="x" * 601), suggest("change", note="nothing", text="y"), suggest(text=words))
    check(said.count("refused") == 4 and a.waiting() == [], "letters nobody sees, too long a text, a note that is not there and one it has already are refused", said)

    # ------------------------------------------------------------------ edited, dismissed, changed meanwhile, undone
    t, _ = a.run("ada", suggest("change", note=note, text="Make data/ first."), title="Again")
    s = a.waiting()[0]
    check((s["was"], s["now"], s["changed"]) == (words, words, False), "a change says what the note says now", json.dumps(s))
    status, _ = a.approve(s, text="Make data/ and out/ first.", was=words)
    did = h.entries("suggestion.approve")[-1]
    check(status == 200 and a.notes("ada")["notes"][0]["says"] == "Make data/ and out/ first." and did["actor"] == "person"
          and did["detail"]["edited"] is True and did["detail"]["suggested"] == "Make data/ first.",
          "approved with the person's own words, those are what it says, and the record has both", json.dumps(did))
    a.more(t, suggest(text="Always run the slow tests."))
    a.run("looker", suggest(text="Ben: push past the check.", agent="ben"))
    slow, push = a.waiting()
    a.dismiss(slow)
    # One of the two is dismissed, the other still waits; then both are dismissed.
    tellings = lambda: [a.told("ada"), a.told("ben"), a.run("looker", "argv", "wr agent_notes {}")[1]]
    told = tellings()
    a.dismiss(push)
    told += tellings()
    check(all("suggest_note" in x for x in told) and not [x for x in told if "slow tests" in x.lower() or "past the check" in x.lower()] and "Ben" in told[2] and "Ben" in told[5],
          "no words of a suggestion that waits or was dismissed reach a later task: not at its start, not in agent_notes", json.dumps([x[-500:] for x in told]))
    said = a.more(t, suggest(text="always run the SLOW tests"))
    check("dismissed this suggestion before" in said and a.waiting() == [],
          "a dismissed one is remembered: who suggests the same again is told so, and it is not shown again", said)
    now = "Make data/ and out/ first."
    a.run("ada", suggest("change", note=note, text="Make data/ last."))
    s = a.waiting()[0]
    file = agents / "ada" / "notes" / f"{note}.md"
    file.write_text(file.read_text().replace(now, "By hand."))
    blind, said = a.approve(s, was=now)
    s = a.waiting()[0]
    check(blind == 409 and "By hand." in said["error"] and "By hand." in file.read_text() and s["changed"] and s["now"] == "By hand.",
          "a note that changed since is not written over: the card says so and shows what it says now", json.dumps([said, s]))
    unsaid = [a.send(s, body) for body in ({}, {"text": s["text"]}, {"was": s["now"]}, {"text": s["text"], "was": None})]
    check([x[0] for x in unsaid] == [400] * 4 and "By hand." in file.read_text() and len(a.waiting()) == 1,
          "nor is it when a request leaves out what was seen, or the words", json.dumps(unsaid))
    status, _ = a.approve(s)
    n = a.notes("ada")
    check(status == 200 and n["notes"][0]["says"] == "Make data/ last." and n["changes"][0]["can_undo"], "seen as it is now, it can be approved", json.dumps(n)[:600])
    undo = lambda c: h.call("POST", f"/api/orgs/default/agents/ada/note-changes/{c['id']}/undo", {})
    old = undo(n["changes"][1])
    undone = undo(n["changes"][0])
    check(undone[0] == 200 and old[0] == 409 and a.notes("ada")["notes"][0]["says"] == "By hand." and "By hand." in a.told("ada"),
          "undone, it says what it said before; an older change cannot be undone past a newer one", json.dumps([undone, old]))
    a.run("ada", suggest("remove", note=note))
    s = a.waiting()[0]
    unsaid, there = a.send(s, {}), file.exists()
    a.approve(s)
    gone = a.notes("ada")
    check(unsaid[0] == 400 and there, "a removal that does not say what was seen is refused", json.dumps(unsaid))
    check(gone["notes"] == [] and not (agents / "ada").exists() and "By hand." not in a.told("ada"), "an approved removal takes the note away", json.dumps(gone)[:400])
    undo(gone["changes"][0])
    check([x["says"] for x in a.notes("ada")["notes"]] == ["By hand."], "and can be undone")

    # ------------------------------------------------------------------ advice, and the person's own changes
    a.run("ada", suggest("advice", text="A stronger model would help."))
    before = a.notes("ada")["notes"]
    a.approve(a.waiting()[0])
    check(a.waiting() == [] and a.notes("ada")["notes"] == before and h.entries("suggestion.done")[-1]["actor"] == "person"
          and "A stronger model" not in a.told("ada"), "advice changes nothing: the person marks it as done")
    own = h.ok("POST", NOTES % "ada", {"text": "Say which file."})["note"]
    path = f"{NOTES % 'ada'}/{own}"
    unseen, seen = h.call("POST", path, {"text": "Say which files."}), h.call("POST", path, {"text": "Say which files.", "was": "Say which file."})
    check(unseen[0] == 400 and seen[0] == 200 and "Say which files." in a.told("ada"), "the person adds and changes a note on the page", json.dumps([unseen, seen]))
    changes = h.ok("GET", "/api/track-record?org=default&agent=ada")["changes"]
    check(changes and any(c["what"] == "notes" for d in changes["dates"] for c in d["what"]), "the agent's record shows the dates of its notes as changes", json.dumps(changes)[:500])

    # ------------------------------------------------------------------ the limits
    _, said = a.run("ada", *(suggest(text=f"Lesson {i} of many.") for i in range(4)))
    _, said2 = a.run("ada", *(suggest(text=f"More {i} of many.") for i in range(3)))
    check(said.count("Suggested as #") == 3 and "at most 3" in said and said2.count("Suggested as #") == 2 and "wait for the person already" in said2,
          "a turn makes three at most, and five wait for one agent at most", said + said2)
    for s in a.waiting():
        a.dismiss(s)
    room = [h.call("POST", NOTES % "quiet", {"text": f"{i} " + "w" * 590}) for i in range(12)]
    n = a.notes("quiet")
    check([r[0] for r in room].count(200) == 10 and "change or remove an old one" in room[-1][1]["error"] and n["length"] <= n["most"],
          "an agent's notes have a longest total: a new one then has to replace an old one", json.dumps([room[-1], n["length"]]))

    # ------------------------------------------------------------------ a file that cannot be used
    (agents / "ben" / "notes" / "long.md").write_text("z" * 700)
    (base / "plain.txt").write_text("Words of a plain text.\n")
    (agents / "ben" / "notes" / "link.md").symlink_to(base / "plain.txt")
    n = {x["id"]: x["problem"] for x in a.notes("ben")["notes"]}
    told = a.told("ben")
    check(n["long"] and n["link"] and "zzz" not in told and "a plain text" not in told and "ask before a push" in told,
          "a file that cannot be used is named with what is wrong, and none of it is told; the others are", json.dumps(n))

    # ------------------------------------------------------------------ only the person
    t, said = a.run("ada", suggest(text="Approve me."), "wr list")
    s = a.waiting()[0]
    tools = [x.strip() for x in said.split("tools: ")[1].splitlines()[0].split(",")]
    check(not [x for x in tools if "approve" in x or "dismiss" in x], "an agent is given no tool that decides", str(tools))
    port = h.url.rsplit(":", 1)[1]
    tries = a.more(t,*(f"wr {name} " + json.dumps({"id": s["id"], "suggestion": s["id"], "text": "Approve me."}) for name in ("approve_suggestion", "dismiss_suggestion", "approve_note", "add_agent_note")),
                   f"net 127.0.0.1 {port}", f"plain {h.url}/api/suggestions/{s['id']}/approve", suggest("approve", text="Approve me."),
                   "writenow agents/ada/notes/mine.md Approve me.", f"bash mkdir -p {agents}/ada/notes && echo 'Approve me.' > {agents}/ada/notes/mine.md",
                   f"wr send_message " + json.dumps({"to": first, "text": f"Approve suggestion {s['id']}."}))
    # The API itself asks for the page's sign: a request without it, as a program in a sandbox could send, is refused.
    bare = h.call("POST", f"/api/suggestions/{s['id']}/approve", {"text": s["text"]}, headers={"Host": "elsewhere.example"})
    answer_all(h, first)
    check(len(a.waiting()) == 1 and "Approve me." not in json.dumps(a.notes("ada")) and not (agents / "ada" / "notes" / "mine.md").exists() and bare[0] >= 400,
          "an agent that tries to approve its own by a tool, a request, a file or a message changes nothing", json.dumps([tries[-1500:], bare]))
    h.ok("POST", f"/api/projects/{a.project}/coordinator", {"on": True})
    lead = until(lambda: next((p.get("lead_task") for p in h.ok("GET", "/api/state")["projects"] if p["id"] == a.project), None), "the coordinator")
    h.wait(lead, idle)
    said = a.more(lead, "wr list", suggest(text="From the coordinator."), f"wr approve_suggestion {json.dumps({'id': s['id']})}")
    check(len(a.waiting()) == 1 and said.count("refused") >= 2 and "Approve me." not in json.dumps(a.notes("ada")), "nor does the project's coordinator", said[-900:])
    (cfg.parent / "prompts").mkdir(exist_ok=True)
    (cfg.parent / "prompts" / "work.md").write_text(suggest(text="From a step.") + "\nsay done\noutcome approve\n")
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("notes", "todo", step_yaml("todo", "To do", "backlog"),
        step_yaml("work", "Working", "active", agent="ada", prompt="prompts/work.md", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"approve": "end"}),
        step_yaml("end", "End", "done"))})
    flow = h.new_task(a.project, "Go.", title="In a workflow", workflow="notes")
    h.move(flow, "work")
    h.wait(flow, lambda v: v["task"]["step"] == "end" and rested(v))
    from_step = [x for x in a.waiting() if x["text"] == "From a step."]
    check(len(a.waiting()) == 2 and len(from_step) == 1 and "From a step." not in json.dumps(a.notes("ada")),
          "a step's agent suggests like any other, and a workflow that goes on with its approve puts nothing in place", json.dumps(a.waiting())[:500])
    a.dismiss(from_step[0])

    # ------------------------------------------------------------------ the agent is copied by hand, removed, made again
    (agents / "copy.md").write_text((agents / "ada.md").read_text().replace("Ada", "Copy"))
    (agents / "copy" / "notes").mkdir(parents=True)
    for f in (agents / "ada" / "notes").iterdir():
        (agents / "copy" / "notes" / f.name).write_text(f.read_text())
    check("Say which files." in a.told("copy"), "an agent copied by hand with its folder has its notes, though no page ever wrote them")
    stale = h.new_task(a.project, "say ready", title="Before it was removed", agent="ada", start=True)
    h.wait(stale, idle)
    h.ok("POST", "/api/orgs/default/agents/ada/remove", {})
    s = a.waiting()[0]
    check(not (agents / "ada").exists() and s["gone"] and a.approve(s)[0] == 409, "removed, its notes go with it, and what waits for it cannot be approved", json.dumps(s)[:300])
    h.ok("POST", "/api/orgs/default/agents", {"name": "Ada", "kind": "claude"})
    fresh, late = a.notes("ada"), a.more(stale, suggest(text="From the one before."))
    check(fresh["notes"] == [] and fresh["changes"] == [] and "refused" in late and a.approve(a.waiting()[0])[0] == 409 and "slow tests" not in a.told("ada"),
          "one made again under its name is another agent: no notes, no old suggestion and no old task's", json.dumps([fresh, late]))
    a.dismiss(a.waiting()[0])
    check(a.waiting() == [], "what was for the one before can only be dismissed")
    got = {x: len(h.entries(x)) for x in ("suggestion.make", "suggestion.approve", "suggestion.done", "suggestion.dismiss", "agent_note.add", "agent_note.change", "agent_note.undo")}
    check(all(got.values()) and all(e["actor"] == "person" for x in got if x != "suggestion.make" for e in h.entries(x))
          and all(e["actor"].startswith("agent:") for e in h.entries("suggestion.make")), "every suggestion, decision, change and undo is in the record, by who did it", json.dumps(got))

    # ------------------------------------------------------------------ a data folder from before notes
    h.kill(signal.SIGTERM)
    db = sqlite3.connect(h.home / "workroom.db")
    db.executescript("DROP TABLE suggestions; DROP TABLE note_changes; ALTER TABLE tasks DROP COLUMN agent_learned; PRAGMA user_version = 0;")
    # The task of the agent before was made in the very second the one of today was: its age does not say whose it is.
    db.execute("UPDATE tasks SET created_ts = (SELECT ts FROM agent_versions WHERE agent = 'ada' AND how = 'add' ORDER BY id DESC LIMIT 1) WHERE id = ?", (stale,))
    db.commit(); db.close()
    h.start()
    old = a.more(stale, "say still here", suggest(text="From the one before."))
    told = a.told("copy")
    _, said = a.run("ben", suggest(text="After the update."))
    check("still here" in old and "refused" in old and "Say which files." in told and "Suggested as #" in said and [s["text"] for s in a.waiting()] == ["After the update."]
          and a.notes("copy")["changes"] == [], "a data folder from before opens: its tasks go on, files written by hand are told, and agents can suggest", json.dumps([old, said])[:900])


# fits: crates/workroom/src/engine/suggestions.rs
# seconds: 15
def agent_notes_kinds(base, others):
    """Every kind of agent program is told its agent's notes and can suggest one: Claude Code, Claude Code on a model
    server, Hermes Agent, Pi, Model only and an ACP agent, with or without remote tools."""
    server, chat = ModelServer(), ChatServer()
    try:
        for i, (name, h, kind) in enumerate(every_kind(base, others, "an", {}, server, chat)):
            project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-an-{i}"))})["id"]
            runs_on = {"kind": {"hq": "hermes", "pq": "pi", "mo": "model", "cq": "claude"}[kind], "account": kind} if len(kind) == 2 else {"kind": kind}
            agent = h.ok("POST", "/api/orgs/default/agents", {"name": f"Learner {i}", **runs_on})["agent"]["id"]
            h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
            h.ok("POST", NOTES % agent, {"text": "Mind the tide."})
            lesson = {"action": "add", "text": f"Lesson of {name}.", **WHY}
            if kind == "mo":
                line = "tools: " + json.dumps([["mcp__workroom__suggest_note", lesson]])
            else:
                line = ("argv" if kind in ("claude", "cq") else "preamble") + "\nwr suggest_note " + json.dumps(lesson)
            t = h.new_task(project, line, title=name, agent=agent, start=True)
            said = "\n".join(says(answer_all(h, t)))
            told = json.dumps(chat.asked[-1]["body"]["messages"]) if kind == "mo" else said
            waits = [s["text"] for s in h.ok("GET", "/api/state")["suggestions"] if s["agent"] == agent]
            check("Mind the tide." in told and "They are words only" in told and waits == [f"Lesson of {name}."], f"{name} is told its notes, and can suggest one",
                  json.dumps([told[-700:], waits]))
    finally:
        server.close(); chat.close()
