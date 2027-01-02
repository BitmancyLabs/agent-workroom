"""The flow check's `places` part, in a Workroom of its own: `flow.py WORKROOM --only places` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/api/place.rs crates/workroom/src/engine/placing.rs crates/workroom/web-app/src/lib/call.ts
import concurrent.futures
import json
import pathlib
import re
import sqlite3
import subprocess
import threading
import urllib.request
from flow_agent_notes import Agents
from flowlib import check, idle, new_repo, says, Workroom


# seconds: 70
def places(base, others):
    """A request about a thing of another organization than the one it names is refused as one about a thing that is not
    there, whatever kind of thing it is; one that names no organization, as a person's own command does, has them all."""
    h = Workroom(base / "h-places").start(); others.append(h)
    h.ok("POST", "/api/orgs", {"id": "press", "name": "Press"})
    for org in ("default", "press"):
        for name in ("Ann", "Ben"):
            h.ok("POST", f"/api/orgs/{org}/agents", {"name": name, "kind": "claude"})
    pa = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-places-a"))})["id"]
    pb = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-places-b")), "org": "press"})["id"]

    def fill(org, project):
        t = h.new_task(project, "wr ask_for_folder " + json.dumps({"what": "the letters", "why": "to read"}), start=True, title="Asks")
        h.wait(t, idle)
        other = h.new_task(project, "wr propose_task " + json.dumps({"title": "More", "prompt": "say x"}), start=True, title="Proposes")
        h.wait(other, idle)
        h.ok("POST", f"/api/tasks/{t}/links", {"task": other, "as": "relates"})
        chat = h.ok("POST", "/api/chats", {"org": org, "title": "Hi", "prompt": "say hi"})["id"]
        h.wait(chat, idle)
        room = h.ok("POST", "/api/rooms", {"org": org, "name": "Table", "agents": ["ann", "ben"]})["room"]["id"]
        h.ok("POST", "/api/hooks", {"id": f"{org}-hook", "project_id": project})
        st = h.ok("GET", "/api/state")
        crosses = h.new_task(project, 'wr send_message {"project": "elsewhere", "text": "x"}', start=True, title="Crosses")
        h.wait(crosses, idle)
        crossing = next(c["id"] for c in h.ok("GET", "/api/state")["crossings"] if c["from_task"] == crosses)
        share = next(s["id"] for s in st["shares"] if s["task_id"] == t)
        proposal = next(p["id"] for p in st["proposals"] if p["from_task"] == other)
        link = next(x["id"] for x in st["links"] if t in (x["from"], x["to"]))
        # Each is refused or changes nothing in its own organization. With each, the same about a number or a name that
        # was never given: the answer for the other organization's has to be that one, word for word but for the number.
        return [("GET", f"/api/tasks/{t}", None), ("GET", f"/api/tasks/{chat}", None), ("GET", f"/api/projects/{project}/memory", None),
                ("GET", f"/api/rooms/{room}", None), ("GET", f"/api/orgs/{org}/agents", None), ("GET", f"/api/board?project={project}", None),
                ("GET", f"/api/tasks?project={project}", None), ("GET", f"/api/record?task={t}", None),
                ("POST", "/api/tasks", {"project_id": project}), ("POST", f"/api/hooks/{org}-hook", {"project_id": 0}),
                ("POST", f"/api/crossings/{crossing}/none", {}), ("POST", f"/api/shares/{share}/none", {}), ("POST", f"/api/proposals/{proposal}/none", {}), ("POST", f"/api/links/{link}/none", {})]

    asks = {"default": fill("default", pa), "press": fill("press", pb)}
    named = {}
    for title, name in (("Here", "repo-places-c"), ("There", "repo-places-b")):
        if title == "Here":
            pc = h.ok("POST", "/api/projects", {"path": str(new_repo(base / name))})["id"]
        t = h.new_task(pa, "wr propose_task " + json.dumps({"title": title, "prompt": "say x", "project": name}), start=True, title=title)
        h.wait(t, idle)
        named[title] = next(p["project_id"] for p in h.ok("GET", "/api/state")["proposals"] if p["from_task"] == t)
    check(named == {"Here": pc, "There": pa}, "an agent may name another project of its organization for a task it proposes, and of no other", str(named))

    def never(ask):
        """The same request about a thing that does not exist."""
        method, path, body = ask
        name = lambda text: re.sub(r"\d+(?=/|$)", "987654", re.sub(r"(default|press)(-hook)?", "never", text))
        return method, name(path), body and {k: 987654 if v else v for k, v in body.items()}

    def counted():
        return {(x["ask"], x["from"], x["why"]): x["times"] for x in h.ok("GET", "/api/places")["not"]}

    def new(send):
        """What is counted for what `send` does, without who sent it."""
        before = counted(); answers = send(); after = counted()
        return answers, sum(n - before.get(k, 0) for k, n in after.items()), {k[2] for k, n in after.items() if n != before.get(k, 0)}

    for org, other in (("default", "press"), ("press", "default")):
        send = lambda headers: [(m, p, *h.call(m, p, b, headers)) for m, p, b in asks[org]]
        plain, n, why = new(lambda: send({}))
        check(n == len(plain) and why == {"names no organization"}, f"a request about {org}'s things that names no organization is counted", f"{n} {why}")
        own, n, why = new(lambda: send({"workroom-org": org}))
        check(n == 0, f"one that names {org} is not: each thing is known to be there", f"{n} {why} {counted()}")
        away, n, why = new(lambda: send({"workroom-org": other}))
        check(n == len(away) and why == {"in another organization"}, f"one that names {other} is, for every kind of thing", f"{n} of {len(away)} {why}")
        check([a[:3] for a in plain] == [a[:3] for a in own], "both are answered alike", str([(a[:3], c[2]) for a, c in zip(plain, own) if a[2] != c[2]]))
        gone = [(m, p, *h.call(m, p, b, {"workroom-org": other})) for m, p, b in map(never, asks[org])]
        said = lambda rows: [(status, re.sub(r'"[^"]*"|\d+', "N", answer.get("error", str(answer)))) for _, _, status, answer in rows]
        check(all(a[2] in (400, 404) for a in away) and said(away) == said(gone),
              f"{other} hears the same of {org}'s things as of things that never were", str([x for x in zip(away, gone) if said([x[0]]) != said([x[1]])]))

    # A project that moves takes its tasks along, and what is both ends' business is in both or in neither.
    task = asks["default"][0][1]
    h.ok("POST", f"/api/projects/{pa}/settings", {"key": "org", "value": "press"})
    _, n, _ = new(lambda: h.call("GET", task, headers={"workroom-org": "press"}))
    check(n == 0, "a task is where its project is now", str(counted()))
    for org in ("../press", "gone", ""):
        _, n, why = new(lambda: h.call("GET", f"/api/orgs/{org or 'default'}/agents", headers={"workroom-org": org or "press"}))
        check(n == 1 and why == {"in another organization"}, f"an organization that is not there holds nothing ({org or 'the other'})", f"{n} {why}")
    _, n, _ = new(lambda: [h.call("GET", p, headers={"workroom-org": "press"}) for p in ("/api/state", "/api/accounts", "/api/doctor", "/api/orgs")])
    check(n == 0, "a list that is asked for with an organization, and what is this computer's, fit", str(counted()))

    # A note of a project's memory names the task its agent was on. The title of one that is in another organization by
    # now is told to nobody there, on the page or by the tools; the project's own tasks move along with it.
    writer = h.new_task(pa, "wr memory_write " + json.dumps({"name": "moved.md", "text": "x"}), start=True, title="Quiet words")
    h.wait(writer, idle)
    def named_by():
        origin = h.ok("GET", f"/api/projects/{pa}/memory")["files"][0]["origin"]
        t = h.new_task(pa, 'wr memory_list {}\nwr memory_read {"name": "moved.md"}\nargv', start=True, title="Reads")
        return origin, "\n".join(says(h.wait(t, idle)))
    h.ok("POST", f"/api/projects/{pa}/settings", {"key": "org", "unset": True})
    origin, heard = named_by()
    check(origin["title"] == "Quiet words" and heard.count('"Quiet words"') == 2, "a note names its task where the project moved with it", json.dumps(origin) + heard[:900])
    db = sqlite3.connect(h.home / "workroom.db", timeout=20)
    db.execute("UPDATE tasks SET project_id = ? WHERE id = ?", (pb, writer)); db.commit()
    origin, heard = named_by()
    check(origin["task"] == writer and origin["title"] is None and f"written by the agent on task {writer}, " in heard and "Quiet words" not in heard,
          "the title of a task that is in another organization by now is not told, on the page or to agents", json.dumps(origin) + heard[:900])
    db.execute("UPDATE tasks SET project_id = ? WHERE id = ?", (pa, writer)); db.commit(); db.close()

    # A proposal is accepted for the project it was made for where the request names none: that one counts too.
    made = next(p["id"] for p in h.ok("GET", "/api/state")["proposals"] if p["project_id"] == pc)
    h.ok("POST", f"/api/projects/{pc}/settings", {"key": "org", "value": "press"})
    before = len(h.ok("GET", "/api/state")["tasks"])
    status, said = h.call("POST", f"/api/proposals/{made}/accept", {}, {"workroom-org": "default"})
    check(status == 400 and "choose the project the task belongs in" in said.get("error", "") and len(h.ok("GET", "/api/state")["tasks"]) == before,
          "a proposal whose project is in another organization by now makes no task there", f"{status} {said}")
    h.ok("POST", f"/api/projects/{pc}/settings", {"key": "org", "unset": True})
    status, said = h.call("POST", f"/api/proposals/{made}/accept", {}, {"workroom-org": "default"})
    check(status == 200 and len(h.ok("GET", "/api/state")["tasks"]) == before + 1, "back in its own it does", f"{status} {said}")

    # What a request names beside its path counts too.
    mine = int(asks["default"][0][1].rsplit("/", 1)[1])
    def judged(what, method, path, body, org, fits, query=""):
        _, n, _ = new(lambda: h.call(method, path + query, body, headers={"workroom-org": org}))
        check((n == 0) == fits, what, f"{method} {path} {body} for {org}: {n}")
    ids = [x["id"] for x in h.ok("GET", "/api/notices?org=press")["notices"]][:1]
    judged("a notice named by its number is its organization's", "POST", "/api/notices/read", {"ids": ids}, "default", not ids)
    judged("and may be marked there", "POST", "/api/notices/read", {"ids": ids}, "press", True)
    theirs, free = base / "repo-places-b", base / "of-no-project"
    free.mkdir()
    for folder, fits in ((theirs, False), (theirs / ".git", False), (base, False), (free, True)):
        judged(f"a folder to be read, {folder.name}, counts by the projects in it and around it", "POST", "/api/shares",
               {"task_id": mine, "folder": str(folder), "for": "nobody"}, "default", fits)
    judged("a task whose summary is to go with a message counts too", "POST", f"/api/tasks/{mine}/prompt",
           {"text": "say x", "attachments": [{"task": int(asks["press"][0][1].rsplit("/", 1)[1])}]}, "default", False)
    judged("the space typed before a folder changes nothing", "POST", "/api/shares", {"task_id": mine, "folder": f" {theirs}", "for": "nobody"}, "default", False)
    judged("a budget of an organization is that one's", "POST", "/api/budgets", {"scope": "org:press"}, "default", False)
    h.ok("POST", "/api/budgets", {"id": "p", "scope": "org:press", "measure": "turns", "limit": 3, "period": "month"})
    judged("also once it is there", "POST", "/api/budgets/p", {}, "default", False)
    h.ok("POST", "/api/budgets", {"id": "ours", "scope": "org:default", "measure": "turns", "limit": 3, "period": "month"})
    judged("a budget that is to count another organization is about that one too", "POST", "/api/budgets/ours", {"scope": "org:press", "limit": "x"}, "default", False)
    h.ok("POST", "/api/budgets", {"id": "each", "scope": "item", "measure": "turns", "limit": 3, "period": "month"})
    theirs_item = int(asks["press"][0][1].rsplit("/", 1)[1])
    judged("turns let past a budget of each item are about that item", "POST", "/api/budgets/each/allow", {"turns": 2, "item": theirs_item}, "default", False)
    judged("and may be let past it where the item is", "POST", "/api/budgets/each/allow", {"turns": 2, "item": theirs_item}, "press", True)
    h.ok("POST", "/api/orgs", {"id": "short", "name": "Short"})
    h.ok("POST", "/api/budgets", {"id": "left", "scope": "org:short", "measure": "turns", "limit": 3, "period": "month"})
    h.ok("POST", "/api/orgs/short/remove")
    judged("a budget of an organization that was removed is the built-in one's, as its projects are", "POST", "/api/budgets/left", {}, "default", True)
    judged("a header and a query that name two organizations fit neither", "GET", "/api/record", None, "default", False, "?org=press&limit=5")
    judged("a list for an organization that is not there does not fit", "GET", "/api/state", None, "nowhere", False)
    judged("a project that is sent to another organization is asked for where it is", "POST", f"/api/projects/{pa}/settings", {"key": "org", "value": "press"}, "default", True)

    # One thing asked for alone is where the lists have it: the record's part for an organization is worked out for all of
    # it in one go, in another place of the program (`Placing`).
    lists = {org: {tuple(e["subject"].split("/")) for e in h.ok("GET", f"/api/record?org={org}&limit=2000")["entries"]
                   if e["subject"].split("/")[0] in ("task", "project", "room")} for org in ("default", "press")}
    paths = {"task": "/api/tasks/{}/links", "project": "/api/projects/{}/shares", "room": "/api/rooms/{}"}
    # The quick chats' own project holds every organization's.
    chats = ("project", str(h.ok("GET", "/api/state")["chats_project"]))
    odd = [(kind, n, org) for org in lists for kind, n in sorted((lists["default"] | lists["press"]) - {chats})
           if (new(lambda: h.call("GET", paths[kind].format(n), headers={"workroom-org": org}))[1] == 0) != ((kind, n) in lists[org])]
    check(not odd and all(len(v) >= 3 for v in lists.values()) and not lists["default"] & lists["press"],
          "each task, project and team chat is where the record's part for an organization has it", f"{odd} of {lists}")

    lists_apart(h, pa, pb)
    left_behind(h, base)
    answers_apart(h, pb)
    suggestions_apart(h, pa, pb)
    learned_stays(h, pa)
    messages_stay(h, base)

    names = json.dumps(h.ok("GET", "/api/places"))
    check("Asks" not in names and "press-hook" not in names and str(base) not in names, "what is counted names no thing", names[:300])


