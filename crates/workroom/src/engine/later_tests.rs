use super::super::whose_move::tests::{at_rest, engine, moves, project, said, sql};
use super::*;

fn later(e: &Engine, id: i64, body: Value) -> Value {
    e.put_later(id, &body)
        .unwrap_or_else(|why| panic!("{}", why.text))
}

fn refused(e: &Engine, id: i64, body: Value) -> String {
    e.put_later(id, &body).unwrap_err().text
}

/// Another turn of the task, that has ended as `state`.
fn turn(e: &Engine, id: i64, state: &str) {
    let text = format!(
        "INSERT INTO turns (session_id, prompt, state, started_ts, ended_ts) \
         SELECT id, 'p', '{state}', 2, 2 FROM sessions WHERE task_id = ?1"
    );
    sql(e, &text, id);
}

fn ask(e: &Engine, id: i64) {
    sql(e, "INSERT INTO permissions (task_id, session_id, turn_id, request_id, tool, input, state, asked_ts) \
            VALUES (?1, 1, 1, 'r', 'Bash', '{}', 'pending', 1)", id);
}

fn check(e: &Engine, id: i64, state: &str) {
    let text = format!(
        "INSERT INTO checks (task_id, project_id, head, command, by, state, started_ts) \
         VALUES (?1, 1, 'a', 'x', 'workroom', '{state}', 1)"
    );
    sql(e, &text, id);
}

/// Its time has come, however far ahead it was.
fn time_passes(e: &Engine, id: i64) {
    let text =
        "UPDATE tasks SET later = json_set(later, '$.until', 5) WHERE id = ?1 AND later != ''";
    sql(e, text, id);
}

fn bell(e: &Engine) -> Vec<String> {
    let all = e.notices_view(None).unwrap();
    let unread = |n: &&Value| n["read_ts"] == 0;
    let title = |n: &Value| n["title"].as_str().unwrap().to_string();
    let rows = all["notices"].as_array().unwrap();
    rows.iter().filter(unread).map(title).collect()
}

fn count(e: &Engine) -> i64 {
    e.state().unwrap()["needs_you"]["count"].as_i64().unwrap()
}

#[test]
fn what_is_put_aside_is_nobodys_move_and_stands_where_it_stood() {
    let (_dir, e) = engine("later-aside", "");
    let p = project(&e);
    let (id, other) = (at_rest(&e, p, ""), at_rest(&e, p, ""));
    let task = e.row("tasks", id).unwrap();
    e.notice_ready(&task, "ready-1".into(), "Done.");
    assert_eq!((count(&e), bell(&e).len()), (2, 1));
    let before = said(&e, id);
    let until = now() + 3600;
    later(&e, id, json!({ "until": until }));
    let aside = said(&e, id);
    assert_eq!((&aside["who"], &aside["why"]), (&json!(""), &before["why"]));
    assert_eq!(aside["later"]["until"], until);
    assert_eq!((count(&e), bell(&e).len()), (1, 0));
    // `workroom task` says the same, and where it stands as before.
    let status = e.task_status(id, 0).unwrap();
    assert_eq!(status["needs_you"], false);
    assert_eq!(
        status["standing"],
        e.task_status(other, 0).unwrap()["standing"]
    );
    assert_eq!(status["move"]["later"]["until"], until);
    // The clock leaves it alone, and it comes back when it is asked to, as if nothing had been.
    e.moves_tick();
    assert_eq!(said(&e, id), aside);
    later(&e, id, json!({"later": false}));
    assert_eq!(said(&e, id), before);
    assert_eq!(count(&e), 2);
}

#[test]
fn at_its_time_it_is_back_and_the_bell_says_so_once() {
    let (_dir, e) = engine("later-time", "");
    let p = project(&e);
    let id = at_rest(&e, p, "");
    later(&e, id, json!({"until": now() + 3600}));
    time_passes(&e, id);
    // Before the clock has looked, as after it.
    for _ in 0..3 {
        let back = said(&e, id);
        assert_eq!(back["who"], "you");
        assert!(back["put_aside"].as_i64().unwrap() > 0, "{back}");
        assert!(back["later"].is_null());
        e.moves_tick();
        assert_eq!(bell(&e), ["t is back"]);
    }
    // Read, it is not told again; put aside once more, it is.
    sql(&e, "UPDATE notices SET read_ts = 1 WHERE task_id = ?1", id);
    e.moves_tick();
    assert!(bell(&e).is_empty());
    sql(
        &e,
        "UPDATE tasks SET later = json_set(later, '$.since', 7) WHERE id = ?1",
        id,
    );
    later(&e, id, json!({"until": now() + 3600}));
    assert_eq!(said(&e, id)["who"], "");
}

