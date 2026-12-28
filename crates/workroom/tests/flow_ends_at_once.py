"""The flow check's `ends_at_once` part, in a Workroom of its own: `flow.py WORKROOM --only ends_at_once` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import check, idle, new_repo, says, Workroom


# fits: crates/workroom/src/engine/turn/after.rs crates/workroom/src/engine/turn/finish.rs
# seconds: 8
def ends_at_once(base, others):
    """An agent's program that ends at its start, before it has read the message: without a word it is started once more in
    the same turn, and only once; where it says that its conversation is gone, the next message begins a new one."""
    repo = new_repo(base / "repo-eao")
    h = Workroom(base / "h-eao").start()
    others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    t = h.new_task(p, "say hello", title="Ends at once", start=True)
    v = h.wait(t, lambda v: idle(v) and v["turns"])
    talk = lambda v: v["sessions"][0]["agent_session"]
    [state] = (base / "h-eao").rglob(f"{talk(v)}.json")
    silent = state.parent / "ends-at-once"
    # More than the program's input holds: Workroom still writes when the program is gone, however slow it is.
    long = {"attachments": [{"name": f"n{n}.txt", "text": "word " * 30_000} for n in range(2)]}
    again = lambda v: [e for e in v["events"] if e["kind"] == "note" and "It is started once more" in e["data"].get("text", "")]

    def sent(text):
        n = len(h.task(t)["turns"])
        h.prompt(t, text, **long)
        return h.wait(t, lambda v: idle(v) and len(v["turns"]) > n)

    silent.write_text("1")
    v = sent("say back")
    check(v["turns"][-1]["state"] == "done" and len(v["turns"]) == 2 and says(v)[-1] == "back" and len(again(v)) == 1 and silent.read_text() == "0",
          "a program that ends at its start without a word is started once more in the same turn, which the conversation says",
          json.dumps([v["turns"][-1]["outcome"], says(v), len(again(v))]))
    silent.write_text("5")
    v = sent("say never")
    check(v["turns"][-1]["state"] == "failed" and "ended with code 1 (could not write to the agent" in v["turns"][-1]["outcome"]
          and len(v["turns"]) == 3 and len(again(v)) == 2 and silent.read_text() == "3",
          "one that does so again fails the turn", json.dumps([v["turns"][-1]["outcome"], len(again(v)), silent.read_text()]))
    silent.unlink(); state.unlink()
    v = sent("say lost")
    check("could not write to the agent" in v["turns"][-1]["outcome"] and "No conversation found" in v["turns"][-1]["outcome"] and len(again(v)) == 2,
          "one that says why is not started again: its words are heard, though the message could not be written", v["turns"][-1]["outcome"])
    v = sent("say anew")
    check(v["turns"][-1]["state"] == "done" and says(v)[-1] == "anew" and talk(v) != state.stem, "the next message begins a new conversation", str(says(v)))
