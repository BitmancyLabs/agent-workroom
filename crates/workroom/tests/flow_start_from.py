"""The flow check's `start_from` part, in Workrooms of its own: `flow.py WORKROOM --only start_from` runs it alone.
What the parts share is in flowlib.py."""
import base64, json, pathlib
from flowlib import check, idle, new_repo, record_of, says, Workroom


def messages(view):
    """The person's messages in a task, by the number of their event."""
    return [e["id"] for e in view["events"] if e["kind"] == "prompt" and e["data"]["by"] == "person"]


def form(h, task, message):
    """What the New task form opens with for a task that begins before `message`."""
    return h.ok("GET", f"/api/tasks/{task}/from/{message}")


def begin(h, task, message, prompt, start=True, **more):
    """Fill the form in as the person does, and give the new task's number."""
    f = form(h, task, message)
    return h.new_task(f["project"], prompt, title=more.pop("title", f["title"] or "Another way"), start=start,
                      **{"from": {"task": task, "message": message}, "attachments": f["files"], **more})


def refused(h, task, message, **more):
    """How a task from that message is refused, asked for without the form."""
    status, said = h.call("POST", "/api/tasks", {"project_id": h.task(task)["task"]["project_id"], "title": "No", "prompt": "say no",
                                                 "from": {"task": task, "message": message}, **more})
    return f"{status} {said.get('error', '')}"


def work(h, view):
    return pathlib.Path(h.home) / "sessions" / f"s{view['sessions'][0]['id']}" / "work"


def conversations(h, view):
    return list((pathlib.Path(h.home) / "login" / f"s{view['sessions'][0]['id']}" / "projects").glob("*/*.jsonl"))


def there(view):
    """The files in a task's worktree, without the project's README."""
    return {p.name: p.read_text().strip() for p in pathlib.Path(view["task"]["worktree"]).iterdir() if p.is_file() and p.name not in ("README.md", ".git")}


def done(h, task):
    """Wait until the task's turn is over. The task says `idle` a moment before what follows a turn has begun, and until
    then Workroom refuses what would change its copy, since it is at work: its status waits for that too."""
    h.wait(task, lambda v: idle(v) and v["turns"])
    h.ok("GET", f"/api/tasks/{task}/status?wait=20")
    return h.task(task)


def then(h, task, text, **more):
    h.prompt(task, text, **more)
    return done(h, task)


def told(view, turn=-1):
    """What the agent said it was told ahead of its message, in one of the turns that asked for it."""
    return [s for s in says(view) if s.startswith("told: ")][turn]


