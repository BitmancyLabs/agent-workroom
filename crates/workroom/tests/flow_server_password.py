"""The flow check's `server_password` part, in a Workroom of its own: `flow.py WORKROOM --only server_password` runs it alone.
What the parts share is in flowlib.py."""
import base64, json, subprocess, uuid
from flow_hermes_flow import stand_in_hermes
from flow_pi_flow import stand_in_pi
from flowlib import answer_all, check, idle, ModelServer, new_repo, record_of, says, Workroom, WORKROOM

PLACEHOLDER = "workroom-placeholder-the-key-is-added-outside-the-sandbox"  # leak-gate: allow the placeholder every program is given

# Run by an agent in its sandbox: looks for a word, given backwards, in its environment, every process and the files it
# has there, and asks the model server with a password and a key of its own, as any program might.
LOOK = """
import glob, json, os, urllib.request
word = "%s"[::-1].encode()
files = glob.glob("/proc/[0-9]*/environ") + glob.glob("/proc/[0-9]*/cmdline")
for top in (os.path.expanduser("~"), "/tmp", "/etc/hermes", "/opt/workroom", os.getcwd()):
    files += [os.path.join(at, name) for at, _, names in os.walk(top) for name in names]
read = found = 0
for path in files:
    try: text = open(path, "rb").read()
    except OSError: continue
    read += 1; found += word in text
print("files read:", read > 5, "holding it:", found)
ask = urllib.request.Request("http://127.0.0.1:8080/v1/messages", json.dumps({"model": "stand-in-qwen", "messages": []}).encode(),
                             {"content-type": "application/json", "authorization": "Bearer of-its-own", "x-api-key": "of-its-own"})
print("answered:", urllib.request.urlopen(ask).status)
"""


