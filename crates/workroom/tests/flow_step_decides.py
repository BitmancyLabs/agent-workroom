"""The flow check's parts about whose word counts when an item goes to another step while a turn of it waits, each in a
Workroom of its own: `flow.py WORKROOM --only step_decides` runs the first alone. What the parts share is in flowlib.py."""
import json, os, pathlib
from flowlib import check, idle, new_repo, rested, says, step_yaml, workflow_yaml
from flow_account_limits import Clocked, HOUR, MARGIN

# What a turn of each kind says of a file it writes, and whether that is in the item's work afterwards.
DOES = {"write": ["wrote", True], "try": ["wrote", False], "read": ["could not write", False]}


def decides(base, others, name, pairs):
    """For each pair of kinds, a turn waits in a step of the first, the person moves the item to a step of the second,
    and the turn does what the second lets it: for a message that waits in line, a turn that the account's usage limit
    cut, and one that a restart cut. Gives the Workroom, the items by what they waited for and by pair, and a way to
    read an item's folder."""
    cfg = base / f"{name}-settings" / "config.toml"
    prompts = cfg.parent / "prompts"
    prompts.mkdir(parents=True)
    w = Clocked(base, others, name, {"WORKROOM_CONFIG": str(cfg)})
    h, words = w.h, sorted({x for pair in pairs for x in pair})
    (prompts / "first.md").write_text("say ready\n")
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("moves", "todo", step_yaml("todo", "To do", "backlog"),
        *(step_yaml(f"from-{x}", f"From {x}", "active", prompt="prompts/first.md", access=x, on={"enter": ["start_agent"]}, outcomes={"done": "end"}) for x in words),
        *(step_yaml(f"to-{x}", f"To {x}", "waiting", access=x, on={"enter": ["wait_for_person"]}, outcomes={"go": "end"}) for x in words),
        step_yaml("end", "End", "done"))})
    wrote = lambda t, file: (pathlib.Path(h.task(t)["task"]["worktree"]) / file).exists()

    def begun(what, word, first):
        """An item in a step of that kind, whose agent is told `first` as it comes in."""
        # Put there whole: the item before may be reading the file just now, and would be told nothing by one cut short.
        (prompts / "next.md").write_text(first + "\n")
        os.replace(prompts / "next.md", prompts / "first.md")
        t = h.new_task(w.project, "Do it.", title=f"{what} {word}", workflow="moves")
        h.move(t, f"from-{word}")
        return t

    def told(what, word, message):
        """The same once its agent is done, and the person has written `message`: a turn of theirs, which goes with the item
        where the step's own would end with its step."""
        t = begun(what, word, "say ready")
        h.wait(t, lambda v: "ready" in says(v) and rested(v) and idle(v), secs=60)
        h.prompt(t, message)
        return t

    def look(t, turns):
        """What the item's last turn did with `late.txt`."""
        v = h.wait(t, lambda v: len(v["turns"]) >= turns and rested(v) and idle(v), secs=60)
        said = [x for x in says(v) if "late.txt" in x and "write" in x or x.startswith("wrote late.txt")]
        return [next((k for k in ("could not write", "wrote") if said and said[-1].startswith(k)), "nothing"), wrote(t, "late.txt")]

    def held(what, items, turns):
        got = {f"{a} to {b}": look(t, turns) for (a, b), t in items.items()}
        check(got == {f"{a} to {b}": DOES[b] for a, b in items}, f"{what}: the step the item is in when the turn begins says what it may do, whatever the one before said", json.dumps(got))

    # A message waits in line behind a turn of another item.
    lined = {(a, b): begun("Lined", a, "say ready") for a, b in pairs}
    for t in lined.values():
        h.wait(t, lambda v: "ready" in says(v) and rested(v), secs=60)
    cfg.write_text('[agent]\nturns_at_once = "claude=1"\n')
    first = begun("First", "write", "say here\nsleep 600")
    h.wait(first, lambda v: "here" in says(v), secs=60)
    for (_, b), t in lined.items():
        h.prompt(t, "told\nwritenow late.txt x")
        h.wait(t, lambda v: v["task"]["line"])
        h.move(t, f"to-{b}")
    check(all(len(h.task(t)["turns"]) == 1 for t in lined.values()), "each message waits still when its item is moved")
    cfg.write_text("")
    h.ok("POST", f"/api/tasks/{first}/stop")
    held("a message that waited in line", lined, 2)

    # The account's limit cuts a turn of the person's, and the item is moved before the reset. One after the other: a limit
    # rests the account for all of them.
    limited = {}
    for a, b in pairs:
        t = limited[a, b] = told("Limited", a, f"limit {w.ahead + 2 * HOUR}\ntold\nwritenow late.txt x")
        h.wait(t, lambda v: v["turns"] and v["turns"][-1]["state"] == "failed" and idle(v), secs=60)
        h.move(t, f"to-{b}")
        w.move_to(h.entries("account.rest", task=t)[-1]["detail"]["until"] + MARGIN)
        look(t, 3)
    held("a turn that the usage limit cut", limited, 3)

    # A restart cuts turns of the person's while their account rests, so that they wait for the reset, and the items are moved meanwhile.
    cut = {(a, b): told("Cut", a, "writenow early.txt x\nsay under way\nwaitfor go\ntold\nwritenow late.txt x") for a, b in pairs}
    for t in cut.values():
        h.wait(t, lambda v: "under way" in says(v), secs=60)
    rests = begun("Rests", "write", f"limit {w.ahead + 2 * HOUR}\nsay on")
    h.wait(rests, lambda v: v["turns"] and v["turns"][-1]["state"] == "failed" and idle(v), secs=60)
    h.kill()
    h.start()
    early = {f"{a} to {b}": wrote(t, "early.txt") for (a, b), t in cut.items()}
    check(early == {f"{a} to {b}": a == "write" for a, b in cut}, "what the cut turn itself did is kept or not by what that turn was", json.dumps(early))
    for (_, b), t in cut.items():
        h.move(t, f"to-{b}")
    check(all(len(h.task(t)["turns"]) == 2 for t in cut.values()), "each cut turn waits still when its item is moved")
    w.move_to(h.entries("account.rest", task=rests)[-1]["detail"]["until"] + MARGIN)
    for t in cut.values():
        h.wait(t, lambda v: says(v).count("under way") == 2, secs=60)
        h.go(t)
    held("a turn that a restart cut", cut, 3)
    return h, {"line": lined, "limit": limited, "restart": cut}, wrote


