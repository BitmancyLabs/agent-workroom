"""`workroom service`, for real: installed as a systemd user service, judged from outside, then taken out.

    python3 tests/install/service_live.py target/debug/workroom

It needs this user's systemd manager. Without one it says NOT RUN and passes, unless WORKROOM_SERVICE_TEST=required
(as CI sets it). The service has a name of its own, a data folder, a settings file and a port of their own, so a
Workroom service this user already has is never touched."""
import json
import os
import pathlib
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[2]
FAKE = ROOT / "crates" / "workroom" / "tests" / "fake_claude.py"


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def manager_answers():
    if not os.environ.get("XDG_RUNTIME_DIR") or not shutil.which("systemctl"):
        return False
    r = subprocess.run(["systemctl", "--user", "is-system-running"], capture_output=True, text=True, timeout=15)
    return r.stdout.strip() in ("running", "degraded", "starting")


def seen(name, before, after):
    """What a failed line about the process saw, so that one failure says why: both numbers, how systemd has the
    service, and the end of its journal."""
    def out(*words):
        r = subprocess.run(words, capture_output=True, text=True, timeout=30)
        return (r.stdout + r.stderr).strip()
    unit = f"{name}.service"
    state = out("systemctl", "--user", "show", "-p", "ActiveState,SubState,Result,NRestarts", unit).replace("\n", ", ")
    return (f"  MainPID was {before!r}, is {after!r}; {state}\n  its journal, the last 40 lines:\n"
            + out("journalctl", "--user", "-u", unit, "-n", "40", "--no-pager"))


