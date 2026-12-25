"""The flow check's `tries_counted` part, in a Workroom of its own: `flow.py WORKROOM --only tries_counted` runs it alone.
What the parts share is in flowlib.py."""
import json, sqlite3
from urllib.parse import urlencode
from flow_agent_notes import suggest
from flow_trials import agents_in
from flowlib import check, idle, until

near = lambda a, b: a is not None and abs(a - b) < 0.006


# fits: crates/workroom/src/track/count.rs crates/workroom/src/engine/attempts_view.rs crates/workroom/src/engine/trials.rs
# seconds: 30
def tries_counted(base, others):
    """What the choices say in an agent's record: two works where one was kept, one where none was, one still open and a
    trial of a suggestion. An attempt that was only compared is no dropped task, and its cost is said by itself. And the
    time an attempt worked is without the time it waited for the person's answer; a task first run on another model than
    the agent's is said with what it ran on."""
    a, _, _ = agents_in(base, "tc")
    h = a.h; others.append(h)
    p = a.project
    state = lambda t: h.task(t)["task"]["state"]

    def numbers(agent):
        def read():
            got = h.ok("GET", "/api/track-record?" + urlencode({"agent": agent}))
            return None if got["counting"] else got
        return until(read, "the counting to end")

    def give(prompt):
        made = h.ok("POST", f"/api/projects/{p}/tries", {"title": "Same work", "prompt": prompt, "mode": "accept-edits", "attempts": [{"agent": "ada"}, {"agent": "ben"}]})
        h.ok("POST", f"/api/projects/{p}/tries/{made['id']}/start")
        return made["id"], [x["task"] for x in made["attempts"]]

    def choose(work, keep):
        n, t = work
        for x in t:
            h.wait(x, idle)
        body = ("none", {}) if keep is None else ("keep", {"task": t[keep]})
        h.ok("POST", f"/api/projects/{p}/tries/{n}/{body[0]}", body[1])
        gone = [x for i, x in enumerate(t) if i != keep]
        until(lambda: all(state(x) == "discarded" for x in gone), "the others to be discarded")

    # One that waits for the person, all along the rest: its time is looked at below.
    waits = give("ask Which colour?|Red|Blue\ncost 1.0")
    asked = [h.wait(x, lambda v: v["permissions"])["permissions"][0]["id"] for x in waits[1]]

    # Ada: a task of its own on another model than its file names, with a suggestion, which is dropped.
    first, _ = a.run("ada", "cost 1.0", suggest(text="Measure twice."), title="Count the stock", model="haiku")
    works = [give("cost 1.0\nwritenow r.txt done") for _ in range(3)]
    for work, keep in zip(works, (0, 1, None)):
        choose(work, keep)
    kept = works[0][1][0]
    status, said = h.finish(kept)
    check(status == 200, "the kept attempt is finished as any task is", str(said))
    s = a.waiting()[0]
    offer = a.offer(s)
    ran = offer["tasks"][0]["ran"]
    check(offer["now"]["runs_as"] == "claude" and offer["now"]["model"] == "" and offer["now"]["runs_as_name"] and ran["model"] == "haiku" and ran["runs_as_name"] == offer["now"]["runs_as_name"],
          "the card is told what both attempts will run on, and that the first time it was another model", json.dumps(offer))
    own, _ = a.run("ada", "say it", title="On its own model")
    check([x["ran"] for x in a.offer(s)["tasks"] if x["id"] == own] in ([None], []), "a task that ran on the agent's own is said with nothing", json.dumps(a.offer(s)))
    h.ok("POST", f"/api/tasks/{own}/discard")
    _, trial = a.start(s, first)
    a.ended(trial)
    a.dismiss(s); a.discarded(trial)
    h.ok("POST", f"/api/tasks/{first}/discard")
    until(lambda: state(first) == state(own) == "discarded", "both tasks of its own to be discarded")

    # Ada's tasks: the two of its own, dropped; the kept one, finished; the open one.
    r = numbers("ada")
    n, m = r["numbers"], r["numbers"]["cost"]
    check([n[k] for k in ("tasks", "finished", "dropped", "open")] == [4, 1, 2, 1], "an attempt that was not kept is no task, and a trial's are none", json.dumps(n))
    check(n["given"] == {"times": 2, "kept": 1, "none": 1}, "given beside others twice where one was kept, and once where none was", json.dumps(n["given"]))
    check(m["not_kept"]["attempts"] == 2 and m["not_kept"]["trials"] == 2 and m["not_kept"]["usd"] >= 2.0 and m["each_finished_of"]["finished"] == 1 and m["each_finished_of"]["dropped"] == 2,
          "what they cost is said by itself, and not in what a finished task cost", json.dumps(m))
    # The total has all of it: the finished one, its two dropped ones, those beside them, and the open one so far.
    every = [x["id"] for x in r["tasks"]]
    check(sorted(every) == sorted([first, own, kept, waits[1][0]]), "the list under it holds the tasks, not the ones that were compared", str(every))
    rest = sum(x["cost_usd"] or 0 for x in r["tasks"]) if "cost_usd" in r["tasks"][0] else None
    check(rest is None or near(m["usd"], rest + m["not_kept"]["usd"]), "the total is the tasks' and theirs", json.dumps([m, rest]))
    ben = numbers("ben")["numbers"]
    check([ben[k] for k in ("tasks", "dropped", "open")] == [2, 0, 2] and ben["given"] == {"times": 2, "kept": 1, "none": 1} and ben["cost"]["not_kept"]["trials"] == 0,
          "the other one's record says the same of its side", json.dumps(ben))

    # ---------------------------------------------------------------------------------- worked, without the wait
    page = lambda: [x["worked"] for x in h.ok("GET", f"/api/projects/{p}/tries/{waits[0]}")["attempts"]]
    before = page()
    check(all(w["since"] is None for w in before), "while it waits for an answer it does not work", json.dumps(before))
    for i in asked:
        h.ok("POST", f"/api/permissions/{i}/answer", {"decision": "allow", "answers": {"Which colour?": "Red"}})
    for x in waits[1]:
        h.wait(x, idle)
    # As if it had waited an hour: only the times of the turn and of the question are moved, as no test waits so long.
    h.kill()
    db = sqlite3.connect(h.home / "workroom.db")
    db.execute("UPDATE turns SET started_ts = started_ts - 3600 WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?)", (waits[1][0],))
    db.execute("UPDATE permissions SET asked_ts = asked_ts - 3600 WHERE task_id = ?", (waits[1][0],))
    db.commit(); db.close()
    h.start()
    turn = h.task(waits[1][0])["turns"][0]
    worked = page()[0]
    check(turn["ended_ts"] - turn["started_ts"] >= 3600 and worked["since"] is None and worked["secs"] < 600,
          "a turn that waited an hour for its answer did not work an hour, and the task's own page still says when it began", json.dumps([worked, turn["started_ts"], turn["ended_ts"]]))
