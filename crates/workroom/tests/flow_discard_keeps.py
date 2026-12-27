"""The flow check's parts about what a Discard does with work that is not committed yet, each in a Workroom of its own:
`flow.py WORKROOM --only discard_keeps` runs the first alone. They share the class of flow_told_to_combine.py, and what is
in flowlib.py."""
import base64, json, pathlib, re, signal, sqlite3
from flow_agent_pause import notes, working
from flow_documents import BOTH, DATE, Desk, GIT_WORDS, PRICE, put, START
from flow_said_not_lost import piece
from flow_told_to_combine import Combining, FILES, WHOLE
from flowlib import check, git, idle, new_repo, record_of, rested, says

PLAIN = "Task discarded. Its worktree is removed; the branch {0} stays in the project (git branch -D {0} removes it)."
BACK = "Reopened. The worktree is back on {}, with the work it had when the task was discarded."


def lies_in(copy):
    """Every file in a copy, as its bytes."""
    return {str(f.relative_to(copy)): f.read_bytes() for f in copy.rglob("*") if f.is_file() and f.name != ".git"}


def heard(v):
    """What the agent last said it was told, with what Workroom put before the message."""
    return [x for x in says(v) if x.startswith("told: ")][-1]


def kept(repo):
    return git(repo, "for-each-ref", "--format=%(refname:short)", "refs/heads/kept/").split()


def line_of(h, t):
    """What the conversation says of the Discard."""
    return [e for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("text", "").startswith("Task discarded.")][-1]


def got(h, t):
    """Each file that line offers, by the words of its link."""
    line = line_of(h, t)
    fetch = lambda n: base64.b64decode(h.ok("GET", f"/api/tasks/{t}/version?note={line['id']}&n={n}")["data"])
    return {g["says"]: fetch(n) for n, g in enumerate(line["data"].get("get") or [])}


def saved_whole(w, t, repo, copy, branch, files, what, within=""):
    """Discard the task: all that lies in `copy` is where the conversation says, and the task's branch is as it was."""
    h, lay, head = w.h, lies_in(copy), git(repo, "rev-parse", branch).strip()
    h.ok("POST", f"/api/tasks/{t}/discard")
    text = line_of(h, t)["data"]["text"]
    said = re.search(r"saved beside it, on the branch (kept/\S+?)" + re.escape(within) + r"\. ", text)
    at = said and said[1]
    names = git(repo, "ls-tree", "-r", "--name-only", at).split("\n")[:-1] if at else []
    # A document is no text: its bytes are looked at below, through its link.
    show = {name: git(repo, "show", f"{at}:{name}").encode() for name in names if not name.endswith(".docx")}
    check(at and not copy.exists() and set(names) == set(lay) and all(lay[n] == data for n, data in show.items()),
          f"{what}: discarded, every file as it lay there is on the branch the conversation names", json.dumps([text, names, sorted(lay)]))
    links = got(h, t)
    check({says: lay.get(says[4:].removesuffix(within)) for says in links} == links and {f"Get {f}{within}" for f in files} <= set(links),
          f"{what}: and each file of the task's can be got from the conversation", json.dumps([text, sorted(links)]))
    entry = [b for b in record_of(h, t, "task.discard")[-1].get("saved_beside", []) if b["branch"] == at]
    message, parents = git(repo, "log", "-1", "--format=%B", at), git(repo, "log", "-1", "--format=%P", at).split()
    open_ = entry and entry[0]["not_combined"]
    check(open_ and all(f in message and f in text for f in open_) and parents == [head] and git(repo, "rev-parse", branch).strip() == head,
          f"{what}: it is one commit on the branch's last, which stays, and names the files not combined, as the record does", json.dumps([entry, message, parents, head]))
    return at, open_


