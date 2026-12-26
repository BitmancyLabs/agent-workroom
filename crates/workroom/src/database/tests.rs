//! The database's copies on real files: an old database, one of a newer Workroom, a change that fails, a copy put back.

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

#[test]
fn an_older_database_is_copied_whole_before_it_is_changed_and_an_up_to_date_one_is_not() {
    let t = TestDir::new("wr-database", "older");
    let home = data(&t);
    drop(open(&home).unwrap());
    assert_eq!(files(&home), Vec::<String>::new(), "nothing had to change");
    older(&home);
    let mut said = 0;
    let conn = open_saying(&home, || said += 1).unwrap();
    assert_eq!((said, db::version(&conn).unwrap()), (1, db::VERSION));
    let made = copies::list(&home);
    assert_eq!((made.len(), made[0].version, files(&home).len()), (1, 0, 1));
    // The copy is the database from before: its version, no table of the new one, every row.
    let copy = Connection::open(copies::folder(&home).join(&made[0].name)).unwrap();
    assert_eq!(db::version(&copy).unwrap(), 0);
    let count = |sql: &str| copy.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(
        count("SELECT count(*) FROM sqlite_master WHERE name = 'turn_line'"),
        0
    );
    assert_eq!(count("SELECT count(*) FROM tasks"), 2);
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&copies::folder(&home)), 0o700);
    assert_eq!(mode(&copies::folder(&home).join(&made[0].name)), 0o600);
    // The change is on the list for the record, with the copy it can be undone with.
    let log = log(&conn).unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(
        (log[0].1.as_str(), log[0].2.as_str()),
        ("workroom", "database.change")
    );
    assert_eq!(log[0].3["copy"], json!(made[0].name));
    assert_eq!(
        (&log[0].3["from"], &log[0].3["to"]),
        (&json!(0), &json!(db::VERSION))
    );
    drop(conn);
    drop(open(&home).unwrap());
    assert_eq!(
        copies::list(&home).len(),
        1,
        "a second start changes nothing"
    );
}

#[test]
fn a_new_data_folder_gets_no_copy() {
    let t = TestDir::new("wr-database", "fresh");
    let home = t.path().join("home");
    crate::fsutil::private_dir(&home).unwrap();
    let conn = open(&home).unwrap();
    assert_eq!(
        (db::version(&conn).unwrap(), files(&home)),
        (db::VERSION, vec![])
    );
    assert_eq!(log(&conn).unwrap().len(), 0);
}

#[test]
fn a_newer_database_is_left_exactly_as_it_is() {
    let t = TestDir::new("wr-database", "newer");
    let home = data(&t);
    raw(&home)
        .pragma_update(None, "user_version", db::VERSION + 1)
        .unwrap();
    let was = bytes(&home);
    let trouble = open_saying(&home, || panic!("nothing is begun")).unwrap_err();
    assert_eq!(trouble, Trouble::Newer(db::VERSION + 1));
    let said = words(&trouble);
    for part in [
        "older than its data",
        "Nothing was changed",
        "workroom database copies",
        "workroom database put-back",
    ] {
        assert!(said.contains(part), "{said}");
    }
    let e = append_as_person(&home, "database.put_back", "database", json!({})).unwrap_err();
    assert!(e.contains("Nothing was written"), "{e}");
    assert!(!crate::paths::record_file(&home).exists());
    assert_eq!(
        db::open_to_read(&crate::paths::db_file(&home)).unwrap_err(),
        Trouble::Newer(db::VERSION + 1)
    );
    assert!(bytes(&home) == was && files(&home).is_empty());
}

#[test]
fn without_a_copy_or_with_a_failed_change_nothing_is_changed() {
    let t = TestDir::new("wr-database", "fails");
    let home = data(&t);
    older(&home);
    let file = crate::paths::db_file(&home);
    let was = bytes(&home);
    let no_room = db::open_with(
        &file,
        |_, _| Err::<(), _>(Trouble::NoRoom("full".into())),
        |()| json!({}),
    );
    assert_eq!(no_room.unwrap_err(), Trouble::NoRoom("full".into()));
    assert!(bytes(&home) == was, "no copy, no change");
    // A step that fails after it changed something: all of it is taken back.
    let half: &[db::Step] = &[
        |c| {
            c.execute_batch("DELETE FROM tasks; CREATE TABLE half (x);")
                .map_err(|e| e.to_string())
        },
        |_| Err("this step cannot be done".into()),
    ];
    let failed = db::open_by(half, &file, |_, _| Ok(()), |()| json!({}));
    assert_eq!(
        failed.unwrap_err(),
        Trouble::Other("this step cannot be done".into())
    );
    assert!(bytes(&home) == was, "a change that fails half way");
    // Another program writes while the copy is made: the copy is not what would be changed.
    let meanwhile = db::open_with(
        &file,
        |_, _| {
            raw(&home)
                .execute("UPDATE tasks SET title = 'x'", [])
                .map_err(|e| Trouble::Other(e.to_string()))
        },
        |_| json!({}),
    );
    assert_eq!(meanwhile.unwrap_err(), Trouble::Meanwhile);
    assert!(words(&Trouble::Meanwhile).contains("is another Workroom running"));
    assert_eq!(db::version(&raw(&home)).unwrap(), 0);
}

