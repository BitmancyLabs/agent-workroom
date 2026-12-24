"""The flow check's `agent_notes_person` part, in a Workroom of its own: `flow.py WORKROOM --only agent_notes_person` runs
it alone. What the parts share is in flowlib.py."""
import json
import flow_agent_notes as notes
from flow_agent_notes_cut import Held
from flowlib import check

BEN = "0190a5c0-0000-7000-8000-000000000002"


# fits: crates/workroom/src/engine/agent_notes.rs crates/workroom/src/engine/suggestions.rs crates/workroom/src/people.rs
# seconds: 12
def agent_notes_person(base, others):
    """Which person decided about an agent's notes: each approval, dismissal, change and undo is kept with who did it, in
    the record and beside its row. One that a stop cut is finished at the next start for the person who had approved it,
    not for who runs the computer. Neither a request nor an agent says who a person is."""
    a = Held(base, others, "ap")
    h, folder, sql = a.h, a.folder, a.sql
    me = sql("SELECT id FROM people WHERE computer = 1")[0][0]
    path = notes.NOTES % "ada"
    by = lambda action: [(e["actor"], e["detail"].get("person_id")) for e in h.entries(action)]

    # ------------------------------------------------------------------ on the page
    s = a.suggested(text="Approved as it is.")
    made = sql("SELECT person_id FROM suggestions WHERE id = ?", s["id"])
    a.approve(s)
    a.dismiss(a.suggested(text="Not this."))
    a.approve(a.suggested("advice", text="A stronger model would help."))
    note = h.ok("POST", path, {"text": "My own."})["note"]
    h.ok("POST", f"{path}/{note}", {"text": "My own words.", "was": "My own."})
    h.ok("POST", f"{path}/{note}/remove", {"was": "My own words."})
    h.ok("POST", f"/api/orgs/default/agents/ada/note-changes/{a.notes('ada')['changes'][0]['id']}/undo", {})
    did = {x: by(x) for x in ("suggestion.approve", "suggestion.dismiss", "suggestion.done", "agent_note.add", "agent_note.change", "agent_note.remove", "agent_note.undo")}
    check(all(got == [("person", me)] for got in did.values()), "each decision about a note is in the record with the person who took it", json.dumps(did))
    kept = [set(sql(f"SELECT person_id FROM {t}")) for t in ("suggestions", "note_changes")]
    check(made == [("",)] and kept == [{(me,)}] * 2, "and so is its row, which names nobody before", str([made, kept]))
    ids = [x["uid"] for x in h.ok("GET", "/api/state")["suggestions"]] + [r[0] for t in ("suggestions", "note_changes") for r in sql(f"SELECT uid FROM {t}")]
    check(all(len(x) == 36 for x in ids) and len(set(ids)) == len(ids) >= 8, "each suggestion and each change has the id it has everywhere", str(ids))

    # ------------------------------------------------------------------ nobody else says who a person is
    t, said = a.run("ada", notes.suggest(text="In Ben's name.", person_id="somebody"))
    check("person_id cannot be given" in said and a.waiting() == [], "a suggestion that names a person is refused, and none is made", said)
    s = a.suggested(text="In whose name?")
    tries = [a.approve(s, person_id=BEN), h.call("POST", f"/api/suggestions/{s['id']}/dismiss", {"person_id": BEN}), h.call("POST", path, {"text": "For Ben.", "person_id": BEN})]
    check([x[0] for x in tries] == [400] * 3 and all("person_id" in x[1]["error"] for x in tries) and len(a.waiting()) == 1 and "For Ben." not in json.dumps(a.notes("ada")),
          "so is a request that does, and nothing of it is done", json.dumps(tries))

    # ------------------------------------------------------------------ cut by a stop
    # There is no second person to sign in yet, so the test writes one down, and says that this approval was theirs.
    sql("INSERT INTO people (id, name, created_ts) VALUES (?, 'Ben', 1)", BEN)
    theirs = lambda: sql("UPDATE note_changes SET person_id = ? WHERE done = 0", BEN)
    of = lambda action, s: [(e["actor"], e["detail"].get("person_id")) for e in a.of(action, s)]
    who = lambda s: sql("SELECT state, person_id FROM suggestions WHERE id = ?", s["id"])
    a.cut(s, "written")
    begun = sql("SELECT person_id FROM note_changes WHERE done = 0")
    theirs()
    h.start()
    check(begun == [(me,)] and of("suggestion.approve", s) == [("person", BEN)] and who(s) == [("approved", BEN)] and "In whose name?" in json.dumps(a.notes("ada")),
          "an approval that a stop cut is finished for the person who had approved it, not for who runs the computer", json.dumps([begun, a.of("suggestion.approve", s), who(s)]))

    s, file = a.removal("Out of reach.")
    a.cut(s, "recorded")
    theirs()
    folder.chmod(0o555)
    h.start()
    folder.chmod(0o755)
    check(of("agent_note.not_done", s) == [("workroom", BEN)] and who(s) == [("open", "")] and file.exists(),
          "one that cannot be finished is said to be not done with that person too, and the suggestion waits, decided by nobody", json.dumps([a.of("agent_note.not_done", s), who(s)]))
    a.approve(s)
    check(who(s) == [("approved", me)], "whoever approves it then is kept with it", str(who(s)))
