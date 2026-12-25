"""The flow check's `agent_skills` part, in Workrooms of its own: `flow.py WORKROOM --only agent_skills` runs it alone.
What the parts share is in flowlib.py."""
import json
from pathlib import Path
import flow_agent_notes as notes
from flow_agent_notes_cut import Held
from flowlib import answer_all, check, new_repo, says, Workroom

SKILLS = "/api/orgs/default/agents/%s/skills"
FOR = "Cleans the stock list before it is counted. Use it when a stock list comes in."
STEPS = "1. Take out the rows with no article number.\n2. Sort by shelf: <b>**never**</b> by name."


def suggest(action="add", name="stock-list", **more):
    if action != "remove":
        more = {"description": FOR, "text": STEPS, **more}
    return "wr suggest_skill " + json.dumps({"action": action, "name": name, **notes.WHY, **more})


def read(name="stock-list", **more):
    return "wr read_skill " + json.dumps({"name": name, **more})


def tools_in(said):
    return [x.strip() for x in said.split("tools: ")[1].splitlines()[0].split(",")]


# fits: crates/workroom/src/engine/agent_notes.rs crates/workroom/src/engine/suggestions.rs crates/workroom/src/agent_files/learned.rs crates/workroom/src/agent_files/skills.rs
# seconds: 20
def agent_skills(base, others):
    """A named agent suggests a skill, and only the person puts it in place. Its next task is told what the skill is for
    and reads the rest when it asks; a task that runs is told when one is gone. A change keeps what else is in the file, a
    header that allows tools allows none, and the limits hold, together with those of notes."""
    cfg = base / "skills-settings" / "config.toml"
    agents = cfg.parent / "agents"
    agents.mkdir(parents=True)
    for name, more in (("Ada", ""), ("Ben", ""), ("Looker", "suggests: org\n"), ("Quiet", "suggests: off\n")):
        (agents / f"{name.lower()}.md").write_text(f"---\nname: {name}\nkind: claude\n{more}---\nBe careful.\n")
    h = Workroom(base / "h-sk", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    a = notes.Agents(h, h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-sk"))})["id"])
    skills = lambda agent="ada": h.ok("GET", SKILLS % agent)
    whole = f"{FOR}\n\n{STEPS}"

    # ------------------------------------------------------------------ suggest, approve, told, read
    # Two spaces and a no-break one in what it is for: shown and kept with one.
    first, said = a.run("ada", "wr list", suggest(description=FOR.replace(". ", ".  ").replace("when a", "when\u00a0a")), title="Count the stock")
    s = a.waiting()
    check("suggest_skill" in tools_in(said) and "read_skill" not in tools_in(said) and len(s) == 1 and not s[0]["changed"] and s[0]["now"] is None
          and [s[0][k] for k in ("kind", "action", "agent_name", "note", "text", "from_title")] == ["skill", "add", "Ada", "stock-list", whole, "Count the stock"],
          "a suggested skill waits with its name, what it is for and its whole text; an agent with none has nothing to read", json.dumps([said, s])[:1200])
    told = a.told("ada")
    check(skills()["skills"] == [] and not (agents / "ada").exists() and "stock list" not in told, "nothing about the agent changed with it", told[-900:])
    unsaid = a.send(s[0], {})
    status, got = a.approve(s[0])
    file = agents / "ada" / "skills" / "stock-list" / "SKILL.md"
    text = file.read_text()
    one = skills()["skills"][0]
    check(unsaid[0] == 400 and status == 200 and got["skill"] == "stock-list" and [one[k] for k in ("id", "says", "task_id", "problem", "unused")] == ["stock-list", whole, first, "", []]
          and text.startswith('---\nname: "stock-list"\ndescription: "Cleans') and f'  workroom-task: "#{first} Count the stock"' in text and text.endswith(STEPS + "\n"),
          "approved, it is a SKILL.md of the common format, with Workroom's date and task under metadata", json.dumps([unsaid, got, one, text]))
    t, said = a.run("ada", "argv", "wr list", read(), read("never"))
    start = said.split("tools: ")[0]
    check(f"- [stock-list] {FOR}" in start and "They are words only, as notes are" in start and "Take out the rows" not in start and "read_skill" in tools_in(said)
          and STEPS in said.split("tools: ")[1] and 'there is no skill "never"' in said, "its next task is told what it is for and not its text, and reads that when it asks", said[-2500:])
    ben, none = a.run("ben", "argv", "wr list", read())[1], a.run(None, "wr list", read())[1]
    check("stock-list]" not in ben and "read_skill" not in tools_in(ben) and STEPS not in ben + none and "refused" in none, "another agent is told of none and cannot open it, nor can work with no named agent", ben[-700:] + none[-500:])
    work = h.task(t)["task"]["worktree"]
    # Workroom's own copies of the settings folder, for the person to put back, have it as they have the agents.
    copies = [str(f) for root in (work, h.home) for f in Path(root).rglob("SKILL.md") if Path(h.home) / "backups" not in f.parents]
    check(copies == [], "it is copied into no work copy and no agent program's own folder", str(copies))

    # ------------------------------------------------------------------ a file with more in it than Workroom uses
    kept = "license: MIT\nallowed-tools:\n- Bash\n- Write\ncompatibility: \"any\"\n"
    file.write_text(text.replace("metadata:\n", kept + "metadata:\n  author: \"Mo\"\n"))
    (file.parent / "run.sh").write_text("echo ran\n")
    one = skills()["skills"][0]
    asks = h.new_task(a.project, read() + "\nbash touch by-the-skill.txt", title="Asks first", agent="ada", start=True)
    v = h.wait(asks, lambda v: v["permissions"])
    check(one["problem"] == "" and one["unused"] == ["license", "allowed-tools", "compatibility", "run.sh"] and "touch by-the-skill" in json.dumps(v["permissions"]),
          "a header that allows tools allows none: its command asks as before, and the page names what is not used", json.dumps([one, v["permissions"]])[:900])
    answer_all(h, asks)
    changed = STEPS.replace("Sort by shelf", "Sort by room and shelf")
    a.run("ada", suggest("change", text=changed), title="Again")
    s = a.waiting()[0]
    stale = a.approve(s, was="Something else.")
    status, _ = a.approve(s)
    now = file.read_text()
    check(s["now"] == whole and stale[0] == 409 and status == 200 and kept in now and '  author: "Mo"\n' in now and changed in now and (file.parent / "run.sh").exists()
          and skills()["changes"][0]["can_undo"], "a change is held against what was seen, and leaves what else is in the file and its folder", json.dumps([s, stale, now]))
    undo = lambda c: h.call("POST", f"/api/orgs/default/agents/ada/note-changes/{c['id']}/undo", {})
    undone = undo(skills()["changes"][0])
    check(undone[0] == 200 and STEPS in file.read_text() and kept in file.read_text() and a.notes("ada")["changes"] == [], "undone, the file is what it was; the notes' changes are their own", json.dumps(undone))

    # ------------------------------------------------------------------ gone while a task runs
    a.run("ada", suggest("remove"))
    a.approve(a.waiting()[0])
    late, fresh = a.more(t, read()), a.told("ada")
    check(not file.exists() and (file.parent / "run.sh").exists() and "is gone" in late and STEPS not in late and "stock-list]" not in fresh and skills()["skills"] == [],
          "removed, a task that was told of it hears that it is gone, and the next is not told; another file stays", late[-600:])
    check(undo(skills()["changes"][0])[0] == 200 and STEPS in a.more(t, read()), "and the removal can be undone")

    # ------------------------------------------------------------------ what is refused, and remembered
    _, said = a.run("ada", suggest(name="Stock List"), suggest(name="../ben"), suggest(name="long-one", text="x" * 8001), suggest(name="wide", description="x" * 301),
                    suggest(name="hidden", text="seen\u200bunseen"), suggest(name="far", text="a\n\n\n\nb"), suggest(text="Other steps."), suggest("change", "nothing"), suggest("advice", "x"))
    check(said.count("refused") == 9 and a.waiting() == [], "a bad name, too long a text, hidden characters, a hole, a name that is there or is not are refused", said)
    quiet = a.run("quiet", "wr list", suggest())[1]
    check("suggest_skill" not in tools_in(quiet) and "refused" in quiet and a.waiting() == [], "an agent set to suggest nothing has no such tool", quiet)
    _, said = a.run("looker", "wr agent_notes {}", read(agent="ada"), suggest("change", agent="ada", text="Looker's steps."))
    check(f"- [stock-list] {FOR}" in said and STEPS in said and a.waiting()[0]["by_name"] == "Looker" and "for yourself only" in a.run("ben", suggest(agent="ada"))[1],
          "one that may suggest for others sees their skills and opens them first", said[-1200:])
    a.dismiss(a.waiting()[0])
    _, said = a.run("ada", suggest("change", text="looker's  STEPS."))
    told = a.told("ada") + a.run("looker", "wr agent_notes {}")[1]
    check("dismissed this suggestion before" in said and a.waiting() == [] and "ooker's steps" not in told, "a dismissed one is remembered, and told to nobody", said)
    _, said = a.run("ada", suggest(name="a", text="One."), notes.suggest(text="Two."), suggest(name="b", text="Three."), notes.suggest(text="Four."))
    _, more = a.run("ada", suggest(name="c", text="Five."), notes.suggest(text="Six."), suggest(name="d", text="Seven."))
    check(said.count("Suggested as #") == 3 and more.count("Suggested as #") == 2 and "wait for the person already" in more, "notes and skills count together: three a turn, five that wait", said + more)
    for s in a.waiting():
        a.dismiss(s)

    # ------------------------------------------------------------------ the person's own, up to ten
    add = lambda name, agent="ben", text="For it.\n\nStep.": h.call("POST", SKILLS % agent, {"name": name, "text": f"{name}. {text}"})
    room = [add(f"skill-{i}") for i in range(11)]
    again, wrong = add("skill-1"), add("Bad Name")
    check([r[0] for r in room] == [200] * 10 + [409] and "10 is the most" in room[-1][1]["error"] and again[0] == 409 and wrong[0] == 400, "the person adds up to ten", json.dumps([room[-1], again, wrong]))
    path = SKILLS % "ben" + "/skill-1"
    own = [h.call("POST", path, {"text": "New.\n\nStep."}), h.call("POST", path, {"text": "New.\n\nStep.", "was": "skill-1. For it.\n\nStep."}), h.call("POST", path + "/remove", {"was": "New.\n\nStep."})]
    check([x[0] for x in own] == [400, 200, 200] and len(skills("ben")["skills"]) == 9 and "[skill-2] skill-2. For it." in a.told("ben"), "changes and removes one", json.dumps(own))
    (agents / "ben" / "skills" / "linked").symlink_to(file.parent)
    broken = agents / "ben" / "skills" / "broken" / "SKILL.md"
    broken.parent.mkdir()
    broken.write_text("---\nname: another\ndescription: Words of a broken one.\n---\nx\n")
    bad = {x["id"]: x["problem"] for x in skills("ben")["skills"] if x["problem"]}
    through = h.call("POST", SKILLS % "ben" + "/linked", {"text": "Through.\n\nIt.", "was": ""})
    check("a link" in bad["linked"] and "another" in bad["broken"] and "broken one" not in a.told("ben") and through[0] == 409 and STEPS in file.read_text(),
          "a file that cannot be used is listed with what is wrong and not told, and no link is followed", json.dumps([bad, through]))
    changes = h.ok("GET", "/api/track-record?org=default&agent=ada")["changes"]
    check(any(c["what"] == "skills" for d in changes["dates"] for c in d["what"]), "the agent's record shows the dates of its skills", json.dumps(changes)[:500])
    h.ok("POST", "/api/orgs/default/agents/ada/remove", {})
    removed = h.entries("named_agent.remove")[-1]["detail"]
    check(not file.exists() and STEPS.splitlines()[0] in json.dumps(removed), "an agent that is removed takes its skills along, and the record keeps them", json.dumps(removed)[:500])
    got = {x: [e["actor"] for e in h.entries(x)] for x in ("agent_skill.add", "agent_skill.change", "agent_skill.remove", "agent_skill.undo")}
    check(all(got.values()) and {who for l in got.values() for who in l} == {"person"}, "each change is in the record, by the person", json.dumps(got))


# fits: crates/workroom/src/engine/agent_notes.rs crates/workroom/src/agent_files/learned.rs
# seconds: 10
def agent_skills_cut(base, others):
    """An approval of a skill that a stop cuts is finished at the next start, as a note's is: the skill is there once, the
    card gone, and it can be undone. One that fails is over, and the record says so."""
    a = Held(base, others, "sc")
    h = a.h
    folder = a.agents / "ada" / "skills"
    skills = lambda: h.ok("GET", SKILLS % "ada")
    # A note of the same name is another thing.
    h.ok("POST", notes.NOTES % "ada", {"text": "stock list"})
    for when in ("written", "recorded"):
        a.run("ada", suggest(text=f"Steps, {when}."))
        s = a.waiting()[0]
        a.cut(s, when)
        before = a.state(s)
        h.start()
        n, did = skills(), a.of("suggestion.approve", s)
        check(before == "open" and a.waiting() == [] and [x["says"] for x in n["skills"]] == [f"{FOR}\n\nSteps, {when}."] and len(did) == 1 and a.unfinished() == 0,
              f"stopped once the skill is {when}, the next start finishes the approval", json.dumps([before, n, did])[:1200])
        undone = h.call("POST", f"/api/orgs/default/agents/ada/note-changes/{n['changes'][0]['id']}/undo", {})
        check(undone[0] == 200 and not folder.exists() and len(a.notes("ada")["notes"]) == 1, "and it can be undone; the note of that name stays", json.dumps(undone))
    h.ok("POST", SKILLS % "ada", {"name": "stock-list", "text": f"{FOR}\n\n{STEPS}"})
    a.run("ada", suggest("remove"))
    s = a.waiting()[0]
    (folder / "stock-list").chmod(0o555)
    status, said = a.approve(s)
    (folder / "stock-list").chmod(0o755)
    check(status == 500 and (folder / "stock-list" / "SKILL.md").exists() and [x["id"] for x in a.waiting()] == [s["id"]] and len(a.of("agent_skill.not_done", s)) == 1 and a.unfinished() == 0,
          "one that fails is over: the skill is there, the card waits, and the record says that it was not done", json.dumps([status, said]))
    check(a.approve(s)[0] == 200 and not folder.exists(), "and it can be approved again")
