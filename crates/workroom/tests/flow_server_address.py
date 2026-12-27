"""The flow check's `server_address` part, in a Workroom of its own: `flow.py WORKROOM --only server_address` runs it alone.
What the parts share is in flowlib.py."""
import http.server, json, socket, ssl, subprocess, threading, time, uuid
from flowlib import check, Workroom, WORKROOM
from weblib import signed_for


class Server:
    """A stand-in in the shape of vLLM's server: its list of models with their size, a tool call for a question, and with
    `word` a 401 to whoever does not bring that key. `at`: the address it listens at. `signed`: a certificate and its key, for
    one that is spoken to over TLS. `to`: it sends everybody on to there. `asked` has the path and the key of every request."""
    def __init__(self, at="127.0.0.1", word=None, signed=None, models=("qwen-of-the-house",), to=None):
        me, self.asked = self, []

        class Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            def log_message(self, *a): pass
            def answer(self):
                self.rfile.read(int(self.headers.get("content-length") or 0))
                me.asked.append((self.path, self.headers.get("authorization")))
                listed = {"object": "list", "data": [{"id": m, "owned_by": "vllm", "max_model_len": 40960} for m in models]}
                called = {"choices": [{"message": {"role": "assistant", "tool_calls": [{"id": "1", "type": "function", "function": {
                    "name": "get_time", "arguments": "{\"city\": \"Paris\"}"}}]}, "finish_reason": "tool_calls"}]}
                status, body = {"/v1/models": (200, listed), "/v1/chat/completions": (200, called)}.get(self.path, (404, {}))
                if word and self.headers.get("authorization") != f"Bearer {word}":
                    status, body = 401, {"error": "Unauthorized"}
                data = json.dumps(body).encode()
                self.send_response(302 if to else status)
                if to:
                    self.send_header("location", to + self.path)
                self.send_header("content-type", "application/json"); self.send_header("content-length", str(len(data)))
                self.end_headers(); self.wfile.write(data)
            do_GET = do_POST = answer

        class Quiet(http.server.ThreadingHTTPServer):
            def handle_error(self, *a): pass

        self.httpd = Quiet((at, 0), Handler)
        if signed:
            ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.minimum_version = ssl.TLSVersion.TLSv1_2
            ctx.load_cert_chain(*map(str, signed))
            # The greeting is each connection's own: one that speaks no TLS holds up nobody else.
            self.httpd.socket = ctx.wrap_socket(self.httpd.socket, server_side=True, do_handshake_on_connect=False)
        self.port = self.httpd.server_address[1]
        threading.Thread(target=self.httpd.serve_forever, daemon=True).start()

    def close(self):
        self.httpd.shutdown(); self.httpd.server_close()


def own_address():
    """This machine's address on its network, for a server that is not at the loopback. Nothing is sent. None: it has no
    such address, as in a sandbox."""
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("192.0.2.1", 9))
            at = s.getsockname()[0]
    except OSError:
        return None
    return None if at.startswith("127.") else at


