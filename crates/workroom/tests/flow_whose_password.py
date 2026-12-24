"""The flow check's `whose_password` part, in Workrooms of its own: `flow.py WORKROOM --only whose_password` runs it
alone. What the parts share is in flowlib.py."""
# fits: crates/workroom/src/password.rs crates/workroom/src/people.rs crates/workroom/src/api/gate.rs
import contextlib, http.client, json, secrets, signal, sqlite3, subprocess
from flowlib import check, new_repo, Workroom, WORKROOM


# seconds: 12
def whose_password(base, others):
    """Two data folders started with the same settings share the page password. The one that was started first has its
    person in page-account; the other, whose person has tasks, lets nobody in from elsewhere and says what to do, and no
    task changes hands. A folder with nothing in it takes the account's person, as after a lost database. And a person who
    was removed while Workroom was stopped has no sign-in left once it starts."""
    folder = base / "whose-settings"
    folder.mkdir()
    whose, kept = folder / "page-account", folder / "page-sessions"
    env = {"WORKROOM_CONFIG": str(folder / "config.toml"), "WORKROOM_HTTPS": "off"}
    given = secrets.token_hex(16)

    def workroom(name):
        home = base / f"h-whose-{name}"
        w = Workroom(home, {**env, "WORKROOM_HOME": str(home)})
        others.append(w)
        return w

    def command_says(w, *words, typed=None):
        """What `workroom password WORDS` answers: its exit code and what it printed."""
        r = subprocess.run([WORKROOM, "password", *words], env=w.env, input=typed, capture_output=True, text=True, timeout=60)
        return r.returncode, r.stdout + r.stderr

    def rows(w, sql):
        with contextlib.closing(sqlite3.connect(f"file:{w.home / 'workroom.db'}?mode=ro", uri=True)) as conn:
            return conn.execute(sql).fetchall()

    def away(w, method, path, body=None, cookie=None):
        c = http.client.HTTPConnection("127.0.0.1", int(w.url.rsplit(":", 1)[1]), timeout=30)
        headers = {"Host": "workroom.example.test", "content-type": "application/json", **({"cookie": cookie} if cookie else {})}
        c.request(method, path, body=None if body is None else json.dumps(body), headers=headers)
        r = c.getresponse()
        said = r.read().decode(errors="replace")
        c.close()
        return r.status, said, (r.getheader("Set-Cookie") or "").split(";")[0]

    def stopped(w):
        """Stop it, and give all it printed."""
        w.kill(signal.SIGTERM)
        return w.proc.stdout.read()

    mine = workroom("mine").start()
    project = mine.ok("POST", "/api/projects", {"path": str(new_repo(base / "repo-whose"))})["id"]
    mine.new_task(project, "say hello", title="Mine")
    stopped(mine)
    people, tasks = "SELECT id, name, computer, removed_ts FROM people", "SELECT id, person_id, made_by_id FROM tasks"
    had = rows(mine, people), rows(mine, tasks)
    me = had[0][0][0]
    check(had[1] == [(1, me, me)] and not whose.exists(), "a person has a task, and there is no page password yet", str(had))

    # The other one's first start with a password there is what writes the account.
    check(command_says(mine, "set", typed=given + "\n")[0] == 0, "a page password is chosen")
    other = workroom("other").start()
    stopped(other)
    theirs = whose.read_bytes()
    check(theirs.split()[0].decode() == rows(other, people)[0][0] != me, "another data folder with the same settings takes it first")

    mine.start()
    strange = "belongs to a person this data folder does not know"
    answers = [away(mine, "GET", "/"), away(mine, "GET", "/api/state"), away(mine, "POST", "/api/signin", {"password": given})]
    check(all(status == 403 and strange in said and "delete page-account" in said for status, said, _ in answers),
          "nobody is let in from elsewhere, and the page says why and what to do", str(answers))
    check(mine.call("GET", "/api/state")[0] == 200, "this computer's own browser goes on")
    check((rows(mine, people), rows(mine, tasks)) == had and whose.read_bytes() == theirs,
          "no person and no task changed, and neither did the file", str(rows(mine, people)))
    code, said = command_says(mine, "status")
    check(code != 0 and strange in said and "delete page-account" in said and str(mine.home) in said, "`password status` says it too", said)
    code, said = command_says(mine, "set", typed=given + "\n")
    check(code == 0 and "saved" in said and strange in said and "delete page-account" in said,
          "and so does `password set`, which saves it all the same", said)

    whose.unlink()
    check("is set" in command_says(mine, "status")[1], "with the file deleted, `password status` is content again")
    status, said, cookie = away(mine, "POST", "/api/signin", {"password": given})
    check(status == 200 and whose.read_text().split()[0] == me and away(mine, "GET", "/api/state", cookie=cookie)[0] == 200,
          "and the password is the person's here, with no start between", f"{status} {said}")
    check((rows(mine, people), rows(mine, tasks)) == had, "the tasks are whose they were")
    check([e["detail"]["person_id"] for e in mine.entries("page.sign_in")] == [me], "the sign-in is written down as theirs")
    printed = stopped(mine)
    check(strange in printed and "delete page-account" in printed, "the start's log had said it", printed)

    # The same the other way round, where nothing is anybody's yet: that folder takes the account's person.
    other.start()
    check(sorted(r[::2] for r in rows(other, people)) == sorted([(theirs.split()[0].decode(), 0), (me, 1)]) and away(other, "GET", "/")[0] == 200,
          "a data folder with nothing in it takes the person whose password it is", str(rows(other, people)))
    check(strange not in stopped(other), "and warns of nothing")

    # A damaged file: the password is saved, and what is in the way is said.
    whole = whose.read_bytes()
    whose.write_text("damaged\n")
    code, said = command_says(mine, "set", typed=given + "\n")
    check(code == 0 and "saved" in said and "page-account" in said and "damaged" in said and "delete it" in said,
          "`password set` says that nobody can sign in while page-account is damaged, and what to do", said)
    whose.write_bytes(whole)

    # Removed while Workroom was stopped.
    mine.start()
    cookie = away(mine, "POST", "/api/signin", {"password": given})[2]
    check(away(mine, "GET", "/api/state", cookie=cookie)[0] == 200 and me in kept.read_text(), "a browser is signed in")
    stopped(mine)
    with contextlib.closing(sqlite3.connect(mine.home / "workroom.db", timeout=20)) as conn, conn:
        conn.execute("UPDATE people SET removed_ts = 5 WHERE id = ?", (me,))
    mine.start()
    # Read before that browser asks for anything. The page answers a moment before the start is through.
    mine.ok("GET", "/api/state")
    check(kept.read_text() == "", "the sign-ins of somebody removed while Workroom was stopped end when it starts", kept.read_text())
    check(away(mine, "GET", "/api/state", cookie=cookie)[0] == 401, "and that browser is signed out")
    stopped(mine)