def answers_apart(h, pb):
    """What a change of something the organizations share answers, refused or made, names nothing of another one."""
    ours = {"workroom-org": "default"}
    def said(path, body, status):
        got, answer = h.call("POST", path, body, headers=ours)
        text = json.dumps(answer)
        check(got == status and "walrus" not in text.lower() and "press" not in text.lower(), f"POST {path} {json.dumps(body)[:60]} names nothing of the other", f"{got} {text[:600]}")
        return answer
    login = lambda n: {"id": n, "kind": "claude", "login_dir": f"~/logins/{n}"}
    h.ok("POST", "/api/accounts", {**login("lent"), "offer": True})
    accept(h)
    for org, name in (("default", "Heron"), ("press", "Walrus")):
        h.ok("POST", f"/api/orgs/{org}/agents", {"name": f"{name} clerk", "kind": "claude", "account": "lent"})
    busy = h.new_task(pb, "sleep 60", start=True, title="Walrus works as it", kind="lent")
    h.wait(busy, lambda v: v["task"]["state"] == "working" and v["sessions"])
    users = h.ok("GET", "/api/accounts/lent/users?org=default")["users"]
    check(sorted(map(json.dumps, users), key=len)[:2] == ['{"elsewhere": true, "working": true}', '{"elsewhere": true, "working": false}'] and len(users) == 3,
          "who uses an account is counted where it is another organization's, with whether it works", str(users))
    named = "\"the named agent heron-clerk\", \"2 items and agents of other organizations\""
    refused = said("/api/accounts/lent", {"kind": "copilot"}, 409)
    check(named in json.dumps(refused["api"]), "a switch that is asked about first says who uses it", str(refused))
    refused = said("/api/accounts/lent", {"kind": "copilot", "fresh": True}, 409)
    check("an item or agent of another organization is working now" in refused["error"], "and one that works stops it", str(refused))
    everyone = json.dumps(h.call("POST", "/api/accounts/lent", {"kind": "copilot"})[1])
    check("Walrus works as it" in everyone and "press/walrus-clerk" in everyone, "one that names no organization hears all of them", everyone)
    # Every answer that has the settings in it.
    h.ok("POST", "/api/accounts", {**login("walrus-login"), "label": "Walrus login", "offer": True, "orgs": ["press"]})
    accept(h)
    for path, body in (("/api/accounts/lent/offer", {"offer": False}), ("/api/settings", {"key": "agent.kinds", "value": "lent"})):
        got = h.call("POST", path, body, headers=ours)[1]
        rows = [c for c in got["agent_choices"] if c["word"] == "walrus-login"]
        check(rows and "name" not in rows[0] and rows[0]["elsewhere"] and "Walrus login" not in json.dumps(got), f"POST {path} answers with the other's account as one elsewhere", str(rows))
    cfg = pathlib.Path(h.env["WORKROOM_CONFIG"])
    was_cfg = cfg.read_text()
    for key, value in (("web.account", "walrus-login"), ("web.search", "account")):
        if key == "web.search":
            cfg.write_text(was_cfg + '\n[web]\naccount = "walrus-login"\n')
        st, got = h.call("POST", "/api/settings", {"key": key, "value": value}, headers=ours)
        check(st == 400 and got.get("error") == "not saved: that account is not allowed for this organization. Choose another one",
              f"POST /api/settings refuses {key} for another organization without naming it", str((st, got)))
    cfg.write_text(was_cfg)
    accept(h)
    gone = said("/api/accounts/lent/remove", {"anyway": True}, 200)
    check("an item or agent of another organization was stopped" in gone["said"], "an account taken away says that it stopped something elsewhere", gone["said"])
    refused = said("/api/accounts", login("lent"), 409)
    check("the named agent heron-clerk and 2 items and agents of other organizations" in refused["error"], "its id is not given again while it is used", refused["error"])
    # A tool the other's agent names already: its file is left as it is, and the answer says so.
    late = lambda: next(a for a in h.ok("GET", "/api/orgs/press/agents")["agents"] if a["id"] == "ben")
    h.ok("POST", "/api/mcp", {"id": "latertool", "command": "/bin/cat"})
    h.ok("POST", "/api/mcp/latertool/users", {"agents": [{"org": "press", "id": "ben"}]})
    config = h.ok("GET", "/api/settings")["file"]
    kept = open(config, encoding="utf-8").read()
    with open(config, "w", encoding="utf-8") as f:
        f.write(re.sub(r"(?ms)^\[mcp\.latertool\]\n.*?(?=^\[|\Z)", "", kept))
    made = said("/api/mcp", {"id": "latertool", "command": "/bin/cat", "users": {"agents": [{"org": "default", "id": "ben"}]}}, 200)
    check("latertool" in json.dumps(late()) and "An agent of another organization has it too" in made["said"], "a tool added under an id the other's agent names leaves its file, and says so", f"{made} {late()}")


