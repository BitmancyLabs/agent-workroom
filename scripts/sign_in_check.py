"""Black-box check of an app's sign-in against the latchwise rules (docs/rules.md). Each check names the rule id it
tests (SI-n), so a failure points at the rule. Any app can run it, in any language: it only speaks HTTP.

It drives a running app over HTTP from this machine. A request that carries a forwarding header is never the local
user's (SI-1), so the check can see the app as a stranger would while it runs on 127.0.0.1. Point it at a throwaway instance:
the guess-limit check (SI-7) locks sign-in for a minute or more.

    python3 conformance/sign_in_check.py --base http://127.0.0.1:8765 --protected /api/jobs \
        [--password-env PAGE_PASSWORD] [--write-path /api/rescan] [--door-key-env DOOR_KEY] \
        [--live-path /api/events] [--json]

--door-key-env checks way 3 (SI-14) on an app started with the trusted proxy 127.0.0.1 and that key: the check
plays the front door, so the key must open the app and the same request without it must not.

--live-path names a path that holds a connection open (a server-sent event stream or any held-open response):
the check signs in, opens that path, signs out in another request, and fails when the connection is still open
30 seconds after the sign-out (SI-26). Without it the SI-26 check is reported as skipped, never as passed.

With no password given, only the checks that need none run; the rest are reported as skipped, never as passed.
Exit status: 0 when every check that ran passed, 1 otherwise, 2 for a usage error.
"""

from __future__ import annotations

import argparse
import http.client
import json
import os
import socket
import ssl
import sys
import time
import urllib.parse
from dataclasses import dataclass, field

STRANGER = "203.0.113.9"  # documentation address (RFC 5737): a forwarded request from nowhere real
FORWARDING_HEADERS = ("Forwarded", "X-Forwarded-For", "X-Forwarded-Host", "X-Real-IP")  # SI-1
FORWARDING_VALUES = {"Forwarded": f"for={STRANGER}", "X-Forwarded-Host": "evil.example"}
IDENTITY_HEADERS = ("X-Auth-Request-User", "X-Auth-Request-Email", "X-Forwarded-User", "Remote-User",
                    "Tailscale-User-Login", "X-Forwarded-Email", "X-Forwarded-Preferred-Username")
DOOR_KEY_HEADER = "X-Front-Door-Key"
MAX_SESSION_SECONDS = 7 * 24 * 3600
LIVE_CLOSE_SECONDS = 30  # SI-26: how long a live connection may keep going after its sign-in ends
WRONG = "not-the-password-0123456789"


@dataclass
class Reply:
    status: int
    headers: dict[str, list[str]]
    body: bytes

    def header(self, name: str) -> str | None:
        values = self.headers.get(name.lower())
        return values[0] if values else None


def refused(status: int) -> bool:
    """A refusal that gives nothing away: any 4xx. The exact code is the app's choice, except where a rule names it."""
    return 400 <= status < 500


@dataclass
class Result:
    rule: str
    name: str
    outcome: str  # pass | fail | skip
    detail: str = ""


@dataclass
class Report:
    results: list[Result] = field(default_factory=list)

    def add(self, rule: str, name: str, ok: bool, detail: str = "") -> None:
        self.results.append(Result(rule, name, "pass" if ok else "fail", detail))

    def skip(self, rule: str, name: str, why: str) -> None:
        self.results.append(Result(rule, name, "skip", why))

    @property
    def failed(self) -> list[Result]:
        return [r for r in self.results if r.outcome == "fail"]

    def text(self) -> str:
        lines = [f"{r.outcome.upper():4}  {r.rule:5}  {r.name}" + (f"  ({r.detail})" if r.detail else "")
                 for r in self.results]
        counts = {k: sum(1 for r in self.results if r.outcome == k) for k in ("pass", "fail", "skip")}
        lines.append(f"{counts['pass']} passed, {counts['fail']} failed, {counts['skip']} skipped")
        return "\n".join(lines)