# fits: crates/workroom/src/engine/access.rs crates/workroom/src/engine/rest.rs crates/workroom/src/engine/turn/begin.rs
# seconds: 25
def step_decides(base, others):
    """Between steps that change the work and steps that only read it, both ways, as before a step could try things."""
    try:
        decides(base, others, "sd", [("write", "read"), ("read", "write")])
    except Exception as e:
        check(False, "the checks of an item moved while a turn waits could not run to their end", f"{type(e).__name__}: {str(e)[:900]}")


# fits: crates/workroom/src/engine/access.rs crates/workroom/src/engine/rest.rs crates/workroom/src/engine/turn/begin.rs
# seconds: 40
def step_decides_try(base, others):
    """The same to and from a step that tries things. An agent that goes on in a step that changes the work hears once
    that what it tried is not there, and nothing of what to do about it."""
    try:
        h, items, wrote = decides(base, others, "sdt", [("write", "try"), ("try", "write"), ("read", "try"), ("try", "read")])
        gone = "What you tried earlier in a copy is not in your working folder: that copy was thrown away."
        again = {}
        for how, by_pair in items.items():
            t = by_pair["try", "write"]
            heard = [x for x in says(h.task(t)) if x.startswith("told: ")]
            h.prompt(t, "told")
            v = h.wait(t, lambda v: len(v["turns"]) == (3 if how == "line" else 4) and rested(v) and idle(v), secs=60)
            after = [x for x in says(v) if x.startswith("told: ")][-1]
            again[how] = [len(heard) == 1 and gone in heard[0] and "Write again" not in heard[0], gone in after]
        check(again == {how: [True, False] for how in items}, "the first turn that changes the work after one that tried things says once that what it tried is not there", json.dumps(again))
        elsewhere = [t for by_pair in items.values() for (a, b), t in by_pair.items() if (a, b) != ("try", "write") and any(gone in x for x in says(h.task(t)))]
        check(not elsewhere, "and no other turn says so", str(elsewhere))
        sent = {f"{how}, {a} to {b}": h.task(t)["turns"][2]["prompt"].split("The request was:")[0] for how in ("limit", "restart") for (a, b), t in items[how].items()}
        check(all((" tried " in x and "is gone" in x) == (", try to" in k) for k, x in sent.items()) and "Nothing is lost" not in sent["limit, try to write"],
              "a turn that starts again is told that what it tried is gone where the cut one tried things, whatever its step is now", json.dumps(sent)[:1500])
    except Exception as e:
        check(False, "the checks of an item moved to or from a step that tries things could not run to their end", f"{type(e).__name__}: {str(e)[:900]}")
