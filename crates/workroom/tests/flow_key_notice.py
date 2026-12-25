"""The flow check's `key_notice` part, in a Workroom of its own: `flow.py WORKROOM --only key_notice` runs it alone.
What the parts share is in flowlib.py."""
import base64, hashlib, json, pathlib, subprocess
from flowlib import check, git, new_repo, until, Workroom, WORKROOM


# fits: crates/workroom/src/api/key_notice.rs crates/workroom/src/engine/key_sent.rs crates/agent/src/keys.rs
# fits: crates/workroom/src/task_cli/client.rs crates/workroom/src/record_entry.rs crates/workroom/src/engine/new_task.rs
# seconds: 25
def key_notice(base, others):
    """A key in what a person sends is noticed by the server before anything is sent. `workroom task start`, `send`,
    `answer` and `hand-over` say so on the terminal and go on with --anyway. Then the agent gets the message whole; the
    record holds that it was chosen, and neither it nor the project's history holds the key."""
    h = Workroom(base / "h-key", {"WORKROOM_TEST_TRIES": "1"}).start(); others.append(h)
    repo = new_repo(base / "repo-key")
    p = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    env = {**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1], "PATH": f"{pathlib.Path(WORKROOM).parent}:{h.env['PATH']}"}
    # Put together here, so that no scan of this repository stops on one.
    key = "npm" + "_" + "q7Zk2Xw9Lm4Rt8Vb3Np6" * 2
    begin = "-----" + "BEGIN PRIVATE KEY-----"
    pem = "\n".join([begin, "q7Zk2Xw9Lm4Rt8Vb" * 4, begin.replace("BEGIN", "END")])
    words = "This looks like a key. If you send it, the agent and the model it works with read it, and it stays in this conversation."

    def run(*args, text=None):
        r = subprocess.run([WORKROOM, "task", *map(str, args)], env=env, cwd=repo, text=True, capture_output=True,
                           input=text or "", timeout=120)
        return r.returncode, r.stdout, r.stderr

    tasks = lambda: h.ok("GET", "/api/tasks?all=1")["tasks"]
    code, out, err = run("start", f"writenow a.txt with {key} in it")
    code2, _, err2 = run("start", "-", "--json", text=f"say hi\n{pem}\n")
    check(code == code2 == 1 and words in err and "--anyway" in err and "--anyway" in json.loads(err2)["error"]
          and key not in out + err and not tasks(), "a start with a key in it says so, how to go on, and makes no task", out + err + err2)

    code, out, err = run("start", f"writenow a.txt with {key} in it", "--anyway", "--json")
    t = json.loads(out)["id"] if code == 0 else 0
    check(code == 0 and run("wait", t)[0] == 0 and key in h.task(t)["turns"][0]["prompt"],
          "with --anyway it starts, and the agent is given the text whole", err)
    log = git(repo, "log", "--all", "--format=%B%D")
    check(key not in log and "writenow a.txt" in log and key[:12] not in h.task(t)["task"]["branch"],
          "the key is in no commit's message and no branch's name", log[:800])

    code, _, err = run("send", t, f"say the key is {key}.")
    turns = len(h.task(t)["turns"])
    check(code == 1 and words in err and "--anyway" in err and turns == 1, "a message is held back the same way", err)
    code, _, err = run("send", t, f"say the key is {key}.", "--anyway")
    check(code == 0 and run("wait", t)[0] == 0 and len(h.task(t)["turns"]) == 2, "and sent with --anyway", err)
    # Tried again, as the page's button does: the conversation and the agent have it already.
    again = h.call("POST", f"/api/tasks/{t}/prompt", {"text": f"say the key is {key}."})[0]
    run("wait", t)
    check(again == 200 and len(h.task(t)["turns"]) == 3, "the last message tried again is not asked about again", str(again))

    commit = git(repo, "rev-parse", "HEAD").strip()
    code, _, err = run("send", t, f"say {commit} {commit}{commit[:24]} crates/workroom/src/a_long_name_of_a_file_2026_12_24.rs")
    check(code == 0 and run("wait", t)[0] == 0, "a commit number, a checksum and a long file name are sent as they are", err)

    run("send", t, "ask Which key?|None")
    run("wait", t)
    code, _, err = run("answer", t, f"use {key}")
    code2, _, err2 = run("answer", t, f"use {key}", "--anyway")
    run("wait", t)
    check(code == 1 and words in err and code2 == 0, "so is an answer", err + err2)

    entries = h.entries()
    chose = [(e["actor"], e["subject"], e["detail"]["what"], e["detail"]["begins"]) for e in entries if e["action"] == "prompt.key_anyway"]
    mine = ("person", f"task/{t}")
    check(chose == [(*mine, "a new task", "npm_"), (*mine, "a message", "npm_"), (*mine, "an answer", "npm_")],
          "the record holds each time that it was chosen, by the person, of that task", str(chose))

    # The record cuts a long text short, also in the middle of a key: a private key of the old form with a passphrase,
    # and an npm key across the place of the cut (2,000 characters; 4,000 for a new task).
    lines = [base64.b64encode(hashlib.sha384(str(n).encode()).digest()).decode() for n in range(70)]
    locked = "\n".join([begin, "Proc-Type: 4,ENCRYPTED", "DEK-Info: AES-128-CBC,0A1B2C3D", "", *lines, begin.replace("BEGIN", "END")])
    across = lambda cut: ("say " + "so on " * 1000)[:cut - 12] + f" {key} "
    anyway = lambda path, **body: h.ok("POST", path, {**body, "key_anyway": True})
    at = f"/api/tasks/{t}"
    held = h.call("POST", f"{at}/prompt", {"text": locked})[0]
    for text in (f"say ok\n{locked}", across(2000)):
        anyway(f"{at}/prompt", text=text)
        run("wait", t)
    h.ok("POST", f"{at}/prompt", {"text": "waitfor go"})
    h.wait(t, lambda v: v["turns"][-1]["state"] == "running")
    waits = anyway(f"{at}/prompt", text=f"say later\n{locked}")["queued_now"]
    anyway(f"{at}/queued/{waits}/edit", text=f"say later still\n{locked}")
    h.go(t)
    run("wait", t)
    given = [u["prompt"] for u in h.task(t)["turns"]]
    check(held == 409 and f"say ok\n{locked}" in given and across(2000).strip() in given, "a long private key is held back, and the agent is given it whole")
    for text in (f"say hi\n{locked}", across(4000)):
        # The title is the text's start, cut in the middle of the key.
        made = anyway("/api/tasks", project_id=p, title=text[:len(text) - 30] if key in text else "Locked", prompt=text)
        check(key[:9] not in made["title"], "a title that ends in the middle of a key keeps no piece of it", made["title"][-80:])

    # The sentences of a quick check go to an agent too. A short private key goes over three of them.
    ask, short = f"/api/projects/{p}/own-words", "\n".join([begin, lines[0], begin.replace("BEGIN", "END")])
    said = f"No page says {key}\n{short}"
    status, answer = h.call("POST", ask, {"text": said})
    none = not h.ok("GET", "/api/state")["projects"][0].get("own_words")
    made = anyway(ask, text=said)["task"]
    last = h.entries("prompt.key_anyway")[-1]
    check(status == 409 and answer["error"] == words and none and key in h.task(made)["task"]["prompt"],
          "the sentences of a quick check are held back the same way", str((status, answer.get("error"), none)))
    check((last["subject"], last["detail"]["what"]) == (f"project/{p}", "the sentences of a quick check"), "and sent anyway it is in the record", str(last))

    # A side question, a task for several agents, an agent's note and its skill, and why a task is handed over.
    def held_then_sent(path, what, **body):
        status, said = h.call("POST", path, body)
        done = anyway(path, **body)
        last = h.entries("prompt.key_anyway")[-1]
        return done, (status, said.get("error") == words, last["subject"], last["detail"]["what"]) if last["detail"]["what"] == what else str(last)

    side, told = held_then_sent(f"{at}/sides", "a side question", text=across(2000))
    until(lambda: not h.ok("GET", f"{at}/sides/{side['side']}")["running"], "the side question's answer")
    asked = h.ok("GET", f"{at}/sides/{side['side']}")["turns"][0]["prompt"]
    check(told == (409, True, f"task/{t}", "a side question") and key in asked, "a side question is held back, and sent anyway it is asked whole", str(told))
    again = h.call("POST", f"{at}/sides/{side['side']}/ask", {"text": asked})[0]
    until(lambda: not h.ok("GET", f"{at}/sides/{side['side']}")["running"], "its second answer")
    check(again == 200, "the same side question asked again is not asked about again", str(again))
    _, told = held_then_sent(f"/api/projects/{p}/tries", "a new task", title="Two ways", prompt=f"say {key}", attempts=[{"kind": "claude"}] * 2)
    check(told == (409, True, f"project/{p}", "a new task"), "so is one task for several agents", str(told))
    h.ok("POST", "/api/orgs/default/agents", {"name": "Ada", "about": "Exports", "kind": "claude", "instructions": "Write plainly."})
    note, told = held_then_sent("/api/orgs/default/agents/ada/notes", "an agent's note or skill", text=f"{key} is for uploads")
    org = h.entries("prompt.key_anyway")[-1]["detail"].get("org")
    check(told == (409, True, "agents", "an agent's note or skill") and org == "default" and "q7zk" not in note["note"],
          "and an agent's note, whose file is not named after the key", str((told, org, note)))
    _, told = held_then_sent("/api/orgs/default/agents/ada/skills", "an agent's note or skill", name="upload", text=f"How to upload with {key}.\n\nUse {key}, or this:\n{locked}")
    says = h.ok("GET", "/api/orgs/default/agents/ada/skills")["skills"][0]["says"]
    check(told == (409, True, "agents", "an agent's note or skill") and says.count(key) == 2, "and an agent's skill, which holds it once the person chose so", str(told))
    code, _, err = run("hand-over", t, "--why", f"try {key}")
    code2, _, err2 = run("hand-over", t, "--why", f"try {key}", "--anyway")
    check(code == 1 and words in err and "--anyway" in err and code2 == 0, "why a task is handed over is held back on the terminal the same way", err + err2)

    record = (base / "h-key" / "record" / "ledger.ndjson").read_text()
    kept = {action for action in ("prompt.send", "prompt.queue", "prompt.queue.edit", "task.create", "project.own_words", "side.ask", "agent_note.add", "agent_skill.add", "task.hand_over") if f'"{action}"' in record}
    check(key[:9] not in record and not [n for n in lines if n[:16] in record or n[-16:] in record] and len(kept) == 9,
          "neither key is in the record, and no piece of one", str((kept, key[:9] in record, sum(n[:16] in record for n in lines))))