class App:
    """One running app, reached at base. Every request opens its own connection, with exactly the headers given."""

    def __init__(self, base: str, timeout: float = 10.0) -> None:
        parts = urllib.parse.urlsplit(base)
        if parts.scheme not in ("http", "https") or not parts.hostname:
            raise ValueError(f"--base must be http(s)://host:port, not {base!r}")
        self.scheme = parts.scheme
        self.host = parts.hostname
        self.port = parts.port or (443 if parts.scheme == "https" else 80)
        self.hostport = f"{self.host}:{self.port}"
        self.origin = f"{self.scheme}://{self.hostport}"
        self.timeout = timeout

    def request(self, method: str, path: str, headers: dict[str, str] | None = None,
                body: bytes | None = None) -> Reply:
        cls = http.client.HTTPSConnection if self.scheme == "https" else http.client.HTTPConnection
        conn = cls(self.host, self.port, timeout=self.timeout)
        try:
            conn.putrequest(method, path, skip_host=True, skip_accept_encoding=True)
            sent = {"Host": self.hostport, **(headers or {})}
            if body is not None and "Content-Length" not in sent and "Transfer-Encoding" not in sent:
                sent["Content-Length"] = str(len(body))
            for name, value in sent.items():
                conn.putheader(name, value)
            conn.endheaders(body)
            resp = conn.getresponse()
            data = resp.read()
            got: dict[str, list[str]] = {}
            for name, value in resp.getheaders():
                got.setdefault(name.lower(), []).append(value)
            return Reply(resp.status, got, data)
        finally:
            conn.close()

    # Requests as a stranger: forwarded, so never the local user's (SI-1), from this app's own origin.
    def stranger(self, extra: dict[str, str] | None = None, ip: str = STRANGER) -> dict[str, str]:
        return {"X-Forwarded-For": ip, **(extra or {})}

    def post_json(self, path: str, payload: object, headers: dict[str, str]) -> Reply:
        body = json.dumps(payload).encode()
        return self.request("POST", path, {"Content-Type": "application/json", "Origin": self.origin,
                                           "Sec-Fetch-Site": "same-origin", **headers}, body)


def cookie_parts(set_cookie: str) -> tuple[str, str, dict[str, str]]:
    """name, value and attributes (lower-cased names) of one Set-Cookie value."""
    first, *attrs = [p.strip() for p in set_cookie.split(";")]
    name, _, value = first.partition("=")
    parsed: dict[str, str] = {}
    for attr in attrs:
        key, _, val = attr.partition("=")
        parsed[key.strip().lower()] = val.strip()
    return name.strip(), value.strip(), parsed


def token_bits(value: str) -> int:
    """Bits a cookie value can carry at most: 4 a character for hex, 6 for base64url, 0 for anything else."""
    if value and all(c in "0123456789abcdefABCDEF" for c in value):
        return 4 * len(value)
    if value and all(c.isascii() and (c.isalnum() or c in "-_+/=") for c in value):
        return 6 * len(value.rstrip("="))
    return 0


def open_live(app: App, path: str, jar: str):
    """Open a streaming connection at path with the session cookie, as a stranger (SI-1). Returns
    (socket, status) once the response headers have arrived and the stream is open, or None when the app
    refused or did not answer in time. The caller closes the socket when done with it. A raw socket, not
    http.client: that closes the connection once the response is over, which is exactly what this check
    must watch happen — or not."""
    sock = None
    try:
        sock = socket.create_connection((app.host, app.port), timeout=app.timeout)
        if app.scheme == "https":
            context = ssl.create_default_context()
            context.minimum_version = ssl.TLSVersion.TLSv1_2
            sock = context.wrap_socket(sock, server_hostname=app.host)
        # Connection: close says what should happen after the response: an app that ends the stream and
        # would keep the connection for a next request must still close it, so the end of the response is
        # the end of the connection the check watches (SI-26).
        request = (f"GET {path} HTTP/1.1\r\nHost: {app.hostport}\r\nCookie: {jar}\r\n"
                   f"Accept: text/event-stream\r\nConnection: close\r\nX-Forwarded-For: {STRANGER}\r\n\r\n").encode()
        sock.sendall(request)
        head = b""
        while b"\r\n\r\n" not in head:  # up to the response headers, one byte at a time
            chunk = sock.recv(1)
            if not chunk:
                raise OSError("closed before the headers arrived")
            head += chunk
        status = int(head.split(b"\r\n", 1)[0].split()[1])
    except (OSError, IndexError, ValueError):
        if sock is not None:
            sock.close()
        return None
    return sock, status