# fits: crates/workroom/src/engine/discard_keeps.rs crates/workroom/src/engine/tasks.rs crates/worktree/src/aside.rs
# seconds: 60
def discard_keeps(base, others):
    """Discarded while two versions of a file are not combined, a task loses nothing that lay in its copies: it is saved
    beside its branch, the conversation and the record say where, and the task can be taken up again."""
    w = Combining(base, others, "dk")
    h = w.h
    branch_of = lambda t: h.task(t)["task"]["branch"]

    def marks_left():
        t = w.left_open()
        w.rerun(t, "writenow o.txt more")
        copy, branch = w.copy(t), branch_of(t)
        # What goes into no commit: a sign-in token, what the project ignores, and what a tool built.
        token = "sk-ant-" + "oat01-" + "Zz9_" * 10
        never = {"leak.txt": token, "own.log": "ignored", "__pycache__/m.cpython-311.pyc": "built"}
        lay = lies_in(copy)
        (copy / "__pycache__").mkdir()
        for name, text in never.items():
            (copy / name).write_text(text)
        (w.repo / ".git" / "info" / "exclude").write_text("*.log\n")
        git(w.repo, "branch", "kept/" + branch.split("/")[-1] + "-0000000", "main")
        head = w.head(t)
        h.ok("POST", f"/api/tasks/{t}/discard")
        at = re.search(r"on the branch (kept/\S+)\. ", line_of(h, t)["data"]["text"])[1]
        names = git(w.repo, "ls-tree", "-r", "--name-only", at).split()
        check(set(names) == set(lay) and all(git(w.repo, "show", f"{at}:{n}").encode() == lay[n] for n in names) and b"<<<<<<<" in lay["a.txt"],
              "marks left and another file: all of it is on the branch the conversation names, and nothing that goes into no commit", json.dumps([names, sorted(lay)]))
        check(git(w.repo, "rev-parse", branch).strip() == head and "<<<<<<<" not in git(w.repo, "show", f"{branch}:a.txt"), "the task's branch has no marks")
        h.prompt(t, f"told\nhelper git show {at}:o.txt\nwritenow again.txt on")
        v = h.wait(t, rested)
        back = [n for n in notes(v) if n.startswith("Reopened.")][-1]
        prompt = heard(v)
        check(v["turns"][-1]["state"] == "done" and w.open(t) is None and b"<<<<<<<" not in b"".join(lies_in(w.copy(t)).values()) and not (w.copy(t) / "o.txt").exists(),
              "taken up again, its agent does a turn on the branch, with no marks and no merge under way", json.dumps(v["turns"][-1])[:900])
        check(at in back and "0000000" not in back + prompt and "with the work it had" not in back, "the person is told what lies beside it, by what the Discard wrote down", back)
        check(f"the branch {at} holds work that was not combined and has files with marks in them" in prompt and "only what you are asked for" in prompt, "and so is the agent", prompt[-900:])
        check(any(x.startswith("a helper said: ") and "more" in x for x in says(v)), "which can read it there", str(says(v)[-3:]))
    piece("marks left", marks_left)

    def many_files():
        t = w.left_open()
        w.rerun(t, WHOLE)
        copy = w.copy(t)
        check({n: (copy / n).read_text() for n in FILES} == FILES, "an agent that was not told wrote both files whole")
        saved_whole(w, t, w.repo, copy, branch_of(t), FILES, "files written whole")
        t = w.left_open()
        copy = w.copy(t)
        for n in range(25):
            (copy / f"n{n:02}.txt").write_text(f"{n}\n")
        (copy / "README.md").unlink()
        at, _ = saved_whole(w, t, w.repo, copy, branch_of(t), ["a.txt", "c.txt"], "more than twenty files")
        text = line_of(h, t)["data"]["text"]
        check(len(got(h, t)) == 20 and "You can get 20 of its 27 files here; all are on that branch." in text and "Removed: README.md." in text,
              "twenty can be got, the rest is counted, and a removed file is named", text)
    piece("files written whole", many_files)

    def document():
        t = w.left_open(mine={"a.txt": "writenow a.txt task", "offer.docx": put("offer.docx", PRICE)}, theirs={"a.txt": b"project\n", "offer.docx": DATE})
        w.rerun(t, put("offer.docx", BOTH))
        _, open_ = saved_whole(w, t, w.repo, w.copy(t), branch_of(t), ["a.txt", "offer.docx"], "a document with two versions")
        check(open_ == ["a.txt", "offer.docx"] and got(h, t)["Get offer.docx"] == BOTH, "the document is as the agent left it")
    piece("a document", document)

    def other_project():
        repo = new_repo(base / "repo-dk-login")
        (repo / "b.txt").write_text("start\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "start")
        login = h.ok("POST", "/api/projects", {"path": str(repo), "name": "login"})["id"]
        app = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-dk-app")), "name": "app"})["id"]
        h.ok("POST", f"/api/projects/{app}/together", {"projects": [login]})
        w.does("writenow ../more/login/b.txt task")
        t = h.new_task(app, "Work.", title="In two projects", workflow="combines", also=[login])
        h.move(t, "write"); h.wait(t, lambda v: rested(v) and v["task"]["step"] == "rest")
        (repo / "b.txt").write_text("project\n"); git(repo, "commit", "-q", "-a", "-m", "newer")
        w.update(t)
        w.rerun(t, "writenow ../more/login/b.txt whole b\nwritenow ../more/login/o.txt more")
        with sqlite3.connect(f"file:{pathlib.Path(h.home) / 'workroom.db'}?mode=ro", uri=True) as db:
            copy, branch = db.execute("SELECT worktree, branch FROM tasks WHERE part_of = ?", (t,)).fetchone()
        copy = pathlib.Path(copy)
        assert w.open(t, copy) == ["b.txt"], w.open(t, copy)
        # One that can't be saved holds the whole Discard back.
        lay, own = lies_in(copy), w.copy(t)
        with Shut(repo):
            status, said = h.call("POST", f"/api/tasks/{t}/discard")
        check(status == 409 and "nothing was discarded: the work not saved yet in login could not be saved" in said["error"] and own.exists()
              and lies_in(copy) == lay and w.open(t, copy) == ["b.txt"] and h.task(t)["task"]["state"] != "discarded" and not kept(repo),
              "what can't be saved in another project leaves the task and both copies as they were", json.dumps(said))
        at, _ = saved_whole(w, t, repo, copy, branch, ["b.txt", "o.txt"], "another project's copy", " in login")
        h.prompt(t, "told")
        v = h.wait(t, rested)
        check(f"the branch {at} in ../more/login holds" in heard(v) and w.open(t, copy) is None and (copy / "b.txt").read_text() == "task\n",
              "taken up again, the agent is told where it lies there", heard(v)[-900:])
    piece("another project's copy", other_project)

    def as_before():
        t = w.behind()
        (w.copy(t) / "by-hand.txt").write_text("mine\n")
        copy, branch = w.copy(t), branch_of(t)
        h.ok("POST", f"/api/tasks/{t}/discard")
        check(line_of(h, t)["data"] == {"text": PLAIN.format(branch)} and git(w.repo, "show", f"{branch}:by-hand.txt") == "mine\n" and not kept(w.repo) and not copy.exists()
              and "saved_beside" not in record_of(h, t, "task.discard")[-1], "with no update under way a Discard is as it was: the work is on the branch", str(line_of(h, t)["data"]))
        h.prompt(t, "told"); v = h.wait(t, rested)
        check(BACK.format(branch) in notes(v), "and so are the words when it is taken up again", str(notes(v)[-4:]))
        head = w.head(t)
        h.ok("POST", f"/api/tasks/{t}/discard")
        check(line_of(h, t)["data"] == {"text": PLAIN.format(branch)} and git(w.repo, "rev-parse", branch).strip() == head and not kept(w.repo), "with nothing uncommitted too")
        t = h.new_task(w.p, "say hi", title="Never started")
        h.ok("POST", f"/api/tasks/{t}/discard")
        check(line_of(h, t)["data"] == {"text": "Task discarded."}, "and for a task that never had a copy", str(line_of(h, t)["data"]))
    piece("a Discard as before", as_before)
    h.kill(signal.SIGTERM)


class Shut:
    """While it holds, nothing can be saved in a repository."""
    def __init__(self, repo):
        self.top = repo / ".git" / "objects"

    def mode(self, to):
        for d in [self.top, *(d for d in self.top.rglob("*") if d.is_dir())]:
            d.chmod(to)

    def __enter__(self):
        self.mode(0o500)

    def __exit__(self, *_):
        self.mode(0o755)


# fits: crates/workroom/src/engine/discard_keeps.rs crates/workroom/src/engine/tasks.rs
# seconds: 25
def discard_keeps_or_refuses(base, others):
    """Where the work can't be saved, a Discard says why and lets nothing go. In a folder kept without git the files are
    got from the conversation, in words that name no git."""
    w = Combining(base, others, "dr")
    h = w.h

    def refused():
        t = w.behind(more="\noncombine waitfor go", workflow=False)
        h.ok("POST", f"/api/tasks/{t}/update")
        h.wait(t, working)
        h.prompt(t, "say later")
        h.go(t)
        v = h.wait(t, idle)
        assert w.open(t) == ["a.txt", "c.txt"] and v["queued"], json.dumps([w.open(t), v["queued"]])
        copy = w.copy(t)
        (copy / "o.txt").write_text("more\n")
        look = lambda: [lies_in(copy), w.open(t), w.head(t), kept(w.repo), *((x := h.task(t))[k] for k in ("queued", "turns")), x["task"]["state"], len(x["events"])]
        was = look()
        with Shut(w.repo):
            status, said = h.call("POST", f"/api/tasks/{t}/discard")
            check(status == 409 and "nothing was discarded: the work not saved yet could not be saved: " in said["error"] and "ermission" in said["error"] and str(copy) in said["error"], "a Discard that can't save the work says why, and where the folder is", json.dumps(said))
            check(look() == was and not record_of(h, t, "task.discard"), "and the copy, the merge, the branch, the message that waits and the task are as they were", json.dumps(look()[1:], default=str)[:900])
            h.kill(signal.SIGTERM); h.env["WORKROOM_TEST_FREE_BYTES"] = "0"; h.start()
            status, said = h.call("POST", f"/api/tasks/{t}/discard")
            check(status == 409 and "there is no room left on the disk" in said["error"] and str(copy) in said["error"] and w.open(t) == ["a.txt", "c.txt"], "on a full disk it says that room is missing", json.dumps(said))
        h.ok("POST", f"/api/tasks/{t}/discard")
        check(kept(w.repo) and not copy.exists(), "once it can be saved, the Discard goes through", str(kept(w.repo)))
        t = w.behind(workflow=False)
        with Shut(w.repo):
            status, said = h.call("POST", f"/api/tasks/{t}/discard")
        check(status == 200, "with nothing uncommitted a full disk is no hindrance", json.dumps(said))
    piece("work that can't be saved", refused)

    def broken():
        t = w.behind(workflow=False)
        copy = w.copy(t)
        (copy / ".git").unlink()
        lay = lies_in(copy)
        h.ok("POST", f"/api/tasks/{t}/discard")
        aside = [pathlib.Path(e["data"]["set_aside"]) for e in h.task(t)["events"] if e["data"].get("set_aside")]
        check(not copy.exists() and h.task(t)["task"]["state"] == "discarded" and len(aside) == 1 and lies_in(aside[0]) == lay,
              "a copy that git can't read any more holds no Discard back, and is set aside with its files", str(aside))
    piece("a broken copy", broken)
    h.kill(signal.SIGTERM)

    def without_git():
        d = Desk(base, others, "dr-plain")
        folder, p = d.project({"offer.docx": START}, True)
        t = d.behind(p, [put("offer.docx", PRICE)], [put("offer.docx", DATE)])
        v = d.update(t)
        copy = pathlib.Path(v["task"]["worktree"])
        d.h.prompt(t, "writenow notes.txt mine"); d.h.wait(t, idle)
        lay, branch = lies_in(copy), v["task"]["branch"]
        d.h.ok("POST", f"/api/tasks/{t}/discard")
        text = line_of(d.h, t)["data"]["text"]
        added = text.removeprefix(PLAIN.format(branch))
        check(added != text and "saved with the project" in added and "Two versions: offer.docx." in added and "agent can bring them back" in added and not any(x in added.lower() for x in GIT_WORDS),
              "in a folder kept without git the added words name no git", text)
        check(got(d.h, t) == {f"Get {n}": lay[n] for n in ("notes.txt", "offer.docx")} and not (folder / "notes.txt").exists(), "each file can be got as it lay there", str(sorted(got(d.h, t))))
        at = record_of(d.h, t, "task.discard")[-1]["saved_beside"][0]["branch"]
        d.h.prompt(t, f"told\nhelper git show {at}:notes.txt"); v = d.h.wait(t, idle)
        back = [n for n in notes(v) if n.startswith("Reopened.")][-1]
        check(back.endswith("Unfinished work is saved with the project.") and at in heard(v) and any("a helper said: mine" in x for x in says(v)),
              "taken up again, the person is told so and the agent can bring them back", str([back, says(v)[-2:]]))
        d.h.kill(signal.SIGTERM)
    piece("a folder without git", without_git)