def suggestions_apart(h, pa, pb):
    """What waits for an agent's notes and skills, and those, are the business of that agent's organization alone."""
    accept(h)
    words, waits, asks = {"default": "kestrel", "press": "puffin"}, {}, {}
    state = lambda org: h.ok("GET", f"/api/state?org={org}")
    for org, project in (("default", pa), ("press", pb)):
        word = words[org]
        lesson = {"action": "add", "text": f"A {word} lesson.", "why": f"{word} why", "happened": f"{word} went wrong"}
        t = h.new_task(project, "wr suggest_note " + json.dumps(lesson), title=f"The {word} task", agent="ann", start=True)
        h.wait(t, lambda v: idle(v) and v["turns"])
        waits[org] = next(s for s in state(org)["suggestions"] if s.get("from_task") == t)
        notes = f"/api/orgs/{org}/agents/ann/notes"
        note = h.ok("POST", notes, {"text": f"A {word} note."})["note"]
        change = h.ok("GET", notes)["changes"][0]["id"]
        skill = {"action": "add", "name": f"{word}-list", "description": f"A {word} how-to.", "text": f"{word} steps", "why": f"{word} why", "happened": f"{word} went wrong"}
        t2 = h.new_task(project, "wr suggest_skill " + json.dumps(skill), title=f"The {word} list", agent="ann", start=True)
        h.wait(t2, lambda v: idle(v) and v["turns"])
        n2 = next(s for s in state(org)["suggestions"] if s.get("from_task") == t2)["id"]
        skills, says = f"/api/orgs/{org}/agents/ann/skills", f"For {word}.\n\nSteps."
        h.ok("POST", skills, {"name": "mine", "text": says})
        n = waits[org]["id"]
        asks[org] = [("POST", f"/api/suggestions/{n}/approve", {"text": lesson["text"]}), ("POST", f"/api/suggestions/{n}/dismiss", {}),
                     ("GET", notes, None), ("POST", notes, {"text": "From outside."}), ("POST", f"{notes}/{note}", {"text": "From outside.", "was": f"A {word} note."}),
                     ("POST", f"{notes}/{note}/remove", {"was": f"A {word} note."}), ("POST", f"/api/orgs/{org}/agents/ann/note-changes/{change}/undo", {}),
                     ("POST", f"/api/suggestions/{n2}/approve", {"text": f"A {word} how-to.\n\n{word} steps"}), ("GET", skills, None),
                     ("POST", skills, {"name": "b", "text": "From.\n\nOutside."}), ("POST", f"{skills}/mine", {"text": "From.\n\nOutside.", "was": says}), ("POST", f"{skills}/mine/remove", {"was": says})]
    for org, other in (("default", "press"), ("press", "default")):
        here = state(org)
        away = [s for s in here["suggestions"] if s["id"] == waits[other]["id"]]
        check(waits[org] in here["suggestions"] and away == [{"id": waits[other]["id"], "org": other, "elsewhere": True}] and words[other] not in json.dumps(here)
              and [set(s) for s in here["suggestions"] if s["org"] == other] == [{"id", "org", "elsewhere"}] * 2,
              f"a suggestion that waits in {other} only counts for {org}: no name and no word", str(away))
        never = lambda path: re.sub(r"suggestions/\d+", "suggestions/987654", path.replace(f"/orgs/{org}/", "/orgs/never/"))
        said = lambda name: [(status, re.sub(r'"[^"]*"|\d+', "N", answer.get("error", str(answer)))) for status, answer in
                             (h.call(m, name(p), b, headers={"workroom-org": other}) for m, p, b in asks[org])]
        refused = said(str)
        check(refused == said(never) and all(status in (400, 404) for status, _ in refused), f"{other} is refused {org}'s suggestions, notes, skills and their undo as things that never were", str(refused))
        kept = h.ok("GET", asks[org][2][1])
        check([n["says"] for n in kept["notes"]] == [f"A {words[org]} note."] and [n["says"] for n in h.ok("GET", asks[org][8][1])["skills"]] == [f"For {words[org]}.\n\nSteps."] and waits[org] in state(org)["suggestions"], "and nothing of it was done", json.dumps(kept)[:400])
        record = [e for e in h.ok("GET", f"/api/record?org={org}&limit=2000")["entries"] if e["action"].startswith(("suggestion.", "agent_note.", "agent_skill."))]
        check({e["action"] for e in record} == {"suggestion.make", "agent_note.add", "agent_skill.add"} and all(e["detail"]["org"] == org for e in record),
              f"the record's part for {org} has its own suggestions, note and skill, and not the other's", str([(e["action"], e["detail"]) for e in record])[:600])

    # The project goes over while the suggestion waits: it stays with its agent, without the title of a task elsewhere.
    h.ok("POST", f"/api/projects/{pa}/settings", {"key": "org", "value": "press"})
    s, there = (next(s for s in state(org)["suggestions"] if s["id"] == waits["default"]["id"]) for org in ("default", "press"))
    named = json.dumps(state("default"))
    check(s["text"] == "A kestrel lesson." and "from_title" not in s and "The kestrel task" not in named and there == {"id": s["id"], "org": "default", "elsewhere": True},
          "a suggestion stays where its agent is when its task's project moves, and does not name that task there", f"{s} {there} {named[max(0, named.find('The kestrel task') - 300):][:400]}")
    theirs = h.ok("GET", f"/api/record?task={s['from_task']}&org=press&limit=2000")["entries"]
    check(theirs and not [e for e in theirs if e["action"].startswith("suggestion.")],
          "and that task's record, read where it is now, does not say what was suggested for an agent elsewhere", str([e["action"] for e in theirs]))
    reader = h.new_task(pa, "wr read_session " + json.dumps({"item": s["from_task"], "part": "record", "limit": 200}), title="Looks back", start=True)
    read = json.dumps(h.wait(reader, lambda v: idle(v) and v["turns"])["events"])
    check(f"[Start of item {s['from_task']}'s record " in read and "task.create" in read and "suggestion.make" not in read,
          "nor does an agent there read it in that record", read[-1500:])
    # Approving the suggestion here writes that task's number alone.
    status, _ = h.call("POST", f"/api/suggestions/{s['id']}/approve", {"text": s["text"]}, headers={"workroom-org": "default"})
    view = h.ok("GET", "/api/orgs/default/agents/ann/notes")
    note = next((n for n in view["notes"] if n["says"] == s["text"]), {})
    written = [e for e in h.ok("GET", "/api/record?org=default&limit=2000")["entries"] if e["action"] == "suggestion.approve"]
    file = pathlib.Path(note["file"]).read_text() if note else ""
    check(status == 200 and note.get("task") == f"#{s['from_task']}" and note.get("task_id") is None and written
          and "The kestrel task" not in json.dumps([view, written]) + file,
          "approving it then does not bring that task's title over: not in the note, its file, or the record", f"{status} {note} {written} {file}")
    # Back here, a note of that task names it; once the task has gone over again it has the number alone, also in new words.
    h.ok("POST", f"/api/projects/{pa}/settings", {"key": "org", "unset": True})
    notes, lesson = "/api/orgs/default/agents/ann/notes", {"action": "add", "text": "An owl lesson.", "why": "owl why", "happened": "owl went wrong"}
    t = h.new_task(pa, "wr suggest_note " + json.dumps(lesson), title="The owl task", agent="ann", start=True)
    h.wait(t, lambda v: idle(v) and v["turns"])
    owl = next(s for s in state("default")["suggestions"] if s.get("from_task") == t)
    h.ok("POST", f"/api/suggestions/{owl['id']}/approve", {"text": owl["text"]})
    of_owl = lambda: next(n for n in h.ok("GET", notes)["notes"] if n["id"] == "an-owl-lesson")
    before = of_owl()
    h.ok("POST", f"/api/projects/{pa}/settings", {"key": "org", "value": "press"})
    after_move = of_owl()
    h.ok("POST", f"{notes}/an-owl-lesson", {"text": "An owl lesson, again.", "was": owl["text"]})
    changed = [e for e in h.ok("GET", "/api/record?org=default&limit=2000")["entries"] if e["action"] == "agent_note.change"]
    check((before["task"], before["task_id"]) == (f"#{t} The owl task", t) and (after_move["task"], after_move["task_id"]) == (f"#{t}", None)
          and "The owl task" not in pathlib.Path(before["file"]).read_text() and changed and "The owl task" not in changed[-1]["detail"]["text"],
          "a note approved before its task went over names that task by its number alone from then on", f"{before} {after_move} {changed}")
    h.ok("POST", f"/api/projects/{pa}/settings", {"key": "org", "unset": True})

    # What the page is told when one is decided.
    after = state("default")["last_event"]
    method, path, body = asks["press"][0]
    status, _ = h.call(method, path, body, headers={"workroom-org": "press"})
    told = {}
    for org in ("default", "press"):
        with urllib.request.urlopen(h.url + f"/api/events?after={after}&org={org}", timeout=20) as r:
            told[org] = next(json.loads(line[6:]) for line in map(lambda raw: raw.decode().strip(), r) if line.startswith("data: ") and json.loads(line[6:]).get("id", 0) > after)
    check(status == 200 and told["press"]["data"].get("org") == "press" and told["default"].get("elsewhere") is True and "data" not in told["default"],
          "a decision is live in its organization, and to the other only a number", str(told))
    mine = lambda e: e["action"] == "suggestion.approve" and e["detail"]["suggestion"] == waits["press"]["id"]
    record = [e for e in h.ok("GET", "/api/record?org=default&limit=2000")["entries"] if mine(e)]
    there = [e for e in h.ok("GET", "/api/record?org=press&limit=2000")["entries"] if mine(e)]
    check(record == [] and len(there) == 1, "and in the record of its organization alone", str([record, there])[:400])


