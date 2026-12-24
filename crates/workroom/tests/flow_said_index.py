"""The flow check's `said_index` part, in a Workroom of its own: `flow.py WORKROOM --only said_index` runs it alone.
What the parts share is in flowlib.py."""
import json, signal, sqlite3, time, urllib.parse
from flowlib import check, new_repo, until, Workroom


# fits: crates/workroom/src/said_index.rs crates/workroom/src/engine/said_upkeep.rs crates/workroom/src/engine/event_words.rs
# fits: crates/workroom/src/engine/find_said.rs
# seconds: 25
def said_index(base, others):
    """The index of what was said is built in the background, goes on after a kill in the middle, takes in what a program
    without it wrote, and is built again when it is damaged. A search finds the same all along."""
    try:
        home, repo, clock = base / "h-said-index", new_repo(base / "repo-said-index"), base / "said-index-clock"
        clock.write_text("0")
        # A clock that is looked at every second, and a minute of a tenth of one.
        env = {"WORKROOM_TEST_MINUTE_SECS": "0.1", "WORKROOM_TEST_CLOCK_FILE": str(clock)}
        slow = {**env, "WORKROOM_TEST_SAID_INDEX_WAITS": "200"}  # after each step of its building, in milliseconds
        file = home / "workroom.db"

        def db(work):
            con = sqlite3.connect(file, timeout=20)
            try:
                with con:
                    return work(con)
            finally:
                con.close()

        def one(sql):
            return db(lambda con: con.execute(sql).fetchone()[0])

        def there():
            return one("SELECT count(*) FROM sqlite_master WHERE name = 'said_fill'") == 1

        def whole():
            return there() and one("SELECT upto = 0 AND gone = 0 AND NOT EXISTS (SELECT 1 FROM said_due) FROM said_fill")

        def say(con, text):
            return con.execute("INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (?, ?, 0, 'say', ?)",
                               (int(time.time()), t, json.dumps({"text": text}))).lastrowid

        def found(w, words):
            return [h["entry"] for h in w.ok("GET", "/api/find?q=" + urllib.parse.quote(words))["hits"]]

        # A long conversation from before there was an index.
        h = Workroom(home).start(); others.append(h)
        t = h.new_task(h.ok("POST", "/api/projects", {"path": str(repo)})["id"], "a task", title="Long")
        h.kill()
        check(not there(), "no index is made while Workroom starts")
        old = db(lambda con: [say(con, f"needle number {n}" if n in (0, 1499) else f"text number {n}") for n in range(1500)])
        needles = [old[1499], old[0]]

        h = Workroom(home, slow).start(); others.append(h)
        check(found(h, "needle") == needles, "before there is an index, a search finds what was said")
        until(lambda: there() and one("SELECT count(*) FROM said_words_docsize") > 0, "a part of the texts to be added", every=0.05)
        check(found(h, "needle") == needles, "while the old texts are added, a search finds all of them")
        h.kill(signal.SIGKILL)
        check(one("SELECT upto FROM said_fill") > old[0], "it was killed in the middle")

        h = Workroom(home, env).start(); others.append(h)
        until(whole, "the index to be whole after a kill")
        check(one("SELECT count(*) FROM said_words_docsize") == one(
            "SELECT count(*) FROM events WHERE kind IN ('prompt', 'say', 'ask', 'answer', 'note', 'result', 'workflow')")
            and found(h, "needle") == needles, "the next start finishes it, with every text in it once")
        h.kill(signal.SIGTERM)

        # What a program without the index writes and deletes, as an older Workroom on the same database would.
        def older(con):
            con.execute("DELETE FROM events WHERE id = ?", (old[0],))
            return say(con, "a needle from an older Workroom")
        new = db(older)
        h = last = Workroom(home, env).start(); others.append(h)
        check(found(h, "needle") == [new, old[1499]], "what was written and deleted without the index is found, and not found, at once")
        until(whole, "what was written without the index to be brought in")
        check(found(h, "needle") == [new, old[1499]], "and the same once it is brought in")
        h.kill(signal.SIGTERM)

        # Without the second table SQLite cannot even open the index.
        db(lambda con: [con.execute(sql) for sql in ("DELETE FROM said_words_data WHERE id > 100", "DROP TABLE said_words_config")])
        h = Workroom(home, env).start(); others.append(h)
        check(found(h, "needle") == [new, old[1499]], "with a damaged index Workroom starts, and a search finds the same")
        until(lambda: whole() and one("SELECT count(*) FROM said_words_data WHERE id > 100") > 0, "the damaged index to be built again")
        check(found(h, "needle") == [new, old[1499]], "and the same once it is built again")
        h.kill(signal.SIGTERM)
        printed = h.proc.stdout.read()
        check("the index of what was said is damaged" in printed and "is up to date" in printed, "Workroom says so in its log", printed[-600:])
        printed = last.proc.stdout.read()
        check("is behind: 2 texts" in printed, "and where the index was behind", printed[-600:])
    except Exception as e:
        check(False, "the checks of the index of what was said could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
