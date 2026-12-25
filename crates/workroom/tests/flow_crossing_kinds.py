"""The flow check's `crossing_kinds` part, in Workrooms of its own: `flow.py WORKROOM --only crossing_kinds` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/messages/crossing.rs crates/workroom/src/engine/messages/crossing_person.rs
import json, sqlite3
from flow_model_chat import ChatServer
from flow_same_tools import every_kind
from flowlib import answer_all, check, idle, ModelServer, new_repo, until


# seconds: 30
def crossing_kinds(base, others):
    """Every kind of agent asks to message another project, is given such a message once the person allows it, answers it
    the same way, and is told at its next turn of one that was not allowed."""
    server, chat = ModelServer(), ChatServer()
    try:
        for n, (name, h, kind) in enumerate(every_kind(base, others, "crossing", {}, server, chat)):
            def calls(**call):
                """The words that have this kind of agent call send_message."""
                return "tools: " + json.dumps([["mcp__workroom__send_message", call]]) if kind == "mo" else "wr send_message " + json.dumps(call)
            def turn(t, words):
                before = len(h.task(t)["turns"])
                h.prompt(t, words)
                h.wait(t, lambda v: v["permissions"] or idle(v) and len(v["turns"]) > before)
                return answer_all(h, t)
            # "Before you start" names the accounts: read again with them.
            h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
            cards = lambda t: [c for c in h.ok("GET", "/api/state")["crossings"] if c["from_task"] == t]
            here, there = (h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-crossing-{side}-{n}")), "name": f"{side} {n}"})["id"] for side in ("Here", "There"))
            asker, other = (h.new_task(p, "say ready", title=title, kind=kind, start=True) for p, title in ((here, "Asks"), (there, "Answers")))
            for t in (asker, other):
                h.wait(t, lambda v: idle(v) and v["turns"])
            turn(asker, calls(project=f"There {n}", text="Is it Heron now?", needs_reply=True))
            card = cards(asker)
            check(len(card) == 1 and card[0]["text"] == "Is it Heron now?" and (card[0]["project_id"], card[0]["to_task"]) == (there, other), f"{name} asks to message another project", json.dumps(card))
            before = len(h.task(other)["turns"])
            h.ok("POST", f"/api/crossings/{card[0]['id']}/allow", {"project_id": there, "task": other})
            v = h.wait(other, lambda v: idle(v) and len(v["turns"]) > before)
            came = h.ok("GET", f"/api/tasks/{other}/messages")["messages"]
            check([m["state"] for m in came] == ["delivered"] and f"another project, “Here {n}”" in v["turns"][-1]["prompt"], f"{name} is started by one the person allowed", json.dumps(came))
            turn(other, calls(reply_to=came[0]["id"], text="Yes, Heron."))
            back = until(lambda: cards(other), "the answer's card")[0]
            check((back["project_id"], back["to_task"], back["text"]) == (here, asker, "Yes, Heron."), f"{name} answers it, by a card of its own", json.dumps(back))
            h.ok("POST", f"/api/crossings/{back['id']}/refuse")
            turn(other, "say next")
            with sqlite3.connect(h.home / "workroom.db", timeout=20) as db:
                told = db.execute("SELECT told_turn FROM crossings WHERE id = ?", (back["id"],)).fetchone()[0]
            check(told == h.task(other)["turns"][-1]["id"] and not h.ok("GET", f"/api/tasks/{asker}/messages")["messages"][1:], f"{name} is told at its next turn that it was not allowed", str(told))
    finally:
        server.close(); chat.close()
