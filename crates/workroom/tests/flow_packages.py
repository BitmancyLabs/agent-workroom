"""The flow check's `packages` part, in a Workroom of its own: `flow.py WORKROOM --only packages` runs it alone.
What the parts share is in flowlib.py."""
import base64
import hashlib
import json
import zipfile
from flowlib import answer_all, check, git, idle, new_repo, rested, says, step_yaml, workflow_yaml, Workroom


def wheel(folder):
    """A package of one module, as a built wheel file in `folder`; its sha256."""
    name = "demo_pkg-0.1-py3-none-any.whl"
    files = {
        "demo_pkg/__init__.py": "WHO = 'demo-pkg'\n",
        "demo_pkg-0.1.dist-info/METADATA": "Metadata-Version: 2.1\nName: demo-pkg\nVersion: 0.1\n",
        "demo_pkg-0.1.dist-info/WHEEL": "Wheel-Version: 1.0\nGenerator: hand\nRoot-Is-Purelib: true\nTag: py3-none-any\n",
    }
    record = []
    for path, text in files.items():
        digest = base64.urlsafe_b64encode(hashlib.sha256(text.encode()).digest()).rstrip(b"=").decode()
        record.append(f"{path},sha256={digest},{len(text.encode())}")
    record.append("demo_pkg-0.1.dist-info/RECORD,,")
    files["demo_pkg-0.1.dist-info/RECORD"] = "\n".join(record) + "\n"
    with zipfile.ZipFile(folder / name, "w") as z:
        for path, text in files.items():
            z.writestr(path, text)
    return hashlib.sha256((folder / name).read_bytes()).hexdigest()


