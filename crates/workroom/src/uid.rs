//! Ids that mean one thing on every computer.
//!
//! A project, a task or a turn has its number (`id`), which each Workroom counts from 1: the number is what a person reads,
//! what an address and a command name, and it never changes. Beside it each has a `uid`, a UUID of version 7 (RFC 9562),
//! that no other Workroom ever gives: by it a row is known where the numbers of two computers would meet, and in the
//! record. It is a name, not a secret (it holds the time it was made), so nothing is let in by it.
//!
//! The database fills it by itself, in one place: a trigger of each of [`TABLES`] gives a new row its id, whoever writes the
//! row, an older Workroom on the same database included. A row that comes with one keeps it.
//!
//! What only says something of another row has none: the lines waiting turns stand in, marks that something was seen or
//! told, what is counted. So have the events and stored lines of a conversation, of which there are very many; they belong
//! to a turn, by number.

use rusqlite::{Connection, OptionalExtension};

/// The column, and the field of a record entry's detail that holds the id of the task or project it is about.
pub const FIELD: &str = "uid";

/// The tables whose rows have one. `people` is not among them: there the `id` itself is such an id.
pub const TABLES: &[&str] = &[
    "projects",
    "folders",
    "tasks",
    "sessions",
    "turns",
    "messages",
    "requests",
    "proposals",
    "permissions",
    "shares",
    "rooms",
    "room_lines",
    "checks",
    "suggestions",
    "note_changes",
    "tries",
    "crossings",
    "directions",
];

/// The table that holds this Workroom's own.
pub const WORKROOM: &str = "workroom";

/// The milliseconds since 1970 in 12 hexadecimal digits: the same all through one statement.
macro_rules! ms {
    () => {
        "printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER))"
    };
}

/// What gives a new one, for a query: the milliseconds since 1970, then 74 random bits. It is SQLite's own words alone, so
/// that a trigger with it works in every program that opens the database. No `SELECT` in it: SQLite works one of those out
/// once for a whole statement, and every row would get the same id.
const NEW: &str = concat!(
    "printf('%s-%s-7%03x-%s%03x-%s', substr(",
    ms!(),
    ", 1, 8), substr(",
    ms!(),
    ", 9), random() & 4095, substr('89ab', (random() & 3) + 1, 1), random() & 4095, lower(hex(randomblob(6))))"
);

/// This Workroom's own: one row, made at the first start.
const OWN: &str = "
CREATE TABLE IF NOT EXISTS workroom (one INTEGER PRIMARY KEY CHECK (one = 1), uid TEXT NOT NULL);
";

/// This Workroom's own, where it has one by now.
pub fn own(conn: &Connection) -> Result<Option<String>, String> {
    conn.query_row("SELECT uid FROM workroom", [], |r| r.get(0))
        .optional()
        .map_err(err)
}

/// Let this be the Workroom's own, unless it has one.
pub fn set_own(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute_batch(OWN).map_err(err)?;
    conn.execute(
        "INSERT INTO workroom (one, uid) SELECT 1, ?1 WHERE NOT EXISTS (SELECT 1 FROM workroom)",
        [id],
    )
    .map(|_| ())
    .map_err(err)
}

/// A new one.
pub fn new(conn: &Connection) -> Result<String, String> {
    conn.query_row(&format!("SELECT {NEW}"), [], |r| r.get(0))
        .map_err(err)
}

/// Give this Workroom its id, and every row of [`TABLES`] one that has none: at the first start with this version each
/// row there is, and from then on each new one as it is written.
pub fn bring_up(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(OWN).map_err(err)?;
    conn.execute(
        &format!("INSERT INTO workroom (one, uid) SELECT 1, {NEW} WHERE NOT EXISTS (SELECT 1 FROM workroom)"),
        [],
    )
    .map_err(err)?;
    let is_there = |kind: &str, name: &str| -> Result<bool, String> {
        conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = ?1 AND name = ?2)",
            [kind, name],
            |r| r.get(0),
        )
        .map_err(err)
    };
    for table in TABLES {
        // `folders` is not there yet where a test stops at the first version of the database.
        if is_there("trigger", &format!("{table}_uid_new"))? || !is_there("table", table)? {
            continue;
        }
        add_column(conn, "main", table)?;
        conn.execute_batch(&format!(
            "UPDATE {table} SET uid = {NEW} WHERE uid = '';
             CREATE UNIQUE INDEX IF NOT EXISTS {table}_uid ON {table} (uid) WHERE uid != '';
             CREATE TRIGGER {table}_uid_new AFTER INSERT ON {table} WHEN NEW.uid = '' BEGIN
               UPDATE {table} SET uid = {NEW} WHERE rowid = NEW.rowid; END;
             CREATE TRIGGER {table}_uid_stays BEFORE UPDATE OF uid ON {table} WHEN OLD.uid != '' AND NEW.uid IS NOT OLD.uid
               BEGIN SELECT RAISE(ABORT, 'an id that was given stays'); END;"
        ))
        .map_err(err)?;
    }
    Ok(())
}

