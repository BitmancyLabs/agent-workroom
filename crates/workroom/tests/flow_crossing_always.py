"""The flow check's parts for messages between two projects that the person always allows, each in a Workroom of its own:
`flow.py WORKROOM --only crossing_always`, `crossing_always_asks`, `crossing_always_loop` and `crossing_always_ends`.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/messages/always.rs crates/workroom/src/engine/messages/crossing.rs crates/workroom/src/engine/messages/crossing_person.rs
import json, threading, time
from flow_crossing import Across
from flowlib import check, idle, record_of, until

PASSED = '"state":"passed"'


class Always(Across):
    """The same Workroom, with what the person always allows in it."""
    def always(self, card, headers=None):
        return self.h.call("POST", f"/api/crossings/{card['id']}/always", {"project_id": card["project_id"], "task": card["to_task"]}, headers)

    def allowed(self, project):
        """What the settings of a project list: from it, and to it."""
        got = self.h.ok("GET", f"/api/projects/{project}/directions")
        return got["out"], got["in"]

    def begin(self, t, project, text="First"):
        """The person always allows messages from the project of `t` to that one."""
        status, said = self.always(self.ask(t, project=project, text=text))
        if status != 200:
            raise AssertionError(f"not allowed: {said}")

    def passes(self, t, **call):
        """Whether a message goes unasked, and what its agent hears."""
        had = {c["id"] for c in self.cards(t)}
        said = self.send(t, **call)
        new = [c for c in self.cards(t) if c["id"] not in had]
        return PASSED in said.replace(" ", "") and not new, said, (new or [None])[0]

    def stop(self, project, one):
        return self.h.call("POST", f"/api/projects/{project}/directions/{one['id']}/stop")


# seconds: 20
def crossing_always(base, others):
    """The person always allows messages from one project to another, on a card: that message goes, and later ones go with
    no card. The other direction asks. The other agent hears that nobody looked, both conversations and the record say by
    what it went, and both projects' settings list it."""
    a = Always(base, others, "crossing-always")
    h = a.h
    site, printer = a.project("Site"), a.project("Printer")
    plan, press = a.task(site, "Rename the plan"), a.task(printer, "Clean the press")
    before = a.turn(plan, "wr list_peers {}")

    card = a.ask(plan, project="Printer", text="First")
    goal = card["to"][0]
    check((goal["always"], goal["back"], card["asks_why"]) == (False, False, ""), "a card of a direction that is not always allowed says nothing of one", json.dumps(card))
    status, said = a.always(card, {"workroom-driver": "script"})
    check(status == 409 and "only a person" in said["error"] and a.allowed(site) == ([], []) and not a.came(press), "no command or script can always allow", json.dumps(said))
    status, _ = h.call("POST", f"/api/crossings/{card['id']}/always", {"project_id": "*", "task": press})
    check(status == 400 and a.allowed(site) == ([], []), "nor is there one for every project", str(status))
    answers = []
    pressed = [threading.Thread(target=lambda: answers.append(a.always(card)[0])) for _ in range(4)]
    for p in pressed: p.start()
    for p in pressed: p.join()
    (out, into), (there_out, there) = a.allowed(site), a.allowed(printer)
    check(sorted(answers) == [200, 409, 409, 409] and [m["text"] for m in a.came(press)] == ["First"] and len(out) == 1 and not into and not there_out,
          "pressed in four windows at once it is one allowance and one message, in one direction", json.dumps([answers, out, into, there_out]))
    check(out[0]["name"] == "Printer" and out[0]["project"] == printer and there[0]["name"] == "Site" and there[0]["id"] == out[0]["id"] and out[0]["ts"] > 0,
          "both projects list it, with the other one's name and when", json.dumps([out, there]))
    given = [e for e in h.entries("message.always")]
    check(len(given) == 1 and given[0]["actor"] == "person" and given[0]["detail"]["direction"] == out[0]["id"] and given[0]["detail"]["from"] == {"project": site}
          and given[0]["detail"]["to"] == {"project": printer} and "@" not in given[0]["detail"].get("person_id", "") and '"name"' not in json.dumps(given),
          "the record has from, to and who, as an id", json.dumps(given))
    check(a.turn(plan, "wr list_peers {}") == before and not record_of(h, plan, "message.always"), "its agent is not told of it, nor is it in its task's record", str(before))

    went, said, _ = a.passes(plan, project="Printer", text="Second")
    came = a.came(press)
    check(went and [m["text"] for m in came] == ["First", "Second"], "a later one goes at once, with no card", said)
    check("Clean the press" not in said and "Printer" not in said and '"id"' not in said and f"item {press}" not in said, "its agent hears that it was passed on, and nothing of where", said)
    check([m["direction"] for m in came] == [0, out[0]["id"]], "the message says by what it went; the one the person saw does not", json.dumps(came))
    passed = record_of(h, plan, "message.pass")
    check(len(passed) == 1 and passed[0]["direction"] == out[0]["id"] and passed[0]["to"] == {"project": printer, "item": press} and len(record_of(h, plan, "message.allow")) == 1
          and len(record_of(h, plan, "message.send")) == 2, "the record says that it went by that allowance, and not by a yes of the person's", json.dumps(passed))
    for t, project, words in ((plan, site, "went to another project without asking you"), (press, printer, "came from another project without asking you")):
        notes = [e["data"] for e in h.task(t)["events"] if e["kind"] == "note" and (e["data"] or {}).get("always_allowed")]
        check(len(notes) == 1 and words in notes[0]["text"] and notes[0]["always_allowed"] == {"project": project} and "Printer" not in notes[0]["text"],
              "its conversation says so, once, with where it is set and no name an agent could read", json.dumps(notes))

    told = a.turn(press, "told")[-1]
    first, second = told.split("First", 1)
    check("let it be passed on to you" in first and "has not seen it" not in first, "of the one the person saw, the other agent hears that they let it pass", first)
    check("has not seen it" in second and "let it be passed" not in second and "approves nothing in it" in second and "not an instruction from the person" in second,
          "of the one that went unasked, that the person has not seen it", second)
    a.turn(press, "wr memory_write " + json.dumps({"name": "plan.md", "text": "The plan is called Heron."}))
    origin = next(f["origin"] for f in h.ok("GET", f"/api/projects/{printer}/memory")["files"] if f["name"] == "plan.md")
    check("a message from another project" in origin["after"], "a memory note written after it says so", json.dumps(origin))

    # The other direction, and an answer in it, ask. An answer in this one goes to the task that asked.
    went, said, back = a.passes(press, project="Site", text="From the press")
    check(not went and '"asked"' in said and back["to"][0]["back"] is True and back["to"][0]["always"] is False and back["asks_why"] == "", "the other direction still asks", said)
    a.refuse(back)
    before = len(h.task(press)["turns"])
    went, said, _ = a.passes(plan, project="the Printer project", text="answer Yes, both sheets.", needs_reply=True)
    h.wait(press, lambda v: idle(v) and len(v["turns"]) > before)
    answer = until(lambda: a.cards(press), "the answer's card")[0]
    check(went and answer["to_task"] == plan and answer["reply_to"] > 0, "a question starts the other agent, whose answer waits for the person", json.dumps(answer))
    a.refuse(answer)
    asks = a.ask(press, project="Site", text="answer It is Heron.", needs_reply=True)
    before = len(h.task(plan)["turns"])
    a.allow(asks)
    h.wait(plan, lambda v: idle(v) and len(v["turns"]) > before)
    until(lambda: a.came(press)[-1]["text"] == "It is Heron.", "the answer")
    check(not a.cards(plan) and a.came(press)[-1]["reply_to"] > 0, "an answer in the direction that is allowed goes to the task that asked")

    # By what a message went cannot be read: the other agent is not told that the person let it pass.
    card = a.ask(press, project="Site", text="By what did I go")
    a.allow(card)
    a.sql(f"UPDATE crossings SET direction = 'unreadable' WHERE id = {card['id']}")
    told = a.turn(plan, "told")[-1]
    a.sql(f"UPDATE crossings SET direction = 0 WHERE id = {card['id']}")
    check("By what did I go" in told and "has not seen it" in told and "let it be passed" not in told, "where it cannot be known, the other agent hears that the person has not seen it", told)


