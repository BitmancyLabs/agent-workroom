//! The tests of the database's copies, by what they test: the copy made and refused (raising), a copy put
//! back (put_back and put_back_stays), a damaged or unreadable database or record (damaged), numbers and
//! ids (ids), and persons, agents and what was turned off (people).
use std::path::Path;

use rusqlite::Connection;
use serde_json::{json, Value};
use testdir::TestDir;

use super::*;
use crate::record_entry::append_as_person;

/// A data folder with a database as this program makes it: a project, two tasks, and what may run or wait.
fn data(t: &TestDir) -> std::path::PathBuf {
    data_by(
        t,
        |file| db::open(file).unwrap(),
        "INSERT INTO folders (id, name, path, base_branch) VALUES (1, 'b', '/b', 'main'), (2, '', '', ''); \
         INSERT INTO projects (id, name, main_folder, created_ts) VALUES (1, 'Books', 1, 1), (2, 'Chats', 2, 1);",
    )
}

/// The same by a Workroom of the first version, where the folder was the project's own columns.
fn first_version(t: &TestDir) -> std::path::PathBuf {
    data_by(
        t,
        |file| db::open_by(&[|_| Ok(())], file, |_, _| Ok(()), |()| json!({})).unwrap(),
        "INSERT INTO projects (id, name, path, base_branch, created_ts) VALUES (1, 'Books', '/b', 'main', 1), (2, 'Chats', '', '', 1);",
    )
}

fn data_by(t: &TestDir, open: impl Fn(&Path) -> Connection, projects: &str) -> std::path::PathBuf {
    let home = t.path().join("home");
    crate::fsutil::private_dir(&home).unwrap();
    crate::fsutil::private_dir(&home.join("record")).unwrap();
    let conn = open(&crate::paths::db_file(&home));
    conn.execute_batch(projects).unwrap();
    conn.execute_batch(
        "UPDATE projects SET kind = 'chats' WHERE id = 2; \
         INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, mode) VALUES \
           (1, 1, 'Old one', 'p', 'working', 1, 'accept-edits'), (2, 1, 'Second', 'p', 'draft', 1, 'accept-edits'); \
         INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (1, 1, 'author', 'a', 'running', 1); \
         INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (1, 1, 'p', 'running', 1); \
         INSERT INTO meter (turn_id, started_ts, task_id, state, cost_usd) VALUES (1, 1, 1, 'done', 1.0); \
         INSERT INTO queued (id, task_id, text, created_ts) VALUES (1, 1, 'wait', 1); \
         INSERT INTO rules (id, task_id, tool, created_ts) VALUES (1, 1, 'Edit', 1), (2, 1, 'Bash', 1); \
         INSERT INTO project_rules (id, project_id, tool, prefix, created_ts, until_ts) VALUES (1, 1, 'Bash', 'ls', 1, 0); \
         INSERT INTO service_tools (server, tool, url, print, said, choice, ts) VALUES ('docs', 'find', 'u', 'p', '{}', 'allow', 1), ('docs', 'send', 'u', 'p', '{}', 'allow', 1); \
         INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt) VALUES (1, 1, 5, 1, 'p'); \
         INSERT INTO permissions (id, session_id, task_id, turn_id, request_id, tool, input, state, asked_ts) \
           VALUES (1, 1, 1, 1, 'r', 'Bash', '{}', 'pending', 1); \
         INSERT INTO budget_allowed (id, budget, period_start, turns, ts) VALUES (1, 'b', 1, 3, 1);",
    )
    .unwrap();
    // Opened once more: tasks written this bare are given their workflow.
    drop(conn);
    let conn = open(&crate::paths::db_file(&home));
    conn.execute("DELETE FROM database_log", []).unwrap();
    drop(store::Store::open(&crate::paths::db_file(&home)).unwrap());
    home
}

/// Make it one from before versions were kept, that lacks a table and a column.
fn older(home: &Path) {
    raw(home)
        .execute_batch(
            "DROP TABLE database_log; ALTER TABLE queued DROP COLUMN held; DROP TABLE turn_line; PRAGMA user_version = 0;",
        )
        .unwrap();
}

fn raw(home: &Path) -> Connection {
    Connection::open(crate::paths::db_file(home)).unwrap()
}

fn all(home: &Path, sql: &str) -> Vec<Value> {
    db::rows(&raw(home), sql, []).unwrap()
}

