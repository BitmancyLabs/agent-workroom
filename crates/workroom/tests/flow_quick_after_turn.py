"""The flow check's `quick_after_turn` part, in a Workroom of its own: `flow.py WORKROOM --only quick_after_turn` runs it
alone. What the parts share is in flowlib.py."""
import json, subprocess
from flowlib import check, GATE, idle, open_gate, record_of, until, Workroom, WORKROOM

WORDS = "quick check found nothing; the full check runs when you press Keep the work"
# The person's quick check of their letters: a word they never want, in the files the task changed. What it prints has a
# line the stand-in agent takes as a step: how to put it right.
LOOK = """if xargs -0 grep -Hn guarantee -- < "$WORKROOM_CHANGED_FILES"; then
  echo "writenow letter.txt we hope so"
  exit 1
fi
"""
# The check of all the letters: none is a draft. It stands at a gate, so that the test sees what waits for it.
ALL = GATE + """
if grep -rn --include='*.txt' draft .; then
  echo "writenow memo.txt final"
  exit 1
fi
echo "all letters read"
"""


# fits: crates/workroom/src/engine/quick_after.rs crates/workroom/src/engine/check_fix.rs crates/workroom/src/engine/finish_line.rs
# seconds: 30
def quick_after_turn(base, others):
    """The quick check after each turn, the check of everything at Finish, in a plain folder of letters. A turn starts the
    quick check and no other; what it finds goes back to the agent; nothing takes it for the check. Finish starts the
    check of exactly the work that is finished and waits for it, again after newer work, and not where that work has been
    checked already. One that fails there goes to the agent, and the person finishes again."""
    letters = base / "Letters of the year"
    letters.mkdir()
    (letters / "look.sh").write_text(LOOK)
    (letters / "all.sh").write_text(ALL)
    h = Workroom(base / "h-quick-after").start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(letters), "keep_history": True})["id"]
    url = f"/api/projects/{project}/check-command"
    refused = [h.call("POST", url, {"when": "finish", **b})[0] for b in ({"command": "sh all.sh"}, {"command": "", "quick": "sh look.sh"})]
    check(refused == [400, 400], "the check can be left to Finish only with a quick check for the turns, and a check for Finish", str(refused))
    got = h.ok("POST", url, {"command": "sh all.sh", "quick": "sh look.sh", "when": "finish"})
    check(got["check_when"] == "finish" and [e["detail"]["when"] for e in h.entries("project.check_when")] == ["finish"],
          "with both it can, and the record says so", json.dumps(got)[:300])

    status = lambda t: h.ok("GET", f"/api/tasks/{t}/status?wait=20")
    checks = lambda t: [(e["detail"]["by"], e["detail"]["state"], e["detail"]["head"]) for e in h.entries("check.run", task=t)]
    quick = lambda v: [e["data"]["check_quick"] for e in v["events"] if e["kind"] == "note" and e["data"].get("check_quick") not in (None, "room")]
    sent = lambda v: [e["data"]["text"] for e in v["events"] if e["kind"] == "prompt" and e["data"].get("by") == "workroom"]
    listed = lambda t: next(x for x in h.ok("GET", "/api/state")["tasks"] if x["id"] == t)
    place = lambda t: h.task(t)["task"]["finish_line"]
    # Its line in the conversation is written a moment after what it said is kept.
    looked = lambda v: idle(v) and (v["quick_check"] or {}).get("state") == "nothing" and v["quick_check"]["current"] and quick(v)[-1] == "nothing"
    new = lambda title, prompt: h.new_task(project, prompt, title=title, mode="accept-edits", start=True)

    # A turn that changed something: the quick check, and no other. What it finds is the agent's to put right.
    a = new("Letter", "writenow letter.txt we guarantee it")
    v = h.wait(a, lambda v: looked(v) and len(v["turns"]) == 2)
    check(quick(v) == ["running", "found", "running", "nothing"] and not checks(a) and v["check"] is None and not any(e["kind"] == "check" for e in v["events"]),
          "each turn that changed something is followed by the quick check, and by no full one", json.dumps([quick(v), checks(a)]))
    check(len(sent(v)) == 1 and "the project's quick check" in sent(v)[0] and "letter.txt:1:we guarantee it" in sent(v)[0] and "it failed" not in sent(v)[0],
          "what it found went to the agent, which put it right", json.dumps(sent(v))[:900])
    check([(r["state"], r.get("turn")) for r in record_of(h, a, "check.quick")] == [("found", None), ("nothing", None)], "the record keeps both as quick checks that no turn asked for",
          json.dumps(record_of(h, a, "check.quick"))[:600])

    # Nobody is told that a check passed.
    now = status(a)
    check(now["standing"] == "ready" and now["check"] is None and now["quick_check"]["state"] == "nothing" and now["quick_check"]["words"] == WORDS,
          "its status says which of the two it has had, and when the other comes", json.dumps(now)[:900])
    row = listed(a)
    check(row["check"] is None and row["quick_check"] == {"state": "nothing", "current": True, "words": WORDS}, "so does the list", json.dumps([row["check"], row["quick_check"]]))
    port = h.url.rsplit(":", 1)[1]
    cli = lambda *args: subprocess.run([WORKROOM, "task", *map(str, args), "--port", port], env=h.env, cwd=base, capture_output=True, text=True, timeout=60)
    said = cli("show", a).stdout
    check(WORDS in said and "assed" not in said, "and the command line, with no word of a check that passed", said[-900:])

    # Finish starts the check of exactly this work, and the task waits for it in the line.
    code, waits = h.finish(a)
    check(code == 200 and waits["in_line"] and waits["finish_line"]["words"] == "In line to finish: waits for its check" and not (letters / "letter.txt").exists(),
          "Finish starts the check and waits for it", json.dumps(waits)[:400])
    head = h.ok("GET", f"/api/tasks/{a}/diff")["head"]
    open_gate(h, "c*")
    h.wait(a, lambda v: v["task"]["state"] == "merged")
    check(checks(a) == [("workroom", "passed", head)] and (letters / "letter.txt").read_text().strip() == "we hope so",
          "the check passed on the very commit that was finished, and the letter went in by itself", json.dumps(checks(a)))

    # Asked for at any time; a commit after it needs another, and one that has it needs none.
    b = new("Card", "writenow card.txt many thanks")
    h.wait(b, looked)
    h.ok("POST", f"/api/tasks/{b}/check"); open_gate(h, "c*")
    v = h.wait(b, lambda v: (v["check"] or {}).get("state") == "passed")
    check(v["quick_check"] is None and status(b)["quick_check"] is None and status(b)["check"]["current"], "a full check is asked for as ever, and then is what is said", json.dumps(v["quick_check"]))
    h.prompt(b, "writenow card.txt many many thanks")
    v = h.wait(b, looked)
    check(len(checks(b)) == 1 and v["check"]["current"] is False and v["quick_check"]["words"] == WORDS, "newer work has had only the quick check", json.dumps([v["check"], v["quick_check"]])[:500])
    code, waits = h.finish(b)
    check(waits.get("in_line") and not (letters / "card.txt").exists(), "the check of the work before it does not let it in", json.dumps(waits)[:300])
    open_gate(h, "c*")
    h.wait(b, lambda v: v["task"]["state"] == "merged")
    two = checks(b)
    check([s for _, s, _ in two] == ["passed", "passed"] and two[0][2] != two[1][2], "Finish had the newer commit checked", json.dumps(two))
    c = new("Note", "writenow note.txt see you soon")
    h.wait(c, looked)
    h.ok("POST", f"/api/tasks/{c}/check"); open_gate(h, "c*")
    h.wait(c, lambda v: (v["check"] or {}).get("state") == "passed")
    code, done = h.finish(c)
    check(code == 200 and "in_line" not in done and h.task(c)["task"]["state"] == "merged" and len(checks(c)) == 1, "work that was checked already goes in at once", json.dumps(done)[:300])

    # A check that fails in the line: the agent has it, the task leaves the line, and is finished again.
    d = new("Memo", "writenow memo.txt a draft")
    h.wait(d, looked)
    h.finish(d); open_gate(h, "c*")
    v = h.wait(d, lambda v: looked(v) and len(v["turns"]) == 2)
    check([s for _, s, _ in checks(d)] == ["failed"] and "the project's whole check" in sent(v)[0] and "memo.txt:1:a draft" in sent(v)[0],
          "a check that fails at Finish goes to the agent", json.dumps(sent(v))[:900])
    left = until(lambda: (place(d) or {}).get("state") == "left" and place(d), "the task to have left the line")
    check("did not pass" in left["words"] + left["why"] and not (letters / "memo.txt").exists() and len(checks(d)) == 1,
          "the task left the line with the reason, and no check runs until it is finished again", json.dumps(left))
    h.finish(d); open_gate(h, "c*")
    h.wait(d, lambda v: v["task"]["state"] == "merged")
    check([s for _, s, _ in checks(d)] == ["failed", "passed"] and (letters / "memo.txt").read_text().strip() == "final", "finished again, it is checked again and goes in", json.dumps(checks(d)))
