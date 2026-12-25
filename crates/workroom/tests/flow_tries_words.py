"""The flow check's `tries_words` part, in a Workroom of its own: `flow.py WORKROOM --only tries_words` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, FAKE_ACP, idle, new_repo, Workroom


# fits: crates/workroom/src/engine/attempts.rs crates/workroom/src/engine/recover.rs
# seconds: 20
def tries_words(base, others):
    """However the turn of an attempt ended, nothing asks the person to send it a follow-up while the choice is open, as it
    takes none: after a turn that failed, after a "no", after restarts that Workroom gave up on, and at a usage limit."""
    def workroom(name, env):
        h = Workroom(base / f"h-{name}", env).start(); others.append(h)
        p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-{name}"))})["id"]
        return h, p

    def attempts(h, p, prompt):
        made = h.ok("POST", f"/api/projects/{p}/tries", {"title": "Same work", "prompt": prompt, "attempts": [{}, {}]})
        h.ok("POST", f"/api/projects/{p}/tries/{made['id']}/start")
        return f"/api/projects/{p}/tries/{made['id']}", [x["task"] for x in made["attempts"]]

    def told(h, at, task):
        """All that is said of the attempt: its conversation, its card on the work's page, and the bell."""
        lines = [e["data"].get("text", "") for e in h.task(task)["events"] if e["kind"] == "note"]
        card = next(x for x in h.ok("GET", at)["attempts"] if x["task"] == task)
        bell = [n["body"] for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == task]
        return {"lines": lines, "card": (card["last_turn"] or {}).get("outcome") or "", "bell": bell}

    once = "nce you have kept this attempt, write to it"
    asks = lambda said: any(words in json.dumps(said).lower() for words in ("send a follow-up", "send a message"))

    token = base / "trw-sign-in"
    token.write_text("not a real sign-in\n")
    h, p = workroom("trw-acp", {"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP,
        "WORKROOM_AGENT_ARGS": "acp --sign-in .gemini/antigravity-cli/antigravity-oauth-token --empty-mcp-config",
        "WORKROOM_AGENT_LOGIN_FILE": str(token), "WORKROOM_AGENT_EGRESS": ""})
    at, (a, b) = attempts(h, p, "silent")
    v = h.wait(a, idle); h.wait(b, idle)
    said = told(h, at, a)
    check(v["turns"][-1]["state"] == "failed" and once in said["card"] and any(once in x for x in said["lines"]) and not asks(said),
          "an attempt whose turn failed says, on its card too, that it can be written to once it is kept", json.dumps(said)[:900])

    at, (a, b) = attempts(h, p, "stoponno\nbash echo first\nread a.txt")
    v = h.wait(a, lambda v: v["permissions"])
    h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "deny"})
    h.wait(a, idle)
    said = told(h, at, a)
    check(any("stopped after you said no" in x and once in x for x in said["lines"]) and not asks(said),
          "so does one that stopped after the person's no", json.dumps(said)[:900])
    alone = h.new_task(p, "silent", title="By itself", start=True)
    end = h.wait(alone, idle)["turns"][-1]
    check("send a follow-up" in end["outcome"] and once not in end["outcome"], "a task of its own is told as before", str(end)[:400])
    h.kill()

    h, p = workroom("trw-cut", {})
    at, (a, b) = attempts(h, p, "say on it\nwaitfor go")
    for turns in (1, 2, 3):
        for t in (a, b):
            h.wait(t, lambda v: v["turns"] and v["turns"][-1]["state"] == "running" and len(v["turns"]) == turns)
        h.kill(); h.start()
    h.wait(a, idle)
    said = told(h, at, a)
    check(any("three times" in x and once in x for x in said["lines"]) and any(once in x for x in said["bell"]) and not asks(said),
          "and one that restarts cut too often says it in its conversation and in the bell", json.dumps(said)[:1200])

    # Last, as the account rests from here on.
    at, (a, b) = attempts(h, p, "limit 7200\nsay never")
    limit = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and "reached its usage limit" in e["data"].get("text", "")]
    lines = limit(h.wait(a, limit))
    check(lines[0].endswith("Workroom starts this turn again by itself then."),
          "one that its account's usage limit cut says when it goes on, and neither to write to it nor to give it another account", lines[0].split("It rests")[-1])
