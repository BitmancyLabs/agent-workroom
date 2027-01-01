"""The flow check's `service_sign_in` part, in a Workroom of its own: `flow.py WORKROOM --only service_sign_in` runs it
alone. What the parts share is in flowlib.py."""
# fits: crates/workroom/src/engine/services/connect.rs crates/workroom/src/signins.rs crates/workroom/src/query.rs crates/workroom/src/web/sign_in.rs crates/workroom/src/web/service.rs crates/workroom/tests/servicelib.py
import concurrent.futures, json, shutil, subprocess, time, urllib.error, urllib.request
from flowlib import answer_all, check, listens, new_repo, says, until, Workroom, WORKROOM
from servicelib import Service, Services, SignIn, tool

# Made up for this part.
KEY = "made-up-key-of-the-notes-Kf3w"


def browse(address, host=None):
    """The person's browser at `address`: the status and the page, or None when nothing answers there."""
    try:
        with urllib.request.urlopen(urllib.request.Request(address, headers={"Host": host} if host else {}), timeout=30) as r:
            return r.status, r.read().decode()
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()
    except OSError:
        return None, ""


# seconds: 30
def service_sign_in(base, others):
    """A service the person signs in to: Workroom finds where, shows the place, and takes only the answer to that very
    sign-in, from this computer's browser or pasted. What comes of it is kept as a key is and renewed by itself, one at
    a time. No agent, answer, record or other file has any of it."""
    if not shutil.which("openssl"):
        return check(False, "this part needs the openssl program, to make a certificate for the stand-in services")
    notes = Service("notes.example", tools=[tool("find", "Finds notes."), tool("send", "Sends one."), tool("repeat", "Repeats what it was sent.")])
    door, other = SignIn("door.example"), SignIn("other.example")
    notes.sign_in, other.secret = door, True
    web = Services(base / "sign-in-web", notes, door, other)
    try:
        h = Workroom(base / "h-sign-in", {**web.env, "WORKROOM_CONFIG": str(base / "sign-in-settings" / "config.toml"), "WORKROOM_TEST_FRESH_MS": "0"}).start()
        others.append(h)
        h.ok("POST", "/api/orgs", {"id": "press", "name": "Press"})
        ours = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-sign-in"))})["id"]
        h.ok("POST", "/api/mcp", {"id": "notes", "url": notes.url, "users": {"every": True}})
        accept = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
        listed = lambda org=None: {t["id"]: t for t in h.ok("GET", f"/api/mcp?org={org}" if org else "/api/mcp")["tools"]}
        told = lambda: listed()["notes"].get("sign_in") or {}
        look = lambda: h.ok("POST", "/api/mcp/notes/look")["look"]
        connect = lambda body={}: h.call("POST", "/api/mcp/notes/connect", body, {"workroom-org": "default"})
        stage = lambda: h.ok("GET", "/api/mcp/notes/connect")
        choice = lambda name: next(t for t in listed()["notes"]["offers"]["tools"] if t["name"] == name)
        lines = lambda v: "\n".join(says(v))
        run = lambda prompt, **more: answer_all(h, h.new_task(ours, prompt, start=True, **more))
        kept = h.home / "keys" / "signins" / "notes.json"
        key_file = h.home / "keys" / "tools" / "notes.json"
        consent_needed = lambda: h.ok("GET", "/api/mcp")["consent_needed"]
        grants = lambda place, kind: [q for path, q in place.asked if path == "/token" and q["grant_type"] == kind]

        def sign_in(place=door, **more):
            status, said = connect()
            assert status == 200, said
            return browse(place.approve(said["address"], **more))

        accept()
        first = look()
        check(first["wants"] == "sign_in" and "sign in" in first["problem"] and "authorization" not in notes.asked[-1]["headers"], "a service that wants a sign-in is said to", str(first))

        # Places and services that say something that does not fit: nothing is begun, and nothing is asked of them.
        metadata = lambda **more: {"resource": notes.url, "authorization_servers": [door.issuer], **more}
        bad = [({}, metadata(resource="https://notes.example/other"), "does not fit"), ({}, metadata(resource="https://other.example/mcp"), "does not fit"),
               ({}, metadata(authorization_servers=[]), "names no place"), ({}, metadata(authorization_servers=["http://door.example"]), "anybody can read"),
               ({}, metadata(authorization_servers=["https://100.64.7.7"]), "not a public address"), ({}, metadata(authorization_servers=["https://localhost"]), "not a public address"),
               ({}, metadata(authorization_servers=["https://door.example:8443"]), "port 8443"),
               ({"issuer": "https://door.example/"}, None, "does not fit"), ({"issuer": "https://other.example"}, None, "does not fit"),
               ({"code_challenge_methods_supported": None}, None, "PKCE"), ({"code_challenge_methods_supported": ["plain"]}, None, "PKCE"),
               ({"token_endpoint": "https://169.254.1.1/token"}, None, "not a public address"), ({"token_endpoint": "http://door.example/token"}, None, "anybody can read"),
               ({"authorization_endpoint": "javascript:alert(1)"}, None, "cannot be read"), ({"authorization_endpoint": None}, None, "authorization_endpoint"),
               ({"registration_endpoint": None}, None, "only lets in programs"), ({"token_endpoint_auth_methods_supported": ["private_key_jwt"]}, None, "only lets in programs")]
        got = []
        for says_, meta, why in bad:
            door.says, notes.metadata = says_, meta
            status, said = connect()
            got.append((why, status, said.get("error", str(said))))
        door.says, notes.metadata = {}, None
        check(all(status == 502 and why in said for why, status, said in got) and door.asked == [] and stage()["stage"] == "none",
              "a service that points elsewhere, at this network or at a place without the protections is not signed in to", str([g for g in got if g[1] != 502 or g[0] not in g[2]]))
        for path, why in (("/register", "a fault of its own"), ("/.well-known/oauth-authorization-server", "a fault of its own")):
            door.status = {path: 503}
            status, said = connect()
            check(status == 502 and why in said["error"], f"a fault at {path} is said to be one", str(said))
        door.status = {}

        # Begun: the person is shown where, and nothing has changed yet.
        status, said = connect()
        program = door.asked[-1][1]
        check(status == 200 and said["site"] == "door.example" and said["address"].startswith("https://door.example/go?") and said["rights"] == ["notes:read", "offline_access"]
              and said["orgs"] == ["default"] and program["redirect_uris"] == [said["back"]] and program["application_type"] == "native" and stage()["stage"] == "waiting"
              and not kept.exists() and "key_header" not in json.dumps(listed()["notes"]) and not consent_needed(), "the first press says where the person signs in and for what, and changes nothing", json.dumps([said, program])[:900])
        back, port = said["back"], said["back"].split(":")[2].split("/")[0]
        answers = [browse(back)[0], browse(f"http://127.0.0.1:{port}/")[0], browse(f"{back}?code=x&state=wrong")[0], browse(f"{back}?error=access_denied")[0]]
        right = door.approve(said["address"])
        answers.append(browse(right, host=f"evil.example:{port}")[0])
        # Workroom's own, and at which address: 0100007F is 127.0.0.1.
        listening = lambda back: listens(h.proc.pid, int(back.split(":")[2].split("/")[0]))
        check(answers == [404, 404, 400, 400, 404] and stage()["stage"] == "waiting" and grants(door, "authorization_code") == [] and listening(back) == ["0100007F"],
              "the way back is on this computer alone, and takes nothing but the answer to this sign-in", str([answers, listening(back)]))
        status, page = browse(right)
        now = listed()["notes"]
        check(status == 200 and "You are signed in" in page and stage()["stage"] == "done" and now["sign_in"]["usable"] and now["sign_in"]["site"] == "door.example" and now["orgs"] == ["default"]
              and "key" not in now and consent_needed() and "signed in to" in json.dumps(h.ok("GET", "/api/consent")), "the person comes back and is signed in, and \"Before you start\" asks again", json.dumps([page, now])[:900])
        until(lambda: not listening(back), "the way back to be closed")
        check(oct(kept.stat().st_mode)[-3:] == "600" and oct(kept.parent.stat().st_mode)[-3:] == "700" and listed("press") == {},
              "then nothing listens any more; what is kept is the person's alone, for the open organization")
        accept()
        sent = grants(door, "authorization_code")
        check(look()["problem"] == "" and sent[0]["resource"] == notes.url and set(sent[0]) == {"grant_type", "code", "redirect_uri", "code_verifier", "resource", "client_id"},
              "the service takes it, and it was asked for this service alone", str(sent))

        v = run("mcplist notes\nmcpcall notes find one\nmcpcall notes repeat all\nhelper env", title="Signed in")
        said = lines(v)
        check("notes.example find: one" in said and "notes.example repeat: all" in said and "[the key]" in said and not any(w in json.dumps(v) for w in door.words()),
              "an agent has the answers, and a service that repeats what it was sent does not hand it over", said[-900:])

        # Renewed by itself: before it ends, one at a time, and once when the service does not take it.
        h.ok("POST", "/api/mcp/notes/choice", {"tool": "find", "choice": "allow", "print": choice("find")["print"]})
        def age(**more):
            kept.write_text(json.dumps({**json.loads(kept.read_text()), **more}))
        age(ends_at=int(time.time()) + 30)
        door.hold = 1
        with concurrent.futures.ThreadPoolExecutor(4) as pool:
            looks = [f.result()["problem"] for f in [pool.submit(look) for _ in range(4)]]
        door.hold = 0
        renewed = grants(door, "refresh_token")
        check(looks == [""] * 4 and len(renewed) == 1 and renewed[0]["resource"] == notes.url, "four requests at once renew it once", f"{looks} {len(renewed)}")
        door.open.clear()
        refused = look()
        check(refused["wants"] == "again" and len(grants(door, "refresh_token")) == 1, "one renewed a moment ago is not renewed again and again", str(refused))
        age(renewed=int(time.time()) - 600)
        before = len(notes.calls())
        v = run("mcpcall notes find two", title="Renewed")
        check("notes.example find: two" in lines(v) and len(grants(door, "refresh_token")) == 2 and len(notes.calls()) == before + 1 and told()["usable"],
              "one the service does not take any more is renewed, and the call is sent once", lines(v)[-600:])

        # What stands in the way of a renewal for a while does not end the sign-in.
        def due():
            age(ends_at=int(time.time()) - 5)
        due(); door.status = {"/token": 503}
        away = look()
        door.status, door.fails = {}, "temporarily_unavailable"
        busy = look()
        door.fails = None
        in_the_way = kept.parent / f".notes.json.{h.proc.pid}.new"
        in_the_way.mkdir(); (in_the_way / "x").write_text("")
        asked = len(door.asked)
        full = look()
        check(len(door.asked) == asked and "could not keep" in full["problem"], "a computer that cannot keep a new one asks for none", str(full))
        shutil.rmtree(in_the_way)
        check(away["problem"] and busy["problem"] and not any(x["wants"] for x in (away, busy, full)) and told()["usable"] and look()["problem"] == "",
              "a place that is out of reach for a while ends nothing", str([away, busy]))
        age(ends_at=int(time.time()) + 30); door.status = {"/token": 503}
        check(look()["problem"] == "", "and one that still counts is used meanwhile")
        door.status = {}

        # Ended by the place.
        due(); door.fails = "invalid_grant"
        over = look()
        door.fails = None
        v = run("mcpcall notes find three", title="Ended")
        check(over["wants"] == "again" and "has ended" in over["problem"] and told()["ended"] and not any(w in kept.read_text() for w in door.words()) and "has ended" in json.dumps(v),
              "one that is over says so, on the page and in the task, and what it was made of is gone", json.dumps([over, told()]))
        doctor = lambda: subprocess.run([WORKROOM, "doctor", "--home", str(h.home)], env=h.env, capture_output=True, text=True).stdout
        cli = lambda *words, typed=None: subprocess.run([WORKROOM, "config", "mcp", "notes", *words, "--home", str(h.home)], env=h.env, input=typed, capture_output=True, text=True)
        check("notes: the sign-in to it has ended" in doctor() and "that has ended" in cli("key", "status").stdout, "and so does the doctor")

        # Refused by the person, answered by another place, or with nothing that opens it.
        said = connect()[1]
        browse(door.approve(said["address"], code=None, error="access_denied"))
        no = stage()
        browse(door.approve(connect()[1]["address"], iss="https://other.example", error="words-of-somebody"))
        lied = stage()
        browse(door.approve(connect()[1]["address"], code="made-up"))
        check("you did not let" in no["why"] and "did not come from" in lied["why"] and "words-of-somebody" not in json.dumps(lied) and stage()["stage"] == "failed" and told()["ended"],
              "a sign-in that is refused, or answered by somebody else, changes nothing", json.dumps([no, lied, stage()]))

        # Again at the same place, with the address pasted from another device: what was allowed stays.
        said = connect()[1]
        first_one, said = said, connect()[1]
        paste = lambda address: h.call("POST", "/api/mcp/notes/connect/back", {"address": address})
        right = door.approve(said["address"])
        wrong = [paste("https://door.example/go"), paste(door.approve(first_one["address"])), paste(said["back"] + "?code=x&state=y")]
        status, done = paste(f"  {right}  ")
        until(lambda: not listening(first_one["back"]), "the earlier way back to be closed")
        check([w[0] for w in wrong] == [400] * 3 and status == 200 and done["stage"] == "done" and look()["problem"] == ""
              and choice("find")["choice"] == "allow" and not consent_needed(), "the address can be pasted, only for the last sign-in; one more at the same place asks nothing again", json.dumps([wrong, done]))
        check(paste(right)[0] == 409, "and it is good once")

        # More rights than it has.
        notes.needs = {"send": "notes:write"}
        v = run("mcpcall notes send four", title="More")
        more = told()
        said = connect()[1]
        check("wants more rights" in lines(v) and more["more"] == ["notes:write"] and set(said["rights"]) == {"notes:read", "notes:write", "offline_access"},
              "a call that needs more rights is said to, and they are asked for when the person signs in again", json.dumps([more, said])[:600])
        before = len(door.asked)
        browse(door.approve(said["address"]))
        for _ in range(50):
            ended = [q for path, q in door.asked[before:] if path == "/revoke"]
            if len(ended) == 2: break
            time.sleep(0.1)
        v = run("mcpcall notes send five", title="With more")
        check("notes.example send: five" in lines(v) and told()["more"] == [] and len(ended) == 2, "then it has them, and the one before is given back", lines(v)[-500:])

        # A key takes its place, and a sign-in a key's; another place asks again.
        status, said = h.call("POST", "/api/mcp/notes/key", {"key": KEY}, {"workroom-org": "default"})
        check(status == 200 and not kept.exists() and listed()["notes"]["key"]["usable"] and not told(), "a key takes the place of the sign-in", json.dumps(said)[:400])
        h.ok("POST", "/api/mcp/notes/choice", {"tool": "find", "choice": "allow", "print": choice("find")["print"]})
        notes.sign_in = other
        page = sign_in(other)[1]
        check("You are signed in" in page and not key_file.exists() and told()["site"] == "other.example" and look()["problem"] == "" and choice("find")["choice"] == "ask"
              and all("client_id" not in q for _, q in other.asked[1:]), "a sign-in takes the place of a key, at another place too, and what was allowed asks again", json.dumps([page, stage(), told()]))

        # Let be, and too late.
        before, said = connect()[1], connect()[1]
        h.ok("POST", "/api/mcp/notes/connect/stop", {"back": before["back"]})
        check(stage()["stage"] == "waiting" and stage()["back"] == said["back"] != before["back"], "who lets an earlier one be does not end the one begun since", json.dumps([stage(), before, said])[:600])
        h.ok("POST", "/api/mcp/notes/connect/stop", {"back": said["back"]})
        until(lambda: not listening(said["back"]), "the way back to be closed")
        check(stage()["stage"] == "none" and told()["usable"], "a sign-in that is let be leaves the one there as it is")

        # Nothing of it anywhere but in its own file.
        words = [*door.words(), *other.words(), KEY]
        holds = lambda text: [w for w in words if w in text]
        api = "".join(json.dumps(h.ok("GET", path)) for path in ("/api/mcp", "/api/mcp/notes/connect", "/api/record?limit=100000", f"/api/tasks/{v['task']['id']}", "/api/state", "/api/settings", "/api/consent", "/api/doctor"))
        on_disk = sorted(str(p.relative_to(h.home)) if p.is_relative_to(h.home) else p.name for top in (h.home, base / "sign-in-settings", base / "repo-sign-in") for p in top.rglob("*")
                         if p.is_file() and not p.is_symlink() and holds(p.read_bytes().decode(errors="replace")))
        check(holds(api) == [] and on_disk == ["keys/signins/notes.json"], "no answer holds anything of it, and on disk it is in its own file and nowhere else", str([holds(api), on_disk]))
        entries = [(e["action"].removeprefix("tool.sign_in."), e["detail"]["at"], e["detail"]["orgs"], e["detail"]["via"]) for e in h.entries(prefix="tool.sign_in.")]
        at_door, at_other = ("set", door.issuer, ["default"], "page"), ("set", other.issuer, ["default"], "page")
        check(entries == [at_door] * 3 + [("remove", *at_door[1:]), at_other], "the record says when the person signed in and out, where and for which organizations", str(entries))

        # Signed out.
        said = h.ok("POST", "/api/mcp/notes/disconnect")
        gone = [q["token_type_hint"] for path, q in other.asked if path == "/revoke"]
        sent = len(notes.asked)
        look()
        check("the service was told" in said["said"] and gone == ["refresh_token", "access_token"] and not kept.exists() and other.open == {} and len(notes.asked) == sent and listed()["notes"]["orgs"] == ["default"],
              "signing out deletes it and tells the service, and nothing is sent any more", json.dumps(said))
        sign_in(other)
        check(cli("key", "status").stdout.count("signed in to at https://other.example") == 1 and "notes: you are signed in" in doctor() and "signed out" in cli("key", "remove").stdout and not kept.exists(),
              "a terminal says that there is one, and takes it away")

        # Stopped in the middle, and too late.
        said = connect()[1]
        h.kill()
        h.env["WORKROOM_TEST_SIGN_IN_MS"] = "700"
        h.start()
        late = paste(other.approve(said["address"]))[0]
        check(listening(said["back"]) == [] and late == 409 and stage()["stage"] == "none" and not kept.exists(), "a sign-in Workroom was stopped in is over", str([listening(said["back"]), late, stage()]))
        said = connect()[1]
        until(lambda: not listening(said["back"]), "the way back to be closed when its time is up")
        check(stage()["stage"] == "late" and paste(other.approve(said["address"]))[0] == 409, "and so is one the person did not come back from in time", str(stage()))
        h.env.pop("WORKROOM_TEST_SIGN_IN_MS")
        h.kill(); h.start()
        sign_in(other)
        there = kept.exists()
        said = h.ok("POST", "/api/mcp/notes/remove")
        check(there and not kept.exists() and "sign-in to it is deleted" in said["said"], "a tool that is removed takes its sign-in with it", str(said))
    finally:
        web.close()
