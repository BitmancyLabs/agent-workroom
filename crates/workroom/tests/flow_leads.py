"""The flow check's `leads` part, in a Workroom of its own: `flow.py WORKROOM --only leads` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import answer_all, check, idle, new_repo, says, until, Workroom


# seconds: 28
def leads(base, others):
    """A project's coordinator, turned on in the project's settings: a conversation of its own that reads where the
    project stands in short, starts tasks there within its limits (or only proposes them), and messages their agents,
    who can message it. News of the project starts it, never a timer: not when nothing changed since it last looked,
    and not past its day's limit. Turned off, it has none of its tools. Every step is in the record."""
    settle = base / "leads-settle"
    settle.write_text("200")
    h = Workroom(base / "h-leads", {"WORKROOM_TEST_LEAD_SETTLE_MS": str(settle)}).start(); others.append(h)
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-leads-a"))})["id"]
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-leads-b"))})["id"]

    def turn(t, text):
        before = len(says(h.task(t)))
        h.prompt(t, text)
        return says(answer_all(h, t))[before:]

    def wr(t, name, args=None):
        return " ".join(turn(t, f"wr {name} " + json.dumps(args or {})))

    def news():
        return [m for m in h.ok("GET", f"/api/tasks/{lead}/messages")["messages"] if m["from_actor"] in ("lead:news", "lead:note", "lead:kept")]

    def calm():
        """Wait until the coordinator has been at rest, with no news under way, for longer than news waits for more."""
        quiet = [0]
        def still():
            v = h.task(lead)
            rests = idle(v) and not v["permissions"] and not any(m["state"] == "waiting" and m["from_actor"] != "lead:kept" for m in news())
            quiet[0] = quiet[0] + 1 if rests else 0
            return quiet[0] > 15
        until(still, "the coordinator to be at rest", secs=90, every=0.1)

    def project():
        return next(p for p in h.ok("GET", "/api/state")["projects"] if p["id"] == pa)

    # Off by default; wrong words are refused; a quick chat has no coordinator.
    bad = [h.call("POST", f"/api/projects/{pa}/coordinator", b)[0] for b in
           [{"on": "yes"}, {"may": "always"}, {"wakes": 0}, {"wakes": 201}, {"agent": "nobody-here"}]]
    check(project()["lead_on"] == 0 and bad == [400] * 5,
          "a project has no coordinator until the person turns one on; wrong settings are refused", str(bad))

    mine = h.new_task(pa, "say mine", start=True, title="My own task")
    h.wait(mine, idle)
    on = h.ok("POST", f"/api/projects/{pa}/coordinator", {"on": True})
    lead = on["task"]
    v = h.wait(lead, idle)
    first = [e for e in v["events"] if e["kind"] == "prompt"][0]["data"]["text"]
    st = h.ok("GET", "/api/state")
    lt = next(t for t in st["tasks"] if t["id"] == lead)
    rec = until(lambda: h.entries("lead.set"), "the record to say that it was turned on")  # late while the disk is busy
    check(on["started"] is True and lt["chat"] and lt["lead_of"] == pa and project()["lead_task"] == lead
          and "project_status" in first and rec[-1]["actor"] == "person" and rec[-1]["detail"]["on"] is True,
          "turned on, its conversation is made as a quick chat of the project and asked where the project stands",
          json.dumps([on, first, rec])[:800])

    # Turned on with nothing more said, it only proposes: starting tasks itself is the person's choice to make.
    check(project()["lead_may"] == "propose" and rec[-1]["detail"]["may"] == "propose",
          "a coordinator turned on without a choice only proposes tasks", json.dumps([project()["lead_may"], rec[-1]])[:600])
    h.ok("POST", f"/api/projects/{pa}/coordinator", {"may": "make"})

    # It is told what it is, and reads the project in short: its own tools, not the conversations.
    told = " ".join(turn(lead, "argv"))
    status = wr(lead, "project_status")
    check("You are the coordinator of the project" in told and "Nothing you say approves anything" in told
          and "My own task" in status and "Open tasks (1)" in status and "Its agent said last: “mine”" in status,
          "the coordinator is told what it may and may not do, and project_status lists the tasks in short",
          json.dumps([told[-600:], status])[:1200])
    summary = wr(lead, "task_summary", {"task": mine})
    other = h.new_task(pb, "say elsewhere", title="Elsewhere")
    elsewhere = wr(lead, "task_summary", {"task": other})
    check("say mine" in summary and "no task" in elsewhere,
          "task_summary gives a task of its project, never another project's", json.dumps([summary, elsewhere])[:800])

    # It starts a task in its project, as itself, within its limits; that task's agent can message it.
    made = wr(lead, "start_task", {"title": "Build page", "prompt": "say built it\nwr list_peers {}"})
    built = until(lambda: next((t for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == "Build page"), None), "the task it made")
    bv = h.wait(built["id"], idle)
    created = h.entries("task.create", task=built["id"])[0]
    check("and started it" in made and built["project_id"] == pa and built["source"] == f"lead:{lead}"
          and created["actor"].startswith("agent:") and created["detail"]["principal"].startswith("turn:")
          and any("your project's coordinator" in x for x in says(bv)),
          "start_task makes the task in its project, by the coordinator's agent, and that task's agent can reach it",
          json.dumps([made, built, created, says(bv)])[:1200])

    # News of a task it started starts it, after a while for more news, with what happened in short.
    woke = until(lambda: h.entries("lead.wake"), "the coordinator to be told the task's turn ended", secs=40)
    calm()
    lv = h.task(lead)
    prompts = [e["data"] for e in lv["events"] if e["kind"] == "prompt"]
    told = news()
    check(woke[0]["actor"] == "workroom" and any("Build page" in m["text"] and m["state"] == "delivered" for m in told)
          and any(p.get("by") == "workroom" and "news of the project" in p["text"] for p in prompts),
          "news of a task it started starts the coordinator, as Workroom", json.dumps([told, prompts[-2:]])[:900])

    # It messages a task's agent; the message is another agent's words, and starts an idle one when it asks.
    sent = wr(lead, "send_message", {"to": built["id"], "text": "say done\nanswer done", "needs_reply": True})
    h.wait(built["id"], lambda v: idle(v) and len([e for e in v["events"] if e["kind"] == "prompt"]) >= 2)
    calm()
    peers = wr(lead, "list_peers")
    check("has started on your message" in sent and "in the project you coordinate" in peers
          and "Elsewhere" not in peers, "it messages the agents of its project's tasks, and no other project's",
          json.dumps([sent, peers])[:900])

    # News of a task it never touched is not news, unless the task ends; and that is kept for its next turn.
    calm()
    count = len(news())
    turn(mine, "say again")
    h.call("POST", f"/api/tasks/{mine}/discard")
    until(lambda: len(news()) > count, "news of the discarded task")
    calm()
    last = news()[-1]
    check(len(news()) == count + 1 and "My own task" in last["text"] and "discarded" in last["text"] and "ready for you" not in last["text"]
          and last["state"] == "waiting",
          "a turn of a task it did not touch is not news; that task ending is, and is kept", json.dumps(news()[count:])[:900])

    # No change since it last looked: the news is dropped, and no model runs. A task it started asks the person;
    # the coordinator has looked; the person answers before the news is told, so the project is as it saw it.
    asks = wr(lead, "start_task", {"title": "Ask first", "prompt": "waitfor ask\nbash echo asked\nwaitfor end"})
    at = until(lambda: next((t for t in h.ok("GET", "/api/state")["tasks"] if t["title"] == "Ask first"), None), "the asking task")["id"]
    h.wait(lead, idle)
    wr(lead, "project_status")
    skips = len(h.entries("lead.skip"))
    wakes = len(h.entries("lead.wake"))
    settle.write_text("600000")  # the news of the ask is held back until the ask is answered
    h.go(at, "ask")
    pending = h.wait(at, lambda v: v["permissions"])["permissions"][0]
    h.ok("POST", f"/api/permissions/{pending['id']}/answer", {"decision": "allow"})
    h.wait(at, lambda v: not v["permissions"] and v["task"]["state"] == "working")
    settle.write_text("200")
    until(lambda: len(h.entries("lead.skip")) > skips, "the news of an answered ask to be dropped", secs=20)
    check(len(h.entries("lead.wake")) == wakes and news()[-1]["state"] == "dropped" and "Ask first" in news()[-1]["text"],
          "news of what is as the coordinator last saw it starts nothing", json.dumps(news()[-1])[:600])

    # The day's limit: past it, news waits for its next turn.
    h.ok("POST", f"/api/projects/{pa}/coordinator", {"wakes": 1})
    h.go(at, "end")
    h.wait(at, idle, secs=40)
    until(lambda: h.entries("lead.capped"), "the news to wait past the day's limit", secs=30)
    check(h.entries("lead.capped")[-1]["detail"]["wakes"] == 1 and len(h.entries("lead.wake")) == wakes,
          "past the day's limit news waits for the coordinator's next turn")
    waited = news()[-1]
    later = turn(lead, "heard")
    check(waited["from_actor"] == "lead:note" and waited["state"] == "waiting" and news()[-1]["state"] == "delivered"
          and any("news" in x.lower() for x in later), "its next turn is given the news that waited", json.dumps([waited, later])[:600])

    # It may only propose: start_task proposes, nothing starts. A turn starts at most three.
    h.ok("POST", f"/api/projects/{pa}/coordinator", {"may": "propose", "wakes": 24})
    proposed = wr(lead, "start_task", {"title": "Maybe later", "prompt": "say later"})
    props = h.ok("GET", "/api/state")["proposals"]
    check("Proposed as #" in proposed and any(p["title"] == "Maybe later" and p["project_id"] == pa for p in props)
          and not any(t["title"] == "Maybe later" for t in h.ok("GET", "/api/state")["tasks"]),
          "when it may only propose, start_task proposes the task to the person", proposed)
    h.ok("POST", f"/api/projects/{pa}/coordinator", {"may": "make"})
    many = turn(lead, "\n".join("wr start_task " + json.dumps({"title": f"Small {i}", "prompt": "say small"}) for i in range(4)))
    check(sum("and started it" in x for x in many) == 3 and any("at most 3" in x for x in many),
          "one turn starts at most three tasks", str(many)[:900])

    # Turned off: its tools are gone, its news stops, its conversation stays as a chat.
    # The tasks it just started end meanwhile, and their news starts it: not in the middle of what is asked here.
    calm()
    h.ok("POST", f"/api/projects/{pa}/coordinator", {"on": False})
    off = wr(lead, "project_status")
    told = " ".join(turn(lead, "argv"))
    check(("coordinate no project" in off or "no workroom server" in off) and "You are the coordinator" not in told
          and h.entries("lead.set")[-1]["detail"]["on"] is False,
          "turned off, it has none of its tools and is told it is a quick chat", json.dumps([off, told[-300:]])[:900])
    again = h.ok("POST", f"/api/projects/{pa}/coordinator", {"on": True})
    fresh = h.ok("POST", f"/api/projects/{pa}/coordinator", {"new": True})
    old = h.ok("GET", f"/api/tasks/{lead}")["task"]
    check(again["task"] == lead and fresh["task"] != lead and old["lead_of"] == 0 and project()["lead_task"] == fresh["task"],
          "turned on again it goes on in the same conversation; a new one leaves the old as a quick chat",
          json.dumps([again["task"], fresh["task"], old["lead_of"]]))
    h.wait(fresh["task"], idle)
