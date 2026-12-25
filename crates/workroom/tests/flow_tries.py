"""The flow check's `tries` part, in a Workroom of its own: `flow.py WORKROOM --only tries` runs it alone.
What the parts share is in flowlib.py."""
import base64, hashlib, hmac, http.client, json, os, pathlib, signal, time
from flowlib import answer_all, check, git, idle, new_repo, processes_of, says, step_yaml, until, workflow_yaml, Workroom


# fits: crates/worktree/src/view.rs crates/workroom/src/engine/git_view.rs crates/workroom/src/engine/tries.rs crates/workroom/src/engine/attempts.rs crates/workroom/src/db/tries.rs
# seconds: 40
def tries(base, others):
    """One task given to several agents: each works on it as a task of its own, with its own account and from the same
    commit, one is kept, and only that one can be finished. Only a person gives one so: an agent, a coordinator, a
    schedule and a hook are refused, or make one task. A budget can let one start and not the other. It works in a
    folder of plain documents too. Without the test's switch every request answers that it can't be used yet."""
    me = base / "tr-home"
    for file, text in ((me / ".claude" / ".credentials.json", "default sign-in\n"), (me / "logins" / "b" / ".credentials.json", "sign-in of b\n")):
        file.parent.mkdir(parents=True); file.write_text(text)
    cfg = base / "tr-settings" / "config.toml"
    cfg.parent.mkdir(parents=True)
    h = Workroom(base / "h-tries", {"WORKROOM_TEST_TRIES": "1", "WORKROOM_CONFIG": str(cfg), "HOME": str(me), "WORKROOM_TEST_LEAD_SETTLE_MS": "200"})
    h.env.pop("WORKROOM_AGENT_LOGIN_FILE")
    h.start(); others.append(h)
    h.ok("POST", "/api/accounts", {"id": "b", "kind": "claude", "label": "Second plan", "login_dir": "~/logins/b", "offer": True})
    h.ok("POST", "/api/consent", {"hash": h.ok("GET", "/api/consent")["hash"]})
    repo = new_repo(base / "repo-tries")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    at = lambda project: f"/api/projects/{project}/tries"
    tasks = lambda: h.ok("GET", "/api/state")["tasks"]
    state = lambda t: h.task(t)["task"]["state"]

    def give(project, prompt, *kinds, **more):
        made = h.ok("POST", at(project), {"title": "Same work", "prompt": prompt, "mode": "accept-edits",
                                          "attempts": [{"kind": k} for k in kinds], **more})
        return made["id"], [a["task"] for a in made["attempts"]]

    # Three attempts, two accounts, one commit; the project moves on while they work, and that changes nothing for them.
    n, t = give(p, "waitfor go\nwritenow result.txt done", "claude", "b", "claude")
    began = h.ok("POST", f"{at(p)}/{n}/start")
    views = [h.wait(x, lambda v: v["turns"] and v["turns"][-1]["state"] == "running") for x in t]
    bases = {v["task"]["base_sha"] for v in views}
    check(len(bases) == 1 and began["base_sha"] in bases and [v["task"]["kind"] or "claude" for v in views] == ["claude", "b", "claude"]
          and len({v["task"]["worktree"] for v in views}) == 3 and began["state"] == "open" and not any("refused" in a for a in began["attempts"]),
          "each attempt is a task at work in a copy of its own, with the account it was given, all from one commit", json.dumps(began)[:900])
    check([[a["task"] for a in x["attempts"]] for x in tasks()] == [t], "the list has one row for the three, with each of them under it")
    made = h.entries("try.make")
    check(len(made) == 1 and made[0]["actor"] == "person" and made[0]["subject"] == f"project/{p}" and made[0]["detail"]["tasks"] == t
          and [x["account"] for x in made[0]["detail"]["tried"]] == ["claude", "b", "claude"],
          "the record says once that one task was given to three agents, and to which", json.dumps(made)[:700])

    # The second is stopped, the third's agent dies, and the first ends its work.
    h.ok("POST", f"/api/tasks/{t[1]}/stop")
    sid = views[2]["turns"][-1]["session_id"]
    for pid, _ in processes_of(h.home / "sessions" / f"s{sid}"):
        try: os.kill(pid, signal.SIGKILL)
        except ProcessLookupError: pass
    h.go(t[0])
    first = h.wait(t[0], idle)
    ended = [h.wait(x, lambda v: v["turns"][-1]["state"] != "running")["turns"][-1]["state"] for x in t]
    check(ended[0] == "done" and ended[1] == "stopped" and ended[2] == "failed", "one is done, one was stopped, and one failed", str(ended))

    s, said = h.finish(t[0])
    s2, said2 = h.call("POST", f"/api/tasks/{t[0]}/prompt", {"text": "say more"})
    check(s == s2 == 409 and "one of 3 attempts at the same work. Choose the one to keep first" in said["error"] and said2["error"].startswith("Not sent"),
          "before the choice none is finished or written to, and the words say what to do", json.dumps([said, said2]))
    out = h.ok("POST", f"{at(p)}/{n}/keep", {"task": t[0]})
    until(lambda: [state(x) for x in t] == ["idle", "discarded", "discarded"], "the two others to be discarded")
    kept = h.entries("try.keep")
    check(out["state"] == "kept" and out["kept_task"] == t[0] and len(kept) == 1 and kept[0]["subject"] == f"task/{t[0]}" and kept[0]["detail"]["count"] == 3,
          "one is kept, the others are discarded, and the record says so once", json.dumps([out, kept])[:900])
    s, said = h.call("POST", f"/api/tasks/{t[1]}/merge", {"head": first["task"]["base_sha"]})
    check(s == 409, "another one cannot be finished after that", str(said))
    h.prompt(t[0], "writenow more.txt more")
    h.wait(t[0], lambda v: idle(v) and len(v["turns"]) == 2)
    s, said = h.finish(t[0])
    until(lambda: state(t[0]) == "merged", "the kept one to be finished")
    check(s == 200 and (repo / "result.txt").read_text().strip() == "done" and (repo / "more.txt").is_file(),
          "the kept one goes on as any other task: it is written to, and finished into the project", str(said))

    # An attempt's agent sees no other, and writes to nothing the others would read.
    n, t = give(p, "wr list_sessions {}\nwr memory_write " + json.dumps({"name": "MEMORY.md", "text": "from an attempt"})
                + "\nwr start_task " + json.dumps({"title": "No", "prompt": "say no", "attempts": [{}, {}]}), "claude", "b")
    h.ok("POST", f"{at(p)}/{n}/start")
    said = [" ".join(says(answer_all(h, x))) for x in t]
    memory = h.ok("GET", f"/api/projects/{p}/memory")
    check(all("there is no tool" in x and "only a person gives" in x for x in said) and "from an attempt" not in json.dumps(memory)
          and all(f'"item":{o}' not in x.replace(" ", "") and f"T{o} " not in x for x, o in zip(said, reversed(t))),
          "an attempt is told of no other, cannot write to the project's memory, and cannot give a task to several agents", json.dumps(said)[:1500])
    h.ok("POST", f"{at(p)}/{n}/none")
    until(lambda: [state(x) for x in t] == ["discarded"] * 2, "none of them to be kept")
    s, said = h.call("POST", f"{at(p)}/{n}/keep", {"task": t[0]})
    check(s == 409 and "made already" in said["error"] and [e["subject"] for e in h.entries("try.none")] == [f"project/{p}"],
          "none is kept: all are discarded, and the choice is not made again", str(said))

    # A named agent in an attempt has no suggest_note and no suggest_skill before it is kept, and is not told of them. It
    # may open a skill that it has.
    h.ok("POST", "/api/orgs/default/agents", {"name": "Ann", "kind": "claude", "instructions": "Write plainly."})
    h.ok("POST", "/api/orgs/default/agents/ann/skills", {"name": "letters", "text": "For letters.\n\nBegin with the date."})
    lesson = "wr list\nargv\nwr suggest_note " + json.dumps({"action": "add", "text": "A lesson.", "why": "why", "happened": "it did"})
    lesson += "\nwr suggest_skill " + json.dumps({"action": "add", "name": "b", "description": "b", "text": "b", "why": "why", "happened": "it did"}) + '\nwr read_skill {"name": "letters"}'
    made = h.ok("POST", at(p), {"title": "Same work", "prompt": lesson, "mode": "accept-edits", "attempts": [{"agent": "ann"}, {"agent": "ann"}]})
    n, t = made["id"], [a["task"] for a in made["attempts"]]
    h.ok("POST", f"{at(p)}/{n}/start")
    said = [" ".join(says(answer_all(h, x))) for x in t]
    check(all("Write plainly." in x and "With suggest_note" not in x and "With suggest_skill" not in x and "suggest_" not in x.split("tools: ")[1].splitlines()[0]
              and x.count("there is no tool") == 2 and "Begin with the date." in x for x in said) and not h.ok("GET", "/api/state").get("suggestions"),
          "an attempt of a named agent suggests no note and no skill, is not told that it can, and opens a skill it has", json.dumps(said)[:1500])
    h.ok("POST", f"{at(p)}/{n}/none")
    until(lambda: [state(x) for x in t] == ["discarded"] * 2, "those to be discarded")

    # A budget that lets one start: the answer says why the other did not, and it starts once there is money again.
    used = h.ok("GET", "/api/usage?by=org")["usage"][0]["turns"]
    n, t = give(p, "say hi", "claude", "b")
    h.ok("POST", "/api/budgets", {"id": "one-more", "scope": "org:default", "measure": "turns", "limit": used + 1, "period": "total"})
    began = h.ok("POST", f"{at(p)}/{n}/start")
    why = [a.get("refused", "") for a in began["attempts"]]
    h.wait(t[0], idle)
    check(why[0] == "" and "budget" in why[1] and state(t[1]) == "new", "a budget that lets one more turn through starts one attempt, and says why the other did not start", str(why))
    h.ok("POST", "/api/budgets/one-more/remove")
    git(repo, "commit", "--allow-empty", "-m", "moved on")
    h.ok("POST", f"{at(p)}/{n}/start")
    late = h.wait(t[1], lambda v: idle(v) and v["turns"])
    check(late["task"]["base_sha"] == h.task(t[0])["task"]["base_sha"] != git(repo, "rev-parse", "HEAD").strip(),
          "started later, it still starts from the commit the first one did, though the project has moved on")

    # A coordinator, a request for one task, a workflow's schedule and a hook.
    lead = h.ok("POST", f"/api/projects/{p}/coordinator", {"on": True, "may": "make"})["task"]
    h.wait(lead, idle)
    before = len(tasks())
    h.prompt(lead, "wr start_task " + json.dumps({"title": "Twice", "prompt": "say no", "attempts": [{"agent": "a"}, {"agent": "b"}]}))
    said = until(lambda: next((x for x in says(answer_all(h, lead)) if "several agents" in x), None), "the coordinator's answer")
    s, one = h.call("POST", "/api/tasks", {"project_id": p, "title": "Twice", "prompt": "say no", "attempts": [{}, {}]})
    check("only a person gives" in said and s == 409 and len(tasks()) == before, "a coordinator that asks for one is refused, and so is a request for a task that names attempts", json.dumps([said, one]))
    steps = step_yaml("todo", "To do", "backlog", outcomes={"done": "end"}) + step_yaml("end", "End", "done")
    timed = workflow_yaml("timed", "todo", steps) + '\nschedules:\n  - id: two\n    cron: "0 0 1 1 *"\n    title: Two\n    project: here\n    attempts: 2\n'
    s, said = h.call("POST", "/api/orgs/default/workflows", {"text": timed})
    check(s == 400 and "attempts" in said["error"], "a schedule that names attempts is not taken", str(said))
    h.ok("POST", "/api/hooks", {"id": "inbox", "project_id": p})
    secret = h.ok("POST", "/api/hooks/inbox/secret")["secret"]
    body, ts = json.dumps({"attempts": [{"kind": "claude"}, {"kind": "b"}]}).encode(), int(time.time())
    sig = base64.b64encode(hmac.new(base64.b64decode(secret.split("_", 1)[1]), f"m1.{ts}.".encode() + body, hashlib.sha256).digest()).decode()
    port = int(h.url.rsplit(":", 1)[1])
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
    c.request("POST", "/hooks/inbox", body=body, headers={"webhook-id": "m1", "webhook-timestamp": str(ts), "webhook-signature": f"v1,{sig}", "content-type": "application/json"})
    r = c.getresponse(); got = json.loads(r.read()); c.close()
    check(r.status == 200 and len(tasks()) == before + 1 and h.task(got["task"])["task"]["state"] == "new" and len(h.entries("try.make")) == 4,
          "what a hook is sent about attempts is only text: it makes one task, which waits", str(got))

    # Git keeps them apart too: the second starts when the first has ended its turn with a commit.
    look = "bash git branch -a --format='%(refname)'; git log --all --format=COMMIT:%H; echo LOOKED"

    def looked(view):
        """What the last look of a task's agent printed."""
        out = [str(e["data"]) for e in view["events"] if e["kind"] == "tool_result" and "LOOKED" in str(e["data"])]
        return out[-1] if out else "it did not look"

    def shows(text, folder, attempts):
        """For each attempt, whether `text` names its branch, here or on a remote, or its last commit."""
        branches = [h.task(x)["task"]["branch"] for x in attempts]
        return [b in text or git(folder, "rev-parse", b).strip() in text for b in branches]

    repo = new_repo(base / "repo-tries-git")
    g = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    n, t = give(g, "writenow found.txt the answer\n" + look, "claude", "b")
    h.ok("POST", f"/api/tasks/{t[0]}/start")
    own = looked(answer_all(h, t[0]))
    first = h.task(t[0])["task"]["branch"]
    git(repo, "update-ref", f"refs/remotes/origin/{first}", first)
    h.ok("POST", f"/api/tasks/{t[1]}/start")
    second = looked(answer_all(h, t[1]))
    check(f"refs/heads/{first}" in own and shows(second, repo, t[:1]) == [False] and h.task(t[1])["task"]["branch"] in second and "refs/heads/main" in second,
          "in the second attempt's turn git shows its own branch, and neither the first's nor its commit", second)
    plain = h.new_task(g, look, title="Another task", start=True)
    said = looked(answer_all(h, plain))
    lead = h.ok("POST", f"/api/projects/{g}/coordinator", {"on": True, "may": "make"})["task"]
    h.wait(lead, idle)
    h.prompt(lead, look)
    led = looked(answer_all(h, lead))
    check("refs/heads/main" in said and shows(said, repo, t) == [False] * 2 and "fatal:" in led and "refs/" not in led and "COMMIT:" not in led,
          "nor does git in an ordinary task show either, and a coordinator, which is a chat, has no repository to read", json.dumps([said, led]))
    h.ok("POST", f"/api/projects/{g}/check-command", {"command": look.removeprefix("bash ")})
    h.ok("POST", f"/api/tasks/{t[1]}/check")
    checked = h.wait(t[1], lambda v: v.get("check") and v["check"]["state"] != "running", secs=60)["check"]
    check(checked["state"] == "passed" and "LOOKED" in checked["output"] and shows(checked["output"], repo, t) == [False, True], "the check of one sees its own branch and none of the other", str(checked)[:900])
    h.ok("POST", f"{at(g)}/{n}/keep", {"task": t[0]})
    until(lambda: state(t[1]) == "discarded", "the other to be discarded")
    h.prompt(plain, look)
    said = looked(answer_all(h, plain))
    check(shows(said, repo, t) == [True, True] and f"refs/remotes/origin/{first}" in said, "after the choice the kept one is seen as any task's, and the other as any discarded task's", said)

    # A folder of plain documents.
    family = base / "Tries family"; family.mkdir()
    (family / "letter.txt").write_text("Dear all\n")
    d = h.ok("POST", "/api/projects", {"path": str(family), "keep_history": True})["id"]
    n, t = give(d, "waitfor go\nwritenow letter.txt Dear friends", "claude", "b")
    h.ok("POST", f"{at(d)}/{n}/start")
    (family / "own.txt").write_text("the person's own\n")
    for x in t:
        h.go(x); h.wait(x, idle)
    docs = [pathlib.Path(h.task(x)["task"]["worktree"]) for x in t]
    check(all((w / "letter.txt").read_text().strip() == "Dear friends" for w in docs) and (family / "letter.txt").read_text() == "Dear all\n",
          "two attempts at a letter each have their own copy of the documents, and the folder is as it was")
    beside = looked(answer_all(h, h.new_task(d, look, title="Beside", start=True)))
    check("refs/heads/main" in beside and shows(beside, docs[0], t) == [False] * 2, "git in another task on the documents shows neither attempt's branch nor its work", beside)
    # Wrong requests: another project's, too few, too many, a word that is not known.
    bad = [h.call("GET", f"{at(p)}/{n}")[0]] + [h.call("POST", at(d), {"title": "x", "prompt": "say x", "attempts": a})[0] for a in ([{}], [{}] * 4, [{"start": 1}, {}], 2)]
    check(bad == [404, 400, 400, 400, 400], "another project's is not there, and one agent, four, or a word it does not know is refused", str(bad))
    h.ok("POST", f"{at(d)}/{n}/keep", {"task": t[1]})
    s, said = h.finish(t[1])
    until(lambda: state(t[1]) == "merged" and state(t[0]) == "discarded", "the kept letter to go in")
    check(s == 200 and (family / "letter.txt").read_text().strip() == "Dear friends" and (family / "own.txt").is_file(), "the kept one's letter goes into the folder, beside what the person wrote meanwhile", str(said))

    # As every person has it now: nothing of this can be used.
    off = Workroom(base / "h-tries-off").start(); others.append(off)
    q = off.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-tries-off"))})["id"]
    asked = [off.call("POST", at(q), {"title": "x", "prompt": "say x", "attempts": [{}, {}]}), off.call("GET", f"{at(q)}/1"), off.call("POST", f"{at(q)}/1/keep", {"task": 1})]
    check(all(s == 409 and "can't be used yet" in x["error"] for s, x in asked) and off.ok("GET", "/api/state")["tasks"] == [],
          "without the test's switch every such request says that it can't be used yet, and makes nothing", str(asked))
    links = [off.call(way, f"/api/projects/{q}/together", body) for way, body in (("GET", None), ("POST", {"projects": []}))]
    check(all(s == 409 and "can't be made yet" in x["error"] for s, x in links), "nor can a task that changes several projects", str(links))