/// What the folder of the copies holds, without the lock.
fn files(home: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(copies::folder(home))
        .into_iter()
        .flatten()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n != "lock")
        .collect();
    out.sort();
    out
}

fn bytes(home: &Path) -> Vec<u8> {
    let conn = raw(home);
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    drop(conn);
    std::fs::read(crate::paths::db_file(home)).unwrap()
}

/// A copy, then work after it: a task and a project more, a permission taken back, one narrowed, more used.
fn went_on(home: &Path) -> copies::Copy {
    append_as_person(home, "workroom.start", "workroom", json!({})).unwrap();
    let version = db::version(&raw(home)).unwrap();
    let copy = copies::make(&raw(home), home, version, 1_800_000_000).unwrap();
    append_as_person(home, "task.create", "task/7", json!({})).unwrap();
    raw(home)
        .execute_batch(
            "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (7, 1, 'New one', 'p', 'idle', 9); \
             INSERT INTO folders (id, name, path, base_branch) VALUES (3, 'g', '/g', 'main'); \
             INSERT INTO projects (id, name, main_folder, created_ts) VALUES (3, 'Garden', 3, 9); \
             INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (4, 1, 'p', 'done', 9); \
             UPDATE turns SET state = 'done' WHERE id = 1; UPDATE tasks SET state = 'merged' WHERE id = 1; \
             INSERT INTO meter (turn_id, started_ts, task_id, state, cost_usd) VALUES (4, 9, 1, 'done', 5.0); \
             DELETE FROM rules WHERE tool = 'Bash'; UPDATE project_rules SET until_ts = 77; \
             INSERT INTO project_rules (id, project_id, tool, prefix, created_ts) VALUES (2, 1, 'Bash', 'rm', 9); \
             UPDATE service_tools SET choice = 'off' WHERE tool = 'find'; DELETE FROM service_tools WHERE tool = 'send'; \
             UPDATE tasks SET mode = 'ask' WHERE id = 2;",
        )
        .unwrap();
    copy
}

fn verified(home: &Path) -> bool {
    let anchors = store::Store::open_read_only(&crate::paths::db_file(home))
        .and_then(|s| s.anchors())
        .unwrap();
    ledger::report::verify(&crate::paths::record_file(home), Some(&anchors))
        .unwrap()
        .ok
}

/// One suggestion, and one change of a note that is `done` or not; their numbers.
fn suggested(c: &Connection, done: i64) -> (i64, i64) {
    c.execute_batch(
        "INSERT INTO suggestions (kind, org, agent, life, by_agent, action, note, was, text, why, happened, based_on, same, from_task, from_turn, ts) \
         VALUES ('note', 'default', 'ann', 1, 'ann', 'add', '', '', 'T', 'w', 'h', '[]', 's', 1, 1, 11);",
    )
    .unwrap();
    let suggestion = c.last_insert_rowid();
    c.execute(
        "INSERT INTO note_changes (org, agent, life, note, is_now, how, suggestion, ts, mark, done) \
         VALUES ('default', 'ann', 1, 'n', 'T', 'suggestion.approve', ?1, 11, 'm', ?2)",
        [suggestion, done],
    )
    .unwrap();
    (suggestion, c.last_insert_rowid())
}

/// The ids that some of the work has everywhere, and this Workroom.
const UIDS: &str =
    "SELECT 'w' AS t, 1 AS id, uid FROM workroom UNION ALL SELECT 't', id, uid FROM tasks \
 UNION ALL SELECT 'p', id, uid FROM projects UNION ALL SELECT 'f', id, uid FROM folders \
 UNION ALL SELECT 'u', id, uid FROM turns";

/// A database as it was before there were such ids.
fn without_uids(conn: &Connection) {
    let each = |sql: &str| {
        for table in crate::uid::TABLES {
            conn.execute_batch(&sql.replace("{table}", table)).unwrap();
        }
    };
    each("DROP TRIGGER {table}_uid_new; DROP TRIGGER {table}_uid_stays; DROP INDEX {table}_uid;");
    conn.execute_batch("DROP VIEW project_rows; DROP TABLE workroom;")
        .unwrap();
    each("ALTER TABLE {table} DROP COLUMN uid;");
}

mod damaged;
mod ids;
mod people;
mod put_back_stays;
// The file put_back.rs is loaded under another name: a test module called put_back would hide the
// production module database::put_back that these tests call.
#[path = "put_back.rs"]
mod put_back_work;
mod raising;
