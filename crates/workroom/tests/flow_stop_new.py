"""The flow check's `stop_new` part, in a Workroom of its own: `flow.py WORKROOM --only stop_new` runs it alone.
What the parts share is in flowlib.py."""
import base64, hashlib, hmac, http.client, json, math, os, time
from flowlib import answer_all, check, idle, new_repo, open_gate, rested, step_yaml, until, workflow_yaml, GATE, Workroom


# fits: crates/workroom/src/engine/actions/room.rs crates/workroom/src/engine/starts_after.rs
# seconds: 45
def stop_new(base, others):
    """`stop_new_when_waiting`: while so many items of a workflow wait for the person, it begins nothing new; what has
    begun goes on, and what the person starts starts. Which items count as waiting, one of each kind, and which do not.
    What a schedule, a webhook, a coordinator, another workflow and the end of other tasks begin is held, each says why,
    and it begins by itself once fewer wait."""
    cfg = base / "stop-settings" / "config.toml"
    cfg.parent.mkdir(parents=True)
    clock = base / "stop-clock"
    # An item from outside that waits to be let in is made while the setting says so; then such items run by themselves.
    cfg.write_text('[intake]\nschedules = "on"\n')
    h = Workroom(base / "h-stop", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_CLOCK_FILE": str(clock),
                                   "WORKROOM_TEST_LEAD_SETTLE_MS": "600000"}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-stop"))})["id"]
    p2 = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-stop-2"))})["id"]
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": GATE, "when": "asked"})
    tasks = lambda: h.ok("GET", "/api/state")["tasks"]
    row = lambda t: next(x for x in tasks() if x["id"] == t)
    line = lambda t: row(t)["line"]
    step = lambda t: row(t)["step"]
    titled = lambda title: until(lambda: next((t["id"] for t in tasks() if title in t["title"]), None), f"the item {title}")
    begun = lambda t: bool(h.task(t)["turns"])
    outcome = lambda t, word: h.ok("POST", f"/api/tasks/{t}/outcome", {"word": word})

    def calm(limit):
        """An agent works on an item; its outcome says where it goes."""
        top = f"stop_new_when_waiting: {limit}\n" if limit else ""
        return top + workflow_yaml("calm", "work",
            step_yaml("work", "Working", "active", on={"enter": ["start_agent"], "turn_end": ["use_outcome"]},
                      outcomes={"done": "ready", "rest": "rest", "test": "test", "end": "end"}),
            step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"ok": "end"}),
            step_yaml("rest", "Resting", "active"),
            step_yaml("test", "Testing", "active", on={"enter": ["run_check"]}, outcomes={"ok": "end", "failed": "end"}),
            step_yaml("end", "End", "done")) + (
            "\nschedules:\n  - id: tick\n    cron: \"* * * * *\"\n    title: By the clock\n    prompt: waitfor go\n    project: letters\n")

    def save(limit):
        h.ok("POST", "/api/orgs/default/workflows/calm", {"text": calm(limit), "base_sha": h.ok("GET", "/api/orgs/default/workflows/calm")["sha"]})

    h.ok("POST", "/api/orgs/default/workflows", {"text": calm(1)})
    h.ok("POST", "/api/hooks", {"id": "inbox", "project_id": p, "workflow": "calm", "title": "/title"})
    key = base64.b64decode(h.ok("POST", "/api/hooks/inbox/secret")["secret"].split("_", 1)[1])

    def hook(title):
        body, now = json.dumps({"title": title}).encode(), int(time.time())
        sig = base64.b64encode(hmac.new(key, f"{title}.{now}.".encode() + body, hashlib.sha256).digest()).decode()
        host = h.url.split("//")[1]
        c = http.client.HTTPConnection(host, timeout=30)
        c.request("POST", "/hooks/inbox", body=body, headers={"Host": host, "webhook-id": title, "webhook-timestamp": str(now),
                                                              "webhook-signature": f"v1,{sig}", "content-type": "application/json"})
        return json.loads(c.getresponse().read())["task"]

    outside = hook("not-let-in")
    check(h.task(outside)["workflow"]["held"] and line(outside) is None, "an item from outside that is not let in waits to be let in, not for room")
    h.kill()
    cfg.write_text(cfg.read_text().replace("[intake]\n", '[intake]\nhooks_start = "run"\n'))
    h.start()

    # One of each kind that waits for the person, all made by the person: each begins, however many wait already.
    def made(title, text, want):
        t = h.new_task(p, text, title=title, workflow="calm")
        h.wait(t, want)
        return t
    at_rest = lambda where: (lambda v: rested(v) and v["turns"] and v["task"]["step"] == where)
    asks = made("Asks", "outcome done", at_rest("ready"))
    stopped = made("Stopped", "say no word", lambda v: rested(v) and v["workflow"]["needs_person"])
    question = made("Question", "ask Which|A|B\noutcome end", lambda v: v["permissions"])
    wants = made("Permission", "bash echo hi\noutcome end", lambda v: v["permissions"])
    rests = made("Rests", "outcome rest", at_rest("rest"))
    done = made("Done", "writenow f.txt f\noutcome end", at_rest("end"))
    # And of each kind that does not: at work, waiting for the check, ended with nothing to finish, not begun.
    works = made("Works", "waitfor go\noutcome done", lambda v: v["turns"])
    testing = made("Tests", "outcome test", lambda v: (v["workflow"]["running"] or {}).get("action") == "run_check")
    made("Nothing left", "outcome end", at_rest("end"))
    after = h.new_task(p, "waitfor go", title="After", workflow="calm", after=[asks])
    check(line(after)["for"] == "after", "one that starts after another task waits for that")

    # Another workflow makes an item there: it waits, and says for what. In another project it begins.
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("maker", "make",
        step_yaml("make", "Making", "active", on={"enter": ["create_items: [{title: Made one, prompt: waitfor go, workflow: calm}]"]}),
        step_yaml("end", "End", "done"))})
    h.new_task(p, "make", title="Maker", workflow="maker")
    one = titled("Made one")
    until(lambda: line(one), "the item another workflow made to wait")
    why = lambda n, limit=1: f"{n} item{'s wait' if n != 1 else ' waits'} for you, and nothing new starts while {limit} or more do."
    v = h.wait(one, lambda v: not v["workflow"]["busy"])
    check(line(one)["words"] == "Waiting to start: it is next" and line(one)["why"] == why(6) and line(one)["for"] == "start" and line(one)["begins"],
          "six kinds wait for the person and count, the others do not; the new item says how many", json.dumps(line(one)))
    bells = [n for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == one]
    standing = h.ok("GET", f"/api/tasks/{one}/status")["standing"]
    check(row(one)["state"] == "new" and not v["turns"] and not v["sessions"] and not v["workflow"]["waiting"] and not v["workflow"]["needs_person"] and not bells and standing == "waits_for_room",
          "it has started nothing, takes nothing and asks nobody", json.dumps([v["workflow"], bells, standing])[:900])
    h.new_task(p2, "make", title="Maker elsewhere", workflow="maker")
    there = until(lambda: next((t["id"] for t in tasks() if t["title"] == "Made one" and t["project_id"] == p2), None), "the item in the other project")
    h.wait(there, lambda v: v["turns"])
    check(line(there) is None, "in another project the same workflow begins its item: each counts for itself")

    # A webhook, a coordinator and the clock.
    two = hook("from-outside")
    until(lambda: line(two), "the webhook's item to wait")
    lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make"})["task"]
    h.wait(lead, idle)
    h.prompt(lead, "wr start_task " + json.dumps({"title": "By the lead", "prompt": "waitfor go", "workflow": "calm"}))
    v = answer_all(h, lead)
    three = titled("By the lead")
    said = json.dumps(v["events"][-6:])
    check("starts by itself when there is room, so do not start it again" in said and "Waiting to start" in said, "the coordinator is told that its task waits, and for what", said[:900])
    h.ok("POST", f"/api/projects/{p}/settings", {"key": "intake", "value": "letters"})
    left = 60 - time.time() % 60
    (base / "stop-clock.new").write_text(f"{math.ceil(max(left - 2, 0))}\n"); os.replace(base / "stop-clock.new", clock)
    four = titled("By the clock")
    until(lambda: line(four), "the schedule's item to wait")
    check([line(t)["ahead"] for t in (one, two, three, four)] == [0, 1, 2, 3] and not any(begun(t) for t in (one, two, three, four)),
          "what a webhook, a coordinator and a schedule make waits too, in the order it came", json.dumps([line(t) for t in (one, two, three, four)]))

    # One that waits for a task that itself waits for room says so.
    chained = h.new_task(p, "say chained", title="Chained", after=[one])
    check("“Made one” waits for room in its workflow first" in json.dumps(line(chained), ensure_ascii=False), "a task that comes after one that waits for room says so", json.dumps(line(chained), ensure_ascii=False))

    # What has begun goes on, and then counts; each that is dealt with counts no more.
    count = lambda n, what: check(until(lambda: line(one)["why"] == why(n) and line(one), f"{n} to wait: {what}"), what)
    h.go(works)
    h.wait(works, at_rest("ready"))
    count(7, "an item that had begun goes on to its next step, and then counts")
    outcome(works, "ok"); count(6, "a step that asks counts until it is answered")
    outcome(asks, "ok")
    until(lambda: line(after) and line(after)["for"] == "start", "the item whose tasks have finished to wait for room")
    check(not begun(after), "one whose tasks have finished is new work too, and waits like it")
    count(5, "one that waits to start counts as none that waits for the person")
    h.move(stopped, "end"); count(4, "an item whose workflow stopped counts")
    h.move(rests, "end"); count(3, "an item that rests where nothing goes on by itself counts")
    for t in (question, wants):
        v = h.task(t)
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow", "answers": {"Which": "A"}})
        h.wait(t, at_rest("end"))
    count(1, "a question and a permission an agent asks for count")
    open_gate(h)
    h.wait(testing, at_rest("end"))
    count(1, "an item that waits for the check does not count")

    # Let in by the person, the item from outside begins, though the limit is reached.
    h.ok("POST", f"/api/tasks/{outside}/release")
    h.wait(outside, lambda v: v["turns"] and rested(v))
    check(line(outside) is None and line(one)["for"] == "start", "an item the person lets in begins all the same")
    h.ok("POST", f"/api/tasks/{outside}/discard")

    # By hand it goes through, and first in line is who was let go first; all this stays after a restart.
    h.ok("POST", f"/api/tasks/{two}/discard")
    h.ok("POST", f"/api/tasks/{three}/start")
    h.wait(three, lambda v: v["turns"] and v["turns"][-1]["state"] == "running")
    h.ok("POST", f"/api/tasks/{after}/line/first")
    places = lambda: [line(t)["ahead"] for t in (after, one, four)]
    check(places() == [0, 1, 2] and line(three) is None, "the person starts one all the same, and lets another go first", str(places()))
    h.kill(); h.start()
    check(places() == [0, 1, 2] and not begun(one), "after a restart they wait in the same order", str(places()))

    # The last one is finished: all that waited begin, by themselves.
    until(lambda: h.finish(done)[0] == 200, "the item with work to be finished")
    for t in (after, one, four):
        h.wait(t, lambda v: v["turns"] and v["turns"][-1]["state"] == "running")
    check([line(t) for t in (after, one, four)] == [None] * 3 and len(h.task(one)["turns"]) == 1
          and [e["detail"]["what"] for e in h.entries("workflow.room", task=one)] == ["waits for room", "begins"],
          "once fewer wait than the limit, what waited begins by itself, once", json.dumps([e["detail"] for e in h.entries("workflow.room", task=one)])[:600])

    # Held by both limits: one reason at a time.
    h.ok("POST", "/api/orgs/default/workflows", {"text": "stop_new_when_waiting: 1\n" + workflow_yaml("both", "work",
        step_yaml("work", "Working", "active", max_items=1, on={"enter": ["start_agent"], "turn_end": ["use_outcome"]}, outcomes={"done": "ready", "end": "end"}),
        step_yaml("ready", "Ready", "waiting", on={"enter": ["wait_for_person"]}, outcomes={"ok": "end"}),
        step_yaml("end", "End", "done"))})
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("maker-both", "make",
        step_yaml("make", "Making", "active", on={"enter": ["create_items: [{title: Held twice, prompt: waitfor go, workflow: both}]"]}),
        step_yaml("end", "End", "done"))})
    yours = h.new_task(p, "outcome done", title="Yours", workflow="both"); h.wait(yours, at_rest("ready"))
    busy = h.new_task(p, "waitfor go\noutcome end", title="Busy", workflow="both"); h.wait(busy, lambda v: v["turns"])
    h.new_task(p, "make", title="Maker of both", workflow="maker-both")
    twice = titled("Held twice")
    until(lambda: line(twice), "the item to wait")
    first = line(twice)
    outcome(yours, "ok")
    until(lambda: line(twice)["for"] == "step", "it to wait for the step only")
    then = line(twice)
    check(first["for"] == "start" and "Waiting to start" in first["words"] and "At most" not in first["why"] and then["words"] == "Waiting for room in Working: it is next" and "for you" not in then["why"],
          "an item both limits hold says one reason at a time", json.dumps([first, then]))
    h.go(busy)
    h.wait(twice, lambda v: v["turns"])
    check(line(twice) is None, "and begins once neither holds it")

    # An item whose turn waits for its account counts in its step, and not as one that waits for the person.
    cut = h.new_task(p2, "limit 7200\noutcome done", title="Cut by a limit", workflow="both")
    h.wait(cut, lambda v: idle(v) and v["task"]["waits"])
    h.new_task(p2, "make", title="Maker of both", workflow="maker-both")
    behind = until(lambda: next((t["id"] for t in tasks() if t["title"] == "Held twice" and t["project_id"] == p2), None), "the item it made")
    until(lambda: line(behind), "that item to wait")
    check(line(behind)["for"] == "step" and "for you" not in line(behind)["why"], "an item that waits for its account to go on counts in its step, not as one that waits for the person", json.dumps(line(behind)))
