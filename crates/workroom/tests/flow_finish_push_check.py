"""The flow check's `finish_push_check` part, in a Workroom of its own: `flow.py WORKROOM --only finish_push_check` runs it
alone. What the parts share is in flowlib.py."""
import json, subprocess
from flow_finish_online_failed import Online
from flowlib import check, until, WORKROOM

FOUND = "page.txt:1: Maple Street"


# fits: crates/workroom/src/engine/push_refused.rs crates/workroom/src/engine/finish_pull.rs crates/workroom/src/engine/finish_line.rs crates/workroom/src/task_cli/*
# seconds: 12
def finish_push_check(base, others):
    """The person's own pre-push check stops a Finish that goes online: what it printed is in the task's conversation and in
    what the command says, and nowhere is it promised where it is not. With the check satisfied the next Finish goes."""
    w = Online(base, others, "fpc"); h = w.h

    def run(*args):
        p = subprocess.run([WORKROOM, "task", *map(str, args), "--port", h.url.rsplit(":", 1)[1]], env=h.env, cwd=base, text=True,
                           stdin=subprocess.DEVNULL, capture_output=True, timeout=90)
        return p.returncode, p.stdout + p.stderr

    hook = w.repo / ".git" / "hooks" / "pre-push"
    # The check at Finish passes; only the push is refused.
    hook.write_text(f"#!/bin/sh\necho '{FOUND}' >&2\necho 'pre-push: refused; a private name' >&2\nexit 1\n"); hook.chmod(0o755)
    t = w.made("writenow page.txt right", "Page")
    head = h.ok("GET", f"/api/tasks/{t}/diff")["head"]
    run("finish", t, "--head", head, "--online", "acme/widget")
    code, waited = run("wait", t, "--timeout", 60)
    _, shown = run("show", t)
    check(code == 3 and all(f"  | `git push` ended with 1: {FOUND}\n  | pre-push: refused" in said and "a private name is in what would be sent" in said and "Details" not in said
                            for said in (waited, shown)),
          "`task wait` and `task show` print what the push check said below the sentence", json.dumps([code, waited, shown]))
    left = lambda: [e["data"] for e in h.task(t)["events"] if e["kind"] == "note" and "Left the line" in e["data"]["text"]]
    until(left, "the conversation to say it")
    check(len(left()) == 1 and FOUND in left()[0]["output"] and "Its words are under Details" in left()[0]["text"],
          "the conversation has one note of it, with the check's words under Details", json.dumps(left()))
    told = json.dumps([h.ok("GET", "/api/state"), h.ok("GET", "/api/notices"), h.entries("finish.line.left", task=t)])
    check("a private name is in what would be sent" in told and "Maple" not in told and "under Details" not in told,
          "the task's row, the bell and the record have the sentence alone", told[:3000])
    hook.write_text("#!/bin/sh\nexit 0\n")
    w.online(t)
    check(len(w.pulls()) == 1 and "Maple" not in json.dumps(w.pulls()), "with the check satisfied, the next Finish goes online")
