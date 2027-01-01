"""The flow check's `cut_consent` part, in a Workroom of its own: `flow.py WORKROOM --only cut_consent` runs it alone.
What the parts share is in flowlib.py."""
import json, signal, time
from flowlib import check, idle, new_repo, says, until, Workroom


# seconds: 20
def cut_consent(base, others):
    """An update that has "Before you start" accepted again cuts work in the night, and the person reads it in the
    morning: what was cut then goes on by itself, with the message that waited after it, however long that took."""
    clock = base / "cut-consent-clock"; clock.write_text("0")
    h = Workroom(base / "h-cc", {"WORKROOM_TEST_CLOCK_FILE": str(clock)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-cc"))})["id"]
    t = h.new_task(p, "writenow one.txt one\nsleepfirst 120\nsay the cut one is done", title="Cut", mode="accept-edits", start=True)
    until(lambda: list((h.home / "sessions").glob("s*/work/one.txt")), "the agent to have written its file", 30, 0.1)
    h.wait(t, says)
    h.prompt(t, "say asked meanwhile")
    for name in ("Alpha", "Beta"):
        h.ok("POST", "/api/orgs/default/agents", {"name": name, "kind": "claude", "instructions": "short"})
    room = h.ok("POST", "/api/rooms", {"agents": ["alpha", "beta"], "name": "Night"})["room"]["id"]
    h.ok("POST", f"/api/rooms/{room}/say", {"text": "sleepfirst 6\nsay the answer"})
    until(lambda: h.ok("GET", f"/api/rooms/{room}")["answering"], "an agent of the team chat to answer", 20, 0.1)
    h.kill(signal.SIGTERM)

    h.accept = False
    h.env["WORKROOM_RULES_COMMANDS"] = "allow"
    h.start()
    check(h.ok("GET", "/api/consent")["accepted"] is False, "the new start has \"Before you start\" accepted again")
    clock.write_text("7200")
    time.sleep(3)  # more than one look at the clock (each second here): give a start that must NOT come the time to show
    v = h.task(t)
    wrong = [e["data"]["text"] for e in v["events"] if e["kind"] == "note" and e["data"].get("error")]
    check(v["task"]["waits"]["for"] == "consent" and "goes on by itself" in v["task"]["waits"]["why"] and [x["state"] for x in v["turns"]] == ["interrupted"]
          and len(v["queued"]) == 1 and not wrong,
          "two hours later the cut turn and the message still wait for it, and nothing was given up", str([v["task"]["waits"], v["queued"], wrong])[:900])
    r = h.ok("GET", f"/api/rooms/{room}")
    check(r["next"] == ["Alpha", "Beta"] and not any("could not answer" in l["text"] for l in r["lines"]),
          "and so do the agents of a team chat it cut", str([r["next"], r["lines"]])[:600])

    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    v = h.wait(t, lambda v: idle(v) and "asked meanwhile" in says(v), secs=30)
    check("the cut one is done" in says(v) and says(v).index("the cut one is done") < says(v).index("asked meanwhile") and not v["queued"],
          "once it is accepted the cut turn goes on by itself, and the message goes after it", str(says(v)))
    r = until(lambda: [r for r in [h.ok("GET", f"/api/rooms/{room}")] if not r["answering"] and not r["next"]], "the team chat to settle", 40)[0]
    check([l["name"] for l in r["lines"] if l["who"] == "agent"] == ["Alpha", "Beta"], "and the team chat's agents answer", str(r["lines"])[:600])

    # A setting changed while Workroom runs asks for it again too. A message to another agent waits for it, and then starts that agent.
    asked = h.new_task(p, "say ready", title="Asked", start=True); h.wait(asked, lambda v: idle(v) and v["turns"])
    asks = h.new_task(p, "waitfor go\nwr send_message " + json.dumps({"to": asked, "text": "say blue", "needs_reply": True}), title="Asks", start=True)
    h.wait(asks, lambda v: v["task"]["state"] == "working")
    h.ok("POST", "/api/settings", {"key": "rules.other_tools", "value": "allow"})
    h.go(asks)
    h.wait(asks, lambda v: idle(v) and v["turns"])
    # The message goes on once the clock has seen that it is not accepted, and then that it is. So first a whole look of the
    # clock: each makes the backup of a new day at its end, and the second of two began after the first had ended.
    backups = lambda: len(h.entries("workroom.backup"))
    for days in (1, 2):
        before = backups()
        clock.write_text(str(7200 + days * 24 * 3600))
        until(lambda: backups() > before, "a look at the clock", 30, 0.1)
    waited = h.ok("GET", "/api/consent")["accepted"] is False and len(h.task(asked)["turns"]) == 1
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    v = h.wait(asked, lambda v: idle(v) and len(v["turns"]) == 2, secs=30)
    check(waited and v["turns"][-1]["state"] == "done", "a message to another agent waits for it as well, and then starts that agent", str(says(v)))
