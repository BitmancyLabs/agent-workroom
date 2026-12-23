"""The flow check's `own_words` part, in a Workroom of its own: `flow.py WORKROOM --only own_words` runs it alone.
What the parts share is in flowlib.py; the two folders and their rules are in own_words_samples.py."""
import base64, json, sqlite3
from flowlib import answer_all, check, idle, record_of, says, until, Workroom
import own_words_samples as samples

QUICK = '{"quick": true}'
COMMAND = "python3 quick-check/look.py"


def b64(text):
    return base64.b64encode(text if isinstance(text, bytes) else text.encode()).decode()


# seconds: 40
def own_words(base, others):
    """A quick check made from a person's own sentences, in two plain folders with no code in them: one of texts, one of
    spreadsheets. An ordinary task's agent writes it; Workroom tries it before the person is asked; nothing is set and
    nothing runs before their yes and the task's Finish; and then agents hear a note with the file and the place."""
    h = Workroom(base / "h-own-words").start(); others.append(h)

    def folder(name, files):
        samples.lay_out(base / name, files)
        return h.ok("POST", "/api/projects", {"path": str(base / name), "keep_history": True})["id"]

    row = lambda pid: next(p for p in h.ok("GET", "/api/state")["projects"] if p["id"] == pid)
    own = lambda pid: json.loads(row(pid)["own_words"] or "null")
    make = lambda pid, sentences: h.ok("POST", f"/api/projects/{pid}/own-words", {"text": "\n".join(sentences)})["task"]

    def write(pid, task, rules, look=""):
        """The agent writes the check; what Workroom's trial of it gave, once the rules go back to the agent no more: this
        one then does nothing, as nobody told it what (flow_own_words_alone.py is about those rounds)."""
        before = (own(pid)["shown"] or {}).get("tree")
        h.prompt(task, f"{look}putnow quick-check/rules.py {b64(rules)}")
        answer_all(h, task)
        # The word that the turn before wrote nothing, which has no tree, may come only now: it is not this trial.
        return until(lambda: (lambda s: s if s and s["tree"] not in (before, "") and (s["state"] != "not_ready" or s["over"]) else None)(own(pid)["shown"]), "the trial")

    texts = folder("Brand", samples.TEXTS)

    # What a folder of documents gets by itself: no word of a check, to its person or its agent, and none is made.
    task = h.new_task(texts, "heard\nsay hello", title="Look", start=True)
    v = answer_all(h, task)
    notes = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "note"]
    check(not any("check" in n.lower() for n in notes) and row(texts)["own_words"] == "" and row(texts)["quick_check"] == "",
          "a folder of documents is not told that it has no check, and none is made for it", json.dumps(notes)[:600])
    bad = [h.call("POST", f"/api/projects/{texts}/own-words", {"text": t})[0] for t in ("", " \n- \n", "x" * 301, "\n".join(map(str, range(13))))]
    check(bad == [400] * 4 and not own(texts), "no sentence, a very long one or too many of them are refused", str(bad))

    # Asked for: an ordinary task, told the sentences word for word and given the reader.
    making = make(texts, samples.TEXT_SENTENCES)
    v = h.wait(making, lambda v: idle(v) and v["turns"])
    told = next(e["data"]["text"] for e in v["events"] if e["kind"] == "prompt")
    check(all(f"- {s}\n" in told for s in samples.TEXT_SENTENCES) and own(texts)["task"] == making,
          "the agent is given each sentence word for word", told[:400])
    shown = until(lambda: own(texts)["shown"], "a word that nothing was written")
    status, _ = h.call("POST", f"/api/projects/{texts}/own-words/yes", {"tree": ""})
    check(shown["state"] == "not_ready" and "has not written the check" in shown["why"] and status == 409,
          "an agent that ends its turn and wrote nothing is said to have", json.dumps([shown, status]))
    status, _ = h.call("POST", f"/api/projects/{texts}/own-words", {"text": "Another"})
    check(status == 409, "a second one is not begun while the first is being made", str(status))

    # A sentence that cannot be checked, left out by the agent: it is said by name, and there is nothing to say yes to.
    friendly = next(line for line in samples.TEXT_RULES.splitlines(True) if "It sounds friendly" in line)
    shown = write(texts, making, samples.TEXT_RULES.replace(friendly, ""))
    status, _ = h.call("POST", f"/api/projects/{texts}/own-words/yes", {"tree": shown["tree"]})
    check(shown["state"] == "not_ready" and "“It sounds friendly” was left out" in shown["why"] and status == 409,
          "a sentence the agent left out is named, and the person is not asked", json.dumps([shown["state"], shown["why"], status]))

    # A rule that does not catch its mistake, and a reader that is not Workroom's: neither is shown as working.
    shown = write(texts, making, samples.TEXT_RULES.replace("(cheap|", "(cheep|"))
    status, _ = h.call("POST", f"/api/projects/{texts}/own-words/yes", {"tree": shown["tree"]})
    check(shown["state"] == "not_ready" and "does not catch its made-up mistake (offer.md, line 3)" in shown["why"] and status == 409,
          "a made-up mistake that is not caught: the person is not asked", json.dumps([shown["state"], shown["why"], status]))
    # With a reader of the agent's own nothing is tried; Workroom's is there again at the next turn.
    shown = write(texts, making, samples.TEXT_RULES, f"putnow quick-check/look.py {b64('print(1)')}\n")
    tried = [e["why"] for e in record_of(h, making, "check.shown")]
    check(any("is not the file Workroom put there" in why for why in tried), "a reader of the agent's own is not believed", json.dumps(tried)[:900])
    rows = {r["sentence"]: r for r in shown["rows"]}
    check(shown["state"] == "ready" and list(rows) == samples.TEXT_SENTENCES
          and rows[samples.TEXT_SENTENCES[0]]["example"] == "offer.md" and "offer.md, line 3: says “cheap”" in rows[samples.TEXT_SENTENCES[0]]["says"]
          and [rows[s].get("needs") for s in samples.TEXT_SENTENCES] == [None, None, None, "judge", "internet"],
          "each sentence comes with an example, a mistake that is caught, or why it is not checked", json.dumps(shown)[:900])

    # Before the yes nothing is set: another task's agent has no quick check to run, and none ran.
    other = h.new_task(texts, f"writenow new.md A cheap tea.\nwr run_check {QUICK}", title="New page", mode="accept-edits", start=True)
    v = answer_all(h, other)
    ran = record_of(h, other, "check.quick") + record_of(h, making, "check.quick")
    check(row(texts)["quick_check"] == "" and not ran and "found something" not in says(v)[-1], "nothing runs before the yes", json.dumps([says(v)[-1], ran])[:500])

    # A task that is open since before the check, for later.
    old = h.new_task(texts, "say hello", title="Begun before", mode="accept-edits", start=True)
    answer_all(h, old)

    # The yes is to the files that were shown.
    status, _ = h.call("POST", f"/api/projects/{texts}/own-words/yes", {"tree": "0" * 40})
    h.ok("POST", f"/api/projects/{texts}/own-words/yes", {"tree": shown["tree"]})
    check(status == 409 and own(texts)["yes"] == shown["tree"] and row(texts)["quick_check"] == "",
          "a yes to other files is refused, and one to these waits for the task's Finish", str(status))
    again = write(texts, making, samples.TEXT_RULES + "\n# changed\n")
    check(again["state"] == "ready" and own(texts)["yes"] == "", "files changed after the yes are tried again and need a new one", json.dumps(own(texts))[-200:])
    h.ok("POST", f"/api/projects/{texts}/own-words/yes", {"tree": again["tree"]})
    status, said = h.finish(making)
    check(status == 200 and row(texts)["quick_check"] == COMMAND and (base / "Brand/quick-check/rules.py").is_file()
          and h.entries("project.own_words_yes")[-1]["actor"] == "person",
          "once the task is finished the check is in the folder and in use", f"{status} {said} {row(texts)['quick_check']}")

    def look(pid, prompt, task=None):
        """An agent's quick check in a new task, or in `task`: what it was told, and the record's entry."""
        if task:
            h.prompt(task, f"{prompt}\nwr run_check {QUICK}")
        else:
            task = h.new_task(pid, f"{prompt}\nwr run_check {QUICK}", title="Work", mode="accept-edits", start=True)
        v = answer_all(h, task)
        return says(v)[-1], record_of(h, task, "check.quick")[-1]

    # Its copy has no check yet: it could not look, which is not a finding.
    said, ran = look(texts, "say again", old)
    check(ran["state"] == "error" and "does not have the quick check yet" in said and "Bring in my newest files" in said and "can't open" not in said,
          "a task that was open before the check is told that its copy lacks it and what brings it", said[:500])
    h.ok("POST", f"/api/tasks/{old}/update")
    h.wait(old, idle)
    said, ran = look(texts, "writenow old.md A cheap tin.", old)
    check(ran["state"] == "found" and "old.md, line 1: says “cheap”" in said, "and after that it looks", said[:500])

    said, ran = look(texts, "writenow new.md A cheap Northwind tea, see [this](gone.md).")
    check(ran["state"] == "found" and all(x in said for x in ("new.md, line 1: says “cheap”, a word you never want.", "it should be “Northwind Tea”.",
          "links to “gone.md”, and there is no such page.", "Not checked here: “It sounds friendly”")),
          "an agent then hears the file, the line and what is wrong", said[:900])
    print(f"note    quick check of the texts, sandbox and all: {ran['duration_ms']} ms; its trial: {again['ms']} ms", flush=True)
    said, ran = look(texts, "writenow new.md A fine Northwind Tea.")
    check(ran["state"] == "nothing" and "found nothing in what it looked at" in said, "and that nothing was found in a good page", said[:400])

    # A later task softens a rule. Its own agent may not use it, the person reads it in that task, and finished without
    # their yes no task uses it.
    approved, soft = own(texts)["used"]["tree"], samples.TEXT_RULES.replace("(cheap|", "(cheapest|").replace("Three cheap tins", "The cheapest tins")
    later = h.new_task(texts, f"putnow quick-check/rules.py {b64(soft)}\nwritenow s.md A cheap tin.\nwr run_check {QUICK}", title="Soften", mode="accept-edits", start=True)
    v = answer_all(h, later)
    ran = record_of(h, later, "check.quick")[-1]
    check(ran["state"] == "error" and "rules changed since the person said yes" in says(v)[-1], "rules a task changed itself are not used in it", says(v)[-1][:500])
    shown = until(lambda: (lambda o: o["shown"] if o["task"] == later else None)(own(texts)), "the trial of the changed rules")
    noted = until(lambda: any("The rules of the quick check changed since you said yes" in e["data"].get("text", "") for e in h.task(later)["events"] if e["kind"] == "note"), "the note of it")
    check(noted and shown["state"] == "ready" and shown["changed"] and own(texts)["used"]["tree"] == approved,
          "the person reads in that task that the rules changed, and sees them tried", json.dumps(shown)[:400])
    said, ran = look(texts, "writenow n1.md A cheap tin.")
    check(ran["state"] == "found", "other tasks go on with the rules the person said yes to", said[:300])
    status, _ = h.finish(later)
    said, ran = look(texts, "writenow n2.md A cheap tin.")
    check(status == 200 and ran["state"] == "error" and "rules changed since the person said yes" in said, "finished without a yes, the softened rules are not used", said[:500])
    h.ok("POST", f"/api/projects/{texts}/own-words/yes", {"tree": shown["tree"]})
    said, ran = look(texts, "writenow n3.md The cheapest tin.")
    check(ran["state"] == "found" and "says “cheapest”" in said, "after a new yes they are", said[:300])

    # Changed outside Workroom: the same, seen when an agent next asks.
    (base / "Brand/quick-check/rules.py").write_text(samples.TEXT_RULES + "\n# by hand\n")
    said, ran = look(texts, "writenow n4.md A cheap tin.")
    again = until(lambda: (lambda s: s if s and s["tree"] != shown["tree"] else None)(own(texts)["shown"]), "the trial of rules changed by hand")
    check(ran["state"] == "error" and "rules changed since the person said yes" in said and again["state"] == "ready" and again["changed"] and own(texts)["task"] == later,
          "rules changed by hand are not used either, and are shown", json.dumps([said[:300], again["state"]]))
    h.ok("POST", f"/api/projects/{texts}/own-words/yes", {"tree": again["tree"]})
    said, ran = look(texts, "writenow n5.md A cheap tin.")
    check(ran["state"] == "found", "until the person says yes to them", said[:300])

    # Made again, and finished although its trial failed: the new rules are not used.
    making = make(texts, samples.TEXT_SENTENCES[:1])
    h.wait(making, lambda v: idle(v) and v["turns"])
    shown = write(texts, making, samples.TEXT_RULES.replace("(cheap|", "(cheep|"))
    status, _ = h.finish(making)
    said, ran = look(texts, "writenow n6.md A cheap tin.")
    check(shown["state"] == "not_ready" and status == 200 and ran["state"] == "error" and "rules changed since the person said yes" in said and not own(texts)["yes"],
          "a check made again, not ready and finished all the same, is not used", json.dumps([shown["state"], status, said[:300]]))

    # A yes that comes late, when another task has changed the files that were shown.
    # In this folder git writes other line ends into each task's copy, and leaves some files out.
    late = folder("Late", {**samples.TEXTS, ".gitattributes": "*.py text eol=crlf\n", ".gitignore": "*.tmp\n"})
    making = make(late, samples.TEXT_SENTENCES)
    h.wait(making, lambda v: idle(v) and v["turns"])
    shown = write(late, making, samples.TEXT_RULES)
    h.finish(making)
    other = h.new_task(late, f"putnow quick-check/rules.py {b64(soft)}", title="Another", mode="accept-edits", start=True)
    answer_all(h, other); h.finish(other)
    status, said = h.call("POST", f"/api/projects/{late}/own-words/yes", {"tree": shown["tree"]})
    again = until(lambda: (lambda s: s if s and s["tree"] != shown["tree"] else None)(own(late)["shown"]), "the trial of the other task's rules")
    check(status == 409 and row(late)["quick_check"] == "" and "cheapest" in json.dumps(again["rows"]) and own(late)["task"] == other,
          "a late yes to files that are not there any more is refused, and those that are there are shown", f"{status} {said}")
    h.ok("POST", f"/api/projects/{late}/own-words/yes", {"tree": again["tree"]})
    check(row(late)["quick_check"] == COMMAND, "a yes to those counts", row(late)["quick_check"])
    said, ran = look(late, "bash grep -c $'\\r' quick-check/rules.py\nwritenow l1.md The cheapest tin.")
    check(ran["state"] == "found" and "l1.md, line 1: says “cheapest”" in said, "line ends that git writes itself are no change of the rules", said[:500])
    said, ran = look(late, "bash touch quick-check/notes.tmp\nwritenow l2.md The cheapest tin.")
    check(ran["state"] == "error" and "quick-check/notes.tmp" in said and "The rules did not change" in said and "rules changed since" not in said,
          "a file that git leaves out, beside the check, is named with what to do", said[:600])
    task = max(t["id"] for t in h.ok("GET", "/api/state")["tasks"])
    said, ran = look(late, "bash rm quick-check/notes.tmp", task)
    check(ran["state"] == "found" and "l2.md, line 1" in said, "and once it is gone the check looks", said[:500])

    # The spreadsheets, where the yes comes after the task was finished, and which had another quick check before.
    books = folder("Books", samples.SHEETS)
    h.ok("POST", f"/api/projects/{books}/check-command", {"command": "", "quick": "echo theirs"})
    making = make(books, samples.SHEET_SENTENCES)
    h.wait(making, lambda v: idle(v) and v["turns"])
    shown = write(books, making, samples.SHEET_RULES)
    check(shown["state"] == "ready" and "spring.xlsx, sheet March, cell B5: the total says 800.3, but its rows add up to 900.30." == shown["rows"][0]["says"],
          "a made-up amount in a sheet is caught at its total", json.dumps(shown)[:700])
    status, said = h.finish(making)
    before = row(books)["quick_check"]
    h.ok("POST", f"/api/projects/{books}/own-words/yes", {"tree": shown["tree"]})
    check(status == 200 and before == "echo theirs" and row(books)["quick_check"] == COMMAND, "finished without a yes it is not in use; the yes then puts it in use", f"{status} {said} {before!r}")
    wrong = samples.excel_file({"May": [["Item", "Amount", "Date"], ["Rent", 800, ("us", 46143)], ["Total", ("sum", "SUM(B2:B2)", "810"), None]]})
    said, ran = look(books, f"putnow may.xlsx {b64(wrong)}")
    check(ran["state"] == "found" and "may.xlsx, sheet May, cell B3: the total says 810, but its rows add up to 800.00." in said and "cell C2: the date" in said,
          "an agent then hears the sheet, the cell and what is wrong", said[:700])
    print(f"note    quick check of the spreadsheets, sandbox and all: {ran['duration_ms']} ms; its trial: {shown['ms']} ms", flush=True)

    # The keep undone, its files are gone from the folder, and the quick check the project had before is back.
    h.ok("POST", f"/api/tasks/{making}/unkeep")
    check(row(books)["quick_check"] == "echo theirs" and not (base / "Books/quick-check").exists() and not own(books)["used"],
          "undoing the keep takes the check out of use and brings back the one before it", row(books)["quick_check"])

    # Sentences no program can check: said so, and nothing to say yes to.
    none = folder("Notes", {"a.txt": "a\n"})
    making = make(none, ["It sounds friendly"])
    h.wait(making, lambda v: idle(v) and v["turns"])
    shown = write(none, making, "SENTENCES = [" + friendly.strip() + "]\n")
    status, _ = h.call("POST", f"/api/projects/{none}/own-words/yes", {"tree": shown["tree"]})
    check(shown["state"] == "none" and status == 409, "with no sentence a program can check there is no check to use", json.dumps(shown))

    # A stop that cut the trial, as if it had still waited for room: it is made after the start.
    h.kill()
    con = sqlite3.connect(base / "h-own-words" / "workroom.db")
    con.execute("UPDATE projects SET own_words = json_set(own_words, '$.shown', NULL) WHERE id = ?", (none,))
    con.commit(); con.close()
    h.start()
    again = until(lambda: own(none)["shown"], "the trial after a start")
    check(again["state"] == "none" and again["tree"] == shown["tree"], "a trial that a stop cut is made after the start", json.dumps(again))
