"""The flow check's `start_from_text` part, in Workrooms of its own: `flow.py WORKROOM --only start_from_text` runs it alone.
What the parts share is in flowlib.py."""
from flow_account_fallback import two_accounts
from flow_start_from import begin, conversations, done, form, messages, refused, then, there, told
from flowlib import check, FAKE_ACP, git, idle, says, Workroom

COPY = "goes on in a copy of the conversation"
TEXT = "is given what was said up to there as text"


# seconds: 30
def start_from_text(base, others):
    """A new task from an earlier message whose agent can't go on in a copy: it runs with another account, or as another
    named agent, the conversation's file is gone or not the one it was, or its program can't copy one. It is given what was
    said as text. Also from a task that took in newer work, and in a folder without git."""
    h, project = two_accounts(base, "start-from-text", others)
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    t = h.new_task(project, "say hello\nsay the sky is grey\nwritenow one.txt first", title="Paint it", start=True)
    done(h, t)
    v = then(h, t, "say the sea is loud")
    second = messages(v)[1]
    f = form(h, t, second)["conversation"]
    check(COPY in f["copy"]["said"] and TEXT in f["text"] and f["first_agent"] is None, "the form knows the words for both", str(f))
    for how in ({"kind": "b"}, {"agent": "helper"}):
        v = done(h, begin(h, t, second, "argv\nsay here", **how))
        words = "\n".join(says(v))
        check("turn 1 of this conversation" in words and "the sky is grey" in words and "the sea is loud" not in words and "--fork-session" not in words
              and there(v) == {"one.txt": "first"}, f"with {how} the agent is given the words up to there, not the conversation", words[:900])
        check("the sky is grey" not in "\n".join(says(then(h, v["task"]["id"], "say more"))[-2:]), "and once")

    # The one that began in a copy moves to another account: its new agent is told what was said before the task too.
    c = begin(h, t, second, "say in a copy")
    check("turn 2 of this conversation (resumed)" in says(done(h, c)), "the same agent goes on in a copy")
    h.ok("POST", f"/api/tasks/{c}/runs-as", {"runs_as": "b"})
    v = then(h, c, "told")
    check("the sky is grey" in told(v) and "in a copy" in told(v), "one that takes the task over later is given what was said before it as text", told(v)[:1200])

    # The file of the conversation is not the one that was measured, then gone.
    file = conversations(h, h.task(t))[0]
    whole = file.read_text()
    for name, text in (("shorter", whole[:40]), ("gone", None)):
        file.write_text(text) if text else file.unlink()
        f = form(h, t, second)["conversation"]
        words = "\n".join(says(done(h, begin(h, t, second, "say here"))))
        check("copy" not in f and "turn 1 of this conversation" in words and "the sky is grey" in words, f"where the conversation's file is {name} the form says text, and it is", words[:600])

    # Newer work comes in between: what is counted as the new task's is what it brings, not the project's.
    repo = base / "repo-start-from-text"
    (repo / "newer.txt").write_text("newer\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "newer")
    h.ok("POST", f"/api/tasks/{t}/update")
    h.wait(t, lambda v: idle(v) and "newer.txt" in there(v))
    v = then(h, t, "say with the newer work\nwritenow two.txt two")
    v = then(h, t, "say later")
    late = messages(v)
    for nth, want in ((1, ["one.txt"]), (3, ["one.txt", "two.txt"])):
        n = begin(h, t, late[nth], "writenow mine.txt mine")
        v = done(h, n)
        got = sorted(x["path"] for x in h.ok("GET", f"/api/tasks/{n}/diff")["files"])
        check(got == sorted([*want, "mine.txt"]) and ("newer.txt" in there(v)) == (nth == 3), f"from message {nth + 1} the new task's changes are its beginning's and its own", f"{got} {there(v)}")
        check(h.goes_in(n)[0] == 200, "and it can be finished")
        h.wait(n, lambda v: v["task"]["state"] == "merged")
    check(sorted(p.name for p in repo.iterdir() if p.is_file()) == ["README.md", "mine.txt", "newer.txt", "one.txt", "two.txt"], "each file is in the project once")

    # An attempt of several, and the place of a side question.
    side = h.ok("POST", f"/api/tasks/{t}/sides", {"text": "say aside"})["side"]
    made = h.ok("POST", f"/api/projects/{project}/tries", {"title": "Two", "prompt": "say two", "attempts": [{"kind": "claude"}, {"kind": "b"}]})
    h.ok("POST", f"/api/projects/{project}/tries/{made['id']}/start", {})
    one = h.ok("GET", f"/api/projects/{project}/tries/{made['id']}")["attempts"][0]["task"]
    v = done(h, one)
    no = [refused(h, one, messages(v)[0]), h.call("GET", f"/api/tasks/{side}/from/1")[0]]
    check(no[0].startswith("409 Not begun") and no[1] == 404, "nothing begins from an attempt before the choice, nor from a side question", str(no))

    without_git(base, others)


def without_git(base, others):
    """A plain folder, and an agent program that can't continue a copy."""
    token = base / "start-from-sign-in"
    token.write_text("not a real sign-in\n")
    env = {"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_LOGIN_FILE": str(token), "WORKROOM_AGENT_EGRESS": "",
           "WORKROOM_AGENT_ARGS": "acp --sign-in .gemini/antigravity-cli/antigravity-oauth-token --empty-mcp-config"}
    h = Workroom(base / "h-start-from-acp", env).start(); others.append(h)
    folder = base / "start-from-folder"
    folder.mkdir()
    (folder / "menu.txt").write_text("soup\n")
    project = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]
    t = h.new_task(project, "say hello\nsay the word is green\nwritenow one.txt first", title="Green", start=True)
    done(h, t)
    v = then(h, t, "say later\nwritenow one.txt second")
    second = messages(v)[1]
    f = form(h, t, second)["conversation"]
    check("copy" not in f and TEXT in f["text"], "of an agent that can't continue a copy the form says text", str(f))
    n = begin(h, t, second, "writenow two.txt two")
    v = done(h, n)
    words = "\n".join(says(v))
    check("the word is green" in words and "later" not in words and there(v) == {"menu.txt": "soup", "one.txt": "first", "two.txt": "two"},
          "it is given the words, and the folder's files as they were", f"{there(v)} {words[:600]}")
    check(h.goes_in(n)[0] == 200, "and its work is kept")
    h.wait(n, lambda v: v["task"]["state"] == "merged")
    check({p.name: p.read_text() for p in folder.iterdir()} == {"menu.txt": "soup\n", "one.txt": "first\n", "two.txt": "two\n"}, "in the folder")
