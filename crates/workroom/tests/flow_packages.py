"""The flow check's `packages` part, in a Workroom of its own: `flow.py WORKROOM --only packages` runs it alone.
What the parts share is in flowlib.py."""
import base64
import hashlib
import json
import zipfile
from flowlib import answer_all, check, git, idle, new_repo, says, Workroom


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


def packages(base, others):
    """A project whose list pins Python packages: the person is told once, when a task starts, that agents cannot
    download them, and where the button is; the button downloads exactly what the list pins, hash-checked, for the
    sandbox's Python, into Workroom's folder; and from then on the project's agents and checks find them there, with
    pip told not to ask the index the sandbox cannot reach, so the project's own install works as written."""
    h = Workroom(base / "h-packages").start(); others.append(h)
    index = base / "packages-index"; index.mkdir()
    sha = wheel(index)
    repo = new_repo(base / "repo-packages")
    # Its list names the index it is downloaded from: a folder here, so the check needs no network of its own.
    (repo / "requirements-ci.txt").write_text(
        f"--find-links {index}\n--no-index\ndemo-pkg==0.1 --hash=sha256:{sha}\n")
    git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "pinned packages")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]

    seen = h.ok("GET", f"/api/projects/{p}/packages")
    check(seen["lists"] == ["requirements-ci.txt"] and seen["downloaded"] is None and seen["index"] is False,
          "a project's list of Python packages is found, with nothing downloaded yet", json.dumps(seen))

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
          and got["downloaded"]["about"]["lists"] == ["requirements-ci.txt"]
          and len(rec) == 1 and rec[0]["ok"] is True and rec[0]["count"] == 1,
          "the button downloads what the list pins into Workroom's folder for the project, in the record",
          json.dumps([got, rec])[:1200])

    # A list whose hash is wrong downloads nothing and keeps what was there.
    (repo / "requirements-ci.txt").write_text(
        f"--find-links {index}\n--no-index\ndemo-pkg==0.1 --hash=sha256:{'0' * 64}\n")
    st, bad = h.call("POST", f"/api/projects/{p}/packages")
    check(st == 502 and "could not be downloaded" in json.dumps(bad) and (folder / "demo_pkg-0.1-py3-none-any.whl").is_file()
          and h.entries("project.packages")[-1]["detail"]["ok"] is False,
          "a package whose hash is not the list's is refused, and the folder keeps the last download",
          json.dumps(bad)[:600])
    git(repo, "checkout", "--", "requirements-ci.txt")

    second = h.new_task(p, "env PIP_FIND_LINKS\nenv PIP_NO_INDEX\nbash ls \"$PIP_FIND_LINKS\" && python3 -m pip download "
                        "--no-deps -q -d /tmp/got demo-pkg==0.1 && ls /tmp/got\nargv", title="After", start=True)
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