def live_connection_closed(sock: socket.socket, seconds: float) -> bool:
    """True when the app closes the connection within `seconds` (SI-26): a close it sends, or a reset, both
    stop the flow of that browser's data; a socket still open at the deadline has not closed."""
    sock.setblocking(False)
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            if sock.recv(65536) == b"":
                return True  # the app closed it
            continue  # data is arriving: read on at once, so a big first answer cannot starve the deadline
        except (BlockingIOError, ssl.SSLWantReadError):
            pass  # nothing to read now (a TLS socket says SSLWantReadError); whether the connection is closed is what matters
        except OSError:
            return True  # reset: no more data flows either way
        time.sleep(0.1)
    return False


def check_headers(report: Report, reply: Reply, where: str, needs_no_store: bool) -> None:
    csp = reply.header("Content-Security-Policy") or ""
    report.add("SI-13", f"{where}: CSP with frame-ancestors 'none'", "frame-ancestors 'none'" in csp,
               "missing" if not csp else ("" if "frame-ancestors 'none'" in csp else csp[:80]))
    directives = {d.strip().split(" ", 1)[0].lower(): d for d in csp.split(";") if d.strip()}
    script_src = directives.get("script-src") or directives.get("default-src") or ""
    report.add("SI-13", f"{where}: no unsafe-inline script", "'unsafe-inline'" not in script_src)
    report.add("SI-13", f"{where}: nosniff", (reply.header("X-Content-Type-Options") or "").lower() == "nosniff")
    report.add("SI-13", f"{where}: Referrer-Policy no-referrer",
               (reply.header("Referrer-Policy") or "").lower() == "no-referrer", reply.header("Referrer-Policy") or "")
    if needs_no_store:
        report.add("SI-13", f"{where}: Cache-Control no-store", "no-store" in (reply.header("Cache-Control") or ""),
                   reply.header("Cache-Control") or "missing")


