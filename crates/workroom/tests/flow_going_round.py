"""The flow check's `going_round` part, in a Workroom of its own: `flow.py WORKROOM --only going_round` runs it alone.
What the parts share is in flowlib.py; what follows the end of such a turn is in flow_going_round_end.py."""
from flowlib import FAKE_ACP, check, idle, new_repo, record_of, says, Workroom

TOLD = "asked for the same thing 20 times in a row"
ENDED = "The agent asked for the same thing 100 times in a row and got the same answer each time, so Workroom stopped it"
# A command whose answer is another one the 20th time it runs in a turn's work copy, and the same every other time.
ONCE_OTHER = 'echo x >> n.log; if [ $(wc -l < n.log) = NTH ]; then echo other; else echo same; fi'


# fits: crates/workroom/src/engine/going_round.rs crates/workroom/src/engine/turn/stream.rs crates/workroom/src/engine/acp.rs crates/workroom/src/engine/composer/queue.rs crates/workroom/src/engine/messages/deliver.rs crates/workroom/src/engine/messages/send.rs
# seconds: 40
def going_round(base, others):
    """An agent that asks for the same thing over and over, for both ways in: what counts, the one word at 20 (Claude
    Code), the end at 100, and what begins the count anew. How quick a call has to be is in a file here, so that a busy
    machine's calls count and no slow call has to be slow."""
    cfg = base / "gr-settings" / "config.toml"
    cfg.parent.mkdir()
    cfg.write_text(f'[agent]\nkinds = "other"\n\n[accounts.other]\nkind = "acp"\nprogram = "{FAKE_ACP}"\nargs = "acp"\n')
    quick = base / "gr-quick"
    quick.write_text("600000")
    h = Workroom(base / "h-gr", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_TEST_QUICK_CALL_MS": str(quick)}).start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-gr"))})["id"]

    def start(title, *lines, **more):
        return h.new_task(p, "\n".join(lines), title=title, mode="accept-edits", start=True, **more)
    ended = lambda v: v["turns"] and v["turns"][-1]["state"] != "running" and idle(v)
    notes = lambda v: [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
    told = lambda v: [n for n in notes(v) if TOLD in n]
    heard = lambda v: [s for s in says(v) if s.startswith("heard: [Workroom]")]
    states = lambda v: [t["state"] for t in v["turns"]]
    asked = lambda v, n=1: says(v).count("asked 19 times") >= n
    ways = [("Claude Code", {}, "again"), ("an ACP agent", {"kind": "other"}, "again"), ("Pi's adapter", {"kind": "other"}, "piagain")]

    # 19 say nothing; the same 99 times ends as usual, and Claude Code hears one word in it.
    few = {name: start(f"Few, {name}", f"{verb} 19 echo same", **more) for name, more, verb in ways}
    many = {name: start(f"Many, {name}", f"{verb} 99 echo same", "waitfor go", **more) for name, more, verb in ways}
    for name, t in few.items():
        v = h.wait(t, ended, secs=90)
        check(states(v) == ["done"] and not told(v) and not heard(v) and not record_of(h, t, "agent.goes_round"),
              f"{name}: 19 equal calls say nothing, and the turn ends as usual", (states(v), notes(v)))
    for name, t in many.items():
        if name == "Claude Code":
            h.wait(t, lambda v: "asked 99 times" in says(v), secs=90)
        h.go(t)
        v = h.wait(t, ended, secs=90)
        rows = record_of(h, t, "agent.goes_round")
        if name == "Claude Code":
            word = heard(v)[0] if heard(v) else ""
            check(states(v) == ["done"] and len(told(v)) == 1 and len(heard(v)) == 1 and "Bash: echo same" in told(v)[0]
                  and all(w in word for w in ("You asked for the same thing 20 times", "the answer was the same each time", "Bash: echo same", "Go on another way", "say what you are missing")),
                  f"{name}: at the 20th the agent is told once, in the turn, what it asked for and to go another way; up to 99 nothing more is said", (states(v), told(v), heard(v)))
            check(len(rows) == 1 and rows[0]["times"] == 20 and rows[0]["what"] == "Bash: echo same" and rows[0]["helper"] is False,
                  "and the word is in the record", rows)
        else:
            check(states(v) == ["done"] and not told(v) and not rows, f"{name}, which takes no words during a turn, is told nothing at 20", (states(v), notes(v)))

    # The end at 100. The agent would go on for good: nobody lets it go on from its last line. (What it had sent before
    # its program was ended is still shown, so more than 100 calls may be: the stand-in is quicker than any model.)
    for name, more, verb in ways:
        t = start(f"Round, {name}", f"{verb} 150 echo same", "waitfor go", "say went on", **more)
        v = h.wait(t, ended, secs=90)
        named = "Bash: echo same" if name == "Claude Code" else "echo same"
        why = [n for n in notes(v) if ENDED in n]
        rows = record_of(h, t, "turn.ended_by_workroom")
        check(states(v) == ["failed"] and v["turns"][0]["outcome"] == f"{ENDED}: {named}" and "went on" not in says(v),
              f"{name}: at 100 the turn has failed, for the reason in plain words and what was asked for", (states(v), v["turns"][0]["outcome"]))
        check(len(why) == 1 and why[0].endswith(f"{ENDED}: {named}"), f"{name}: the conversation says it, once", notes(v))
        check(len(rows) == 1 and rows[0]["why"] == f"{ENDED}: {named}", f"{name}: and so does the record", rows)
        check(not record_of(h, t, "session.stop"), f"{name}: it is not taken for one that a person stopped", record_of(h, t, "session.stop"))

    # A circle of two calls, A, B, A, B, is stopped as one call after itself is, and both are named.
    circle = "asked for the same 2 things in turn {} times and got the same answers each time"
    for name, more, verb in ways[:2]:
        t = start(f"Circle, {name}", *[f"{verb} 1 echo one", f"{verb} 1 echo two"] * 75, "waitfor go", "say went on", **more)
        v = h.wait(t, ended, secs=90)
        claude = name == "Claude Code"
        named = "Bash: echo one, then Bash: echo two" if claude else "echo one, then echo two"
        why = f"The agent {circle.format(100)}, so Workroom stopped it: {named}"
        check(states(v) == ["failed"] and v["turns"][0]["outcome"] == why and "went on" not in says(v) and sum(why in n for n in notes(v)) == 1,
              f"{name}: a circle of two calls is ended at 100 calls, and the reason names both", (states(v), v["turns"][0]["outcome"], notes(v)))
        words = [n for n in notes(v) if circle.format(20) in n]
        rows = [(r["times"], r["what"], r["helper"]) for r in record_of(h, t, "agent.goes_round")]
        check(len(words) == len(rows) == int(claude) and all(n.endswith(named) for n in words) and all(r == (20, named, False) for r in rows),
              f"{name}: " + ("it was told once, at 20 calls" if claude else "it was told nothing at 20"), (notes(v), rows))

    # Another answer and another call, each after 99 equal ones for the agents that hear no word, begin the count anew.
    # An answer is another one too when it differs only in the middle of what is far longer than the page shows.
    long = "head -c 20000 /dev/zero | tr '\\0' x; echo x >> n.log; wc -l < n.log; head -c 20000 /dev/zero | tr '\\0' x"
    anew = {}
    for name, more, verb in ways:
        n = 19 if name == "Claude Code" else 99
        anew[name] = [
            ("another answer", start(f"Answer, {name}", f"{verb} {2 * n + 1} {ONCE_OTHER.replace('NTH', str(n + 1))}", **more)),
            ("another call", start(f"Call, {name}", f"{verb} {n} echo same", f"{verb} 1 echo same #", f"{verb} {n} echo same", **more)),
            ("a long answer that differs in the middle only", start(f"Long, {name}", f"{verb} 105 {long}", **more)),
        ]
    for name, tasks in anew.items():
        for what, t in tasks:
            v = h.wait(t, ended, secs=120)
            check(states(v) == ["done"] and not told(v), f"{name}: {what} begins the count anew", (states(v), notes(v)))

    # So does a call that takes its time: here every call does while the file says 0.
    for name, more, verb in ways:
        n = 19 if name == "Claude Code" else 99
        t = start(f"Slow, {name}", f"{verb} {n} echo same", "waitfor go", f"{verb} 1 echo same", "waitfor go", f"{verb} {n} echo same", **more)
        answers = lambda v: sum(e["kind"] == "tool_result" for e in v["events"])
        h.wait(t, lambda v: answers(v) == n, secs=90)
        quick.write_text("0")
        h.go(t)
        h.wait(t, lambda v: answers(v) == n + 1)
        quick.write_text("600000")
        h.go(t)
        v = h.wait(t, ended, secs=90)
        check(states(v) == ["done"] and not told(v), f"{name}: a call that takes its time begins the count anew", (states(v), notes(v)))

    # So does a message that goes into the turn: the person's, by itself or sent now, and another agent's.
    other = start("Sender", "say hello")
    h.wait(other, ended)
    def queued(t):
        h.prompt(t, "from the person")
    def sent_now(t):
        h.ok("POST", f"/api/tasks/{t}/queued/{h.ok('POST', f'/api/tasks/{t}/prompt', {'text': 'from the person'})['queued_now']}/now")
    def by_agent(t):
        turns = len(h.task(other)["turns"])
        h.prompt(other, f'wr send_message {{"to": {t}, "text": "from an agent"}}')
        h.wait(other, lambda v: ended(v) and len(v["turns"]) > turns)
    for what, send, words in (("a message of the person's that waited", queued, "from the person"), ("one sent now", sent_now, "from the person"),
                              ("an agent's message", by_agent, "from an agent")):
        t = start(f"Told: {what}", "again 19 echo same", "waitfor go", "again 19 echo same", "waitfor go", "again 2 echo same", "waitfor go")
        h.wait(t, asked, secs=60)
        send(t)
        h.go(t)
        v = h.wait(t, lambda v: asked(v, 2), secs=60)
        check(not told(v), f"{what} that goes into the turn begins the count anew", notes(v))
        h.go(t)
        h.wait(t, told, secs=60)
        h.go(t)
        v = h.wait(t, ended, secs=60)
        check(len(v["turns"]) == 1 and any(words in s for s in says(v) if s.startswith("heard: ")) and len(told(v)) == 1,
              f"{what}: it was in that same turn, and the calls after it were counted", (states(v), says(v)[-4:], told(v)))

    # A helper's calls and the agent's own do not add up; each comes to 100 by itself.
    t = start("Helper, few", "againboth 19 echo same")
    v = h.wait(t, ended, secs=60)
    check(states(v) == ["done"] and not told(v), "19 calls of a helper and 19 of the agent between them are not 38", notes(v))
    t = start("Helper, many", "againboth 99 echo same")
    v = h.wait(t, ended, secs=90)
    check(states(v) == ["done"] and len(told(v)) == 2 and sum("a helper of it" in n for n in told(v)) == 1,
          "99 of each end no turn, and each is told of once", (states(v), told(v)))
    check(h.ok("GET", "/api/record/verify")["ok"], "the record still checks")