# with a network too: what is sent to another computer is looked at
# seconds: 6
def server_address(base, others):
    """A model server of the person's own is found from what they know of it: an address and a port, and a key if it wants
    one. Workroom finds out how it is spoken to, lists its models with their sizes, and says what is wrong in words that
    help. A key is never sent over plain HTTP to another computer, also not to find that out."""
    word, far_at = "kk-" + uuid.uuid4().hex, own_address()
    ca, cert, key = signed_for(base / "address-tls", "DNS:localhost,IP:127.0.0.1")
    made = [Server(), Server(word=word), Server(word=word, signed=(cert, key)),
            *([Server(at=far_at, word=word), Server(at=far_at)] if far_at else []), Server(at="127.0.0.2", signed=(cert, key))]
    plain, locked, tls, *elsewhere, other_name = made
    moved = Server(to=f"http://127.0.0.1:{plain.port}"); made.append(moved)
    closed = socket.socket(); closed.bind(("127.0.0.1", 0))
    try:
        cfg = base / "address-settings" / "config.toml"
        h = Workroom(base / "h-address", {"WORKROOM_CONFIG": str(cfg), "WORKROOM_EXTRA_ROOTS": str(ca),
                                          "WORKROOM_TEST_MODEL_PORTS": f"{locked.port},{plain.port}"}).start(); others.append(h)
        find = lambda address, **more: h.ok("POST", "/api/model-servers/find", {"base_url": address, **more})

        # As it is typed: with and without how it is spoken to, and with the path that other programs ask for.
        wrong = []
        for typed in (f"127.0.0.1:{plain.port}", f" 127.0.0.1:{plain.port}/v1 ", f"http://127.0.0.1:{plain.port}/v1/", f"HTTP://127.0.0.1:{plain.port}"):
            got = find(typed)
            one = got["servers"][0] if got["servers"] else {}
            if (one.get("base_url"), [(m["name"], m["context"]) for m in one.get("models", [])], got["said"]) != (
                    f"http://127.0.0.1:{plain.port}", [("qwen-of-the-house", 40960)], None):
                wrong.append((typed, got))
        check(not wrong, "a server is found from its address and port, however they are written, with its model and size", str(wrong)[:600])

        # One that speaks TLS is found to, before it is given the key.
        got = find(f"localhost:{tls.port}", password=word)
        one = got["servers"][0] if got["servers"] else {}
        check(one.get("base_url") == f"https://localhost:{tls.port}" and one["password"] is False and one["models"][0]["context"] == 40960
              and all(a == f"Bearer {word}" for _, a in tls.asked),
              "a server that speaks https is found as that with no word of it in the address, and its models are read", str(got)[:400])
        tried = h.ok("POST", "/api/model-servers/try", {"kind": "model", "base_url": one["base_url"], "model": "qwen-of-the-house", "password": word})
        check(tried["works"] is True and tried["context"] == 40960, "an https server is tried as any other", str(tried))

        # A key: asked for, wrong, right.
        said = [find(f"127.0.0.1:{locked.port}", **more)["servers"][0] for more in ({}, {"password": "not-it"}, {"password": word})]
        check([(s["password"], len(s["models"])) for s in said] == [(True, 0), (True, 0), (False, 1)],
              "a server that wants a key is told of, and shows its models to the right one alone", str(said)[:500])

        # On another computer over plain http the key stays here, and the person is told why.
        if not far_at:
            print("NOT RUN: this machine has no address but its own loopback, so what is sent to another computer was not looked at")
        else:
            far, far_open = elsewhere
            got, spoken = find(f"{far_at}:{far.port}", password=word), find(f"http://{far_at}:{far.port}", password=word)
            check(all(g["servers"][0]["password"] is True and "nothing is encrypted" in g["said"] and "https://" in g["said"] for g in (got, spoken))
                  and far.asked and not any(word in (a or "") for _, a in far.asked),
                  "a key is not sent unencrypted to another computer, also not to look, and the person is told why", str((got, spoken)).replace(word, "THE KEY")[:600])
            got = find(f"{far_at}:{far_open.port}", password=word)
            check(got["servers"][0]["models"][0]["name"] == "qwen-of-the-house" and got["said"] is None and not any(word in (a or "") for _, a in far_open.asked),
                  "a server there that wants no key is found, and is not sent the one that was typed", str(got)[:400])

        # No port: the usual ones are asked, all at once.
        begun = time.monotonic()
        got = find("127.0.0.1")
        check([s["base_url"] for s in got["servers"]] == [f"http://127.0.0.1:{p}" for p in (locked.port, plain.port)] and time.monotonic() - begun < 8,
              "with no port the usual ones are asked", str(got)[:400])
        strangers, before = len(plain.asked), len(locked.asked)
        got = find("127.0.0.1", password=word)
        check([(s["password"], len(s["models"])) for s in got["servers"]] == [(False, 1), (False, 1)] and got["said"] is None
              and not any(word in (a or "") for _, a in plain.asked[strangers:]) and word not in (locked.asked[before][1] or "") and locked.asked[-1][1] == f"Bearer {word}",
              "a key given with no port goes to the one server that wants one, and to no other", str((plain.asked[strangers:], locked.asked[before:], got)).replace(word, "THE KEY")[:500])

        again = Server(word=word); made.append(again)
        two = Workroom(base / "h-address-two", {"WORKROOM_CONFIG": str(base / "address-settings-two" / "config.toml"),
                                                "WORKROOM_TEST_MODEL_PORTS": f"{locked.port},{again.port}"}).start(); others.append(two)
        before = len(locked.asked)
        got = two.ok("POST", "/api/model-servers/find", {"base_url": "127.0.0.1", "password": word})
        check([s["password"] for s in got["servers"]] == [True, True] and "More than one server on 127.0.0.1 wants a key" in got["said"]
              and not any(word in (a or "") for _, a in locked.asked[before:] + again.asked), "where several want a key none is sent it, and the person is asked for the port", str(got)[:500])
        refused = [two.call("POST", path, {"kind": "model", "base_url": "127.0.0.1", "model": "qwen-of-the-house", **more})
                   for path, more in (("/api/accounts", {"id": "which"}), ("/api/model-servers/try", {"password": word}))]
        check(all(status == 400 and "Give the port of yours too" in got["error"] for status, got in refused) and not any(word in (a or "") for _, a in again.asked),
              "and with no port none of several is saved or tried", str(refused)[:500])

        # What is wrong, in words that help.
        wrong = []
        for typed, why in ((f"127.0.0.1:{closed.getsockname()[1]}", "Is the server running"), ("no-such-computer.invalid:8000", "No computer named no-such-computer.invalid"),
                           (f"https://127.0.0.1:{plain.port}", "not over https://"),
                           (f"https://127.0.0.2:{other_name.port}", "is for another name"), (f"127.0.0.2:{other_name.port}", "is for another name"),
                           (f"127.0.0.1:{moved.port}", "sends on to another address"), (h.url.replace("127.0.0.1", "localhost"), None)):
            status, got = h.call("POST", "/api/model-servers/find", {"base_url": typed})
            if why is None and not (status == 400 and "own page" in got["error"]) or why and (got.get("servers") != [] or why not in got["said"]):
                wrong.append((typed, status, got))
        for typed, why in (("192.0.2.50:80a", "from 1 to 65535"), ("me:pw@gpu:8000", "field of its own"), ("ftp://me:pw@gpu", "field of its own"), ("gpu:8000/llm", "behind a path")):
            status, got = h.call("POST", "/api/model-servers/find", {"base_url": typed})
            if status != 400 or why not in got["error"] or "me:pw" in got["error"]:
                wrong.append((typed, status, got))
        check(not wrong, "what is wrong with an address is said in plain words", str(wrong)[:900])

        # An account takes the address in the same way, and the settings file has it whole; so does a terminal.
        h.ok("POST", "/api/accounts", {"id": "house", "kind": "model", "base_url": f"127.0.0.1:{plain.port}/v1", "model": "qwen-of-the-house"})
        row = lambda id: next(a for a in h.ok("GET", "/api/accounts")["accounts"] if a["id"] == id)
        h.ok("POST", "/api/accounts", {"id": "house-tls", "kind": "model", "base_url": f"localhost:{tls.port}", "model": "another-name", "wants_password": True})
        tried = h.ok("POST", "/api/model-servers/try", {"kind": "model", "base_url": f"localhost:{tls.port}", "model": "qwen-of-the-house", "password": word})
        check(row("house-tls")["base_url"] == f"https://localhost:{tls.port}" and tried["works"] is True,
              "how a server is spoken to is found out for an account and for a try too", str((row("house-tls"), tried))[:500])
        check(f'base_url = "http://127.0.0.1:{plain.port}"\n' in cfg.read_text() and row("house")["usage"]["model_listed"] is True,
              "an account is saved from an address as it is typed", cfg.read_text()[-400:])
        out = subprocess.run([WORKROOM, "config", "account", "house", "set", "base_url", f"localhost:{plain.port}"], env=dict(h.env, WORKROOM_HOME=str(h.home)),
                             capture_output=True, text=True, timeout=30)
        check(out.returncode == 0 and f'base_url = "http://localhost:{plain.port}"\n' in cfg.read_text(), "and so it is in a terminal", out.stdout + out.stderr)

        change = lambda id, address: (h.ok("POST", f"/api/accounts/{id}", {"base_url": address}), row(id)["base_url"])[1]
        gone = Server(signed=(cert, key)); gone_at = f"localhost:{gone.port}"
        h.ok("POST", "/api/accounts", {"id": "gone", "kind": "model", "base_url": gone_at, "model": "qwen-of-the-house"})
        first = row("gone")["base_url"]; gone.close()
        kept = change("gone", f"{gone_at}/v1")
        check((first, kept) == (f"https://{gone_at}",) * 2, "a server that is off is spoken to as before when its address is typed again", str((first, kept)))
        # What stands in front of a server whose TLS is broken answers in plain; a port that has none, as before.
        now_plain = change("house-tls", f"http://127.0.0.1:{moved.port}"), change("house-tls", f"https://127.0.0.1:{moved.port}"), change("house-tls", f"127.0.0.1:{moved.port}"), change("house-tls", "127.0.0.1")
        check(now_plain == (f"http://127.0.0.1:{moved.port}", *(f"https://127.0.0.1:{moved.port}",) * 3),
              "and so is one that answers otherwise now: only http:// in front makes it unencrypted", str(now_plain))
        h.ok("POST", "/api/accounts", {"id": "bare", "kind": "model", "base_url": "http://127.0.0.1:9", "model": "small"})
        status, got = h.call("POST", "/api/accounts/bare", {"base_url": "127.0.0.1"})
        check(status == 400 and "More than one server answers on 127.0.0.1" in got["error"] and change("bare", f"127.0.0.1:{locked.port}") == f"http://127.0.0.1:{locked.port}",
              "an account's address without a port is not taken as port 80", str((status, got)))
        status, got = h.call("POST", "/api/accounts", {"id": "far", "kind": "model", "base_url": "no-such-computer.invalid:8000", "model": "m", "wants_password": True})
        check(status == 400 and "No computer named" in got["error"] and "https:// in front" in got["error"], "one with a key that can't be reached is refused for that", str((status, got)))
        status, got = h.call("POST", "/api/model-servers/try", {"kind": "model", "base_url": "no-such-computer.invalid:8000", "model": "m", "password": word})
        check(status == 400 and "No computer named" in got["error"], "and tried with the same words", str((status, got)).replace(word, "THE KEY"))

        # An https server's account says how its server is, and a certificate that nobody vouches for is not let pass.
        h.ok("POST", "/api/accounts", {"id": "safe", "kind": "model", "base_url": f"https://localhost:{tls.port}", "model": "qwen-of-the-house", "wants_password": True})
        h.ok("POST", "/api/accounts/safe/key", {"key": word})
        safe = row("safe")["usage"]
        check(safe.get("ok") is True and safe.get("model_listed") is True and safe.get("room") == 40960, "an https server's row says its model and size", str(safe))
        h2 = Workroom(base / "h-address-2", {"WORKROOM_CONFIG": str(base / "address-settings-2" / "config.toml")})
        h2.env.pop("WORKROOM_EXTRA_ROOTS", None); h2.start(); others.append(h2)
        before = len(tls.asked)
        got = h2.ok("POST", "/api/model-servers/find", {"base_url": f"localhost:{tls.port}", "password": word})
        check(got["servers"] == [] and "not signed by an authority this computer trusts" in got["said"] and len(tls.asked) == before,
              "a server whose certificate nobody vouches for is told as that, and is sent nothing", str(got)[:400])
    finally:
        closed.close()
        for one in made:
            one.close()
