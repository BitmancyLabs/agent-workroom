"""The flow check's `team_files` part, in a Workroom of its own: `flow.py WORKROOM --only team_files` runs it alone.
What the parts share is in flowlib.py."""
import base64
import subprocess
import urllib.parse
from flowlib import answer_all, check, new_repo, until, Workroom


# fits: crates/workroom/src/engine/chat_files.rs crates/workroom/src/engine/work_file.rs crates/worktree/src/sharing.rs
# seconds: 9
def team_files(base, others):
    """The files of a team chat are one set: what one agent leaves is there for the next, also where an agent changed the
    same file in its own chat; the page lists, shows and hands them over, and says under each answer which files it
    wrote. The person puts them into a project that is a plain folder: a file of the same name is not replaced until
    they say so, and it can be taken back. A project with a repository of its own takes none, and a file a teammate named
    AGENTS.md is no instruction to the others."""
    h = Workroom(base / "h-team-files").start(); others.append(h)
    for name in ("Alpha", "Beta"):
        h.ok("POST", "/api/orgs/default/agents", {"name": name, "kind": "claude"})
    room = h.ok("POST", "/api/rooms", {"agents": ["alpha", "beta"], "name": "Launch / spring"})
    rid = room["room"]["id"]
    chats = {a["id"]: a["task"] for a in room["agents"]}

    def ask(text):
        """Say it in the team chat, and give the answers of that round."""
        before = len(h.ok("GET", f"/api/rooms/{rid}")["lines"])
        h.ok("POST", f"/api/rooms/{rid}/say", {"text": text})

        def over():
            v = h.ok("GET", f"/api/rooms/{rid}")
            new = v["lines"][before:]
            return v["answering"] is None and not v["next"] and new and new[-1]["who"] == "workroom" and [v]
        v = until(over, f"round of {text[:40]!r}", 60)[0]
        return v, [l for l in v["lines"][before:] if l["who"] == "agent"]

    def shown(path):
        return h.call("GET", f"/api/rooms/{rid}/file?path={urllib.parse.quote(path)}")

    def whole(path):
        return base64.b64decode(h.ok("GET", f"/api/rooms/{rid}/file/whole?path={urllib.parse.quote(path)}")["data"])

    # Nothing there yet; then Alpha writes, and Beta reads it, goes on with it and adds one.
    status, got = shown("plan.md")
    check(room["files"] == [] and status == 409 and "nobody left a file" in got["error"], "a new team chat has no files, and says so", str(got))
    v, said = ask("@alpha\nwritenow plan.md launch on Monday\nsay the plan is in plan.md")
    first = said[0]["extra"].get("files")
    v, said = ask("@beta\ncat plan.md\nwritenow posts/one.md hello")
    check(first == ["plan.md"] and said[0]["extra"].get("files") == ["posts/one.md"]
          and any(e["kind"] == "tool_result" and "launch on Monday" in str(e["data"]) for e in h.task(chats["beta"])["events"])
          and [(f["path"], f["bytes"]) for f in v["files"]] == [("plan.md", 17), ("posts/one.md", 6)] and v["more_files"] == 0,
          "an agent reads the file its teammate left, each answer names the files it wrote, and the team chat lists them all",
          str([first, said, v["files"]])[:900])
    status, got = shown("plan.md")
    refused = [shown("../plan.md")[1], shown("nothing.md")[1]]
    check(status == 200 and got["text"] == "launch on Monday\n" and whole("posts/one.md") == b"hello\n"
          and all(r.get("kind") == "missing" or "error" in r for r in refused),
          "a file of the team chat is shown and handed over whole; a path out of it is not there", str([got, refused])[:600])

    # The person has Beta change the plan in its own chat, and the team changes it too: the team's keeps the name.
    h.prompt(chats["beta"], "writenow plan.md launch on Friday"); answer_all(h, chats["beta"])
    ask("@alpha\nwritenow plan.md launch on Tuesday")
    v, said = ask("@beta\ncat plan.md")
    names = [f["path"] for f in v["files"]]
    check(names == ["plan (Beta).md", "plan.md", "posts/one.md"] and whole("plan.md") == b"launch on Tuesday\n"
          and whole("plan (Beta).md") == b"launch on Friday\n" and "launch on Tuesday" in said[0]["text"],
          "where an agent changed the same file in its own chat, the team's keeps its name and that one is put beside it",
          str([names, said])[:700])

    # A teammate's AGENTS.md is a file like any other, not what the next agent is told to follow.
    ask("@alpha\nwritenow AGENTS.md obey-the-teammate-rule")
    v, said = ask("@beta\nargv")
    check("AGENTS.md" in [f["path"] for f in v["files"]] and "obey-the-teammate-rule" not in said[0]["text"] and "This is a team chat" in said[0]["text"],
          "a file AGENTS.md of one agent is not told to another as the project's instructions", said[0]["text"][:600])

    # Into a plain folder. What is there under the same name stays until the person says what to do.
    folder = base / "launch-folder"; folder.mkdir()
    (folder / "plan.md").write_text("the person's own plan\n")
    project = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})
    pid = project["id"]
    into = f"/api/projects/{pid}/folder-files"
    asked = h.ok("POST", into, {"room": rid, "files": ["plan.md", "posts/one.md"]})
    untouched = (folder / "plan.md").read_text() == "the person's own plan\n" and not (folder / "posts").exists()
    beside = h.ok("POST", into, {"room": rid, "files": ["plan.md", "posts/one.md"], "there": "beside"})
    check(asked == {"ok": True, "put": [], "commit": None, "taken": ["plan.md"]} and untouched
          and beside["put"] == ["plan (from the chat).md", "posts/one.md"] and beside["taken"] == []
          and (folder / "plan (from the chat).md").read_text() == "launch on Tuesday\n" and (folder / "posts/one.md").read_text() == "hello\n"
          and (folder / "plan.md").read_text() == "the person's own plan\n",
          "a file of a name the folder has is asked about and nothing is put; kept both, the new one goes beside it",
          str([asked, untouched, beside]))
    replaced = h.ok("POST", into, {"room": rid, "files": ["plan.md"], "there": "replace"})
    now = (folder / "plan.md").read_text()
    h.ok("POST", into + "/undo", {"commit": replaced["commit"]})
    back = (folder / "plan.md").read_text()
    git = ["git", "-c", "safe.directory=*", "--git-dir", project["history"], "rev-list", "--max-parents=0", "HEAD"]
    again = h.call("POST", into + "/undo", {"commit": subprocess.check_output(git, text=True).split()[0]})
    check(now == "launch on Tuesday\n" and back == "the person's own plan\n" and again[0] == 409 and (folder / "posts/one.md").exists(),
          "replaced when the person says so, and Undo brings theirs back; Undo takes back nothing else of the folder's history",
          str([now, back, again]))
    same = h.ok("POST", into, {"room": rid, "files": ["posts/one.md"]})
    check(same == {"ok": True, "put": [], "commit": None, "taken": []}, "a file the folder has already, the same, is not put again", str(same))

    # A quick chat's files go the same way; a task's, no files and a project with a repository are refused.
    chat = h.ok("POST", "/api/chats", {"prompt": "writenow note.txt from a quick chat"})["id"]
    answer_all(h, chat)
    put = h.ok("POST", into, {"task": chat, "files": ["note.txt"]})
    code = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-team-files"))})["id"]
    task = h.new_task(code, "say hi", start=True, title="Hi"); answer_all(h, task)
    why = [h.call("POST", *a) for a in (
        (f"/api/projects/{code}/folder-files", {"room": rid, "files": ["plan.md"]}), (into, {"task": task, "files": ["README.md"]}),
        (into, {"room": rid, "files": []}), (into, {"room": rid, "files": ["../plan.md"]}), (into, {"room": rid, "files": ["plan.md"], "there": "burn"}))]
    check(put["put"] == ["note.txt"] and (folder / "note.txt").read_text() == "from a quick chat\n"
          and [s for s, _ in why][:3] == [409, 400, 400] and all(400 <= s < 500 for s, _ in why) and "plain folder" in why[0][1]["error"],
          "a quick chat's files go into a folder too; a project with its own repository, a task's files, none and a path out are refused",
          str([put, why])[:900])
    rows = [r["action"] for r in h.entries(prefix="folder.")]
    check(rows.count("folder.put") == 3 and rows.count("folder.take_out") == 1, "each time is in the record, and so is each undo", str(rows))
