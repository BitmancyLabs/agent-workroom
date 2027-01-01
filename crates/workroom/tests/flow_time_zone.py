"""The flow check's `time_zone` part, in a Workroom of its own: `flow.py WORKROOM --only time_zone` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import answer_all, check, new_repo, until, Workroom

ASKS = 'echo "zone $(date +%Z), TZ ${TZ-not set}"'


# fits: crates/workroom/src/engine/session/making.rs crates/workroom/src/engine/session/env.rs
def time_zone(base, others):
    """An agent's own commands count in the zone Workroom counts in, told by its name; the project's check counts in UTC
    and is told none, so it gives the same result on every computer."""
    h = Workroom(base / "h-zone", {"TZ": "Pacific/Kiritimati"}).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-zone"))})["id"]
    h.ok("POST", f"/api/projects/{project}/check-command", {"command": ASKS})
    t = h.new_task(project, f"write made.txt some work\nbash {ASKS}", title="What day it is", start=True)
    v = answer_all(h, t)
    said = json.dumps([e["data"] for e in v["events"] if e["kind"] in ("result", "tool_result")])
    check("zone +14, TZ Pacific/Kiritimati" in said, "an agent's commands count in the person's zone", said[-600:])

    ran = until(lambda: [e["data"] for e in h.task(t)["events"] if e["kind"] == "check" and e["data"]["state"] != "running"], "the check to end", 60)[-1]
    check(ran["state"] == "passed" and "zone UTC, TZ not set" in ran["output"], "the project's check counts in UTC and is told no zone", json.dumps(ran)[:600])