/// A time that passes while nothing on the task waits for the person: there is nothing to come back to.
#[test]
fn a_time_that_passes_while_its_agent_works_is_told_to_nobody() {
    let (_dir, e) = engine("later-works", "");
    let p = project(&e);
    let id = at_rest(&e, p, "");
    later(&e, id, json!({"until": now() + 3600}));
    sql(&e, "UPDATE tasks SET state = 'working' WHERE id = ?1", id);
    e.moves_tick();
    assert_ne!(e.row("tasks", id).unwrap()["later"], "");
    time_passes(&e, id);
    e.moves_tick();
    assert_eq!(e.row("tasks", id).unwrap()["later"], "");
    assert!(bell(&e).is_empty());
}

#[test]
fn only_what_is_new_brings_it_back_early() {
    let (_dir, e) = engine("later-new", "");
    let p = project(&e);
    let made = |more: &str| {
        let id = at_rest(&e, p, more);
        later(&e, id, json!({}));
        assert_eq!(said(&e, id)["later"]["until"], 0);
        id
    };
    let who = |id: i64| said(&e, id)["who"].as_str().unwrap().to_string();
    // Another turn that ended, also as the one before did; one that failed; and a question of the next.
    for state in ["done", "failed", "interrupted"] {
        let id = made("");
        turn(&e, id, state);
        assert_eq!(who(id), "you", "{state}");
    }
    let id = made("");
    ask(&e, id);
    assert_eq!(who(id), "you");
    // It is given to the person.
    let id = made("");
    e.hand_over(id, &maker::Driver::Named("nightly".into()), "look")
        .unwrap();
    assert_eq!(who(id), "you");
    // Its check fails; once that was seen too, the same failure is not news, and the next one is.
    let id = made("head_sha = 'a'");
    check(&e, id, "passed");
    assert_eq!(who(id), "");
    check(&e, id, "failed");
    assert_eq!(who(id), "you");
    later(&e, id, json!({}));
    assert_eq!(who(id), "");
    check(&e, id, "failed");
    assert_eq!(who(id), "you");
    // Sent back out of the line of finished work.
    let id = made("");
    sql(&e, "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, why) VALUES (?1, 1, 1, 9, 1, 'left', 'a', 'x')", id);
    assert_eq!(who(id), "you");
    assert!(said(&e, id)["put_aside"].is_null());
}

/// Its workflow has the failure, so it has no place in the line: the task's own mark names which Finish it was.
#[test]
fn a_second_finish_that_did_not_go_in_brings_it_back() {
    let (_dir, e) = engine("later-kept-out", "");
    let id = at_rest(&e, project(&e), "");
    let kept_out = |head: &str| {
        let text = format!(
            "UPDATE tasks SET kept_out = json_object('why', 'x', 'head', '{head}') WHERE id = ?1"
        );
        sql(&e, &text, id);
        said(&e, id)
    };
    assert_eq!(kept_out("a")["why"], "sent_back");
    later(&e, id, json!({}));
    assert_eq!(kept_out("a")["who"], "");
    assert_eq!(kept_out("b")["who"], "you");
}

/// What came between the look and the press the person has not seen: nothing is put aside with it.
#[test]
fn what_came_while_the_menu_was_open_is_not_put_aside_unseen() {
    let (_dir, e) = engine("later-shown", "");
    let p = project(&e);
    let id = at_rest(&e, p, "head_sha = 'a'");
    let shown = said(&e, id)["waits_for"].clone();
    assert_eq!(shown.as_array().unwrap().len(), 1, "{shown}");
    check(&e, id, "failed");
    let why = refused(&e, id, json!({"waits_for": shown}));
    assert!(why.contains("Look at it again"), "{why}");
    assert_eq!(count(&e), 1);
    // Looked at again it goes, and another time can be chosen while it is put aside.
    for body in [json!({}), json!({"until": now() + 60})] {
        let mut body = body;
        body["waits_for"] = said(&e, id)["waits_for"].clone();
        later(&e, id, body);
        assert_eq!(count(&e), 0);
    }
}

