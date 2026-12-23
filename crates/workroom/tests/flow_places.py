"""The flow check's `places` part, in a Workroom of its own: `flow.py WORKROOM --only places` runs it alone.
What the parts share is in flowlib.py."""
# fits: crates/workroom/src/api/place.rs crates/workroom/src/engine/placing.rs crates/workroom/web-app/src/lib/call.ts
import json
import re
from flowlib import check, idle, new_repo, Workroom


# seconds: 8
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
        share = next(s["id"] for s in st["shares"] if s["task_id"] == t)
        proposal = next(p["id"] for p in st["proposals"] if p["from_task"] == other)
        link = next(x["id"] for x in st["links"] if t in (x["from"], x["to"]))
        # Each is refused or changes nothing in its own organization. With each, the same about a number or a name that
        # was never given: the answer for the other organization's has to be that one, word for word but for the number.
        return [("GET", f"/api/tasks/{t}", None), ("GET", f"/api/tasks/{chat}", None), ("GET", f"/api/projects/{project}/memory", None),
                ("GET", f"/api/rooms/{room}", None), ("GET", f"/api/orgs/{org}/agents", None), ("GET", f"/api/board?project={project}", None),
                ("GET", f"/api/tasks?project={project}", None), ("GET", f"/api/record?task={t}", None),
                ("POST", "/api/tasks", {"project_id": project}), ("POST", f"/api/hooks/{org}-hook", {"project_id": 0}),
                ("POST", f"/api/shares/{share}/none", {}), ("POST", f"/api/proposals/{proposal}/none", {}), ("POST", f"/api/links/{link}/none", {})]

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

    # What a request names beside its path counts too.
    h.ok("POST", f"/api/projects/{pa}/settings", {"key": "org", "unset": True})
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

    names = json.dumps(h.ok("GET", "/api/places"))
    check("Asks" not in names and "press-hook" not in names and str(base) not in names, "what is counted names no thing", names[:300])
