"""The flow check's `finish_online_joins` part, in a Workroom of its own: `flow.py WORKROOM --only finish_online_joins` runs
it alone. What the parts share is in flowlib.py."""
import json, subprocess
from flow_finish_online_failed import Online, notes, told, wait
from flowlib import check, until, WORKROOM


# fits: crates/workroom/src/engine/pull_failed.rs crates/workroom/src/engine/pull_rules.rs crates/workroom/src/engine/check_ci/look.rs
# seconds: 30
def finish_online_joins(base, others):
    """Thrown out of GitHub's line for merging twice, by tests that have nothing to do with it, work joins the line once more
    by itself, says so, and is merged the third time. A wait begun before waits through all of it."""
    w = Online(base, others, "ofj"); h = w.h
    (w.there / "state").write_text("BLOCKED")
    h.ok("POST", f"/api/projects/{w.p}/finish-by", {"online": True, "rules": True})
    t = w.made("writenow page.txt fine", "Page")
    told_to = lambda: (w.there / "log").read_text().count('"--auto"')
    w.online(t, "acme/widget:rules")
    # On only while the work is online: Finish has its own check run here.
    h.ok("POST", f"/api/projects/{w.p}/check-command", {"command": "echo all is well", "quick": "echo looked", "when": "finish", "in_ci": True, "ci_again": True})
    begun = wait(h, t)
    for n, test in ((1, "task times"), (2, "the model proxy")):
        until(lambda: told_to() == n, "GitHub to be told to merge it")
        w.act("line", 7, "main", json.dumps([["Tests", "failure", f"{test} took too long\n##[error]Process completed with exit code 1."]])); w.out()
    until(lambda: told_to() == 3 and w.pulls()[0]["auto"], "it to join the line once more after the second time")
    v = h.task(t)
    said = [e["data"] for e in v["events"] if e["kind"] == "note" and "has it join the line once more" in e["data"].get("text", "")]
    check(len(said) == 1 and "this failed there: Tests. No line of that names a file this task changes" in said[0]["text"]
          and "the model proxy took too long" in said[0]["output"] and "task times" not in said[0]["output"],
          "the conversation says once what failed the second time, and has its lines under Details", json.dumps(notes(v)))
    shown = subprocess.run([WORKROOM, "task", "show", str(t), "--port", h.url.rsplit(":", 1)[1]], env=h.env, capture_output=True, text=True).stdout
    check("has it join the line once more" in shown and w.standing(t) == "online" and not told(v) and len(v["turns"]) == 1,
          "`show` says so while it is in the line, and its agent has nothing", shown)
    w.act("met", 7)
    h.wait(t, lambda v: v["task"]["state"] == "merged")
    waited = begun()
    check(waited[0] == 0 and (w.repo / "page.txt").read_text().strip() == "fine" and not told(h.task(t)), "it is merged the third time, and the wait ends well only then", str(waited))
