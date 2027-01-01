//! Area: Turns.
//!
//! The one row for all attempts at a piece of work: in which place, in which words, and that no list a person is shown
//! has a row for each. With agents at work: `tests/flow_tries_shown.py`; on the page: `tests/pages-tries-shown.mjs`.

use super::*;
use crate::engine::finish_line::tests::{place, Place};
use crate::test_script::{name_in_source, sources};

/// Why a file reads many tasks: for a list or a count a person is shown, which asks the rule, or for something else.
enum Reads {
    /// By this word of `attempts.rs` in the file itself.
    Asks(&'static str),
    /// Its answer is folded where a request is answered (`Engine::with_one_row_each`), by this call.
    Folded(&'static str),
    /// Every attempt is a task there, or it is an agent that is told.
    Each(&'static str),
}
use Reads::{Asks, Each, Folded};

#[rustfmt::skip]
const READS: [(&str, Reads); 41] = [
    ("budgets/mod.rs", Each("whose turns a budget counts: every attempt costs")),
    ("engine/account_users.rs", Each("what runs as an account: each attempt does by itself")),
    ("engine/actions/between.rs", Each("the workflow's own steps after a restart")),
    ("engine/actions/children.rs", Each("the items a task's workflow made")),
    ("engine/actions/command_wait.rs", Each("whose workflow waits for a command")),
    ("engine/actions/project_check.rs", Each("whose workflow waits for a check")),
    ("engine/actions/room.rs", Each("the limits of a step")),
    ("engine/actions/stall.rs", Each("what stands still in a step")),
    ("engine/actions/status.rs", Each("the workflow's own steps")),
    ("engine/at_once.rs", Each("where each stands")),
    ("engine/begun_from.rs", Each("what a finished task had in common with others: an attempt that was kept too")),
    ("engine/clashing_files.rs", Each("the clash of branches, for the program")),
    ("engine/disk_room.rs", Each("whose copies take the disk, each its own")),
    ("engine/find_said.rs", Asks("name_in(")),
    ("engine/finish_online.rs", Each("finished work that is to go online")),
    ("engine/given.rs", Each("what goes on as an agent that is given away: each attempt does by itself")),
    ("engine/goals.rs", Asks("counts_as_work(")),
    ("engine/guidance.rs", Each("what agents are told of")),
    ("engine/intake.rs", Each("whether an item from outside is there already")),
    ("engine/lead_stands.rs", Each("whether a task in a coordinator's news needs the person: no attempt before it is kept")),
    ("engine/leads.rs", Each("what a coordinator is told")),
    ("engine/maker.rs", Each("who made a task")),
    (
        "engine/messages/crossing_person.rs",
        Each("whom a message can go to, no attempt before it is kept"),
    ),
    ("engine/messages/mod.rs", Each("whom an agent can write to")),
    ("engine/placing.rs", Each("whose turns are a workspace's, and where a task is placed for the look-back: each attempt used its own")),
    ("engine/probe.rs", Each("whether an account is in use")),
    ("engine/prompts.rs", Each("waiting messages that may start a turn")),
    ("engine/reach.rs", Each("what an agent may read")),
    ("engine/reading.rs", Each("the state's rows, which `whose_move.rs` folds")),
    ("engine/ready.rs", Each("the copies made ahead of a first run")),
    ("engine/same_files.rs", Each("what an agent is told of others' files")),
    ("engine/standing.rs", Asks("one_row_each(")),
    ("engine/tidy.rs", Each("copies to clear away")),
    ("engine/trials.rs", Each("which task of an agent can be done again: a kept attempt is one by itself")),
    ("engine/trials_view.rs", Each("the title of the task that was done again")),
    ("engine/under_way.rs",Folded("with_one_row_each(engine.workflow_items(")),
    ("engine/unkeep.rs", Each("what an undone keep had in common with others: an attempt that was kept too")),
    ("engine/versions.rs", Each("two versions of a file, by task")),
    ("engine/whose_move.rs", Asks("say_attempts(")),
    ("engine/workflows.rs", Folded("with_one_row_each(engine.board(")),
    ("track/count.rs", Each("how each agent did")),
];

/// The code of a source without its tests and comments.
fn code_of(path: &Path) -> String {
    let source = std::fs::read_to_string(path).unwrap();
    let source = source.split("#[cfg(test)]\nmod ").next().unwrap();
    source
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn what_lists_tasks_for_a_person_asks_which_have_a_row() {
    let (mut folders, mut read, mut wrong) = (sources(), Vec::new(), Vec::new());
    let mut routes = String::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let name = name_in_source(&path);
            if !name.ends_with(".rs") || name.ends_with("tests.rs") || name.contains("/tests/") {
                continue;
            }
            let code = code_of(&path);
            if name == "api/routes.rs" {
                routes = code.split_whitespace().collect();
            }
            if code.contains("FROM seen_tasks") || code.contains("JOIN seen_tasks") {
                read.push((name, code));
            }
        }
    }
    for (name, code) in &read {
        match READS.iter().find(|(file, _)| file == name) {
            None => wrong.push(format!("{name} reads tasks and is not named here")),
            Some((_, Asks(word))) if !code.contains(word) => {
                wrong.push(format!("{name} does not ask with {word}"));
            }
            Some((_, Folded(call))) if !routes.contains(call) => {
                wrong.push(format!("api/routes.rs does not answer {name} by {call}"));
            }
            _ => {}
        }
    }
    for (file, reads) in &READS {
        if !read.iter().any(|(name, _)| name == file) {
            wrong.push(format!("{file} reads no tasks any more"));
        }
        assert!(!matches!(reads, Each("")), "{file} has no reason");
    }
    assert!(
        wrong.is_empty(),
        "a list or a count of tasks that a person is shown has one row for all attempts at the same work \
         (attempts::UNDER_A_TRY). Ask it, or say here why each attempt is a task there: {wrong:#?}"
    );
}

/// Tasks as the attempts at one piece of work.
fn tried(p: &Place, tasks: &[i64]) -> i64 {
    p.e.db(|c| {
        let id = db::insert(
            c,
            "INSERT INTO tries (project_id, title, base_sha, created_ts) VALUES (?1, 'The letter', 'x', 1)",
            params![p.project],
        )?;
        for (place, task) in (1i64..).zip(tasks) {
            db::exec(
                c,
                "INSERT INTO attempts (task_id, try_id, place) VALUES (?1, ?2, ?3)",
                params![task, id, place],
            )?;
        }
        Ok(id)
    })
    .unwrap()
}

fn work(p: &Place, n: usize) -> Vec<i64> {
    let tasks: Vec<i64> = (0..n).map(|i| p.task("a.txt", &format!("{i}\n"))).collect();
    for t in &tasks {
        turn(p, *t, "done");
    }
    tasks
}

fn turn(p: &Place, task: i64, state: &str) {
    p.set(
        &format!(
            "INSERT INTO turns (session_id, prompt, state, started_ts, ended_ts) \
             SELECT id, 'p', '{state}', 1, 2 FROM sessions WHERE task_id = ?1"
        ),
        task,
    );
}

fn asks(p: &Place, task: i64) {
    p.set("UPDATE tasks SET state = 'working' WHERE id = ?1", task);
    p.set(
        "INSERT INTO permissions (task_id, session_id, turn_id, request_id, tool, input, state, asked_ts) \
         VALUES (?1, 1, 1, 'r', 'Bash', '{\"command\":\"ls\"}', 'pending', 1)",
        task,
    );
}

fn answered(p: &Place, task: i64) {
    p.set(
        "UPDATE permissions SET state = 'allowed' WHERE task_id = ?1",
        task,
    );
}

fn ids(rows: &Value) -> Vec<i64> {
    let rows = rows.as_array().unwrap().iter();
    rows.map(|r| r["id"].as_i64().unwrap()).collect()
}

fn board(p: &Place) -> Vec<Value> {
    let board = p.e.with_one_row_each(p.e.board(p.project, None).unwrap());
    let board = board.unwrap();
    let steps = board["steps"].as_array().unwrap().iter();
    let mut cards: Vec<Value> = steps
        .flat_map(|s| s["tasks"].as_array().unwrap().clone())
        .collect();
    cards.extend(board["strays"].as_array().unwrap().clone());
    cards
}

/// The one row the state, the terminal, the board and a workflow's picture have for the attempts: whose it is, and its
/// words, which are the same in all four.
fn row(p: &Place, of: &[i64]) -> (i64, String) {
    let state = p.e.state().unwrap();
    let list = p.e.tasks_standing(None, false).unwrap();
    let org = crate::orgs::DEFAULT;
    let items = p.e.workflow_items(org, crate::workflows::BUILTIN).unwrap();
    let items = p.e.with_one_row_each(items).unwrap();
    let mut seen = Vec::new();
    for rows in [
        &state["tasks"],
        &list["tasks"],
        &items["items"],
        &json!(board(p)),
    ] {
        let rows = rows.as_array().unwrap();
        let mine: Vec<&Value> = rows
            .iter()
            .filter(|r| of.contains(&r["id"].as_i64().unwrap()))
            .collect();
        assert_eq!(mine.len(), 1, "{mine:#?}");
        assert_eq!(mine[0]["title"], "The letter");
        assert_eq!(mine[0]["attempts"].as_array().unwrap().len(), of.len());
        let words = mine[0]["try"]["words"].as_str().unwrap().to_string();
        seen.push((mine[0]["id"].as_i64().unwrap(), words));
    }
    assert!(seen.iter().all(|s| *s == seen[0]), "{seen:?}");
    seen.remove(0)
}

fn needs(p: &Place) -> (Value, i64) {
    let needs = p.e.state().unwrap()["needs_you"].take();
    (needs["tasks"].clone(), needs["count"].as_i64().unwrap())
}

#[test]
fn one_row_stands_where_the_attempt_stands_that_needs_the_person_most() {
    let p = place("row-place", false);
    let t = work(&p, 3);
    let id = tried(&p, &t);
    p.set("UPDATE tasks SET state = 'working' WHERE id = ?1", t[1]);
    asks(&p, t[2]);
    assert_eq!(
        row(&p, &t),
        (t[2], "3 attempts: 1 asks you, 1 working, 1 done".into())
    );
    assert_eq!(needs(&p), (json!([t[2]]), 1));
    let state = p.e.state().unwrap();
    assert_eq!(state["waiting"][0]["title"], "The letter (attempt 3 of 3)");
    let whole = &state["attempts"];
    assert_eq!(whole.as_array().unwrap().len(), 3);
    let own = whole.as_array().unwrap().iter();
    let said: Vec<&Value> = own.map(|a| &a["attempt"]["words"]).collect();
    assert_eq!(said, ["Attempt 3 of 3", "Attempt 2 of 3", "Attempt 1 of 3"]);
    // Answered, it works on, and the row is that of the first at work.
    answered(&p, t[2]);
    assert_eq!(row(&p, &t), (t[1], "3 attempts: 2 working, 1 done".into()));
    assert_eq!(needs(&p), (json!([]), 0));
    // A failed turn is told at once, while the others work.
    p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", t[2]);
    turn(&p, t[2], "failed");
    assert_eq!(
        row(&p, &t),
        (t[2], "3 attempts: 1 failed, 1 working, 1 done".into())
    );
    assert_eq!(needs(&p), (json!([t[2]]), 1));
    assert_eq!(p.notices("choose-"), 0);
    // Nothing goes on any more: the choice is the person's, once.
    p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", t[1]);
    turn(&p, t[1], "stopped");
    p.e.moves_tick();
    p.e.moves_tick();
    let words = "3 attempts: 1 failed, 1 done, 1 stopped; you can choose now";
    assert_eq!(row(&p, &t), (t[0], words.into()));
    assert_eq!(needs(&p), (json!([t[0]]), 1));
    assert_eq!(p.notices(&format!("choose-{id}-")), 1);
    // Its own view and its status say the same.
    let view = p.e.with_move(p.e.task_view(t[0]).unwrap());
    assert_eq!(view["task"]["try"]["words"], words);
    assert_eq!(view["task"]["move"]["why"], "choose");
    let status = p.e.task_status(t[1], 0).unwrap();
    assert_eq!(status["attempt"]["words"], "Attempt 2 of 3");
    assert_eq!(status["needs_you"], false);
}

#[test]
fn an_attempt_whose_quick_check_found_something_has_ended() {
    let p = place("row-quick", false);
    let columns = "check_command = 'x', quick_check = 'q', check_when = 'finish'";
    p.set(&project_folder::set(columns, 1), p.project);
    let t = work(&p, 3);
    let id = tried(&p, &t);
    p.set("UPDATE tasks SET head_sha = 'a' WHERE id = ?1", t[0]);
    p.set(
        "INSERT INTO quick_checks (task_id, head, command, state, started_ts) \
         VALUES (?1, 'a', 'q', 'found', 1)",
        t[0],
    );
    assert_eq!(p.e.standing_word(t[0]), "quick_check_found");
    // The row is that of the first that is done with nothing found.
    let words = "3 attempts: 2 done, 1 done (quick check found something); you can choose now";
    assert_eq!(row(&p, &t), (t[1], words.into()));
    assert_eq!(p.e.state().unwrap()["tasks"][0]["try"]["works"], false);
    assert_eq!(needs(&p), (json!([t[1]]), 1));
    p.e.moves_tick();
    assert_eq!(p.notices(&format!("choose-{id}-")), 1);
}

/// A word that has no place would count as at work, and the choice would never open.
#[test]
fn every_word_for_where_a_task_stands_has_a_place() {
    let source = include_str!("standing.rs");
    let of = source.split("fn word_for(").nth(1).unwrap();
    let of = of.split("fn in_short(").next().unwrap();
    let mut words: Vec<&str> = ["Ok(\"", "=> \"", "{ \""]
        .iter()
        .flat_map(|before| of.split(before).skip(1))
        .map(|rest| rest.split('"').next().unwrap())
        .filter(|word| !word.is_empty())
        .collect();
    for word in ["resting", "finishing", "finished", "quick_check_found"] {
        assert!(words.contains(&word), "{word} is not read from the source");
    }
    words.extend(whose_move::STOPS.iter().chain(whose_move::TURN));
    words.push(maker::ANSWER);
    let attempt = json!({"task_state": "idle", "note": ""});
    words.retain(|word| Stands::named(word, &attempt).is_none());
    assert!(words.is_empty(), "no place in Stands::named: {words:?}");
}

#[test]
fn the_row_says_that_an_attempt_works_whoever_has_it() {
    let p = place("row-works", false);
    let t = work(&p, 3);
    tried(&p, &t);
    p.set("UPDATE tasks SET state = 'working' WHERE id = ?1", t[1]);
    asks(&p, t[2]);
    let works = || p.e.state().unwrap()["tasks"][0]["try"]["works"].clone();
    assert_eq!((row(&p, &t).0, works()), (t[2], json!(true)));
    p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", t[1]);
    assert_eq!((row(&p, &t).0, works()), (t[2], json!(false)));
}

#[test]
fn the_bell_tells_of_a_choice_again_only_after_another_turn() {
    let p = place("row-bell", false);
    let t = work(&p, 3);
    let id = tried(&p, &t);
    // The third could not start: the two that are done can be chosen from.
    p.set("UPDATE tasks SET state = 'new' WHERE id = ?1", t[2]);
    p.set(
        "DELETE FROM turns WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1)",
        t[2],
    );
    let told = || {
        p.e.moves_tick();
        p.notices(&format!("choose-{id}-"))
    };
    assert_eq!(told(), 1);
    // The person discards one: the choice was open all along.
    p.e.discard(t[0]).unwrap();
    assert_eq!(told(), 1);
    // The third starts after all and ends: two have ended again, and that is news.
    p.set("UPDATE tasks SET state = 'working' WHERE id = ?1", t[2]);
    turn(&p, t[2], "done");
    assert_eq!(told(), 1);
    p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", t[2]);
    assert_eq!(told(), 2);
}

#[test]
fn archived_attempts_wait_for_nobody_until_one_goes_on() {
    let p = place("row-archived", false);
    let t = work(&p, 2);
    let id = tried(&p, &t);
    let archive = |task: i64| p.e.archive(task, &json!({"archived": true})).unwrap();
    archive(t[0]);
    assert_eq!(needs(&p), (json!([t[1]]), 1));
    archive(t[1]);
    assert_eq!(needs(&p), (json!([]), 0));
    let status = p.e.task_status(t[0], 0).unwrap();
    assert_eq!(status["needs_you"], false);
    p.e.moves_tick();
    assert_eq!(p.notices(&format!("choose-{id}-")), 0);
    // One comes to rest after it was archived, as one that was put away at work does.
    p.set("UPDATE tasks SET archived_ts = 1 WHERE id = ?1", t[1]);
    p.e.emit(t[1], 0, "state", json!({"state": "idle"}));
    assert_eq!(needs(&p).1, 1);
    // In the second of its archive: one that was at rest then stays away, one that worked then ended after it.
    for (state, count) in [("idle", 0), ("working", 1)] {
        p.e.archive(t[1], &json!({"archived": false})).unwrap();
        p.set(
            &format!("UPDATE tasks SET state = '{state}' WHERE id = ?1"),
            t[1],
        );
        archive(t[1]);
        p.set(
            "UPDATE tasks SET state = 'idle', archived_ts = (SELECT MAX(ts) FROM events \
             WHERE task_id = ?1 AND kind = 'state') WHERE id = ?1",
            t[1],
        );
        assert_eq!(needs(&p).1, count, "{state}");
    }
}

#[test]
fn one_kept_is_a_task_and_the_others_are_with_the_discarded_ones() {
    let p = place("row-kept", false);
    let t = work(&p, 3);
    let id = tried(&p, &t);
    p.e.moves_tick();
    p.e.keep_attempt(p.project, id, &json!({"task": t[1]}))
        .unwrap();
    let state = p.e.state().unwrap();
    assert_eq!(ids(&state["tasks"]), [t[1]]);
    assert!(state["attempts"].is_null() && state["tasks"][0]["attempts"].is_null());
    assert_eq!(p.e.notices_view(None).unwrap()["unread"], 0);
    let open = p.e.tasks_standing(None, false).unwrap();
    assert_eq!(ids(&open["tasks"]), [t[1]]);
    assert!(open["tasks"][0]["attempt"].is_null());
    let all = p.e.tasks_standing(None, true).unwrap();
    assert_eq!(ids(&all["tasks"]), [t[2], t[1], t[0]]);
    let words = format!(
        "Attempt 1 of 3 at this work. Attempt 2 was kept, task {}.",
        t[1]
    );
    assert_eq!(all["tasks"][2]["attempt"]["words"], json!(words));
    let card = board(&p).into_iter().find(|c| c["id"] == json!(t[0]));
    assert_eq!(card.unwrap()["attempt"]["words"], json!(words));
    // None kept.
    let t = work(&p, 2);
    let id = tried(&p, &t);
    p.e.keep_no_attempt(p.project, id).unwrap();
    let all = p.e.tasks_standing(None, true).unwrap();
    assert_eq!(
        all["tasks"][0]["attempt"]["words"],
        "Attempt 2 of 2 at this work. None was kept."
    );
}

#[test]
fn a_piece_of_work_counts_once_and_a_start_that_was_refused_is_told() {
    let p = place("row-counts", false);
    let t = work(&p, 3);
    let count = || {
        let sql = format!(
            "SELECT COUNT(*) AS n FROM seen_tasks WHERE state NOT IN ('merged', 'done', 'discarded') AND {}",
            attempts::counts_as_work("id")
        );
        p.e.db(|c| db::one(c, &sql, [])).unwrap().unwrap()["n"].clone()
    };
    assert_eq!(count(), 3);
    let id = tried(&p, &t);
    assert_eq!(count(), 1);
    p.e.discard(t[0]).unwrap();
    assert_eq!(count(), 1);
    // The third did not begin, and a budget refuses it.
    p.set("UPDATE tasks SET state = 'new' WHERE id = ?1", t[2]);
    p.set(
        "DELETE FROM turns WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1)",
        t[2],
    );
    p.set("UPDATE tasks SET state = 'working' WHERE id = ?1", t[1]);
    assert_eq!(needs(&p), (json!([]), 0));
    p.e.start_failed(t[2], 0, &no(409, "the budget is used up"));
    assert_eq!(
        row(&p, &t),
        (
            t[2],
            "3 attempts: 1 could not start, 1 working, 1 discarded".into()
        )
    );
    assert_eq!(needs(&p), (json!([t[2]]), 1));
    assert_eq!(p.notices(&format!("not-started-{}-", t[2])), 1);
    p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", t[1]);
    p.e.keep_attempt(p.project, id, &json!({"task": t[1]}))
        .unwrap();
    assert_eq!(count(), 1);
    // A task of its own has no notice for it: whoever pressed Start reads it there.
    let other = p.task("b.txt", "x\n");
    p.e.start_failed(other, 0, &no(409, "the budget is used up"));
    assert_eq!(p.notices(&format!("not-started-{other}-")), 0);
}

#[test]
fn the_lists_say_of_ordinary_tasks_what_they_said() {
    let p = place("row-ordinary", false);
    let t = work(&p, 3);
    turn(&p, t[1], "failed");
    asks(&p, t[2]);
    p.e.discard(t[0]).unwrap();
    // As the lists were made before attempts had a row: each task with whose move it is, and nothing taken out.
    let (mut before, rows) = p.e.state_read().unwrap();
    let all = waits::HoldsAll::default();
    for task in before["tasks"].as_array_mut().unwrap() {
        task["move"] = p.e.move_of(task, &all, Some(&rows));
    }
    let mut state = p.e.state().unwrap();
    assert_eq!(state["needs_you"].take()["tasks"], json!([t[2], t[1]]));
    before["needs_you"] = Value::Null;
    // Added beside the moves, and none waits here.
    before["crossings"] = json!([]);
    assert_eq!(state, before);
    let board = p.e.board(p.project, None).unwrap();
    assert_eq!(p.e.with_one_row_each(board.clone()).unwrap(), board);
    // And beside a piece of work with attempts, their rows are what they are without it.
    let list = || p.e.tasks_standing(None, true).unwrap()["tasks"].take();
    let was = list();
    let more = work(&p, 2);
    tried(&p, &more);
    let now = list();
    assert_eq!(now.as_array().unwrap()[1..], was.as_array().unwrap()[..]);
    assert_eq!(p.e.with_one_row_each(board.clone()).unwrap(), board);
}
