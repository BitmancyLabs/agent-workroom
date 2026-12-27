"""The flow check's `server_unencrypted` part, in a Workroom of its own: `flow.py WORKROOM --only server_unencrypted` runs it
alone. What the parts share is in flowlib.py."""
import ipaddress, json, os, re, subprocess, uuid
from pathlib import Path
from flowlib import check, idle, ModelServer, new_repo, says, Workroom, WORKROOM


def private_address():
    """An address this machine has on a private network, or None. Every run on GitHub has one, some cloud containers don't."""
    own = re.findall(r"\|-- (\S+)\n\s+/32 host LOCAL", Path("/proc/net/fib_trie").read_text())
    private = [ipaddress.ip_network(n) for n in ((10 << 24, 8), ((172 << 24) + (16 << 16), 12), ((192 << 24) + (168 << 16), 16))]
    return next((a for a in own if any(ipaddress.ip_address(a) in n for n in private)), None)


# needs the network: this machine's own address on a private network stands for another computer there
# seconds: 5
def server_unencrypted(base, others):
    """A key goes with nothing encrypted to a model server on a private network once the person said so, for that server
    alone: not before, not to another one, and to no address of the internet. This machine's own address on its network
    stands for the other computer."""
    word, host = "kk-" + uuid.uuid4().hex, private_address()
    if host is None and not os.environ.get("CI"):
        print("NOT CHECKED: this machine has no address on a private network", flush=True)
        return
    server, other = ModelServer(host), ModelServer(host)
    server.password = other.password = word
    held = lambda one: any(word in json.dumps(a["headers"]) for a in one.asked)
    hide = lambda said: str(said).replace(word, "THE KEY")[:600]
    try:
        home, repo, cfg = base / "h-unencrypted", new_repo(base / "repo-unencrypted"), base / "unencrypted-settings" / "config.toml"
        h = Workroom(home, {"WORKROOM_CONFIG": str(cfg)}).start(); others.append(h)
        row = lambda: next(a for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == "far")
        at, url = f"{host}:{server.port}", f"http://{host}:{server.port}"

        # Asked, and not sent. With the yes it is.
        got = h.ok("POST", "/api/model-servers/find", {"base_url": at, "password": word})
        check(got["unencrypted"] is True and got["servers"][0]["password"] is True and "yours was not sent" in got["said"] and not held(server),
              "a key for a server on a private network is not sent before the person allows it, and they are asked", hide(got))
        mine = {"id": "far", "kind": "model", "base_url": at, "model": "stand-in-qwen", "context_tokens": 65536}
        status, no = h.call("POST", "/api/accounts", {**mine, "wants_password": True})
        check(status == 400 and "On a private network you trust you can allow it" in no["error"], "nor is an account saved that would send it", hide(no))
        got = h.ok("POST", "/api/model-servers/find", {"base_url": at, "password": word, "key_unencrypted": True})
        check([m["name"] for m in got["servers"][0]["models"]] == ["stand-in-qwen"] and got["said"] is None and got["unencrypted"] is False and held(server),
              "with the person's yes it is sent, and the models are read", hide(got))

        # To no address of the internet, and to no name that is not on a private network.
        far = [h.call("POST", "/api/accounts", {**mine, "base_url": place, "wants_password": "unencrypted"}) for place in ("http://192.0.2.7:8000", "http://0.0.0.0:8000")]
        check(all(status == 400 and "no address of a private network" in no["error"] for status, no in far) and not (cfg.exists() and "accounts.far" in cfg.read_text()),
              "the yes is for private networks alone", hide(far))

        # An account of such a server: what it does is said before anything starts, and its work gets its answers.
        h.ok("POST", "/api/accounts", {**mine, "wants_password": "unencrypted"})
        said = h.ok("POST", "/api/accounts/far/key", {"key": word})
        check('wants_password = "unencrypted"' in cfg.read_text() and row()["key_unencrypted"] is True and row()["wants_password"] is True and "accepts it" in said["said"],
              "the account says that its key goes unencrypted, and the server accepts it", hide((said, cfg.read_text())))
        h.ok("POST", "/api/settings", {"key": "agent.kinds", "value": "far"})
        text = h.ok("GET", "/api/consent")
        check("which gets its key unencrypted: others on that network could read the key" in json.dumps(text), "“Before you start” says so")
        words = json.dumps(text, ensure_ascii=False)
        check("goes there unencrypted, as you allowed" in words and "no sign-in and no key" not in words, "in its plain sentences too, and nowhere that there is no key", words[:900])
        h.ok("POST", "/api/consent", {"hash": text["hash"]})
        project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
        before = len(server.served)
        v = h.wait(h.new_task(project, "hello", title="Far away", kind="far", start=True), idle, secs=90)
        check(says(v)[-1:] == ["pong from stand-in-qwen"] and len(server.served) > before, "a task on it is answered", hide(says(v)))

        # Another address needs a yes of its own, on the page and in a terminal.
        status, no = h.call("POST", "/api/accounts/far", {"base_url": f"http://{host}:{other.port}"})
        out = subprocess.run([WORKROOM, "config", "account", "far", "set", "base_url", f"{host}:{other.port}"], env=dict(h.env, WORKROOM_HOME=str(home)),
                             capture_output=True, text=True, timeout=30)
        odd, _ = h.call("POST", "/api/accounts/far", {"base_url": f"http://{host}:{other.port}", "wants_password": None})
        check(status == odd == 400 and "doesn't send a key" in no["error"] and out.returncode != 0 and row()["base_url"] == url and not held(other),
              "the yes for one server is none for another", hide((no, out.stdout + out.stderr)))
        h.ok("POST", "/api/accounts/far", {"base_url": f"http://{host}:{other.port}", "wants_password": "unencrypted"})
        check(row()["key_unencrypted"] is True and row()["key"]["usable"] is False and not held(other), "with one of its own it is saved, and the key kept for the old one is not sent", str(row()["key"]))
        out = subprocess.run([WORKROOM, "config", "account", "far", "set", "wants_password", "unencrypted"], env=dict(h.env, WORKROOM_HOME=str(home)), capture_output=True, text=True, timeout=30)
        check(out.returncode == 0 and "others on the same network could read the key" in out.stdout, "in a terminal the yes comes with the same warning", out.stdout + out.stderr)
        h.ok("POST", "/api/accounts/far", {"base_url": f"http://127.0.0.1:{other.port}"})
        check(row()["key_unencrypted"] is False and 'wants_password = true' in cfg.read_text(), "and it goes with the address it was given for", cfg.read_text()[-300:])
    finally:
        server.close(); other.close()