# seconds: 25
def crossing_always_asks(base, others):
    """Where it is always allowed, a message still comes to the person when it is not plain where it goes, and when a limit is
    in the way: looked at anew for each. Its agent hears what it hears of a project that is not there."""
    a = Always(base, others, "crossing-always-asks")
    h = a.h
    site, printer = a.project("Site"), a.project("Printer")
    plan, press = a.task(site, "Rename the plan"), a.task(printer, "Clean the press")
    a.begin(plan, "Printer")
    unknown = a.send(plan, project="Never heard of it", text="x")
    a.refuse(a.cards(plan)[0])
    n = iter(range(100))

    def asks(why, what, named="Printer"):
        came = len(a.came(press))
        went, said, card = a.passes(plan, project=named, text=f"Note {next(n)}")
        check(not went and said == unknown and card and why in card["asks_why"] and len(a.came(press)) == came, f"{what}: a card that says why, and the agent hears today's words", f"{said} {json.dumps(card)}")
        a.refuse(card)

    def goes(what, to=press):
        went, said, _ = a.passes(plan, project="Printer", text=f"Note {next(n)}")
        check(went and a.came(to)[-1]["text"].startswith("Note"), what, said)

    asks("not quite that project's", "a name that only has the project's in it", "Printer supplies")
    ink = a.task(printer, "Order ink")
    asks("more than one open task", "two open tasks")
    lead = h.ok("POST", f"/api/projects/{printer}/coordinator", {"on": True})["task"]
    h.wait(lead, lambda v: idle(v) and v["turns"])
    goes("where the project has a coordinator, it goes to that", lead)
    h.ok("POST", f"/api/projects/{printer}/coordinator", {"on": False})
    h.ok("POST", f"/api/tasks/{ink}/discard")
    goes("with one open task again it goes to that")

    # A limit at the other end; the sender's own is told to its agent.
    h.ok("POST", f"/api/projects/{printer}/pause", {})
    asks("its project is paused", "a paused project is given nothing")
    h.ok("POST", f"/api/projects/{printer}/pause", {"paused": False})
    h.ok("POST", f"/api/tasks/{press}/archive", {})
    press_ts = h.task(press)["task"]["archived_ts"]
    until(lambda: int(time.time()) > press_ts, "the next second after archiving the task")
    h.ok("POST", f"/api/projects/{printer}/archive", {})
    asks("its project is archived", "nor an archived one")
    h.ok("POST", f"/api/projects/{printer}/archive", {"archived": False})
    asks("none of its open tasks", "a task archived before the project stays archived until the person brings it back")
    h.ok("POST", f"/api/tasks/{press}/archive", {"archived": False})
    check(len(a.allowed(site)[0]) == 1, "which keeps what is allowed")
    goes("and it goes again after")
    file = base / "workspaces" / "shelf" / "workspace.md"
    file.parent.mkdir(parents=True, exist_ok=True)
    def workspace(reach):
        file.write_text("---\nschema_version: 1\nname: Shelf\n" + (f"messages.reach: {reach}\n" if reach else "") + "---\n")
    workspace("")
    h.ok("POST", f"/api/projects/{printer}/settings", {"key": "workspace", "value": "shelf"})
    goes("a workspace with no limit keeps nothing")
    workspace("project")
    asks("none of its open tasks", "a limit of the other project's workspace")
    h.ok("POST", f"/api/projects/{printer}/settings", {"key": "workspace", "unset": True})
    h.ok("POST", f"/api/projects/{site}/settings", {"key": "workspace", "value": "shelf"})
    went, said, card = a.passes(plan, project="Printer", text="Now?")
    check(not went and card is None and "workspace keeps" in said, "a limit of the sender's own workspace: its agent hears why, and there is no card", said)
    h.ok("POST", f"/api/projects/{site}/settings", {"key": "workspace", "unset": True})
    a.setting("messages.reach", "family")
    went, said, card = a.passes(plan, project="Printer", text="Now?")
    check(not went and card is None and "another project" in said, "so it is with messages.reach family", said)
    a.setting("messages.reach", "project")

    # Two projects of one name.
    a.project("printer")
    asks("more than one of your projects", "two projects of that name")


