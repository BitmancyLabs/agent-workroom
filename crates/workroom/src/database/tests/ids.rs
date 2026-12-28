// Numbers and ids that go on, and ids that work keeps.

use std::path::Path;

use rusqlite::Connection;
use serde_json::json;
use testdir::TestDir;

use super::*;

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
