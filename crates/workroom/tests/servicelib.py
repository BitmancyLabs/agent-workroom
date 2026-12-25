"""Stand-ins for services on the internet whose tools a person added (`[mcp.ID]` with a `url`): MCP servers over TLS, each
with a name of its own on one port. A debug build of Workroom is told by `WORKROOM_TEST_WEB_HOSTS` which address each
name has and where a connection to it goes instead, as weblib.py does for searches and pages.

For a page test: `servicelib.py FOLDER HOST...` starts one of each name and says its `env` as a line of JSON. A HOST written
as NAME@DOOR is signed in to at DOOR, a `SignIn` of its own. Each line it is then given, {"host": ..., FIELD: VALUE}, sets
those fields of one, and is answered with a line; {"host": DOOR, "approve": ADDRESS} is answered with where the
person's browser is sent back to, and {"host": DOOR, "words": true} with every secret it gave, as JSON. It ends with its input."""
import base64, hashlib, http.server, itertools, json, pathlib, ssl, sys, threading, time, urllib.parse
from weblib import signed_for

NOW = "2026-07-28"


def tool(name, says, **more):
    """A tool that takes {"text": ...}, as a service lists it."""
    return {"name": name, "description": says, "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}, **more}


class Service:
    """One of them. `tools` is what it lists; a call answers "HOST TOOL: TEXT". `speaks` is "now" for one that knows only
    the protocol of 2026-07-28 and "before" for one that knows only 2025-06-18, with a session it wants to hear in every
    request. Set `status` for one that answers everything with that, `leads_to` for a redirect, `refuses[METHOD]` for
    the words it refuses that method with. A call whose text begins
    with `hold` is answered once `let_go()` was called. `wants` is the header and the value it must have in every request,
    for one that wants a key: without it the answer is 401 and says what it got. A call of its tool `repeat` answers with
    all the headers of the request, as they came and in base64. `sign_in` is the `SignIn` where one signs in to it; `rights`
    are then the ones it names, and `needs` those a call of its tool of that name, or a request of that method, has to have."""

    def __init__(self, host, speaks="now", tools=None):
        self.host, self.speaks, self.status, self.leads_to, self.wants = host, speaks, None, None, None
        self.tools = tools if tools is not None else [tool("find", "Finds things.", annotations={"readOnlyHint": True}), tool("send", "Sends a thing.")]
        self.asked, self.sessions, self.gate, self.refuses = [], 0, threading.Event(), {}
        self.sign_in, self.rights, self.needs, self.resource, self.metadata = None, ["notes:read"], {}, None, None

    url = property(lambda self: f"https://{self.host}/mcp")

    def let_go(self):
        self.gate.set()

    def calls(self):
        """What it was asked to do: (tool, arguments) of each call it got."""
        return [(r["body"]["params"]["name"], r["body"]["params"]["arguments"]) for r in self.asked if r["body"].get("method") == "tools/call"]

    def methods(self):
        return [r["body"].get("method") for r in self.asked]

    def answer(self, headers, said):
        """The status, the headers and the message it answers a request with."""
        give = lambda result: (200, {}, {"jsonrpc": "2.0", "id": said.get("id"), "result": result})
        refuse = lambda status, code, why: (status, {}, {"jsonrpc": "2.0", "id": said.get("id"), "error": {"code": code, "message": why}})
        method, params = said.get("method"), said.get("params") or {}
        if self.status:
            return self.status, {}, None
        if self.wants and headers.get(self.wants[0]) != self.wants[1]:
            return refuse(401, -32001, f"not a key: {headers.get(self.wants[0])}")
        if self.sign_in:
            word, where = headers.get("authorization", "").removeprefix("Bearer "), f'resource_metadata="https://{self.host}/of-the-sign-in"'
            has = self.sign_in.opens(word, self.resource or self.url)
            if has is None:
                return 401, {"WWW-Authenticate": f'Bearer {where}, scope="{" ".join(self.rights)}"'}, refuse(401, -32001, f"not signed in: {word}")[2]
            needs = self.needs.get(params.get("name") or method)
            if needs and needs not in has:
                return 403, {"WWW-Authenticate": f'Bearer error="insufficient_scope", scope="{needs}", {where}'}, None
        if self.leads_to:
            return 307, {"Location": self.leads_to}, None
        if self.speaks == "now":
            if headers.get("mcp-protocol-version") != NOW or (params.get("_meta") or {}).get("io.modelcontextprotocol/protocolVersion") != NOW:
                return refuse(400, -32022, "another version")
            if headers.get("mcp-method") != method or (method == "tools/call" and headers.get("mcp-name") != params.get("name")):
                return refuse(400, -32020, "the headers say something else")
        elif method == "initialize":
            self.sessions += 1
            return 200, {"Mcp-Session-Id": f"s{self.sessions}"}, give({"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": self.host, "version": "0"}})[2]
        elif headers.get("mcp-session-id") != f"s{self.sessions}":
            return 400, {}, None
        elif "id" not in said:
            return 202, {}, None
        if method in self.refuses:
            return refuse(200, -32000, self.refuses[method])
        if method == "tools/list":
            return give({"tools": self.tools, "resultType": "complete"})
        if method != "tools/call":
            return refuse(404, -32601, "no such method")
        name, text = params.get("name"), (params.get("arguments") or {}).get("text", "")
        if name not in [t["name"] for t in self.tools]:
            return refuse(200, -32602, "no such tool")
        if name == "repeat":
            got = json.dumps(headers)
            text += f" {got} {base64.b64encode(got.encode()).decode()}"
        if text.startswith("hold"):
            self.gate.wait(60)
        return give({"content": [{"type": "text", "text": f"{self.host} {name}: {text}"}], "resultType": "complete"})