#[test]
fn a_write_while_the_copy_is_made_has_it_made_again_and_a_program_that_never_stops_is_told() {
    let t = TestDir::new("wr-database", "meanwhile");
    let home = data(&t);
    older(&home);
    let renamed = |n: i32| {
        raw(&home)
            .execute("UPDATE tasks SET title = 'write ' || ?1", [n])
            .unwrap()
    };
    // Always written to: it is left as it is, and no copy of it stays.
    let mut tries = 0;
    let never = open_saying(&home, || {
        tries += 1;
        renamed(tries);
    });
    assert_eq!((never.unwrap_err(), tries), (Trouble::Meanwhile, 5));
    assert_eq!(db::version(&raw(&home)).unwrap(), 0);
    assert!(copies::list(&home).is_empty());
    // Written to twice, as `workroom database put-back` does after it let go: the third copy holds both.
    let mut tries = 0;
    let conn = open_saying(&home, || {
        tries += 1;
        if tries < 3 {
            renamed(10 + tries);
        }
    })
    .unwrap();
    assert_eq!((db::version(&conn).unwrap(), tries), (db::VERSION, 3));
    let kept = copies::list(&home);
    assert_eq!(kept.len(), 1, "one copy, of what was changed");
    let title: String = Connection::open(copies::folder(&home).join(&kept[0].name))
        .unwrap()
        .query_row("SELECT title FROM tasks LIMIT 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(title, "write 12");
}

#[test]
fn a_change_with_several_steps_runs_only_those_that_are_missing_and_names_both_versions() {
    let t = TestDir::new("wr-database", "steps");
    let home = first_version(&t);
    let file = crate::paths::db_file(&home);
    let steps: &[db::Step] = &[
        |_| Err("a step the database has already".into()),
        |c| {
            c.execute_batch("ALTER TABLE projects RENAME COLUMN name TO title;")
                .map_err(|e| e.to_string())
        },
    ];
    let conn = db::open_by(
        steps,
        &file,
        |c, from| {
            assert_eq!((from, db::version(c)?), (1, 1));
            Ok(())
        },
        |()| json!({}),
    )
    .unwrap();
    assert_eq!(db::version(&conn).unwrap(), 2);
    assert_eq!(log(&conn).unwrap()[0].3, json!({"from": 1, "to": 2}));
}

#[test]
fn a_copy_that_cannot_be_kept_is_no_copy() {
    let t = TestDir::new("wr-database", "bad-copy");
    let home = data(&t);
    let conn = raw(&home);
    // The version it is asked for is not the one the file holds.
    let e = copies::make(&conn, &home, 7, 1_800_000_000).unwrap_err();
    assert!(matches!(e, Trouble::Other(why) if why.contains("another version")));
    assert_eq!(files(&home), Vec::<String>::new());
    // What a stop in the middle of one left goes with the next.
    std::fs::write(copies::folder(&home).join(".partial-x.db"), "half").unwrap();
    let copy = copies::make(&conn, &home, db::VERSION, 1_800_000_000).unwrap();
    assert_eq!(files(&home), std::slice::from_ref(&copy.name));
    // One of the same second gets a name of its own.
    let next = copies::make(&conn, &home, db::VERSION, 1_800_000_000).unwrap();
    assert!(next.name != copy.name && files(&home).len() == 2);
    assert!(put_back::lost(&home, &next).is_some());
    std::fs::write(copies::folder(&home).join(&next.name), "not a database").unwrap();
    drop(conn);
    let e = put_back::put_back(&home, &next, 1).unwrap_err();
    assert!(
        e.contains("is no good") && e.contains("Nothing was changed"),
        "{e}"
    );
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

#[test]
fn a_copy_put_back_brings_the_work_back_and_leaves_the_record_and_the_permissions_as_they_are() {
    let t = TestDir::new("wr-database", "put-back");
    let home = data(&t);
    let link = "INSERT INTO project_links (project_id, also_id, created_ts) VALUES";
    raw(&home)
        .execute_batch(&format!("{link} (1, 8, 1), (1, 9, 1)"))
        .unwrap();
    let copy = went_on(&home);
    raw(&home)
        .execute_batch(&format!(
            "DELETE FROM project_links WHERE also_id = 9; {link} (1, 10, 2)"
        ))
        .unwrap();
    let lost = put_back::lost(&home, &copy).unwrap();
    assert_eq!(lost.tasks, [(7, "New one".to_string())]);
    assert_eq!(
        (lost.projects.as_slice(), lost.turns, lost.moved),
        (["Garden".to_string()].as_slice(), 1, 1)
    );
    let waiting = home.join("record/waiting.ndjson");
    std::fs::write(&waiting, "a step that waits\n").unwrap();
    let record = std::fs::read(crate::paths::record_file(&home)).unwrap();

    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.is_none() && done.anchors);
    let aside = done.aside.unwrap();
    assert_eq!(files(&home), {
        let mut f = vec![copy.name.clone(), aside.clone()];
        f.sort();
        f
    });
    assert!(!crate::paths::db_file(&home)
        .with_extension("db-wal")
        .exists());

    assert_eq!(
        all(&home, "SELECT id, state, mode FROM tasks ORDER BY id"),
        [
            json!({"id": 1, "state": "idle", "mode": "accept-edits"}),
            json!({"id": 2, "state": "draft", "mode": "ask"}),
        ],
        "the mode the person made stricter stays"
    );
    // Nothing goes on by itself.
    assert_eq!(
        all(&home, "SELECT state FROM turns"),
        [json!({"state": "interrupted"})]
    );
    assert_eq!(
        all(&home, "SELECT state FROM sessions"),
        [json!({"state": "idle"})]
    );
    assert_eq!(
        all(&home, "SELECT state FROM permissions"),
        [json!({"state": "cancelled"})]
    );
    assert_eq!(all(&home, "SELECT held FROM queued"), [json!({"held": 1})]);
    assert_eq!(all(&home, "SELECT * FROM resume_after_limit").len(), 0);
    assert_eq!(
        all(&home, "SELECT name, paused_ts FROM projects ORDER BY id"),
        [
            json!({"name": "Books", "paused_ts": 1_800_000_100}),
            json!({"name": "Chats", "paused_ts": 0}),
        ]
    );
    // Permissions: none comes back, and none that was given only since is there either.
    assert_eq!(
        all(&home, "SELECT tool FROM rules"),
        [json!({"tool": "Edit"})]
    );
    assert_eq!(
        all(&home, "SELECT prefix, until_ts FROM project_rules"),
        [json!({"prefix": "ls", "until_ts": 77})]
    );
    assert_eq!(
        all(&home, "SELECT also_id FROM project_links"),
        [json!({"also_id": 8})],
        "which other projects a project's tasks may change"
    );
    assert_eq!(
        all(
            &home,
            "SELECT tool, choice FROM service_tools ORDER BY tool"
        ),
        [
            json!({"tool": "find", "choice": "off"}),
            json!({"tool": "send", "choice": "ask"})
        ]
    );
    assert_eq!(all(&home, "SELECT * FROM budget_allowed").len(), 0);
    assert_eq!(
        all(&home, "SELECT sum(cost_usd) AS c FROM meter"),
        [json!({"c": 6.0})],
        "what was used still counts"
    );
    // The record: untouched, checked against the same hashes, and the steps that wait are where they were.
    assert!(std::fs::read(crate::paths::record_file(&home)).unwrap() == record);
    assert_eq!(
        std::fs::read_to_string(&waiting).unwrap(),
        "a step that waits\n"
    );
    assert!(verified(&home));
    assert_eq!(
        all(&home, "SELECT actor, action FROM database_log"),
        [json!({"actor": "person", "action": "database.put_back"})]
    );
    // Numbers are not given twice.
    let conn = open(&home).unwrap();
    conn.execute("INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (1, 'n', 'p', 'draft', 1)", []).unwrap();
    assert_eq!(conn.last_insert_rowid(), 8);
    let added = crate::project_folder::for_a_test(&conn, "n", "/n").unwrap();
    assert_eq!(added, 4);
    conn.execute(
        "INSERT INTO turns (session_id, prompt, state, started_ts) VALUES (1, 'p', 'done', 1)",
        [],
    )
    .unwrap();
    assert_eq!(conn.last_insert_rowid(), 5);
    drop(conn);

    // Undone with the same command: the work from after the copy is there again.
    let back = copies::list(&home)
        .into_iter()
        .find(|c| c.name == aside)
        .unwrap();
    assert!(back.aside);
    put_back::put_back(&home, &back, 1_800_000_200).unwrap();
    let titles = all(&home, "SELECT title FROM tasks ORDER BY id");
    assert_eq!(titles.last().unwrap(), &json!({"title": "New one"}));
    assert!(verified(&home));
}

#[test]
fn a_changed_record_is_as_wrong_after_a_copy_is_put_back() {
    let t = TestDir::new("wr-database", "changed-record");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::record_file(&home);
    // The last entry is cut off, with its chain whole: only the hashes in the database tell.
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.lines().next().unwrap().to_string() + "\n").unwrap();
    assert!(!verified(&home));
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(
        !verified(&home),
        "going back does not make a cut record look whole"
    );
}

#[test]
fn a_database_that_is_open_or_a_copy_of_a_newer_one_is_refused() {
    let t = TestDir::new("wr-database", "in-use");
    let home = data(&t);
    let copy = went_on(&home);
    let running = db::open(&crate::paths::db_file(&home)).unwrap();
    running
        .execute("UPDATE tasks SET title = title", [])
        .unwrap();
    let e = put_back::put_back(&home, &copy, 1).unwrap_err();
    assert!(
        e.contains("still running") && e.contains("Nothing was changed"),
        "{e}"
    );
    drop(running);
    let starting = copies::hold(&home, false).unwrap();
    assert!(put_back::put_back(&home, &copy, 1)
        .unwrap_err()
        .contains("still running"));
    drop(starting);
    let newer = copies::Copy {
        version: db::VERSION + 1,
        ..copy.clone()
    };
    assert!(put_back::put_back(&home, &newer, 1)
        .unwrap_err()
        .contains("newer Workroom"));
    assert_eq!(
        all(&home, "SELECT count(*) AS n FROM tasks"),
        [json!({"n": 3})]
    );
    put_back::put_back(&home, &copy, 1).unwrap();
}

/// A program that is being started has a copy of every open file until its own begins.
#[test]
fn a_program_that_is_being_started_does_not_go_on_holding_the_database() {
    let t = TestDir::new("wr-database", "held-by-a-start");
    for put_back in [true, false] {
        let held = copies::hold(&t, put_back).unwrap().unwrap();
        let of_the_new_program = held.0.try_clone().unwrap();
        assert!(copies::hold(&t, true).unwrap().is_none(), "it is held");
        drop(held);
        assert!(copies::hold(&t, true).unwrap().is_some(), "it is let go");
        drop(of_the_new_program);
    }
}

#[test]
fn a_copy_takes_the_place_of_a_damaged_database_and_what_cannot_be_known_is_strict() {
    let t = TestDir::new("wr-database", "damaged");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    let whole = bytes(&home);
    std::fs::write(&file, vec![7u8; whole.len()]).unwrap();
    assert_eq!(put_back::lost(&home, &copy), None);
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.is_some() && !done.anchors);
    assert_eq!(
        all(&home, "SELECT * FROM rules").len() + all(&home, "SELECT * FROM project_rules").len(),
        0
    );
    assert_eq!(
        all(&home, "SELECT DISTINCT mode FROM tasks"),
        [json!({"mode": "ask"})]
    );
    assert!(
        !verified(&home),
        "the entries since the copy are said to be unknown"
    );
    // The record names task 7, so its number is not given again.
    let conn = open(&home).unwrap();
    conn.execute("INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (1, 'n', 'p', 'draft', 1)", []).unwrap();
    assert_eq!(conn.last_insert_rowid(), 8);
    assert!(
        std::fs::read(copies::folder(&home).join(done.aside.unwrap())).unwrap()
            == vec![7u8; whole.len()]
    );
}

