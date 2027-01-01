"""The flow check's `server_off` part, in a Workroom of its own: `flow.py WORKROOM --only server_off` runs it alone.
What the parts share is in flowlib.py.

The clock by which Workroom asks a server again is moved, never waited out."""
import json, pathlib, signal, threading, time
from flow_account_limits import Clocked
from flowlib import check, git, idle, ModelServer, record_of, says, until

# Longer than any pause between two looks (`pause` in server_off.rs).
LOOK = 61


# seconds: 40
def server_off(base, others):
    """A model server of the person's own is off: what needs it waits in line, says so, and goes on by itself once the
    server answers; a turn that it cut starts again; a request that brings it down each time is left to the person."""
    server, spare = ModelServer(), ModelServer()
    # While this file is there, a start stops right after it has asked its server.
    hold = base / "server-off-hold"
    try:
        w = Clocked(base, others, "server-off", {"WORKROOM_TEST_SERVER_HOLD": str(hold)})
        h, project = w.h, w.project
        accept = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        h.ok("POST", "/api/accounts", {"id": "mine", "kind": "claude", "label": "Mine", "base_url": f"http://127.0.0.1:{server.port}", "model": "stand-in-qwen", "offer": True})
        accept()
        line = lambda t: h.task(t)["task"]["line"]
        waits = lambda t: until(lambda: (line(t) or {}).get("for") == "server" and line(t), f"task {t} to wait for its server")
        notes = lambda t: [e["data"]["text"] for e in h.task(t)["events"] if e["kind"] == "note"]
        look = lambda: w.move_to(int(time.time()) + w.ahead + LOOK)
        new = lambda prompt, title: h.new_task(project, prompt, title=title, kind="mine")
        started = lambda prompt, title: h.new_task(project, prompt, title=title, kind="mine", start=True)
        rested = h.wait(started("model hi", "Was there"), lambda v: idle(v) and v["turns"])["task"]["id"]

        # Off before anything starts: a new task, a message and a quick chat wait, and none of them fails.
        # The first start stands still between its look at the server and its place in line, where nothing waits for the
        # server yet, while the clock looks at what waits.
        server.down()
        a = new("model hello", "Waits from the start")
        hold.write_text("")
        got = []
        starts = threading.Thread(target=lambda: got.append(h.call("POST", f"/api/tasks/{a}/start")), daemon=True)
        starts.start()
        until(lambda: hold.read_text() == "waits", "the start to have asked its server")
        time.sleep(2.5)  # two looks of the clock, one each second
        hold.unlink(); starts.join(30)
        status, said = got[0]
        l = waits(a)
        check(status == 200 and l["words"] == "Waiting for its model server" and "the model server of Mine doesn't answer (since " in l["why"] and not h.task(a)["turns"],
              "a task whose model server is off waits, and says for what", f"{status} {json.dumps(l)}")
        check(any("doesn't answer" in n and "It starts by itself once the server answers." in n for n in notes(a)) and h.task(a)["task"]["state"] == "new",
              "it says that it starts by itself, and is not said to have failed", str(notes(a)))
        q = h.ok("POST", f"/api/tasks/{rested}/prompt", {"text": "model later"})
        chat = h.ok("POST", "/api/chats", {"title": "A chat", "prompt": "model from the chat", "kind": "mine"})["id"]
        check(waits(rested) and waits(chat) and len(h.task(rested)["turns"]) == 1 and [m["text"] for m in h.task(rested)["queued"]] == ["model later"],
              "a message waits with it and can still be changed, and so does a quick chat", str(q)[:300])
        status, said = h.call("POST", f"/api/tasks/{a}/line/now")
        check(status == 409 and "the model server of Mine" in said["error"], "nobody can start it before the server is there, and is told why", f"{status} {said}")
        out = new("model never", "Taken out")
        h.ok("POST", f"/api/tasks/{out}/start"); waits(out)
        h.ok("POST", f"/api/tasks/{out}/line/out")
        other = h.new_task(project, "say on the sign-in", title="On another account", start=True)
        check(h.wait(other, lambda v: idle(v) and v["turns"])["turns"][-1]["state"] == "done", "a task on another account is not held up")

        # Workroom ends and starts again meanwhile; then the server is up, but still loads.
        h.kill(signal.SIGTERM); h.start()
        check(all(waits(t) for t in (a, rested, chat)) and not h.task(a)["turns"] and line(out) is None, "after a restart of Workroom they wait still, but for the one taken out")
        server.loading = True; server.up(); look()
        l = until(lambda: "loading" in (line(a) or {}).get("why", "") and line(a), "the task to say that the server loads")
        check("is still loading its model" in l["why"] and not h.task(a)["turns"], "a server that loads its model is waited for too, and that is said", json.dumps(l))
        server.loading = False; look()
        done = {t: h.wait(t, lambda v, n=n: idle(v) and len(v["turns"]) == n) for t, n in ((a, 1), (rested, 2), (chat, 1))}
        check(all(v["turns"][-1]["state"] == "done" and says(v)[-1].startswith("model said: pong") for v in done.values()) and not h.task(out)["turns"],
              "once the server answers, all of them start by themselves", str({t: says(v)[-1:] for t, v in done.items()}))

        # The server falls while a turn runs.
        server.falls = 1
        b = started("writenow kept.txt before\nmodelorfail go on", "Cut")
        waits(b)
        v = h.task(b)
        check([t["state"] for t in v["turns"]] == ["failed"] and any("stopped answering, which cut this turn" in n for n in notes(b)) and v["task"]["state"] == "idle"
              and not [n for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == b],
              "a turn that its server cut waits for the server, and the person is not told that it failed", str(notes(b)[-3:]))
        h.ok("POST", f"/api/tasks/{b}/prompt", {"text": "say after it"})
        server.up(); look()
        # The message is given to the turn that runs, or goes after it.
        v = h.wait(b, lambda v: idle(v) and "after it" in says(v))
        sent = h.entries("prompt.send", task=b)
        check({t["state"] for t in v["turns"][1:]} == {"done"} and "its model server stopped answering" in v["turns"][1]["prompt"]
              and v["turns"][1]["prompt"].endswith("modelorfail go on") and says(v).index("after it") > next(i for i, x in enumerate(says(v)) if x.startswith("model said: pong"))
              and [f["path"] for f in h.ok("GET", f"/api/tasks/{b}/diff")["files"]] == ["kept.txt"],
              "once it answers, the cut turn starts again with its request, and the message comes after it", str([t["prompt"][:80] for t in v["turns"]]) + str(says(v)))
        check([e["detail"].get("server_cuts") for e in sent][:2] == [0, 1] and sent[1]["actor"] == "person" and len(record_of(h, b, "turn.server_off")) == 1,
              "the record says why it started again, for whoever asked it", str([(e["actor"], e["detail"].get("server_cuts")) for e in sent]))

        # A request that brings the server down each time.
        server.falls = 3
        c = started("modelorfail too much", "Brings it down")
        for n in (1, 2):
            waits(c); server.up(); look()
            h.wait(c, lambda v: len(v["turns"]) == n + 1)
        v = h.wait(c, idle)
        until(lambda: any("3 times in a row" in n for n in notes(c)), "the task to say that it is left to the person")
        server.up(); look(); time.sleep(3)  # give a start that must NOT come the time to show
        v = h.task(c)
        check([t["state"] for t in v["turns"]] == ["failed"] * 3 and v["task"]["line"] is None and v["turns"][2]["prompt"].count("modelorfail too much") == 1,
              "after three runs it is left to the person, who is told why", str([t["state"] for t in v["turns"]]) + str(notes(c)[-1:]))
        check(v["turns"][2]["prompt"].count("Your last turn was cut off") == 1, "the words around the request are not put around it twice", v["turns"][2]["prompt"])

        # A turn that fails while the server is there is a failed turn, as ever.
        d = h.wait(started("fail", "Fails by itself"), lambda v: idle(v) and v["turns"])
        check([t["state"] for t in d["turns"]] == ["failed"] and d["task"]["line"] is None and not record_of(h, d["task"]["id"], "turn.server_off"),
              "a turn that failed for its own reason is not started again")

        # A server that says nothing: it is asked for some seconds after the turn failed, and the turn runs until then for
        # everybody else. A stop is a stop, a message waits its turn, and a start of Workroom finds a turn that was cut.
        def hanging(title):
            t = started("say begin\nwaitfor go\nmodelorfail go on", title)
            h.wait(t, lambda v: "begin" in says(v))
            asked = server.met
            server.goes_on.clear(); server.hangs.set()
            h.go(t)
            until(lambda: server.met > asked + 1, "the server to be asked after the turn failed")
            return t
        def goes_on(t):
            """The turn that was started again says "begin" and waits once more."""
            h.wait(t, lambda v: says(v).count("begin") == 2, secs=60)
            h.go(t)
        def answers():
            server.hangs.clear(); server.goes_on.set()
        f = hanging("Stopped while the server is asked")
        status, said = h.call("POST", f"/api/tasks/{f}/stop")
        answers()
        v = h.wait(f, idle)
        time.sleep(2)  # give a start that must NOT come the time to show
        v = h.task(f)
        check(status == 200 and [t["state"] for t in v["turns"]] == ["stopped"] and v["task"]["line"] is None, "a stop while the server is asked ends the turn for good",
              f"{status} {said} {[t['state'] for t in v['turns']]}")
        f = hanging("Written to while the server is asked")
        h.ok("POST", f"/api/tasks/{f}/prompt", {"text": "say after the cut"})
        server.down(); answers(); waits(f); server.up(); look(); goes_on(f)
        v = h.wait(f, lambda v: idle(v) and "after the cut" in says(v))
        check(says(v).index("after the cut") > next(i for i, x in enumerate(says(v)) if x.startswith("model said: pong")),
              "a message written meanwhile comes after the cut request", str(says(v)))
        # It goes on saying nothing: the cut turn waits, also after a start of Workroom, which knows of no server that is off.
        f = hanging("Its server says nothing for long")
        waits(f)
        h.kill(signal.SIGTERM); asked = server.met; h.start()
        until(lambda: server.met > asked, "the server to be asked for the turn that waits")
        waits(f)
        check([t["state"] for t in h.task(f)["turns"]] == ["failed"], "a cut turn does not start on a server that still says nothing", str(line(f)))
        answers(); look(); goes_on(f)
        v = h.wait(f, lambda v: idle(v) and len(v["turns"]) == 2)
        check(v["turns"][-1]["state"] == "done", "and starts once it answers", str([t["outcome"] for t in v["turns"]]))
        f = hanging("Workroom ends while the server is asked")
        h.kill(signal.SIGKILL); answers(); h.start(); goes_on(f)
        v = h.wait(f, lambda v: idle(v) and len(v["turns"]) == 2, secs=60)
        check(v["turns"][-1]["state"] == "done" and says(v)[-1].startswith("model said: pong"), "a Workroom that ended meanwhile starts the turn again", str([t["state"] for t in v["turns"]]))

        # Work that was done but could not be committed is the person's to look at: it is not done a second time.
        f = started("say begin\nwritenow late.txt before\nwaitfor go\nsay finished", "Could not be kept")
        v = h.wait(f, lambda v: "begin" in says(v))
        tree = h.task(f)["task"]["worktree"]
        lock = pathlib.Path(git(tree, "rev-parse", "--absolute-git-dir").strip()) / "index.lock"
        lock.write_text(""); server.down()
        h.go(f)
        v = h.wait(f, lambda v: idle(v) and v["turns"][-1]["state"] == "failed")
        time.sleep(1)
        v = h.task(f)
        check(len(v["turns"]) == 1 and v["task"]["line"] is None and not record_of(h, f, "turn.server_off") and "finished" in says(v),
              "a turn whose work could not be committed is not started again because the server is off too", str([(t["state"], t["outcome"]) for t in v["turns"]]))
        lock.unlink(missing_ok=True)

        # A list of accounts to go on with at a usage limit doesn't send the work from the person's own server to a
        # provider: only another server of their own takes it by itself. The person can still move it.
        h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "mine,claude"}); accept()
        e = started("say went on", "Stays at home")
        waits(e); look(); time.sleep(1)
        check(line(e) and not h.task(e)["turns"] and h.task(e)["task"]["runs_as_name"] == "Mine", "with only a provider's account named to go on with, the task waits for its own server", json.dumps(line(e)))
        h.ok("POST", "/api/accounts", {"id": "second", "kind": "claude", "label": "Second", "base_url": f"http://127.0.0.1:{spare.port}", "model": "stand-in-qwen", "offer": True})
        h.ok("POST", "/api/settings", {"key": "agent.fallback", "value": "mine,claude,second"}); accept()
        look()
        v = h.wait(e, lambda v: idle(v) and v["turns"])
        moved = [n for n in notes(e) if "agent.fallback" in n]
        check(v["turns"][-1]["state"] == "done" and len(moved) == 1 and moved[0].startswith("The model server of Mine doesn't answer, so this item goes on as Second"),
              "with another server of their own in the list, it goes on there", str(moved))
    finally:
        server.close(); spare.close()
