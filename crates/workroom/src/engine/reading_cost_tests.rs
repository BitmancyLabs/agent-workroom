//! What the page's answers and the waits of `workroom task` read, held to what it took once it was made less: each of
//! these grew to three quarters of a second on a busy computer before anybody noticed.

use std::cell::Cell;
use std::time::Instant;

use super::whose_move::tests::{at_rest, project, sql};
use super::*;

fn engine(name: &str) -> (testdir::TestDir, Arc<Engine>) {
    let dir = testdir::TestDir::new("wr", name);
    let engine = tests::engine_in(&dir, "[machine]\nturns = \"1\"\n");
    (dir, engine)
}

fn text<'a>(row: &'a Value, name: &str) -> &'a str {
    row[name].as_str().unwrap_or("")
}

/// A task whose turn waits in the line for room.
fn in_line(e: &Engine, project: i64) -> i64 {
    let id = at_rest(e, project, "");
    sql(
        e,
        "INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, prompt, preface, request, by, \
           principal, extra, again, chain, hop) \
         SELECT task_id, id, task_id, 1, '', 'claude', 0, 'p', '', '', 'person', 'person', '{}', '', 0, 0 \
         FROM sessions WHERE task_id = ?1",
        id,
    );
    id
}

/// What `f` gives, how many statements it ran, and how often it looked along the line.
fn cost<T>(e: &Engine, f: impl FnOnce() -> T) -> (T, usize, u64) {
    let (ran, looked) = (db::RUN.get(), e.line_shown.begun());
    let got = f();
    (got, db::RUN.get() - ran, e.line_shown.begun() - looked)
}

#[test]
fn one_answer_looks_along_the_line_once_however_many_wait_there() {
    let (_dir, e) = engine("reading-cost-line");
    let p = project(&e);
    let first = in_line(&e, p);
    in_line(&e, p);
    e.state().unwrap();
    let (state, few, looked) = cost(&e, || e.state().unwrap());
    assert_eq!(looked, 1, "the state");
    let task = state["tasks"].as_array().unwrap().iter();
    let task = task.clone().find(|t| t["id"] == first).unwrap();
    assert!(!task["line"].is_null(), "{task}");
    assert_eq!(cost(&e, || e.task_view(first).unwrap()).2, 1, "a task");
    for _ in 0..4 {
        in_line(&e, p);
    }
    e.state().unwrap();
    let (_, many, _) = cost(&e, || e.state().unwrap());
    let each = (many - few) / 4;
    // Nine today: what a look reads of a task and its project it reads once (`read_once.rs`). It was twenty-nine.
    assert!(each <= 10, "{each} statements for each turn in line");
}

#[test]
fn what_is_shown_of_the_line_holds_up_no_start() {
    let (_dir, e) = engine("reading-cost-lock");
    let id = in_line(&e, project(&e));
    // The look along the line stands still at its first question to the database.
    let database = lock(&e.db);
    let looks = {
        let e = e.clone();
        std::thread::spawn(move || e.line_as_shown())
    };
    let until = Instant::now() + Duration::from_secs(20);
    while e.line_shown.begun() == 0 {
        assert!(Instant::now() < until, "it never looked");
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(200));
    assert!(!looks.is_finished());
    assert!(e.room.try_lock().is_ok(), "a start would wait for the look");
    drop(database);
    assert!(looks.join().unwrap().contains_key(&id));
}

