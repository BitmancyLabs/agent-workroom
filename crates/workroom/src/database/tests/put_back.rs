// A copy is put back, and the work it brings back.

use serde_json::json;
use testdir::TestDir;

use super::*;

#[test]
fn what_the_answers_were_given_for_is_as_it_is_now_as_the_answers_are() {
    for (damaged, left) in [(false, vec![json!({"stage": "now"})]), (true, vec![])] {
        let t = TestDir::new("wr-database", &format!("given-for-{damaged}"));
        let home = data(&t);
        let set = |stage: &str| {
            let sql = "INSERT OR REPLACE INTO upkeep (name, stage, ts) VALUES (?1, ?2, 1)";
            raw(&home).execute(sql, [GIVEN_FOR, stage]).unwrap();
        };
        set("then");
        let copy = went_on(&home);
        set("now");
        if damaged {
            std::fs::write(crate::paths::db_file(&home), [7u8; 9000]).unwrap();
        }
        put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
        let sql = format!("SELECT stage FROM upkeep WHERE name = '{GIVEN_FOR}'");
        assert_eq!(all(&home, &sql), left);
    }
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
fn what_searches_used_still_counts_after_a_copy_is_put_back_also_one_from_before_there_were_any() {
    for before in [false, true] {
        let t = TestDir::new("wr-database", "put-back-searches");
        let home = data(&t);
        let add = "INSERT INTO searches (started_ts, task_id, project_id, org, account, workflow, state, cost_usd) VALUES";
        raw(&home)
            .execute_batch(if before {
                "DROP TABLE searches"
            } else {
                "INSERT INTO searches (started_ts, task_id, project_id, org, account, workflow, cost_usd) \
                 VALUES (1, 1, 1, '', 'a', '', 1.0)"
            })
            .unwrap();
        let copy = went_on(&home);
        // The next start makes the table where it is missing.
        drop(open(&home).unwrap());
        raw(&home)
            .execute_batch(&format!(
                "UPDATE searches SET state = 'done', cost_usd = 2.0; {add} (9, 1, 1, '', 'a', '', 'done', 5.0)"
            ))
            .unwrap();
        put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
        drop(open(&home).unwrap());
        let used = if before { 5.0 } else { 7.0 };
        assert_eq!(
            all(
                &home,
                "SELECT sum(cost_usd) AS c, sum(state = 'running') AS n FROM searches"
            ),
            [json!({"c": used, "n": 0})],
            "a copy from before there were searches: {before}"
        );
    }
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

/// The database that was there is the way back from a put-back, which names it, also where the clock was ahead before.
#[test]
fn the_database_put_aside_just_now_stays_also_where_the_clock_went_back() {
    let t = TestDir::new("wr-database", "aside-clock-back");
    let home = data(&t);
    let copy = went_on(&home);
    let now = 1_800_000_100;
    for days in [3, 2] {
        let done = put_back::put_back(&home, &copy, now + days * 86_400).unwrap();
        assert!(done.removed.is_empty(), "{:?}", done.removed);
    }
    let done = put_back::put_back(&home, &copy, now).unwrap();
    let (aside, there) = (done.aside.unwrap(), files(&home));
    assert!(
        there.contains(&aside) && !done.removed.contains(&aside),
        "{aside} is named, and the folder holds {there:?}"
    );
    assert_eq!((done.removed.len(), there.len()), (1, 3));
}
