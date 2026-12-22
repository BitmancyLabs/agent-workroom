"""The flow check's `waiting_asks` part, in a Workroom of its own: `flow.py WORKROOM --only waiting_asks` runs it alone.
What the parts share is in flowlib.py."""
import json, time
from flowlib import answer_all, check, idle, new_repo, record_of, says, Workroom


# seconds: 7
def waiting_asks(base, others):
    """An agent asks for several things at once, and the person allows one of them always. Those that waited and are
    covered by it go ahead without being asked about again, in the task or, allowed for the project, in each task of
    the project; what it does not cover (another command, a command that goes on after a covered one, another
    project's task) goes on waiting for the person."""
    h = Workroom(base / "h-waiting").start(); others.append(h)
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-waiting-a"))})["id"]
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-waiting-b"))})["id"]

    def asking(project, prompt, n):
        t = h.new_task(project, prompt, title="Asks", mode="ask", start=True)
        return t, h.wait(t, lambda v: len(v["permissions"]) == n)["permissions"]

    def commands(t):
        return sorted(p["input"]["command"] for p in h.task(t)["permissions"])

    # For the task: "always" for one request answers the others it covers.
    t, waits = asking(pa, "bashall touch a1|touch a2|touch a3 && rm -rf left|rm -f zz|touch a4", 5)
    beside, _ = asking(pa, "bashall touch b1", 1)
    first = next(p for p in waits if p["input"]["command"] == "touch a1")
    h.ok("POST", f"/api/permissions/{first['id']}/answer", {"decision": "allow_always", "scope": "task", "prefix": "touch"})
    v = h.wait(t, lambda v: len(v["permissions"]) <= 2)
    # Nothing more must be answered: give one the time it would take to show.
    time.sleep(1.0)
    check(commands(t) == ["rm -f zz", "touch a3 && rm -rf left"],
          "an always-allow lets the covered requests that waited go ahead; what it does not cover still waits", str(commands(t)))
    check(commands(beside) == ["touch b1"], "given for the task, it answers nothing in another task", str(commands(beside)))
    by_rule = [e["data"] for e in h.task(t)["events"] if e["kind"] == "answer" and e["data"].get("by") == "rule"]
    check(len(by_rule) == 2 and all(d["decision"] == "allow" for d in by_rule)
          and len([d for d in record_of(h, t, "permission.rule") if d.get("permission")]) == 2
          and len(record_of(h, t, "permission.answer")) == 1,
          "the conversation and the record say that a rule answered them, and that the person answered one",
          json.dumps([by_rule, record_of(h, t, "permission.rule"), record_of(h, t, "permission.answer")])[:900])
    v = answer_all(h, t, "deny")
    said = [s for s in says(v) if s.startswith("ran ")]
    check(said == ["ran touch a1, touch a2, touch a4; not run touch a3 && rm -rf left, rm -f zz"],
          "the agent ran what was allowed and nothing else", str(said))
    answer_all(h, beside)

    # For the project: in each of its tasks that waits, and in no other project's.
    one, waits = asking(pa, "bashall mkdir d1", 1)
    two, _ = asking(pa, "bashall mkdir d2|rm -f zz", 2)
    other, _ = asking(pb, "bashall mkdir d3", 1)
    h.ok("POST", f"/api/permissions/{waits[0]['id']}/answer", {"decision": "allow_always", "scope": "project", "prefix": "mkdir"})
    h.wait(two, lambda v: len(v["permissions"]) <= 1)
    h.wait(one, idle)
    time.sleep(1.0)
    check(commands(two) == ["rm -f zz"] and commands(other) == ["mkdir d3"],
          "allowed for the project, it answers the covered requests of the project's other tasks, and none of another project's",
          f"{commands(two)} {commands(other)}")
    for t in (two, other):
        answer_all(h, t, "deny")

    # An allow for once covers nothing else.
    t, waits = asking(pb, "bashall touch c1|touch c2", 2)
    h.ok("POST", f"/api/permissions/{waits[0]['id']}/answer", {"decision": "allow"})
    time.sleep(1.0)
    check(len(commands(t)) == 1, "an allow for once answers that one request alone", str(commands(t)))
    answer_all(h, t)