#[test]
fn a_wait_looks_when_something_happened_and_seldom_else() {
    let (_dir, e) = engine("reading-cost-wait");
    let id = at_rest(&e, project(&e), "");
    let _follows = e.following(id);
    let looks = Cell::new(0);
    let count = || looks.set(looks.get() + 1);
    let said = e.task_status_when(id, 3, count).unwrap();
    assert_eq!(said["standing"], "working");
    assert!(
        looks.get() <= 4,
        "{} looks in 3 s with no news",
        looks.get()
    );
    assert!(e.stirred.nobody_waits());

    // Each look brings the next piece of news: without it there would be two seconds between two looks.
    let (looks, began) = (Cell::new(0), Instant::now());
    let news = || {
        looks.set(looks.get() + 1);
        match looks.get() {
            1..=9 => drop(e.emit(id, 0, "note", json!({"text": "news"}))),
            10 => sql(&e, "UPDATE tasks SET state = 'discarded' WHERE id = ?1", id),
            _ => {}
        }
    };
    let said = e.task_status_when(id, 12, news).unwrap();
    assert!(looks.get() >= 10, "{said}");
    assert!(
        began.elapsed() < Duration::from_secs(12),
        "it waited for no news"
    );
    // What an agent says on its way is none.
    let looks = Cell::new(0);
    let talk = || {
        looks.set(looks.get() + 1);
        e.emit(id, 0, "say", json!({"text": "on my way"}));
    };
    sql(&e, "UPDATE tasks SET state = 'idle' WHERE id = ?1", id);
    e.task_status_when(id, 2, talk).unwrap();
    assert!(looks.get() <= 3, "{} looks", looks.get());
}

#[test]
fn the_state_leaves_the_long_texts_to_the_tasks_own_view() {
    let (_dir, e) = engine("reading-cost-texts");
    let id = at_rest(
        &e,
        project(&e),
        "agent_notes = 'a', org_notes = 'o', workspace_notes = 'w', goal_notes = 'g'",
    );
    let (state, view) = (e.state().unwrap(), e.task_view(id).unwrap());
    for name in [
        "prompt",
        "agent_notes",
        "org_notes",
        "workspace_notes",
        "goal_notes",
    ] {
        assert!(state["tasks"][0].get(name).is_none(), "{name}");
        assert!(!text(&view["task"], name).is_empty(), "{name}");
    }
    assert_eq!(state["tasks"][0]["title"], "t");
}

#[test]
fn the_last_thing_an_agent_did_is_the_newest_of_what_it_said_did_and_asked() {
    let (_dir, e) = engine("reading-cost-acts");
    let p = project(&e);
    let last = |e: &Engine| {
        let rows = e.db(|c| db::rows(c, reading::LAST_ACTS, [])).unwrap();
        let of = |r: &Value| (r["task_id"].as_i64().unwrap(), text(r, "kind").to_string());
        rows.iter().map(of).collect::<HashMap<_, _>>()
    };
    let kinds = ["tool", "say", "ask"];
    let tasks: Vec<i64> = (0..4).map(|_| at_rest(&e, p, "")).collect();
    for (turn, task) in tasks.iter().take(3).enumerate() {
        for kind in kinds.iter().cycle().skip(turn).take(3) {
            e.emit(*task, 0, kind, json!({"text": "x"}));
        }
        e.emit(*task, 0, "note", json!({"text": "x"}));
    }
    let want = [(0, "ask"), (1, "tool"), (2, "say")];
    let want = want.map(|(n, kind)| (tasks[n], kind.to_string()));
    assert_eq!(
        last(&e),
        HashMap::from(want),
        "and none of one that did nothing"
    );
    e.emit(tasks[3], 0, "say", json!({"text": "x"}));
    assert_eq!(last(&e)[&tasks[3]], "say");

    let plan = |sql: &str| {
        let steps = e.db(|c| db::rows(c, &format!("EXPLAIN QUERY PLAN {sql}"), []));
        let steps = steps.unwrap();
        steps
            .iter()
            .map(|r| format!("{}\n", text(r, "detail")))
            .collect::<String>()
    };
    let acts = plan(reading::LAST_ACTS);
    assert_eq!(
        acts.matches("events_kind_task (kind=? AND task_id=?)")
            .count()
            % 3,
        0,
        "{acts}"
    );
    assert!(
        acts.contains("events_kind_task") && !acts.contains("SCAN e"),
        "{acts}"
    );
    let runs = plan(turn_line::RUNS_NOW);
    assert!(runs.contains("turns_running"), "{runs}");
}