def learned_stays(h, project):
    """A task whose project went to another organization reads no notes or skills of the one it was made in, and suggests
    nothing there: its agent is not told of the tools, and a call is refused. Back again, it has them."""
    a = Agents(h, project)
    h.ok("POST", "/api/orgs/default/agents", {"name": "Olga", "kind": "claude", "suggests": "org"})
    skill = lambda agent: f"/api/orgs/default/agents/{agent}/skills"
    says = lambda word: f"The {word} how-to.\n\nThe {word} steps."
    h.ok("POST", skill("olga"), {"name": "heron-list", "text": says("heron")})
    h.ok("POST", skill("ann"), {"name": "stork-list", "text": says("stork")})
    tools = ("agent_notes", "suggest_note", "suggest_skill", "read_skill")
    why = {"action": "add", "why": "why", "happened": "happened"}

    def calls(n):
        return ["argv", "wr list", 'wr read_skill {"name": "heron-list"}', 'wr read_skill {"name": "stork-list", "agent": "ann"}', "wr agent_notes {}",
                "wr suggest_note " + json.dumps({**why, "text": f"Lesson {n}."}),
                "wr suggest_skill " + json.dumps({**why, "name": f"new-{n}", "description": "For it.", "text": f"Steps {n}."})]

    def listed(said):
        return {x.strip() for x in said.split("tools: ")[1].splitlines()[0].split(",")} & set(tools)

    works = lambda said: listed(said) == set(tools) and "[heron-list]" in said and "The heron steps." in said and "The stork steps." in said and said.count("Suggested as #") == 2
    t, said = a.run("olga", *calls(1))
    check(works(said), "an agent reads its skills and another's, and suggests, where its task was made", said[-2500:])
    h.ok("POST", f"/api/projects/{project}/settings", {"key": "org", "value": "press"})
    h.ok("POST", f"{skill('olga')}/heron-list", {"text": says("newer heron"), "was": says("heron")})
    waits = lambda: [s["id"] for s in h.ok("GET", "/api/state")["suggestions"]]
    before, said = waits(), a.more(t, *calls(2))
    refused = [line for line in said.splitlines() if "another organization now" in line]
    check(len(refused) == 5 and not listed(said) and waits() == before, "its project in another organization, each of the four tools is refused and none is listed", said[-2500:])
    check(not re.search("heron|stork|suggest_|read_skill|agent_notes", said) and not any(re.search("default|press", line, re.I) for line in refused),
          "no answer has a skill's name or text, it is told of no tool that is not there, and no organization is named", said[-2500:])
    h.ok("POST", f"/api/projects/{project}/settings", {"key": "org", "unset": True})
    said = a.more(t, *calls(3)).replace("The newer heron steps.", "The heron steps.")
    check(works(said), "moved back, it has them again", said[-2500:])


