"""The flow check's `said_index_backup` part, in a Workroom of its own: `flow.py WORKROOM --only said_index_backup` runs it
alone. What the parts share is in flowlib.py."""
import os, sqlite3
from flowlib import check, new_repo, until, Workroom


# fits: crates/workroom/src/said_index.rs crates/workroom/src/engine/said_upkeep.rs crates/workroom/src/engine/backups.rs
# seconds: 12
def said_index_backup(base, others):
    """A broken page of the index of what was said fails one daily backup and no more: the index is built anew without a
    restart, and the next try goes through."""
    try:
        home, repo, clock = base / "h-said-backup", new_repo(base / "repo-said-backup"), base / "said-backup-clock"
        clock.write_text("0")
        file = home / "workroom.db"

        def ask(sql, at=file):
            con = sqlite3.connect(at, timeout=20)
            try:
                return con.execute(sql).fetchall()
            finally:
                con.close()

        def root():
            return ask("SELECT rootpage FROM sqlite_master WHERE name = 'said_words_data'")

        def whole():
            return root() and ask("SELECT upto = 0 AND gone = 0 AND NOT EXISTS (SELECT 1 FROM said_due) FROM said_fill") == [(1,)]

        # A clock that is looked at every second, and a minute of a tenth of one.
        h = Workroom(home, {"WORKROOM_TEST_MINUTE_SECS": "0.1", "WORKROOM_TEST_CLOCK_FILE": str(clock)}).start(); others.append(h)
        h.new_task(h.ok("POST", "/api/projects", {"path": str(repo)})["id"], "a task", title="Said")
        backups = lambda: [e["detail"] for e in h.entries("workroom.backup")]
        until(lambda: len(backups()) == 1, "the first backup")
        # It is read through before it is built, and not again until the next start.
        until(whole, "the index to be built")

        [(page,)], [(at,)] = ask("PRAGMA page_size"), root()
        until(lambda: ask("PRAGMA wal_checkpoint(TRUNCATE)")[0][0] == 0, "everything to be in the database's one file")
        fd = os.open(file, os.O_WRONLY)
        os.pwrite(fd, b"\xff" * page, (at - 1) * page)
        os.close(fd)

        clock.write_text(str(24 * 3600 + 60))
        until(lambda: len(backups()) == 2, "the next day's backup to be tried")
        check("malformed" in backups()[1].get("error", ""), "a broken page of the index fails a backup", str(backups()[1]))
        until(lambda: root() != [(at,)] and whole(), "the index to be built anew without a restart")
        clock.write_text(str(26 * 3600))
        until(lambda: len(backups()) == 3, "the backup to be tried again")
        made = backups()[2]
        check(made.get("bytes", 0) > 0, "the next try makes the backup", str(made))
        copy = home / "backups" / made["name"] / "workroom.db"
        events = "SELECT id, kind, data FROM events ORDER BY id"
        check(ask(events) and ask(events, copy) == ask(events) and ask("PRAGMA quick_check", copy) == [("ok",)], "with every event in it")
    except Exception as e:
        check(False, "the checks of a backup beside a broken index could not run to their end", f"{type(e).__name__}: {str(e)[:300]}")