def run(app: App, protected: str, password: str | None, signin: str = "/api/signin",
        signout: str = "/api/signout", write_path: str | None = None, page: str = "/",
        lockout_tries: int = 6, body_cap: int = 1024 * 1024, door_key: str | None = None,
        live_path: str | None = None, live_close_seconds: float = LIVE_CLOSE_SECONDS) -> Report:
    report = Report()
    write = write_path or signout

    # SI-1: a forwarded request, a foreign Host, or an identity header never makes a stranger the local user.
    for name in FORWARDING_HEADERS:
        r = app.request("GET", protected, {name: FORWARDING_VALUES.get(name, STRANGER)})
        report.add("SI-1", f"request with {name} is not the local user", refused(r.status), f"got {r.status}")
    r = app.request("GET", protected, {"Host": f"evil.example:{app.port}"})
    report.add("SI-1", "foreign Host is not the local user", refused(r.status), f"got {r.status}")
    for name in IDENTITY_HEADERS:
        r = app.request("GET", protected, app.stranger({name: "admin@example.com"}))
        report.add("SI-14", f"{name} from an untrusted sender grants nothing", refused(r.status),
                   f"got {r.status}")

    # SI-11 and SI-13 on what a stranger sees.
    r = app.request("GET", protected, app.stranger())
    is_json = (r.header("Content-Type") or "").startswith("application/json")
    try:
        has_error = is_json and "error" in json.loads(r.body or b"{}")
    except ValueError:
        has_error = False
    if password is not None:
        report.add("SI-11", "stranger on an API path gets 401 JSON error", r.status == 401 and has_error,
                   f"got {r.status} {r.header('Content-Type')}")
    else:
        report.add("SI-3", "no password: stranger gets 401/403", r.status in (401, 403), f"got {r.status}")
    check_headers(report, r, "API refusal", needs_no_store=True)
    owner_page = app.request("GET", page)
    check_headers(report, owner_page, f"local user GET {page}", needs_no_store=False)

    # SI-12 as the local user (another site can drive their browser too), on the sign-in post and on a write. The
    # rule names each code, so a blanket 401 or 400 does not pass: an app that answers those has not checked.
    # The body is {} so an app that skips the check answers 400 and no wrong password is counted (SI-7).
    body = b"{}"
    for path in dict.fromkeys((signin, write)):
        r = app.request("POST", path, {"Content-Type": "application/x-www-form-urlencoded", "Origin": app.origin},
                        body)
        report.add("SI-12", f"{path}: form-encoded POST gets 415", r.status == 415, f"got {r.status}")
        r = app.request("POST", path, {"Content-Type": "application/json", "Origin": "https://evil.example"}, body)
        report.add("SI-12", f"{path}: foreign Origin gets 403", r.status == 403, f"got {r.status}")
        r = app.request("POST", path, {"Content-Type": "application/json", "Sec-Fetch-Site": "cross-site"}, body)
        report.add("SI-12", f"{path}: Sec-Fetch-Site cross-site gets 403", r.status == 403, f"got {r.status}")
        r = app.request("POST", path, {"Content-Type": "application/json", "Transfer-Encoding": "chunked"},
                        b"2\r\n{}\r\n0\r\n\r\n")
        report.add("SI-12", f"{path}: no Content-Length gets 411", r.status == 411, f"got {r.status}")
        big = b'{"x":"' + b"a" * body_cap + b'"}'
        try:
            r = app.request("POST", path, {"Content-Type": "application/json", "Origin": app.origin}, big)
            report.add("SI-12", f"{path}: body over {body_cap} bytes gets 413", r.status == 413, f"got {r.status}")
        except (ConnectionError, http.client.HTTPException, OSError) as exc:  # closed mid-send is a refusal too
            report.add("SI-12", f"{path}: body over {body_cap} bytes refused", True,
                       f"connection closed: {type(exc).__name__}")

    # SI-14 way 3, when asked: this check plays the door from 127.0.0.1.
    if door_key:
        who = {"X-Auth-Request-Email": "person@example.com"}
        r = app.request("GET", protected, app.stranger({**who, DOOR_KEY_HEADER: door_key}))
        report.add("SI-14", "the door's key and identity open the app", r.status == 200, f"got {r.status}")
        r = app.request("GET", protected, app.stranger(who))
        report.add("SI-14", "identity from 127.0.0.1 without the door's key grants nothing", refused(r.status),
                   f"got {r.status}")
        r = app.request("GET", protected, app.stranger({**who, DOOR_KEY_HEADER: "x" * len(door_key)}))
        report.add("SI-14", "a wrong door key grants nothing", refused(r.status), f"got {r.status}")
        r = app.request("GET", protected, app.stranger({"X-Forwarded-Email": "person@example.com",
                                                        DOOR_KEY_HEADER: door_key}))
        report.add("SI-14", "only the named identity headers count", refused(r.status), f"got {r.status}")
    else:
        report.skip("SI-14", "the door's key opens the app", "needs --door-key-env on an app set up for the door")

    if password is None:
        for rule, name in (("SI-9", "session cookie flags"), ("SI-8", "session token length"),
                           ("SI-10", "sign-out ends the session"), ("SI-7", "guess limit"),
                           ("SI-17", "password never echoed"),
                           ("SI-26", "a live connection closes when the sign-in ends")):
            report.skip(rule, name, "needs --password-env with a password set on the app")
        return report

    # Sign in as a stranger, over plain HTTP and as if behind HTTPS.
    r = app.post_json(signin, {"password": password}, app.stranger())
    cookies = r.headers.get("set-cookie", [])
    report.add("SI-9", "right password signs in", r.status == 200 and bool(cookies), f"got {r.status}")
    report.add("SI-17", "password never echoed", password.encode() not in r.body)
    if r.status == 200 and cookies:
        for each in cookies:  # every cookie the sign-in sets carries the flags, not only the first
            cname, _, cattrs = cookie_parts(each)
            report.add("SI-9", f"{cname}: HttpOnly", "httponly" in cattrs)
            report.add("SI-9", f"{cname}: SameSite=Strict", cattrs.get("samesite", "").lower() == "strict",
                       cattrs.get("samesite", ""))
            report.add("SI-9", f"{cname}: Path=/", cattrs.get("path") == "/", cattrs.get("path", "missing"))
            age = cattrs.get("max-age", "")
            report.add("SI-9", f"{cname}: Max-Age at most {MAX_SESSION_SECONDS}s",
                       age.isdigit() and 0 < int(age) <= MAX_SESSION_SECONDS, age or "missing")
        name, value, attrs = cookie_parts(cookies[0])
        report.add("SI-8", "token of at least 256 bits", token_bits(value) >= 256,
                   f"{len(value)} characters, at most {token_bits(value)} bits")
        jar = f"{name}={value}"
        r = app.request("GET", protected, app.stranger({"Cookie": jar}))
        report.add("SI-9", "session cookie opens the API", r.status == 200, f"got {r.status}")
        # SI-26: open the live connection now, so the sign-out below ends the sign-in under which it opened.
        live = open_live(app, live_path, jar) if live_path else None
        again = app.post_json(signin, {"password": password}, app.stranger())
        new_values = [cookie_parts(c)[1] for c in again.headers.get("set-cookie", [])]
        report.add("SI-8", "new token at each sign-in", bool(new_values) and value not in new_values)
        # SI-26, before the sign-out: the path must still be open while signed in, or there is no live
        # connection to watch close and nothing is tested.
        was_live = live is not None and live[1] == 200 and not live_connection_closed(live[0], 1)
        out = app.post_json(signout, {}, app.stranger({"Cookie": jar}))
        report.add("SI-10", "sign-out answers 200", out.status == 200, f"got {out.status}")
        cleared = [cookie_parts(c) for c in out.headers.get("set-cookie", [])]
        report.add("SI-10", "sign-out clears the cookie",
                   any(n == name and (v == "" or a.get("max-age") == "0") for n, v, a in cleared),
                   "no clearing Set-Cookie" if not cleared else "")
        r = app.request("GET", protected, app.stranger({"Cookie": jar}))
        report.add("SI-10", "old cookie refused after sign-out", refused(r.status), f"got {r.status}")
        if live_path is not None:
            try:
                if live is None or live[1] != 200:
                    report.add("SI-26", f"{live_path}: opens under the sign-in", False,
                               "refused or no answer" if live is None else f"got {live[1]}")
                elif not was_live:
                    report.add("SI-26", f"{live_path}: stays open while signed in", False,
                               "the path did not stay open while signed in, so nothing was tested")
                else:
                    closed = live_connection_closed(live[0], live_close_seconds)
                    report.add("SI-26", f"{live_path}: closes within {live_close_seconds:g}s of sign-out", closed,
                               "" if closed else f"still open {live_close_seconds:g}s after the sign-out")
            finally:
                if live is not None:
                    live[0].close()
    if password is not None and live_path is None:
        report.skip("SI-26", "a live connection closes when the sign-in ends",
                    "needs --live-path with the path of a live connection (a stream that stays open)")
    secure = app.post_json(signin, {"password": password},
                           app.stranger({"X-Forwarded-Proto": "https", "Origin": f"https://{app.hostport}"}))
    attrs = cookie_parts(secure.headers.get("set-cookie", ["x=y"])[0])[2]
    report.add("SI-9", "Secure behind HTTPS", secure.status == 200 and "secure" in attrs, f"got {secure.status}")

    # Guess limit last: it locks sign-in.
    # Each try from a different forwarded address: a limit keyed on a header the sender writes would never trip.
    statuses = [app.post_json(signin, {"password": WRONG}, app.stranger(ip=f"203.0.113.{20 + i}")).status
                for i in range(lockout_tries)]
    report.add("SI-7", f"429 within {lockout_tries} wrong passwords", 429 in statuses, ",".join(map(str, statuses)))
    report.add("SI-7", "wrong password is 401 before the limit", statuses[0] == 401, f"first {statuses[0]}")
    return report


