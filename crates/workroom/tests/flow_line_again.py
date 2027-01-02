"""The flow check's part about a cut turn whose start from the line is refused: it stays in the line and is tried again
every 10 minutes, six times, before it leaves. A start that never began leaves at the first refusal."""
import json, os, shutil
from flow_cut_told import ALONG, Heard, ONE
from flow_agent_pause import notes
from flow_cut_before import FILES
from flowlib import check, idle, record_of, says

AGAIN_WORDS = "every 10 minutes"
STOPPED_WORDS = "stopped trying"


def step_spent(w, title):
    """An item with one finished turn already, whose step's turn now works with the person's words."""
    t = w.h.new_task(w.p, "say ready", title=title, workflow="told")
    w.h.move(t, "desk")
    w.h.ok("POST", f"/api/tasks/{t}/start", {"here": True})
    w.turns(t, 1)
    w.h.move(t, "talk")
    w.h.prompt(t, ONE, attachments=FILES[1:])
    w.ran(t, "one-begun", 60)
    return t


def wait_refused(h, t, after=0):
    """Wait until the task stands refused in line with a retry time later than `after`."""
    return h.wait(t, lambda v: (v["task"].get("waits") or {}).get("for") == "refused"
                  and ((v["task"].get("waits") or {}).get("at") or 0) > after, 30)


def refusal_notes(v):
    return [n for n in notes(v) if "could not start" in n]


