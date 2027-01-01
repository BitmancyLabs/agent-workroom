"""The flow check's `team_files` part, in a Workroom of its own: `flow.py WORKROOM --only team_files` runs it alone.
What the parts share is in flowlib.py."""
import base64
import concurrent.futures
import pathlib
import subprocess
import urllib.parse
from flowlib import answer_all, check, new_repo, until, Workroom


# fits: crates/workroom/src/engine/chat_files.rs crates/workroom/src/engine/work_file.rs crates/worktree/src/sharing.rs
# seconds: 55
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

    # What agent programs take as instructions or settings by themselves stays with the agent that wrote it.
    # (Written in its own chat: what is said in the team chat is told to the next one, and the stand-in agent does it too.)
    h.prompt(chats["alpha"], "writenow AGENTS.md obey-the-teammate-rule\nwritenow .mcp.json {}\nwritenow .agents/mcp_config.json {}")
    answer_all(h, chats["alpha"]); ask("@alpha\nsay settings are written")
    v, said = ask("@beta\ncat .mcp.json\ncat .agents/mcp_config.json\ncat AGENTS.md\nargv")
    folders = {a: pathlib.Path(h.task(t)["task"]["worktree"]) for a, t in chats.items()}
    check([f["path"] for f in v["files"]] == ["plan (Beta).md", "plan.md", "posts/one.md"] and "obey-the-teammate-rule" not in said[0]["text"]
          and "one of the agents of a team chat" in said[0]["text"]
          and not any((folders["beta"] / f).exists() for f in ("AGENTS.md", ".mcp.json", ".agents")) and (folders["alpha"] / ".mcp.json").exists(),
          "settings and instructions that one agent writes stay with it: the next one's program finds none of them", str([v["files"], [(f, a, (d / f).exists()) for a, d in folders.items() for f in ("AGENTS.md", ".mcp.json", ".agents")]])[:900])

    # A hand-over that cannot be made, and a turn that is stopped, lose nothing of the team's.
    git_folder = subprocess.check_output(["git", "-c", "safe.directory=*", "-C", folders["beta"], "rev-parse", "--absolute-git-dir"], text=True).strip()
    lock = pathlib.Path(git_folder) / "index.lock"
    ask("@alpha\nwritenow contract.md signed")
    lock.write_text("")
    v, said = ask("@beta\nsay nothing to add")
    lines = [l["text"] for l in v["lines"]]
    lock.unlink()
    check(whole("contract.md") == b"signed\n" and any("answers without the team's newest files" in x for x in lines) and not any(str(base) in x for x in lines if "team's" in x or "handed" in x),
          "an agent that cannot get the team's files answers without them, the team chat says so, and the team keeps its files", str(lines[-4:]))
    h.ok("POST", f"/api/rooms/{rid}/say", {"text": "@alpha\nwritenow half.md begun\nsleep 30"})
    until(lambda: any("half.md" in str(e["data"]) and e["kind"] == "tool_result" for e in h.task(chats["alpha"])["events"]), "half.md written", 20)
    h.ok("POST", f"/api/rooms/{rid}/stop")
    until(lambda: "half.md" in [f["path"] for f in h.ok("GET", f"/api/rooms/{rid}")["files"]], "the stopped turn's file", 20)
    v, said = ask("@beta\ncat half.md\ncat contract.md")
    check("signed" in said[0]["text"] and any("begun" in str(e["data"]) for e in h.task(chats["beta"])["events"]),
          "what an agent wrote before a Stop is the team's, and the next one finds it", str(said)[:400])

    # An answer that Workroom starts again after a lost sign-in is the agent's answer all the same, with its files.
    v, said = ask("@alpha\nauthfail\nwritenow retried.md again")
    check("retried.md" in [f["path"] for f in v["files"]] and said and said[-1]["extra"].get("files") == ["retried.md"],
          "the files of an answer that was started again are the team's, and named under it", str([v["lines"][-4:], v["files"]])[:900])

    # Into a plain folder. What is there under the same name stays until the person says what to do.
    folder = base / "launch-folder"; folder.mkdir()
    (folder / "plan.md").write_text("the person's own plan\n")
    project = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})
    pid = project["id"]
    into = f"/api/projects/{pid}/folder-files"
    asked = h.ok("POST", into, {"room": rid, "files": ["plan.md", "posts/one.md"]})
    untouched = (folder / "plan.md").read_text() == "the person's own plan\n" and not (folder / "posts").exists()
    beside = h.ok("POST", into, {"room": rid, "files": ["plan.md", "posts/one.md"], "there": "beside", "asked": ["plan.md"]})
    check(asked == {"ok": True, "put": [], "commit": None, "taken": ["plan.md"]} and untouched
          and beside["put"] == ["plan (from the chat).md", "posts/one.md"] and beside["taken"] == []
          and (folder / "plan (from the chat).md").read_text() == "launch on Tuesday\n" and (folder / "posts/one.md").read_text() == "hello\n"
          and (folder / "plan.md").read_text() == "the person's own plan\n",
          "a file of a name the folder has is asked about and nothing is put; kept both, the new one goes beside it",
          str([asked, untouched, beside]))
    replaced = h.ok("POST", into, {"room": rid, "files": ["plan.md"], "there": "replace", "asked": ["plan.md"]})
    now = (folder / "plan.md").read_text()
    h.ok("POST", into + "/undo", {"commit": replaced["commit"]})
    back = (folder / "plan.md").read_text()
    git = ["git", "-c", "safe.directory=*", "--git-dir", project["history"], "rev-list", "--max-parents=0", "HEAD"]
    again = h.call("POST", into + "/undo", {"commit": subprocess.check_output(git, text=True).split()[0]})
    check(now == "launch on Tuesday\n" and back == "the person's own plan\n" and again[0] == 409 and (folder / "posts/one.md").exists(),
          "replaced when the person says so, and Undo brings theirs back; Undo takes back nothing else of the folder's history",
          str([now, back, again]))
    # Asked about one file, "replace" is no yes for another that is in the folder by then. What goes in is what was looked at.
    seen = h.ok("GET", f"/api/rooms/{rid}")["files_at"]
    (folder / "contract.md").write_text("the person's own\n")
    both = h.ok("POST", into, {"room": rid, "files": ["plan.md", "contract.md"], "there": "replace", "asked": ["plan.md"]})
    ask("@alpha\nwritenow posts/two.md first\n"); looked = h.ok("GET", f"/api/rooms/{rid}")["files_at"]
    ask("@alpha\nwritenow posts/two.md second\n")
    h.ok("POST", into, {"room": rid, "head": looked, "files": ["posts/two.md"]})
    old = h.call("POST", into, {"room": rid, "head": "0" * 40, "files": ["posts/two.md"]})
    check(both["taken"] == ["contract.md", "plan.md"] and (folder / "contract.md").read_text() == "the person's own\n" and seen != looked
          and (folder / "posts/two.md").read_text() == "first\n" and old[0] == 409,
          "a file the person was not asked about is asked about too, and what goes in is what they looked at", str([both, old]))

    # Many at once, as from two windows: each is whole, or says it is not there.
    def put_one(n):
        return n, h.call("POST", into, {"room": rid, "head": looked, "files": ["posts/one.md", "plan.md"], "there": "beside", "asked": ["posts/one.md", "plan.md"]})
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        many = list(pool.map(put_one, range(6)))
    check(all(st == 200 and all((folder / f).is_file() for f in got["put"]) for _, (st, got) in many), "several puts at once all arrive", str(many)[:600])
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
    check(rows.count("folder.put") == 10 and rows.count("folder.take_out") == 1, "each time is in the record, and so is each undo", str(rows))