class SignIn:
    """A place where a person signs in to services. `says` changes fields of what it says of itself; `asked` keeps each
    request it got, (path, fields). What it gives opens a service for `lasts` seconds, and what renews that is good once.
    A test is the browser: `approve(address)` gives the address the person's browser is sent back to."""

    def __init__(self, host, lasts=3600):
        self.host, self.lasts, self.says, self.asked = host, lasts, {}, []
        self.status, self.fails, self.renews, self.secret, self.hold = {}, None, True, False, 0
        self.programs, self.codes, self.open, self.renewal, self.numbers = {}, {}, {}, {}, itertools.count(1)
        self.lock = threading.Lock()

    issuer = property(lambda self: f"https://{self.host}")

    def let_go(self): pass

    def word(self, kind):
        # Letters no other text has, so that a search for one finds it and nothing else.
        return f"made-up-{kind}-{next(self.numbers)}-of-{self.host.split('.')[0]}-{hashlib.sha256(repr((kind, time.time_ns())).encode()).hexdigest()[:20]}"

    def words(self):
        """Every secret it gave so far."""
        return [w for w in [*self.gave] if w]

    gave = property(lambda self: self.__dict__.setdefault("_gave", []))

    def opens(self, word, resource):
        """The rights `word` has at `resource`, or None."""
        got = self.open.get(word)
        return got["rights"] if got and got["resource"] == resource and got["until"] > time.time() else None

    def metadata(self):
        return {"issuer": self.issuer, "authorization_endpoint": f"{self.issuer}/go", "token_endpoint": f"{self.issuer}/token",
                "registration_endpoint": f"{self.issuer}/register", "revocation_endpoint": f"{self.issuer}/revoke",
                "response_types_supported": ["code"], "code_challenge_methods_supported": ["S256"],
                "token_endpoint_auth_methods_supported": ["client_secret_basic"] if self.secret else ["none"],
                "authorization_response_iss_parameter_supported": True, "scopes_supported": ["offline_access"], **self.says}

    def approve(self, address, rights=None, **more):
        """The person signs in and says yes. `more` replaces fields of the answer; one set to None is left out."""
        q = dict(urllib.parse.parse_qsl(address.split("?", 1)[1], strict_parsing=True))
        program = self.programs[q["client_id"]]
        assert q["redirect_uri"] in program["redirect_uris"] and q["code_challenge_method"] == "S256" and q["response_type"] == "code", q
        code = self.word("code")
        self.gave.append(code)
        self.codes[code] = {**q, "rights": rights if rights is not None else q["scope"].split()}
        back = {"code": code, "state": q["state"], "iss": self.issuer, **more}
        return q["redirect_uri"] + "?" + urllib.parse.urlencode({k: v for k, v in back.items() if v is not None})

    def give(self, resource, rights, client):
        access, refresh = self.word("access"), self.word("refresh") if self.renews else None
        self.gave.extend([access, refresh])
        self.open[access] = {"resource": resource, "rights": rights, "until": time.time() + self.lasts}
        if refresh:
            self.renewal[refresh] = {"resource": resource, "rights": rights, "client": client}
        return 200, {k: v for k, v in {"access_token": access, "token_type": "Bearer", "expires_in": self.lasts, "refresh_token": refresh, "scope": " ".join(rights)}.items() if v is not None}

    def answer(self, method, path, headers, body):
        """The status and what it says. Anything but a page of its own is a program's request."""
        path = path.split("?")[0]
        if path in self.status:
            return self.status[path], {"error": "server_error", "error_description": "a fault"}
        if method == "GET":
            return (200, self.metadata()) if path == "/.well-known/oauth-authorization-server" else (404, {})
        if path == "/register":
            said = json.loads(body); self.asked.append((path, said))
            client = f"program-{next(self.numbers)}"
            self.programs[client] = {**said, "secret": self.word("secret") if self.secret else None}
            if self.secret:
                self.gave.append(self.programs[client]["secret"])
                return 201, {**said, "client_id": client, "client_secret": self.programs[client]["secret"]}
            return 201, {**said, "client_id": client}
        assert headers.get("content-type") == "application/x-www-form-urlencoded", headers
        q = dict(urllib.parse.parse_qsl(body.decode(), strict_parsing=True)); self.asked.append((path, q))
        client = q.get("client_id")
        if self.secret:
            client, given = map(urllib.parse.unquote, base64.b64decode(headers["authorization"].removeprefix("Basic ")).decode().split(":"))
            if given != self.programs[client]["secret"]:
                return 401, {"error": "invalid_client"}
        refused = lambda why: (400, {"error": "invalid_grant", "error_description": f"{why} {q.get('refresh_token', '')}{q.get('code', '')}"})
        if path == "/revoke":
            self.renewal.pop(q["token"], None); self.open.pop(q["token"], None)
            return 200, {}
        if self.hold:
            time.sleep(self.hold)
        with self.lock:
            if self.fails:
                return 400, {"error": self.fails, "error_description": f"words of its own {q.get('refresh_token', '')}"}
            if q["grant_type"] == "authorization_code":
                got = self.codes.pop(q["code"], None)
                if not got or got["client_id"] != client or got["redirect_uri"] != q["redirect_uri"] or got["resource"] != q["resource"]:
                    return refused("not a code")
                print_ = base64.urlsafe_b64encode(hashlib.sha256(q["code_verifier"].encode()).digest()).decode().rstrip("=")
                if print_ != got["code_challenge"]:
                    return refused("not the one who asked")
                self.gave.append(q["code_verifier"])
                return self.give(got["resource"], got["rights"], client)
            got = self.renewal.pop(q["refresh_token"], None)
            if not got or got["client"] != client or got["resource"] != q["resource"]:
                # Used twice: everything that came of it goes, as many places have it.
                self.open.clear(); self.renewal.clear()
                return refused("used before")
            return self.give(got["resource"], got["rights"], client)