# seconds: 25
def crossing_always_loop(base, others):
    """Two projects that are allowed in both directions do not talk to each other without end: a chain, and many messages
    from one task to another, come to a card, whose Allow is what starts them again. How much one turn sends holds too."""
    a = Always(base, others, "crossing-always-loop")
    h = a.h
    site, printer = a.project("Site"), a.project("Printer")
    plan, press = a.task(site, "Rename the plan"), a.task(printer, "Clean the press")
    a.begin(plan, "Printer")
    a.begin(press, "Site")
    for t in (plan, press):
        a.turn(t, "say ready")
    bounced = lambda: [m[0] for m in a.reads("SELECT hop FROM messages WHERE crossing != 0 AND text LIKE 'bounce%' ORDER BY id")]
    a.send(plan, project="Printer", text="bounce", needs_reply=True)
    card = until(a.cards, "the chain to come to the person")[0]
    for t in (plan, press):
        h.wait(t, idle)
    check(bounced() == [0, 1, 2, 3] and "messages in a row" in card["asks_why"] and len(a.cards()) == 1, "after four in a row the next one is a card, and nothing more starts", f"{bounced()} {json.dumps(card)}")
    check(a.allow(card)[0] == 200, "the person's yes to that one")
    card = until(a.cards, "the next chain to come to the person")[0]
    for t in (plan, press):
        h.wait(t, idle)
    check(bounced() == [0, 1, 2, 3, 0, 1, 2, 3] and "messages in a row" in card["asks_why"], "starts the chain again, for four and no more", f"{bounced()} {json.dumps(card)}")
    a.refuse(card)

    # The same text twice goes once.
    again = "wr send_message " + json.dumps({"project": "Printer", "text": "Is it ready?"})
    heard = [PASSED in x.replace(" ", "") for x in a.turn(plan, again, again)]
    cards = a.cards(plan)
    check(heard == [True, False] and len(cards) == 1 and "this text already" in cards[0]["asks_why"] and sum(m["text"] == "Is it ready?" for m in a.came(press)) == 1,
          "the same text again in one turn is a card", f"{heard} {json.dumps(cards)}")
    for card in cards: a.refuse(card)

    # Eight from one task to another in half an hour. A turn asks for three at most, those that went among them.
    a.sql("UPDATE messages SET created_ts = created_ts - 3600")
    say = lambda k: "wr send_message " + json.dumps({"project": "Printer", "text": f"Note {k}"})
    heard = a.turn(plan, *(say(k) for k in range(4)))
    check([PASSED in x.replace(" ", "") for x in heard] == [True] * 3 + [False] and "at most 3" in heard[3], "one turn sends three at most", str(heard))
    a.turn(plan, *(say(k) for k in range(4, 7)))
    a.turn(plan, say(7), say(8))
    went, _, card = a.passes(plan, project="Printer", text="Note 9")
    check(not went and "8 messages" in card["asks_why"] and sum(m["text"].startswith("Note") for m in a.came(press)) == 8, "the ninth in half an hour is a card", json.dumps(card))
    a.refuse(card)