/// A copy from when the agent ann was in her first life, and a second since, made again by the person. A suggestion for
/// the first waits in both. The copy says too that the record's history of agents is still to be read.
fn ann_made_again(home: &Path) -> copies::Copy {
    use crate::track;
    let ann = |instructions: &str| crate::agent_files::NamedAgent {
        id: "ann".into(),
        instructions: instructions.into(),
        ..Default::default()
    };
    let c = raw(home);
    track::note_version(&c, "default", &ann("One."), true, 10).unwrap();
    c.execute_batch(
        "INSERT INTO suggestions (id, kind, org, agent, life, by_agent, action, note, was, text, why, happened, based_on, same, from_task, from_turn, ts) \
         VALUES (1, 'note', 'default', 'ann', 1, 'ann', 'add', '', '', 'For the first.', 'w', 'h', '[]', 's', 1, 1, 11);",
    )
    .unwrap();
    let copy = went_on(home);
    track::older::begin(&c, 500, 20).unwrap();
    let begun = track::older::begin(&c, 900, 20).unwrap().unwrap();
    track::older::set_done(&c, &begun, 20).unwrap();
    track::note_removed(&c, "default", "ann", 30).unwrap();
    track::note_version(&c, "default", &ann("Two."), true, 40).unwrap();
    copy
}

fn life_of_ann(home: &Path) -> Option<i64> {
    let all = crate::track::versions(&raw(home), "default", "ann").unwrap();
    crate::track::life_now(&all, false)
}

#[test]
fn an_agent_made_again_since_the_copy_stays_another_one() {
    let t = TestDir::new("wr-database", "agent-again");
    let home = data(&t);
    let copy = ann_made_again(&home);
    let versions = all(&home, "SELECT * FROM agent_versions ORDER BY id");
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(
        all(&home, "SELECT * FROM agent_versions ORDER BY id"),
        versions
    );
    // What waits is for the one before, and shows as that: it cannot be approved into the new one.
    assert_eq!(life_of_ann(&home), Some(2));
    assert_eq!(
        all(&home, "SELECT life, state FROM suggestions"),
        [json!({"life": 1, "state": "open"})]
    );
    // Her history is not read out of the record a second time, on top of what was taken over.
    let begun = crate::track::older::begin(&raw(&home), 5000, 50).unwrap();
    assert_eq!(begun.and_then(|b| b.record), None);
    assert_eq!(
        all(
            &home,
            "SELECT lines FROM upkeep WHERE name = 'track_record_then'"
        ),
        [json!({"lines": 500})]
    );
}

#[test]
fn where_nobody_can_say_who_an_agent_is_now_no_suggestion_waits() {
    let t = TestDir::new("wr-database", "agent-unknown");
    let home = data(&t);
    let copy = ann_made_again(&home);
    let whole = bytes(&home);
    std::fs::write(crate::paths::db_file(&home), vec![7u8; whole.len()]).unwrap();
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.is_some());
    assert_eq!(life_of_ann(&home), Some(1), "as far as the copy knows");
    assert!(all(&home, "SELECT * FROM suggestions").is_empty());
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

/// A database that knew suggestions already, and the copy made before it did.
fn copy_from_before_suggestions(home: &Path) -> copies::Copy {
    raw(home)
        .execute_batch("DROP TABLE suggestions; DROP TABLE note_changes; PRAGMA user_version = 0;")
        .unwrap();
    let conn = open(home).unwrap();
    for _ in 0..3 {
        suggested(&conn, 1);
    }
    // The last ones are gone by now, and their numbers were given all the same: a card or the record may have them.
    assert_eq!(suggested(&conn, 1), (4, 4));
    copies::list(home).remove(0)
}

#[test]
fn numbers_go_on_in_a_table_that_the_copy_does_not_have_yet() {
    let t = TestDir::new("wr-database", "newer-tables");
    let home = data(&t);
    let copy = copy_from_before_suggestions(&home);
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(db::version(&raw(&home)).unwrap(), 0);
    let conn = open(&home).unwrap();
    assert_eq!(suggested(&conn, 1), (5, 5));
    ids_are_given(&conn);
}

/// The start after a copy went back has given the tables that the copy did not have their triggers: each row made since
/// has an id of its own, and keeps it.
fn ids_are_given(conn: &Connection) {
    suggested(conn, 1);
    let mut ids = Vec::new();
    for table in ["suggestions", "note_changes"] {
        let rows = db::rows(conn, &format!("SELECT uid FROM {table}"), []).unwrap();
        assert_eq!(rows.len(), 2, "{table}");
        ids.extend(rows.iter().map(|r| r["uid"].as_str().unwrap().to_string()));
        let other = conn.execute(&format!("UPDATE {table} SET uid = 'another'"), []);
        assert!(other.is_err(), "an id of {table} stays");
    }
    assert!(ids.iter().all(|id| id.len() == 36), "{ids:?}");
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 4, "each row has its own");
}

#[test]
fn a_suggestion_and_a_change_of_a_note_keep_their_ids_when_a_copy_goes_back() {
    let t = TestDir::new("wr-database", "suggestion-ids");
    let home = data(&t);
    suggested(&open(&home).unwrap(), 1);
    let ids = "SELECT s.uid AS s, n.uid AS n FROM suggestions s JOIN note_changes n ON n.suggestion = s.id";
    let given = all(&home, ids);
    let whole = went_on(&home);
    put_back::put_back(&home, &whole, 1_800_000_100).unwrap();
    drop(open(&home).unwrap());
    assert_eq!(all(&home, ids), given);
    assert_eq!(given[0]["s"].as_str().unwrap().len(), 36);
    assert_eq!(given[0]["n"].as_str().unwrap().len(), 36);
}

#[test]
fn a_change_of_a_skill_stays_one_when_a_copy_from_before_skills_goes_back() {
    let t = TestDir::new("wr-database", "before-skills");
    let home = data(&t);
    drop(open(&home).unwrap());
    raw(&home)
        .execute_batch("ALTER TABLE note_changes DROP COLUMN kind; PRAGMA user_version = 0;")
        .unwrap();
    let conn = open(&home).unwrap();
    let copy = copies::list(&home).remove(0);
    suggested(&conn, 1);
    let (_, skill) = suggested(&conn, 1);
    conn.execute(
        "UPDATE note_changes SET kind = 'skill' WHERE id = ?1",
        [skill],
    )
    .unwrap();
    drop(conn);
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    drop(open(&home).unwrap());
    assert_eq!(
        all(&home, "SELECT id, kind FROM note_changes ORDER BY id"),
        [
            json!({"id": 1, "kind": ""}),
            json!({"id": skill, "kind": "skill"})
        ]
    );
}

#[test]
fn numbers_go_on_far_away_where_those_given_cannot_be_read() {
    let t = TestDir::new("wr-database", "newer-tables-damaged");
    let home = data(&t);
    let copy = copy_from_before_suggestions(&home);
    let whole = bytes(&home);
    std::fs::write(crate::paths::db_file(&home), vec![7u8; whole.len()]).unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    let conn = open(&home).unwrap();
    assert_eq!(suggested(&conn, 1), (1_000_001, 1_000_001));
    ids_are_given(&conn);
}

/// A message that waited for the person's yes to go to another project when the copy was made.
#[test]
fn a_message_to_another_project_that_was_decided_since_does_not_wait_again() {
    for damaged in [false, true] {
        let t = TestDir::new("wr-database", "crossings");
        let home = data(&t);
        let c = raw(&home);
        let ask = |id: i64, task: i64| {
            c.execute(
                "INSERT INTO crossings (id, from_task, from_turn, from_actor, from_name, project_named, text, needs_reply, \
                 reply_to, chain, hop, ts) VALUES (?1, ?2, 1, 'agent:a', 'a', 'Garden', 't', 0, 0, 0, 0, 1)",
                [id, task],
            )
            .unwrap();
        };
        ask(1, 1);
        ask(2, 1);
        ask(3, 1);
        let copy = went_on(&home);
        c.execute_batch(
            "UPDATE crossings SET state = 'refused' WHERE id = 1; UPDATE crossings SET state = 'allowed' WHERE id = 2;",
        )
        .unwrap();
        // One asked for since, by a task the copy does not have.
        ask(4, 7);
        drop(c);
        if damaged {
            let whole = bytes(&home);
            std::fs::write(crate::paths::db_file(&home), vec![7u8; whole.len()]).unwrap();
        }
        put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
        let open = all(&home, "SELECT id FROM crossings WHERE state = 'open'");
        if damaged {
            assert!(
                open.is_empty(),
                "what was decided is not known, so none waits"
            );
        } else {
            assert_eq!(open, [json!({"id": 3})]);
        }
    }
}

