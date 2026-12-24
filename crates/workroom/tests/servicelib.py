"""Stand-ins for services on the internet whose tools a person added (`[mcp.ID]` with a `url`): MCP servers over TLS, each
with a name of its own on one port. A debug build of Workroom is told by `WORKROOM_TEST_WEB_HOSTS` which address each
name has and where a connection to it goes instead, as weblib.py does for searches and pages.

For a page test: `servicelib.py FOLDER HOST...` starts one of each name and says its `env` as a line of JSON. Each line it
is then given, {"host": ..., FIELD: VALUE}, sets those fields of one, and is answered with a line; it ends with its input."""
import base64, http.server, json, pathlib, ssl, sys, threading
from weblib import signed_for

NOW = "2026-07-28"


def tool(name, says, **more):
    """A tool that takes {"text": ...}, as a service lists it."""
    return {"name": name, "description": says, "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}, **more}


class Service:
    """One of them. `tools` is what it lists; a call answers "HOST TOOL: TEXT". `speaks` is "now" for one that knows only
    the protocol of 2026-07-28 and "before" for one that knows only 2025-06-18, with a session it wants to hear in every
    request. Set `status` for one that answers everything with that, `leads_to` for a redirect. A call whose text begins
    with `hold` is answered once `let_go()` was called. `wants` is the header and the value it must have in every request,
    for one that wants a key: without it the answer is 401 and says what it got. A call of its tool `repeat` answers with
    all the headers of the request, as they came and in base64."""

    def __init__(self, host, speaks="now", tools=None):
        self.host, self.speaks, self.status, self.leads_to, self.wants = host, speaks, None, None, None
        self.tools = tools if tools is not None else [tool("find", "Finds things.", annotations={"readOnlyHint": True}), tool("send", "Sends a thing.")]
        self.asked, self.sessions, self.gate = [], 0, threading.Event()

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


class Services:
    """Several on one server. `env` is what a Workroom needs to reach them."""

    def __init__(self, folder, *services):
        by_host = {s.host: s for s in services}
        ca, cert, key = signed_for(pathlib.Path(folder), ",".join(f"DNS:{host}" for host in by_host))

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a): pass

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers.get("content-length") or 0)))
                headers = {k.lower(): v for k, v in self.headers.items()}
                service = by_host[headers["host"]]
                service.asked.append({"path": self.path, "headers": headers, "body": body})
                status, more, said = service.answer(headers, body)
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
    here = {host: Service(host) for host in sys.argv[2:]}
    running = Services(sys.argv[1], *here.values())
    print(json.dumps(running.env), flush=True)
    for line in sys.stdin:
        said = json.loads(line)
        one = here[said.pop("host")]
        for field, value in said.items():
            setattr(one, field, value)
        print("set", flush=True)
    running.close()
