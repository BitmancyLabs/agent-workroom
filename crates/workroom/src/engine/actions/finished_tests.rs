//! A finished item keeps its place while it goes in, whatever its workflow would do with it meanwhile.

use super::*;
use crate::engine::finish_line::tests::{open, place, Place};

/// Put the item on a workflow of the person's own with these steps, in `step`, with `flow` in its row.
fn on(p: &Place, t: i64, steps: Value, step: &str, flow: Value) {
    let parsed = json!({"steps": steps}).to_string();
    p.e.db(|c| {
        db::exec(
            c,
            "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'w', '', ?1, 1)",
            params![parsed],
        )?;
        db::exec(
            c,
            "UPDATE tasks SET workflow = 'w', workflow_sha = 'w1', step = ?1, step_ts = 1, flow = ?2, visits = ?3 WHERE id = ?4",
            params![step, flow.to_string(), json!({ step: 1 }).to_string(), t],
        )
    })
    .unwrap();
}

fn step(p: &Place, t: i64) -> String {
    p.e.row("tasks", t).unwrap()["step"]
        .as_str()
        .unwrap()
        .into()
}

fn steps() -> Value {
    json!([
        {"id": "approval", "name": "Waiting for my OK", "category": "waiting", "max_visits": 3,
         "stall_after": "3d", "stall_secs": 259_200, "on_stall": "again",
         "on": {"enter": ["wait_for_person"], "unblocked": [{"move_to": "again"}], "children_done": [{"move_to": "again"}]},
         "outcomes": {"again": "again"}},
        {"id": "check", "name": "Checking", "category": "active", "max_visits": 3,
         "on": {"enter": ["run_check"]}, "outcomes": {"ok": "again", "failed": "again"}},
        {"id": "again", "name": "Again", "category": "active", "max_visits": 3, "on": {}, "outcomes": {}},
    ])
}

