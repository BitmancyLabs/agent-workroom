"""The flow check's `request_other_org` part, in a Workroom of its own: `flow.py WORKROOM --only request_other_org` runs it
alone. What the parts share is in flowlib.py."""
import json, signal
from flowlib import check, idle, new_repo, says, until, Workroom


# fits: crates/workroom/src/engine/messages/deliver.rs crates/workroom/src/engine/requests.rs
# seconds: 12
def request_other_org(base, others):
    """The answer to a request waits for its asker's next turn, and the asker's project goes to another organization: no agent
    there is given it, at a turn's start or by read_messages. Back in the one they share, it is given."""
    for word in ("both", "send"):
        h = Workroom(base / f"h-req-org-{word}", {"WORKROOM_CONFIG": str(base / f"req-org-{word}" / "config.toml")}).start(); others.append(h)
        asks, makes = (h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-req-org-{x}-{word}"))})["id"] for x in ("asks", "makes"))
        for goal in ("Product", "Design system"):
            h.ok("POST", "/api/orgs/default/goals", {"name": goal})
        h.ok("POST", "/api/orgs/default/agents", {"name": "Quiet", "kind": "claude", "instructions": "x", "messages": word})
        asker = h.ok("POST", "/api/tasks", {"project_id": asks, "title": "Checkout", "prompt": "say ready", "goal": "product", "agent": "quiet"})["id"]
        h.ok("POST", f"/api/tasks/{asker}/start"); h.wait(asker, idle)
        to = h.ok("POST", f"/api/tasks/{asker}/requests", {"goal": "design-system", "project_id": makes, "title": "Colours", "wait": False,
                                                           "prompt": "say the colour is blue-of-makes"})["task"]
        h.wait(to, idle); h.finish(to)
        box = lambda: [m["state"] for m in h.ok("GET", f"/api/tasks/{asker}/messages")["messages"]]
        until(box, "the answer that waits")
        h.ok("POST", "/api/orgs", {"id": "press", "name": "Press"})
        def turn(org, n):
            h.ok("POST", f"/api/projects/{asks}/settings", {"key": "org", "value": org})
            h.prompt(asker, "wr read_messages {}\nsay done")
            return h.wait(asker, lambda v: idle(v) and len(v["turns"]) == n)
        v = turn("press", 2)
        check(box() == ["waiting"] and not h.entries("message.deliver", asker) and "blue-of-makes" not in json.dumps(says(v)),
              f"nothing of the work goes to another organization ({word})", json.dumps([box(), says(v)])[:600])
        turn("default", 3)
        check(box() == ["delivered"] and len(h.entries("message.deliver", asker)) == 1, f"back in one organization the answer is given, once ({word})", json.dumps(box()))
        h.kill(signal.SIGTERM)