# seconds: 30
def start_from(base, others):
    """A new task from an earlier message of another: with the files and the conversation as they were before it, in a copy
    of the conversation that knows nothing of what came after. The first task stays as it is, and both can be finished."""
    h = Workroom(base / "h-start-from").start(); others.append(h)
    repo = new_repo(base / "repo-start-from")
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    notes = {"name": "notes.txt", "text": "the notes of the first message\n"}
    sheet = {"name": "sheet.bin", "type": "application/octet-stream", "data": base64.b64encode(b"\x00\x01sheet").decode()}
    t = h.new_task(project, "say the word is blue\nwritenow one.txt first\ncost 0.5", title="Paint the fence", start=True, attachments=[notes])
    done(h, t)
    then(h, t, "say the word is red\nwritenow one.txt second\nwritenow two.txt second", attachments=[{**notes, "text": "the notes of the second\n"}, sheet])
    then(h, t, "say nothing changed here")
    then(h, t, "fail")
    v = then(h, t, "say the last\nwritenow last.txt last")
    said = messages(v)
    files, talk, events = there(v), [c.read_text() for c in conversations(h, v)], [e["id"] for e in v["events"]]
    check(len(said) == 5 and sorted(files) == ["last.txt", "one.txt", "two.txt"], "a task with five messages", f"{said} {files}")

    # What the form says.
    f = form(h, t, said[0])
    check(f["title"] == "Paint the fence" and f["prompt"].startswith("say the word is blue") and f["conversation"] is None
          and f["told"]["from"] == "Goes on from before your first message in Paint the fence." and f["files"] == [notes] and f["gone"] == [],
          "from the first message the form opens with the task as it was asked for", json.dumps(f))
    f = form(h, t, said[1])
    copy = f["conversation"]["copy"]
    check(f["title"] == "" and f["told"]["from"] == "Goes on from before your second message in Paint the fence." and f["told"]["into"] is None
          and "stays done" in f["told"]["outside"] and "a note its agent saved" in f["told"]["outside"] and copy["kind"] == f["kind"] and "copy of the conversation" in copy["said"]
          and copy["again"] == "The task worked a few minutes ago, so most of it is cheap to read again.", "from a later one it says where it goes on from, and how", json.dumps(f))
    check(f["files"] == [{**notes, "text": "the notes of the second\n"}, sheet], "with the files of that message, also where an earlier one had the same name", json.dumps(f["files"]))

    # Before the second message, another way.
    a = begin(h, t, said[1], "told\nargv\nenv CLAUDE_CONFIG_DIR\nwritenow three.txt third", title="In green")
    va = done(h, a)
    words = "\n".join(says(va))
    check("turn 2 of this conversation (resumed)" in words and "--fork-session" in words, "its agent goes on in a copy of the conversation, cut before that message", words)
    check(there(va) == {"one.txt": "first", "three.txt": "third"}, "with the files as they were before it", str(there(va)))
    first = told(va)
    check('titled "In green"' in first and 'titled "Paint the fence"' in first and str(work(h, va)) in first and str(work(h, v)) in first
          and "does not hold here" in first, "and is told that this is another task, in a folder of its own", first)
    copied = "".join(c.read_text() for c in conversations(h, va))
    check("last" not in copied and "red" not in copied, "nothing of what came later is in the copy", copied[-600:])
    check(round(va["turns"][0]["cost_usd"], 4) == 0.001, "what the conversation had cost before is not counted again", str(va["turns"][0]["cost_usd"]))
    kept = {p.name: p.read_text() for p in (work(h, va) / ".workroom" / "attachments").iterdir() if p.suffix == ".txt"}
    check("the notes of the first message\n" in kept.values(), "the files of earlier messages are there too", str(kept))

    # The one it came from.
    now = h.task(t)
    new = [e for e in now["events"] if e["id"] not in events]
    check(there(now) == files and [c.read_text() for c in conversations(h, now)] == talk and [e["kind"] for e in new] == ["note"]
          and "You began a new task from before your second message here: In green." in new[0]["data"]["text"] and new[0]["data"]["begun"]["task"] == a,
          "the first task has its files and its conversation as before, and one line that says where the new one is", json.dumps(new))
    back = next(e["data"] for e in va["events"] if e["kind"] == "note" and e["data"].get("begun_from"))
    check(back["text"] == "Goes on from before your second message in Paint the fence." and back["begun_from"]["task"] == t, "as the new one says where it came from", json.dumps(back))
    links = [[x["as"] for x in h.ok("GET", f"/api/tasks/{x}/links")["links"]] for x in (t, a)]
    check(links == [["gone_on_in"], ["goes_on"]], "they are linked", str(links))
    made = record_of(h, a, "task.create")[0]["from"]
    check(made["task"] == t and made["message"] == said[1], "and the record says it", str(made))

    # It goes on as any task does.
    va = then(h, a, "argv\ntold")
    words = "\n".join(says(va)[-4:])
    check("turn 3 of this conversation (resumed)" in words and "--fork-session" not in words and "Paint the fence" not in told(va), "the next message goes on in its own conversation", words)

    # From the last message, and from one after a turn that changed nothing and one that failed.
    b = begin(h, t, said[4], "say from the last", start=False)
    check(h.task(b)["task"]["state"] == "new", "it can be made and started later")
    h.ok("POST", f"/api/tasks/{b}/start")
    vb = done(h, b)
    check(there(vb) == {"one.txt": "second", "two.txt": "second"} and "turn 5 of this conversation (resumed)" in "\n".join(says(vb)), "from the last message", f"{there(vb)} {says(vb)}")
    c = done(h, begin(h, t, said[3], "say from the failed one"))
    check(there(c) == {"one.txt": "second", "two.txt": "second"} and "turn 4 of this conversation (resumed)" in "\n".join(says(c)), "from the message of a turn that failed", f"{there(c)} {says(c)}")

    # From the first: the task anew.
    d = done(h, begin(h, t, said[0], "told\nargv\nsay anew"))
    words = "\n".join(says(d))
    check("turn 1 of this conversation" in words and "--resume" not in words and "Paint the fence" not in told(d) and there(d) == {},
          "from the first message the task begins anew, and is told of no other", words)

    # A message that went into a running turn: before that turn, which the form says.
    h.prompt(t, "say at work\nwritenow four.txt four\nwaitfor go\nwritenow four.txt more\nwaitfor go")
    h.wait(t, lambda v: v["turns"][-1]["state"] == "running" and "at work" in says(v))
    h.prompt(t, "say sent into it")
    h.go(t)
    h.wait(t, lambda v: any(e["data"].get("steered") for e in v["events"] if e["kind"] == "prompt"))
    running = messages(h.task(t))
    f = form(h, t, running[-1])
    check("before that turn, which you began with “say at work" in f["told"]["into"] and f["told"]["from"].startswith("Goes on from before your seventh message")
          and f["conversation"]["copy"]["again"] == "The task is at work now, so most of it is cheap to read again.", "a message that went into a turn begins before that turn, and says so", json.dumps(f["told"]))
    e = done(h, begin(h, t, running[-1], "say beside it"))
    check("four.txt" not in there(e) and "last.txt" in there(e) and "turn 6 of this conversation (resumed)" in "\n".join(says(e))
          and h.task(t)["turns"][-1]["state"] == "running", "while the first task works on", f"{there(e)} {says(e)}")
    h.go(t); done(h, t)

    # One that begins with a command of the agent's own, which takes no words around it: it is told with the next message.
    e = begin(h, t, said[1], "/compact")
    done(h, e)
    ve = then(h, e, "told")
    check("does not hold here" in told(ve) and str(work(h, ve)) in told(ve) and "does not hold" not in told(then(h, e, "told")),
          "after a command of the agent's own it is told with the next message, and once", told(ve))

    # A copy of a copy, and what is refused.
    va = h.task(a)
    g = done(h, begin(h, a, messages(va)[1], "say deeper"))
    check(there(g) == {"one.txt": "first", "three.txt": "third"} and "turn 3 of this conversation (resumed)" in "\n".join(says(g)), "a task begun so can be begun from again", f"{there(g)} {says(g)}")
    f = form(h, a, messages(va)[0])
    check(f["title"] == "" and f["conversation"]["copy"], "and before its own first message there is what it began with", json.dumps(f))
    other = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-start-from-other"))})["id"]
    chat = h.ok("POST", "/api/chats", {"title": "Talk", "prompt": "say hi"})["id"]
    answer = next(e["id"] for e in now["events"] if e["kind"] == "say")
    no = [refused(h, t, said[1], project_id=other), refused(h, t, answer), refused(h, t, 10**9), refused(h, chat, 1, project_id=project), refused(h, t, said[1], also=[other]),
          refused(h, a, said[1])]
    check([x[:3] for x in no] == ["409", "404", "404", "409", "409", "404"] and "same project" in no[0], "what a new task can't begin from is refused", str(no))

    # Both are finished, one after the other: what they began with in common goes in once.
    check(h.goes_in(t)[0] == 200, "the first task is finished")
    h.wait(t, lambda v: v["task"]["state"] == "merged")
    check((repo / "one.txt").read_text() == "second\n", "with its own work")
    names = lambda task: sorted(x["path"] for x in h.ok("GET", f"/api/tasks/{task}/diff")["files"])
    check(any("“Paint the fence” is finished" in e["data"].get("text", "") for e in h.task(a)["events"]), "which they say")
    then(h, a, "writenow five.txt five")
    check(names(a) == ["five.txt", "three.txt"] and names(b) == [], "what the new ones had in common with it is in with it, and no change of theirs any more", f"{names(a)} {names(b)}")
    check(h.goes_in(a)[0] == 200, "and the new one after it")
    h.wait(a, lambda v: v["task"]["state"] == "merged")
    check((repo / "one.txt").read_text() == "second\n" and (repo / "three.txt").read_text() == "third\n" and (repo / "five.txt").exists(),
          "both are in the project, and nothing of the first is taken back")
    # From a task that is finished: what it was is there still, but for the files that went with its messages.
    f = form(h, t, said[1])
    check(f["gone"] == ["notes.txt", "sheet.bin"] and f["files"] == [], "of a finished task the form says which files are not kept any more", json.dumps(f)[:600])
    c = done(h, begin(h, t, said[1], "say after all of it"))
    check(there(c) == {"one.txt": "first"} and "turn 2 of this conversation (resumed)" in "\n".join(says(c)), "and a new one can begin from it", f"{there(c)} {says(c)}")
