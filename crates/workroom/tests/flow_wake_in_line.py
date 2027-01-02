"""An agent's message that puts its recipient in line is back to wait before the first wake ends, so whoever walks the
line meanwhile finds it waiting and starts the turn with it once, with no error."""
import signal, subprocess, time
from flow_kept_for_me import HOUR, Kept, iso
from flowlib import check, idle, says, until, workflow_yaml, step_yaml


# fits: crates/workroom/src/engine/turn_line.rs crates/workroom/src/engine/messages/deliver.rs
# seconds: 25
def wake_in_line(base, others):
    hold = base / "wake-ends-hold"
    try:
        w = Kept(base, others, "wil", week=40,
                 more={"seven_day_opus": {"utilization": 85, "resets_at": iso(int(time.time()) + 30 * HOUR)}},
                 env={"WORKROOM_TEST_WAKE_ENDS_HOLD": str(hold)})
        h, p = w.h, w.p
        on_model = lambda m: (w.cfg.parent / "agents" / "builder.md").write_text(
            f"---\nname: Builder\nkind: claude\nmodel: {m}\n---\nbuild-rule\n")
        on_model("opus")
        h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("rests", "todo",
            step_yaml("todo", "To do", "backlog"),
            step_yaml("one", "First", "active", agent="builder", prompt="prompts/one.md",
                      on={"enter": ["start_agent"]}, outcomes={"done": "end"}),
            step_yaml("end", "End", "done"))})
        rests = w.flow("Rests", "rests")
        h.wait(rests, lambda v: idle(v) and "first-ran" in says(v))
        turns_before = len(h.task(rests)["turns"])

        hold.write_text("")
        try:
            writes = h.new_task(p, f'wr send_message {{"to": {rests}, "text": "say woken-in-line", "needs_reply": true}}',
                                title="Writes", start=True)
            until(lambda: hold.exists() and hold.read_text() == "waits", "the first wake to stop at the hold", 40)
            check(w.line(rests).get("for") == "kept", "the item stands in the line while the first wake holds")
            on_model("sonnet")
            w.ran(rests, "woken-in-line")
        finally:
            hold.unlink(missing_ok=True)

        v = h.wait(rests, idle)
        h.wait(writes, idle)
        box = h.ok("GET", f"/api/tasks/{rests}/messages")
        notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
        check(len(v["turns"]) == turns_before + 1, "one turn ran for the message and no more", str(len(v["turns"])))
        check(not any("could not start" in n for n in notes), "nothing in the conversation says it could not start", str(notes))
        check(box["waiting"] == 0, "no message waits", str(box))
        h.kill(signal.SIGTERM)
    except (AssertionError, KeyError, TypeError, StopIteration, subprocess.TimeoutExpired) as err:
        check(False, "the checks of a wake in line go through", f"{type(err).__name__}: {str(err)[:900]}")