def check_parallel_guesses(app: App, signin: str = "/api/signin", tries: int = 12, limit: int = 5) -> Report:
    """SI-7 under parallel guesses, on a FRESH instance (nothing guessed in the last hour): at most `limit` of
    `tries` wrong passwords sent at once may be checked (401); the rest must be 429. Separate from run() because
    run() has already used up the minute's tries."""
    from concurrent.futures import ThreadPoolExecutor
    report = Report()
    with ThreadPoolExecutor(max_workers=tries) as pool:
        statuses = list(pool.map(lambda i: app.post_json(signin, {"password": WRONG},
                                                          app.stranger(ip=f"203.0.113.{60 + i}")).status,
                                 range(tries)))
    checked = statuses.count(401)
    report.add("SI-7", f"at most {limit} of {tries} parallel wrong passwords checked", checked <= limit and 429 in statuses,
               ",".join(map(str, sorted(statuses))))
    return report


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--base", required=True, help="http://127.0.0.1:<port> of a throwaway instance")
    ap.add_argument("--protected", required=True, help="an API path only the local user or a signed-in person may GET")
    ap.add_argument("--password-env", help="environment variable holding the page password set on the app")
    ap.add_argument("--signin", default="/api/signin")
    ap.add_argument("--signout", default="/api/signout")
    ap.add_argument("--write-path", help="a POST path that changes something (default: the sign-out path)")
    ap.add_argument("--page", default="/")
    ap.add_argument("--body-cap", type=int, default=1024 * 1024,
                    help="the app's POST body cap in bytes (default 1 MiB; the rules allow up to 2 MiB)")
    ap.add_argument("--door-key-env", help="environment variable holding the key the app expects from the door")
    ap.add_argument("--live-path",
                    help="a path that holds a connection open (a server-sent event stream or a held-open "
                         f"response): the check signs in, opens it, signs out in another request, and the "
                         f"connection must close within {LIVE_CLOSE_SECONDS} seconds (SI-26)")
    ap.add_argument("--parallel-guesses", action="store_true",
                    help="only the SI-7 parallel-guess check, on a fresh instance (no wrong guesses in the last hour)")
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args(argv)
    password = None
    if args.password_env:
        password = os.environ.get(args.password_env)
        if not password:
            print("the variable named by --password-env is empty or unset", file=sys.stderr)
            return 2
    door_key = None
    if args.door_key_env:
        door_key = os.environ.get(args.door_key_env)
        if not door_key:
            print("the variable named by --door-key-env is empty or unset", file=sys.stderr)
            return 2
    try:
        app = App(args.base)
    except ValueError as exc:
        print(exc, file=sys.stderr)
        return 2
    if args.parallel_guesses:
        report = check_parallel_guesses(app, args.signin)
    else:
        report = run(app, args.protected, password, args.signin, args.signout, args.write_path, args.page,
                     body_cap=args.body_cap, door_key=door_key, live_path=args.live_path)
    if args.json:
        print(json.dumps([r.__dict__ for r in report.results], indent=1))
    else:
        print(report.text())
    return 1 if report.failed else 0


if __name__ == "__main__":
    sys.exit(main())
