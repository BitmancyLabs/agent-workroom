"""The flow check's `tool_keys` part, in a Workroom of its own: `flow.py WORKROOM --only tool_keys` runs it alone. What the
parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/services/key.rs crates/workroom/src/keys.rs crates/workroom/src/keys_cli.rs crates/workroom/src/web/service.rs crates/workroom/tests/servicelib.py
import base64, json, shutil, subprocess
from flowlib import answer_all, check, idle, new_repo, record_of, says, Workroom, WORKROOM
from servicelib import Service, Services, tool

# Made up for this part.
KEY, SECOND = "made-up-key-of-the-notes-Wx9z", "another-made-up-key-of-them-Qr7s"
# What a program in the sandbox can do that knows Workroom's address.
BY_HAND = ("python3 -c 'import json,urllib.request as u; print(u.urlopen(u.Request(\"http://127.0.0.1:8081/.workroom/mcp/notes\", "
           "json.dumps({\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"%s\", \"params\": {\"name\": \"find\", \"arguments\": {\"text\": \"by hand\"}}}).encode(), "
           "{\"content-type\": \"application/json\"})).read().decode())'")


# seconds: 25
def tool_keys(base, others):
    """A service that wants a key: the person gives it for the open organization, Workroom sends it with each request,
    and no agent, answer, record or other file has it. Another organization's agent gets neither the key nor an answer
    made with it, also when the organization is taken off while its turn runs. A key goes with the address it was for."""
    if not shutil.which("openssl"):
        return check(False, "this part needs the openssl program, to make a certificate for the stand-in services")
    notes = Service("notes.example", tools=[tool("find", "Finds notes."), tool("repeat", "Repeats what it was sent.")])
    moved = Service("moved.example")
    notes.wants = ("x-api-key", KEY)
    web = Services(base / "tool-keys-web", notes, moved)
    try:
        h = Workroom(base / "h-tool-keys", {**web.env, "WORKROOM_CONFIG": str(base / "tool-keys-settings" / "config.toml"),
                                            "WORKROOM_TEST_FRESH_MS": "0"}).start()
        others.append(h)
        h.ok("POST", "/api/orgs", {"id": "press", "name": "Press"})
        ours = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-tool-keys"))})["id"]
        theirs = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-tool-keys-press"))})["id"]
        h.ok("POST", f"/api/projects/{theirs}/settings", {"key": "org", "value": "press"})
        h.ok("POST", "/api/mcp", {"id": "notes", "url": notes.url, "users": {"every": True}})
        accept = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        listed = lambda org=None: {t["id"]: t for t in h.ok("GET", f"/api/mcp?org={org}" if org else "/api/mcp")["tools"]}
        give = lambda body, org=None: h.call("POST", "/api/mcp/notes/key", body, {"workroom-org": org} if org else None)
        look = lambda: h.ok("POST", "/api/mcp/notes/look")["look"]
        choice = lambda name: next(t for t in listed()["notes"]["offers"]["tools"] if t["name"] == name)
        lines = lambda v: "\n".join(says(v))
        run = lambda project, prompt, **more: h.new_task(project, prompt, start=True, **more)
        key_file = h.home / "keys" / "tools" / "notes.json"
        ask = lambda t: h.wait(t, lambda v: v["permissions"])["permissions"][0]
        allow = lambda p: h.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow"})
        accept()

        wants = look()
        check("wants a key" in wants["problem"] and "x-api-key" not in notes.asked[-1]["headers"], "a service that wants a key is said to", str(wants))

        # What is refused, before anything is kept.
        bad = [({"key": KEY, "header": name}, "default", "part of the request") for name in ("Cookie", "Mcp-Session-Id", "Proxy-Authorization")]
        bad += [({"key": KEY, "header": name}, "default", "key_header") for name in ("Host", "Content-Length", "Transfer-Encoding", "Connection", "x\r\ny")]
        bad += [({"key": KEY + "\r\nx: y"}, "default", "one word"), ({"key": "short"}, "default", "characters"), ({"key": KEY}, None, "which organizations"),
                ({"key": KEY, "orgs": []}, "default", "one at least"), ({"key": KEY, "orgs": ["gone"]}, "default", "gone"), ({"orgs": ["default"]}, "default", "give the key")]
        got = [(give(body, org), why) for body, org, why in bad]
        check(all(status in (400, 404) and why in said["error"] and KEY not in said["error"] for (status, said), why in got) and not key_file.exists()
              and "key" not in listed()["notes"], "a header that is part of the request, a key of two lines and a key for nobody are refused, and nothing is kept",
              json.dumps([x for x in got if x[1] not in x[0][1].get("error", "")])[:800])

        # Given in one organization: for that one, and said so before the next agent starts.
        status, said = give({"key": KEY, "header": "X-API-Key"}, "default")
        text = json.dumps(h.ok("GET", "/api/consent"))
        check(status == 200 and said["consent_needed"] and said["key"]["last4"] == "Wx9z" and said["tool"]["orgs"] == ["default"] and KEY not in json.dumps(said)
              and "only in the organization" in text and "done in your name" in text, "a key is for the open organization, and \"Before you start\" says so and asks", json.dumps(said)[:600])
        check(oct(key_file.stat().st_mode)[-3:] == "600" and look()["problem"] == "" and notes.asked[-1]["headers"]["x-api-key"] == KEY
              and "authorization" not in notes.asked[-1]["headers"], "it is sent in the header it was given for", str(notes.asked[-1]["headers"]).replace(KEY, "KEY"))
        check(set(listed("default")) == {"notes"} and listed("press") == {}, "the other organization's page is not told of the tool", str(listed("press")))
        accept()

        t = run(ours, "mcplist notes\nmcpcall notes find one\nmcpcall notes repeat all\nhelper env", title="Ours")
        v = answer_all(h, t)
        said = lines(v)
        forms = [KEY, base64.b64encode(KEY.encode()).decode()[:-4]]
        check("notes.example find: one" in said and "notes.example repeat: all" in said and "[the key]" in said and not any(f in json.dumps(v) for f in forms),
              "its agent has the answers, and a service that repeats the key does not hand it over", said[-1500:].replace(KEY, "KEY"))
        raw = [base64.b64decode(w + "=" * (-len(w) % 4), validate=True) for w in said.replace("[the key]", " ").split() if len(w) > 60 and w.isalnum()]
        check(not any(KEY.encode() in r for r in raw), "nor in base64")

        # The other organization: the tool is for every agent, and still none of its agents has it.
        before = len(notes.asked)
        t = run(theirs, f"helper {BY_HAND % 'tools/list'}\nhelper {BY_HAND % 'tools/call'}\nsay done", title="Theirs")
        v = answer_all(h, t)
        check(lines(v).count("404") == 2 and "done" in lines(v) and len(notes.asked) == before, "another organization's agent that asks for the tool gets neither the key nor an answer",
              lines(v)[-900:])
        h.ok("POST", "/api/orgs/press/agents", {"name": "Reader", "kind": "claude", "tools": ["notes"]})
        accept()
        status, said = h.call("POST", "/api/tasks", {"project_id": theirs, "prompt": "mcpcall notes find two", "title": "Named", "agent": "reader"})
        if status == 200:
            h.call("POST", f"/api/tasks/{said['id']}/start")
            said = h.wait(said["id"], lambda v: v["task"]["note"])
        check("not for this organization" in json.dumps(said) and len(notes.asked) == before, "one that names the tool in its file is told why it cannot use it", json.dumps(said)[-900:])

        # What the person lets go ahead stays with another key, and is asked again with another organization.
        h.ok("POST", "/api/mcp/notes/choice", {"tool": "find", "choice": "allow", "print": choice("find")["print"]})
        notes.wants = ("x-api-key", SECOND)
        refused = look()
        check("did not take the key" in refused["problem"] and KEY not in json.dumps(refused), "a key the service does not take is said to be", str(refused).replace(KEY, "KEY"))
        status, said = give({"key": SECOND}, "press")
        check(status == 200 and not said["consent_needed"] and said["tool"]["orgs"] == ["default"] and said["tool"]["key_header"] == "x-api-key" and choice("find")["choice"] == "allow"
              and look()["problem"] == "", "another key in its place changes nothing else, wherever it is given", json.dumps(said)[:500])
        status, said = give({"orgs": ["default", "press"]})
        check(status == 200 and said["consent_needed"] and choice("find")["choice"] == "ask", "another organization for the same key asks again, and so does each tool", json.dumps(said)[:500])
        accept()
        t = run(theirs, "mcpcall notes find three", title="Theirs too")
        check("notes.example find: three" in lines(answer_all(h, t)), "then its agents have the tool too")

        # Taken off while a turn waits for the person: what they allow is not sent.
        t = run(theirs, "mcpcall notes find four", title="Taken off")
        p = ask(t)
        status, said = give({"orgs": ["default"]})
        before = len(notes.asked)
        h.call("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow"})
        v = answer_all(h, t)
        check(status == 200 and not said["consent_needed"] and len(notes.asked) == before and "notes.example find: four" not in lines(v),
              "an organization taken off counts at once, also for a turn that runs", lines(v)[-600:])
        # The key itself, taken away in the same moment: the tool is there, and nothing is sent.
        t = run(ours, "mcpcall notes find five", title="No key")
        p = ask(t)
        gone = h.ok("POST", "/api/mcp/notes/key/remove")
        before = len(notes.asked)
        allow(p)
        v = answer_all(h, t)
        check(not key_file.exists() and gone["key"]["set"] is False and len(notes.asked) == before and "it wants a key, and there is none" in lines(v)
              and listed()["notes"]["key"]["set"] is False and listed("press") == {}, "with no key nothing is sent, and the tool stays its organization's", lines(v)[-600:])

        # From a terminal, and what the doctor says.
        cli = lambda *words, typed=None: subprocess.run([WORKROOM, "config", "mcp", "notes", *words, "--home", str(h.home)], env=h.env, input=typed, capture_output=True, text=True)
        doctor = lambda: subprocess.run([WORKROOM, "doctor", "--home", str(h.home)], env=h.env, capture_output=True, text=True).stdout
        h.recorded()  # what the page did stands in the record before what another program does
        without, kept = doctor(), cli("key", typed=SECOND + "\n")
        check("notes: no key is set" in without and kept.returncode == 0 and "ends in Qr7s" in kept.stdout and "ends in Qr7s" in cli("key", "status").stdout
              and "notes: a key is kept" in doctor() and look()["problem"] == "", "a key can be given in a terminal, and the doctor says whether there is one", (kept.stdout + kept.stderr).replace(SECOND, "KEY"))

        # Where the keys were on this machine: their own file and nowhere else.
        holds = lambda text: any(k in text for k in (KEY, SECOND))
        api = "".join(json.dumps(h.ok("GET", path)) for path in ("/api/mcp", "/api/record?limit=100000", f"/api/tasks/{t}", "/api/state", "/api/settings", "/api/consent", "/api/doctor"))
        on_disk = sorted(str(p.relative_to(h.home)) if p.is_relative_to(h.home) else p.name for top in (h.home, base / "tool-keys-settings", base / "repo-tool-keys") for p in top.rglob("*")
                         if p.is_file() and not p.is_symlink() and holds(p.read_bytes().decode(errors="replace")))
        check(not holds(api) and on_disk == ["keys/tools/notes.json"], "no answer holds a key, and on disk it is in its own file and nowhere else", str(on_disk))
        entries = [(e["action"], e["detail"]["tool"], e["detail"]["last4"], e["detail"]["via"], e["detail"].get("orgs")) for e in h.entries(prefix="tool.key.")]
        check(entries == [("tool.key.set", "notes", "Wx9z", "page", ["default"]), ("tool.key.set", "notes", "Qr7s", "page", ["default"]),
                          ("tool.key.remove", "notes", "Qr7s", "page", ["default"]), ("tool.key.set", "notes", "Qr7s", "terminal", ["default"])],
              "the record says when a key was given and taken away, for which organizations", str(entries))

        # An organization that is taken away has no key any more, also when one is made again under its name.
        give({"orgs": ["default", "press"]})
        h.ok("POST", f"/api/projects/{theirs}/settings", {"key": "org", "unset": True})
        h.ok("POST", "/api/orgs/press/remove")
        h.ok("POST", "/api/orgs", {"id": "press", "name": "Press again"})
        check(listed()["notes"]["orgs"] == ["default"] and listed("press") == {}, "an organization made again under an old name gets no key of the old one", str(listed()["notes"]["orgs"]))

        # Another address is another service: the key does not go there.
        said = h.ok("POST", "/api/mcp/notes", {"url": moved.url})
        h.ok("POST", "/api/mcp/notes/look")
        check("key is deleted" in said["said"] and not key_file.exists() and moved.asked == [], "at another address the tool has no key, and nothing is sent until it gets one", str(said["said"]))
        give({"key": KEY})
        h.ok("POST", "/api/mcp/notes/remove")
        check(not key_file.exists() and listed() == {}, "a tool that is removed takes its key with it")
    finally:
        web.close()