# fits: crates/workroom/src/engine/line_again.rs crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/waits.rs crates/workroom/src/engine/agent_stop.rs crates/workroom/src/engine/budgets.rs crates/workroom/src/engine/turn/begin.rs
# seconds: 55
def line_again(base, others):
    """A cut turn whose start from the line is refused stays and tries again every 10 minutes, six times."""
    w = Heard(base, others, "la")
    h = w.h

    # (a) A step's turn and the person's own turn, cut by a pause, refused by the budget.
    step = step_spent(w, "Step turn")
    mine = w.own("Own turn")
    w.pause()
    w.held(step)
    w.held(mine)
    h.ok("POST", "/api/budgets", {"id": "one", "scope": "item", "measure": "turns", "limit": 1, "period": "total"})
    w.again()

    for label, t in (("step", step), ("own", mine)):
        v = wait_refused(h, t)
        waits, line = v["task"]["waits"], v["task"]["line"]
        rn = refusal_notes(v)
        check(waits["for"] == "refused" and isinstance(waits["at"], int) and line and line["for"] == "refused"
              and len(rn) == 1 and AGAIN_WORDS in rn[0] and "5 times more" in rn[0],
              f"(a) {label} cut turn stays refused with a time, line entry, and one sentence", json.dumps([waits, line, rn])[:900])

    note_count = {t: len(notes(h.task(t))) for t in (step, mine)}
    stop_count = {t: len(record_of(h, t, "budget.stop")) for t in (step, mine)}
    old_at = {t: h.task(t)["task"]["waits"]["at"] for t in (step, mine)}
    w.later(600)
    for label, t in (("step", step), ("own", mine)):
        v = wait_refused(h, t, after=old_at[t])
        check(len(notes(v)) == note_count[t] and len(record_of(h, t, "budget.stop")) == stop_count[t],
              f"(a) {label} second refusal adds no note and no budget.stop", json.dumps([notes(v)[-3:], stop_count[t]])[:900])

    h.ok("POST", "/api/budgets/one", {"limit": 9})
    w.later(600)
    h.wait(step, lambda v: says(v).count("one-begun") == 2, 60)
    h.wait(mine, lambda v: says(v).count("mine-begun") == 2, 60)
    h.go(step)
    h.go(mine)
    h.wait(step, lambda v: "one-ran" in says(v) and idle(v), 60)
    h.wait(mine, lambda v: "mine-ran" in says(v) and idle(v), 60)
    check(says(h.task(step)).count("one-ran") == 1 and says(h.task(mine)).count("mine-ran") == 1,
          "(a) raised budget and 10 minutes later each cut turn goes on once",
          json.dumps([says(h.task(step)), says(h.task(mine))])[:900])

    # (b) The same step turn refused six times leaves the line, says so once, and gives back the person's words.
    step6 = step_spent(w, "Step six")
    w.pause()
    w.held(step6)
    h.ok("POST", "/api/budgets/one", {"limit": 1})
    w.again()
    v = wait_refused(h, step6)
    note_count6 = len(notes(v))
    for i in range(2, 6):
        prev_at = v["task"]["waits"]["at"]
        w.later(600)
        v = wait_refused(h, step6, after=prev_at)
        check(len(notes(v)) == note_count6, f"(b) try {i} adds no note", json.dumps(notes(v)[-3:])[:900])
    w.later(600)
    v = h.wait(step6, lambda v: v["task"].get("waits") is None and v["task"].get("line") is None
               and any(STOPPED_WORDS in n for n in notes(v)), 30)
    rn = refusal_notes(v)
    stopped = [n for n in rn if STOPPED_WORDS in n]
    check(len(rn) == 2 and len(stopped) == 1 and ALONG in stopped[0] and len(notes(v)) == note_count6 + 1,
          "(b) sixth refusal leaves the line and says it stopped trying with words kept and no extra note", json.dumps(notes(v)[-3:])[:900])
    h.ok("POST", "/api/budgets/one", {"limit": 9})
    h.move(step6, "two")
    w.heard(step6, 3, "(b) the next agent is told the person's words once", file=True)

    # (c) After one refusal, budget raised: a message of the person's starts the cut turn at once, then the message goes.
    msg = w.own("With message")
    w.pause()
    w.held(msg)
    h.ok("POST", "/api/budgets/one", {"limit": 1})
    w.again()
    wait_refused(h, msg)
    h.ok("POST", "/api/budgets/one", {"limit": 9})
    h.prompt(msg, "say after-ran")
    h.wait(msg, lambda v: says(v).count("mine-begun") == 2, 60)
    h.go(msg)
    v = h.wait(msg, lambda v: "mine-ran" in says(v) and "after-ran" in says(v) and idle(v), 60)
    said = says(v)
    check(said.count("mine-begun") == 2 and said.count("mine-ran") == 1 and said.count("after-ran") == 1
          and said.index("mine-ran") < said.index("after-ran"),
          "(c) message starts the cut turn at once and then goes after it, each once", json.dumps(said)[:900])

    # (d) A start that never began is refused: gone at the first refusal, as today.
    fresh = h.new_task(w.p, "say ready", title="Fresh start", workflow="told")
    h.move(fresh, "desk")
    h.ok("POST", f"/api/tasks/{fresh}/start", {"here": True})
    w.turns(fresh, 1)
    w.pause()
    h.move(fresh, "one")
    w.held(fresh)
    h.ok("POST", "/api/budgets/one", {"limit": 1})
    w.again()
    v = h.wait(fresh, lambda v: v["task"].get("line") is None and v["task"].get("waits") is None
               and any("could not start" in n for n in notes(v)), 30)
    rn = refusal_notes(v)
    check(len(rn) == 1 and AGAIN_WORDS not in rn[0],
          "(d) a start that never began leaves at the first refusal", json.dumps(rn)[:900])

    # (e) A folder git can't read uses no try, takes no room behind a limit of 1, says why, and goes on once readable.
    h.ok("POST", "/api/budgets/one", {"limit": 9})
    unread = w.own("Unread folder")
    wt = h.task(unread)["task"]["worktree"]
    moved = wt + "-gone"
    old_cfg = w.cfg.read_text()
    w.pause()
    w.held(unread)
    os.rename(wt, moved)
    w.cfg.write_text(old_cfg + '\n[machine]\nturns = "1"\n')
    try:
        w.again()
        v = h.wait(unread, lambda v: any(e["kind"] == "note" and e["data"].get("unread") for e in v["events"])
                   and (v["task"].get("line") or {}).get("for") == "held", 30)
        line = v["task"]["line"]
        check((v["task"].get("waits") or {}).get("for") != "refused" and not refusal_notes(v)
              and not any(AGAIN_WORDS in n for n in notes(v))
              and "Waiting for room" not in line["words"] and "not there" in line["why"],
              "(e) unreadable folder is held in line with no try used and says why", json.dumps([v["task"].get("waits"), line, notes(v)[-3:]])[:900])
        behind = h.new_task(w.p, "say behind-ran", title="Behind unread", workflow="told")
        h.move(behind, "desk")
        h.ok("POST", f"/api/tasks/{behind}/start", {"here": True})
        h.wait(behind, lambda v: "behind-ran" in says(v) and idle(v), 60)
        check("behind-ran" in says(h.task(behind)), "(e) unreadable folder does not block another task behind a limit of 1")
    finally:
        if not os.path.exists(wt) and os.path.exists(moved):
            shutil.move(moved, wt)
        w.cfg.write_text(old_cfg)
    h.wait(unread, lambda v: says(v).count("mine-begun") == 2, 60)
    h.go(unread)
    h.wait(unread, lambda v: "mine-ran" in says(v) and idle(v), 60)
    check(says(h.task(unread)).count("mine-ran") == 1, "(e) once readable again the cut turn goes on without waiting 10 minutes")

    # (f) After one refusal, pausing and starting the agent again with budget raised tries at once.
    again_item = w.own("Resume resets")
    w.pause()
    w.held(again_item)
    h.ok("POST", "/api/budgets/one", {"limit": 1})
    w.again()
    wait_refused(h, again_item)
    w.pause()
    w.held(again_item)
    h.ok("POST", "/api/budgets/one", {"limit": 9})
    w.again()
    h.wait(again_item, lambda v: says(v).count("mine-begun") == 2, 60)
    h.go(again_item)
    h.wait(again_item, lambda v: "mine-ran" in says(v) and idle(v), 60)
    check(says(h.task(again_item)).count("mine-ran") == 1, "(f) Start again on the paused agent tries at once without moving the clock")
