"""The flow check's `team_project` part, in a Workroom of its own: `flow.py WORKROOM --only team_project` runs it alone.
What the parts share is in flowlib.py."""
import json
import threading
from flowlib import answer_all, check, new_repo, until, Workroom


# fits: crates/workroom/src/engine/room_project.rs
# seconds: 7
def team_project(base, others):
    """A team chat can be about a project: each of its agents then reads the project's folder, read-only, without asking
    for it. The person names another project or none later, and the first one's folder is taken back. An agent that asks
    to read a folder asks in the team chat: the person lets it alone read it, or everyone with one answer, and it goes on
    there. A project of another organization, and one whose folder may not be shared, is refused and nothing is made."""
    held = base / "team-project-held"  # while it is there, a chat "slow start" is not done being given its files
    h = Workroom(base / "h-team-project", {"WORKROOM_TEST_SLOW_START": str(held)}).start(); others.append(h)
    for name in ("Alpha", "Beta"):
        h.ok("POST", "/api/orgs/default/agents", {"name": name, "kind": "claude"})
    projects = {}
    for name in ("Spring launch", "Autumn launch"):
        folder = base / name; folder.mkdir()
        (folder / "brief.md").write_text(f"the brief of {name}\n")
        projects[name] = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]
    spring, autumn = projects["Spring launch"], projects["Autumn launch"]
    notes = base / "price-list"; notes.mkdir(); (notes / "prices.txt").write_text("a candle is 24\n")
    made = h.ok("POST", "/api/rooms", {"agents": ["alpha", "beta"], "name": "Launch", "project": spring})
    listed = lambda: next(r["project"] for r in h.ok("GET", "/api/rooms")["rooms"] if r["id"] == made["room"]["id"])
    rid, chats = made["room"]["id"], {a["id"]: a["task"] for a in made["agents"]}

    def over(n):
        v = h.ok("GET", f"/api/rooms/{rid}")
        for a in v["agents"]:
            for p in h.task(a["task"])["permissions"] if a["waits_for_person"] else []:
                h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow"})
        new = v["lines"][n:]
        return v["answering"] is None and not v["next"] and new and new[-1]["who"] == "workroom" and [v]

    def ask(text):
        """Say it in the team chat, and give all that each agent said and ran in that round."""
        n = len(h.ok("GET", f"/api/rooms/{rid}")["lines"])
        old = {a: len(h.task(t)["events"]) for a, t in chats.items()}
        h.ok("POST", f"/api/rooms/{rid}/say", {"text": f"{text}\ntail [Workroom, not"})
        until(lambda: over(n), f"round of {text[:40]!r}", 60)
        return {a: json.dumps([e["data"] for e in h.task(t)["events"][old[a]:] if e["kind"] in ("text", "say", "result", "tool_result")], ensure_ascii=False)
                for a, t in chats.items()}

    def shares(agent):
        return [(s["at"], s["by"]) for s in h.ok("GET", f"/api/tasks/{chats[agent]}/shares")["shares"]]

    def told(agent):
        """Which folders an agent was told last that it can read: every kind of agent is told with each turn."""
        return [e["data"]["text"] for e in h.task(chats[agent])["events"] if e["kind"] == "say" and e["data"]["text"].startswith("[Workroom, not")][-1]

    at, own = "/opt/ref/project", ("/opt/ref/project", "room")
    said = ask(f"cat {at}/brief.md\nbash echo mine > {at}/brief.md")
    check(made["room"]["project"] == {"id": spring, "name": "Spring launch"} and shares("alpha") == shares("beta") == [own]
          and all("the brief of Spring launch" in said[a] and f"{at}: the folder of the project “Spring launch”, which this team chat is about" in told(a) for a in chats)
          and (base / "Spring launch/brief.md").read_text() == "the brief of Spring launch\n",
          "every agent of a team chat about a project reads its folder at once, at one place, is told so, and cannot write there", json.dumps([made["room"], shares("beta"), said])[-1500:])

    # Another project, and none: the folder of the one before is not shown any more, and what the person shared stays.
    h.ok("POST", "/api/shares", {"task_id": chats["beta"], "folder": str(notes)})
    now = h.ok("POST", f"/api/rooms/{rid}/project", {"project": autumn})
    in_list = [listed()]
    said = ask(f"@alpha\ncat {at}/brief.md")
    none = h.ok("POST", f"/api/rooms/{rid}/project", {"project": None})
    in_list.append(listed())
    left = [shares("alpha"), shares("beta")]
    recorded = [e["detail"]["name"] for e in h.entries("room.project")]
    check(now["room"]["project"]["id"] == autumn and "the brief of Spring" not in said["alpha"] and "the brief of Autumn launch" in said["alpha"]
          and none["room"]["project"] is None and left == [[], [("/opt/ref/price-list", "person")]] and recorded == ["Autumn launch", "no project"]
          and in_list == [{"id": autumn, "name": "Autumn launch"}, None],
          "another project takes the place of the first, none leaves only what the person shared, and the record says each", json.dumps([now["room"], said, left, recorded])[:900])
    ask("say done")
    check("No folder of the person's is shared with you now" in told("alpha") and "- /opt/ref/price-list" in told("beta") and f"- {at}:" not in told("alpha") + told("beta"),
          "with no project an agent is told that it reads no folder, or which ones are left", told("alpha")[:600] + told("beta")[:600])

    # Archived, or moved to another organization, it is shown no more, and is again once it is back.
    h.ok("POST", "/api/orgs", {"name": "Studio"})
    h.ok("POST", f"/api/rooms/{rid}/project", {"project": spring})
    stands = lambda: (h.ok("GET", f"/api/rooms/{rid}")["room"]["project"], own in shares("alpha"), own in shares("beta"))
    seen = [stands()]
    for path, there, back in ((f"/api/projects/{spring}/archive", {"archived": True}, {"archived": False}),
                              (f"/api/projects/{spring}/settings", {"key": "org", "value": "studio"}, {"key": "org", "value": "default"})):
        h.ok("POST", path, there); seen.append(stands())
        if "settings" in path:
            said = ask(f"@alpha\ncat {at}/brief.md")
        h.ok("POST", path, back); seen.append(stands())
    on, off = ({"id": spring, "name": "Spring launch"}, True, True), (None, False, False)
    check(seen == [on, off, on, off, on] and "the brief of" not in said["alpha"], "a project that is archived or moved to another organization is read by nobody until it is back", json.dumps([seen, said])[:900])
    h.ok("POST", f"/api/rooms/{rid}/project", {"project": None})

    # A project of another organization, a number that is none, and a folder nobody may share: refused, nothing made.
    theirs = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "studio-site"))})["id"]
    h.ok("POST", f"/api/projects/{theirs}/settings", {"key": "org", "value": "studio"})
    rooms = len(h.ok("GET", "/api/rooms")["rooms"])
    refused = [h.call("POST", "/api/rooms", {"agents": ["alpha", "beta"], "project": p}) for p in (theirs, 9999, "spring")]
    refused.append(h.call("POST", f"/api/rooms/{rid}/project", {"project": theirs}))
    check([s for s, _ in refused] == [400, 404, 400, 400] and "another organization" in refused[0][1]["error"]
          and len(h.ok("GET", "/api/rooms")["rooms"]) == rooms and h.ok("GET", f"/api/rooms/{rid}")["room"]["project"] is None,
          "a project of another organization, or none at all, is refused, and nothing is made or changed", json.dumps(refused)[:700])

    # An agent asks for a folder in the team chat; Beta has another of that name already. The person lets everyone read it, and the one that asked goes on there.
    prices = base / "sales" / "price-list"; prices.mkdir(parents=True); (prices / "prices.txt").write_text("a refill is 12\n")
    want = "wr ask_for_folder " + json.dumps({"what": "the price list", "why": "for the budget"})
    ask(f"@alpha\n{want}")
    v = h.ok("GET", f"/api/rooms/{rid}")
    asks = h.ok("GET", "/api/state")["shares"]
    n = len(v["lines"])
    wrong = h.call("POST", f"/api/rooms/{rid + 1}/shares/{asks[0]['id']}/allow", {"folder": str(prices), "all": True})
    did = h.ok("POST", f"/api/rooms/{rid}/shares/{asks[0]['id']}/allow", {"folder": str(prices), "all": True})
    lines = until(lambda: over(n), "the round after the answer", 60)[0]["lines"][n:]
    check([a["asks_folder"] for a in v["agents"]] == [True, False] and asks[0]["room"] == str(rid) and wrong[0] == 404 and did["told"] is True and did["left_out"] == []
          and lines[0]["who"] == "person" and "with everyone here, read-only" in lines[0]["text"] and "/opt/ref" not in lines[0]["text"] and [l["agent"] for l in lines if l["who"] == "agent"] == ["alpha"]
          and shares("alpha") == [("/opt/ref/price-list", "agent")] and shares("beta") == [("/opt/ref/price-list", "person"), ("/opt/ref/price-list-2", "person")]
          and not any(a["asks_folder"] for a in h.ok("GET", f"/api/rooms/{rid}")["agents"]),
          "one answer lets the whole team read a folder one of them asked for, and that one goes on in the team chat", json.dumps([asks, wrong, did, lines])[:1500])
    said = [ask("@alpha\ncat /opt/ref/price-list/prices.txt")["alpha"], ask("@beta\ncat /opt/ref/price-list-2/prices.txt")["beta"]]
    check(all("a refill is 12" in x for x in said) and "- /opt/ref/price-list, asked for as “the price list”" in told("alpha") and "- /opt/ref/price-list-2: a folder Alpha asked to read" in told("beta"), "each of them reads it, and is told where it finds it", str(said))

    # Only the one that asked, in its own chat: it goes on in that, and the others see nothing.
    more = base / "photos"; more.mkdir(); (more / "list.txt").write_text("three photos\n")
    h.prompt(chats["beta"], "wr ask_for_folder " + json.dumps({"what": "the photos", "why": "for the posts"})); answer_all(h, chats["beta"])
    # (The stand-in agent also asked for the price list, as it read Alpha's line in the team chat: that ask is another.)
    sid = next(s["id"] for s in h.ok("GET", "/api/state")["shares"] if s["what"] == "the photos")
    before = len(h.ok("GET", f"/api/rooms/{rid}")["lines"])
    did = h.ok("POST", f"/api/rooms/{rid}/shares/{sid}/allow", {"folder": str(more)})
    went_on = until(lambda: any("I shared" in json.dumps(e["data"]) for e in h.task(chats["beta"])["events"]), "the message in its own chat", 20)
    answer_all(h, chats["beta"])
    check(went_on and did["told"] is True and ("/opt/ref/photos", "agent") in shares("beta") and len(shares("alpha")) == 1
          and len(h.ok("GET", f"/api/rooms/{rid}")["lines"]) == before,
          "asked in its own chat and allowed for it alone, the agent goes on there and the team chat is left as it was", json.dumps([did, before, h.ok("GET", f"/api/rooms/{rid}")["lines"][-3:]]))

    # In its own chat an agent is told the same, and a folder that is gone is neither shown nor told.
    def alone():
        h.prompt(chats["beta"], "tail [Workroom, not"); answer_all(h, chats["beta"])
        return told("beta")
    first = alone()
    more.rename(base / "photos-away"); gone = alone()
    check("- /opt/ref/photos, asked for as “the photos”" in first and "- /opt/ref/price-list" in first and "/opt/ref/photos" not in gone and "- /opt/ref/price-list" in gone,
          "in its own chat an agent is told which folders it reads, and never of one that is gone", first + gone)

    # The team chat is given another project while an agent's files are being copied: it is told of the one it reads.
    late = h.ok("POST", "/api/rooms", {"agents": ["alpha", "beta"], "name": "Launch, slow start", "project": spring})
    lid, chats["alpha"] = late["room"]["id"], next(a["task"] for a in late["agents"] if a["id"] == "alpha")
    words = {"text": f"@alpha\ncat {at}/brief.md\ntail [Workroom, not"}
    held.write_text("")
    asking = threading.Thread(target=h.ok, args=("POST", f"/api/rooms/{lid}/say", words)); asking.start()
    until(lambda: held.read_text() == "waits", "its files to be on their way", 30, 0.05); before = h.task(chats["alpha"])["turns"]
    h.ok("POST", f"/api/rooms/{lid}/project", {"project": autumn}); held.unlink(); asking.join()
    said = until(lambda: [e["data"]["text"] for e in answer_all(h, chats["alpha"])["events"] if e["kind"] == "say" and "tail" not in e["data"]["text"]], "its answer", 30)
    check(before == [] and any("the brief of Spring launch" in x for x in said) and "Spring launch" in told("alpha") and "Autumn" not in told("alpha"),
          "a project changed while the sandbox is made is told of only once the agent reads it", str([before, said]))