def messages_stay(h, base):
    """A message to another project never goes to another organization, also when a project moved while its card waits, or
    moved after the person's yes and before the message was given."""
    goes, stays = (h.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-crosses-{name}")), "name": f"{name} side"})["id"] for name in ("Goes", "Stays"))
    asker, other = (h.new_task(p, "say ready", start=True, title=title) for p, title in ((stays, "Asks across"), (goes, "Is asked")))
    for t in (asker, other):
        h.wait(t, idle)
    move = lambda org: h.ok("POST", f"/api/projects/{goes}/settings", {"key": "org", "value": org} if org else {"key": "org", "unset": True})
    came = lambda: [(m["text"], m["state"]) for m in h.ok("GET", f"/api/tasks/{other}/messages")["messages"] if m["dir"] == "in"]
    card = lambda: next(c for c in h.ok("GET", "/api/state")["crossings"] if c["from_task"] == asker)
    allow = lambda headers=None: h.call("POST", f"/api/crossings/{card()['id']}/allow", {"project_id": goes, "task": other}, headers)
    def turn(t, words):
        before = len(h.task(t)["turns"])
        h.prompt(t, words)
        return says(h.wait(t, lambda v: idle(v) and len(v["turns"]) > before))[-1]

    asks = lambda text: turn(asker, "wr send_message " + json.dumps({"project": "Goes side", "text": text}))
    asks("Stay here")
    check(card()["to_task"] == other, "while both projects are in one organization the other one is the guess", json.dumps(card()))
    move("press")
    status, said = allow()
    check(status == 409 and "another organization" in said["error"] and came() == [] and goes not in [g["project"] for g in card()["to"]] and card()["to_task"] == 0,
          "a project that moved while the card waited is no destination any more", json.dumps([status, said, card()]))
    check(allow({"workroom-org": "default"})[0] in (400, 404) and came() == [], "also not for a page that has the first organization open")
    # Made in this organization, it still knows this one's things: a task made in the other is no destination here either.
    made = h.new_task(goes, "say ready", start=True, title="Made there")
    h.wait(made, idle)
    move(None)
    offered = [t["id"] for g in card()["to"] if g["project"] == goes for t in g["tasks"]]
    status, said = h.call("POST", f"/api/crossings/{card()['id']}/allow", {"project_id": goes, "task": made})
    check(other in offered and made not in offered and status == 409 and "was made in one" in said["error"], "nor is a task that was made in another organization, wherever it is now", json.dumps([offered, said]))
    # Allowed, and moved before the other agent's next turn: it waits, and is given once both are together again.
    check(allow()[0] == 200 and came() == [("Stay here", "waiting")], "allowed, it waits for the other agent's next turn")
    move("press")
    told = turn(other, "told")
    read = turn(other, "wr read_messages {}")
    check("Stay here" not in told + read and came() == [("Stay here", "waiting")], "a project that moved after the yes is not given it there", told[-300:] + read)
    move(None)
    check("Stay here" in turn(other, "told"), "and is given it once it is back")
    # Always allowed, until one of the two moves; it stays over when that one returns.
    asks("Always")
    always = lambda project: h.ok("GET", f"/api/projects/{project}/directions")
    check(h.call("POST", f"/api/crossings/{card()['id']}/always", {"project_id": goes, "task": other})[0] == 200 and len(always(stays)["out"]) == len(always(goes)["in"]) == 1, "always allowed while both are in one organization")
    move("press")
    check(always(stays)["out"] == always(goes)["in"] == [], "the project moved: nothing is always allowed between the two")
    h.ok("POST", f"/api/tasks/{made}/discard")
    move(None)
    said = asks("Is it still so?")
    check('"asked"' in said and card()["text"] == "Is it still so?" and always(stays)["out"] == [], "nor once it is back: the person is asked again", said)


def accept(h):
    """Read "Before you start" again, which names every tool."""
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})


