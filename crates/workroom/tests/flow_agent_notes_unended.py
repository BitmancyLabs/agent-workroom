"""The flow check's `agent_notes_unended` part, in a Workroom of its own: `flow.py WORKROOM --only agent_notes_unended` runs
it alone. What the parts share is in flowlib.py."""
import json, signal
import flow_agent_notes as notes
from flow_agent_notes_cut import Held
from flowlib import check

NOT_KEPT = "The note is changed, but Workroom could not write that down"


# fits: crates/workroom/src/engine/agent_notes.rs crates/workroom/src/engine/suggestions.rs crates/workroom/src/track/mod.rs
# seconds: 25
def agent_notes_unended(base, others):
    """A change of a note that has no end yet: one that is in place while the database cannot take it is said to be, its
    suggestion is not decided meanwhile, and the next look writes it down. One that was cut, and whose agent's file is not
    there at the next start, waits for a later start; where another agent has the name by then, it is forgotten."""
    a = Held(base, others, "au")
    h, folder = a.h, a.folder
    a.h.ok("POST", notes.NOTES % "ada", {"text": "Always there."})
    says = lambda: [x["says"] for x in a.notes("ada")["notes"]]
    decide = lambda s: [a.approve(s), h.call("POST", f"/api/suggestions/{s['id']}/dismiss", {})]

    # ------------------------------------------------------------------ in place, and the database cannot be written
    def full():
        a.sql("CREATE TRIGGER full_disk BEFORE UPDATE OF done ON note_changes BEGIN SELECT RAISE(ABORT, 'disk full'); END")
        folder.chmod(0o555)

    def room():
        a.sql("DROP TRIGGER full_disk")
        folder.chmod(0o755)

    def stuck(s, file, there, what):
        got = a.held(s, "changed", full)
        tried = decide(s)
        check([(x[0], x[1].get("error")) for x in [got, *tried]] == [(500, NOT_KEPT)] * 3 and a.state(s) == "open" and [x["id"] for x in a.waiting()] == [s["id"]]
              and (file is None or file.exists() == there) and a.of("suggestion.dismiss", s) == [],
              f"{what} is in place and the database is full: the answer says just that, and so do Approve and Dismiss until it can be written", json.dumps([got, tried]))

    def kept(s, what):
        did = a.sql("SELECT done FROM note_changes WHERE suggestion = ?", s["id"])
        check(a.state(s) == "approved" and a.waiting() == [] and did == [(1,)] and len(a.of("suggestion.approve", s)) == 1 and a.of("agent_note.not_done", s) == [],
              what, json.dumps([a.state(s), did]))

    s, file = a.removal("Goes for good.")
    stuck(s, file, False, "a removal")
    room()
    tried = decide(s)
    kept(s, "once it can, Dismiss finds the removal approved: the card is gone, and the database says what the file does")
    check([x[0] for x in tried] == [409, 409] and "approved already" in tried[1][1]["error"] and not file.exists(), "and the person is told so", json.dumps(tried))
    h.kill(signal.SIGTERM); h.start()
    check(a.state(s) == "approved" and not file.exists() and says() == ["Always there."], "a start later it is the same")

    s = a.suggested(text="Told from now on.")
    stuck(s, None, True, "a new note")
    room()
    told = a.told("ada")
    check("Told from now on." in told, "its words are told")
    kept(s, "and a new note is written down before its words are told")

    s, file = a.removal("Listed no more.")
    stuck(s, file, False, "another removal")
    room()
    n = a.notes("ada")
    kept(s, "a look at the notes writes it down too")
    check(n["changes"][0]["suggestion"] == s["id"] and n["changes"][0]["can_undo"], "and lists it, to be undone", json.dumps(n["changes"][0]))

    s, file = a.removal("Gone at the start.")
    stuck(s, file, False, "one more removal")
    h.kill(signal.SIGKILL); room(); h.start()
    kept(s, "and so does the next start")

    # ------------------------------------------------------------------ the agent's file is not there at the next start
    away = base / "agents-away"
    left = lambda s: (a.unfinished(), a.state(s), len(a.of("agent_note.not_done", s)), len(a.of("suggestion.approve", s)))

    def without():
        """A start while the agents' folder is not there."""
        a.agents.rename(away)
        h.start()

    def back():
        """The folder is there again; as with a disk, whatever was made at its place is behind it."""
        if a.agents.exists():
            a.agents.rename(base / f"agents-behind-{len(list(base.glob('agents-behind-*')))}")
        away.rename(a.agents)

    s = a.suggested(text="In place already.")
    a.cut(s, "recorded")
    without()
    seen = left(s)
    back()
    tried = decide(s)
    h.kill(signal.SIGTERM); h.start()
    check(seen == (1, "open", 0, 1) and left(s) == (0, "approved", 0, 1) and "In place already." in says() and a.waiting() == [],
          "a cut note whose agent's file is not there at the start is left as it is, and finished by the start that finds it", json.dumps([seen, left(s), says()]))
    check([x[0] for x in tried] == [409, 409] and all("Start Workroom once more" in x[1]["error"] for x in tried), "between the two its suggestion is not decided", json.dumps(tried))

    s, file = a.removal("Goes a start later.")
    a.cut(s, "recorded")
    without()
    seen = left(s)
    back()
    there = file.exists()
    h.kill(signal.SIGTERM); h.start()
    check(seen == (1, "open", 0, 1) and there and not file.exists() and left(s) == (0, "approved", 0, 1), "a cut removal is not called done while the note is still there",
          json.dumps([seen, there, left(s)]))

    s = a.suggested(text="Not after all.")
    a.cut(s, "recorded")
    without()
    a.dismiss(s)
    back()
    h.kill(signal.SIGTERM); h.start()
    check(left(s) == (0, "dismissed", 1, 1) and "Not after all." not in says(), "dismissed while the agent was not there, the note is taken back by the start that finds it", json.dumps([left(s), says()]))

    s, file = a.removal("Of the one before.")
    a.cut(s, "recorded")
    without()
    back()
    h.kill(signal.SIGTERM)
    (a.agents / "ada.md").write_text("---\nname: Ada\nkind: claude\n---\nAnother one.\n")
    h.start()
    check(a.unfinished() == 0 and file.exists() and a.state(s) == "open" and [x["gone"] for x in a.waiting()] == [True],
          "where another agent has the name by then, the change is forgotten, and nothing of the new one's is touched", json.dumps([left(s), a.waiting()]))
