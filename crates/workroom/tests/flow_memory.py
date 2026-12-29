"""The flow check's `memory` part, in a Workroom of its own: `flow.py WORKROOM --only memory` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import answer_all, check, idle, new_repo, says, Workroom


# seconds: 5
def memory(base, others):
    """A project's memory: an agent saves a note with `memory_write`, and every later task of the project is told the
    index (MEMORY.md) and the other files' names at the start of its turns; a task of another project is told nothing
    of it. Names that are paths are refused, the index cannot be taken away, a file can. The person reads, changes and
    removes the files over the API. Each change is in the record, by the agent or the person."""
    h = Workroom(base / "h-memory").start(); others.append(h)
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-mem-a"))})["id"]
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-mem-b"))})["id"]

    def turn(t, text):
        before = len(says(h.task(t)))
        h.prompt(t, text)
        return says(answer_all(h, t))[before:]

    def argv_of(t):
        return " ".join(turn(t, "argv"))

    t = h.new_task(pa, "say ready", start=True, title="First")
    h.wait(t, idle)
    empty = argv_of(t)
    said = turn(t, "wr memory_write " + json.dumps({"name": "MEMORY.md", "text": "# Memory\n\n- [Release steps](release-steps.md): how releases go\n"}))
    said += turn(t, "wr memory_write " + json.dumps({"name": "release-steps.md", "text": "---\ndescription: How a release goes\n---\nTag first, then build.\n"}))
    refused = turn(t, "wr memory_write " + json.dumps({"name": "../escape.md", "text": "x"}))
    refused += turn(t, "wr memory_delete " + json.dumps({"name": "MEMORY.md"}))
    listed = turn(t, "wr memory_list {}")
    read = turn(t, "wr memory_read " + json.dumps({"name": "release-steps.md"}))
    check("empty so far" in empty and any("Saved MEMORY.md" in x for x in said) and any("Saved release-steps.md" in x for x in said)
          and sum("workroom refused" in x for x in refused) == 2 and any("MEMORY.md" in x and "How a release goes" in x for x in listed)
          and any("Tag first, then build." in x for x in read),
          "an agent saves notes with memory_write, lists and reads them; a path for a name and taking the index away are refused",
          json.dumps([empty[-300:], said, refused, listed, read])[:1500])

    # A later task of the project is told the index and the other files; a task of another project is told nothing.
    later = h.new_task(pa, "argv", start=True, title="Later")
    told = " ".join(says(answer_all(h, later)))
    other = h.new_task(pb, "argv", start=True, title="Elsewhere")
    elsewhere = " ".join(says(answer_all(h, other)))
    check("Release steps](release-steps.md)" in told and "Its other files: by agents: release-steps.md." in told
          and "the person's words win" in told and "Release steps" not in elsewhere and "Tag first" not in told,
          "every later task of the project is told the index and the other files' names, no other project anything",
          json.dumps([told[-700:], elsewhere[-300:]])[:1500])

    # The person reads, changes and removes them.
    m = h.ok("GET", f"/api/projects/{pa}/memory")
    one = h.ok("GET", f"/api/projects/{pa}/memory/release-steps.md")
    h.ok("POST", f"/api/projects/{pa}/memory", {"name": "pitfalls.md", "text": "Never run the deploy twice.\n"})
    gone = h.ok("POST", f"/api/projects/{pa}/memory/remove", {"name": "release-steps.md"})
    st_bad, _ = h.call("POST", f"/api/projects/{pa}/memory", {"name": "a/b.md", "text": "x"})
    st_big, big = h.call("POST", f"/api/projects/{pa}/memory", {"name": "big.md", "text": "x" * (16 * 1024 + 1)})
    st_missing, _ = h.call("GET", f"/api/projects/{pa}/memory/nothing.md")
    st_chat, _ = h.call("GET", f"/api/projects/{h.ok('GET', '/api/state').get('chats_project') or 999999}/memory")
    names = [f["name"] for f in gone["files"]]
    check([f["name"] for f in m["files"]] == ["MEMORY.md", "release-steps.md"] and m["files"][1]["about"] == "How a release goes"
          and one["text"].endswith("Tag first, then build.\n") and names == ["MEMORY.md", "pitfalls.md"]
          and st_bad == 400 and st_big == 400 and "16384" in big.get("error", "") and st_missing == 404 and st_chat in (404, 409),
          "the person lists, reads, saves and removes the files; a path, too much text and a missing file are refused",
          json.dumps([m, one, names, st_bad, big, st_missing, st_chat])[:1500])

    writes, removes = h.entries("memory.write"), h.entries("memory.remove")
    check(len(writes) == 3 and writes[0]["actor"].startswith("agent:") and writes[2]["actor"] == "person"
          and len(writes[0]["detail"]["sha256"]) == 64 and writes[0]["detail"]["name"] == "MEMORY.md"
          and len(removes) == 1 and removes[0]["actor"] == "person",
          "each change is in the record, by the agent or the person, with the text's SHA-256",
          json.dumps([writes, removes])[:1200])

    # The project's coordinator keeps the same memory: it is told the index, and has the tools.
    h.ok("POST", f"/api/projects/{pa}/coordinator", {"on": True})
    lead = h.ok("GET", "/api/state")["projects"][0]["lead_task"]
    h.wait(lead, idle)
    told_lead = argv_of(lead)
    saved = turn(lead, "wr memory_write " + json.dumps({"name": "coordinating.md", "text": "Start at most two tasks at once.\n"}))
    check("Release steps](release-steps.md)" in told_lead and any("Saved coordinating.md" in x for x in saved)
          and "coordinating.md" in [f["name"] for f in h.ok("GET", f"/api/projects/{pa}/memory")["files"]],
          "the project's coordinator is told the same memory and saves to it", json.dumps([told_lead[-500:], saved])[:1000])

    # Past 40 files, a new file is saved with a reminder, `file` counts as `name`, and a later task sees at most 40 others.
    have = len(h.ok("GET", f"/api/projects/{pa}/memory")["files"])
    for n in range(have, 40):
        h.ok("POST", f"/api/projects/{pa}/memory", {"name": f"extra-{n:02d}.md", "text": f"Note {n}.\n"})
    forty_first = turn(t, "wr memory_write " + json.dumps({"name": "extra-40.md", "text": "Forty-first.\n"}))
    read_by_file = turn(t, "wr memory_read " + json.dumps({"file": "extra-40.md"}))
    h.ok("POST", f"/api/projects/{pa}/memory", {"name": "extra-41.md", "text": "Forty-second.\n"})
    capped = argv_of(later)
    check(any("Saved extra-40.md" in x and "41 files" in x and "memory_delete" in x for x in forty_first)
          and any("Forty-first." in x for x in read_by_file)
          and "and 1 more: memory_list names them all" in capped,
          "a 41st note is saved with a reminder, memory_read accepts file, and a turn names at most 40 other files",
          json.dumps([forty_first, read_by_file, capped[-600:]])[:1500])
