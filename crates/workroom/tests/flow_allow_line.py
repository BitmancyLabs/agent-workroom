"""The flow check's `allow_line` part, in a Workroom of its own: `flow.py WORKROOM --only allow_line` runs it alone.
What the parts share is in flowlib.py."""
import contextlib, json, signal, sqlite3
from flowlib import check, idle, new_repo, record_of, until, Workroom


# seconds: 7
def allow_line(base, others):
    """An agent asks to run a line in which several commands need a yes. The words of each are offered, one answer
    allows them all, and the next line like it goes ahead; an answer in which one may not be allowed allows none."""
    h = Workroom(base / "h-line").start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-line"))})["id"]
    line = "touch a1 && mkdir b1"
    t = h.new_task(p, f"bash {line}\nbash mkdir b2; touch a2\nbash rm left && touch a3\nbash mkdir b4 && sh -c 'echo x'", title="Lines",
                   mode="ask", start=True)
    asked = lambda: h.wait(t, lambda v: v["permissions"])["permissions"][0]
    rules = lambda: [(r["tool"], r["prefix"]) for r in h.task(t)["task_rules"]]
    ask = asked()
    row = next(w for w in h.ok("GET", "/api/state")["waiting"] if w["permission_id"] == ask["id"])
    check([ask["prefix"], ask["prefixes"], ask["still_asks"]] == [None, ["touch a1", "mkdir b1"], []]
          and [row["prefix"], row["prefixes"], row["still_asks"]] == [ask["prefix"], ask["prefixes"], ask["still_asks"]],
          "a line with two commands that need a yes is offered the words of both, on the task and in the list of what waits",
          json.dumps([ask, row])[:900])

    say = lambda body: h.call("POST", f"/api/permissions/{ask['id']}/answer", {"decision": "allow_always", **body})
    refused = {
        "one that runs any code": say({"prefixes": ["touch", "sh -c"]}),
        "one no command starts with": say({"prefixes": ["touch", "rm"]}),
        "an empty one": say({"prefixes": ["touch", " "]}),
        "no words": say({"prefixes": []}),
        "one text": say({"prefixes": "touch"}),
        "a list as the one text": say({"prefix": ["touch", "mkdir"]}),
        "words and a list": say({"prefixes": ["touch"], "prefix": "mkdir"}),
        "more than five": say({"prefixes": ["touch"] * 6}),
    }
    check(all(s == 400 for s, _ in refused.values()) and "runs any code" in refused["one that runs any code"][1]["error"]
          and '"rm"' in refused["one no command starts with"][1]["error"],
          "a list with words that may not be allowed is refused, and the answer names them", json.dumps(refused)[:900])
    check(rules() == [] and asked()["id"] == ask["id"], "nothing of a refused list is allowed, and the request still waits", str(rules()))

    h.ok("POST", f"/api/permissions/{ask['id']}/answer", {"decision": "allow_always", "scope": "task", "prefixes": ["touch", "mkdir", " touch "]})
    ask = asked()
    check(ask["input"]["command"].startswith("rm left") and rules() == [("Bash", "touch"), ("Bash", "mkdir")],
          "one answer allows both, each a row of its own: the next line of the two goes ahead, one with another command asks",
          json.dumps([ask["input"], rules()]))
    check(ask["prefix"] and ask["prefixes"] == [ask["prefix"]] and ask["still_asks"] == [],
          "what is allowed already is not offered again: the one command left is offered as before", json.dumps(ask)[:500])
    h.ok("POST", f"/api/permissions/{ask['id']}/answer", {"decision": "deny"})
    ask = asked()
    check([ask["prefix"], ask["prefixes"]] == [None, []], "a command that runs any code, alone in its line, is offered no words", json.dumps(ask)[:500])
    h.ok("POST", f"/api/permissions/{ask['id']}/answer", {"decision": "deny"})
    h.wait(t, idle)
    said = [d for d in record_of(h, t, "permission.answer") if d["decision"] == "allow_always"]
    shown = [e["data"] for e in h.task(t)["events"] if e["kind"] == "answer" and e["data"].get("decision") == "allow_always"]
    check(len(said) == len(shown) == 1 and all([d["prefix"], d["prefixes"], d["scope"]] == ["", ["touch", "mkdir"], "task"] for d in said + shown),
          "the record and the conversation hold the one answer with all its words", json.dumps([said, shown])[:900])

    # Taken back one by one: the other stays.
    first = h.task(t)["task_rules"][0]
    h.ok("POST", f"/api/tasks/{t}/rules/{first['id']}/remove", {})
    check(rules() == [("Bash", "mkdir")], "one of them is taken back alone", str(rules()))

    # For the project: another task's line goes ahead too. Beside them, a command no words can cover is named.
    t = h.new_task(p, "bash touch c1 && mkdir d1 && sh -c 'echo x'\nbash mkdir d2 && touch c2", title="For the project", mode="ask", start=True)
    ask = asked()
    check([ask["prefix"], ask["prefixes"], ask["still_asks"]] == [None, ["touch c1", "mkdir d1"], ["sh -c echo x"]],
          "a command no words can cover is named, and the others are offered beside it", json.dumps(ask)[:600])
    h.ok("POST", f"/api/permissions/{ask['id']}/answer", {"decision": "allow_always", "scope": "project", "prefixes": ["touch", "mkdir"]})
    h.wait(t, idle)
    allowed = [(r["tool"], r["prefix"]) for r in h.ok("GET", f"/api/projects/{p}/settings")["allowed"]]
    u = h.new_task(p, "bash mkdir e1; touch f1", title="Another", mode="ask", start=True)
    v = h.wait(u, lambda v: idle(v) or v["permissions"])
    check(allowed == [("Bash", "touch"), ("Bash", "mkdir")] and not v["permissions"],
          "given for the project, both hold in its other tasks", json.dumps([allowed, v["permissions"]])[:600])

    # A no with words: the line kept of it holds the words but not a key in them. (`touch` is allowed for the whole
    # project by the check above, so the command here must be one that still asks.)
    key = "gh" + "p_" + "0123456789" * 3 + "AbCdef"
    w = h.new_task(p, "bash rm g1", title="A no with words", mode="ask", start=True)
    g = h.wait(w, lambda v: v["permissions"])["permissions"][0]
    # The person sent it on after the notice of a key (flow_key_notice.py), as "key_anyway" does.
    h.ok("POST", f"/api/permissions/{g['id']}/answer", {"decision": "deny", "key_anyway": True, "message": f"hold on, {key} please"})
    h.wait(w, idle)

    def kept():
        with contextlib.closing(sqlite3.connect(f"file:{h.home / 'workroom.db'}?mode=ro", uri=True)) as conn:
            return [r[0] for r in conn.execute("SELECT body FROM frames WHERE dir = 'out' AND body LIKE '%hold on%'")]

    lines = until(kept, "a kept line of the no's words", 10)
    h.kill(signal.SIGTERM)
    check(len(lines) == 1 and key not in lines[0] and "hold on," in lines[0] and "please" in lines[0],
          "the kept line of a no with words holds the words but not a key in them", json.dumps(lines)[:300])
