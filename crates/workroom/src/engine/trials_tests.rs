//! Which attempts a trial is, and what is refused for them, with a real engine over real folders. With agents at work:
//! `tests/flow_trials.py`.

use super::*;
use crate::engine::finish_line::tests::{place, Place};

/// Two tasks at rest, each with work of its own, as a trial of a note: its number and theirs.
fn trial(p: &Place, action: &str) -> (i64, [i64; 2]) {
    let tasks = [p.task("a.txt", "one\n"), p.task("a.txt", "two\n")];
    let id =
        p.e.db(|c| {
            let id = db::insert(
                c,
                "INSERT INTO tries (project_id, title, created_ts) VALUES (?1, 'Trial of a note for Ada', 1)",
                params![p.project],
            )?;
            for (place, task) in (1i64..).zip(tasks) {
                db::exec(
                    c,
                    "INSERT INTO attempts (task_id, try_id, place) VALUES (?1, ?2, ?3)",
                    params![task, id, place],
                )?;
            }
            db::exec(
                c,
                "INSERT INTO trials (try_id, suggestion, org, agent, agent_name, kind, action, note, was, text, from_task) \
                 VALUES (?1, 7, 'default', 'ada', 'Ada', 'note', ?2, 'n', '', 'w', 1)",
                params![id, action],
            )?;
            Ok(id)
        })
        .unwrap();
    (id, tasks)
}

#[test]
fn no_attempt_of_a_trial_is_kept_or_goes_on_also_after_it() {
    let p = place("trial-kept", false);
    let (id, tasks) = trial(&p, "add");
    let keep = |t: i64| p.e.keep_attempt(p.project, id, &json!({"task": t}));
    let said = keep(tasks[1]).err().unwrap();
    assert!(said.status == 409 && said.text.contains("nothing of a trial is kept"));
    // The database refuses it too, for a Workroom from before there were trials.
    let kept = p.e.db(|c| {
        db::exec(
            c,
            "UPDATE tries SET state = 'kept', kept_task = ?1 WHERE id = ?2",
            params![tasks[1], id],
        )
    });
    assert!(kept.is_err());
    for over in [false, true] {
        if over {
            p.e.db(|c| {
                db::exec(
                    c,
                    "UPDATE tries SET state = 'none' WHERE id = ?1",
                    params![id],
                )
            })
            .unwrap();
        }
        for t in tasks {
            assert!(p.e.not_an_attempt(t, "Finish").is_err());
            assert!(p.e.open_attempts().unwrap().contains(&t));
        }
    }
}

/// Its workspace's file may be saved between the two, as its organization's.
#[test]
fn the_second_attempt_is_told_the_notes_the_first_was_made_with() {
    let p = place("trial-notes", false);
    let (_, [first, other]) = trial(&p, "add");
    let set = |c: &Connection, task: i64, word: &str| {
        db::exec(
            c,
            "UPDATE tasks SET org_notes = ?1, workspace_name = ?1, workspace_notes = ?1, goal_notes = ?1 WHERE id = ?2",
            params![word, task],
        )
    };
    p.e.db(|c| {
        set(c, first, "before")?;
        set(c, other, "after")?;
        who_runs::made_as(c, first, other)
    })
    .unwrap();
    let row = p.e.row("tasks", other).unwrap();
    for column in [
        "org_notes",
        "workspace_name",
        "workspace_notes",
        "goal_notes",
    ] {
        assert_eq!(row[column], "before", "{column}");
    }
}

#[test]
fn a_trial_whose_suggestion_is_gone_is_over() {
    let p = place("trial-over", false);
    let (id, tasks) = trial(&p, "add");
    p.e.settle_tries();
    assert_eq!(p.e.row("tries", id).unwrap()["state"], "none");
    for t in tasks {
        assert_eq!(p.e.row("tasks", t).unwrap()["state"], "discarded");
    }
    // Told once: what is written says that it is in the record.
    assert_eq!(p.e.row("tries", id).unwrap()["recorded"], 1);
}
