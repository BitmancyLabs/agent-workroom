"""The flow check's `own_words_alone` part, in a Workroom of its own: `flow.py WORKROOM --only own_words_alone` runs it
alone. What the parts share is in flowlib.py; the two folders and their rules are in own_words_samples.py."""
import json, time
from concurrent.futures import ThreadPoolExecutor
from flowlib import answer_all, check, FAKE_ACP, idle, record_of, says, until, Workroom
import own_words_samples as samples

OPENING = "Workroom tried the quick check, and it is not ready yet."


# fits: crates/workroom/src/engine/own_words.rs crates/workroom/src/engine/own_words/*
# seconds: 30
def own_words_alone(base, others):
    """From the button to the card with the examples, the person of a quick check in their own words is asked nothing: the
    agent is given the reader and what the files hold, writes the rules, and mends what Workroom's trial finds in them."""
    h = Workroom(base / "h-own-alone").start(); others.append(h)

    def button(name, files, sentences, *turns, on=h):
        """Press it in a new folder: the project and the task."""
        samples.lay_out(base / name, {**files, **samples.turns(*turns)})
        pid = on.ok("POST", "/api/projects", {"path": str(base / name), "keep_history": True})["id"]
        return pid, on.ok("POST", f"/api/projects/{pid}/own-words", {"text": "\n".join(sentences)})["task"]

    def own(pid, on=h):
        return json.loads(next(p for p in on.ok("GET", "/api/state")["projects"] if p["id"] == pid)["own_words"] or "null")

    def card(pid, task, on=h, secs=60):
        """What the card shows at the end, and the task, of which nothing was answered here."""
        def ended():
            shown = own(pid, on)["shown"]
            return shown if shown and (shown["state"] in ("ready", "none") or shown["over"]) else None
        shown = until(ended, f"the card of {task}", secs)
        # The card is there a moment before what the person is told of it: the note, and last the notice.
        until(lambda: any(n["task_id"] == task for n in on.ok("GET", "/api/notices")["notices"]), f"the notice of {task}")
        return shown, on.wait(task, idle)

    kinds = lambda v, kind: [e["data"] for e in v["events"] if e["kind"] == kind]
    notes = lambda v: [n.get("text", "") for n in kinds(v, "note")]
    rounds = lambda v: [p["text"] for p in kinds(v, "prompt") if p["text"].startswith(OPENING)]
    never_asked = lambda v: not kinds(v, "ask") and not v["permissions"]

    def books():
        """Spreadsheets: a fault in the rules, one round of mending, and something wrong in the person's own file."""
        wrong = {"old.csv": "Item;Amount;Date\nInk;5;01/02/2026\nTotal;9;\n"}
        broken = samples.SHEET_RULES.replace("titles, amount = table.find(\"Amount\") or (0, 0)\n        if not amount", "titles, amount = table.find(NOWHERE) or (0, 0)\n        if not amount")
        clock = time.time()
        pid, task = button("Books", {**samples.SHEETS, **wrong}, samples.SHEET_SENTENCES,
                           ["holds sheet March, cell A5: Total | 800.3", "holds table.total_rows(row,", "holds python3", samples.put(broken)], [samples.put(samples.SHEET_RULES)])
        shown, v = card(pid, task)
        print(f"note    from the button to the card, with one round of mending: {time.time() - clock:.1f} s", flush=True)
        check(shown["state"] == "ready" and never_asked(v), "from the button to the card with the examples, the person is asked nothing",
              json.dumps([shown["state"], shown["why"], kinds(v, "ask")])[:600])
        said = says(v)
        check("the message holds sheet March, cell A5: Total | 800.3: yes" in said and "the message holds table.total_rows(row,: yes" in said and "the message holds python3: no" in said,
              "the agent's message holds what the spreadsheets hold and how rules are written, and no command", json.dumps(said)[:600])
        back = rounds(v)
        check(len(back) == 1 and "NameError" in back[0] and "(rules.py, line " in back[0] and "Run no command" in back[0],
              "a fault in a rule goes back to the agent with its line, once", json.dumps(back)[:900])
        plain = " ".join(notes(v)) + json.dumps(shown["rows"])
        check("its rule stops with a fault of its own at " in plain and "NameError" not in plain, "and the person reads it with no word of the program's", plain[:900])
        first = shown["rows"][0]
        check(first["finds"] == 1 and first["found"] == ["old.csv, cell B3: the total says 9, but its rows add up to 5.00."],
              "what it finds in the person's own files is on the card and is no fault of the rules", json.dumps(first))
        looked = record_of(h, task, "check.described")
        check(len(looked) == 1 and looked[0]["ok"], "the look at the files is in the record, once", json.dumps(looked))
        bells = [n for n in h.ok("GET", "/api/notices")["notices"] if n["task_id"] == task]
        check(len(bells) == 1 and "say yes or no" in bells[0]["body"], "they are told once, when it waits for them", json.dumps(bells)[:600])

    def texts():
        """Texts: three rounds that do not help, one of them with nothing changed and one with another reader."""
        bad = samples.TEXT_RULES.replace("(cheap|", "(cheep|")
        pid, task = button("Brand", samples.TEXTS, samples.TEXT_SENTENCES, [samples.put(bad)], ["say I changed nothing"],
                           ["writenow quick-check/look.py print(1)"], [samples.put(bad + "\n# again\n")], [samples.put(samples.TEXT_RULES)])
        shown, v = card(pid, task)
        back, last = rounds(v), notes(v)[-1]
        check(len(back) == 3 and all(f"this is time {n}." in text for n, text in enumerate(back, 1)) and never_asked(v),
              "rules that do not work go back to the agent three times, and the person is asked nothing", json.dumps([len(back), kinds(v, "ask")]))
        check("look.py was changed" in back[2] or "look.py was changed" in back[1], "a reader the agent changed is told of", json.dumps(back)[:1500])
        check(shown["over"] and shown["state"] == "not_ready" and "mended its rules 3 times" in last and "“The words cheap, guarantee and world-class are never used”: it does not catch its made-up mistake" in last,
              "then the person is told in plain words what could not be made to work", last)
        time.sleep(1.5)
        check(len(rounds(h.task(task))) == 3 and idle(h.task(task)), "and no fourth round follows")
        # Told by the person to go on, it does; the reader is Workroom's own again.
        h.prompt(task, "Leave that sentence out of quick-check/rules.py if you must.")
        shown = until(lambda: (lambda s: s if s and s["state"] == "ready" else None)(own(pid)["shown"]), "the trial after the person's word")
        check(shown["state"] == "ready", "once the person wrote, the agent goes on and the check is tried again")

    def commands():
        """An agent that asks for a command all the same."""
        pid, task = button("Habit", samples.SHEETS, samples.SHEET_SENTENCES, ["bash git ls-files | head -200", samples.put(samples.SHEET_RULES)])
        v = h.wait(task, lambda v: v["permissions"])
        check(v["permissions"][0]["input"]["command"] == "git ls-files | head -200" and own(pid)["shown"] is None, "a command an agent asks for all the same is asked of the person, as ever")
        h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "deny"})
        shown, v = card(pid, task)
        check(shown["state"] == "ready", "refused, it goes on without it", json.dumps(shown)[:400])

    def stopped():
        """A Stop in a round of mending."""
        bad = samples.TEXT_RULES.replace("(cheap|", "(cheep|")
        pid, task = button("Stopped", samples.TEXTS, samples.TEXT_SENTENCES, [samples.put(bad)], [samples.put(bad + "\n# half\n"), "waitfor never"])
        h.wait(task, lambda v: rounds(v) and any("half" in json.dumps(e) or "wrote quick-check/rules.py" in json.dumps(e) for e in v["events"][-4:]) and v["task"]["state"] == "working")
        h.ok("POST", f"/api/tasks/{task}/stop")
        h.wait(task, idle)
        shown = until(lambda: own(pid)["shown"], "the trial of what was there at the stop")
        time.sleep(1.5)
        v = h.task(task)
        check(idle(v) and len(rounds(v)) == 1 and shown["state"] == "not_ready", "after the person's Stop the agent is not started again", json.dumps([v["task"]["state"], len(rounds(v))]))

    def refused():
        """A project whose rules let no agent change a file."""
        samples.lay_out(base / "Closed", samples.SHEETS)
        pid = h.ok("POST", "/api/projects", {"path": str(base / "Closed"), "keep_history": True})["id"]
        h.ok("POST", f"/api/projects/{pid}/settings", {"key": "rules.edits", "value": "deny"})
        status, said = h.call("POST", f"/api/projects/{pid}/own-words", {"text": "No amount is empty"})
        check(status == 409 and "do not let an agent change files" in said["error"] and own(pid) is None, "where no agent may change a file it is said at the button, and nothing starts", f"{status} {said}")

    def asks_each():
        """A project whose agents ask before each edit, with an agent program that has no mode of its own for edits."""
        env = {"WORKROOM_AGENT_KIND": "antigravity", "WORKROOM_AGENT_PROGRAM": FAKE_ACP, "WORKROOM_AGENT_ARGS": "acp", "WORKROOM_AGENT_LOGIN_FILE": "none",
               "WORKROOM_RULES_EDITS": "ask"}
        w = Workroom(base / "h-own-acp", env).start(); others.append(w)
        rules = samples.put(samples.SHEET_RULES).rpartition(" ")[2]
        pid, task = button("Asks", samples.SHEETS, samples.SHEET_SENTENCES,
                           [f'write quick-check/rules.py import base64; exec(base64.b64decode("{rules}").decode())'], on=w)
        shown, v = card(pid, task, w)
        check(shown["state"] == "ready" and never_asked(v), "nor is a person whose agents ask before each edit", json.dumps([shown["why"], kinds(v, "ask")])[:600])

    # Side by side: each has a folder of its own.
    ways = (books, texts, commands, stopped, refused, asks_each)
    with ThreadPoolExecutor(3) as pool:
        for way, done in [(way, pool.submit(way)) for way in ways]:
            try:
                done.result()
            except Exception as e:
                check(False, f"a part could not run to its end: {way.__doc__}", f"{type(e).__name__}: {str(e)[:600]}")
