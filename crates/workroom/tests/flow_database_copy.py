"""The flow check's `database_copy` part, in a Workroom of its own: `flow.py WORKROOM --only database_copy` runs it alone.
What the parts share is in flowlib.py."""
import hashlib, json, os, re, signal, socket, sqlite3, subprocess, urllib.error, urllib.request
from flowlib import answer_all, check, CONSENT, idle, new_repo, until, Workroom, WORKROOM


# fits: crates/workroom/src/db.rs crates/workroom/src/database/* crates/workroom/src/api/starting.rs crates/workroom/src/api/mod.rs crates/workroom/src/task_cli/mod.rs crates/workroom/src/task_cli/client.rs crates/workroom/web/starting.html crates/workroom/web/starting.js
# seconds: 8
def database_copy(base, others):
    """A new version that has to change the database keeps a copy first and says so on the page; one that cannot go on
    stays there and says why; and `workroom database put-back` goes back to a copy, and forward again."""
    home, repo = base / "h-database-copy", new_repo(base / "repo-database-copy")
    db, record, folder = home / "workroom.db", home / "record" / "ledger.ndjson", home / "database-copies"
    room, waits = base / "free-bytes", base / "copy-waits"
    room.write_text(str(1 << 50))
    hooks = {"WORKROOM_TEST_FREE_BYTES_FILE": str(room), "WORKROOM_TEST_COPY_WAITS_FILE": str(waits),
             "WORKROOM_TEST_LOOK_AGAIN_MS": "300", "WORKROOM_BACKUP_KEEP": "0"}
    h = Workroom(home, hooks)
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]
    h.url = f"http://127.0.0.1:{port}"
    log = open(base / "database-copy.log", "w+")

    def start(**env):
        """Start it without waiting for the page, on one address throughout, as an update does."""
        h.proc = subprocess.Popen([WORKROOM, "start", "--home", str(home), "--port", str(port)], env={**h.env, **env},
                                  stdout=log, stderr=subprocess.STDOUT, text=True)

    def stop():
        h.proc.send_signal(signal.SIGTERM); h.proc.wait(20)

    def ask(path, method="GET", host=None):
        """(status, text) of a request; (0, "") when nothing answers."""
        req = urllib.request.Request(h.url + path, method=method, data=b"{}" if method == "POST" else None,
                                     headers={"content-type": "application/json", **({"Host": host} if host else {})})
        try:
            with urllib.request.urlopen(req, timeout=20) as r:
                return r.status, r.read().decode()
        except urllib.error.HTTPError as e:
            return e.code, e.read().decode()
        except (urllib.error.URLError, ConnectionError):
            return 0, ""

    def run(*words):
        r = subprocess.run([WORKROOM, *words, "--home", str(home)], env=h.env, capture_output=True, text=True, timeout=60)
        return r.returncode, r.stdout + r.stderr

    def sql(text):
        with sqlite3.connect(db) as c:
            c.executescript(text)
        c.close()

    def older():
        """As a Workroom from before the database had a version left it."""
        sql("DROP TABLE database_log; PRAGMA user_version = 0;")

    def rows(query):
        c = sqlite3.connect(db)
        try:
            return c.execute(query).fetchall()
        finally:
            c.close()

    def data():
        sql("PRAGMA wal_checkpoint(TRUNCATE);")
        return hashlib.sha256(db.read_bytes()).hexdigest()

    copies = lambda: sorted(p.name for p in folder.glob("*.db"))
    up = lambda: until(lambda: ask("/api/state")[0] == 200, "Workroom's page", 30, 0.05)
    others.append(h)

    subprocess.run([WORKROOM, "consent", "accept", CONSENT, "--home", str(home)], env=h.env, check=True, capture_output=True)
    start(); up()
    version = rows("PRAGMA user_version")[0][0]
    project = h.ok("POST", "/api/projects", {"path": str(repo)})["id"]
    first = h.new_task(project, "say hello", title="Before", start=True); h.wait(first, idle)
    check(copies() == [] and h.ok("GET", "/api/settings")["database_copies"] == {"folder": str(folder), "copies": []},
          "a new installation makes no copy, and the settings say there is none")
    stop()

    # The disk is full: it says so where it is looked for, changes nothing, and goes on by itself.
    older(); before = data(); room.write_text("1000")
    start(); until(lambda: ask("/")[0] == 503, "the page that says why", 20, 0.05)
    status, page = ask("/")
    check(status == 503 and "not room on the disk" in page and "Nothing was changed" in page and "/starting.js" in page
          and ask("/starting.js")[0] == 200 and ask("/design/theme.css")[0] == 200,
          "with no room for the copy the page is there and says why", page[-700:])
    status, text = ask("/api/health"); health = json.loads(text)
    check(status == 503 and health["status"] == "fail" and "not room on the disk" in health["checks"]["database:ready"][0]["output"],
          "the health answer is 503 with the same words, for a deploy script or a monitor", text)
    check(ask("/api/state")[0] == 503 and ask("/api/tasks", "POST")[0] == 503 and ask("/hooks/x", "POST")[0] == 503,
          "nothing is taken in meanwhile, and whoever sends is told to come again")
    status, text = ask("/", host="evil.example")
    check(status == 503 and "not ready yet" in text and "disk" not in text, "somebody else is not told what is wrong", text[-500:])
    check(data() == before and copies() == [], "nothing of the database was changed")
    waits.touch(); room.write_text(str(1 << 50))
    until(lambda: "being brought up to date" in ask("/")[1], "the page while the copy is made", 20, 0.05)
    said = json.loads(ask("/api/signin")[1])
    check("keeps a copy of its data first" in said["error"], "once there is room it goes on, and the page says what it does", str(said))
    # `workroom task wait` across the copy: one whose time runs out meanwhile, and one that is there until the end.
    wait = lambda *words: subprocess.Popen([WORKROOM, "task", "wait", str(first), "--port", str(port), *words], env=h.env,
                                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    through, short = wait(), wait("--timeout", "2")
    out, err = short.communicate(timeout=30)
    check(short.returncode == 4 and "the time is up" in err and "being brought up to date" in err,
          "a wait whose time is up while the copy is made says so, and not that the task went wrong", f"{short.returncode} {out} {err}")
    check(through.poll() is None, "a wait goes on while the copy is made")
    waits.unlink(); up()
    out, err = through.communicate(timeout=60)
    check(through.returncode == 0 and f"Task {first} " in out and err == "", "and ends as usual after it", f"{through.returncode} {out} {err}")
    made = copies()
    changed = h.entries("database.change")
    check(len(made) == 1 and made[0].endswith("-v0.db") and len(changed) == 1 and changed[0]["detail"]["copy"] == made[0]
          and (changed[0]["detail"]["from"], changed[0]["detail"]["to"]) == (0, version) and changed[0]["actor"] == "workroom",
          "the change is made after the copy, and the record says it once, with the copy's name", str(changed))
    check((folder.stat().st_mode & 0o777, (folder / made[0]).stat().st_mode & 0o777) == (0o700, 0o600), "only its owner can read the copy")
    shown = h.ok("GET", "/api/settings")["database_copies"]["copies"]
    check([c["name"] for c in shown] == made and h.task(first)["task"]["title"] == "Before", "the settings list it, and the work is there")

    # An agent sees nothing of the copies.
    spy = h.new_task(project, f"bash cat {folder}/* > /dev/null && echo SAW-THE-COPY || echo sees-nothing", title="Spy", mode="accept-edits", start=True)
    view = answer_all(h, spy)
    out = "".join(e["data"].get("text", "") for e in view["events"] if e["kind"] == "tool_result")
    check("sees-nothing" in out and "SAW-THE-COPY" not in out, "an agent's command cannot read them", out[-300:])
    stop()

    # Stopped in the middle of the change: the next start finds the database as it was.
    older(); before = data()
    start(WORKROOM_TEST_STOP_IN_CHANGE="1"); h.proc.wait(20)
    check(h.proc.returncode != 0 and data() == before, "a stop in the middle of the change leaves the database as it was", str(h.proc.returncode))
    start(); up()
    check(len(h.entries("database.change")) == 2 and len(copies()) == 2 and h.task(first)["task"]["title"] == "Before",
          "the next start makes the change", str(copies()))

    # A copy is not put back under a Workroom that runs.
    name = copies()[-1]
    code, text = run("database", "put-back", name, "--yes")
    check(code != 0 and "still running" in text and "Nothing was changed" in text, "while Workroom runs no copy is put back", text)
    later = h.new_task(project, "say later", title="After the copy", start=True); h.wait(later, idle)
    stop()

    # A newer Workroom's database: this one stays away from it, and says the way back.
    sql("PRAGMA user_version = 99;"); before = data()
    start(); until(lambda: ask("/")[0] == 503, "the page that says why", 20, 0.05)
    page = ask("/")[1]
    check("older than its data" in page and "<code>workroom database put-back NAME</code>" in page and data() == before,
          "a database that a newer Workroom changed is not opened, and the page says how to go back", page[-900:])
    code, text = run("database", "copies")
    check(code == 0 and all(n in text for n in copies()), "the copies are listed in a terminal", text)
    entries = record.read_bytes()
    code, text = run("database", "put-back", name)
    check(code == 0 and "After the copy" in text and "Nothing was changed yet" in text and f"put-back {name} --yes" in text and data() == before
          and record.read_bytes() == entries, "without --yes it says what would be lost and changes nothing", text)
    # The start that waits looks at the database again and again, and none is put back in the moment of a look.
    tries = []
    until(lambda: tries.append(run("database", "put-back", name, "--yes")) or "still running" not in tries[-1][1], "a moment between two looks", 20, 0.05)
    code, text = tries[-1]
    check(code == 0 and "Put back" in text and "To undo this" in text, "with --yes the copy is put back", text)
    aside = re.search(r"put-back (\S+-aside\.db)", text).group(1)
    # Its version is one from before the change, so this start copies and changes it again.
    up()
    back = h.entries("database.put_back")
    titles = [t["title"] for t in h.ok("GET", "/api/state")["tasks"]]
    check("Before" in titles and "After the copy" not in titles and len(back) == 1 and back[0]["actor"] == "person" and back[0]["detail"]["copy"] == name,
          "the page opens by itself with the work of the copy, and the record says who put it back", str(back) + str(titles))
    code, text = run("record", "verify")
    check(code == 0 and record.read_bytes().startswith(entries), "the record is whole, went on where it was, and still checks out", text)
    check(rows("SELECT paused_ts > 0 FROM projects WHERE kind = ''") == [(1,)], "every project is paused until the person resumes it")
    h.ok("POST", f"/api/projects/{project}/pause", {"paused": False})
    new = h.new_task(project, "say new", title="New", start=True); h.wait(new, idle)
    check(new == later + 1, "the number of a task that was lost is not given again", f"{later} {new}")
    stop()

    # And forward again, with the same command.
    c = sqlite3.connect(folder / aside); c.execute(f"PRAGMA user_version = {version}"); c.commit(); c.close()
    kept = aside.replace("-v99-", f"-v{version}-")
    os.rename(folder / aside, folder / kept)
    code, text = run("database", "put-back", kept, "--yes")
    check(code == 0, "what was put aside is put back in the same way", text)
    start(); up()
    titles = [t["title"] for t in h.ok("GET", "/api/state")["tasks"]]
    check("After the copy" in titles and "New" not in titles and run("record", "verify")[0] == 0,
          "the work from after the copy is there again, and the record still checks out", str(titles))
    stop()
