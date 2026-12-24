"""The flow check's `agent_notes_cut` part, in a Workroom of its own: `flow.py WORKROOM --only agent_notes_cut` runs it
alone. What the parts share is in flowlib.py."""
import json, signal, sqlite3, threading
import flow_agent_notes as notes
from flowlib import check, new_repo, until, Workroom


class Held(notes.Agents):
    """A Workroom with the agent Ada, whose changes of a note can be held in the middle: where the file is written, where
    the record has it, and where all of it is there but for the database."""

    def __init__(self, base, others, name):
        cfg = base / "notes-settings" / "config.toml"
        self.agents = cfg.parent / "agents"
        self.folder = self.agents / "ada" / "notes"
        self.agents.mkdir(parents=True)
        (self.agents / "ada.md").write_text("---\nname: Ada\nkind: claude\n---\nBe careful.\n")
        self.holds = {when: base / f"note-{when}" for when in ("written", "recorded", "changed")}
        h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(cfg), **{f"WORKROOM_TEST_NOTE_{w.upper()}_WAITS": str(f) for w, f in self.holds.items()}}).start()
        others.append(h)
        super().__init__(h, h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-{name}"))})["id"])

    def sql(self, text, *values):
        db = sqlite3.connect(self.h.home / "workroom.db", timeout=10)
        rows = db.execute(text, values).fetchall()
        db.commit(); db.close()
        return rows

    def suggested(self, *what, **more):
        self.run("ada", notes.suggest(*what, **more))
        return max(self.waiting(), key=lambda s: s["id"])

    def removal(self, words):
        """A note of the person's own that an agent suggests to remove."""
        note = self.h.ok("POST", notes.NOTES % "ada", {"text": words})["note"]
        return self.suggested("remove", note=note), self.folder / f"{note}.md"

    def of(self, action, s):
        """The record's entries of one action that are about a suggestion."""
        return [e for e in self.h.entries(action) if e["detail"]["suggestion"] == s["id"]]

    def held(self, s, when, meanwhile, **body):
        """Approve it, and do `meanwhile` while it is held there; the answer, none where Workroom went."""
        hold, got = self.holds[when], []
        hold.touch()

        def press():
            try:
                got.append(self.approve(s, **body))
            except OSError:
                pass  # Workroom is gone
        pressed = threading.Thread(target=press); pressed.start()
        until(lambda: hold.read_text() == "waits", f"the note {when}", 20, 0.02)
        meanwhile()
        hold.unlink(); pressed.join(20)
        return got[0] if got else None

    def cut(self, s, when, **body):
        """Approve it, and stop Workroom there. It stays stopped."""
        self.held(s, when, lambda: self.h.kill(signal.SIGKILL), **body)

    def unfinished(self):
        return self.sql("SELECT COUNT(*) FROM note_changes WHERE done = 0")[0][0]

    def state(self, s):
        return self.sql("SELECT state FROM suggestions WHERE id = ?", s["id"])[0][0]


# fits: crates/workroom/src/engine/agent_notes.rs crates/workroom/src/engine/suggestions.rs
# seconds: 20
def agent_notes_cut(base, others):
    """An approval that is cut or fails: Workroom stopped in the middle of one finishes it at the next start, also when
    the person changed the new file meanwhile. One that fails while Workroom runs, or that the next start cannot finish,
    is over: nothing of it is there, the card waits as before, the record says so, and nothing goes on with it later."""
    a = Held(base, others, "ac")
    h, folder, sql, suggested, removal, of, cut, unfinished, state = a.h, a.folder, a.sql, a.suggested, a.removal, a.of, a.cut, a.unfinished, a.state
    file_of = lambda words: next(f for f in folder.iterdir() if words in f.read_text())

    # ------------------------------------------------------------------ stopped in the middle of an approval
    for when in ("written", "recorded"):
        s, words = suggested(text=f"Suggested, {when}."), f"As the person has it, {when}."
        cut(s, when, text=words)
        file, before = file_of(words), state(s)
        h.start()
        n, did = a.notes("ada"), of("suggestion.approve", s)
        check(before == "open" and a.waiting() == [] and words in [x["says"] for x in n["notes"]] and len(did) == 1
              and did[0]["actor"] == "person" and did[0]["detail"]["text"] == file.read_text() and did[0]["detail"]["suggested"] == f"Suggested, {when}.",
              f"stopped once the note is {when}, the next start finishes the approval: the card is gone, and the record has it once", json.dumps([before, n, did])[:1200])
        undone = h.call("POST", f"/api/orgs/default/agents/ada/note-changes/{n['changes'][0]['id']}/undo", {})
        check(n["changes"][0]["can_undo"] and undone[0] == 200 and not file.exists(), "and it can be undone as any other change", json.dumps(undone))

    s, words = suggested(text="Kept words."), "The approved words."
    cut(s, "written", text=words)
    file = file_of(words)
    by_hand = file.read_text().replace(words, "By hand since.")
    file.write_text(by_hand)
    h.start()
    did, says = of("suggestion.approve", s), [x["says"] for x in a.notes("ada")["notes"]]
    check(a.waiting() == [] and state(s) == "approved" and len(did) == 1 and words in did[0]["detail"]["text"] and "By hand" not in json.dumps(did)
          and file.read_text() == by_hand and says == ["By hand since."],
          "a new note that was changed by hand before the next start: the approval is recorded with the approved words, the file stays, and there is no second note",
          json.dumps([a.waiting(), did, says])[:1200])
    note = file.stem

    s = suggested("remove", note=note)
    cut(s, "recorded")
    there = file.exists()
    # And one of which nothing had been done yet.
    sql("INSERT INTO note_changes (org, agent, life, note, was, is_now, how, suggestion, ts, detail) VALUES ('default', 'ada', 1, 'never', NULL, 'Never.', 'agent_note.add', 0, 1, '{}')")
    h.start()
    check(there and not file.exists() and a.waiting() == [] and len(of("suggestion.approve", s)) == 1 and of("agent_note.not_done", s) == [] and a.notes("ada")["notes"] == [],
          "a removal that was cut is finished too", json.dumps(a.notes("ada"))[:600])
    check(unfinished() == 0 and sql("SELECT COUNT(*) FROM note_changes WHERE note = 'never'") == [(0,)] and "Never." not in json.dumps(h.entries("agent_note.add")),
          "a change that had not begun is forgotten")

    # ------------------------------------------------------------------ failed while Workroom ran
    def as_before(s, file, says):
        """The card waits, the file is there, and the record has the approval and that it was not done."""
        waits, undone = [x["id"] for x in a.waiting()], of("agent_note.not_done", s)
        check(waits == [s["id"]] and file.exists() and unfinished() == 0 and len(of("suggestion.approve", s)) == 1
              and [(e["actor"], e["detail"]["change"]) for e in undone] == [("workroom", "suggestion.approve")], says, json.dumps([waits, unfinished(), undone]))

    s, file = removal("Stays for good.")
    folder.chmod(0o555)
    status, said = a.approve(s)
    as_before(s, file, "a removal whose file cannot be removed is over: the card waits, and the record says that it was not done")
    a.dismiss(s)
    folder.chmod(0o755)
    seen = a.notes("ada")["notes"]
    h.kill(signal.SIGTERM); h.start()
    check(status == 500 and file.exists() and [x["says"] for x in seen] == ["Stays for good."] == [x["says"] for x in a.notes("ada")["notes"]] and state(s) == "dismissed",
          "dismissed after that, the note stays: neither a look at the notes nor a start goes on with it", json.dumps([status, said, seen]))

    # The very last step fails, once for a note that was written and once for one that was removed.
    for s, there in ((suggested(text="Never got there."), False), (removal("Taken back.")[0], True)):
        sql("CREATE TRIGGER fails BEFORE UPDATE OF done ON note_changes BEGIN SELECT RAISE(ABORT, 'no'); END")
        had = {f.name: f.read_text() for f in folder.iterdir()}
        status, said = a.approve(s)
        now = {f.name: f.read_text() for f in folder.iterdir()}
        check(status == 500 and now == had and s["id"] in [x["id"] for x in a.waiting()] and unfinished() == 0 and len(of("agent_note.not_done", s)) == 1,
              f"where the last step fails, a note that was {'removed is there again' if there else 'written is taken back'}, and the card waits", json.dumps([status, said, had, now]))
        sql("DROP TRIGGER fails")
        check(a.approve(s)[0] == 200 and s["id"] not in [x["id"] for x in a.waiting()] and len(of("suggestion.approve", s)) == 2, "and can be approved again")

    # ------------------------------------------------------------------ the next start cannot finish it either
    s, file = removal("Out of reach.")
    cut(s, "recorded")
    folder.chmod(0o555)
    h.start()
    as_before(s, file, "a cut removal that the next start cannot finish is over too")
    folder.chmod(0o755)
    h.kill(signal.SIGTERM); h.start()
    check(file.exists() and [x["id"] for x in a.waiting()] == [s["id"]], "and the start after that does not go on with it")
    check(a.approve(s)[0] == 200 and not file.exists(), "it can be approved again")

    # ------------------------------------------------------------------ numbers that the record has already
    h.kill(signal.SIGTERM)
    # As after a copy of the database from before there were suggestions.
    sql("DELETE FROM suggestions"); sql("DELETE FROM note_changes")
    h.start()
    s = suggested(text="Under an old number.")
    old = of("suggestion.approve", s)
    folder.chmod(0o555)
    status, said = a.approve(s)
    left, waits = unfinished(), [x["id"] for x in a.waiting()]
    folder.chmod(0o755)
    says = lambda: [x["says"] for x in a.notes("ada")["notes"]]
    check(s["id"] == 1 and len(old) == 1 and status == 500 and waits == [1] and left == 0 and state(s) == "open" and "Under an old number." not in says(),
          "an approval that failed is not taken for an older one of the same number in the record", json.dumps([s["id"], len(old), status, said, waits, left]))
    check(a.approve(s)[0] == 200 and a.waiting() == [] and "Under an old number." in says(), "and works once the folder can be written")
