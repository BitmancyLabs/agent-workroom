// What stays as it is now when a copy is put back: settings taken back since, work sent online, and the rest.

use serde_json::json;
use testdir::TestDir;

use super::*;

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