def lists_apart(h, pa, pb):
    """A list and the live stream hold the things of the organization they are asked for, and of another one only that
    there is something: no word of it. Asked for all, or for none, they hold everything."""
    letter = {"default": "Heron", "press": "Walrus"}
    h.ok("POST", f"/api/projects/{pa}/settings", {"key": "org", "unset": True})
    for budget in ("p", "ours", "each"):
        h.ok("POST", f"/api/budgets/{budget}/remove")
    # A tool and an agent of each, and a task that stands in every list of its organization by its word.
    tasks = {}
    for org, project in (("default", pa), ("press", pb)):
        word = letter[org]
        for kind, body in (("agents", {"name": f"{word} writer", "kind": "claude"}), ("goals", {"name": f"{word} goal"})):
            h.ok("POST", f"/api/orgs/{org}/{kind}", body)
        h.ok("POST", "/api/mcp", {"id": f"{word.lower()}-tool", "command": "/bin/cat"})
        h.ok("POST", f"/api/mcp/{word.lower()}-tool/users", {"agents": [{"org": org, "id": f"{word.lower()}-writer"}]})
        accept(h)
        h.ok("POST", "/api/rooms", {"org": org, "name": f"{word} table", "agents": ["ann", "ben"]})
        tasks[org] = h.new_task(project, "say x", title=f"{word} letter")
    asked = lambda path, org: h.ok("GET", path + (f"?org={org}" if org else ""))
    for path in ("/api/state", "/api/tasks", "/api/rooms", "/api/goals", "/api/mcp", "/api/hooks", "/api/requests", "/api/orgs"):
        for org, other in (("default", "press"), ("press", "default")):
            said = json.dumps(asked(path, org)).lower()
            own = letter[org].lower() in said or path in ("/api/hooks", "/api/requests")
            check(own and letter[other].lower() not in said and f"{other}-hook" not in said, f"{path} for {org} holds its own and no word of {other}'s",
                  said[max(0, said.find(letter[other].lower()) - 200):][:400])
        every, plain = asked(path, "*"), asked(path, None)
        check(every == plain or path == "/api/state", f"{path} asked for all is what one that names none gets")
        if path not in ("/api/hooks", "/api/requests"):
            check(all(w.lower() in json.dumps(v).lower() for w in letter.values() for v in (every, plain)), f"and both organizations' things are in {path}")
    here, there = asked("/api/state", "default"), asked("/api/state", "press")
    row = next(t for t in here["tasks"] if t["id"] == tasks["press"])
    check(row["elsewhere"] is True and "title" not in row and row["project_id"] == pb and next(t for t in there["tasks"] if t["id"] == tasks["press"])["title"] == "Walrus letter",
          "a task of the other stays as a row that says only where it is", str(row))
    count = lambda v: [len(v[k]) for k in ("tasks", "projects", "shares", "proposals", "held_messages", "crossings", "waiting")]
    away = [c for c in here["crossings"] if c.get("elsewhere")]
    check(len(away) == 1 and not {"text", "from_title", "from_project_name", "to", "project_named"} & set(away[0]), "a message of the other's that waits to cross shows none of its words or places", str(away))
    check(count(here) == count(there) == count(asked("/api/state", None)), "and none is dropped from the count", f"{count(here)} {count(there)}")
    mine = asked("/api/goals", "default")
    check(mine["elsewhere"] == 1 and len(mine["goals"]) == 1, "a list says how many the others have", str(mine)[:300])

    # Who may use a tool: a change made from one organization leaves the other's agents as they are.
    h.ok("POST", "/api/mcp", {"id": "shared", "command": "/bin/cat"})
    h.ok("POST", "/api/mcp/shared/users", {"agents": [{"org": "press", "id": "ann"}, {"org": "default", "id": "ann"}]})
    has = lambda: sorted((a["org"], a["id"]) for a in next(t for t in asked("/api/mcp", None)["tools"] if t["id"] == "shared")["agents"])
    h.ok("POST", "/api/mcp/shared/users?org=default", {"agents": [{"org": "default", "id": "ben"}]})
    check(has() == [("default", "ben"), ("press", "ann")], "a change to who has a tool, made from one organization, keeps the other's agents", str(has()))
    status, said = h.call("POST", "/api/mcp/shared/remove", {}, headers={"workroom-org": "default"})
    check(status == 409 and "press" not in json.dumps(said).lower() and "an agent of another organization" in json.dumps(said), "the refusal to remove it counts them and names none", str(said))

    # The live stream.
    accept(h)
    heard, end = {"default": [], "press": [], None: []}, []

    def listen(org):
        with urllib.request.urlopen(h.url + f"/api/events?after={here['last_event']}" + (f"&org={org}" if org else ""), timeout=60) as r:
            for raw in r:
                line = raw.decode().strip()
                if line.startswith("data: "):
                    heard[org].append(json.loads(line[6:]))
                # Only an event after `end` says that all before it was read: a slow reader is not stopped early.
                if end and heard[org] and (heard[org][-1].get("id") or 0) > end[0]:
                    return

    readers = [threading.Thread(target=listen, args=(org,), daemon=True) for org in heard]
    for r in readers: r.start()
    for org, project in (("default", pa), ("press", pb)):
        t = h.new_task(project, f"say {letter[org]} said", start=True, title=f"{letter[org]} speaks")
        h.wait(t, lambda v: idle(v) and v["turns"])
    # Events after all of theirs, so each reader has read everything before it stops.
    end.append(h.ok("GET", "/api/state")["last_event"])
    h.wait(h.new_task(pa, "say x", start=True, title="The end"), lambda v: idle(v) and v["turns"])
    for r in readers: r.join(20)
    numbers = {org: [e["id"] for e in events if 0 < (e.get("id") or 0) <= end[0]] for org, events in heard.items()}
    check(numbers["default"] == numbers["press"] == numbers[None] and len(numbers[None]) > 6, "every organization's page gets every number, so it can tell that it missed none",
          str({k: len(v) for k, v in numbers.items()}))
    for org, other in (("default", "press"), ("press", "default")):
        said = json.dumps(heard[org])
        away = [e for e in heard[org] if e.get("elsewhere")]
        check(letter[org] in said and letter[other] not in said and away and all(set(e) <= {"id", "ts", "task_id", "kind", "elsewhere"} for e in away),
              f"the live stream for {org} has its own words, and of {other} which task moved", said[max(0, said.find(letter[other]) - 200):][:400])
    check(all(w in json.dumps(heard[None]) for w in letter.values()), "one that names no organization has all")


