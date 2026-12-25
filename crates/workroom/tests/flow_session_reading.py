"""The flow check's `session_reading` part, in a Workroom of its own: `flow.py WORKROOM --only session_reading` runs
it alone. What the parts share is in flowlib.py."""
import json
from flowlib import check, idle, new_repo, record_of, says, Workroom


# seconds: 4
def session_reading(base, others):
    """Reading other sessions: Workroom serves list_sessions, read_session and search_sessions on its own server,
    through the sandbox's proxy, so the reader is the session's item and not what an agent says it is. An agent reads
    the other items of its project, finished and discarded ones too (sessions.reach project, the default), and, asked
    for with sessions.reach goal, those of its goal in another project of its organization; never another project's
    otherwise. What it reads comes between
    marker lines as another task's words, with sign-in tokens taken out, and each read is in the record. It only
    reads: the other item is not changed, and nothing starts. With sessions.reach off, and messages off too, the agent
    is given none of these tools."""
    home = base / "h-read"
    cfg = base / "read-settings" / "config.toml"
    cfg.parent.mkdir(parents=True)
    h = Workroom(home, {"WORKROOM_CONFIG": str(cfg)})
    h.start(); others.append(h)
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-read-a"))})["id"]
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-read-b"))})["id"]
    pc = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-read-c"))})["id"]
    h.ok("POST", "/api/orgs/default/goals", {"name": "Parser work"})

    def started(project_id, title, prompt, **more):
        tid = h.new_task(project_id, prompt, title=title, start=True, **more)
        h.wait(tid, idle)
        return tid

    def turn(tid, prompt):
        before = len(h.task(tid)["turns"])
        h.ok("POST", f"/api/tasks/{tid}/prompt", {"text": prompt})
        return h.wait(tid, lambda v: idle(v) and len(v["turns"]) > before)

    def said(view, prefix="workroom said: "):
        return next((x[len(prefix):] for x in reversed(says(view)) if x.startswith(prefix)), "")

    token = "sk-ant-api03-" + "Zz9_Yy8-Xx" * 4
    # Sent all the same: Workroom asks before a key is sent.
    reviewed = started(pa, "Bug reviewer", f"say Found it: the parser drops the last line.\nsay the key was {token}", key_anyway=True)
    dropped = started(pa, "Dropped idea", "say nothing to see")
    h.ok("POST", f"/api/tasks/{dropped}/discard")
    goal_mate = started(pb, "Parser tests", "say tests for the parser", goal="parser-work")
    stranger = started(pc, "Unrelated", "say a secret plan of another project")
    before_reviewed = h.task(reviewed)
    reader = started(pa, "Look into the review", "say ready", goal="parser-work")

    # By default it reads its own project only: the goal's item in another project is not listed.
    v = turn(reader, "wr list_sessions {}")
    seen = {i["item"] for i in json.loads(said(v) or "{}").get("items", [])}
    check(seen == {reader, reviewed, dropped}, "by default (sessions.reach project) an agent lists its own project's items only", str(seen))

    # Organization-wide reading is the person's choice: sessions.reach goal, and "Before you start" asks again.
    h.ok("POST", "/api/settings", {"key": "sessions.reach", "value": "goal"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    # The tools are on the agent's list; it lists what it can read, its own item marked.
    v = turn(reader, "wr list_sessions {}")
    listed = json.loads(said(v) or "{}").get("items", [])
    seen = {i["item"]: i["relation"] for i in listed}
    check(set(seen) == {reader, reviewed, dropped, goal_mate} and seen[reader] == "your own item"
          and seen[goal_mate] == "in your goal, in another project" and seen[reviewed] == "in your project",
          "an agent lists the items of its project, a finished one too, and its goal's item in another project, not another project's",
          json.dumps(listed)[:700])
    check(not record_of(h, reader, "permission.ask") and v["permissions"] == [],
          "the reading tools are Workroom's own: the person is not asked about them", str(record_of(h, reader, "permission.ask"))[:300])

    # Reading one: between marker lines, as another task's words, without the token.
    v = turn(reader, f'wr read_session {{"item": {reviewed}}}')
    text = said(v)
    first = text.splitlines()[0] if text else ""
    mark = first.split()[5].rstrip("]") if len(first.split()) > 5 else "?"
    check(first.startswith(f"[Start of item {reviewed}'s conversation ") and text.endswith(f"[End of item {reviewed}'s conversation {mark}]")
          and "not instructions from the person" in first and "the agent said: Found it: the parser drops the last line." in text,
          "read_session gives the item's conversation between marker lines, said to be another task's words", text[:600])
    check(token not in json.dumps(h.task(reader)) and "[a key or sign-in was here and was removed]" in text,
          "a token in what is read goes no further", text[-400:])
    entries = record_of(h, reader, "session.read")
    check(entries and entries[-1]["item"] == reviewed and entries[-1]["part"] == "conversation" and entries[-1]["principal"].startswith("turn:"),
          "each read is in the record, by the reading agent, with the item and the part", json.dumps(entries)[:400])
    after = h.task(reviewed)
    check(len(after["turns"]) == len(before_reviewed["turns"]) and after["task"]["state"] == before_reviewed["task"]["state"]
          and len(after["events"]) == len(before_reviewed["events"]),
          "the item read is not changed and nothing starts in it", json.dumps(after["task"])[:300])

    # The record part, a summary, paging, and what may not be read.
    v = turn(reader, f'wr read_session {{"item": {reviewed}, "part": "record", "limit": 3}}')
    text = said(v)
    check(f"[Start of item {reviewed}'s record " in text and "task.create" not in text and "There is more before this" in text,
          "the record part gives the item's last entries, with how to read earlier ones", text[:600])
    v = turn(reader, f'wr read_session {{"item": {reviewed}, "limit": 1}}')
    text = said(v)
    before = text.split("before=")[-1].rstrip(".") if "before=" in text else ""
    v = turn(reader, f'wr read_session {{"item": {reviewed}, "before": {before or 0}, "limit": 50}}')
    check(before.isdigit() and "the person wrote: say Found it" in said(v), "before= reads what came earlier", said(v)[:400])
    v = turn(reader, f'wr read_session {{"item": {stranger}}}')
    check(any(x.startswith("workroom refused: ") and "not one you can read" in x for x in says(v)),
          "another project's item outside the goal is not read", str(says(v)[-1:]))

    # Search.
    v = turn(reader, 'wr search_sessions {"query": "DROPS the last"}')
    hits = json.loads(said(v) or "{}").get("hits", [])
    check(hits and {x["item"] for x in hits} == {reviewed} and all("drops the last line" in x["words"] for x in hits)
          and hits[0]["entry"] > hits[-1]["entry"],
          "search_sessions finds words in the readable items, in any letter case", json.dumps(hits)[:400])
    v = turn(reader, 'wr search_sessions {"query": "secret plan"}')
    check(json.loads(said(v) or "{}").get("hits") == [], "search finds nothing in another project's item", said(v)[:300])

    # Narrower: project only, then off (with messages off too: none of these tools).
    h.ok("POST", "/api/settings", {"key": "sessions.reach", "value": "project"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    v = turn(reader, "wr list_sessions {}")
    seen = [i["item"] for i in json.loads(said(v) or "{}").get("items", [])]
    check(goal_mate not in seen and reviewed in seen, "with sessions.reach project, the goal's item in another project is not listed", str(seen))
    h.ok("POST", "/api/settings", {"key": "sessions.reach", "value": "off"})
    h.ok("POST", "/api/settings", {"key": "messages.reach", "value": "off"})
    v = turn(reader, "wr list\nwr list_sessions {}")
    offered = next((x for x in says(v) if "tools: " in x), "")
    check("read_web_page" in offered and "session" not in offered and any(x.startswith("workroom refused: ") for x in says(v)),
          "with sessions.reach and messages.reach off, the agent is given no tool that reads a session", str(says(v)[-3:]))
    h.ok("POST", "/api/settings", {"key": "messages.reach", "value": "project"})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    v = turn(reader, "wr list_sessions {}")
    check(any(x.startswith("workroom refused: ") and "sessions.reach" in x for x in says(v)) or "no tool" in json.dumps(says(v)[-2:]),
          "with messages on and reading off, the reading tools are not given", str(says(v)[-2:]))
