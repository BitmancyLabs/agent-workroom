"""The flow check's `guidance` part, in a Workroom of its own: `flow.py WORKROOM --only guidance` runs it alone.
What the parts share is in flowlib.py."""
import json
from flowlib import answer_all, check, FAKE_ACP, git, idle, new_repo, says, Workroom


def guidance(base, others):
    """What every author agent is told beside where it runs, and what the person is told when a task starts: an agent
    looks for why a thing is there before calling it dead, hears of the project's earlier finished tasks, and says
    first what it could not test; how much it decides on its own is the person's answer in their organization's notes,
    never Workroom's; the person learns when the task starts that nothing checks the project's work; and an agent is
    told of Workroom's own tools only when it has them."""
    h = Workroom(base / "h-guidance").start(); others.append(h)
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-guidance"))})["id"]

    def argv_of(t, n):
        h.prompt(t, "argv")
        v = h.wait(t, lambda v: idle(v) and len(v["turns"]) >= n)
        return [x for x in says(v) if x.startswith("args: ")][-1]

    def no_check_notes(t):
        return [e["data"] for e in h.task(t)["events"] if e["kind"] == "note" and e["data"].get("no_check")]

    first = h.new_task(p, "writenow one.txt by the first round\nargv", title="Share one atomic write",
                       mode="accept-edits", start=True)
    v = answer_all(h, first)
    told = [x for x in says(v) if x.startswith("args: ")][-1]
    notes = no_check_notes(first)
    check(len(notes) == 1 and "Nothing checks this project's work by itself yet" in notes[0]["text"]
          and "add a check in the project's settings" in notes[0]["text"],
          "a task in a project with no check tells the person so when it starts, in plain words", json.dumps(notes))
    check("How much agents decide on their own" not in told and "finish the work" not in told
          and "find out why it is there" in told and "name every difference in what they do" in told
          and "This project has no check in Workroom" in told and "say so in the first lines of your reply" in told
          and "Earlier finished tasks" not in told,
          "the agent is told to look before it judges and to say first what it could not test, and nothing of how much "
          "to decide alone that the person did not say; a project with no finished task names none", told[-1500:])
    unset = [e["data"] for e in v["events"] if e["kind"] == "note" and e["data"].get("initiative_unset")]
    check(len(unset) == 1 and "have not been told how much to decide on their own" in unset[0]["text"]
          and "Run setup again" in unset[0]["text"] and "say what you ran or read that shows it" in told
          and "look kept unchanged on purpose" not in told,
          "with nothing said of how much agents decide, the person is told so when the first task starts, and where to "
          "say it; the agent is told to say what shows a claim, and of no pinned part in a project with none",
          json.dumps([unset, told[-800:]])[:1500])
    argv_of(first, 2)
    check(len(no_check_notes(first)) == 1, "the person is told once a task, not every turn", json.dumps(no_check_notes(first)))
    st, said = h.finish(first)
    check(st == 200, "the first task is finished", json.dumps(said)[:300])

    second = h.new_task(p, "argv", title="Look again", start=True)
    v2 = h.wait(second, idle)
    told2 = [x for x in says(v2) if x.startswith("args: ")][-1]
    unset2 = [e for e in v2["events"] if e["kind"] == "note" and e["data"].get("initiative_unset")]
    check(f"Earlier finished tasks of this project" in told2 and f"- #{first} Share one atomic write" in told2
          and unset2 == [],
          "the next task of the project is told the earlier finished one by number and title, and the person is not "
          "told again that nothing says how much agents decide", json.dumps([told2[-900:], unset2])[:1200])

    # How much agents decide on their own: the person's answer, a paragraph of the built-in organization's notes.
    finish = h.ok("POST", "/api/orgs/default/initiative", {"choice": "finish"})
    after = h.new_task(p, "argv", title="After the answer", start=True)
    told_f = [x for x in says(h.wait(after, idle)) if x.startswith("args: ")][-1]
    ask = h.ok("POST", "/api/orgs/default/initiative", {"choice": "ask"})
    builtin = next(o for o in h.ok("GET", "/api/orgs")["orgs"] if o["builtin"])
    st_bad, _ = h.call("POST", "/api/orgs/default/initiative", {"choice": "sometimes"})
    rec = h.entries("org.change")
    check(finish["initiative"] == "finish" and "finish the work the task asks for" in told_f
          and "How much agents decide on their own:" in told_f
          and ask["initiative"] == "ask" and builtin["initiative"] == "ask"
          and builtin["notes"].count("How much agents decide on their own:") == 1
          and "check with me before making changes" in builtin["notes"] and st_bad == 400 and len(rec) == 2,
          "the person's answer is one paragraph of their organization's notes, told to the next task, replaced by a new "
          "answer, in the record; another word is refused", json.dumps([told_f[-600:], builtin.get("notes"), rec[-1:]])[:1500])
    gone = h.ok("POST", "/api/orgs/default/initiative", {"choice": ""})
    check(gone["initiative"] == "" and "How much agents decide" not in gone["org"]["notes"],
          "taken back, the paragraph is gone and agents go by each task's words", json.dumps(gone)[:400])

    h.ok("POST", f"/api/projects/{p}/check-command", {"command": "true"})
    third = h.new_task(p, "argv", title="Checked", start=True)
    v3 = h.wait(third, idle)
    told3 = [x for x in says(v3) if x.startswith("args: ")][-1]
    check(no_check_notes(third) == [] and "has no check in Workroom" not in told3 and "run_check" in told3,
          "with a check, nothing is said to the person, and the agent, which has Workroom's tools, is told of run_check",
          told3[-900:])

    # The next task of the same project without a check: the person was told once for the project.
    h.ok("POST", f"/api/projects/{p}/check-command", {"command": ""})
    again = h.new_task(p, "say hi", title="Again", start=True)
    h.wait(again, idle)
    # A plain folder (documents, notes) is never told to add a check, and its agent is not sent to git's log.
    folder = base / "guidance-letters"; folder.mkdir()
    (folder / "letter.txt").write_text("Dear neighbour,\n")
    pf = h.ok("POST", "/api/projects", {"path": str(folder), "keep_history": True})["id"]
    letters = h.new_task(pf, "argv", title="Letters", start=True)
    told_p = [x for x in says(h.wait(letters, idle)) if x.startswith("args: ")][-1]
    check(no_check_notes(again) == [] and no_check_notes(letters) == [] and "find out why it is there" in told_p
          and "git log" not in told_p,
          "the person is told once a project, and never for a plain folder, whose agent is not sent to git's log",
          json.dumps([no_check_notes(again), told_p[-700:]])[:1200])

    # An ACP agent is told of Workroom's tools (run_check, the memory's) only when it takes them: one that takes no
    # remote tools is not given them, so it is not told of them either.
    for args, has in (("acp --mcp-http", True), ("acp", False)):
        name = "with" if has else "without"
        w = Workroom(base / f"h-guidance-acp-{name}", {"WORKROOM_AGENT_KIND": "acp", "WORKROOM_AGENT_PROGRAM": FAKE_ACP,
                     "WORKROOM_AGENT_ARGS": args, "WORKROOM_AGENT_EGRESS": "", "WORKROOM_MESSAGES_REACH": "off",
                     "WORKROOM_SESSIONS_REACH": "off",
                     "WORKROOM_CONFIG": str(base / f"guidance-acp-{name}" / "config.toml")}).start()
        others.append(w)
        pa = w.ok("POST", "/api/projects", {"path": str(new_repo(base / f"repo-guidance-acp-{name}"))})["id"]
        w.ok("POST", f"/api/projects/{pa}/check-command", {"command": "true"})
        t = w.new_task(pa, "preamble", title="Tools", start=True)
        pre = next((x for x in "\n".join(says(w.wait(t, idle))).splitlines() if x.startswith("preamble: ")), "")
        check(("run_check" in pre) == has and ("memory_write" in pre) == has and "`true`" in pre
              and "find out why it is there" in pre,
              f"an ACP agent {name} remote tools is {'told' if has else 'not told'} of Workroom's run_check and memory "
              "tools, and is told to look before it judges either way", pre[-1500:])
        if not has:
            # It is told of the command instead, which its sandbox has first on the PATH: the same run_check, from its
            # shell, ending with 0 when the run passed and 1 when it failed.
            check("run `run-check COMMAND` in your shell" in pre, "an ACP agent without remote tools is told of the run-check command", pre[-1500:])
            w.ok("POST", f"/api/tasks/{t}/prompt", {"text": "bash run-check sh -c 'echo ran-in-check; exit 3'; echo exit=$?; run-check true; echo exit=$?"})
            v = w.wait(t, lambda v: v["permissions"] or idle(v))
            for p in v["permissions"]:
                w.ok("POST", f"/api/permissions/{p['id']}/answer", {"decision": "allow"})
            v = w.wait(t, idle)
            out = [e["data"].get("text", "") for e in v["events"] if e["kind"] == "tool_result"][-1:]
            tried = [e["detail"] for e in w.entries("check.tried", task=t)]
            check(out and "ran-in-check" in out[0] and "exit=1" in out[0] and "`true` passed" in out[0] and out[0].rstrip().endswith("exit=0")
                  and [x["state"] for x in tried] == ["failed", "passed"],
                  "the agent's run-check runs its command in the check's sandbox, says how it ended, and its exit code says so",
                  json.dumps([out, tried])[:1500])

    # A project that asks for a newer Python than the sandbox has: said when the folder is checked, to the person once
    # when a task starts, with the folder of this machine that has one, and to the agent each turn.
    uv = base / "guidance-uv-pythons"
    newer = uv / "cpython-3.99.1-linux-x86_64-gnu" / "bin"; newer.mkdir(parents=True)
    (newer / "python3.99").write_text(""); (newer / "python3").symlink_to("python3.99")
    r = Workroom(base / "h-guidance-runtime", {"UV_PYTHON_INSTALL_DIR": str(uv)}).start(); others.append(r)
    repo_v = new_repo(base / "repo-guidance-runtime")
    (repo_v / ".python-version").write_text("3.99\n")
    # A folder copied from other work, its files pinned by checksum: named to the agent as one to leave as it is.
    (repo_v / "gate").mkdir(); (repo_v / "gate" / "door.py").write_text("x = 1\n")
    (repo_v / "scripts").mkdir(); (repo_v / "scripts" / "vendored.sha256").write_text("a" * 64 + "  gate/door.py\n")

    git(repo_v, "add", "-A"); git(repo_v, "commit", "-q", "-m", "python version")
    seen = r.ok("POST", "/api/projects/check", {"path": str(repo_v)})
    lang = [c for c in seen["checks"] if c["name"] == "language version"]
    check(len(lang) == 1 and lang[0]["status"] == "warn" and "asks for Python 3.99 or newer" in lang[0]["words"]
          and ".python-version (3.99)" in lang[0]["words"]
          and any("agent.tools" in f and "cpython-3.99.1" in f for f in lang[0]["fix"]),
          "checking a folder says the Python it asks for that agents lack, with the setting that shows the one found",
          json.dumps(lang)[:900])
    pv = r.ok("POST", "/api/projects", {"path": str(repo_v)})["id"]
    t1 = r.new_task(pv, "argv", title="Version", start=True)
    v1 = r.wait(t1, idle)
    told_v = [x for x in says(v1) if x.startswith("args: ")][-1]
    said = [e["data"] for e in v1["events"] if e["kind"] == "note" and e["data"].get("runtime")]
    t2 = r.new_task(pv, "say again", title="Version again", start=True)
    v2 = r.wait(t2, idle)
    said2 = [e["data"] for e in v2["events"] if e["kind"] == "note" and e["data"].get("runtime")]
    check(len(said) == 1 and said[0]["runtime"] == "Python" and "asks for Python 3.99 or newer" in said[0]["text"]
          and "cpython-3.99.1" in said[0]["text"] and "Tool folders" in said[0]["text"] and said2 == []
          and "The project asks for Python 3.99 or newer, in its .python-version (3.99)" in told_v
          and "say so in the first lines of your reply" in told_v
          and "- gate/ (its files' checksums are listed in scripts/vendored.sha256)" in told_v
          and "leave them as they are" in told_v,
          "the person is told once a project, with the folder that has one; the agent is told each turn to say so first, "
          "and is told of the folder the project pins by checksum",
          json.dumps([said, said2, told_v[-700:]])[:1500])
