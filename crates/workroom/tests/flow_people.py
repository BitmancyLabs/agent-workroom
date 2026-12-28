"""The flow check's `people` part, in a Workroom of its own: `flow.py WORKROOM --only people` runs it alone.
What the parts share is in flowlib.py."""
import contextlib, json, signal, sqlite3, subprocess
from flowlib import answer_all, check, CONSENT, idle, new_repo, says, until, Workroom, WORKROOM


# seconds: 12
def people(base, others):
    """Which person did each step. The first start makes one row for the person who runs this computer and asks nobody for
    a name. What they do on the page and with a command is kept with that row's id, in the record and beside each row;
    so is what goes on after a restart. Nobody else can say who a person is: not a request, not an agent's tool call.
    That no agent is told the id is looked at for every part (flowlib.py)."""
    home = base / "h-people"
    h = Workroom(home).start(); others.append(h)

    def rows(sql, *args):
        with contextlib.closing(sqlite3.connect(f"file:{home / 'workroom.db'}?mode=ro", uri=True)) as conn:
            return conn.execute(sql, args).fetchall()

    there = rows("SELECT id, name, computer, removed_ts FROM people")
    check(len(there) == 1 and there[0][1:] == ("", 1, 0) and there[0][0][14] == "7",
          "the first start makes one person, with no name", str(there))
    me = there[0][0]
    ben = "0190a5c0-0000-7000-8000-000000000002"

    def write(sql, *args):
        with contextlib.closing(sqlite3.connect(home / "workroom.db", timeout=20)) as conn, conn:
            conn.execute(sql, args)

    who = lambda table, where="1": sorted({r[0] for r in rows(f"SELECT person_id FROM {table} WHERE {where}")})
    kept = lambda action: [(e["actor"], e["detail"].get("person_id")) for e in h.entries(action)]

    # On the page: a task, an answer that always allows, a message that waits, a shared folder.
    p = h.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-people"))})["id"]
    t = h.new_task(p, "bash echo one\nsay done", title="Mine", start=True)
    v = h.wait(t, lambda v: v["permissions"])
    h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer", {"decision": "allow_always", "prefix": "echo"})
    h.wait(t, idle)
    h.prompt(t, "sleep 2\nbash ls\nsay slept")
    h.prompt(t, "say sent after it")
    check(who("queued") == [me], "a message that waits is kept with who wrote it", str(who("queued")))
    # There is no second person to sign in yet, so the test writes one down, and says that this message is theirs.
    write("INSERT INTO people (id, name, created_ts) VALUES (?, 'Ben', 1)", ben)
    write("UPDATE queued SET person_id = ?", ben)
    v = h.wait(t, lambda v: v["permissions"])
    h.ok("POST", f"/api/permissions/{v['permissions'][0]['id']}/answer",
         {"decision": "allow_always", "scope": "project", "prefix": "ls"})
    h.wait(t, lambda v: idle(v) and "sent after it" in says(v))
    sent = [e["detail"] for e in h.entries(task=t)
            if e["action"] in ("prompt.send", "prompt.steer") and "sent after it" in e["detail"]["text"]]
    check(sent and {d.get("person_id") for d in sent} == {ben},
          "a message that waited goes as its writer's, not as the one's whose turn it goes into", str(sent)[:600])
    folder = base / "people-notes"
    folder.mkdir()
    h.ok("POST", "/api/shares", {"task_id": t, "folder": str(folder), "for": "task"})
    got = {x: who(x) for x in ("tasks", "turns", "permissions", "rules", "project_rules", "shares")}
    check(set(map(tuple, got.values())) == {(me,)} and rows("SELECT made_by_id FROM tasks") == [(me,)],
          "a task, its turns, the answers, the rules and the shared folder are kept with who did it", str(got))
    ends = kept("turn.end")
    check(ends and all(actor != "person" and person == me for actor, person in ends),
          "a step no person took is kept with whose task it is about", str(ends))

    # Each thing has, beside its number, the id it has everywhere (`src/uid.rs`), in the answers too.
    v, st = h.task(t), h.ok("GET", "/api/state")
    share = h.ok("GET", f"/api/tasks/{t}/shares")["shares"]
    things = [v["task"], *v["sessions"], *v["turns"], *v["permissions"], *share, *st["tasks"], *st["projects"]]
    ids = {x.get("uid", "") for x in things}
    check(all(len(x) == 36 and x[14] == "7" for x in ids) and len(ids) == len(things) - 1 and me not in ids,
          "a project, a task, a conversation, a turn, a request and a shared folder each say the id they have everywhere",
          str([(x["id"], x.get("uid")) for x in things]))

    # What they are called: in their row alone. The page asks until they answer; the record and the agents get no name.
    called = "Zoë 李 of the test"
    st = h.ok("GET", "/api/state")
    asked = st["me"]
    check(st["others"] == {ben: "Ben"}, "the page is told what others are called, to put it to their steps", str(st["others"]))
    said = h.ok("POST", "/api/me", {"name": f" \u202e{called}\u202c "})["me"]
    h.ok("POST", "/api/me", {"name": called})
    check(asked == {"name": "", "ask": True} and said == {"name": called, "ask": False}
          and rows("SELECT name FROM people ORDER BY computer DESC") == [(called,), ("Ben",)],
          "a name is kept in the row of the person whose request it is, without what turns the text around", str((asked, said)))
    check([h.call("POST", "/api/me", {"name": n})[0] for n in ("x" * 81, "two\nlines", 7)] == [400] * 3,
          "a name that is too long, has two lines or is no text is refused")
    h.prompt(t, "say after the name")
    h.wait(t, lambda v: idle(v) and "after the name" in says(v))
    h.recorded()
    ledger = (home / "record" / "ledger.ndjson").read_text("utf-8")
    hidden = [called, json.dumps(called)[1:-1]]
    check(kept("person.name") == [("person", me)] and not any(n in ledger for n in hidden)
          and not any(n in body for (body,) in rows("SELECT body FROM frames") for n in hidden),
          "the record says once that the name changed and never what it is, and no agent is told it")

    # With a command.
    before = len(kept("consent.accept"))
    subprocess.run([WORKROOM, "consent", "accept", CONSENT, "--home", str(home)], env=h.env, check=True,
                   capture_output=True)
    env = {**h.env, "WORKROOM_PORT": h.url.rsplit(":", 1)[1]}
    said = subprocess.run([WORKROOM, "task", "start", "--project", str(p), "--title", "By command", "say hello", "--json"],
                          env=env, capture_output=True, text=True)
    made = json.loads(said.stdout or said.stderr)
    check(set(kept("consent.accept")) == {("person", me)} and len(kept("consent.accept")) == before + 1
          and rows("SELECT person_id, made_by_id FROM tasks WHERE title = 'By command'") == [(me, me)],
          "a command's steps are kept with the same person", str(kept("consent.accept")) + str(made)[:300])

    # Nobody else says who a person is.
    before = len(h.task(t)["turns"])
    refused = [h.call("POST", path, {"person_id": "somebody", **body}) for path, body in (
        ("/api/tasks", {"project_id": p, "title": "x", "prompt": "say x"}), (f"/api/tasks/{t}/prompt", {"text": "say x"}))]
    check([s for s, _ in refused] == [400, 400] and "person_id" in refused[0][1]["error"] and len(h.task(t)["turns"]) == before,
          "a request that names a person is refused, and nothing of it is done", str(refused))
    h.prompt(t, "wr propose_task " + json.dumps({"title": "Theirs", "prompt": "say x", "person_id": "somebody"}))
    v = answer_all(h, t)
    check("person_id cannot be given" in " ".join(says(v)) and rows("SELECT id FROM proposals") == [],
          "an agent's call that names a person is refused, and nothing of it is done", str(says(v))[-400:])

    # A turn that a crash cut goes on for the same person.
    slow = h.new_task(p, "sleepfirst 8\nsay went on", title="Cut", start=True)
    h.wait(slow, lambda v: says(v))
    write("UPDATE turns SET person_id = ? WHERE state = 'running'", ben)
    h.kill(signal.SIGKILL)
    h.start()
    v = until(lambda: (lambda v: v if len(v["turns"]) == 2 and idle(v) else None)(h.task(slow)), "the cut turn to go on", 60)
    again = [e for e in h.entries("prompt.send", task=slow)]
    check(len(again) == 2 and [e["detail"].get("person_id") for e in again] == [me, ben]
          and rows("SELECT id FROM people WHERE computer = 1") == [(me,)],
          "a turn started again after a crash is kept with who started the one it cut; who runs the computer stays the same",
          str(again))
