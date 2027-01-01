// A database is copied before it is changed: versions, and copies that can not be kept.

use std::path::Path;

use rusqlite::Connection;
use serde_json::{json, Value};
use testdir::TestDir;

use super::*;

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

/// The copy of a change is the way back from it (the log names it), also where the clock was ahead at the updates before.
#[test]
fn the_copy_just_made_stays_also_where_the_clock_went_back() {
    let t = TestDir::new("wr-database", "clock-back");
    let home = data(&t);
    older(&home);
    // As many as starts that were cut leave at most, so that it has to hold before the change and after it.
    for days in [1, 2, 3] {
        copies::make(&raw(&home), &home, 0, crate::clock::now() + days * 86_400).unwrap();
    }
    let conn = open(&home).unwrap();
    let named = log(&conn).unwrap()[0].3["copy"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        copies::folder(&home).join(&named).exists(),
        "the log names {named} as the way back, and the folder holds {:?}",
        files(&home)
    );
    assert_eq!(files(&home).len(), 2, "no more stay than before");
}