def left_behind(h, base):
    """A project that goes to another organization leaves behind what was allowed for good in the one it was in: the
    "always allow" answers of it and its tasks, and the folders shared across the line. Whoever moves it."""
    folders = {name: new_repo(base / f"repo-moves-{name}") for name in ("goes", "stays", "beside")}
    ids = {name: h.ok("POST", "/api/projects", {"path": str(f)})["id"] for name, f in folders.items()}
    free = base / "moves-of-no-project"
    free.mkdir()
    goes, stays = ids["goes"], ids["stays"]
    t = h.new_task(goes, "say ready", start=True, title="Goes along")
    h.wait(t, idle)
    asks = lambda name: (h.ok("POST", f"/api/tasks/{t}/prompt", {"text": f"bash touch {name}"}),
                         h.wait(t, lambda v: v["permissions"] or (idle(v) and v["turns"][-1]["prompt"].endswith(name))))[1]["permissions"]

    def allow():
        """An answer for the project, one for the task, and folders shared in every direction."""
        for scope, name in (("project", "one"), ("task", "two")):
            asked = asks(name)
            if asked:
                h.ok("POST", f"/api/permissions/{asked[0]['id']}/answer", {"decision": "allow_always", "scope": scope, "prefix": f"touch {name}"})
                h.wait(t, idle)
        share = lambda to, folder: h.ok("POST", "/api/shares", {**to, "folder": str(folder)})["share"]
        return {"across": [share({"project_id": goes}, folders["stays"]), share({"task_id": t, "for": "task"}, folders["beside"]),
                           share({"project_id": stays}, folders["goes"])],
                "kept": [share({"project_id": goes}, free), share({"project_id": stays}, folders["beside"])]}

    def shared():
        return {s["id"] for p in (goes, stays) for s in h.ok("GET", f"/api/projects/{p}/shares")["shares"]} \
            | {s["id"] for s in h.ok("GET", f"/api/tasks/{t}/shares")["shares"]}

    def command(*args):
        subprocess.run([h.program, "config", "project", str(folders["goes"]), *args], env=h.env, check=True, capture_output=True)

    def tasks_of(org):
        """What an organization's track record says of the task."""
        listed = h.ok("GET", f"/api/track-record?org={org}")
        asked = [f"login={row['login']}" for row in listed["logins"]] + (["unknown=1"] if listed["unknown"] else [])
        return [task for who in asked for task in h.ok("GET", f"/api/track-record?org={org}&{who}")["tasks"] if task["id"] == t]

    moves = (("on the page", "press", lambda: h.ok("POST", f"/api/projects/{goes}/settings", {"key": "org", "value": "press"})),
             ("with the command line", "desk", lambda: command("set", "org", "desk")))
    h.ok("POST", "/api/orgs", {"id": "desk", "name": "Desk"})
    # Projects whose tasks may change another: one way each, and none across the line.
    also = lambda one, *others: h.call("POST", f"/api/projects/{one}/together", {"projects": list(others)})
    linked = lambda: [{x["id"] for x in h.ok("GET", f"/api/projects/{p}/together")["projects"]} for p in (goes, stays)]
    asked = [also(goes, stays)[0], also(stays, goes, ids["beside"])[0]]
    tied = linked()
    for how, org, move in moves:
        made = allow()
        before = shared()
        again = asks("one"), asks("two")
        move()
        # Several look at once: the first of them reads the changed settings file and takes back what the move leaves
        # behind, and none may see the project in its new organization with what it was allowed in the old one.
        with concurrent.futures.ThreadPoolExecutor(8) as pool:
            seen = list(pool.map(lambda _: shared(), range(24)))
        after = shared()
        entry = h.entries("project.left_behind")[-1:]
        check(again == ([], []) and set(made["across"] + made["kept"]) <= before and all(s == before - set(made["across"]) for s in [*seen, after]),
              f"a project moved {how}: folders shared between two organizations are not any more, the others stay", f"{again} {made} {before} {seen} {after}")
        check(entry and entry[0]["subject"] == f"project/{goes}" and entry[0]["detail"]["grants_dropped"] == 2 and entry[0]["detail"]["org"] == org
              and sorted(entry[0]["detail"]["shares"]) == sorted(made["across"]), "and the record says once what was taken back", str(entry))
        if org == "press":
            across = [also(goes, stays), also(stays, goes)]
            check(asked == [200, 200] and tied == [{stays}, {goes, ids["beside"]}] and linked() == [set(), {ids["beside"]}]
                  and entry[0]["detail"]["together_dropped"] == 2 and [s for s, _ in across] == [404, 404],
                  "its tasks may change no project of the other organization any more, nor theirs it, and that can't be asked for", f"{asked} {tied} {linked()} {across}")
        for name in ("one", "two"):
            asked = asks(name)
            check(len(asked) == 1, f"what was always allowed in it is asked again ({name})", str(asked))
            if asked:
                h.ok("POST", f"/api/permissions/{asked[0]['id']}/answer", {"decision": "deny"})
                h.wait(t, idle)
        for s in made["kept"]:
            h.ok("POST", f"/api/shares/{s}/remove")
    # Back beside the project whose folder it is shown: nothing crosses, and only what was allowed is asked again.
    allow()
    before = shared()
    command("unset", "org")
    check(shared() == before and h.entries("project.left_behind")[-1]["detail"]["shares"] == [] and len(asks("one")) == 1,
          "moved to the organization the shared folders are of, it keeps them and asks again", str(h.entries("project.left_behind")[-1]))
    here = tasks_of("default")
    # A folder its own settings show its agents is the person's setting: it stays, and is named.
    h.ok("POST", f"/api/projects/{goes}/settings", {"key": "agent.extra_ro", "value": f"{folders['stays']}=/stays,{free}=/free"})
    moved = h.ok("POST", f"/api/projects/{goes}/settings", {"key": "org", "value": "press"})
    named = [str(folders["stays"])]
    check(moved["still_shown"] == named and h.entries("project.left_behind")[-1]["detail"]["still_shown"] == named,
          "a folder of another organization that its own settings show it is named, on the page and in the record", str(moved.get("still_shown")))
    # Its work still counts where it was done, by its number alone.
    left = tasks_of("default")
    check(here and all(x["title"] == "Goes along" and x["project"] and "elsewhere" not in x for x in here)
          and left and all((x["title"], x["project"], x["project_id"], x.get("elsewhere")) == ("", "", None, True) for x in left),
          "the track record of the organization it left says no more what it is called", str([here, left]))
    # A login that only another organization may use by now has its id there, and not what it is called.
    h.ok("POST", "/api/accounts", {"id": "lark", "kind": "claude", "login_dir": "~/logins/lark", "label": "Lark clients", "offer": True})
    accept(h)
    h.wait(h.new_task(stays, "say sung", start=True, title="Sings", kind="lark"), lambda v: idle(v) and v["turns"])
    called = lambda: next(row["name"] for row in h.ok("GET", "/api/track-record?org=default")["logins"] if row["login"] == "lark")
    before = called()
    h.ok("POST", "/api/accounts/lark", {"orgs": ["press"]})
    whole = json.dumps([h.ok("GET", f"/api/track-record?org=default{who}") for who in ("", "&login=lark")])
    check(before == "Lark clients" and called() == "lark" and "Lark clients" not in whole, "a login limited to another organization is named by its id alone in the track record", f"{before} {whole[:600]}")
