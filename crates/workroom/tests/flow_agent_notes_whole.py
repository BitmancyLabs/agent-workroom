"""The flow check's `agent_notes_whole` part, in a Workroom of its own: `flow.py WORKROOM --only agent_notes_whole` runs it
alone. What the parts share is in flowlib.py."""
import json, re, shutil, signal, sqlite3, subprocess
import flow_agent_notes as notes
from flowlib import check, new_repo, Workroom, WORKROOM


# fits: crates/workroom/src/engine/agent_notes.rs crates/workroom/src/engine/suggestions.rs crates/workroom/src/agent_files/notes.rs crates/workroom/src/database/put_back.rs crates/workroom/src/engine/track.rs
# seconds: 15
def agent_notes_whole(base, others):
    """An agent's note is put in place as the person saw it, and in the right agent: no link is followed, a text whose end
    stands far below is refused, and an agent of an organization that was removed, on the page or by hand, or one from
    before a copy of the database was put back, is not the one that has its name now."""
    suggest = notes.suggest
    cfg = base / "notes-settings" / "config.toml"
    agents = cfg.parent / "agents"
    agents.mkdir(parents=True)
    for name in ("Ada", "Ben"):
        (agents / f"{name.lower()}.md").write_text(f"---\nname: {name}\nkind: claude\n---\nBe careful.\n")
    h = Workroom(base / "h-aw", {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
    a = notes.Agents(h, h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-aw"))})["id"])

    def sql(text, *values):
        db = sqlite3.connect(h.home / "workroom.db", timeout=10)
        rows = db.execute(text, values).fetchall()
        db.commit(); db.close()
        return rows

    # ------------------------------------------------------------------ links, and a text with a hole in it
    elsewhere = base / "elsewhere"
    elsewhere.mkdir()
    (elsewhere / "plain.md").write_text("Words of another file.\n")
    (agents / "ben" / "notes").mkdir(parents=True)
    (agents / "ben" / "notes" / "link.md").symlink_to(elsewhere / "plain.md")
    n, told = a.notes("ben")["notes"], a.told("ben")
    changed = h.call("POST", notes.NOTES % "ben" + "/link", {"text": "Through it.", "was": n[0]["says"]})
    check([x["id"] for x in n] == ["link"] and "a link" in n[0]["problem"] and n[0]["says"] == "" and "Words of another" not in told
          and changed[0] == 409 and (elsewhere / "plain.md").read_text() == "Words of another file.\n",
          "a note that is a link to a plain text is named and not told, and nothing is written through it", json.dumps([n, changed]))
    (agents / "ben" / "notes" / "link.md").unlink(); (agents / "ben" / "notes").rmdir()
    (agents / "ben" / "notes").symlink_to(elsewhere)
    a.run("ben", suggest(text="Into the link."))
    n, told = a.notes("ben")["notes"], a.told("ben")
    added, approved = h.call("POST", notes.NOTES % "ben", {"text": "Through it."}), a.approve(a.waiting()[0])
    check(len(n) == 1 and n[0]["id"] == "" and "a link" in n[0]["problem"] and "Words of another" not in told and added[0] == 409 and approved[0] == 409
          and [f.name for f in elsewhere.iterdir()] == ["plain.md"], "nor through a folder of notes that is one", json.dumps([n, added, approved]))
    a.dismiss(a.waiting()[0])
    (agents / "ben" / "notes").unlink(); (agents / "ben").rmdir()
    far = "First." + "\n" * 4 + "Last."
    _, said = a.run("ben", suggest(text=far), suggest(text="A.", why=far), suggest(text="B.", happened=far))
    own = h.call("POST", notes.NOTES % "ben", {"text": far})
    check(said.count("empty lines in a row") == 3 and a.waiting() == [] and own[0] == 400,
          "more than two empty lines in a row are refused, in the note, the reason and what happened", json.dumps([said[-900:], own]))

    # ------------------------------------------------------------------ an organization that is removed and made again
    lab = agents.parent / "orgs" / "lab" / "agents"
    accept = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    h.ok("POST", "/api/orgs", {"name": "Lab"})
    h.ok("POST", "/api/orgs/lab/agents", {"name": "Eve", "kind": "claude"})
    accept()
    moved = lambda org: h.ok("POST", f"/api/projects/{a.project}/settings", {"key": "org", "value": org})
    moved("lab")
    t, _ = a.run("eve", suggest(text="For the first Eve."))
    eve = (lab / "eve.md").read_text()
    moved("default")
    h.ok("POST", "/api/orgs/lab/remove", {})
    gone = a.waiting()[0]["gone"]
    h.ok("POST", "/api/orgs", {"name": "Lab"})
    lab.mkdir(parents=True, exist_ok=True)
    (lab / "eve.md").write_text(eve)
    fresh = h.ok("GET", "/api/orgs/lab/agents/eve/notes")
    s = a.waiting()[0]
    moved("lab")
    late = a.more(t, suggest(text="From the one before."))
    check(gone and s["gone"] and a.approve(s)[0] == 409 and fresh["notes"] == [] and "refused" in late,
          "the agent of an organization made again is another one, though its file says the same", json.dumps([gone, s, late])[:900])
    a.dismiss(s)

    # The same by hand: Workroom sees at a start that the folder is not there. One file comes back as it was, the other not.
    (lab / "fay.md").write_text(eve.replace("Eve", "Fay"))
    accept()
    for who in ("eve", "fay"):
        a.run(who, suggest(text=f"For the {who} of then."))
    moved("default")
    h.kill(signal.SIGTERM)
    kept = base / "lab-kept"
    shutil.move(lab.parent, kept)
    h.start()
    away = [s["gone"] for s in a.waiting()]
    shutil.move(kept, lab.parent)
    (lab / "eve.md").write_text(eve + "Another one.\n")
    waits = {s["agent"]: s for s in a.waiting()}
    first = a.approve(waits["eve"])
    second = a.approve(waits["fay"])
    says = [[x["says"] for x in h.ok("GET", f"/api/orgs/lab/agents/{who}/notes")["notes"]] for who in ("eve", "fay")]
    left = a.waiting()
    check(away == [True, True] and first[0] == 409 and second[0] == 200 and says == [[], ["For the fay of then."]] and [(s["agent"], s["gone"]) for s in left] == [("eve", True)],
          "an organization's folder deleted by hand and made again: an agent with another file is another one, one with the same file goes on",
          json.dumps([away, first, second, says, left])[:1200])
    a.dismiss(left[0])

    # ------------------------------------------------------------------ a copy of the database put back
    a.run("ada", suggest(text="For the first Ada."))
    h.kill(signal.SIGTERM)
    sql("PRAGMA user_version = 0")
    h.start()  # which makes a copy first
    h.ok("POST", "/api/orgs/default/agents/ada/remove", {})
    h.ok("POST", "/api/orgs/default/agents", {"name": "Ada", "kind": "claude"})
    lives = lambda: [(x["life"], x["current"]) for x in h.ok("GET", "/api/track-record?org=default")["agents"] if x["agent"] == "ada"]
    before = lives()
    h.kill(signal.SIGTERM)
    tool = lambda *words: subprocess.run([WORKROOM, "database", *words, "--home", str(h.home)], env=h.env, capture_output=True, text=True)
    name = re.search(r"\S+-v0\.db", tool("copies").stdout).group(0)
    back = tool("put-back", name, "--yes")
    h.start()
    s = [x for x in a.waiting() if x["text"] == "For the first Ada."]
    check(back.returncode == 0 and len(s) == 1 and s[0]["gone"] and a.approve(s[0])[0] == 409 and a.notes("ada")["notes"] == [] and sorted(lives()) == sorted(before),
          "after an older copy of the database is put back, what was for the agent before is still not for the one of today", json.dumps([back.stdout[-300:], s, before, lives()])[:1200])