/// The same trouble online has the same name each time: once it was over, it is news again.
#[test]
fn what_went_wrong_online_again_brings_it_back() {
    let (_dir, e) = engine("later-online", "");
    let p = project(&e);
    let id = at_rest(&e, p, "");
    sql(&e, "INSERT INTO pull_requests (task_id, project_id, state, repo, base, branch, number, seen, sent, way, since) \
             VALUES (?1, 1, 'open', 'o/r', 'main', 'b', 7, 'a', 'a', 'checks', 1)", id);
    assert_eq!(said(&e, id)["why"], "online_back");
    later(&e, id, json!({}));
    e.moves_tick();
    assert_eq!(count(&e), 0);
    sql(
        &e,
        "UPDATE pull_requests SET way = '' WHERE task_id = ?1",
        id,
    );
    assert_eq!(said(&e, id)["why"], "online");
    e.moves_tick();
    sql(
        &e,
        "UPDATE pull_requests SET way = 'checks' WHERE task_id = ?1",
        id,
    );
    assert_eq!(count(&e), 1);
}

/// Two questions, of which the person had seen one: with the new one answered, the old one does not hide the task again.
#[test]
fn a_new_question_brings_it_back_for_good() {
    let (_dir, e) = engine("later-ask", "");
    let p = project(&e);
    let id = at_rest(&e, p, "state = 'working'");
    let pending = |n: i64| {
        let mut row = e.row("tasks", id).unwrap();
        row["pending"] = json!(n);
        e.move_of(&row, &waits::HoldsAll::default(), None)["who"].clone()
    };
    ask(&e, id);
    assert_eq!(pending(1), "you");
    later(&e, id, json!({}));
    assert_eq!(pending(1), "");
    assert_eq!(count(&e), 0);
    ask(&e, id);
    assert_eq!(pending(2), "you");
    e.moves_tick();
    sql(&e, "UPDATE permissions SET state = 'allowed' WHERE task_id = ?1 AND id = (SELECT MAX(id) FROM permissions)", id);
    assert_eq!(pending(1), "you");
}

#[test]
fn a_folder_asked_for_is_put_aside_with_its_task() {
    let (_dir, e) = engine("later-folder", "");
    let p = project(&e);
    let id = at_rest(&e, p, "");
    let folder = "INSERT INTO shares (project_id, task_id, what, state, by, ts) VALUES (1, ?1, 'x', 'asked', 'agent', 1)";
    sql(&e, folder, id);
    assert_eq!(count(&e), 1);
    later(&e, id, json!({}));
    let state = e.state().unwrap();
    assert_eq!(state["needs_you"]["count"], 0);
    assert_eq!(state["shares"][0]["put_aside"], true);
    sql(&e, folder, id);
    let state = e.state().unwrap();
    assert_eq!(state["needs_you"]["count"], 2);
    assert_eq!(state["shares"][0]["put_aside"], false);
}

/// What the person does on the task ends it, and so does its own end.
#[test]
fn whoever_takes_the_task_up_again_has_put_nothing_aside() {
    let (_dir, e) = engine("later-over", "");
    let p = project(&e);
    let aside = || {
        let id = at_rest(&e, p, "");
        later(&e, id, json!({}));
        id
    };
    let kept = |id: i64| e.row("tasks", id).unwrap()["later"].clone();
    let id = aside();
    e.archive(id, &json!({})).unwrap();
    assert_eq!(kept(id), "");
    e.archive(id, &json!({"archived": false})).unwrap();
    assert_eq!(said(&e, id)["who"], "you");
    for state in [TaskState::Merged, TaskState::Done, TaskState::Discarded] {
        let id = aside();
        e.set_task(id, state, "");
        assert_eq!(kept(id), "", "{state:?}");
        assert!(refused(&e, id, json!({})).contains("closed"));
    }
    // In the line of finished work, and taken out of it again.
    let id = aside();
    sql(&e, "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen) VALUES (?1, 1, 1, 9, 1, 'waits', 'a')", id);
    e.moves_tick();
    assert_eq!(kept(id), "");
    // Not what Workroom does by itself.
    let id = aside();
    e.set_task(id, TaskState::Working, "");
    e.set_task(id, TaskState::Idle, "");
    assert_ne!(kept(id), "");
}