# seconds: 25
def packages(base, others):
    """A project whose list pins Python packages: the person is told once, when a task starts, that agents cannot
    download them, and where the button is; the button downloads exactly what the list pins, hash-checked, for the
    sandbox's Python, into Workroom's folder; and from then on the project's agents, checks and workflows' commands
    find them there, with pip told not to ask the index the sandbox cannot reach, so the project's own install works
    as written."""
    # A newer Python on this computer, where uv keeps them, for the project that asks for one.
    pythons = base / "uv-pythons"
    fake = pythons / "cpython-3.99.1-linux-x86_64-gnu" / "bin"; fake.mkdir(parents=True)
    (fake / "python3").write_text("#!/bin/sh\necho Python 3.99.1\n"); (fake / "python3").chmod(0o755)
    h = Workroom(base / "h-packages", extra_env={"UV_PYTHON_INSTALL_DIR": str(pythons)}).start(); others.append(h)
    index = base / "packages-index"; index.mkdir()
    sha = wheel(index)
    repo = new_repo(base / "repo-packages")
    # Its list names the index it is downloaded from: a folder here, so the check needs no network of its own.
    (repo / "requirements-ci.txt").write_text(
        f"--find-links {index}\n--no-index\ndemo-pkg==0.1 --hash=sha256:{sha}\n")
    # Its build tool is one the list pins already, written with a comma inside its version.
    (repo / "pyproject.toml").write_text('[project]\nname = "x"\n\n[build-system]\nrequires = ["Demo_Pkg >=0.1,<1"]\n')
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "pinned packages")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    seen = h.ok("GET", f"/api/projects/{p}/packages")
    check(seen["lists"] == ["requirements-ci.txt"] and seen["downloaded"] is None and seen["index"] is False
          and seen["named"] == [{"list": "requirements-ci.txt", "packages": [{"name": "demo-pkg", "version": "0.1"}]}]
          and seen["python"]["version"].startswith("3.") and seen["gap"] is None and seen["failed"] is None,
          "a project's list of Python packages is found, with the packages it names and the Python they would be "
          "downloaded for, and nothing downloaded yet", json.dumps(seen))

    first = h.new_task(p, "argv", title="Before", start=True)
    v1 = h.wait(first, idle)
    said = [e["data"] for e in v1["events"] if e["kind"] == "note" and e["data"].get("packages")]
    told1 = [x for x in says(v1) if x.startswith("args: ")][-1]
    check(len(said) == 1 and "requirements-ci.txt" in said[0]["text"] and "Download packages" in said[0]["text"]
          and "downloaded in" not in told1,
          "when a task starts, the person is told its project's packages cannot be downloaded by agents, and where the "
          "button is", json.dumps([said, told1[-400:]])[:1200])

    got = h.ok("POST", f"/api/projects/{p}/packages")
    rec = [e["detail"] for e in h.entries("project.packages")]
    folder = h.home.with_name(h.home.name + "-packages") / f"p{p}" / "python"
    check(got["downloaded"]["count"] == 1 and (folder / "demo_pkg-0.1-py3-none-any.whl").is_file()
          and got["downloaded"]["about"]["lists"] == ["requirements-ci.txt"] and got["downloaded"]["about"]["left_out"] == []
          and len(rec) == 1 and rec[0]["ok"] is True and rec[0]["count"] == 1,
          "the button downloads what the list pins into Workroom's folder for the project, in the record, with no "
          "build tool left out when the list pins it already",
          json.dumps([got, rec])[:1200])

    # A list whose hash is wrong downloads nothing and keeps what was there.
    (repo / "requirements-ci.txt").write_text(
        f"--find-links {index}\n--no-index\ndemo-pkg==0.1 --hash=sha256:{'0' * 64}\n")
    st, bad = h.call("POST", f"/api/projects/{p}/packages")
    failed = h.ok("GET", f"/api/projects/{p}/packages")["failed"] or {}
    check(st == 502 and "demo-pkg 0.1: the file for Python" in json.dumps(bad) and "sha256" not in json.dumps(bad)
          and "demo-pkg 0.1: the file for Python" in failed.get("said", "") and "sha256" in failed.get("details", "")
          and (folder / "demo_pkg-0.1-py3-none-any.whl").is_file()
          and h.entries("project.packages")[-1]["detail"]["ok"] is False,
          "a package whose hash is not the list's is refused in one plain sentence, what pip printed is kept behind "
          "it, and the folder keeps the last download", json.dumps([bad, failed])[:900])
    git(repo, "checkout", "--", "requirements-ci.txt")
    again = h.ok("POST", f"/api/projects/{p}/packages")
    check(again["failed"] is None, "a download that works clears the last failure", json.dumps(again)[:400])

    second = h.new_task(p, "env PIP_FIND_LINKS\nenv PIP_NO_INDEX\nbash ls \"$PIP_FIND_LINKS\" && python3 -m pip download "
                        "--no-deps -q -d $TMPDIR/got demo-pkg==0.1 && ls $TMPDIR/got\nargv", title="After", start=True)
    v2 = answer_all(h, second)
    out = "\n".join(says(v2)) + "\n".join(e["data"].get("text", "") for e in v2["events"] if e["kind"] == "tool_result")
    told2 = [x for x in says(v2) if x.startswith("args: ")][-1]
    again = [e for e in v2["events"] if e["kind"] == "note" and e["data"].get("packages")]
    check(f"PIP_FIND_LINKS={folder}" in out and "PIP_NO_INDEX=1" in out and out.count("demo_pkg-0.1-py3-none-any.whl") >= 2
          and f"downloaded in {folder}" in told2 and "cannot reach" in told2 and again == [],
          "the agent's sandbox shows the downloaded packages, read-only, pip finds them there without asking the "
          "index, the agent is told where they are, and the person is not told again", out[-1500:])

    # The check finds them too, with no network.
    h.ok("POST", f"/api/projects/{p}/check-command",
         {"command": "python3 -m pip download --no-deps -q -d /tmp/got demo-pkg==0.1 && ls /tmp/got"})
    third = h.new_task(p, "writenow note.txt hi", title="Checked", mode="accept-edits", start=True)
    checks = lambda v: [e["data"] for e in v["events"] if e["kind"] == "check" and e["data"]["state"] != "running"]
    v3 = h.wait(third, lambda v: idle(v) and checks(v), secs=90)
    last = checks(v3)[-1]
    check(last["state"] == "passed" and "demo_pkg-0.1-py3-none-any.whl" in last.get("output", ""),
          "the project's check installs from the downloaded packages with no network", json.dumps(last)[:900])

    # A workflow's command finds them as the check does; what the command sets itself is what it runs with.
    install = "python3 -m pip install --no-deps -q --target /tmp/got demo-pkg==0.1 && ls /tmp/got && env"
    command = lambda *run: "run_command: { run: %s, timeout: 60 }" % json.dumps(run)
    h.ok("POST", "/api/orgs/default/workflows", {"text": workflow_yaml("pip", "todo",
        step_yaml("todo", "To do", "backlog"),
        step_yaml("install", "Installing", "active", on={"enter": [command("sh", "-c", install)]}, outcomes={"ok": "own", "failed": "bad"}),
        step_yaml("own", "Its own", "active", on={"enter": [command("env", "PIP_FIND_LINKS=/mine", "PIP_NO_INDEX=0", "env")]},
                  outcomes={"ok": "good", "failed": "bad"}),
        step_yaml("good", "Good", "done"),
        step_yaml("bad", "Bad", "stopped"))})

    def commands(project, step):
        """Put a new task into `step`; the step it ends in, and the output and environment of each command it ran."""
        t = h.new_task(project, "say hi", title=f"From {step}", workflow="pip")
        h.move(t, step)
        v = h.wait(t, lambda v: rested(v) and (v["workflow"]["step"]["final"] or v["workflow"]["waiting"]), secs=90)
        outs = [e["data"].get("output", "") for e in v["events"] if e["kind"] == "workflow"
                and e["data"]["action"] == "run_command" and e["data"]["result"] != "running"]
        return v["task"]["step"], outs, [dict(x.split("=", 1) for x in o.splitlines() if "=" in x) for o in outs]

    ended, outs, envs = commands(p, "install")
    check(ended == "good" and "demo_pkg" in outs[0].split()
          and [envs[0].get(k) for k in ("PIP_FIND_LINKS", "UV_FIND_LINKS", "PIP_NO_INDEX", "UV_OFFLINE")] == [str(folder), str(folder), "1", "1"],
          "a workflow's command installs a downloaded package with no network", json.dumps([ended, outs])[:1200])
    check(len(envs) == 2 and envs[1].get("PIP_FIND_LINKS") == "/mine" and envs[1].get("PIP_NO_INDEX") == "0"
          and envs[1].get("UV_FIND_LINKS") == str(folder),
          "a value a workflow's command sets itself is the one it runs with", json.dumps(outs[1:])[:900])
    bare = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-packages-none"))})["id"]
    ended, outs, envs = commands(bare, "own")
    check(ended == "good" and sorted(k for k in envs[0] if k.startswith(("PIP_", "UV_"))) == ["PIP_FIND_LINKS", "PIP_NO_INDEX"]
          and str(folder.parent.parent) not in outs[0],
          "a command of a project with no downloaded packages is told of none", json.dumps([ended, outs])[:900])

    # A project that asks for a newer Python than agents have: refused before anything is downloaded, in plain words,
    # with the newer Python this computer has, which the settings can show to agents.
    newer = repo.parent / "repo-packages-newer"
    git(repo.parent, "clone", "-q", str(repo), str(newer))
    (newer / "pyproject.toml").write_text('[project]\nname = "x"\nrequires-python = ">=3.99"\n')
    git(newer, "add", "-A"); git(newer, "commit", "-q", "-m", "newer python")
    q = h.ok("POST", "/api/projects", {"path": str(newer)})["id"]
    seen = h.ok("GET", f"/api/projects/{q}/packages")
    st, no = h.call("POST", f"/api/projects/{q}/packages")
    gap = seen["gap"] or {}
    check(st == 409 and "Python 3.99 or newer" in json.dumps(no) and "would not fit" in json.dumps(no)
          and gap.get("needs") == "3.99" and (gap.get("found") or {}).get("version") == "3.99.1"
          and not (h.home.with_name(h.home.name + "-packages") / f"p{q}").exists(),
          "a project asking for a newer Python than agents have is refused before downloading, saying which newer "
          "Python this computer has", json.dumps([seen, no])[:1200])
    h.ok("POST", f"/api/projects/{q}/settings", {"key": "agent.tools", "value": gap["found"]["folder"]})
    seen = h.ok("GET", f"/api/projects/{q}/packages")
    check(seen["gap"] is None and seen["python"]["version"] == "3.99.1",
          "once that Python is in the project's tool folders, the packages would be downloaded for it",
          json.dumps(seen)[:900])
