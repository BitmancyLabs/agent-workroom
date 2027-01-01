"""The flow check's `paused_request` part, in a Workroom of its own: `flow.py WORKROOM --only paused_request` runs it alone.
What the parts share is in flowlib.py."""
import json
import pathlib
import signal
import socket
import ssl
import subprocess
from flowlib import check, new_repo, until, Workroom


# fits: crates/workroom/src/api/conn.rs crates/workroom/src/api/http.rs
def paused_request(base, others):
    """Workroom is stopped for a moment and goes on (SIGSTOP, SIGCONT) while a request arrives: it is answered all the same."""
    h = Workroom(base / "h-paused-request", {"WORKROOM_HTTPS": "on"}).start(); others.append(h)
    port = int(h.url.rsplit(":", 1)[1])

    def threads_all(state):  # S: asleep, T: stopped
        said = subprocess.run(["ps", "-L", "-o", "stat=", "-p", str(h.proc.pid)], capture_output=True, text=True, check=True)
        return {one[0] for one in said.stdout.split()} == {state}

    def waits_for_more(s):
        """Has Workroom taken the connection and all that was sent on it, and is every thread asleep, this one's too?"""
        rows = [r.split() for r in pathlib.Path("/proc/net/tcp").read_text().splitlines()[1:]]
        mine = [r for r in rows if [int(a.split(":")[1], 16) for a in r[1:3]] == [port, s.getsockname()[1]]]
        return any(r[9] != "0" and r[4].endswith(":00000000") for r in mine) and threads_all("S")

    def paused_after(first, rest, wrap=lambda s: s):
        """Send `first`, pause Workroom while it waits for more, send `rest`, and give the answer's first line."""
        s = socket.create_connection(("127.0.0.1", port), timeout=30)
        s.sendall(first)
        until(lambda: waits_for_more(s), "Workroom to wait for the rest", every=0.05)
        h.proc.send_signal(signal.SIGSTOP)
        until(lambda: threads_all("T"), "Workroom to stand still", every=0.02)
        h.proc.send_signal(signal.SIGCONT)
        with wrap(s) as s, s.makefile("rb") as answer:
            s.sendall(rest)
            return answer.readline().decode().strip()

    head = f" HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n".encode()
    got = paused_after(b"GET /api/state" + head, b"\r\n")
    check(" 200 " in got, "a request whose head was arriving when Workroom was paused is answered", got)
    body = json.dumps({"path": str(new_repo(base / "repo-paused-request"))}).encode()
    post = b"POST /api/projects" + head + b"Content-Type: application/json\r\nContent-Length: %d\r\n\r\n" % len(body)
    got = paused_after(post + body[:9], body[9:])
    check(" 200 " in got and len(h.ok("GET", "/api/state")["projects"]) == 1, "and one whose body was arriving is done", got)
    got = paused_after(b"", b"GET /api/state" + head + b"\r\n", ssl._create_unverified_context().wrap_socket)
    check(" 200 " in got, "and a browser that had only just connected is still spoken to over HTTPS", got)