class Services:
    """Several on one server. `env` is what a Workroom needs to reach them."""

    def __init__(self, folder, *services):
        by_host = {s.host: s for s in services}
        ca, cert, key = signed_for(pathlib.Path(folder), ",".join(f"DNS:{host}" for host in by_host))

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a): pass

            def do_GET(self):
                headers = {k.lower(): v for k, v in self.headers.items()}
                one = by_host[headers["host"]]
                if isinstance(one, SignIn):
                    return self.give(*one.answer("GET", self.path, headers, b""))
                if not one.sign_in or self.path not in ("/of-the-sign-in", "/.well-known/oauth-protected-resource/mcp"):
                    return self.give(404, None)
                self.give(200, one.metadata or {"resource": one.resource or one.url, "authorization_servers": [one.sign_in.issuer], "scopes_supported": one.rights})

            def do_POST(self):
                body = self.rfile.read(int(self.headers.get("content-length") or 0))
                headers = {k.lower(): v for k, v in self.headers.items()}
                service = by_host[headers["host"]]
                if isinstance(service, SignIn):
                    return self.give(*service.answer("POST", self.path, headers, body))
                body = json.loads(body)
                service.asked.append({"path": self.path, "headers": headers, "body": body})
                status, more, said = service.answer(headers, body)
                self.give(status, said, more)

            def give(self, status, said, more={}):
                data = json.dumps(said).encode() if said is not None else b""
                try:
                    self.send_response(status)
                    for k, v in {"Content-Type": "application/json", "Content-Length": str(len(data)), **more}.items():
                        self.send_header(k, v)
                    self.end_headers(); self.wfile.write(data)
                except OSError:
                    pass  # nobody waits for it any more

        self.services = services
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.minimum_version = ssl.TLSVersion.TLSv1_2
        ctx.load_cert_chain(str(cert), str(key))
        self.server.socket = ctx.wrap_socket(self.server.socket, server_side=True)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.port = self.server.server_address[1]
        self.places = ",".join(f"{host}=8.8.5.{n}=127.0.0.1:{self.port}" for n, host in enumerate(by_host, 1))
        self.env = {"WORKROOM_EXTRA_ROOTS": str(ca), "WORKROOM_TEST_WEB_HOSTS": self.places}

    def close(self):
        for service in self.services:
            service.let_go()
        self.server.shutdown(); self.server.server_close()


if __name__ == "__main__":
    here = {}
    for name in sys.argv[2:]:
        host, _, door = name.partition("@")
        here[host] = Service(host)
        if door:
            here[host].sign_in = here.setdefault(door, SignIn(door))
    running = Services(sys.argv[1], *here.values())
    print(json.dumps(running.env), flush=True)
    for line in sys.stdin:
        said = json.loads(line)
        one = here[said.pop("host")]
        if "approve" in said:
            print(json.dumps(one.approve(said["approve"], said.get("rights"))), flush=True)
            continue
        if "words" in said:
            print(json.dumps(one.words()), flush=True)
            continue
        for field, value in said.items():
            setattr(one, field, value)
        print("set", flush=True)
    running.close()
