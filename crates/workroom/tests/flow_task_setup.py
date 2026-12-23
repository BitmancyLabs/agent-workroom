"""The flow check's `task_setup` part, in a Workroom of its own: `flow.py WORKROOM --only task_setup` runs it alone.
What the parts share is in flowlib.py."""
import json, pathlib
from flowlib import check, git, idle, new_repo, record_of, says, until, Workroom


def task_setup(base, others):
    """A project's setup runs on a task's work copy before its agent starts in a new sandbox, in a sandbox of its own
    with no network: what it installs is there for the agent from the first turn, is not run again in the same
    sandbox, and stays out of the commit when the project ignores it. One that fails is said, and the agent starts
    anyway; it runs again before the next turn. Only the person sets it, and the record says so. The agent is told
    what runs around its turns and that Finish delivers the work."""
    home, repo = base / "h-task-setup", new_repo(base / "repo-task-setup")
    (repo / ".gitignore").write_text("deps/\n"); git(repo, "add", "-A"); git(repo, "commit", "-q", "-m", "ignore deps")
    h = Workroom(home).start(); others.append(h)
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    port = h.url.rsplit(":", 1)[1]

    bad = [h.call("POST", f"/api/projects/{project}/setup", b)[0] for b in ({}, {"command": 3}, {"command": "x" * 2001})]
    check(bad == [400, 400, 400], "a setup is one shell command of a bounded length; anything else is refused", str(bad))
    net = f"(python3 -c 'import socket; socket.create_connection((\"127.0.0.1\", {port}), 2)' 2>/dev/null && echo NET-REACHED || echo no-net)"
    signin = "(ls /run/workroom-login >/dev/null 2>&1 && echo SIGN-IN-SEEN || echo no-sign-in)"
    proxy = "(env | grep -qi proxy && echo PROXY-SET || echo no-proxy)"
    gitseen = '( (test -e .git || test -n "$GIT_DIR") && echo GIT-SEEN || echo no-git)'
    links = "mkdir -p deps/real && echo linked > deps/real/x.txt && ln -s real/x.txt deps/link.txt && ln -s /etc/hostname deps/out.txt"
    # It needs bash (pipefail): dash would end at its first words.
    setup = (f"set -o pipefail && mkdir -p deps && echo installed-by-setup > deps/lib.txt && {links} && {net} && {signin} && {proxy} && {gitseen}"
             " && test -d /var/tmp && echo var-tmp-there")
    got = h.ok("POST", f"/api/projects/{project}/setup", {"command": setup})
    set_by = h.entries("project.task_setup")
    check(got["task_setup"] == setup and len(set_by) == 1 and set_by[0]["actor"] == "person",
          "the setup is kept on the project, and the record says the person set it", str(got.get("task_setup")))

    t = h.new_task(project, "cat deps/lib.txt\ncat deps/link.txt\ncat deps/out.txt\nwritenow made.txt by the agent", title="Set up", mode="accept-edits", start=True)
    v = h.wait(t, idle)
    ran = record_of(h, t, "task.setup")
    check(any("cat deps/lib.txt: installed-by-setup" in x for x in says(v)),
          "what the setup installed is in the agent's work copy on its first turn", str(says(v)))
    check(len(ran) == 1 and ran[0]["ok"] is True and ran[0]["command"] == setup and "no-net" in ran[0]["output"]
          and "NET-REACHED" not in ran[0]["output"] and "no-sign-in" in ran[0]["output"] and "var-tmp-there" in ran[0]["output"]
          and "no-proxy" in ran[0]["output"] and "no-git" in ran[0]["output"],
          "the setup ran once, ended with 0, with no network or proxy, no sign-in folder, no git, and a /var/tmp", json.dumps(ran)[:800])
    check(any("cat deps/link.txt: linked" in x for x in says(v)) and any("cat deps/out.txt: could not read" in x for x in says(v))
          and "1 links the setup made" in ran[0]["output"],
          "a link the setup made inside the work copy is kept there for the agent; one that leads out of it is not",
          str(says(v)))
    notes = [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get("setup")]
    check([n["setup"] for n in notes] == ["started", "passed"], "the conversation says it started and how it ended", str(notes))
    files = git(repo, "ls-tree", "-r", "--name-only", v["task"]["branch"])
    wt = pathlib.Path(v["task"]["worktree"])
    check("made.txt" in files and "deps/" not in files and (wt / "deps" / "lib.txt").is_file(),
          "what it installed comes back to the worktree and stays out of the commit, as the project ignores it", files)

    h.prompt(t, "cat deps/lib.txt"); v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= 2)
    check(len(record_of(h, t, "task.setup")) == 1 and any("installed-by-setup" in x for x in says(v)),
          "the next turn in the same sandbox is not set up again, and still has what it installed", str(record_of(h, t, "task.setup")))

    # The agent is told what runs around its turns: the setup, and that Finish delivers the work.
    h.ok("POST", f"/api/projects/{project}/after-finish", {"command": "true"})
    t3 = h.new_task(project, "argv", title="Told", start=True)
    v3 = h.wait(t3, idle)
    told = json.dumps(says(v3))
    check("How this project's work gets done" in told and "runs `true` in the project folder" in told
          and "You do not push" in told and "mkdir -p deps" in told,
          "the agent is told the project's setup and that Finish runs the command after it", told[-800:])

    # A setup that fails: said, and the agent starts without it; it runs again before the next turn.
    h.ok("POST", f"/api/projects/{project}/setup", {"command": "echo the-install-broke; exit 4"})
    t2 = h.new_task(project, "say started anyway", title="Setup fails", start=True)
    v2 = h.wait(t2, idle)
    failed = record_of(h, t2, "task.setup")
    err = [e["data"] for e in v2["events"] if e["kind"] == "note" and e["data"].get("setup") == "failed"]
    check(len(failed) == 1 and failed[0]["ok"] is False and failed[0]["exit_code"] == 4 and "the-install-broke" in failed[0]["output"]
          and err and err[0].get("error") and "the-install-broke" in err[0]["text"] and "started anyway" in says(v2),
          "a setup that fails is said with what it printed, and the agent starts without it", json.dumps([failed, err])[:800])
    h.prompt(t2, "say again"); h.wait(t2, lambda v: idle(v) and len(v["turns"]) >= 2)
    check(len(record_of(h, t2, "task.setup")) == 2, "a setup that failed runs again before the next turn")

    # A stop while the setup runs: it ends at once, nothing half made is kept, and no agent starts.
    h.ok("POST", f"/api/projects/{project}/setup", {"command": "mkdir -p deps && echo half > deps/half.txt && echo begun-it && sleep 100"})
    t4 = h.new_task(project, "say not started", title="Setup stopped", start=True)
    h.wait(t4, lambda v: any(e["kind"] == "note" and e["data"].get("setup") == "started" for e in v["events"]))
    until(lambda: list(home.glob(f"setups/t{t4}/**/half.txt")), "the setup to write its first file")
    h.ok("POST", f"/api/tasks/{t4}/stop", {})
    v4 = h.wait(t4, idle)
    said = [e["data"] for e in v4["events"] if e["kind"] == "note" and e["data"].get("setup") == "stopped"]
    ran = record_of(h, t4, "task.setup")
    check(len(said) == 1 and not said[0].get("error") and "runs again before the next turn" in said[0]["text"] and len(ran) == 1
          and not ran[0]["ok"] and ran[0]["duration_ms"] < 60000 and "not started" not in says(v4)
          and not (pathlib.Path(v4["task"]["worktree"]) / "deps").exists(),
          "a stop ends the setup, nothing it had half made is kept, and no agent starts", json.dumps([said, ran])[:800])
    h.ok("POST", f"/api/projects/{project}/setup", {"command": "test ! -e deps && echo clean"})
    h.prompt(t4, "say here now"); v4 = h.wait(t4, lambda v: idle(v) and len(v["turns"]) >= 2)
    check(record_of(h, t4, "task.setup")[-1]["ok"] and "here now" in says(v4), "the next turn runs the setup again, on a clean copy", str(record_of(h, t4, "task.setup")))

    # Cleared: nothing runs.
    h.ok("POST", f"/api/projects/{project}/setup", {"command": ""})
    t4 = h.new_task(project, "say plain", title="No setup", start=True)
    h.wait(t4, idle)
    check(record_of(h, t4, "task.setup") == [], "with no setup, nothing runs before the agent starts")