/// A copy of the database that is put back (`then`) is of the same Workroom, and a row of it with a number that is there
/// now (`main`) is the same thing: it keeps the id it has by now, also where the copy is from before there were any. One
/// that is not there now gets its own at the next start. `table` is one of [`TABLES`], or [`WORKROOM`].
pub fn as_now(conn: &Connection, then: &str, table: &str) -> Result<(), String> {
    let there = |of: &str, what: &str| -> Result<bool, String> {
        conn.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1, ?2) {what})"),
            [table, of],
            |r| r.get(0),
        )
        .map_err(err)
    };
    if !there("main", "WHERE name = 'uid'")? {
        return Ok(());
    }
    if table == WORKROOM {
        let own = OWN.replace("EXISTS workroom", &format!("EXISTS {then}.workroom"));
        return conn
            .execute_batch(&format!(
                "{own} INSERT OR REPLACE INTO {then}.workroom (one, uid) SELECT one, uid FROM main.workroom;"
            ))
            .map_err(err);
    }
    if !there(then, "")? {
        return Ok(());
    }
    add_column(conn, then, table)?;
    conn.execute_batch(&format!(
        "UPDATE {then}.{table} SET uid = (SELECT n.uid FROM main.{table} n WHERE n.id = {then}.{table}.id) \
         WHERE uid = '' AND EXISTS (SELECT 1 FROM main.{table} n WHERE n.id = {then}.{table}.id)"
    ))
    .map_err(err)
}

/// Give a row that has none this one, unless another row has it.
pub fn set(conn: &Connection, table: &str, number: i64, id: &str) -> Result<(), String> {
    add_column(conn, "main", table)?;
    conn.execute(
        &format!(
            "UPDATE {table} SET uid = ?1 WHERE id = ?2 AND uid = '' AND NOT EXISTS (SELECT 1 FROM {table} WHERE uid = ?1)"
        ),
        (id, number),
    )
    .map(|_| ())
    .map_err(err)
}

/// Give a table of the database `of` the column, where it has none.
fn add_column(conn: &Connection, of: &str, table: &str) -> Result<(), String> {
    let there: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1, ?2) WHERE name = 'uid')",
            [table, of],
            |r| r.get(0),
        )
        .map_err(err)?;
    if there {
        return Ok(());
    }
    conn.execute_batch(&format!(
        "ALTER TABLE {of}.{table} ADD COLUMN uid TEXT NOT NULL DEFAULT ''"
    ))
    .map_err(err)
}