#[test]
fn what_cannot_be_put_aside_says_why() {
    let (_dir, e) = engine("later-not", "");
    let p = project(&e);
    let id = at_rest(&e, p, "");
    assert!(refused(&e, id, json!({"until": now() - 1})).contains("over already"));
    assert!(refused(&e, id, json!({"until": now() + 400 * DAY})).contains("more than a year"));
    assert!(refused(&e, id, json!({"until": "tomorrow"})).contains("seconds"));
    assert!(refused(&e, id, json!({"later": "no"})).contains("true or false"));
    assert!(e.put_later(999, &json!({"later": false})).is_err());
    // Nothing on it waits for the person: it works, or somebody else looks at it next.
    let works = at_rest(&e, p, "state = 'working'");
    let theirs = at_rest(&e, p, &format!("driver = 'script', driver_ts = {}", now()));
    for id in [works, theirs] {
        assert!(refused(&e, id, json!({})).contains("doesn't need you now"));
    }
    // The line of finished work stands still on it.
    sql(&e, "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, still) VALUES (?1, 1, 1, 9, 1, 'waits', 'a', 'x')", id);
    assert_eq!(said(&e, id)["why"], "line_stands");
    assert!(said(&e, id)["not_later"]
        .as_str()
        .unwrap()
        .contains("behind it"));
    assert!(refused(&e, id, json!({})).contains("behind it"));
}

/// What a move of its workflow would do without the person: it is back before that, whatever time they picked.
#[test]
fn it_is_back_before_its_step_moves_it_on() {
    let (_dir, e) = engine("later-limit", "");
    let p = project(&e);
    let id = at_rest(&e, p, "workflow = 'own', workflow_sha = 'v', step = 'look'");
    let parsed = json!({"steps": [{"id": "look", "stall_secs": 7200, "on_stall": "end", "stall_after": "2h"}]});
    e.db(|c| {
        db::exec(
            c,
            "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('v', 'own', '', ?1, 1)",
            params![parsed.to_string()],
        )
    })
    .unwrap();
    let on = said(&e, id)["goes_on"].as_i64().unwrap();
    assert!((on - now() - 7200).abs() < 30, "{on}");
    for body in [json!({}), json!({"until": now() + 5 * DAY})] {
        let until = later(&e, id, body)["later"]["until"].as_i64().unwrap();
        assert!((3500..=3600).contains(&(on - until)), "{until} {on}");
    }
    // Put aside while the project was paused, and its step had no limit that counted: the limit is minded once it does.
    sql(
        &e,
        "UPDATE projects SET paused_ts = 1 WHERE id = (SELECT project_id FROM tasks WHERE id = ?1)",
        id,
    );
    assert!(said(&e, id)["goes_on"].is_null());
    assert_eq!(later(&e, id, json!({}))["later"]["until"], 0);
    sql(
        &e,
        "UPDATE projects SET paused_ts = 0 WHERE id = (SELECT project_id FROM tasks WHERE id = ?1)",
        id,
    );
    assert_eq!(said(&e, id)["who"], "");
    // Ten minutes are left of it.
    sql(&e, "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) \
             SELECT 'w', workflow, text, json_set(parsed, '$.steps[0].stall_secs', 600), 1 FROM workflow_versions WHERE sha = 'v' AND ?1 > 0", id);
    sql(
        &e,
        "UPDATE tasks SET workflow_sha = 'w', later = json_set(later, '$.since', 1) WHERE id = ?1",
        id,
    );
    let back = said(&e, id);
    assert_eq!(back["who"], "you", "{back}");
    assert_eq!(back["put_aside"], 1);
    let soon = now() + 60;
    assert_eq!(
        later(&e, id, json!({ "until": soon }))["later"]["until"],
        soon
    );
}

/// The counts, the state and the list of `workroom task` go by the same rows.
#[test]
fn the_moves_of_many_tasks_say_the_same() {
    let (_dir, e) = engine("later-many", "");
    let p = project(&e);
    let ids: Vec<i64> = (0..4).map(|_| at_rest(&e, p, "")).collect();
    later(&e, ids[1], json!({}));
    later(&e, ids[2], json!({"until": now() + 60}));
    let mut rows = e
        .db(|c| db::rows(c, "SELECT * FROM tasks ORDER BY id", []))
        .unwrap();
    for r in &mut rows {
        r["pending"] = json!(0);
    }
    assert_eq!(
        moves(&e, &mut rows, 0, &[])["tasks"],
        json!([ids[0], ids[3]])
    );
    let list = e.tasks_standing(Some(p), false).unwrap();
    let mine = |t: &&Value| t["needs_you"] == true;
    assert_eq!(
        list["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(mine)
            .count(),
        2
    );
    assert_eq!(list["tasks"].as_array().unwrap().len(), 4);
}
