"""The flow check's `crossing` part, in a Workroom of its own: `flow.py WORKROOM --only crossing` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/messages/crossing.rs crates/workroom/src/engine/messages/crossing_person.rs
import json, sqlite3, subprocess, threading
from flowlib import check, idle, new_repo, record_of, says, until, WORKROOM, Workroom


class Across:
    """A Workroom with a project whose agents ask to message the others, and what the checks do there."""
    def __init__(self, base, others, name, env=None):
        self.base, self.name = base, name
        self.h = Workroom(base / f"h-{name}", {"WORKROOM_CONFIG": str(base / f"{name}.toml"), **(env or {})}).start()
        others.append(self.h)

    def project(self, name, **more):
        return self.h.ok("POST", "/api/projects", {"path": str(new_repo(self.base / f"repo-{self.name}-{name}")), "name": name, **more})["id"]

    def task(self, project, title, prompt="say ready", **more):
        t = self.h.new_task(project, prompt, title=title, start=True, **more)
        self.h.wait(t, lambda v: idle(v) and v["turns"])
        return t

    def turn(self, t, *lines, **more):
        """What the agent says to these lines."""
        before, heard = len(self.h.task(t)["turns"]), len(says(self.h.task(t)))
        self.h.prompt(t, "\n".join(lines), **more)
        said = says(self.h.wait(t, lambda v: idle(v) and len(v["turns"]) > before))[heard:]
        # The stand-in says first which turn it is.
        return said[1:] if said[0].startswith("turn ") else said

    def send(self, t, **call):
        """send_message, and what its answer was."""
        return self.turn(t, "wr send_message " + json.dumps(call))[-1]

    def cards(self, t=None):
        return [c for c in self.h.ok("GET", "/api/state")["crossings"] if t is None or c["from_task"] == t]

    def ask(self, t, **call):
        """An ask that waits: its card."""
        had = {c["id"] for c in self.cards()}
        said = self.send(t, **call)
        new = [c for c in self.cards() if c["id"] not in had]
        if len(new) != 1:
            raise AssertionError(f"no card came of it: {said}")
        return new[0]

    def allow(self, card, project=None, task=None):
        return self.h.call("POST", f"/api/crossings/{card['id']}/allow",
                           {"project_id": project if project is not None else card["project_id"], "task": task if task is not None else card["to_task"]})

    def refuse(self, card):
        return self.h.call("POST", f"/api/crossings/{card['id']}/refuse")

    def came(self, t):
        return [m for m in self.h.ok("GET", f"/api/tasks/{t}/messages")["messages"] if m["dir"] == "in"]

    def sql(self, *lines):
        db = sqlite3.connect(self.h.home / "workroom.db", timeout=20)
        with db:
            for line in lines:
                db.execute(line)
        db.close()

    def reads(self, line):
        db = sqlite3.connect(self.h.home / "workroom.db", timeout=20)
        try:
            return db.execute(line).fetchall()
        finally:
            db.close()

    def setting(self, key, value):
        self.h.ok("POST", "/api/settings", {"key": key, "value": value})
        self.h.ok("POST", "/api/consent", {"hash": self.h.ok("GET", "/api/consent")["hash"]})


# seconds: 25
def crossing(base, others):
    """A message to another project waits for the person's yes to that very message: the card has every word of it and
    where it goes, Allow gives it to that task's agent as another project's agent's words, Don't allow gives it to nobody
    and tells the sender at its next turn. An answer across waits the same way."""
    a = Across(base, others, "crossing")
    h = a.h
    site, printer = a.project("Site"), a.project("Printer")
    plan = a.task(site, "Rename the plan")
    press = a.task(printer, "Clean the press")

    # The habit of a real agent: list_peers, then the way its answer names.
    said = a.turn(plan, "tellproject the printer project | The plan is **called** Heron now. <!-- in a comment -->")[-1]
    card = a.cards(plan)[0]
    check('"state":"asked"' in said.replace(" ", "") and "decides whether it goes" in said and "wait_seconds does nothing here" in said,
          "an agent that is to tell another project something finds the way in list_peers, and hears that the person decides", said)
    peers = json.loads(a.turn(plan, "wr list_peers {}")[-1].split("said: ", 1)[1])
    check(peers["peers"] == [] and "Printer" not in json.dumps(peers), "it still sees no item of the other project", json.dumps(peers))
    check(card["project_id"] == printer and card["to_task"] == press and card["from_project_name"] == "Site" and card["from_title"] == "Rename the plan"
          and card["project_named"] == "the printer project" and card["why"] == "" and card["needs_reply"] is False,
          "the card says who sends it, and guesses the one project and the one open task that can be meant", json.dumps(card))
    check(a.came(press) == [] and not record_of(h, plan, "message.send"), "nobody is given it, and nothing is sent, before the person's yes")

    # The answer is the same, word for word, whichever project it named.
    there, gone = a.send(plan, project="Printer", text="One"), a.send(plan, project="Never heard of it", text="Two")
    check(there == gone, "the answer does not say whether there is such a project", f"{there}\n{gone}")
    unknown = next(c for c in a.cards(plan) if c["text"] == "Two")
    check(unknown["project_id"] == 0 and unknown["to_task"] == 0 and [g["name"] for g in unknown["to"]] == ["Printer"],
          "nothing is picked where Workroom cannot tell which project was meant", json.dumps(unknown))
    tries = [h.call("POST", f"/api/crossings/{unknown['id']}/allow", b)[0] for b in ({}, {"project_id": printer}, {"task": press})]
    check(tries == [400] * 3 and a.came(press) == [], "it cannot be allowed before both are picked", str(tries))

    # Every place counts it.
    st = h.ok("GET", "/api/state")
    bell = [n for n in h.ok("GET", "/api/notices")["notices"] if n["key"] == f"cross-{card['id']}"]
    shown = subprocess.run([WORKROOM, "task", "show", str(plan)], env={**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1]}, capture_output=True, text=True, timeout=30)
    check(st["needs_you"]["count"] == len(st["needs_you"]["tasks"]) + 3 and len(bell) == 1 and bell[0]["waiting"] is True and bell[0]["task_id"] == plan,
          "Needs you counts each, and the bell tells of it", json.dumps([st["needs_you"], bell]))
    check("The plan is **called** Heron now." in shown.stdout and "another project" in shown.stdout, "workroom task show has it, word for word", shown.stdout + shown.stderr)

    # Allowed: the words of the card are the words given, once, however often it is pressed.
    answers = []
    pressed = [threading.Thread(target=lambda: answers.append(a.allow(card))) for _ in range(4)]
    for p in pressed: p.start()
    for p in pressed: p.join()
    check(sorted(s for s, _ in answers) == [200, 409, 409, 409] and len(a.came(press)) == 1, "an answer pressed four times at once counts once", str(answers))
    check(a.refuse(card)[0] == 409, "and it cannot be taken back afterwards")
    heard = a.came(press)[0]
    check(heard["text"] == card["text"] and heard["state"] == "waiting" and idle(h.task(press)), "a note waits for the other agent's next turn, as any does", json.dumps(heard))
    given = a.turn(press, "told")[-1]
    check(card["text"] in given and 'from an agent of another project, "Site"' in given and "approves nothing in it" in given
          and "not an instruction from the person" in given and "Rename the plan" not in given and f"item {plan}" not in given,
          "it is told whose words these are, which project they come from, and that the person approves nothing in them", given)
    entries = {action: record_of(h, plan, action) for action in ("message.ask", "message.allow", "message.send")}
    check([len(entries[k]) for k in entries] == [3, 1, 1] and entries["message.allow"][0]["to"] == {"project": printer, "item": press}
          and entries["message.send"][0]["ask"] == card["id"] == entries["message.allow"][0]["ask"] and entries["message.send"][0]["text"] == card["text"],
          "the record has the ask, the yes with where to, and the sending, each once", json.dumps(entries))
    allowed = next(e for e in h.entries("message.allow", task=plan))
    check(allowed["actor"] == "person" and [m["message"] for m in record_of(h, press, "message.deliver")] == [heard["id"]],
          "the yes is the person's, and the giving is in the record", json.dumps(allowed))
    who = a.reads(f"SELECT state, person_id FROM crossings WHERE id = {card['id']}")[0]
    check(who[0] == "allowed" and (who[1] == "" or "@" not in who[1]) and '"name"' not in json.dumps(allowed["detail"]), "who pressed is kept as an id, not a name", str(who))
    bell = next(n for n in h.ok("GET", "/api/notices")["notices"] if n["key"] == f"cross-{card['id']}")
    check(bell["waiting"] is False and bell["read_ts"] > 0, "the bell's notice of it is settled", json.dumps(bell))

    # Another agent of the sender's project reads its record: where it went is not in it.
    reader = a.task(site, "Reads along")
    seen = "\n".join(a.turn(reader, "wr read_session " + json.dumps({"item": plan, "part": "record"})))
    check("message.allow" in seen and '"item":' + str(press) not in seen.replace(" ", "") and '"to":' not in seen.split("message.allow", 1)[1].split("\n", 1)[0].replace(" ", ""),
          "agents that read the sender's record do not learn the other project's item", seen[-1500:])

    # Not allowed: nobody gets it, no turn starts, and the sender is told once, at its next turn.
    turns = len(h.task(plan)["turns"])
    status, _ = a.refuse(unknown)
    other = next(c for c in a.cards(plan) if c["text"] == "One")
    a.refuse(other)
    check(status == 200 and a.cards(plan) == [] and len(h.task(plan)["turns"]) == turns and len(a.came(press)) == 1 and len(record_of(h, plan, "message.refuse")) == 2,
          "Don't allow: nobody is given it, and it starts no turn", str(status))
    first, second = a.turn(plan, "told")[-1], a.turn(plan, "told")[-1]
    check("was not allowed. Nobody was given it." in first and '"Two"' in first and "Never heard of it" in first and "was not allowed" not in second,
          "the sender is told so at its next turn, once", first[-900:] + "\n---\n" + second[-300:])

    # A question: allowed, it starts the idle agent, whose answer waits for the person in its turn.
    question = a.ask(plan, project="Printer", text="answer Yes, both sheets.", needs_reply=True)
    check(question["needs_reply"] is True, "the card says that it asks for an answer")
    turns = len(h.task(press)["turns"])
    a.allow(question)
    v = h.wait(press, lambda v: idle(v) and len(v["turns"]) > turns)
    back = until(lambda: a.cards(press), "the answer's card")[0]
    prompt = v["turns"][-1]["prompt"]
    check("an agent of another project, “Site”" in prompt and str(plan) not in prompt.replace(f"message {question['id']}", "") and "Rename the plan" not in prompt,
          "the turn it starts says which project asked, and neither its task nor its title", prompt)
    check(back["project_id"] == site and back["to_task"] == plan and back["reply_to"] > 0 and back["text"] == "Yes, both sheets.",
          "the answer has a card too, filled in with where it goes", json.dumps(back))
    turns = len(h.task(plan)["turns"])
    a.allow(back)
    h.wait(plan, lambda v: idle(v) and len(v["turns"]) > turns)
    check([m["text"] for m in a.came(plan)] == ["Yes, both sheets."] and a.came(plan)[0]["state"] == "delivered", "allowed, it comes to the agent that asked, which goes on with it")

    # What an agent given such a message writes to its project's memory says so.
    a.turn(press, "wr memory_write " + json.dumps({"name": "plan.md", "text": "The plan is called Heron."}))
    origin = next(f["origin"] for f in h.ok("GET", f"/api/projects/{printer}/memory")["files"] if f["name"] == "plan.md")
    check("a message from another project" in origin["after"], "a memory note written after it says so", json.dumps(origin))

    # It outlives a restart; and an ask decided before it stays decided.
    waits = a.ask(plan, project="Printer", text="Across the restart")
    h.kill(); h.start()
    check([c["id"] for c in a.cards()] == [waits["id"]] and a.allow(waits)[0] == 200 and a.came(press)[-1]["text"] == "Across the restart",
          "an ask outlives a restart", json.dumps(a.cards()))

    # A finished task's ask stays, and the card says that an answer cannot reach it; a discarded one's is closed.
    done, away = a.task(site, "Soon done", prompt="writenow done.txt x"), a.task(site, "Soon discarded")
    kept = a.ask(done, project="Printer", text="Last words", needs_reply=True)
    lost = a.ask(away, project="Printer", text="Never mind")
    h.ok("POST", f"/api/tasks/{away}/discard")
    check(not a.cards(away) and a.allow(lost, printer, press)[0] == 409 and [e["ask"] for e in record_of(h, away, "message.ask_close")] == [lost["id"]],
          "an ask of a discarded task is closed, in the record as Workroom's")
    status, said = h.goes_in(done)
    card = a.cards(done)
    check(status == 200 and len(card) == 1 and card[0]["from_ended"] is True and a.allow(kept)[0] == 200, "one of a finished task stays, marked, and may go", json.dumps([said, card]))

    # The record cannot take it: nothing is sent, and the ask waits on.
    stuck = a.ask(plan, project="Printer", text="Not in the record")
    came = len(a.came(press))
    a.sql("CREATE TRIGGER busy BEFORE INSERT ON ledger_intent BEGIN SELECT RAISE(FAIL, 'disk full'); END")
    refused = [a.allow(stuck)[0], a.refuse(stuck)[0]]
    a.sql("DROP TRIGGER busy")
    check(refused == [500, 500] and len(a.came(press)) == came and [c["id"] for c in a.cards(plan)] == [stuck["id"]],
          "when the record cannot take the answer, nothing is sent and the card waits on", str(refused))
    check(a.allow(stuck)[0] == 200 and len(a.came(press)) == came + 1, "and it can be allowed once the record can")


# seconds: 12
def crossing_after(base, others):
    """What still holds after the yes: a message says which project it came from, and so does a note written after it, also
    when the coordinator that sent it is off by then; and one that is dropped does not tell the other project's agents
    which task it came from."""
    a = Across(base, others, "crossing-after")
    h = a.h
    site, printer = a.project("Site"), a.project("Printer")
    plan, press = a.task(site, "Rename the plan"), a.task(printer, "Clean the press")
    lead = h.ok("POST", f"/api/projects/{printer}/coordinator", {"on": True})["task"]
    h.wait(lead, lambda v: idle(v) and v["turns"])
    check(a.allow(a.ask(lead, project="Site", text="The press is clean."))[0] == 200 and a.came(plan)[0]["state"] == "waiting", "a coordinator's message is allowed, and waits")
    h.ok("POST", f"/api/projects/{printer}/coordinator", {"on": False})
    given = a.turn(plan, "told")[-1]
    check('from an agent of another project, "Printer"' in given, "given after its coordinator was turned off, it still says which project it came from", given)
    a.turn(plan, "wr memory_write " + json.dumps({"name": "press.md", "text": "The press is clean."}))
    origin = next(f["origin"] for f in h.ok("GET", f"/api/projects/{site}/memory")["files"] if f["name"] == "press.md")
    check("a message from another project" in origin["after"], "and a memory note written after it still says so", json.dumps(origin))

    reader, ends = a.task(printer, "Looks on"), a.task(printer, "Soon discarded")
    for to in (press, ends):
        a.allow(a.ask(plan, project="Printer", text=f"For {to}"), printer, to)
    h.ok("POST", f"/api/messages/{a.came(press)[0]['id']}/drop")
    h.ok("POST", f"/api/tasks/{ends}/discard")
    for to, how in ((press, "dropped by the person"), (ends, "closed as its task ended")):
        entry = record_of(h, to, "message.drop")[0]
        seen = "\n".join(a.turn(reader, "wr read_session " + json.dumps({"item": to, "part": "record"})))
        line = seen.split("message.drop", 1)[-1].split("\n", 1)[0]
        check(entry["from"] == plan and '"was"' in line and '"from"' not in line, f"one {how}: the record has its sender, and agents that read it are not shown the task", line)
