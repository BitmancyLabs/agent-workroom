"""The flow check's `crossing_limits` part, in a Workroom of its own: `flow.py WORKROOM --only crossing_limits` runs it
alone. What the parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/messages/crossing.rs crates/workroom/src/engine/messages/crossing_person.rs
import json
from flow_aside import Side
from flow_crossing import Across
from flowlib import check, idle, says, until


# seconds: 35
def crossing_limits(base, others):
    """What the person's yes to a message to another project does not go past: the settings, a limit of the organization or
    of either project's workspace, an agent's file, a project that is paused or archived, a task that ended, who is no
    task's agent; looked at when the message is asked for and again at Allow. And how much an agent may ask."""
    a = Across(base, others, "crossing-limits", {"WORKROOM_TEST_TRIES": "1"})
    h = a.h
    site, printer = a.project("Site"), a.project("Printer")
    plan = a.task(site, "Rename the plan")
    press, ink = a.task(printer, "Clean the press"), a.task(printer, "Order ink")
    error = lambda answer: (answer[0], answer[1].get("error", ""))
    goes = lambda card: {t["id"] for g in card["to"] for t in g["tasks"]}
    again = lambda card: next(c for c in a.cards() if c["id"] == card["id"])

    # Two tasks can be meant: none is picked. The person picks another than the guess.
    card = a.ask(plan, project="Printer", text="Which of you?")
    check(card["project_id"] == printer and card["to_task"] == 0 and goes(card) == {press, ink}, "with two open tasks the card asks which", json.dumps(card))
    status, said = error(a.allow(card, site, press))
    check(status == 409 and "not in the project you picked" in said, "the task has to be in the project that was picked", said)
    status, said = error(a.allow(card, site, plan))
    check(status == 409 and "project the message comes from" in said and not a.came(press), "it goes to no task of its own project", said)

    # The settings, at the ask and at Allow.
    for word in ("family", "off"):
        a.setting("messages.reach", word)
        status, said = error(a.allow(card, printer, press))
        check(status == 409 and "No message goes from that task" in said and again(card)["why"] == said and not a.came(press),
              f"with messages.reach {word} a card that waits cannot be allowed, and says why", f"{status} {said}")
        heard = a.turn(plan, "wr list_peers {}", 'wr send_message {"project": "Printer", "text": "Now?"}')
        check("another project" not in heard[0] and len(a.cards()) == 1, f"and with {word} an agent is not told of a way, nor has one", str(heard))
    a.setting("messages.reach", "project")

    # The organization's limit, which is stricter than the setting.
    a.setting("messages.reach", "goal")
    h.ok("POST", "/api/orgs", {"id": "press", "name": "Press"})
    h.ok("POST", "/api/orgs/press", {"limits": {"messages.reach": "project"}})
    left, right = a.project("Left", org="press"), a.project("Right", org="press")
    one, two = a.task(left, "One"), a.task(right, "Two")
    said = a.send(one, project="Right", text="Hello")
    check("organization keeps" in said and not a.cards(one), "an organization that keeps its agents' messages in their project has none cross", said)
    h.ok("POST", "/api/orgs/press", {"limits": {"messages.reach": None}})
    kept = a.ask(one, project="Right", text="Hello")
    h.ok("POST", "/api/orgs/press", {"limits": {"messages.reach": "project"}})
    status, said = error(a.allow(kept))
    check(status == 409 and "organization keeps" in said and not a.came(two), "also one that waited when the limit was set", said)
    a.setting("messages.reach", "project")

    # A workspace's limit counts at either end: each project may be in one of its own.
    def workspace(name, reach=""):
        file = base / "orgs" / "press" / "workspaces" / name / "workspace.md"
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(f"---\nschema_version: 1\nname: {name}\n" + (f"messages.reach: {reach}\n" if reach else "") + "---\n")
    h.ok("POST", "/api/orgs/press", {"limits": {"messages.reach": None}})
    workspace("desk"), workspace("shelf")
    for project, name in ((left, "desk"), (right, "shelf")):
        h.ok("POST", f"/api/projects/{project}/settings", {"key": "workspace", "value": name})
    card_now = lambda: again(kept)
    check(card_now()["why"] == "" and goes(card_now()) == {two}, "two workspaces with no limit keep nothing", json.dumps(card_now()))
    workspace("desk", "project")
    status, said = error(a.allow(kept, right, two))
    check(status == 409 and "workspace keeps" in said and card_now()["why"] == said and not a.came(two), "a limit the sender's workspace got while the card waited holds at Allow", said)
    heard = a.turn(one, "wr list_peers {}", 'wr send_message {"project": "Right", "text": "Now?"}')
    check("another project" not in heard[0] and "workspace keeps" in heard[1] and len(a.cards(one)) == 1, "and at the next ask, which its agent is told of no way for", str(heard))
    workspace("desk")
    for reach in ("project", "off"):
        workspace("shelf", reach)
        status, said = error(a.allow(kept, right, two))
        check(status == 409 and "workspace keeps" in said and card_now()["why"] == "" and not goes(card_now()) and not a.came(two),
              f"the other project's workspace alone, with {reach}, keeps its tasks from being given one", f"{said} {card_now()}")
    asked = a.send(one, project="Right", text="Is it so?")
    check('"asked"' in asked and "workspace" not in asked, "of which the asking agent hears nothing", asked)
    a.refuse(a.cards(one)[-1])
    workspace("shelf", "goal")
    check(goes(card_now()) == {two}, "a limit that lets messages go as far as a goal keeps none", json.dumps(card_now()))
    (base / "orgs" / "press" / "workspaces" / "shelf" / "workspace.md").write_text("odd words\n")
    status, said = error(a.allow(kept, right, two))
    check(status == 409 and not a.came(two), "a workspace whose file cannot be used lets none across", said)
    workspace("shelf")

    # An agent's file: who is not messaged is not offered, nor one that cannot answer a question; who does not send, asks nothing.
    for name, word in (("Teller", "send"), ("Listener", "receive")):
        h.ok("POST", "/api/orgs/default/agents", {"name": name, "kind": "claude", "messages": word})
    teller, listener = a.task(printer, "Tells", agent="teller"), a.task(printer, "Listens", agent="listener")
    question = a.ask(plan, project="Printer", text="Is it so?", needs_reply=True)
    check(goes(again(card)) == {press, ink, listener} and goes(question) == {press, ink}, "a task whose agent is not messaged, or cannot answer, is not offered", json.dumps(question["to"]))
    answers = [error(a.allow(question, printer, t)) for t in (teller, listener)]
    check([s for s, _ in answers] == [409, 409] and "not messaged" in answers[0][1] and "cannot answer" in answers[1][1], "nor allowed", str(answers))
    check("does not send" in a.send(listener, project="Site", text="x") and not a.cards(listener), "an agent whose file says that it does not send asks for nothing")

    # Paused, archived, ended, and what is no task of a project.
    h.ok("POST", f"/api/projects/{printer}/pause", {})
    status, said = error(a.allow(card, printer, press))
    check(status == 409 and "its project is paused" in said and again(card)["to"][0]["why"] == "its project is paused" and not goes(again(card)), "nothing goes to a paused project", said)
    h.ok("POST", f"/api/projects/{printer}/pause", {"paused": False})
    h.ok("POST", f"/api/tasks/{ink}/archive", {})
    status, said = error(a.allow(card, printer, ink))
    check(status == 409 and "it is archived" in said, "nor to an archived task", said)
    h.ok("POST", f"/api/tasks/{teller}/discard")
    status, said = error(a.allow(card, printer, teller))
    check(status == 409 and "it has ended" in said, "nor to one that ended", said)
    chat = h.ok("POST", "/api/chats", {"prompt": "say hi"})["id"]
    h.wait(chat, idle)
    status, said = error(a.allow(card, printer, chat))
    check(status == 409 and "quick chat" in said and "other_projects" not in "".join(a.turn(chat, "wr list_peers {}")), "nor to or from a quick chat", said)
    a.turn(chat, 'wr send_message {"project": "Printer", "text": "From a chat"}')
    side = Side(h, press)
    asked = side.ask('wr list\nwr send_message {"project": "Site", "text": "From the side"}')
    side.answered(asked)
    made = h.ok("POST", f"/api/projects/{printer}/tries", {"title": "Same work", "prompt": 'wr send_message {"project": "Site", "text": "From an attempt"}',
                                                          "attempts": [{"kind": "claude"}, {"kind": "claude"}]})
    h.ok("POST", f"/api/projects/{printer}/tries/{made['id']}/start")
    pair = [x["task"] for x in made["attempts"]]
    for x in pair:
        h.wait(x, lambda v: idle(v) and v["turns"])
    status, said = error(a.allow(card, printer, pair[0]))
    check(status == 409 and "attempts" in said and not goes(again(card)) & set(pair), "nor to one of several attempts", said)
    check({c["text"] for c in a.cards()} == {"Which of you?", "Is it so?", "Hello"}, "and a side question, an attempt and a quick chat ask for none", str([c["text"] for c in a.cards()]))
    check(not a.came(press) and not a.came(listener), "after all of that nobody was given anything")

    # A coordinator counts as being in its project: it is the guess, and it asks like any task's agent.
    lead = h.ok("POST", f"/api/projects/{printer}/coordinator", {"on": True})["task"]
    h.wait(lead, lambda v: idle(v) and v["turns"])
    check(again(card)["to_task"] == lead, "where the project has a coordinator, that is the guess", json.dumps(again(card)))
    from_lead = a.ask(lead, project="Site", text="The press is clean.")
    check(from_lead["from_project"] == printer and from_lead["to_task"] == plan and a.allow(from_lead)[0] == 200 and a.came(plan)[-1]["text"] == "The press is clean.",
          "a coordinator's message goes as one of the project it coordinates", json.dumps(from_lead))
    status, _ = a.allow(again(card))
    check(status == 200 and a.came(lead)[-1]["text"] == "Which of you?", "and it is given one")
    h.ok("POST", f"/api/projects/{printer}/coordinator", {"on": False})
    status, said = error(a.allow(question, printer, lead))
    check(status == 409, "one that was turned off is not", said)
    a.refuse(question)

    # What is not seen is written out, and a token is taken out, before the person reads it.
    fake = "sk-ant-api03-" + "Ab1_Cd2-Ef" * 4
    lines = "wr send_message " + json.dumps({"project": "Prin\u200bter", "text": f"one\r\n<!-- two --> [here](http://x.example)\u200b\u202e {fake}"})
    a.turn(plan, lines, key_anyway=True)
    odd = a.cards(plan)[-1]
    check(odd["text"] == "one\n<!-- two --> [here](http://x.example)<U+200B><U+202E> [a key or sign-in was here and was removed]" and odd["project_named"] == "Prin<U+200B>ter",
          "a character nobody would see is written out, and a token is taken out", json.dumps(odd["text"]))
    a.allow(odd, printer, press)
    check(a.came(press)[-1]["text"] == odd["text"], "and what the card says is what is given")

    # How much: the same once, three a turn, five waiting. The wait does not go with it.
    say = lambda n, **more: "wr send_message " + json.dumps({"project": "Printer", "text": f"Note {n}", **more})
    heard = a.turn(plan, say(1, needs_reply=True, wait_seconds=200), say(1), say(2), say(3), say(4))
    check('"asked"' in heard[0] and "not asked twice" in heard[1] and all('"asked"' in x for x in heard[2:4]) and "at most 3" in heard[4],
          "the same message is not asked twice while it waits, and one turn asks for three at most", str(heard))
    heard = a.turn(plan, say(5), say(6), say(7))
    check('"asked"' in heard[1] and "wait for the person already" in heard[2] and len(a.cards(plan)) == 5, "five of one task wait at most", str(heard))
    a.refuse(a.cards(plan)[0])
    check('"asked"' in a.turn(plan, say(8))[-1], "one decided makes room for the next")
    for c in a.cards(plan):
        a.refuse(c)

    # A chain: the fifth message in a row is still asked for, the card says so, and the yes starts it again.
    # What still waits for either of them is given first, so that the chain begins with the question.
    turns = lambda t: len(h.task(t)["turns"])
    for t in (plan, press):
        a.turn(t, "say ready")
        a.turn(t, "say ready")
    mail = a.ask(plan, project="Printer", text="bounce", needs_reply=True)
    at, seen = [press, plan], []
    for n in range(5):
        before = turns(at[n % 2])
        status, said = a.allow(mail, printer if n % 2 == 0 else site, at[n % 2])
        if status != 200:
            break
        h.wait(at[n % 2], lambda v: idle(v) and len(v["turns"]) > before)
        mail = until(lambda: a.cards(at[n % 2]), "the next answer's card")[0]
        seen.append("in a row" in mail["hint"])
    hops = [m[0] for m in a.reads("SELECT hop FROM messages WHERE crossing != 0 AND text LIKE 'bounce%' ORDER BY id")]
    check(seen == [False, False, False, True, False] and hops == [0, 1, 2, 3, 0], "the limit on a chain holds across projects: the card says so, and the person's yes starts it again",
          f"{seen} {hops}")
