"""The flow check's `project_files` part, in a Workroom of its own: `flow.py WORKROOM --only project_files` runs it
alone. What the parts share is in flowlib.py."""
import base64
import json
from flowlib import answer_all, check, idle, new_repo, says, Workroom


# seconds: 2
def project_files(base, others):
    """A project's files, as a Claude project's Context tab holds them: the person adds a file over the API; every
    task of the project is told its name and reads it with `project_file_read`; an agent delivers a file of its work
    copy with `project_file_save`, which the person then downloads. A task of another project sees none of them. A
    path for a name, a file outside the work copy and a file that is not text to read are refused. Each change is in
    the record, by the person or the agent."""
    h = Workroom(base / "h-files").start(); others.append(h)
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-files-a"))})["id"]
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-files-b"))})["id"]
    b64 = lambda raw: base64.b64encode(raw).decode()

    def turn(t, text):
        before = len(says(h.task(t)))
        h.prompt(t, text)
        return says(answer_all(h, t))[before:]

    # The person adds a brief and a picture; a name that is a path and bytes that are not base64 are refused.
    added = h.ok("POST", f"/api/projects/{pa}/files", {"name": "brief.md", "data": b64(b"# Brief\n\nShip the shop by Friday.\n")})
    h.ok("POST", f"/api/projects/{pa}/files", {"name": "logo.png", "data": b64(b"\x89PNG\r\n\x1a\n\x00\x00")})
    st_path, _ = h.call("POST", f"/api/projects/{pa}/files", {"name": "../x.md", "data": b64(b"x")})
    st_b64, _ = h.call("POST", f"/api/projects/{pa}/files", {"name": "x.md", "data": "not base64!"})
    listed = h.ok("GET", f"/api/projects/{pa}/files")["files"]
    check([f["name"] for f in added["files"]] == ["brief.md"] and [f["name"] for f in listed] == ["brief.md", "logo.png"]
          and listed[0]["text"] is True and listed[1]["text"] is False and listed[0]["by"] == "person"
          and st_path == 400 and st_b64 == 400,
          "the person adds files to a project; a path for a name and bytes that are not base64 are refused",
          json.dumps([listed, st_path, st_b64])[:1000])

    # A task of the project is told the names and reads the text one; another project's task is told nothing.
    t = h.new_task(pa, "argv", start=True, title="Reads")
    told = " ".join(says(answer_all(h, t)))
    read = turn(t, "wr project_file_read " + json.dumps({"name": "brief.md"}))
    picture = turn(t, "wr project_file_read " + json.dumps({"name": "logo.png"}))
    other = h.new_task(pb, "argv", start=True, title="Elsewhere")
    elsewhere = " ".join(says(answer_all(h, other)))
    check("brief.md" in told and "added by the person" in told and any("Ship the shop by Friday." in x for x in read)
          and any("not text" in x for x in picture) and "brief.md" not in elsewhere,
          "every task of the project is told its files and reads a text one; one that is not text is refused; "
          "another project's task is told nothing", json.dumps([told[-600:], read, picture, elsewhere[-200:]])[:1500])

    # An agent delivers a file of its work copy; one outside it is refused.
    saved = turn(t, "writenow report.md The shop is ready.\nwr project_file_save " + json.dumps({"path": "report.md", "name": "Shop report.md"}))
    outside = turn(t, "wr project_file_save " + json.dumps({"path": "/etc/hostname"}))
    up = turn(t, "wr project_file_save " + json.dumps({"path": "../../../../../../etc/hostname"}))
    files = h.ok("GET", f"/api/projects/{pa}/files")["files"]
    report = next((f for f in files if f["name"] == "Shop report.md"), {})
    got = h.ok("GET", f"/api/projects/{pa}/files/Shop%20report.md")
    check(any("Saved Shop report.md" in x for x in saved) and any("workroom refused" in x for x in outside)
          and any("workroom refused" in x for x in up) and report.get("by") == "task" and report.get("task_id") == t
          and report.get("task_title") == "Reads" and base64.b64decode(got["data"]) == b"The shop is ready.\n",
          "an agent delivers a file of its work copy into the project's files, which the person downloads; "
          "a file outside the work copy is refused", json.dumps([saved, outside, up, report])[:1500])

    # The person takes one away; each change is in the record.
    gone = h.ok("POST", f"/api/projects/{pa}/files/remove", {"name": "logo.png"})
    st_missing, _ = h.call("GET", f"/api/projects/{pa}/files/logo.png")
    chats = h.ok("GET", "/api/state").get("chats_project")
    st_chat = h.call("GET", f"/api/projects/{chats}/files")[0] if chats else 409
    adds, removes = h.entries("file.add"), h.entries("file.remove")
    check([f["name"] for f in gone["files"]] == ["Shop report.md", "brief.md"] and st_missing == 404 and st_chat in (404, 409)
          and len(adds) == 3 and adds[0]["actor"] == "person" and adds[2]["actor"].startswith("agent:")
          and adds[2]["detail"]["task"] == t and len(adds[0]["detail"]["sha256"]) == 64
          and len(removes) == 1 and removes[0]["actor"] == "person",
          "the person takes a file away; each change is in the record, by the person or the agent, with its SHA-256",
          json.dumps([gone, st_missing, st_chat, adds, removes])[:1500])