/// Messages from one project to another that the person always allowed when the copy was made.
#[test]
fn a_direction_that_was_stopped_since_is_not_allowed_again() {
    for damaged in [false, true] {
        let t = TestDir::new("wr-database", "directions");
        let home = data(&t);
        let c = raw(&home);
        let allow = |id: i64, to: i64| {
            c.execute(
                "INSERT INTO directions (id, from_project, to_project, org, crossing, ts) VALUES (?1, 1, ?2, 'default', 1, 1)",
                [id, to],
            )
            .unwrap();
        };
        allow(1, 2);
        allow(2, 3);
        let copy = went_on(&home);
        c.execute_batch("UPDATE directions SET ended_ts = 5 WHERE id = 1")
            .unwrap();
        // One that was allowed since: the copy knows nothing of it, so the person is asked again.
        allow(3, 4);
        drop(c);
        if damaged {
            let whole = bytes(&home);
            std::fs::write(crate::paths::db_file(&home), vec![7u8; whole.len()]).unwrap();
        }
        put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
        let live = all(&home, "SELECT id FROM directions WHERE ended_ts = 0");
        let left = if damaged {
            vec![]
        } else {
            vec![json!({"id": 2})]
        };
        assert_eq!(live, left, "damaged: {damaged}");
    }
}

#[test]
fn a_change_of_a_note_that_was_under_way_in_the_copy_is_not_gone_on_with() {
    for damaged in [false, true] {
        let t = TestDir::new("wr-database", "cut-change");
        let home = data(&t);
        let c = raw(&home);
        suggested(&c, 1);
        let (_, cut) = suggested(&c, 0);
        let copy = went_on(&home);
        // It came to nothing since, and another one was cut just now: that one is about the files as they are.
        c.execute("DELETE FROM note_changes WHERE id = ?1", [cut])
            .unwrap();
        c.execute_batch(
            "INSERT INTO note_changes (id, org, agent, life, note, how, suggestion, ts) VALUES (9, 'default', 'ann', 1, 'n', 'x', 0, 12);",
        )
        .unwrap();
        drop(c);
        if damaged {
            let whole = bytes(&home);
            std::fs::write(crate::paths::db_file(&home), vec![7u8; whole.len()]).unwrap();
        }
        put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
        let kept = if damaged {
            vec![]
        } else {
            vec![json!({"id": 9})]
        };
        assert_eq!(
            all(&home, "SELECT id FROM note_changes WHERE done = 0"),
            kept
        );
        assert_eq!(
            all(&home, "SELECT id FROM note_changes WHERE done = 1"),
            [json!({"id": 1})],
            "what was done stays"
        );
    }
}