def main():
    program =pathlib.Path(sys.argv[1]).resolve()
    if not manager_answers():
        print("service_live: NOT RUN, there is no systemd user manager here")
        if os.environ.get("WORKROOM_SERVICE_TEST") == "required":
            print("service_live: it is required here (WORKROOM_SERVICE_TEST=required)", file=sys.stderr)
            return 1
        return 0
    name = f"workroom-test-{os.getpid()}"
    # Not under /tmp, which an agent's sandbox replaces.
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="workroom-service-", dir="/var/tmp"))
    port = free_port()
    env = dict(
        os.environ,
        WORKROOM_HOME=str(tmp / "data"),
        WORKROOM_CONFIG=str(tmp / "config.toml"),
        WORKROOM_PORT=str(port),
        WORKROOM_AGENT_PROGRAM=str(FAKE),
        WORKROOM_AGENT_LOGIN_FILE="none",
        WORKROOM_AGENT_EGRESS="",
    )
    unit_file = pathlib.Path(os.environ.get("XDG_CONFIG_HOME") or pathlib.Path.home() / ".config") / "systemd" / "user" / f"{name}.service"
    failures = []

    def run(*words, ok=True):
        r = subprocess.run([str(program), "service", *words, "--name", name], env=env, capture_output=True, text=True, timeout=90)
        if ok is not None and (r.returncode == 0) != ok:
            failures.append(f"service {' '.join(words)} ended with {r.returncode}:\n{r.stdout}{r.stderr}")
        return r

    def main_pid():
        r = subprocess.run(["systemctl", "--user", "show", "-p", "MainPID", "--value", f"{name}.service"], capture_output=True, text=True)
        return r.stdout.strip()

    def page_answers():
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=1):
                return True
        except OSError:
            return False

    try:
        dry = run("install", "--dry-run")
        if f"Environment=\"WORKROOM_PORT={port}\"" not in dry.stdout or unit_file.exists():
            failures.append(f"a dry run shows the unit and writes nothing:\n{dry.stdout}")
        # Listening on the network with no page password: the one-time link would go to the journal, so it refuses.
        bare = subprocess.run([str(program), "service", "install", "--name", name], env=dict(env, WORKROOM_HOST="0.0.0.0"),
                              capture_output=True, text=True, timeout=90)
        if bare.returncode == 0 or "no page password yet" not in bare.stderr or unit_file.exists():
            failures.append(f"install on 0.0.0.0 with no password is refused:\n{bare.stdout}{bare.stderr}")
        r = run("install")
        text = unit_file.read_text() if unit_file.exists() else ""
        if f"ExecStart=\"{program}\" start" not in text or f"Environment=\"WORKROOM_HOME={tmp / 'data'}\"" not in text:
            failures.append(f"the unit runs this program with the settings it was installed with:\n{text}")
        if f"runs as the service {name}.service, at http://127.0.0.1:{port}/" not in r.stdout:
            failures.append(f"install says where the page is:\n{r.stdout}{r.stderr}")
        if "cargo target folder" not in r.stdout:
            failures.append(f"install of a cargo build says the next build replaces it:\n{r.stdout}")
        status = run("status")
        if "active, enabled" not in status.stdout or f"127.0.0.1:{port}" not in status.stdout:
            failures.append(f"status says it runs, and where:\n{status.stdout}")
        # A crash: systemd starts it again by itself.
        before = main_pid()
        os.kill(int(before), 9)
        deadline = time.time() + 20
        while time.time() < deadline and not (main_pid() not in ("", "0", before) and page_answers()):
            time.sleep(0.3)
        after, answers = main_pid(), page_answers()
        if after in ("", "0", before) or not answers:
            failures.append(f"after a kill the service did not come back (the page answers: {answers})\n{seen(name, before, after)}")
        # Installed again, it keeps the same unit and restarts.
        again = run("install")
        if "Kept" not in again.stdout:
            failures.append(f"installed again with nothing changed, the unit file is kept:\n{again.stdout}")

        # What a restart waits for, asked of the Workroom that runs.
        def api(method, path, body=None):
            req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", method=method, headers={"content-type": "application/json"},
                                         data=None if method == "GET" else json.dumps(body or {}).encode())
            with urllib.request.urlopen(req, timeout=30) as r:
                return json.loads(r.read())

        def until(there, what, secs=60):
            end = time.time() + secs
            while time.time() < end:
                try:
                    got = there()
                    if got:
                        return got
                except OSError:
                    pass  # it starts again
                time.sleep(0.1)
            failures.append(f"never: {what}")
            return None

        def turns(task, want, secs=60):
            end = time.time() + secs
            got = None
            while time.time() < end:
                try:
                    got = [t["state"] for t in api("GET", f"/api/tasks/{task}")["turns"]]
                    if got == want:
                        break
                except OSError:
                    pass  # it starts again
                time.sleep(0.2)
            return got

        api("POST", "/api/consent", {"hash": api("GET", "/api/consent")["hash"]})
        repo = tmp / "repo"
        repo.mkdir()
        for words in (["init", "-q", "-b", "main"], ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "--allow-empty", "-m", "first"]):
            subprocess.run(["git", "-C", str(repo), *words], check=True, capture_output=True)
        project = api("POST", "/api/projects", {"path": str(repo)})["id"]
        # A restart waits for a check that runs. The check stands still until the restart is waiting for it, so nothing
        # here leans on how fast this machine is.
        gate = "touch at-gate; until test -e go; do sleep 0.05; done; rm at-gate go"
        api("POST", f"/api/projects/{project}/check-command", {"command": f"{gate}; echo checked"})
        checked = api("POST", "/api/tasks", {"project_id": project, "title": "Checked", "prompt": "writenow a.txt a\nsay wrote", "mode": "accept-edits"})["id"]
        api("POST", f"/api/tasks/{checked}/start")
        turns(checked, ["done"])
        at_gate = until(lambda: list((tmp / "data" / "checks").glob("c*/work/at-gate")), "the check to run after the turn")
        first = (api("GET", f"/api/tasks/{checked}")["check"] or {}).get("id")
        before = main_pid()
        said = []
        asked = threading.Thread(target=lambda: said.append(run("restart")))
        asked.start()
        waits = until(lambda: api("GET", "/api/restart")["waiting"], "the restart to wait")
        if not waits or [(w["task"], w["waited"]) for w in waits["at_work"]] != [(checked, True)] or main_pid() != before:
            failures.append(f"service restart waits for the check that runs, and nothing is restarted meanwhile: {waits}")
        if at_gate:
            (at_gate[0].parent / "go").write_text("")
        asked.join(120)
        r, after = (said or [None])[0], main_pid()
        if r is None or f"Waiting for #{checked} Checked (the project's check runs)" not in r.stdout or after in ("", "0", before):
            failures.append(f"service restart says what it waits for, and systemd has started the program anew once the check ended:\n{r and r.stdout}{r and r.stderr}{seen(name, before, after)}")
        check = until(lambda: (api("GET", f"/api/tasks/{checked}")["check"] or {}).get("state") == "passed" and api("GET", f"/api/tasks/{checked}")["check"], "the check to have passed")
        if not check or check.get("id") != first:
            failures.append(f"the check that was waited for passed, and was not run again: first {first}, now {check}")
        api("POST", f"/api/projects/{project}/check-command", {"command": ""})

        # It does not wait for a turn: one that runs is cut, and goes on by itself in the new program. So with --now.
        for words in ([], ["--now"]):
            ends = ["interrupted", "done"]
            task = api("POST", "/api/tasks", {"project_id": project, "title": "At work", "prompt": "sleepfirst 80\nsay done"})["id"]
            api("POST", f"/api/tasks/{task}/start")
            turns(task, ["running"])
            time.sleep(2)  # its agent has begun
            before = main_pid()
            r = run("restart", *words)
            after = main_pid()
            if "Waiting for #" in r.stdout or after in ("", "0", before):
                failures.append(f"service restart {words} waits for no turn, and systemd has started the program anew:\n{r.stdout}{r.stderr}{seen(name, before, after)}")
            got = turns(task, ends)
            if got != ends:
                failures.append(f"after service restart {words} the turns are {ends}: {got}")
        run("stop")
        stopped = run("status", ok=False)
        if "inactive" not in stopped.stdout or "nothing answers" not in stopped.stdout:
            failures.append(f"status of a stopped service:\n{stopped.stdout}")
        run("uninstall")
        if unit_file.exists():
            failures.append("uninstall leaves the unit file")
        if not (tmp / "data").is_dir():
            failures.append("uninstall took the data folder")
        gone = run("status", ok=False)
        if "There is no service" not in gone.stdout:
            failures.append(f"status after uninstall:\n{gone.stdout}")
    finally:
        subprocess.run(["systemctl", "--user", "disable", "--now", f"{name}.service"], capture_output=True)
        unit_file.unlink(missing_ok=True)
        subprocess.run(["systemctl", "--user", "daemon-reload"], capture_output=True)
        subprocess.run(["systemctl", "--user", "reset-failed", f"{name}.service"], capture_output=True)
        shutil.rmtree(tmp, ignore_errors=True)
    for f in failures:
        print(f"service_live: FAIL {f}", file=sys.stderr)
    if not failures:
        print("service_live: install, status, a crash and its restart, install again, a restart that waits, one that does not, stop, uninstall: all as said")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