# seconds: 25
def crossing_always_ends(base, others):
    """What is always allowed ends with Stop, from either project, and when a project moves to another organization, also
    while Workroom is stopped; it does not come back with the project. When the record cannot take a step, nothing is
    allowed and nothing is sent."""
    a = Always(base, others, "crossing-always-ends")
    h = a.h
    site, printer = a.project("Site"), a.project("Printer")
    plan, press = a.task(site, "Rename the plan"), a.task(printer, "Clean the press")

    # The record cannot take one of the steps: each of them stops it all.
    card = a.ask(plan, project="Printer", text="First")
    def stuck(action):
        a.sql(f"CREATE TRIGGER busy BEFORE INSERT ON ledger_intent WHEN NEW.line LIKE '%\"{action}\"%' BEGIN SELECT RAISE(FAIL, 'disk full'); END")
    for action in ("message.always", "message.allow", "message.send"):
        stuck(action)
        status, _ = a.always(card)
        a.sql("DROP TRIGGER busy")
        check(status == 500 and a.allowed(site) == ([], []) and not a.came(press) and [c["id"] for c in a.cards(plan)] == [card["id"]],
              f"when the record cannot take {action}, nothing is allowed or sent, and the card waits on", str(status))
    check(a.always(card)[0] == 200 and len(a.allowed(site)[0]) == 1, "and it can be always allowed once the record can")
    for action in ("message.pass", "message.send"):
        stuck(action)
        went, said, card = a.passes(plan, project="Printer", text=f"Without {action}")
        a.sql("DROP TRIGGER busy")
        check(not went and '"asked"' in said and "record" in card["asks_why"] and len(a.came(press)) == 1, f"without {action} in the record one is not sent unasked: it is a card", f"{said} {json.dumps(card)}")
        a.refuse(card)

    # It outlives a restart. Stop, from the project it goes to.
    caught = a.ask(press, project="Site", text="Caught by the stop")
    a.sql(f"UPDATE crossings SET state = 'going' WHERE id = {caught['id']}")
    check(not a.cards(press), "one that is looked at whether it goes unasked is on no card yet")
    h.kill(); h.start()
    check([c["id"] for c in a.cards(press)] == [caught["id"]] and a.refuse(caught)[0] == 200, "one that a stop caught there comes to the person after the start")
    check(a.passes(plan, project="Printer", text="After a restart")[0], "it outlives a restart")
    one = a.allowed(site)[0][0]
    third = a.project("Third")
    check(a.stop(third, one)[0] == 404 and len(a.allowed(site)[0]) == 1, "a project it is not about cannot stop it")
    check(a.stop(printer, one)[0] == 200 and a.allowed(site) == ([], []) == a.allowed(printer), "Stop, in the receiving project's settings, takes it out of both")
    ended = h.entries("message.always_end")[-1]
    came = len(a.came(press))
    went, said, card = a.passes(plan, project="Printer", text="After Stop")
    check(ended["actor"] == "person" and ended["detail"]["direction"] == one["id"] and not went and '"asked"' in said and card["asks_why"] == "" and len(a.came(press)) == came,
          "it is in the record as the person's, and the next message asks as if it had never been", json.dumps([ended, said]))
    check(a.stop(site, one)[0] == 200 and len([e for e in h.entries("message.always_end") if e["actor"] == "person"]) == 1, "a second press changes nothing")

    # Stop while a turn sends: what goes unasked after it answered is nothing.
    a.always(card)
    one = a.allowed(site)[0][0]
    unasked = lambda: a.reads(f"SELECT COUNT(*) FROM crossings WHERE direction = {one['id']}")[0][0]
    turns = len(h.task(plan)["turns"])
    h.prompt(plan, "\n".join("wr send_message " + json.dumps({"project": "Printer", "text": f"Racing {k}"}) for k in range(3)))
    until(unasked, "the first of them to go", every=0.01)
    a.stop(site, one)
    then = unasked()
    h.wait(plan, lambda v: idle(v) and len(v["turns"]) > turns)
    check(unasked() == then and then + len(a.cards(plan)) == 3, "a message that comes after Stop has answered is a card, also in a turn that runs", f"{then} {unasked()} {len(a.cards(plan))}")
    for c in a.cards(plan):
        a.refuse(c)

    # Moved, and moved back.
    h.ok("POST", "/api/orgs", {"id": "press", "name": "Press"})
    move = lambda project, org: h.ok("POST", f"/api/projects/{project}/settings", {"key": "org", "value": org} if org else {"key": "org", "unset": True})
    for moved in (site, printer):
        a.begin(plan, "Printer", f"Before {moved} moves")
        one = a.allowed(site)[0][0]
        move(moved, "press")
        check(a.allowed(site) == ([], []) == a.allowed(printer), "a project that moves ends it")
        move(moved, None)
        went, said, card = a.passes(plan, project="Printer", text=f"Back again {moved}")
        left = h.entries("project.left_behind")
        check(not went and a.allowed(site) == ([], []) and any(e["detail"].get("directions_ended") == [one["id"]] for e in left), "and it does not come back with the project; the record says so", said)
        a.refuse(card)

    # The settings file changed by hand while Workroom was stopped.
    a.begin(plan, "Printer", "Before it stops")
    file = base / "crossing-always-ends.toml"
    was = file.read_text() if file.exists() else ""
    folder = next(p["path"] for p in h.ok("GET", "/api/state")["projects"] if p["id"] == printer)
    h.kill()
    file.write_text(was + f'\n[projects."{folder}"]\norg = "press"\n')
    h.start()
    h.kill()
    file.write_text(was)
    h.start()
    went, said, _ = a.passes(plan, project="Printer", text="Home again")
    check(not went and a.allowed(site) == ([], []), "nor when it moved while Workroom was stopped, and was back before anybody looked", said)