# seconds: 9
def server_password(base, others):
    """A model server of the person's own that asks for a password: the account says that it does, the password is kept
    where keys are, and Workroom's proxy adds it outside the sandbox, for every program that runs on such a server. It
    is in no other place: not the settings file, the record, a log, an answer of the API, or anything an agent sees."""
    # Made up here, so no file of the tests holds one.
    word, wrong = "pw-" + uuid.uuid4().hex, "no-" + uuid.uuid4().hex
    server, other = ModelServer(), ModelServer()
    server.password = word
    try:
        me = base / "password-home"
        hermes, (pi, path) = stand_in_hermes(me), stand_in_pi(me)
        home, repo, cfg = base / "h-password", new_repo(base / "repo-password"), base / "password-settings" / "config.toml"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg), "HOME": str(me), "PATH": path + ":/usr/local/bin:/usr/bin:/bin"}).start(); others.append(h)
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        url = f"http://127.0.0.1:{server.port}"
        row = lambda id: next(a for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == id)
        accept = lambda: h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})

        # An account that says nothing of a password is told that its server asks for one.
        added = h.ok("POST", "/api/accounts", {"id": "mine", "kind": "claude", "label": "Mine", "base_url": url, "model": "stand-in-qwen"})
        check(added["model_check"] == {"model": "stand-in-qwen", "password": "wanted"} and "The server asks for a password" in added["said"]
              and row("mine")["usage"].get("password") == "wanted" and row("mine")["wants_password"] is False,
              "an account whose server asks for a password is told so when it is added, and on its row", json.dumps(added)[:500])

        # Over plain HTTP a password goes to this computer alone, and a name that only looks like it is another place.
        refused = []
        for place in ("http://192.0.2.7:8000", "http://localhost.example.org:8000", "http://127.0.0.1.example.org:8000"):
            status, said = h.call("POST", "/api/accounts", {"id": "far", "kind": "claude", "base_url": place, "model": "m", "wants_password": True})
            refused.append(status == 400 and "password" in said.get("error", "") or (place, status, said))
        status, said = h.call("POST", "/api/accounts", {"id": "far", "kind": "claude", "wants_password": True})
        refused.append(status == 400 and "base_url" in said.get("error", "") or (status, said))
        status, said = h.call("POST", "/api/accounts/claude/key", {"key": word})
        refused.append(status == 400 and word not in json.dumps(said) or (status, said))
        check(all(r is True for r in refused) and "accounts.far" not in cfg.read_text(),
              "a password for a server on another computer without https, or for no server, is refused", str([r for r in refused if r is not True])[:600])

        # Said on the account, given on its own, and asked of the server at once.
        h.ok("POST", "/api/accounts/mine", {"wants_password": True})
        without = row("mine")
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "mine"}); accept()
        t = h.new_task(project, "model hello", title="With a password", kind="mine")
        status, said = h.call("POST", f"/api/tasks/{t}/start")
        check("wants_password = true" in cfg.read_text() and without["key"] == {"set": False, "usable": False} and without["usage"].get("password") == "missing"
              and status == 409 and "has no password" in said.get("error", ""),
              "an account whose password is not given yet says so, and its task does not start", json.dumps(without["usage"]) + f" {status} {said}"[:400])
        before = len(server.served)
        no = h.ok("POST", "/api/accounts/mine/key", {"key": wrong})
        check(no["usage"].get("password") == "refused" and "did not accept it" in no["said"] and row("mine")["usage"].get("password") == "refused"
              and len(server.served) == before and wrong not in json.dumps(no),
              "a wrong password is said at once, and on the account's row", json.dumps(no).replace(wrong, "THE WORD")[:500])
        yes = h.ok("POST", "/api/accounts/mine/key", {"key": word})
        file = home / "keys" / "mine.json"
        check(yes["usage"]["ok"] is True and yes["usage"]["models"] == ["stand-in-qwen"] and "accepts it" in yes["said"] and yes["key"]["usable"] is True
              and word not in json.dumps(yes) and file.stat().st_mode & 0o777 == 0o600 and row("mine")["usage"]["model_listed"] is True,
              "the right one is accepted by the server, kept for its owner alone, and never told back", json.dumps(yes).replace(word, "THE WORD")[:500])

        # The task: what the server is sent, and what the agent can see.
        ways = [f"net 127.0.0.1 {server.port}", f"plain http://127.0.0.1:{server.port}/v1/models", f"plain http://127.0.0.1:{other.port}/v1/models"]
        prompt = "\n".join(["model hello", "env ANTHROPIC_BASE_URL", "env ANTHROPIC_AUTH_TOKEN", "env ANTHROPIC_API_KEY", f"findrev {word[::-1]}",
                            f"findrev {PLACEHOLDER[::-1]}"] + ways)
        since = len(server.asked)
        h.ok("POST", f"/api/tasks/{t}/start"); h.wait(t, idle, secs=90)
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": prompt})
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 2, secs=90)
        said = says(v)
        posts = [a for a in server.asked[since:] if a["method"] == "POST"]
        check("model said: pong from stand-in-qwen" in said and posts and all(
                  a["headers"].get("authorization") == f"Bearer {word}" and "x-api-key" not in a["headers"] and PLACEHOLDER not in json.dumps(a) for a in posts),
              "its task gets its answer: the server is sent the password, with the program's placeholder taken out",
              (str(said) + json.dumps(posts)).replace(word, "THE WORD")[:700])
        looked = [x for x in said if x.startswith("looked for ")]
        check(len(looked) == 2 and ": nowhere (" in looked[0] and "this program's environment" in looked[1],
              "the password is in nothing the agent can see, and the same search finds the placeholder", str(looked).replace(word, "THE WORD")[:600])
        check("ANTHROPIC_BASE_URL=http://127.0.0.1:8080" in said and f"ANTHROPIC_AUTH_TOKEN={PLACEHOLDER}" in said and "ANTHROPIC_API_KEY is not set" in said,
              "the agent is told the sandbox's own address and a placeholder", str(said)[:500])
        check(said.count("proxy said: HTTP/1.1 403 Forbidden") == 3 and other.asked == [],
              "it reaches the server by no other way, and no other place", str(said)[-500:])
        box = record_of(h, t, "session.sandbox")[-1]
        check("outside the sandbox" in box["model_server"].get("password", "") and "password is added" in " ".join(box["fence"]),
              "the record says that a password is added outside the sandbox", json.dumps(box["model_server"]) + str(box["fence"])[-300:])

        # Every other program that runs on a server of the person's own.
        kinds = {k["kind"] for k in h.ok("GET", "/api/accounts")["kinds"] if "server" in k.get("ways", [])}
        check(kinds == {"claude", "model", "pi", "hermes"}, "these programs run on a model server of one's own; a new one needs its line here", str(kinds))
        for id, kind, program in (("mo", "model", None), ("pq", "pi", pi), ("hq", "hermes", hermes)):
            h.ok("POST", "/api/accounts", {"id": id, "kind": kind, "base_url": url, "model": "stand-in-qwen", "context_tokens": 65536,
                                           "wants_password": True, **({"program": str(program)} if program else {})})
            h.ok("POST", f"/api/accounts/{id}/key", {"key": word})
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "mine,mo,pq,hq"}); accept()
        look = f"bash echo {base64.b64encode((LOOK % word[::-1]).encode()).decode()} | base64 -d | python3 -"
        started = {id: h.new_task(project, "hello" if id == "mo" else look, title=f"With {id}", kind=id, start=True) for id in ("mo", "pq", "hq")}
        plain = says(h.wait(started["mo"], idle, secs=90))
        check(plain[-1:] == ["pong from stand-in-qwen"], "Model only is answered by a server with a password", str(plain)[:300])
        for id in ("pq", "hq"):
            seen = answer_all(h, started[id])
            ran = "\n".join(e["data"]["text"] for e in seen["events"] if e["kind"] == "tool_result")
            check("files read: True holding it: 0" in ran and "answered: 200" in ran,
                  f"{id}: the server answers what runs in its sandbox, which can find the password nowhere", (ran + str(says(seen)))[:700].replace(word, "THE WORD"))
        check(all(a["headers"].get("authorization") == f"Bearer {word}" and "of-its-own" not in json.dumps(a)
                  for a in server.asked[since:] if a["path"].startswith("/v1/messages")),
              "a password or key of a program's own is taken out of what it asks")

        # A password changed at the server: the turn's request is refused there, and the row says why.
        server.password = "now-" + uuid.uuid4().hex
        before = len(server.served)
        h.ok("POST", f"/api/tasks/{t}/prompt", {"text": "model again"})
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) == 3, secs=60)
        h.ok("POST", "/api/accounts/mine/key", {"key": word})
        check(len(server.served) == before and "pong" not in str(says(v)[-1:]) and row("mine")["usage"].get("password") == "refused",
              "a password that the server stopped accepting is said on the account's row", str(says(v)[-2:]))
        server.password = word

        # Where it is, on this computer: its own files and nowhere else.
        api = "".join(json.dumps(h.ok("GET", at)) for at in ("/api/accounts", "/api/record?limit=100000", f"/api/tasks/{t}", f"/api/tasks/{started['hq']}",
                                                             "/api/state", "/api/settings", "/api/consent"))
        # The prompt holds it backwards, and that is kept: only the word itself counts.
        on_disk = sorted(str(p.relative_to(home)) for top in (home, cfg.parent, repo) for p in top.rglob("*")
                         if p.is_file() and not p.is_symlink() and any(w.encode() in p.read_bytes() for w in (word, wrong)))
        check(word not in api and wrong not in api and on_disk == ["keys/hq.json", "keys/mine.json", "keys/mo.json", "keys/pq.json"],
              "a password is in no answer of the API, and on disk only in its own file: not the settings, the record, a log or a session's files", str(on_disk))

        # The account's server becomes another one: the password stays behind. And no wish for one, no password.
        h.ok("POST", "/api/accounts/mine", {"base_url": f"http://127.0.0.1:{other.port}"}); accept()
        moved = row("mine")
        check(moved["key"]["usable"] is False and "set the password again" in moved["key"]["why"] and not any(word in json.dumps(a) for a in other.asked),
              "a password is not sent to another server that the account is changed to", json.dumps(moved["key"]))
        off = h.ok("POST", "/api/accounts/mine", {"wants_password": False})
        check("password is removed" in off["said"] and not file.exists() and row("mine")["usage"].get("ok") is True and "wants_password" not in cfg.read_text().split("[accounts.mine]")[1].split("[")[0],
              "an account whose server asks for none any more has its password removed", off["said"])
        gone = h.ok("POST", "/api/accounts/pq/remove")
        check("Its password is removed" in gone["said"] and not (home / "keys" / "pq.json").exists(), "removing an account removes its password with it", gone["said"][:300])
        # The same in a terminal: without the wish for one no password stays behind, to be used again unseen.
        cli = lambda *words, give=None: subprocess.run([WORKROOM, "config", "account", "mo", *words], env=dict(h.env, WORKROOM_HOME=str(home)), input=give,
                                                       capture_output=True, text=True, timeout=30)
        file, removed = home / "keys" / "mo.json", lambda: len(h.entries("account.key.remove"))
        had, n = file.exists(), removed()
        off = cli("set", "wants_password", "false")
        check(had and off.returncode == 0 and "password the account mo still had is removed" in off.stdout and not file.exists() and removed() == n + 1,
              "set to false in a terminal, the password is removed too, and that is in the record", off.stdout + off.stderr)
        cli("set", "wants_password", "true"); cli("key", give=word + "\n")
        there = file.exists()
        cfg.write_text(cfg.read_text().replace("wants_password = true", ""))
        out = cli("key", "remove")
        check(there and out.returncode == 0 and not file.exists() and removed() == n + 2 and cli("key", "remove").returncode != 0,
              "one left behind by hand in the settings file can be removed", out.stdout + out.stderr)
    finally:
        server.close(); other.close()
