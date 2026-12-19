"""The flow check's `instructions` part, in a Workroom of its own: `flow.py WORKROOM --only instructions` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import answer_all, check, idle, new_repo, says, Workroom


def instructions(base, others):
    """A project's instructions, written on the page, are told to every agent on the project from its next turn, and a
    project without them tells nothing. Too long is refused; a change and its SHA-256 are in the record."""
    h = Workroom(base / "h-instructions").start(); others.append(h)
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-instr-a"))})["id"]
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-instr-b"))})["id"]

    def argv_of(t):
        h.prompt(t, "argv")
        return " ".join(says(answer_all(h, t))[-1:])

    t = h.new_task(pa, "say ready", start=True, title="Shop")
    h.wait(t, idle)
    before = argv_of(t)
    saved = h.ok("POST", f"/api/projects/{pa}/instructions", {"text": "  Keep pages fast on phones.\nAsk before changing prices.  "})
    after = argv_of(t)
    other = h.new_task(pb, "argv", start=True, title="Other")
    elsewhere = " ".join(says(answer_all(h, other)))
    st, long = h.call("POST", f"/api/projects/{pa}/instructions", {"text": "x" * 8001})
    rec = h.entries("project.instructions")
    check("Keep pages fast" not in before and saved["instructions"] == "Keep pages fast on phones.\nAsk before changing prices."
          and "Keep pages fast on phones." in after and "Ask before changing prices." in after
          and "Keep pages fast" not in elsewhere and st == 400 and "8000" in long.get("error", "")
          and len(rec) == 1 and rec[0]["actor"] == "person" and len(rec[0]["detail"]["sha256"]) == 64,
          "a project's instructions reach its agents from their next turn, and no other project's; too long is refused; "
          "the record has the change", json.dumps([before[-300:], after[-400:], elsewhere[-300:], long, rec])[:1200])
    h.ok("POST", f"/api/projects/{pa}/instructions", {"text": ""})
    check("Keep pages fast" not in argv_of(t) and h.ok("GET", "/api/state")["projects"][0]["instructions"] == "",
          "cleared, they are told no more")