fn err(e: rusqlite::Error) -> String {
    format!("database: {e}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    /// The tables whose rows have no id of their own, and why.
    const WITHOUT: &[(&str, &str)] = &[
        ("people", "its id is one"),
        ("workroom", "it holds the one of this Workroom"),
        ("events", "very many; a line of a turn's conversation"),
        (
            "frames",
            "very many; a line between Workroom and an agent program",
        ),
        ("project_folders", "says which project uses which folder"),
        (
            "project_links",
            "says which other project a project's tasks may change",
        ),
        ("room_members", "says which task is in which team chat"),
        ("links", "says how two tasks go together"),
        (
            "attempts",
            "says which piece of work a task is an attempt of",
        ),
        (
            "trials",
            "says which suggestion a piece of work of `tries` is a trial of",
        ),
        (
            "begun_from",
            "says which message of another task a task began from",
        ),
        (
            "common_work",
            "says where a task's change is counted from; commits of this computer",
        ),
        (
            "cut_points",
            "of a turn; how long its conversation's file was here",
        ),
        ("same_files", "says which files two tasks both changed"),
        ("rules", "said of a task, asked again where the task goes"),
        (
            "project_rules",
            "said of a project, asked again where the project goes",
        ),
        (
            "queued",
            "a message on its way: it goes when it is sent, and the turn has one",
        ),
        ("task_attachments", "of a task"),
        ("item_files", "of a task, by name"),
        ("message_turns", "of a turn"),
        ("resume_after_limit", "a turn that waits"),
        ("turn_line", "a place in a line"),
        ("turn_behind", "a place behind one in that line"),
        ("agent_pauses", "of an agent, by its id and its life"),
        ("finish_line", "a place in a line"),
        ("pull_requests", "what was sent online of a task"),
        ("pull_texts", "words for a task's pull request"),
        (
            "finish_half",
            "what a finish left in a folder of this computer",
        ),
        (
            "finish_command",
            "a command of this computer after a finish, by its own name",
        ),
        (
            "quick_checks",
            "of a task: what a quick look said, gone once its check has run",
        ),
        ("clash_quiet", "said of a file of a project"),
        (
            "drivers",
            "when a script on this computer was last heard of, by the name it gave",
        ),
        (
            "same_work",
            "what git said of two commits, named by the commits",
        ),
        ("workflow_versions", "named by the hash of its text"),
        ("workflow_prompts", "named by the hash of its text"),
        ("workflow_files", "what files of this computer were seen"),
        ("workflow_kept", "of a task"),
        ("meter", "of a turn"),
        ("searches", "what a search for a task used"),
        ("work_marks", "of a turn"),
        ("agent_versions", "named by the agent and its count"),
        ("agent_offers", "what a program of this computer offers"),
        ("account_rest", "of an account"),
        ("account_use", "of an account"),
        ("budget_marks", "a mark that a budget was told of"),
        (
            "budget_allowed",
            "of a budget, which is a line of the settings",
        ),
        ("notices", "tells of something else, on this computer"),
        ("news_told", "a mark that news was told"),
        ("mcp_changes", "a mark that a tool server was changed"),
        (
            "service_tools",
            "of a tool server, which is a line of the settings, by name",
        ),
        ("service_looks", "how the last look at a tool server went"),
        ("hook_seen", "a mark that a webhook was taken in"),
        ("project_files", "of a project, by name"),
        ("memory_notes", "of a project's memory, by name"),
        (
            "outside_text",
            "a mark that a task was given text of a place",
        ),
        ("database_log", "what was done to this database"),
        ("upkeep", "how far the care of this database is"),
        ("said_words", "an index of words, made from the events"),
        ("said_words_data", "of that index"),
        ("said_words_idx", "of that index"),
        ("said_words_docsize", "of that index"),
        ("said_words_config", "of that index"),
        ("said_due", "events that are to go into that index"),
        ("said_fill", "how far that index is"),
        ("ledger_index", "the record's own check"),
        ("ledger_intent", "the record's own check"),
    ];

    fn text(conn: &Connection, sql: &str) -> Vec<String> {
        let mut s = conn.prepare(sql).unwrap();
        let rows = s.query_map([], |r| r.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    fn is_one(id: &str) -> bool {
        let parts: Vec<&str> = id.split('-').collect();
        parts.iter().map(|p| p.len()).collect::<Vec<_>>() == [8, 4, 4, 4, 12]
            && id
                .chars()
                .all(|c| c == '-' || matches!(c, '0'..='9' | 'a'..='f'))
            && parts[2].starts_with('7')
            && "89ab".contains(&parts[3][..1])
    }

    fn fresh(dir: &testdir::TestDir, name: &str) -> Connection {
        db::open(&dir.join(name)).unwrap()
    }

    #[test]
    fn a_new_one_is_a_uuid_of_version_7_that_holds_the_time_and_no_two_are_the_same() {
        let conn = Connection::open_in_memory().unwrap();
        let ids: Vec<String> = (0..20_000).map(|_| new(&conn).unwrap()).collect();
        assert!(ids.iter().all(|id| is_one(id)), "{}", ids[0]);
        assert_eq!(
            ids.iter().collect::<std::collections::HashSet<_>>().len(),
            ids.len()
        );
        let ms = u64::from_str_radix(&ids[0].replace('-', "")[..12], 16).unwrap();
        assert!(ledger::record::now_ts().abs_diff(ms / 1000) < 60);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(new(&conn).unwrap() > ids[0], "a later one sorts after");
    }

    #[test]
    fn every_table_has_one_or_a_reason_why_not() {
        let dir = testdir::TestDir::new("wr", "uid-tables");
        let conn = fresh(&dir, "a.db");
        drop(store::Store::open(&dir.join("a.db")).unwrap());
        // Made in the background, not as the database is opened.
        crate::said_index::make(&conn).unwrap();
        let there = text(
            &conn,
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        );
        let mut known: Vec<&str> = TABLES.to_vec();
        known.extend(WITHOUT.iter().map(|(table, _)| *table));
        known.sort_unstable();
        assert_eq!(
            there, known,
            "a new table goes in uid::TABLES when its rows are things of their own, and else in WITHOUT with the reason"
        );
    }

    #[test]
    fn whoever_writes_a_row_it_gets_one_and_keeps_it() {
        let dir = testdir::TestDir::new("wr", "uid-rows");
        let conn = fresh(&dir, "a.db");
        for table in TABLES {
            // A row of each, with nothing but what the table insists on.
            let must: Vec<String> = text(
                &conn,
                &format!("SELECT name FROM pragma_table_info('{table}') WHERE \"notnull\" = 1 AND dflt_value IS NULL AND pk = 0"),
            );
            let write = |n: i64| {
                let values: Vec<String> = must
                    .iter()
                    .map(|c| {
                        if c == "main_folder" {
                            n.to_string()
                        } else {
                            format!("'{n}'")
                        }
                    })
                    .collect();
                if *table == "projects" {
                    conn.execute(
                        &format!("INSERT INTO folders (id, name, path, base_branch) VALUES ({n}, 'f', '/{n}', 'main')"),
                        [],
                    )
                    .unwrap();
                }
                // `folders` has rows of the projects' by now.
                let id = if *table == "folders" { n + 10 } else { n };
                conn.execute(
                    &format!(
                        "INSERT INTO {table} (id, {}) VALUES ({id}, {})",
                        must.join(", "),
                        values.join(", ")
                    ),
                    [],
                )
                .unwrap();
                assert_eq!(conn.last_insert_rowid(), id, "{table}");
            };
            write(1);
            write(2);
            let ids = text(&conn, &format!("SELECT uid FROM {table} ORDER BY id"));
            assert!(
                ids.len() >= 2 && ids.iter().all(|id| is_one(id)),
                "{table}: {ids:?}"
            );
            assert!(ids[0] != ids[1], "{table}");
            for change in ["'other'", "''", "NULL"] {
                assert!(
                    conn.execute(&format!("UPDATE {table} SET uid = {change}"), [])
                        .is_err(),
                    "{table}: {change}"
                );
            }
            conn.execute(&format!("UPDATE {table} SET uid = uid"), [])
                .unwrap();
        }
        // One that comes with its id keeps it, and no second row takes it.
        let with = "INSERT INTO rooms (name, org, created_ts, uid) VALUES ('r', 'o', 1, 'its-own')";
        conn.execute(with, []).unwrap();
        assert!(conn.execute(with, []).is_err());
        assert_eq!(
            text(&conn, "SELECT uid FROM rooms ORDER BY id DESC LIMIT 1"),
            ["its-own"]
        );
    }

    #[test]
    fn rows_from_before_get_one_each_at_the_first_start() {
        let dir = testdir::TestDir::new("wr", "uid-before");
        let conn = fresh(&dir, "a.db");
        conn.execute_batch(
            "DROP TRIGGER turns_uid_new; DROP TRIGGER turns_uid_stays; DROP INDEX turns_uid; ALTER TABLE turns DROP COLUMN uid;
             WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000)
             INSERT INTO turns (session_id, prompt, state, started_ts) SELECT 1, 'p', 'done', 1 FROM n;",
        )
        .unwrap();
        drop(conn);
        let ids = text(&fresh(&dir, "a.db"), "SELECT uid FROM turns");
        assert!(ids.len() == 3000 && ids.iter().all(|id| is_one(id)));
        assert_eq!(
            ids.iter().collect::<std::collections::HashSet<_>>().len(),
            3000
        );
        assert_eq!(text(&fresh(&dir, "a.db"), "SELECT uid FROM turns"), ids);
    }

    #[test]
    fn two_workrooms_share_none_and_a_second_start_changes_none() {
        let dir = testdir::TestDir::new("wr", "uid-two");
        let all = |conn: &Connection| {
            text(
                conn,
                "SELECT uid FROM workroom UNION ALL SELECT uid FROM tasks",
            )
        };
        let put = |conn: &Connection| {
            conn.execute(
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (1, 't', 'p', 'draft', 1)",
                [],
            )
            .unwrap();
        };
        let (one, two) = (fresh(&dir, "one.db"), fresh(&dir, "two.db"));
        put(&one);
        put(&two);
        let (a, b) = (all(&one), all(&two));
        assert!(
            a.len() == 2 && b.len() == 2 && a.iter().all(|id| !b.contains(id)),
            "{a:?} {b:?}"
        );
        drop(one);
        assert_eq!(all(&fresh(&dir, "one.db")), a);
    }
}