/// What the finished item was held back from comes to pass now.
fn goes_on(p: &Place, t: i64, why: &str) {
    p.e.after_finish_look();
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while step(p, t) != "again" {
        assert!(std::time::Instant::now() < until, "{why}: it stays");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(lock(&p.e.finish_line.held_up).is_empty(), "{why}");
}

/// It was due while the item was finishing, and its workflow left the item where it is.
fn rests(p: &Place, t: i64, at: &str, why: &str) {
    assert!(lock(&p.e.finish_line.held_up).contains(&t), "{why}");
    p.e.after_finish_look();
    assert!(!lock(&p.e.flowing).contains(&t), "{why}");
    assert_eq!(step(p, t), at, "{why}");
}

#[test]
fn a_time_limit_moves_an_item_in_line_to_finish_only_once_it_left_the_line() {
    let p = place("finished-stall-line", false);
    let t = p.task("a.txt", "two\n");
    on(
        &p,
        t,
        steps(),
        "approval",
        json!({"waiting": "asked", "why": "choose"}),
    );
    // Something else goes in now.
    let moving = p.e.finish_begin(p.project).unwrap();
    assert_eq!(p.finish(t).unwrap()["in_line"], true);
    p.e.stall_tick(now() + 5);
    assert_eq!(step(&p, t), "approval");
    p.e.finish_out(t).unwrap();
    p.e.stall_tick(now() + 5);
    assert_eq!(step(&p, t), "again");
    drop(moving);
}

#[test]
fn an_item_whose_pull_request_waits_online_is_moved_once_that_was_closed() {
    let p = place("finished-online", false);
    let (t, other) = (p.task("a.txt", "two\n"), p.task("b.txt", "two\n"));
    on(&p, t, steps(), "approval", json!({}));
    p.e.db(|c| {
        db::exec(
            c,
            "INSERT INTO pull_requests (task_id, project_id, state, repo, base, branch, number, seen, sent, way, since) \
             VALUES (?1, ?2, 'open', 'o/r', 'main', 'b', 7, 'a', 'a', '', 1)",
            params![t, p.project],
        )?;
        blocks(c, other, t)?;
        db::exec(c, "UPDATE tasks SET head_sha = 'a' WHERE id = ?1", params![t])
    })
    .unwrap();
    assert!(p.e.pull_waits(t));
    p.e.stall_tick(now() + 5);
    assert_eq!(step(&p, t), "approval");
    p.e.discard(other).unwrap();
    rests(&p, t, "approval", "online");
    p.e.db(|c| db::exec(c, "UPDATE pull_requests SET state = 'closed'", []))
        .unwrap();
    goes_on(&p, t, "closed online");
}

fn blocks(c: &Connection, from: i64, to: i64) -> Result<usize, String> {
    db::exec(
        c,
        "INSERT INTO links (from_task, to_task, kind, by, ts) VALUES (?1, ?2, 'blocks', 'person', 1)",
        params![from, to],
    )
}

#[test]
fn a_blocker_or_a_made_item_that_ends_moves_a_finished_item_only_once_it_left_the_line() {
    for (kind, leaves) in [
        ("unblocked", "out"),
        ("unblocked", "clash"),
        ("children_done", "out"),
        ("children_done", "restart"),
    ] {
        let why = format!("{kind}, {leaves}");
        let mut p = place(&format!("finished-{kind}-{leaves}"), false);
        let (t, other) = (p.task("a.txt", "two\n"), p.task("b.txt", "two\n"));
        let kids = if kind == "children_done" {
            "waiting"
        } else {
            ""
        };
        on(&p, t, steps(), "approval", json!({ "kids": kids }));
        p.e.db(|c| match kind {
            "unblocked" => blocks(c, other, t),
            _ => db::exec(
                c,
                "UPDATE tasks SET parent_id = ?1 WHERE id = ?2",
                params![t, other],
            ),
        })
        .unwrap();
        let mut moving = p.e.finish_begin(p.project);
        assert_eq!(p.finish(t).unwrap()["in_line"], true);
        p.e.discard(other).unwrap();
        rests(&p, t, "approval", &why);
        if leaves == "restart" {
            // It is still in line then, and nothing of it is kept but the rows.
            drop(moving.take());
            p.e = open(&p.dir);
            moving = p.e.finish_begin(p.project);
            p.e.flow_recover_waiting(None);
            rests(&p, t, "approval", &why);
        }
        if leaves == "clash" {
            p.e.finish_leaves(&p.e.finish_row(t).unwrap(), "it does not fit", "refused");
        } else {
            p.e.finish_out(t).unwrap();
        }
        goes_on(&p, t, &why);
        drop(moving);
    }
}

#[test]
fn a_check_that_passes_moves_a_finished_item_only_once_it_left_the_line() {
    let p = place("finished-check", false);
    let t = p.task("a.txt", "two\n");
    waits_for_its_check(&p, t);
    let moving = p.e.finish_begin(p.project).unwrap();
    assert_eq!(p.finish(t).unwrap()["in_line"], true);
    p.check(t, "passed");
    p.e.check_has_ended(t);
    rests(&p, t, "check", "passed");
    p.e.finish_out(t).unwrap();
    goes_on(&p, t, "passed");
    drop(moving);
}

#[test]
fn a_check_that_fails_at_finish_sends_the_item_on_at_once() {
    let p = place("finished-check-fails", false);
    let t = p.task("a.txt", "two\n");
    waits_for_its_check(&p, t);
    let moving = p.e.finish_begin(p.project).unwrap();
    assert_eq!(p.finish(t).unwrap()["in_line"], true);
    p.check(t, "failed");
    p.e.check_has_ended(t);
    assert_eq!(step(&p, t), "again");
    drop(moving);
    p.walk();
    assert!(!p.e.is_finishing(t));
}

#[test]
fn a_stop_ends_the_wait_for_the_check_too_and_nothing_follows_that() {
    let p = place("finished-stop", false);
    let t = p.task("a.txt", "two\n");
    waits_for_its_check(&p, t);
    let moving = p.e.finish_begin(p.project).unwrap();
    assert_eq!(p.finish(t).unwrap()["in_line"], true);
    p.check(t, "passed");
    p.e.check_has_ended(t);
    p.e.stop(t).unwrap();
    assert!(!p.e.waits_for_check(t));
    p.e.after_finish_look();
    assert!(!lock(&p.e.flowing).contains(&t));
    assert_eq!(step(&p, t), "check");
    drop(moving);
}

fn waits_for_its_check(p: &Place, t: i64) {
    let waits =
        json!({"action": "run_check", "step": "check", "waits": true, "from": 0, "started": 1});
    on(p, t, steps(), "check", json!({ "running": waits }));
    p.e.set_check_command(p.project, &json!({"command": "x"}))
        .unwrap();
    assert!(p.e.waits_for_check(t));
}

/// The task's work at its last commit is online, as a pull request.
fn sent(p: &Place, t: i64) {
    let head = worktree::head(&p.dir.join(format!("home/worktrees/t{t}"))).unwrap();
    p.e.db(|c| {
        db::exec(
            c,
            "INSERT INTO pull_requests (task_id, project_id, state, repo, base, branch, number, seen, sent, way, since) \
             VALUES (?1, ?2, 'open', 'o/r', 'main', 'b', 7, ?3, ?3, '', 1)",
            params![t, p.project, head],
        )?;
        db::exec(c, "UPDATE tasks SET head_sha = ?2 WHERE id = ?1", params![t, head])
    })
    .unwrap();
}

#[test]
fn an_open_pull_request_holds_the_item_whoever_it_waits_for() {
    // A person is to merge it there; GitHub could not be asked for a day; a check failed there, and the person has that.
    let stays = [
        "way = 'person', person_merges = 'ci.yml'",
        "unread = 5, why = 'no network'",
        "way = 'check', failed = json_object('of', sent, 'output', 'x', 'given', json('false'))",
    ];
    // Its agent has what failed there, and newer work than what is online is looked at as any other.
    let moves = [
        "way = 'check', failed = json_object('of', sent, 'output', 'x', 'given', json('true'))",
        "seen = 'older'",
    ];
    for (n, set) in stays.iter().chain(&moves).enumerate() {
        let p = place(&format!("finished-open-{n}"), false);
        let t = p.task("a.txt", "two\n");
        on(&p, t, steps(), "approval", json!({}));
        sent(&p, t);
        p.e.db(|c| db::exec(c, &format!("UPDATE pull_requests SET {set}"), []))
            .unwrap();
        p.e.stall_tick(now() + 5);
        let at = if n < stays.len() { "approval" } else { "again" };
        assert_eq!(step(&p, t), at, "{set}");
    }
}

#[test]
fn a_check_that_fails_while_the_pull_request_waits_is_followed_and_one_that_passes_is_not() {
    for (state, at) in [("failed", "again"), ("passed", "check")] {
        let p = place(&format!("finished-online-check-{state}"), false);
        let t = p.task("a.txt", "two\n");
        waits_for_its_check(&p, t);
        sent(&p, t);
        p.check(t, state);
        p.e.check_has_ended(t);
        assert_eq!(step(&p, t), at, "{state}");
    }
}

/// Its own check failed while the work waits online, and the workflow moved it to the step that mends that.
#[test]
fn the_step_a_failed_check_leads_to_keeps_its_time_limit() {
    let p = place("finished-mend-limit", false);
    let t = p.task("a.txt", "two\n");
    let waits =
        json!({"action": "run_check", "step": "check", "waits": true, "from": 0, "started": 1});
    let steps = json!([
        {"id": "check", "name": "Checking", "category": "active", "max_visits": 3,
         "on": {"enter": ["run_check"]}, "outcomes": {"ok": "again", "failed": "mend"}},
        {"id": "mend", "name": "Mending", "category": "active", "max_visits": 3,
         "stall_after": "1h", "stall_secs": 3600, "on_stall": "again", "on": {}, "outcomes": {}},
        {"id": "again", "name": "Again", "category": "active", "max_visits": 3, "on": {}, "outcomes": {}},
    ]);
    on(&p, t, steps, "check", json!({ "running": waits }));
    p.e.set_check_command(p.project, &json!({"command": "x"}))
        .unwrap();
    sent(&p, t);
    p.check(t, "failed");
    p.e.check_has_ended(t);
    assert_eq!(step(&p, t), "mend");
    assert!(limit(&p, t).is_some(), "the page says when it goes on");
    p.e.stall_tick(now() + 7200);
    assert_eq!(step(&p, t), "again");
}

/// When the step's time limit moves the item, as its page says it.
fn limit(p: &Place, t: i64) -> Option<i64> {
    let task = p.e.row("tasks", t).unwrap();
    let ((), rows) = p.e.at_once(Some(t), |_| Ok(())).unwrap();
    p.e.moves_on_at(&task, &rows)
}

#[test]
fn a_check_begins_in_the_step_the_person_moves_a_finished_item_to() {
    // Sent long ago, in the very second of the move, and, by a clock that was set back since, after it.
    for (n, since) in [1, now(), now() + 3600].into_iter().enumerate() {
        let p = place(&format!("finished-moved-{n}"), false);
        let t = p.task("a.txt", "two\n");
        on(&p, t, steps(), "approval", json!({}));
        p.e.set_check_command(p.project, &json!({"command": "true"}))
            .unwrap();
        p.e.accept_consent(&crate::consent::hash(&p.e.facts()))
            .unwrap();
        assert!(limit(&p, t).is_some());
        sent(&p, t);
        p.set("UPDATE pull_requests SET since = ?1", since);
        assert!(p.e.is_finishing(t) && limit(&p, t).is_none());
        p.e.move_task(t, &json!({"step": "check"})).unwrap();
        p.wait("its check began", || {
            let n = p.e.db(|c| db::rows(c, "SELECT id FROM checks", []));
            !n.unwrap().is_empty()
        });
        assert!(!p.e.is_finishing(t));
        // Finished again there: that step is the one it is sent from now.
        p.set("UPDATE pull_requests SET since = ?1", now() + 7200);
        assert!(p.e.is_finishing(t));
    }
}