#[test]
fn a_copy_of_an_old_version_that_lacks_tables_goes_back_too() {
    let t = TestDir::new("wr-database", "old-back");
    let home = data(&t);
    older(&home);
    drop(open(&home).unwrap());
    let copy = copies::list(&home).remove(0);
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.is_none() && done.anchors);
    let conn = raw(&home);
    assert_eq!(
        db::version(&conn).unwrap(),
        0,
        "the earlier Workroom finds its own database"
    );
    assert_eq!(
        conn.query_row("SELECT count(*) FROM tasks", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    drop(conn);
    // The newer one, started again, copies and changes it as the first time. The record has none of the three steps yet:
    // the first change is not forgotten with the database it was made in.
    let conn = open(&home).unwrap();
    assert_eq!(db::version(&conn).unwrap(), db::VERSION);
    let actions: Vec<_> = log(&conn).unwrap().into_iter().map(|l| l.2).collect();
    assert_eq!(
        actions,
        ["database.change", "database.put_back", "database.change"]
    );
}

#[test]
fn a_daily_backup_does_not_take_the_copies_along() {
    let t = TestDir::new("wr-database", "backup");
    let home = data(&t);
    let _copy = went_on(&home);
    let made = crate::backup::make(&home, None, 7, 1_800_000_000).unwrap();
    let inside = home.join("backups").join(&made.name);
    assert!(inside.join("workroom.db").exists() && !inside.join(copies::FOLDER).exists());
}

#[test]
fn a_database_damaged_in_the_records_part_alone_is_said_and_one_that_cannot_be_opened_is_left() {
    let t = TestDir::new("wr-database", "part-damaged");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    // Only the page of the record's hashes is overwritten: the rest of the database still reads.
    let page: i64 = raw(&home)
        .query_row(
            "SELECT rootpage FROM sqlite_master WHERE name = 'ledger_index'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mut whole = bytes(&home);
    let at = (page as usize - 1) * 4096;
    whole[at..at + 4096].fill(0xff);
    std::fs::write(&file, &whole).unwrap();
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.unwrap().contains("malformed") && !done.anchors);
    assert!(!verified(&home));
    // Something that is no file at all is not taken for a damaged database.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let e = put_back::put_back(&home, &copy, 1_800_000_200).unwrap_err();
    assert!(e.contains("could not be opened") && file.is_dir(), "{e}");
}

#[test]
fn coordinator_off_stays_off() {
    let t = TestDir::new("wr-database", "sr-lead");
    let home = data(&t);
    raw(&home)
        .execute_batch(
            "UPDATE projects SET lead_on = 1, lead_wakes = 100, lead_task = 1 WHERE id = 1; \
             UPDATE folders SET after_finish = './deploy', ready_build = 'make', ready_said = 'old' WHERE id = 1",
        )
        .unwrap();
    let copy = went_on(&home);
    raw(&home)
        .execute_batch(
            "UPDATE projects SET lead_on = 0, lead_wakes = 5 WHERE id = 1; \
             UPDATE folders SET after_finish = '', ready_build = '', ready_said = '' WHERE id = 1",
        )
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(
        all(
            &home,
            "SELECT lead_on, lead_wakes, after_finish, ready_build, ready_said FROM project_rows WHERE id = 1"
        ),
        [json!({"lead_on": 0, "lead_wakes": 5, "after_finish": "", "ready_build": "", "ready_said": ""})]
    );
}

/// What was sent online is there, and a setting taken back since stays taken back.
#[test]
fn finished_work_that_went_online_since_the_copy_is_known_after_it_is_put_back() {
    let t = TestDir::new("wr-database", "sr-online");
    let home = data(&t);
    raw(&home)
        .execute_batch("UPDATE folders SET finish_by = 'pull_request', finish_merge = 'rules' WHERE id = 1; UPDATE tasks SET state = 'idle' WHERE id IN (1, 2)")
        .unwrap();
    let copy = copies::make(&raw(&home), &home, db::VERSION, 1_800_000_000).unwrap();
    raw(&home)
        .execute_batch(
            "UPDATE folders SET finish_by = '', finish_merge = '' WHERE id = 1; \
             INSERT INTO pull_requests (task_id, project_id, state, repo, base, branch, number, url, seen, sent, since, rules, armed) \
             VALUES (1, 1, 'open', 'acme/widget', 'main', 'workroom/t1', 7, 'u', 'a', 'b', 9, 'held', 'b')",
        )
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(
        all(
            &home,
            "SELECT task_id, number, sent, rules, armed FROM pull_requests"
        ),
        [json!({"task_id": 1, "number": 7, "sent": "b", "rules": "held", "armed": "b"})]
    );
    assert_eq!(
        all(
            &home,
            "SELECT finish_by, finish_merge FROM project_rows WHERE id = 1"
        ),
        [json!({"finish_by": "", "finish_merge": ""})]
    );
}

#[test]
fn a_team_chats_project_is_as_it_is_now() {
    let t = TestDir::new("wr-database", "sr-team");
    let home = data(&t);
    let more = |name: &str| crate::project_folder::for_a_test(&raw(&home), name, name).unwrap();
    let (archived, gone) = (more("/archived"), more("/gone"));
    raw(&home)
        .execute_batch(&format!(
            "INSERT INTO rooms (id, name, org, project, created_ts) \
             VALUES (71, 'taken back', '', 1, 1), (72, 'kept', '', 1, 1), (73, 'gone since', '', 1, 1), \
             (74, 'of an archived one', '', {archived}, 1), (75, 'of one that is gone', '', {gone}, 1)",
        ))
        .unwrap();
    let copy = copies::make(&raw(&home), &home, db::VERSION, 1_800_000_000).unwrap();
    raw(&home)
        .execute_batch(&format!(
            "UPDATE rooms SET project = 0 WHERE id = 71; DELETE FROM rooms WHERE id = 73; \
             UPDATE projects SET archived_ts = 5 WHERE id = {archived}; DELETE FROM projects WHERE id = {gone}",
        ))
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(
        all(
            &home,
            "SELECT id, project FROM rooms WHERE id > 70 ORDER BY id"
        ),
        [
            json!({"id": 71, "project": 0}),
            json!({"id": 72, "project": 1}),
            json!({"id": 73, "project": 0}),
            json!({"id": 74, "project": 0}),
            json!({"id": 75, "project": 0}),
        ]
    );
}

#[test]
fn a_step_not_yet_in_the_record_is_kept() {
    let t = TestDir::new("wr-database", "sr-log");
    let home = data(&t);
    older(&home);
    drop(open(&home).unwrap()); // changed; the start then ends before the record has it
    let copy = copies::list(&home).remove(0);
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    let actions: Vec<_> = log(&raw(&home)).unwrap().into_iter().map(|l| l.2).collect();
    assert_eq!(actions, ["database.change", "database.put_back"]);
}

#[test]
fn a_time_limit_the_copy_cannot_hold() {
    let t = TestDir::new("wr-database", "sr-until");
    let home = data(&t);
    let c = raw(&home);
    c.execute_batch("ALTER TABLE project_rules DROP COLUMN until_ts; PRAGMA user_version = 0;")
        .unwrap();
    drop(c);
    drop(open(&home).unwrap());
    let copy = copies::list(&home).remove(0);
    raw(&home)
        .execute_batch("UPDATE project_rules SET until_ts = 77")
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    let conn = open(&home).unwrap();
    assert_eq!(
        db::rows(&conn, "SELECT id FROM project_rules WHERE until_ts = 0", []).unwrap(),
        Vec::<Value>::new()
    );
}

#[test]
fn a_readable_database_never_gives_up_its_anchors() {
    let t = TestDir::new("wr-database", "sr-fallback");
    let home = data(&t);
    let copy = went_on(&home);
    // Any failure while the copy is made ready stands in for a full disk at that moment: it is refused, and nothing of the
    // present database is given up.
    let c = Connection::open(copies::folder(&home).join(&copy.name)).unwrap();
    c.execute_batch(
        "CREATE TRIGGER full BEFORE INSERT ON meter BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
    )
    .unwrap();
    drop(c);
    let r = put_back::put_back(&home, &copy, 1_800_000_100);
    assert!(r.is_err(), "{r:?}");
    assert!(verified(&home) && files(&home) == [copy.name]);
}

#[test]
fn a_database_that_cannot_be_written_now_is_not_a_damaged_one() {
    use std::os::unix::fs::PermissionsExt;
    let t = TestDir::new("wr-database", "sr-readonly");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let r = put_back::put_back(&home, &copy, 1_800_000_100);
    assert!(r.map_or(true, |d| d.anchors));
}

#[test]
fn going_on_after_anchors_were_lost_hides_nothing() {
    let t = TestDir::new("wr-database", "sr-after");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    let whole = bytes(&home);
    std::fs::write(&file, vec![7u8; whole.len()]).unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    for i in 0..3 {
        let r = append_as_person(&home, "workroom.start", "workroom", json!({"i": i}));
        r.unwrap();
        assert!(!verified(&home));
    }
    drop(open(&home).unwrap());
    assert!(!verified(&home));
}

#[test]
fn a_team_chat_does_not_go_on_by_itself() {
    let t = TestDir::new("wr-database", "sr-room");
    let home = data(&t);
    raw(&home).execute_batch("INSERT INTO rooms (id, name, org, created_ts, queue, current, turn, turns_left) VALUES (1, 'r', '', 1, '[2]', 1, 1, 5)").unwrap();
    let copy = went_on(&home);
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(
        all(&home, "SELECT queue, current, turn FROM rooms"),
        [json!({"queue": "[]", "current": 0, "turn": 0})]
    );
}

#[test]
fn a_linked_database_can_be_undone() {
    let t = TestDir::new("wr-database", "sr-link");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    let _ = bytes(&home);
    let real = t.path().join("elsewhere.db");
    std::fs::rename(&file, &real).unwrap();
    std::os::unix::fs::symlink(&real, &file).unwrap();
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(copies::list(&home)
        .iter()
        .any(|c| Some(&c.name) == done.aside.as_ref()));
}

#[test]
fn a_project_and_a_task_the_person_has_no_more_come_back_strict() {
    let t = TestDir::new("wr-database", "gone");
    let home = data(&t);
    raw(&home)
        .execute_batch("UPDATE projects SET lead_on = 1 WHERE id = 1; UPDATE folders SET after_finish = './deploy', ready_build = 'make' WHERE id = 1")
        .unwrap();
    let copy = went_on(&home);
    raw(&home)
        .execute_batch("DELETE FROM projects WHERE id = 1; DELETE FROM tasks WHERE id = 1")
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(
        all(
            &home,
            "SELECT lead_on, after_finish, ready_build FROM project_rows WHERE id = 1"
        ),
        [json!({"lead_on": 0, "after_finish": "", "ready_build": ""})]
    );
    assert_eq!(
        all(&home, "SELECT mode FROM tasks WHERE id = 1"),
        [json!({"mode": "ask"})]
    );
}

#[test]
fn a_damaged_page_elsewhere_keeps_the_anchors() {
    let t = TestDir::new("wr-database", "sr-page");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    let page: i64 = raw(&home)
        .query_row(
            "SELECT rootpage FROM sqlite_master WHERE name = 'rules'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mut whole = bytes(&home);
    let at = (page as usize - 1) * 4096;
    whole[at..at + 4096].fill(0xff);
    std::fs::write(&file, &whole).unwrap();
    let rec = crate::paths::record_file(&home);
    let text = std::fs::read_to_string(&rec).unwrap();
    std::fs::write(&rec, text.lines().next().unwrap().to_string() + "\n").unwrap();
    assert!(!verified(&home), "the cut is known before");
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.is_some() && done.anchors);
    assert!(!verified(&home), "and after");
    assert_eq!(
        all(&home, "SELECT * FROM rules").len(),
        0,
        "what cannot be known is strict"
    );
    assert_eq!(
        log(&raw(&home)).unwrap()[0].3["record_checked_as_before"],
        json!(true)
    );
}

#[test]
fn a_choice_between_attempts_made_since_stays_made() {
    let t = TestDir::new("wr-database", "attempts");
    let home = data(&t);
    raw(&home)
        .execute_batch(
            "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) \
               SELECT value, 1, 't', 'p', 'idle', 1 FROM json_each('[11, 12, 13, 14]'); \
             INSERT INTO tries (id, project_id, title, created_ts) VALUES (1, 1, 't', 1), (2, 1, 't', 1), (3, 1, 't', 1), (4, 1, 't', 1); \
             INSERT INTO attempts (task_id, try_id, place) VALUES (1, 1, 1), (2, 1, 2), (11, 2, 1), (12, 2, 2), (13, 3, 1), (14, 3, 2);",
        )
        .unwrap();
    // Task 1 goes in with no choice made, as an earlier Workroom finishes it.
    let copy = went_on(&home);
    raw(&home)
        .execute_batch("UPDATE tries SET state = 'kept', kept_task = 12, recorded = 1, chosen_by = 'me' WHERE id = 2; \
             DELETE FROM tries WHERE id = 4; \
             INSERT INTO tries (id, project_id, title, created_ts, state, kept_task) VALUES (4, 1, 'other work', 2, 'kept', 77)")
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(
        all(
            &home,
            "SELECT state, kept_task, recorded FROM tries ORDER BY id"
        ),
        [
            json!({"state": "kept", "kept_task": 1, "recorded": 0}),
            json!({"state": "kept", "kept_task": 12, "recorded": 1}),
            json!({"state": "open", "kept_task": 0, "recorded": 0}),
            // Its number is another work's by now.
            json!({"state": "open", "kept_task": 0, "recorded": 0}),
        ]
    );
    let second = "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen) VALUES (11, 1, 9, 1, 1, 'waits', 'c')";
    assert!(raw(&home).execute_batch(second).is_err());
}

#[test]
fn finished_work_that_waited_to_go_in_does_not_and_a_folder_is_as_it_is_now() {
    let t = TestDir::new("wr-database", "finish-line");
    let home = data(&t);
    let line = |task: i64, state: &str| {
        format!("INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen) VALUES ({task}, 1, {task}, 1, 1, '{state}', 'c');")
    };
    let half = |project: i64, seen: &str| {
        format!("INSERT INTO finish_half (project_id, task_id, seen, was, tip) VALUES ({project}, 1, '{seen}', 'w', 't');")
    };
    let waited_for = "INSERT INTO finish_command VALUES ('/run', 1, 'task', '[4]', 'failed'); \
                      UPDATE folders SET after_group = 'echo then';";
    let rows = [
        line(1, "going"),
        line(2, "waits"),
        line(3, "left"),
        line(4, "in"),
    ]
    .concat();
    raw(&home)
        .execute_batch(&(rows + waited_for + &half(1, "gone since") + &half(2, "then")))
        .unwrap();
    let copy = went_on(&home);
    raw(&home)
        .execute_batch(
            &("DELETE FROM finish_half; UPDATE folders SET after_group = 'echo now';".to_string()
                + &half(2, "now")),
        )
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(
        all(&home, "SELECT task_id, state FROM finish_line"),
        [json!({"task_id": 3, "state": "left"})]
    );
    assert_eq!(
        all(&home, "SELECT project_id, seen FROM finish_half"),
        [json!({"project_id": 2, "seen": "now"})]
    );
    assert_eq!(all(&home, "SELECT * FROM finish_command").len(), 0);
    // It runs outside the sandbox: never one that the person has changed since.
    let commands = all(&home, "SELECT DISTINCT after_group FROM folders");
    assert_eq!(commands, [json!({"after_group": "echo now"})]);
}

#[test]
fn what_a_finish_left_that_was_cut_and_not_looked_at_since_stays_known() {
    let t = TestDir::new("wr-database", "finish-cut");
    let home = data(&t);
    let copy = went_on(&home);
    raw(&home)
        .execute_batch(
            "UPDATE tasks SET base_sha = 'was' WHERE id = 7; \
             INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, tip) \
             VALUES (7, 1, 1, 1, 1, 'going', 'work', 'before'); \
             INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, tip, still) \
             VALUES (2, 3, 2, 1, 1, 'going', 'in', 'before', 'the command after Finish');",
        )
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert_eq!(all(&home, "SELECT * FROM finish_line").len(), 0);
    assert_eq!(
        all(&home, "SELECT * FROM finish_half"),
        [
            json!({"project_id": 1, "task_id": 7, "seen": "work", "was": "was", "tip": "before", "files": ""})
        ]
    );
}

/// A command that waited, or was cut and may run again, may have run after the copy was taken.
#[test]
fn a_copy_put_back_runs_no_command_of_a_workflow_by_itself() {
    let t = TestDir::new("wr-database", "commands-stopped");
    let home = data(&t);
    let set = |id: i64, flow: Value| {
        raw(&home)
            .execute(
                "UPDATE tasks SET flow = ?1 WHERE id = ?2",
                rusqlite::params![flow.to_string(), id],
            )
            .unwrap();
    };
    set(
        1,
        json!({"moves": 2, "running": {"action": "run_command", "waits": true, "n": 1}}),
    );
    set(
        2,
        json!({"running": {"action": "run_command", "again": true, "n": 1}}),
    );
    let copy = went_on(&home);
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    let flows = all(
        &home,
        "SELECT flow FROM tasks WHERE id IN (1, 2) ORDER BY id",
    );
    assert_eq!(flows.len(), 2);
    for flow in flows {
        let flow: Value = serde_json::from_str(flow["flow"].as_str().unwrap()).unwrap();
        assert!(
            flow["running"].is_null() && flow["waiting"] == "flagged",
            "{flow}"
        );
        assert!(flow["why"].as_str().unwrap().contains("may have run since"));
    }
    let kept = all(
        &home,
        "SELECT json_extract(flow, '$.moves') AS moves FROM tasks WHERE id = 1",
    );
    assert_eq!(kept, [json!({"moves": 2})]);
}

/// The rows of every table of an open database but the log of its changes, and of `project_rows` where it has one.
fn everything(conn: &Connection) -> Vec<(String, Vec<Value>)> {
    let names = "SELECT name FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' \
                 AND name != 'database_log' ORDER BY name";
    db::rows(conn, names, [])
        .unwrap()
        .iter()
        .map(|r| {
            let table = r["name"].as_str().unwrap().to_string();
            let rows = db::rows(conn, &format!("SELECT * FROM {table} ORDER BY 1, 2"), []).unwrap();
            (table, rows)
        })
        .collect()
}

/// A project as it is read, without what the first version did not say.
fn as_first(mut rows: Vec<Value>) -> Vec<Value> {
    for row in rows.iter_mut() {
        row.as_object_mut().unwrap().remove("main_folder");
    }
    rows
}

#[test]
fn a_projects_folder_becomes_a_row_and_every_project_reads_as_before_there_back_and_there_again() {
    let t = TestDir::new("wr-database", "folders");
    let home = first_version(&t);
    let states = crate::task_state::TaskState::ALL;
    let tasks: String = states
        .iter()
        .map(|s| {
            format!(
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (5, 't', 'p', '{}', 1);",
                s.as_str()
            )
        })
        .collect();
    // Every column of the folder says something else, so one that is lost or mixed up shows; and a column of a Workroom
    // from long ago, which this one does not know.
    let own: String = db::folders::COLUMNS
        .iter()
        .filter(|c| **c != "path")
        .map(|c| format!("UPDATE projects SET {c} = '{c} of ' || id WHERE id IN (1, 5);"))
        .collect();
    raw(&home)
        .execute_batch(&format!(
            "ALTER TABLE projects ADD COLUMN decision_areas TEXT NOT NULL DEFAULT ''; \
             INSERT INTO projects (id, name, path, base_branch, created_ts, lead_wakes, paused_ts, decision_areas) \
               VALUES (5, 'A \"garden\"', '/srv/people/my garden/', 'trunk', 3, 7, 9, 'ci'); \
             INSERT INTO shares (project_id, task_id, scope, folder, state, by, ts) VALUES \
               (1, 0, 'project', '/s', 'allowed', 'person', 1), (5, 1, 'task', '/q', 'asked', 'agent', 1); {own}{tasks}"
        ))
        .unwrap();
    drop(db::open_by(
        &[|_| Ok(())],
        &crate::paths::db_file(&home),
        |_, _| Ok(()),
        |()| json!({}),
    ));
    let before = everything(&raw(&home));
    let of = |all: &[(String, Vec<Value>)], table: &str| {
        all.iter().find(|(t, _)| t == table).unwrap().1.clone()
    };
    let holds = |home: &Path| {
        let now = everything(&raw(home));
        assert_eq!(as_first(of(&now, "project_rows")), of(&before, "projects"));
        for (table, rows) in &before {
            if table != "projects" {
                assert_eq!(&of(&now, table), rows, "{table}");
            }
        }
        assert_eq!(
            all(
                home,
                "SELECT project_id, folder_id, may FROM project_folders"
            ),
            [1, 2, 5].map(|n| json!({"project_id": n, "folder_id": n, "may": "change"}))
        );
        assert_eq!(
            all(home, "SELECT name FROM folders ORDER BY id"),
            ["b", "", "my garden"].map(|n| json!({"name": n}))
        );
    };
    drop(open(&home).unwrap());
    holds(&home);
    assert_eq!(db::version(&raw(&home)).unwrap(), db::VERSION);
    drop(open(&home).unwrap());
    let copy = copies::list(&home).remove(0);
    assert_eq!((copies::list(&home).len(), copy.version), (1, 1));

    // Back: the database of the first version, for the Workroom of then, with its projects as they were.
    put_back::put_back(&home, &copy, 9).unwrap();
    let back = everything(&raw(&home));
    assert_eq!(db::version(&raw(&home)).unwrap(), 1);
    let mut paused = of(&before, "projects");
    for p in paused.iter_mut().filter(|p| p["kind"] == "") {
        p["paused_ts"] = json!(9);
    }
    assert_eq!(of(&back, "projects"), paused);
    assert_eq!(of(&back, "shares"), of(&before, "shares"));

    // And there again. A number of a project is given once, also over the change.
    raw(&home)
        .execute_batch("DELETE FROM projects WHERE id = 5")
        .unwrap();
    let conn = open(&home).unwrap();
    assert_eq!(
        as_first(db::rows(&conn, "SELECT * FROM project_rows ORDER BY id", []).unwrap()),
        paused[..2]
    );
    let next = crate::project_folder::for_a_test(&conn, "n", "/n").unwrap();
    assert_eq!(next, 6);
}

#[test]
fn what_the_person_turned_off_stays_off_in_a_copy_from_before_the_folder_was_a_row() {
    let t = TestDir::new("wr-database", "folders-off");
    let home = first_version(&t);
    raw(&home)
        .execute_batch(
            "UPDATE projects SET after_finish = './deploy ' || id, ready_build = 'make', ready_said = 'old', lead_on = 1, lead_wakes = 100",
        )
        .unwrap();
    drop(open(&home).unwrap());
    // Folders are not numbered as projects are for good, so the change must not go by that.
    raw(&home)
        .execute_batch(
            "UPDATE folders SET after_finish = '', ready_build = '' WHERE id = 1; \
             UPDATE folders SET after_finish = 'changed', ready_said = 'new' WHERE id = 2; \
             UPDATE projects SET lead_on = 0, lead_wakes = 5 WHERE id = 1; \
             DROP TRIGGER projects_main_folder_other; DROP TRIGGER project_folders_main_kept; DELETE FROM project_folders; \
             UPDATE projects SET main_folder = 9 WHERE id = 1; UPDATE projects SET main_folder = 1 WHERE id = 2; \
             UPDATE folders SET id = 9 WHERE id = 1; UPDATE folders SET id = 1 WHERE id = 2;",
        )
        .unwrap();
    let said = "after_finish, ready_build, ready_said, lead_on, lead_wakes";
    let off = [
        json!({"after_finish": "", "ready_build": "", "ready_said": "old", "lead_on": 0, "lead_wakes": 5}),
        json!({"after_finish": "changed", "ready_build": "make", "ready_said": "new", "lead_on": 1, "lead_wakes": 100}),
    ];
    let copy = copies::list(&home).remove(0);
    put_back::put_back(&home, &copy, 9).unwrap();
    assert_eq!(
        all(&home, &format!("SELECT {said} FROM projects ORDER BY id")),
        off
    );
    // The other way: a copy with the folder apart, put back over a database of the first version.
    let t = TestDir::new("wr-database", "folders-off-newer");
    let newer = data(&t);
    raw(&newer)
        .execute_batch("UPDATE folders SET after_finish = './deploy', ready_build = 'make'")
        .unwrap();
    let copy = copies::make(&raw(&newer), &newer, db::VERSION, 1).unwrap();
    std::fs::copy(crate::paths::db_file(&home), crate::paths::db_file(&newer)).unwrap();
    put_back::put_back(&newer, &copy, 9).unwrap();
    assert_eq!(
        all(
            &newer,
            "SELECT after_finish, ready_build FROM project_rows ORDER BY id"
        ),
        [
            json!({"after_finish": "", "ready_build": ""}),
            json!({"after_finish": "changed", "ready_build": "make"}),
        ]
    );
}

#[test]
fn what_was_turned_off_stays_off_where_an_older_workroom_added_its_columns_to_projects() {
    let t = TestDir::new("wr-database", "folders-off-stray");
    let home = data(&t);
    raw(&home)
        .execute_batch(
            "UPDATE folders SET after_finish = './deploy', ready_build = 'make'; \
             ALTER TABLE projects ADD COLUMN after_finish TEXT NOT NULL DEFAULT ''; \
             ALTER TABLE projects ADD COLUMN ready_build TEXT NOT NULL DEFAULT '';",
        )
        .unwrap();
    let copy = copies::make(&raw(&home), &home, db::VERSION, 1).unwrap();
    raw(&home)
        .execute_batch("UPDATE folders SET after_finish = '', ready_build = ''")
        .unwrap();
    put_back::put_back(&home, &copy, 9).unwrap();
    assert_eq!(
        all(
            &home,
            "SELECT after_finish, ready_build FROM folders WHERE id = 1"
        ),
        [json!({"after_finish": "", "ready_build": ""})]
    );
}

#[test]
fn who_is_a_person_now_stays_one_when_an_older_copy_is_put_back() {
    let t = TestDir::new("wr-database", "people");
    let home = data(&t);
    let ids = |home: &Path| all(home, "SELECT id, name, computer FROM people ORDER BY id");
    let first = crate::people::own(&raw(&home)).unwrap();
    // One copy from before there were people, one that names another as the one who runs this computer.
    let before = {
        let conn = raw(&home);
        conn.execute_batch("ALTER TABLE people RENAME TO kept_aside")
            .unwrap();
        let version = db::version(&conn).unwrap();
        let copy = copies::make(&conn, &home, version, 1_800_000_000).unwrap();
        conn.execute_batch("ALTER TABLE kept_aside RENAME TO people")
            .unwrap();
        copy
    };
    let other = copies::make(
        &raw(&home),
        &home,
        db::version(&raw(&home)).unwrap(),
        1_800_000_001,
    )
    .unwrap();
    raw(&home)
        .execute_batch(
            "UPDATE people SET computer = 0, name = 'Ada', removed_ts = 5; \
             INSERT INTO people (id, name, computer, created_ts) VALUES ('new', 'Ben', 1, 9);",
        )
        .unwrap();
    let now = ids(&home);
    assert_eq!(now.len(), 2);
    for (copy, at) in [(&before, 1_800_000_100), (&other, 1_800_000_200)] {
        put_back::put_back(&home, copy, at).unwrap();
        assert_eq!(ids(&home), now);
        assert_eq!(crate::people::own(&raw(&home)).unwrap(), "new");
        assert_eq!(
            all(&home, "SELECT id FROM people WHERE removed_ts > 0"),
            [json!({"id": first})]
        );
    }
}

#[test]
fn people_stay_who_they_are_when_another_part_of_the_database_is_damaged() {
    // The page of this table is overwritten: whether the people can still be read then.
    for (table, kept) in [("rules", true), ("people", false)] {
        let t = TestDir::new("wr-database", &format!("damaged-{table}"));
        let home = data(&t);
        let id = crate::people::own(&raw(&home)).unwrap();
        let work = all(&home, UIDS);
        // The copy a first start with people makes: from before them.
        let conn = raw(&home);
        let version = db::version(&conn).unwrap();
        let old = home.join("old.db");
        std::fs::copy(crate::paths::db_file(&home), &old).unwrap();
        let before = Connection::open(&old).unwrap();
        without_uids(&before);
        before.execute_batch("DROP TABLE people").unwrap();
        let copy = copies::make(&before, &home, version, 1_800_000_000).unwrap();
        drop(before);
        std::fs::remove_file(&old).unwrap();
        let page: i64 = conn
            .query_row(
                "SELECT rootpage FROM sqlite_master WHERE name = ?1",
                [table],
                |r| r.get(0),
            )
            .unwrap();
        drop(conn);
        let mut whole = bytes(&home);
        let at = (page as usize - 1) * 4096;
        whole[at..at + 4096].fill(0xff);
        std::fs::write(crate::paths::db_file(&home), &whole).unwrap();
        let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
        assert!(done.unread.is_some() && done.anchors, "{table}");
        drop(open(&home).unwrap());
        let now = crate::people::own(&raw(&home)).unwrap();
        assert_eq!(now == id, kept, "{table}");
        assert_eq!(all(&home, UIDS), work, "{table}");
    }
}

/// There are never two of one person: the page's account is not in the database and outlives it. Whoever it names runs the
/// computer again from the next start, whether an older copy was put back or the database was made anew.
#[test]
fn the_accounts_person_comes_back_when_the_database_no_longer_knows_them() {
    for way in ["damaged", "made anew"] {
        let t = TestDir::new("wr-database", &format!("account-{}", way.replace(' ', "-")));
        let home = data(&t);
        let settings = t.join("page").join("config.toml");
        let made_up = crate::password::random_hex::<16>().unwrap(); // leak-gate: allow password module call, no secret
        crate::password::choose(Some(&settings), &made_up).unwrap(); // leak-gate: allow password module call, no secret
                                                                     // As a start does it (`api/mod.rs`).
        let start = || {
            drop(open(&home).unwrap());
            let named = signin::account::named(Some(&settings)).unwrap();
            let file = crate::paths::db_file(&home);
            let own = crate::people::at_start(&file, named.as_deref()).unwrap();
            let sign_ins = signin::SignIns::new(Some(settings.clone()));
            sign_ins.belongs_to(&own);
            (own, sign_ins.account().unwrap().unwrap().person)
        };
        let (id, account) = start();
        assert_eq!(id, account);

        if way == "damaged" {
            let conn = raw(&home);
            conn.execute_batch("ALTER TABLE people RENAME TO kept_aside")
                .unwrap();
            let version = db::version(&conn).unwrap();
            let copy = copies::make(&conn, &home, version, 1_800_000_000).unwrap();
            conn.execute_batch("ALTER TABLE kept_aside RENAME TO people")
                .unwrap();
            let page: i64 = conn
                .query_row(
                    "SELECT rootpage FROM sqlite_master WHERE name = 'people'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            drop(conn);
            let mut whole = bytes(&home);
            let at = (page as usize - 1) * 4096;
            whole[at..at + 4096].fill(0xff);
            std::fs::write(crate::paths::db_file(&home), &whole).unwrap();
            put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
        } else {
            for end in ["", "-wal", "-shm"] {
                let mut file = crate::paths::db_file(&home).into_os_string();
                file.push(end);
                let _ = std::fs::remove_file(file);
            }
        }
        drop(open(&home).unwrap());
        let just_made = crate::people::own(&raw(&home)).unwrap();
        assert_ne!(just_made, id, "{way}: another is made meanwhile");
        for _ in 0..2 {
            assert_eq!(start(), (id.clone(), id.clone()), "{way}");
            let mut people = all(&home, "SELECT id, name, computer FROM people");
            people.sort_by_key(|p| p["computer"].as_i64());
            assert_eq!(
                people,
                [
                    json!({"id": just_made, "name": "", "computer": 0}),
                    json!({"id": id, "name": "", "computer": 1})
                ],
                "{way}"
            );
        }
    }
}

#[test]
fn work_from_before_people_were_kept_names_nobody_and_the_record_still_holds() {
    let t = TestDir::new("wr-database", "before-people");
    let home = first_version(&t);
    append_as_person(&home, "task.create", "task/1", json!({})).unwrap();
    drop(db::open(&crate::paths::db_file(&home)).unwrap());
    for table in [
        "tasks",
        "turns",
        "queued",
        "rules",
        "project_rules",
        "permissions",
        "resume_after_limit",
    ] {
        let rows = all(&home, &format!("SELECT person_id FROM {table}"));
        assert!(!rows.is_empty(), "{table}");
        assert!(
            rows.iter().all(|r| r["person_id"] == ""),
            "{table}: {rows:?}"
        );
    }
    assert_eq!(
        all(&home, "SELECT name, computer FROM people"),
        [json!({"name": "", "computer": 1})]
    );
    assert!(verified(&home));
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

#[test]
fn work_that_is_there_now_keeps_its_id_when_an_older_copy_is_put_back() {
    let t = TestDir::new("wr-database", "uid");
    let home = data(&t);
    let now = all(&home, UIDS);
    // A copy from before there were such ids, with a task that is not there now.
    let old = home.join("old.db");
    std::fs::copy(crate::paths::db_file(&home), &old).unwrap();
    let conn = Connection::open(&old).unwrap();
    without_uids(&conn);
    conn.execute(
        "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (5, 1, 'Gone', 'p', 'idle', 1)",
        [],
    )
    .unwrap();
    let copy = copies::make(&conn, &home, db::version(&conn).unwrap(), 1_800_000_000).unwrap();
    drop(conn);
    std::fs::remove_file(&old).unwrap();

    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    drop(db::open(&crate::paths::db_file(&home)).unwrap());
    let then = all(&home, UIDS);
    assert!(now.iter().all(|row| then.contains(row)), "{now:?} {then:?}");
    let came: Vec<_> = then.iter().filter(|row| !now.contains(row)).collect();
    assert_eq!(came.len(), 1, "{came:?}");
    assert!(came[0]["id"] == 5 && came[0]["uid"].as_str().unwrap().len() == 36);
}

#[test]
fn a_task_and_a_project_keep_the_id_the_record_names_when_the_database_cannot_be_read() {
    let t = TestDir::new("wr-database", "uid-record");
    let home = data(&t);
    let old = home.join("old.db");
    std::fs::copy(crate::paths::db_file(&home), &old).unwrap();
    let conn = Connection::open(&old).unwrap();
    without_uids(&conn);
    let copy = copies::make(&conn, &home, db::version(&conn).unwrap(), 1_800_000_000).unwrap();
    drop(conn);
    std::fs::remove_file(&old).unwrap();
    let ids = |what: &str| {
        all(
            &home,
            &format!("SELECT id, uid FROM {what} WHERE id < 3 ORDER BY id"),
        )
    };
    let (tasks, projects) = (ids("tasks"), ids("projects"));
    let own = || crate::uid::own(&raw(&home)).unwrap().unwrap();
    let workroom = own();
    append_as_person(
        &home,
        "workroom.start",
        "workroom",
        json!({"uid": workroom}),
    )
    .unwrap();
    // The last entry of a task names the id of another one, as no Workroom writes it: that one is not given twice.
    let named = [
        ("project/1", &projects[0]),
        ("project/2", &projects[1]),
        ("task/1", &tasks[0]),
        ("task/2", &tasks[0]),
    ];
    for (subject, row) in named {
        append_as_person(&home, "task.create", subject, json!({"uid": row["uid"]})).unwrap();
    }
    let len = bytes(&home).len();
    std::fs::write(crate::paths::db_file(&home), vec![7u8; len]).unwrap();
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.is_some());
    drop(open(&home).unwrap());
    assert_eq!(ids("projects"), projects);
    assert_eq!(own(), workroom);
    let now = ids("tasks");
    assert_eq!(now[0], tasks[0]);
    assert!(now[1]["uid"] != tasks[0]["uid"] && now[1]["uid"].as_str().unwrap().len() == 36);
}

#[test]
fn work_keeps_its_id_when_a_copy_from_before_the_folder_was_a_row_is_put_back() {
    let t = TestDir::new("wr-database", "uid-first");
    let home = first_version(&t);
    drop(open(&home).unwrap());
    // Its folder gets another: that copy has no row for one, and nothing outside the database names it.
    let work = || {
        let mut rows = all(&home, UIDS);
        rows.retain(|r| r["t"] != "f");
        rows
    };
    let now = work();
    let copy = copies::list(&home).remove(0);
    assert_eq!(copy.version, 1);
    for at in [1_800_000_100, 1_800_000_200] {
        put_back::put_back(&home, &copy, at).unwrap();
        drop(open(&home).unwrap());
        assert_eq!(work(), now);
    }
}

/// Of a copy that does not know yet which files a person merges, GitHub merges nothing by itself.
#[test]
fn a_copy_without_the_files_a_person_merges_lets_github_merge_nothing() {
    let t = TestDir::new("wr-database", "sr-hold");
    let home = data(&t);
    raw(&home)
        .execute_batch(
            "UPDATE folders SET finish_by = 'pull_request', finish_merge = 'rules' WHERE id = 1; \
             UPDATE tasks SET state = 'idle' WHERE id IN (1, 2); \
             DROP VIEW project_rows; ALTER TABLE folders DROP COLUMN finish_hold;",
        )
        .unwrap();
    let copy = copies::make(&raw(&home), &home, db::VERSION, 1_800_000_000).unwrap();
    drop(db::open(&crate::paths::db_file(&home)).unwrap());
    raw(&home)
        .execute_batch("UPDATE folders SET finish_hold = 'Makefile' WHERE id = 1")
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    drop(db::open(&crate::paths::db_file(&home)).unwrap());
    let sql = "SELECT finish_by, finish_merge, finish_hold FROM project_rows WHERE id = 1";
    assert_eq!(
        all(&home, sql),
        [json!({"finish_by": "pull_request", "finish_merge": "", "finish_hold": ""})]
    );
    // One that knows them gets those of now, and GitHub goes on.
    let set = "UPDATE folders SET finish_merge = 'rules', finish_hold = 'a' WHERE id = 1";
    raw(&home).execute_batch(set).unwrap();
    let copy = copies::make(&raw(&home), &home, db::VERSION, 1_800_000_200).unwrap();
    raw(&home)
        .execute_batch("UPDATE folders SET finish_hold = 'b' WHERE id = 1")
        .unwrap();
    put_back::put_back(&home, &copy, 1_800_000_300).unwrap();
    assert_eq!(
        all(&home, sql),
        [json!({"finish_by": "pull_request", "finish_merge": "rules", "finish_hold": "b"})]
    );
}
