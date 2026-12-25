use super::count::{all, changes, load, record, By, Subject};
use super::*;
use crate::db;

const DAY: i64 = 86_400;

/// A database as Workroom makes it, with what the counting reads put in by hand: a project with a check (1), one of
/// documents with none (2), the quick chats (3), and a workflow in which one builds, one reviews and a person accepts.
struct Made {
    c: Connection,
    turn: i64,
    ts: i64,
    /// What each agent's file says now: a turn's task holds a copy of it.
    files: std::cell::RefCell<std::collections::HashMap<String, NamedAgent>>,
}

impl Made {
    fn new() -> Made {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(db::SCHEMA).unwrap();
        db::migrate(&c).unwrap();
        db::tries::bring_up(&c).unwrap();
        c.execute_batch(
            "INSERT INTO folders (id, name, path, base_branch, check_command) VALUES (1, 'a', '/a', 'main', 'make test'), (2, 'b', '/b', 'main', ''), (3, 'c', '/c', 'main', '');
             INSERT INTO projects (id, name, main_folder, created_ts, kind) VALUES (1, 'Shop', 1, 1, ''), (2, 'Plans', 2, 1, ''), (3, 'Chats', 3, 1, 'chats');",
        )
        .unwrap();
        let step = |id: &str, category: &str, outcomes: Value| {
            let last = ["done", "stopped"].contains(&category);
            json!({"id": id, "name": id, "category": category, "final": last, "outcomes": outcomes, "on": {}})
        };
        let parsed = json!({"steps": [
            step("build", "active", json!({"ready": "review", "blocked": "needs-me"})),
            step("review", "active", json!({"approve": "accept", "changes": "build", "mend": "fix"})),
            step("fix", "active", json!({"ready": "review"})),
            step("accept", "waiting", json!({"approve": "done", "changes": "build"})),
            step("needs-me", "waiting", json!({"retry": "build", "stop": "dropped"})),
            step("done", "done", json!({})),
            step("dropped", "stopped", json!({})),
        ]});
        c.execute(
            "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'ship', '', ?1, 1)",
            params![parsed.to_string()],
        )
        .unwrap();
        Made {
            c,
            turn: 0,
            ts: 1_000_000,
            files: Default::default(),
        }
    }

    /// A task on the workflow (`step`), or on the built-in one (empty), made as `agent`.
    fn task(&self, id: i64, project: i64, agent: &str, step: &str) {
        let (workflow, sha) = if step.is_empty() {
            ("simple", "")
        } else {
            ("ship", "w1")
        };
        self.c
            .execute(
                "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, named_agent, agent_name, workflow, workflow_sha, step) \
                 VALUES (?1, ?2, 'Task ' || ?1, 'p', 'idle', ?3, ?4, ?4, ?5, ?6, ?7)",
                params![id, project, self.ts, agent, workflow, sha, step],
            )
            .unwrap();
        self.c
            .execute(
                "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (?1, ?1, 'author', 'claude', 'idle', 1)",
                params![id],
            )
            .unwrap();
    }

    fn event(&self, task: i64, kind: &str, data: Value) {
        self.c
            .execute(
                "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (?1, ?2, 0, ?3, ?4)",
                params![self.ts, task, kind, data.to_string()],
            )
            .unwrap();
    }

    /// A turn of `agent` in `step`, from its start to its end, as the engine writes one down. Its commit is `hN`.
    fn turn(
        &mut self,
        task: i64,
        agent: &str,
        step: &str,
        by: &str,
        state: &str,
        cost: Option<f64>,
    ) -> i64 {
        self.turn += 1;
        self.ts += 60;
        let (n, before) = (self.turn, self.turn - 1);
        self.c
            .execute(
                "INSERT INTO turns (id, session_id, prompt, state, started_ts, head_start, head_end, by, request) \
                 VALUES (?1, ?2, 'p', ?3, ?4, 'h' || ?5, 'h' || ?1, ?6, 'p')",
                params![n, task, state, self.ts, before, by],
            )
            .unwrap();
        self.c
            .execute(
                "INSERT INTO meter (turn_id, task_id, started_ts, state, account, kind, model, step, workflow, cost_usd, no_cost) \
                 SELECT ?1, id, ?3, ?4, 'claude', 'claude', 'one', ?5, workflow, ?6, '' FROM tasks WHERE id = ?2",
                params![n, task, self.ts, state, step, cost],
            )
            .unwrap();
        let mut row = db::one(&self.c, "SELECT * FROM tasks WHERE id = ?1", params![task])
            .unwrap()
            .unwrap();
        // As a step puts its agent on the task: with the version of its file now.
        let file = versions(&self.c, "default", agent)
            .unwrap()
            .pop()
            .map(|v| v.id);
        row["named_agent"] = json!(agent);
        row["agent_file"] = json!(file.map(|f| f.to_string()).unwrap_or_default());
        self.copied(&mut row, agent);
        turn_begins(&self.c, n, &row, self.ts).unwrap();
        self.event(task, "prompt", json!({"text": "p", "by": by, "turn": n}));
        n
    }

    fn copied(&self, row: &mut Value, agent: &str) {
        if let Some(a) = self.files.borrow().get(agent) {
            row["agent_notes"] = json!(a.instructions);
            row["agent_learned"] = json!(a.learned);
            row["agent_tools"] = json!(a.tools.join(","));
            row["model"] = json!(a.model);
            row["effort"] = json!(a.effort);
            row["mode"] = json!(a.mode);
        }
    }

    /// What a turn is said to be of: its agent, which life of it and which version of its file.
    fn whose(&self, turn: i64) -> (Option<String>, i64, i64) {
        self.c
            .query_row(
                "SELECT agent, agent_life, agent_version FROM meter WHERE turn_id = ?1",
                params![turn],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap()
    }

    /// Turns as a Workroom leaves them that knows nothing of the track record.
    fn taken_elsewhere(&self, turns: &[i64]) {
        for t in turns {
            self.c
                .execute(
                    "UPDATE meter SET agent = NULL, agent_life = 0, agent_version = 0, whole = 0 WHERE turn_id = ?1",
                    params![t],
                )
                .unwrap();
        }
    }

    /// The question with which Workroom counts all of a turn's use.
    fn asked_whole(&self, turn: i64) {
        let ask = json!({"type": "control_request", "request_id": format!("workroom-total-{turn}-start")});
        self.c
            .execute(
                "INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?1, 1, ?2, 'out', ?3)",
                params![self.ts, turn, ask.to_string()],
            )
            .unwrap();
    }

    /// What a start does for the turns before it. Whether there was anything to fill in.
    fn start(&self) -> bool {
        let begun = older::begin(&self.c, 0, self.ts).unwrap();
        begun.inspect(|b| self.fill(b)).is_some()
    }

    fn fill(&self, begun: &older::Begun) {
        let mut whole = std::collections::HashSet::new();
        if let Some(mut line) = older::lines_before(&self.c, begun).unwrap() {
            while let Some((turns, to)) = older::whole_turns(&self.c, line).unwrap() {
                whole.extend(turns);
                line = to;
            }
        }
        let mut turn = begun.after;
        loop {
            let filled =
                older::next(&self.c, turn, begun.to, &whole, &|id| format!("Login {id}")).unwrap();
            if filled.is_empty() {
                break;
            }
            turn = older::keep(&self.c, &filled, self.ts).unwrap();
        }
        older::unmetered(&self.c, begun).unwrap();
        older::set_done(&self.c, begun, self.ts).unwrap();
    }

    fn moved(&self, task: i64, from: &str, to: &str, word: &str, by: &str) {
        let trigger = if by == "workflow" { "turn_end" } else { "" };
        self.event(
            task,
            "note",
            json!({"text": "Moved", "moved": {"from": from, "to": to, "word": word, "by": by, "trigger": trigger}}),
        );
        self.set(task, "step", to);
    }

    fn set(&self, task: i64, column: &str, value: &str) {
        self.c
            .execute(
                &format!("UPDATE tasks SET {column} = ?1 WHERE id = ?2"),
                params![value, task],
            )
            .unwrap();
    }

    fn close(&self, task: i64, state: &str) {
        self.set(task, "state", state);
        self.event(task, "state", json!({"state": state, "note": ""}));
    }

    fn agent(&self, id: &str, change: impl FnOnce(&mut NamedAgent), added: bool) -> i64 {
        let mut a = NamedAgent::from_json(
            id,
            &json!({"name": id, "kind": "claude", "model": "one", "instructions": "Be kind."}),
        );
        change(&mut a);
        let version = note_version(&self.c, "default", &a, added, self.ts).unwrap();
        self.files.borrow_mut().insert(id.into(), a);
        version
    }

    fn read(&self) {
        while !{
            let b = marks::next(&self.c).unwrap();
            marks::keep(&self.c, &b, 1).unwrap();
            b.end
        } {}
    }

    fn of(&self, who: &Subject, by: By, since: i64) -> Value {
        self.read();
        record(&load(&self.c, since).unwrap(), "default", by, who, since)
    }

    /// Tasks given to several agents as one piece of work: `state` and the kept one as the table `tries` has them, or, with
    /// `trial`, the two that tried a suggestion.
    fn given(&self, id: i64, tasks: &[i64], state: &str, kept: i64, trial: bool) {
        self.c
            .execute(
                "INSERT INTO tries (id, project_id, title, state, kept_task, created_ts) VALUES (?1, 1, 't', ?2, ?3, 1)",
                params![id, state, kept],
            )
            .unwrap();
        for (place, task) in (1i64..).zip(tasks) {
            self.c
                .execute(
                    "INSERT INTO attempts (task_id, try_id, place) VALUES (?1, ?2, ?3)",
                    params![task, id, place],
                )
                .unwrap();
        }
        if trial {
            self.c
                .execute(
                    "INSERT INTO trials (try_id, suggestion, org, agent, agent_name, kind, action, note, was, text, from_task) \
                     VALUES (?1, 1, 'default', 'ann', 'ann', 'note', 'add', '', '', 'w', 1)",
                    params![id],
                )
                .unwrap();
        }
    }

    /// A task of one turn that cost a dollar, worked on by `agent`; at rest, or closed as `state`.
    fn one(&mut self, id: i64, agent: &str, state: &str) {
        self.task(id, 1, agent, "");
        self.turn(id, agent, "doing", "person", "done", Some(1.0));
        if !state.is_empty() {
            self.close(id, state);
        }
    }

    fn agents(&self, id: &str) -> Value {
        self.of(&agent(id, 1), By::Agent, 0)["numbers"].clone()
    }
}

fn agent(id: &str, life: i64) -> Subject {
    Subject::Agent {
        id: id.into(),
        life,
    }
}

fn near(v: &Value, want: f64) -> bool {
    v.as_f64().is_some_and(|x| (x - want).abs() < 1e-9)
}

#[test]
fn each_agent_of_a_workflow_gets_its_own_numbers() {
    let mut m = Made::new();
    m.agent("ann", |_| (), true);
    m.agent("bo", |_| (), true);
    m.task(1, 1, "", "build");
    m.turn(1, "ann", "build", "person", "done", Some(1.0));
    m.moved(1, "build", "review", "ready", "workflow");
    m.turn(1, "bo", "review", "workflow", "done", Some(0.5));
    m.moved(1, "review", "build", "changes", "workflow");
    m.turn(1, "ann", "build", "workflow", "done", Some(2.0));
    m.moved(1, "build", "review", "ready", "workflow");
    m.turn(1, "bo", "review", "workflow", "done", Some(0.5));
    m.moved(1, "review", "accept", "approve", "workflow");
    // The person sends it back too, once, and then accepts it.
    m.moved(1, "accept", "build", "changes", "person");
    m.turn(1, "ann", "build", "workflow", "done", Some(1.0));
    m.moved(1, "build", "accept", "ready", "workflow");
    m.moved(1, "accept", "done", "approve", "person");
    let ann = m.agents("ann");
    assert_eq!(
        (&ann["tasks"], &ann["finished"], &ann["open"]),
        (&json!(1), &json!(1), &json!(0))
    );
    let back = &ann["sent_back"];
    assert_eq!(
        (
            &back["times"],
            &back["tasks"],
            &back["by_agent"],
            &back["by_person"],
            &back["by_workflow"]
        ),
        (&json!(2), &json!(1), &json!(1), &json!(1), &json!(0)),
        "{ann}"
    );
    assert!(
        near(&ann["cost"]["usd"], 4.0) && near(&ann["cost"]["each_finished"], 4.0),
        "{ann}"
    );
    let bo = m.agents("bo");
    assert_eq!(
        (&bo["finished"], &bo["sent_back"]["times"]),
        (&json!(1), &json!(0)),
        "{bo}"
    );
    assert!(near(&bo["cost"]["usd"], 1.0));
    // The same rows, by step and by workflow.
    let step = |s: &str| {
        let who = Subject::Step {
            workflow: "ship".into(),
            step: s.into(),
        };
        m.of(&who, By::Step, 0)["numbers"].clone()
    };
    assert_eq!(step("build")["sent_back"]["times"], json!(2));
    assert_eq!(step("review")["sent_back"]["times"], json!(0));
    let ship = m.of(&Subject::Workflow("ship".into()), By::Workflow, 0);
    assert!(near(&ship["numbers"]["cost"]["usd"], 5.0));
    assert_eq!(ship["numbers"]["tasks"], json!(1));
    let list = all(&load(&m.c, 0).unwrap(), "default", By::Agent, 0);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].1["sent_back"], json!(1));
}

#[test]
fn a_question_to_the_person_is_no_return_and_a_step_that_only_mends_is_the_builders_work_coming_back(
) {
    let mut m = Made::new();
    m.task(1, 1, "ann", "build");
    m.turn(1, "ann", "build", "person", "done", Some(1.0));
    m.moved(1, "build", "needs-me", "blocked", "workflow");
    m.moved(1, "needs-me", "build", "retry", "person");
    assert_eq!(m.agents("ann")["sent_back"]["times"], json!(0));
    m.turn(1, "ann", "build", "workflow", "done", Some(1.0));
    m.moved(1, "build", "review", "ready", "workflow");
    m.turn(1, "bo", "review", "workflow", "done", Some(1.0));
    // `fix` had no turn yet; the review had all its tries, so the task went to the person instead.
    m.moved(1, "review", "needs-me", "mend", "workflow");
    assert_eq!(m.agents("ann")["sent_back"]["by_agent"], json!(1));
    assert_eq!(m.agents("bo")["sent_back"]["times"], json!(0));
}

#[test]
fn a_failed_check_counts_once_a_commit_and_never_where_a_project_has_none() {
    let mut m = Made::new();
    m.task(1, 1, "ann", "");
    m.turn(1, "ann", "doing", "person", "done", None);
    for state in ["running", "failed", "failed", "unsure", "error"] {
        m.event(
            1,
            "check",
            json!({"check": 1, "state": state, "head": "h1"}),
        );
    }
    m.turn(1, "ann", "doing", "workroom", "done", None);
    m.event(
        1,
        "check",
        json!({"check": 2, "state": "failed", "head": "h2"}),
    );
    let ann = m.agents("ann");
    assert_eq!(
        (&ann["sent_back"]["check"], &ann["has_check"]),
        (&json!(2), &json!(true))
    );
    // Not reported is not known.
    assert_eq!(ann["cost"]["usd"], Value::Null);
    assert_eq!(ann["cost"]["turns_without_cost"], json!(2));
    m.task(2, 2, "eve", "");
    m.turn(2, "eve", "doing", "person", "done", None);
    let eve = m.agents("eve");
    assert_eq!(
        (&eve["has_check"], &eve["has_steps"]),
        (&json!(false), &json!(false))
    );
}

#[test]
fn a_reopened_task_counts_unless_it_was_given_up_or_nothing_changed() {
    let mut m = Made::new();
    let reopened = json!({"text": "Reopened.", "reopened": true});
    for (task, state) in [(1, "merged"), (2, "discarded"), (3, "merged")] {
        m.task(task, 1, "ann", "");
        m.turn(task, "ann", "doing", "person", "done", Some(1.0));
        m.close(task, state);
        m.event(task, "note", reopened.clone());
        m.event(task, "state", json!({"state": "idle"}));
        m.turn(task, "ann", "doing", "person", "done", Some(1.0));
    }
    m.event(3, "note", json!({"text": format!("{}. Ask for a change and it reopens again.", "Nothing changed in this turn, so the task stays finished")}));
    let ann = m.agents("ann");
    assert_eq!(
        (&ann["sent_back"]["reopened"], &ann["sent_back"]["times"]),
        (&json!(1), &json!(1))
    );
    // The messages that did it are the person's later messages, a number of its own.
    assert_eq!(ann["follow_ups"], json!(3));
}

#[test]
fn a_cut_a_stopped_and_a_refused_turn_count_against_nobody_and_cost_all_the_same() {
    let mut m = Made::new();
    for (task, state) in [(1, "interrupted"), (2, "stopped"), (3, "failed")] {
        m.task(task, 1, "ann", "build");
        m.turn(task, "ann", "build", "person", state, Some(1.5));
        m.moved(task, "build", "review", "", "");
        m.turn(task, "bo", "review", "workflow", "done", Some(0.1));
        m.moved(task, "review", "build", "changes", "workflow");
        m.event(
            task,
            "check",
            json!({"state": "failed", "head": format!("h{}", m.turn - 1)}),
        );
    }
    let ann = m.agents("ann");
    assert_eq!(
        (&ann["sent_back"]["times"], &ann["turns_cut"]),
        (&json!(0), &json!(3)),
        "{ann}"
    );
    assert!(near(&ann["cost"]["usd"], 4.5));
    // A turn that never started is no turn.
    m.turn(
        1,
        "ann",
        "build",
        "person",
        crate::budgets::NOT_STARTED,
        None,
    );
    assert_eq!(m.agents("ann")["turns"], json!(3));
}

#[test]
fn follow_ups_are_the_persons_later_words_and_not_a_turn_that_starts_again() {
    let mut m = Made::new();
    m.task(1, 1, "ann", "");
    let first = m.turn(1, "ann", "doing", "person", "interrupted", Some(1.0));
    let again = m.turn(1, "ann", "doing", "person", "done", Some(1.0));
    m.c.execute(
        "UPDATE turns SET request = 'do it' WHERE id = ?1",
        params![again],
    )
    .unwrap();
    assert_eq!(m.agents("ann")["follow_ups"], json!(0), "{first}");
    m.event(
        1,
        "prompt",
        json!({"text": "and that", "by": "person", "turn": again, "steered": true}),
    );
    m.turn(1, "ann", "doing", "person", "done", Some(1.0));
    m.event(
        1,
        "note",
        json!({"text": "You wrote: x", "comment": true, "by": "person"}),
    );
    m.turn(1, "ann", "doing", "task/9", "done", Some(1.0));
    let ann = m.agents("ann");
    assert_eq!(
        (&ann["follow_ups"], &ann["sent_back"]["times"]),
        (&json!(3), &json!(0))
    );
}

#[test]
fn an_agent_moved_to_another_model_has_numbers_for_each_and_before_and_after() {
    let mut m = Made::new();
    let v1 = m.agent("ann", |_| (), true);
    assert_eq!(
        m.agent("ann", |_| (), false),
        v1,
        "the same file is no new version"
    );
    m.task(1, 1, "ann", "");
    m.turn(1, "ann", "doing", "person", "done", Some(1.0));
    m.close(1, "merged");
    m.task(2, 1, "ann", "");
    m.turn(2, "ann", "doing", "person", "done", Some(1.0));
    m.ts += DAY;
    m.agent(
        "ann",
        |a| {
            a.model = "two".into();
            a.instructions = "Be quick.".into();
        },
        false,
    );
    // Changed words that change nothing of the work are no change.
    m.agent(
        "ann",
        |a| {
            a.model = "two".into();
            a.instructions = "Be quick.".into();
            a.about = "x".into();
        },
        false,
    );
    for task in [2, 3] {
        if task == 3 {
            m.task(3, 1, "ann", "");
        }
        let n = m.turn(task, "ann", "doing", "person", "done", Some(3.0));
        m.c.execute(
            "UPDATE meter SET model = 'two' WHERE turn_id = ?1",
            params![n],
        )
        .unwrap();
        m.close(task, "merged");
    }
    let who = agent("ann", 1);
    let r = m.of(&who, By::Agent, 0);
    assert_eq!(r["numbers"]["finished"], json!(3));
    assert!(near(&r["numbers"]["cost"]["usd"], 8.0));
    let two = &r["by_model"][0];
    assert_eq!(
        (
            &two["model"],
            &two["numbers"]["tasks"],
            &two["tasks_of_several"]
        ),
        (&json!("two"), &json!(2), &json!(1))
    );
    // The task of both models is in neither's cost for a finished task.
    assert!(near(&two["numbers"]["cost"]["each_finished"], 3.0), "{two}");
    assert!(near(
        &r["by_model"][1]["numbers"]["cost"]["each_finished"],
        1.0
    ));
    let ch = changes(&m.c, &load(&m.c, 0).unwrap(), "default", "ann", 1).unwrap();
    assert_eq!(ch["dates"].as_array().unwrap().len(), 1, "{ch}");
    let what: Vec<&str> = ch["dates"][0]["what"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["what"].as_str().unwrap())
        .collect();
    assert_eq!(what, ["instructions", "model"]);
    let latest = &ch["latest"];
    assert_eq!(
        (
            &latest["before"]["tasks"],
            &latest["after"]["tasks"],
            &latest["tasks_on_both_sides"]
        ),
        (&json!(1), &json!(1), &json!(1))
    );
}

#[test]
fn an_older_way_of_counting_is_never_put_beside_the_new_one() {
    let mut m = Made::new();
    m.task(1, 1, "ann", "");
    let old = m.turn(1, "ann", "doing", "person", "done", Some(0.2));
    m.turn(1, "ann", "doing", "person", "done", Some(4.0));
    m.close(1, "merged");
    m.c.execute(
        "UPDATE meter SET whole = 0 WHERE turn_id = ?1",
        params![old],
    )
    .unwrap();
    m.task(2, 1, "ann", "");
    m.turn(2, "ann", "doing", "person", "done", Some(5.0));
    m.close(2, "merged");
    m.task(3, 1, "ann", "");
    m.turn(3, "ann", "doing", "person", "stopped", Some(1.0));
    m.close(3, "discarded");
    let ann = m.agents("ann");
    let cost = &ann["cost"];
    assert!(
        near(&cost["usd"], 6.0) && near(&cost["each_finished"], 6.0),
        "what a dropped task cost counts in it: {cost}"
    );
    assert_eq!(
        cost["each_finished_of"],
        json!({"finished": 1, "dropped": 1, "left_out": 1})
    );
    assert!(near(&cost["earlier"]["usd"], 4.2) && cost["earlier"]["tasks"] == 1);
    // A finished task with a turn that named no cost has no known cost.
    m.task(4, 1, "ann", "");
    m.turn(4, "ann", "doing", "person", "done", Some(9.0));
    m.turn(4, "ann", "doing", "person", "done", None);
    m.close(4, "merged");
    assert!(near(&m.agents("ann")["cost"]["each_finished"], 6.0));
}

#[test]
fn work_with_no_agent_goes_under_its_login_and_chats_are_no_tasks() {
    let mut m = Made::new();
    m.task(1, 2, "", "");
    m.turn(1, "", "doing", "person", "done", Some(1.0));
    m.task(2, 3, "", "");
    m.turn(2, "", "doing", "person", "done", Some(1.0));
    m.read();
    let list = all(&load(&m.c, 0).unwrap(), "default", By::Agent, 0);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].0, Subject::Login("claude".into()));
    assert_eq!(list[0].1["tasks"], json!(1));
    assert!(all(&load(&m.c, 0).unwrap(), "other", By::Agent, 0).is_empty());
}

#[test]
fn a_period_takes_the_tasks_worked_on_in_it_whole() {
    let mut m = Made::new();
    m.task(1, 1, "ann", "");
    m.turn(1, "ann", "doing", "person", "done", Some(1.0));
    m.task(2, 1, "ann", "");
    m.turn(2, "ann", "doing", "person", "done", Some(1.0));
    m.ts += 40 * DAY;
    m.turn(2, "ann", "doing", "person", "done", Some(1.0));
    let r = m.of(&agent("ann", 1), By::Agent, m.ts - 30 * DAY);
    assert_eq!(r["numbers"]["tasks"], json!(1));
    assert!(near(&r["numbers"]["cost"]["usd"], 2.0));
    assert_eq!(r["tasks"].as_array().unwrap().len(), 1);
}

#[test]
fn an_attempt_that_was_not_kept_is_no_dropped_task_and_its_cost_is_said_by_itself() {
    let mut m = Made::new();
    // A task of its own that was finished and one that was dropped; then two works where one was kept, one where none was,
    // one still open, one still open with an attempt discarded by itself, and a trial of a suggestion.
    m.one(1, "ann", "merged");
    m.one(2, "ann", "discarded");
    m.one(3, "ann", "merged");
    m.one(4, "bo", "discarded");
    m.given(1, &[3, 4], "kept", 3, false);
    m.one(5, "ann", "discarded");
    m.one(6, "bo", "merged");
    m.given(2, &[5, 6], "kept", 6, false);
    m.one(7, "ann", "discarded");
    m.one(8, "bo", "discarded");
    m.given(3, &[7, 8], "none", 0, false);
    m.one(9, "ann", "");
    m.one(10, "bo", "");
    m.given(4, &[9, 10], "open", 0, false);
    m.one(11, "ann", "discarded");
    m.one(12, "bo", "");
    m.given(5, &[11, 12], "open", 0, false);
    m.one(13, "ann", "discarded");
    m.one(14, "ann", "discarded");
    m.given(6, &[13, 14], "none", 0, true);
    let ann = m.agents("ann");
    let became = ["tasks", "finished", "dropped", "open"].map(|k| ann[k].as_i64().unwrap());
    assert_eq!(became, [4, 2, 1, 1], "{ann}");
    assert_eq!(ann["given"], json!({"times": 2, "kept": 1, "none": 1}));
    let cost = &ann["cost"];
    assert!(near(&cost["usd"], 9.0), "the total stays the total: {cost}");
    // Three dollars were spent on two finished tasks and a dropped one.
    assert!(near(&cost["each_finished"], 1.5), "{cost}");
    assert_eq!(cost["each_finished_of"]["dropped"], json!(1));
    assert!(near(&cost["not_kept"]["usd"], 5.0), "{cost}");
    assert_eq!(
        [&cost["not_kept"]["attempts"], &cost["not_kept"]["trials"]],
        [&json!(3), &json!(2)]
    );
    // The list under the numbers holds the same tasks, and a program and model the same numbers.
    let r = m.of(&agent("ann", 1), By::Agent, 0);
    let mut ids: Vec<i64> = r["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, [1, 2, 3, 9], "{}", r["tasks"]);
    assert_eq!(r["by_model"][0]["numbers"]["given"], ann["given"]);
    assert_eq!(r["by_model"][0]["numbers"]["dropped"], json!(1));
}

#[test]
fn an_agent_with_two_attempts_at_one_work_was_given_it_once_and_one_without_any_says_nothing() {
    let mut m = Made::new();
    m.one(1, "ann", "merged");
    m.one(2, "ann", "discarded");
    m.given(1, &[1, 2], "kept", 1, false);
    m.one(3, "bo", "merged");
    let (ann, bo) = (m.agents("ann"), m.agents("bo"));
    assert_eq!(ann["given"], json!({"times": 1, "kept": 1, "none": 0}));
    assert_eq!([&ann["tasks"], &ann["dropped"]], [&json!(1), &json!(0)]);
    assert_eq!(bo["given"], json!({"times": 0, "kept": 0, "none": 0}));
    assert_eq!(bo["cost"]["not_kept"], Value::Null);
}

#[test]
fn before_and_after_a_change_and_the_last_days_go_by_the_same_rule() {
    let mut m = Made::new();
    m.agent("ann", |_| (), true);
    m.one(1, "ann", "merged");
    m.one(2, "ann", "discarded");
    m.given(1, &[1, 2], "kept", 1, false);
    m.ts += 40 * DAY;
    m.agent("ann", |a| a.model = "two".into(), false);
    m.one(3, "ann", "merged");
    m.one(4, "ann", "discarded");
    m.given(2, &[3, 4], "kept", 3, false);
    m.one(5, "ann", "discarded");
    m.one(6, "ann", "discarded");
    m.given(3, &[5, 6], "none", 0, true);
    m.read();
    let ch = changes(&m.c, &load(&m.c, 0).unwrap(), "default", "ann", 1).unwrap();
    for side in ["before", "after"] {
        let n = &ch["latest"][side];
        assert_eq!(
            [&n["tasks"], &n["dropped"], &n["given"]["kept"]],
            [&json!(1), &json!(0), &json!(1)],
            "{side}: {ch}"
        );
    }
    let last = m.of(&agent("ann", 1), By::Agent, m.ts - 30 * DAY)["numbers"].clone();
    let trials = &last["cost"]["not_kept"]["trials"];
    assert_eq!(
        [&last["tasks"], &last["given"]["times"], trials],
        [&json!(1), &json!(1), &json!(2)],
        "{last}"
    );
}

#[test]
fn whose_a_task_is_is_unsure_only_in_the_second_another_agent_took_the_name() {
    let mut m = Made::new();
    m.agent("ann", |_| (), true);
    let first = m.ts;
    m.ts += 60;
    note_removed(&m.c, "default", "ann", m.ts).unwrap();
    m.agent("ann", |_| (), true);
    let all = versions(&m.c, "default", "ann").unwrap();
    assert!(life_unsure(&all, 2, m.ts));
    assert!(!life_unsure(&all, 2, m.ts + 1), "made after it");
    assert!(!life_unsure(&all, 1, first), "none had the name before");
}

#[test]
fn an_agent_of_a_removed_organization_does_not_go_on_when_its_file_is_there_again() {
    let mut m = Made::new();
    m.agent("ann", |_| (), true);
    m.agent("bob", |_| (), true);
    m.agent("cat", |_| (), true);
    m.ts += 60;
    note_removed(&m.c, "default", "cat", m.ts).unwrap();
    // Bob's file was taken away by hand a while before.
    let file = |id: &str| crate::agent_files::Listed {
        id: id.into(),
        file: Default::default(),
        agent: Ok(m.files.borrow()[id].clone()),
    };
    note_folder(&m.c, "default", &[file("ann")], m.ts).unwrap();
    note_org_removed(&m.c, "other", m.ts).unwrap();
    assert!(!versions(&m.c, "default", "ann").unwrap()[0].ended());
    let gone = m.ts;
    note_org_removed(&m.c, "default", gone + 60).unwrap();
    let last = |id: &str| versions(&m.c, "default", id).unwrap().pop().unwrap();
    for (id, ts) in [("ann", gone + 60), ("bob", gone), ("cat", gone)] {
        let last = last(id);
        assert_eq!((last.how.as_str(), last.ts, last.life), (REMOVED, ts, 1));
    }
    // The same files again, word for word.
    let again = [file("ann"), file("bob"), file("cat")];
    note_folder(&m.c, "default", &again, gone + 120).unwrap();
    for id in ["ann", "bob", "cat"] {
        assert_eq!(last(id).life, 2, "{id}");
    }
}

#[test]
fn an_agent_made_again_with_the_same_id_starts_from_nothing() {
    let mut m = Made::new();
    m.agent("ann", |_| (), true);
    m.task(1, 1, "ann", "");
    m.turn(1, "ann", "doing", "person", "done", Some(1.0));
    m.ts += 60;
    note_removed(&m.c, "default", "ann", m.ts).unwrap();
    m.ts += 60;
    m.agent("ann", |_| (), true);
    assert_eq!(
        m.agents("ann")["tasks"],
        json!(1),
        "the removed one keeps its numbers"
    );
    assert_eq!(
        m.of(&agent("ann", 2), By::Agent, 0)["numbers"]["tasks"],
        json!(0)
    );
    // Its file away for a while and back as it was: the same agent. Back as another: another.
    let folder = |files: Vec<crate::agent_files::Listed>| {
        note_folder(&m.c, "default", &files, m.ts).unwrap()
    };
    folder(Vec::new());
    m.agent("ann", |_| (), false);
    assert_eq!(
        versions(&m.c, "default", "ann")
            .unwrap()
            .pop()
            .unwrap()
            .life,
        2
    );
    folder(Vec::new());
    m.agent("ann", |a| a.model = "two".into(), false);
    assert_eq!(
        versions(&m.c, "default", "ann")
            .unwrap()
            .pop()
            .unwrap()
            .life,
        3
    );
}

fn older_rows(m: &Made) {
    m.c.execute_batch(
        "UPDATE meter SET agent = NULL, agent_life = 0, agent_version = 0, whole = 0",
    )
    .unwrap();
    assert!(m.start());
}

#[test]
fn older_turns_get_their_agent_only_where_what_is_stored_says_it() {
    let mut m = Made::new();
    // No step put another on it.
    m.task(1, 1, "ann", "");
    let whole = m.turn(1, "ann", "doing", "person", "done", Some(1.0));
    // Steps did: one turn has the event of its start, the other has not.
    m.task(2, 1, "bo", "build");
    m.set(2, "own_agent", "{\"named_agent\": \"\"}");
    let said = m.turn(2, "cy", "build", "workflow", "done", Some(1.0));
    m.event(
        2,
        "workflow",
        json!({"action": "start_agent", "result": "started", "turn": said, "agent": "cy"}),
    );
    m.turn(2, "bo", "review", "person", "done", Some(1.0));
    // A turn from before the meter.
    m.task(3, 1, "", "");
    m.turn(3, "", "doing", "person", "done", Some(1.0));
    m.c.execute("INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (900, 3, 'p', 'done', 1)", []).unwrap();
    m.event(
        3,
        "prompt",
        json!({"text": "p", "by": "person", "turn": 900}),
    );
    let ask = |t: i64| {
        json!({"type": "control_request", "request_id": format!("workroom-total-{t}-start")})
            .to_string()
    };
    for (turn, dir, body) in [
        (whole, "out", ask(whole)),
        // Words about it, and another turn's, prove nothing.
        (
            said,
            "out",
            json!({"type": "user", "text": format!("\"{}\"", ask(said))}).to_string(),
        ),
        (said, "in", ask(said)),
    ] {
        m.c.execute(
            "INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?4, 1, ?1, ?2, ?3)",
            params![turn, dir, body, m.ts],
        )
        .unwrap();
    }
    older_rows(&m);
    let ann = m.agents("ann");
    assert_eq!(ann["tasks"], json!(1));
    assert!(
        near(&ann["cost"]["usd"], 1.0),
        "its cost was counted whole: {ann}"
    );
    let cy = m.agents("cy");
    assert_eq!(
        (&cy["tasks"], &cy["cost"]["usd"]),
        (&json!(1), &Value::Null)
    );
    assert!(near(&cy["cost"]["earlier"]["usd"], 1.0));
    assert_eq!(m.agents("bo")["tasks"], json!(0), "never guessed");
    assert_eq!(
        m.of(&Subject::Unknown, By::Agent, 0)["numbers"]["tasks"],
        json!(1)
    );
    assert_eq!(
        m.of(&Subject::Login("claude".into()), By::Agent, 0)["numbers"]["cost"]["usd"],
        Value::Null
    );
}

#[test]
fn an_older_turn_no_step_started_has_who_answers_its_prompt() {
    let mut m = Made::new();
    m.agent("cy", |a| a.name = "Cy the builder".into(), true);
    for id in ["bo", "bea"] {
        m.agent(id, |a| a.name = "Same name".into(), true);
    }
    m.agent("local", |a| a.name = "Login claude".into(), true);
    m.task(1, 1, "", "build");
    m.set(1, "own_agent", "{\"named_agent\": \"\"}");
    let said = |m: &Made, turn: i64, name: Value| {
        m.event(
            1,
            "prompt",
            json!({"text": "p", "turn": turn, "agent": name}),
        )
    };
    // Started by the step, cut by a restart, and gone on with: only the first has the step's event.
    let first = m.turn(1, "cy", "build", "workflow", "interrupted", None);
    m.event(
        1,
        "workflow",
        json!({"action": "start_agent", "result": "started", "turn": first, "agent": "cy"}),
    );
    said(&m, first, json!("Cy the builder"));
    let on = m.turn(1, "cy", "build", "workflow", "done", None);
    said(&m, on, json!("Cy the builder"));
    m.moved(1, "build", "review", "ready", "workflow");
    // A start that waited names no turn, and may never have come to one.
    m.event(
        1,
        "workflow",
        json!({"action": "start_agent", "result": "started", "turn": 0, "agent": "cy"}),
    );
    let mut unsure = Vec::new();
    for name in [
        json!("Same name"),
        json!("Login claude"),
        json!("Somebody"),
        json!(""),
        Value::Null,
    ] {
        let turn = m.turn(1, "", "review", "workflow", "done", None);
        said(&m, turn, name);
        unsure.push(turn);
    }
    unsure.push(m.turn(1, "", "review", "workflow", "done", None));
    m.moved(1, "review", "build", "changes", "workflow");
    older_rows(&m);
    assert_eq!(m.whose(on), (Some("cy".into()), 1, 0));
    for turn in unsure {
        assert_eq!(m.whose(turn).0, None, "never guessed: {turn}");
    }
    // With no agent of that name it was the login the turn ran on, and no other login.
    let own = m.turn(1, "", "review", "workspace", "done", None);
    let other = m.turn(1, "", "review", "workspace", "done", None);
    m.c.execute(
        "UPDATE meter SET account = 'plain' WHERE turn_id = ?1",
        params![own],
    )
    .unwrap();
    for turn in [own, other] {
        said(&m, turn, json!("Login plain"));
    }
    m.taken_elsewhere(&[own, other]);
    assert!(m.start());
    assert_eq!(m.whose(own).0, Some(String::new()));
    assert_eq!(m.whose(other).0, None);
}

#[test]
fn turns_an_earlier_start_left_open_are_looked_at_once_more() {
    let mut m = Made::new();
    m.agent("cy", |_| (), true);
    let v = m.agent("ann", |_| (), true);
    m.task(1, 1, "", "build");
    m.set(1, "own_agent", "{\"named_agent\": \"\"}");
    m.set(1, "agent_file", &v.to_string());
    let made = m.turn(1, "cy", "build", "workflow", "done", None);
    m.event(
        1,
        "prompt",
        json!({"text": "p", "turn": made, "agent": "cy"}),
    );
    m.moved(1, "build", "review", "ready", "workflow");
    let review = m.turn(1, "ann", "review", "workflow", "done", None);
    m.moved(1, "review", "build", "changes", "workflow");
    m.taken_elsewhere(&[made]);
    // As the Workroom before this one leaves it: all looked at, one turn not known, its returns read.
    older::begin(&m.c, 0, 1).unwrap();
    m.c.execute_batch(&format!(
        "DELETE FROM upkeep WHERE name = 'track_older_names';
         INSERT OR REPLACE INTO upkeep (name, stage, lines, ts) VALUES ('track_older', 'done', {review}, 1)"
    ))
    .unwrap();
    assert_eq!(m.agents("cy")["tasks"], json!(0));
    assert!(!older::done(&m.c).unwrap());
    let begun = older::begin(&m.c, 0, 2).unwrap().unwrap();
    // The record was read by then, and the versions tasks run with since are no older Workroom's.
    assert_eq!(
        (begun.after, begun.seen, begun.to, begun.record),
        (0, review, review, None)
    );
    // Cut in the middle, it is begun again.
    assert!(m.start() && older::done(&m.c).unwrap() && !m.start());
    assert_eq!(m.agents("cy")["tasks"], json!(1));
    assert_eq!(m.agents("cy")["sent_back"]["by_agent"], json!(1));
    assert_eq!(m.whose(review), (Some("ann".into()), 1, v));
}

#[test]
fn the_records_history_gives_older_turns_the_agent_of_their_time() {
    let dir = testdir::TestDir::new("track", "history");
    let file = dir.join("ledger.ndjson");
    let line = |ts: i64, action: &str, detail: Value| {
        json!({"seq": 1, "ts": ts, "actor": "person", "action": action, "detail": detail})
            .to_string()
    };
    let a = |model: &str| json!({"id": "ann", "org": "default", "name": "Ann", "kind": "claude", "model": model, "instructions": "Be kind."});
    let text = NamedAgent::from_json("ann", &a("two")).render();
    std::fs::write(
        &file,
        [
            line(100, "named_agent.add", a("one")),
            line(200, "named_agent.change", a("two")),
            line(
                300,
                "named_agent.remove",
                json!({"id": "ann", "org": "default", "text": text}),
            ),
            line(400, "named_agent.add", a("one")),
            line(500, "named_agent.change", a("three")),
            line(600, "task.create", json!({"text": "named_agent.add"})),
        ]
        .join("\n"),
    )
    .unwrap();
    let mut m = Made::new();
    // The folder is looked at first at a start, then the record.
    m.agent(
        "ann",
        |a| {
            a.name = "Ann".into();
            a.model = "three".into();
        },
        false,
    );
    let history = older::history(&file, u64::MAX).unwrap();
    older::keep_history(&m.c, &history).unwrap();
    older::keep_history(&m.c, &history).unwrap();
    let all = versions(&m.c, "default", "ann").unwrap();
    assert_eq!(
        all.iter().map(|v| v.life).collect::<Vec<_>>(),
        [-1, -1, -1, 1, 1, 1]
    );
    assert_eq!(
        [50, 150, 350, 450, 9_999_999].map(|ts| life_at(&all, ts)),
        [0, -1, -1, 1, 1]
    );
    m.ts = 450;
    m.task(1, 1, "ann", "");
    m.turn(1, "ann", "doing", "person", "done", Some(1.0));
    older_rows(&m);
    let ch = changes(&m.c, &load(&m.c, 0).unwrap(), "default", "ann", 1).unwrap();
    assert_eq!(
        ch["dates"],
        json!([{"ts": 500, "what": [{"what": "model", "from": "one", "to": "three"}]}])
    );
    // The turn at 510 ran on what its task copied at 450: which file that was is not known here.
    assert_eq!(ch["latest"]["tasks_on_both_sides"], json!(1), "{ch}");
    assert!(older::history(&dir.join("none"), 9).unwrap().is_empty());
}

#[test]
fn a_change_made_while_the_record_is_read_is_kept_once() {
    let dir = testdir::TestDir::new("track", "history-once");
    let file = dir.join("ledger.ndjson");
    let line = |ts: i64, action: &str, model: &str| {
        let detail = json!({"id": "ann", "org": "default", "name": "ann", "kind": "claude", "model": model, "instructions": "Be kind."});
        json!({"seq": 1, "ts": ts, "actor": "person", "action": action, "detail": detail})
            .to_string()
            + "\n"
    };
    let long = || std::fs::metadata(&file).unwrap().len();
    std::fs::write(&file, line(100, "named_agent.add", "one")).unwrap();
    let mut m = Made::new();
    m.ts = 200;
    let begun = older::begin(&m.c, long(), m.ts).unwrap().unwrap();
    m.agent("ann", |_| (), false);
    // Changed on the page before the record was read.
    m.ts = 300;
    m.agent("ann", |a| a.model = "two".into(), false);
    let all = line(100, "named_agent.add", "one") + &line(300, "named_agent.change", "two");
    std::fs::write(&file, all).unwrap();
    let dates = |begun: older::Begun| {
        let history = older::history(&file, begun.record.unwrap()).unwrap();
        older::keep_history(&m.c, &history).unwrap();
        changes(&m.c, &load(&m.c, 0).unwrap(), "default", "ann", 1).unwrap()["dates"].clone()
    };
    let once = json!([{"ts": 300, "what": [{"what": "model", "from": "one", "to": "two"}]}]);
    assert_eq!(dates(begun), once);
    // Workroom stopped before it had filled in everything: the next start reads no more of the record than this one.
    let again = older::begin(&m.c, long(), m.ts).unwrap().unwrap();
    assert_eq!(again.record, begun.record);
    assert_eq!(dates(again), once);
}

#[test]
fn turns_an_earlier_workroom_took_since_are_filled_in_at_the_next_start() {
    let mut m = Made::new();
    let v1 = m.agent("ann", |_| (), true);
    m.task(1, 1, "ann", "");
    let first = m.turn(1, "ann", "doing", "person", "done", Some(1.0));
    m.set(1, "agent_file", &v1.to_string());
    m.asked_whole(first);
    assert!(m.start(), "the first time there is something to look at");
    assert!(!m.start(), "and nothing is left for the next");
    assert_eq!(m.whose(first), (Some("ann".into()), 1, v1));
    // Gone back to an earlier Workroom: two turns, one on another task; then updated again.
    m.task(2, 1, "", "");
    let since = [
        m.turn(1, "ann", "doing", "person", "done", Some(2.0)),
        m.turn(2, "", "doing", "person", "done", Some(3.0)),
    ];
    m.taken_elsewhere(&since);
    since.iter().for_each(|t| m.asked_whole(*t));
    assert!(m.start() && older::done(&m.c).unwrap());
    let ann = m.agents("ann");
    assert!(
        near(&ann["cost"]["usd"], 3.0) && ann["cost"]["earlier"].is_null(),
        "{ann}"
    );
    let who = Subject::Login("claude".into());
    assert!(near(
        &m.of(&who, By::Agent, 0)["numbers"]["cost"]["usd"],
        3.0
    ));
    // Which version of its file that was, nobody kept.
    assert_eq!(m.whose(since[0]), (Some("ann".into()), 1, 0));
    assert!(!m.start());
}

#[test]
fn a_task_an_earlier_workroom_put_an_agent_on_is_not_under_an_old_version() {
    let mut m = Made::new();
    let v1 = m.agent("ann", |_| (), true);
    let bo = m.agent("bo", |_| (), true);
    let v2 = m.agent("ann", |a| a.model = "two".into(), false);
    m.task(1, 1, "ann", "");
    let t = m.turn(1, "ann", "doing", "person", "done", None);
    let begins = |version: i64, change: &dyn Fn(&mut Value)| {
        let mut row = db::one(&m.c, "SELECT * FROM tasks WHERE id = 1", [])
            .unwrap()
            .unwrap();
        m.copied(&mut row, "ann");
        row["agent_file"] = json!(version.to_string());
        change(&mut row);
        turn_begins(&m.c, t, &row, m.ts).unwrap();
        m.whose(t).2
    };
    assert_eq!(begins(v2, &|_| ()), v2);
    // A model the person picked for the task alone says nothing against the version.
    assert_eq!(begins(v2, &|r| r["model"] = json!("three")), v2);
    assert_eq!(begins(v1, &|r| r["model"] = json!("three")), v1);
    // The row holds what a later version says, or no version, or it is another agent's.
    assert_eq!(begins(v1, &|_| ()), 0);
    assert_eq!(begins(v2, &|r| r["agent_notes"] = json!("Be bold.")), 0);
    assert_eq!(begins(bo, &|_| ()), 0);
}

#[test]
fn a_turn_that_starts_while_older_work_is_filled_in_is_not_from_before_the_meter() {
    let mut m = Made::new();
    m.task(1, 1, "ann", "");
    let first = m.turn(1, "ann", "doing", "person", "done", Some(1.0));
    let begun = older::begin(&m.c, 0, m.ts).unwrap().unwrap();
    // Written, and not in the meter yet.
    let second = m.turn(1, "ann", "doing", "person", "running", Some(2.0));
    m.c.execute(
        "UPDATE meter SET turn_id = -1 WHERE turn_id = ?1",
        params![second],
    )
    .unwrap();
    m.fill(&begun);
    m.c.execute(
        "UPDATE meter SET turn_id = ?1 WHERE turn_id = -1",
        params![second],
    )
    .unwrap();
    let cost = m.agents("ann")["cost"].clone();
    assert!(
        near(&cost["usd"], 3.0) && cost["earlier"].is_null(),
        "{cost}"
    );
    // One whose start was cut between the two ran no program: at the next start it is no reason either.
    m.c.execute("INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (50, 1, 'p', 'interrupted', 1)", []).unwrap();
    assert!(m.start());
    assert!(m.agents("ann")["cost"]["earlier"].is_null(), "{first}");
}

#[test]
fn a_check_that_fails_on_what_no_turn_made_is_held_against_nobody() {
    let mut m = Made::new();
    m.task(1, 1, "ann", "");
    m.turn(1, "ann", "doing", "person", "done", None);
    let failed = |head: &str| m.event(1, "check", json!({"state": "failed", "head": head}));
    // The newest version was brought in, twice, and is broken itself.
    failed("combined-1");
    failed("combined-2");
    assert_eq!(m.agents("ann")["sent_back"]["times"], json!(0));
    failed("h1");
    assert_eq!(m.agents("ann")["sent_back"]["check"], json!(1));
}

#[test]
fn a_stopped_turn_does_not_hide_the_work_that_was_returned() {
    let mut m = Made::new();
    m.task(1, 1, "", "build");
    m.turn(1, "ann", "build", "person", "done", None);
    m.turn(1, "ann", "build", "person", "stopped", None);
    m.moved(1, "build", "review", "ready", "person");
    m.turn(1, "bo", "review", "workflow", "done", None);
    m.moved(1, "review", "build", "changes", "workflow");
    assert_eq!(m.agents("ann")["sent_back"]["by_agent"], json!(1));
    // The same for a task that is reopened.
    m.task(2, 1, "eve", "");
    m.turn(2, "eve", "doing", "person", "done", None);
    m.turn(2, "eve", "doing", "person", "interrupted", None);
    m.close(2, "merged");
    m.event(2, "note", json!({"text": "Reopened.", "reopened": true}));
    assert_eq!(m.agents("eve")["sent_back"]["reopened"], json!(1));
    // Where every turn of the step was cut, an earlier step's work is not what came back.
    m.task(3, 1, "", "build");
    m.turn(3, "cy", "build", "person", "done", None);
    m.moved(3, "build", "review", "ready", "workflow");
    m.turn(3, "bo", "review", "workflow", "done", None);
    m.moved(3, "review", "fix", "mend", "workflow");
    m.turn(3, "dee", "fix", "workflow", "stopped", None);
    m.moved(3, "fix", "review", "ready", "person");
    m.turn(3, "bo", "review", "workflow", "done", None);
    m.moved(3, "review", "fix", "mend", "workflow");
    assert_eq!(m.agents("cy")["sent_back"]["times"], json!(1));
    assert_eq!(m.agents("dee")["sent_back"]["times"], json!(0));
}

#[test]
fn only_the_reopening_that_changed_nothing_is_taken_away_however_often_it_is_read() {
    let mut m = Made::new();
    let reopened = json!({"text": "Reopened.", "reopened": true});
    m.task(1, 1, "ann", "");
    m.turn(1, "ann", "doing", "person", "done", None);
    m.close(1, "merged");
    m.event(1, "note", reopened.clone());
    m.turn(1, "ann", "doing", "person", "done", None);
    m.event(
        1,
        "note",
        json!({"text": "Nothing changed in this turn, so the task stays finished. Ask."}),
    );
    // A look that has read this much and is held up before it keeps it.
    let slow = marks::next(&m.c).unwrap();
    m.read();
    m.close(1, "merged");
    m.event(1, "note", reopened);
    let real = |m: &Made| m.agents("ann")["sent_back"]["reopened"].clone();
    assert_eq!(real(&m), json!(1));
    m.c.execute("UPDATE upkeep SET lines = 0 WHERE name = 'track_marks'", [])
        .unwrap();
    marks::keep(&m.c, &slow, 1).unwrap();
    let kept: i64 =
        m.c.query_row(
            "SELECT COUNT(*) FROM work_marks WHERE kind = 'reopened'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 1, "the later one is there still");
    assert_eq!(real(&m), json!(1));
}

#[test]
fn what_is_sent_again_after_a_move_to_another_login_is_no_follow_up() {
    let mut m = Made::new();
    m.task(1, 1, "ann", "");
    m.turn(1, "ann", "doing", "person", "failed", None);
    let moved = |words: &str| {
        m.event(1, "note", json!({"text": format!("You moved this task to Second. {words}"), "runs_as": {"from": "a", "to": "b"}}))
    };
    moved("It goes on there now, in a new conversation in the same work.");
    m.turn(1, "ann", "doing", "person", "done", None);
    assert_eq!(m.agents("ann")["follow_ups"], json!(0));
    // Moved without going on, the next message is the person's own, and so is another one after a move that went on.
    let moved = |m: &Made, words: &str| {
        m.event(1, "note", json!({"text": format!("You moved this task to Second. {words}"), "runs_as": {"from": "a", "to": "b"}}))
    };
    moved(
        &m,
        "Its next turn starts a new conversation in the same work.",
    );
    m.turn(1, "ann", "doing", "person", "done", None);
    assert_eq!(m.agents("ann")["follow_ups"], json!(1));
    moved(
        &m,
        "It goes on there now, in a new conversation in the same work.",
    );
    let words = json!({"text": "now this", "by": "person", "turn": m.turn});
    m.event(1, "prompt", words);
    assert_eq!(m.agents("ann")["follow_ups"], json!(2));
}

#[test]
fn what_an_agent_may_do_without_asking_is_a_change_and_whom_it_may_message_is_none() {
    let mut m = Made::new();
    m.agent("ann", |_| (), true);
    m.ts += 60;
    m.agent("ann", |a| a.messages = "off".into(), false);
    m.ts += 60;
    m.agent(
        "ann",
        |a| {
            a.messages = "off".into();
            a.mode = "accept-edits".into();
        },
        false,
    );
    let ch = changes(&m.c, &load(&m.c, 0).unwrap(), "default", "ann", 1).unwrap();
    assert_eq!(
        ch["dates"],
        json!([{"ts": m.ts, "what": [{"what": "mode", "from": "", "to": "accept-edits"}]}])
    );
}

#[test]
fn a_note_an_agent_got_is_a_change_of_it_and_an_agent_without_one_is_as_before() {
    let mut m = Made::new();
    let first = m.agent("ann", |_| (), true);
    // What was kept before there were notes says nothing of them, and is the same version still.
    let kept = versions(&m.c, "default", "ann").unwrap().remove(0).said;
    assert!(!kept.contains("notes"), "{kept}");
    m.task(1, 1, "ann", "");
    let before = m.turn(1, "ann", "doing", "person", "done", Some(1.0));
    m.ts += 60;
    let learned = "- [one] Look twice.";
    let second = m.agent("ann", |a| a.learned = learned.into(), false);
    m.task(2, 1, "ann", "");
    let after = m.turn(2, "ann", "doing", "person", "done", Some(1.0));
    assert_eq!((m.whose(before).2, m.whose(after).2), (first, second));
    let ch = changes(&m.c, &load(&m.c, 0).unwrap(), "default", "ann", 1).unwrap();
    assert_eq!(ch["dates"][0]["what"], json!([{"what": "notes"}]));
    assert_eq!(
        (
            &ch["latest"]["before"]["tasks"],
            &ch["latest"]["after"]["tasks"]
        ),
        (&json!(1), &json!(1))
    );
    // A task that was told other notes than the version says did not run with it.
    m.files.borrow_mut().get_mut("ann").unwrap().learned = "- [one] Look once.".into();
    m.task(3, 1, "ann", "");
    let other = m.turn(3, "ann", "doing", "person", "done", Some(1.0));
    assert_eq!(m.whose(other).2, 0);
}

#[test]
fn an_agent_whose_file_comes_back_is_the_same_one_whatever_its_notes_say_by_then() {
    let m = Made::new();
    m.agent("ann", |_| (), true);
    note_folder(&m.c, "default", &[], m.ts).unwrap();
    m.agent("ann", |a| a.learned = "- [one] Look twice.".into(), false);
    let lives = |m: &Made| life_now(&versions(&m.c, "default", "ann").unwrap(), false);
    assert_eq!(lives(&m), Some(1));
    note_folder(&m.c, "default", &[], m.ts).unwrap();
    m.agent("ann", |a| a.instructions = "Other words.".into(), false);
    assert_eq!(lives(&m), Some(2));
}

#[test]
fn an_agent_whose_file_could_never_be_read_is_one_with_nothing_done_yet() {
    let m = Made::new();
    let all = |id: &str| versions(&m.c, "default", id).unwrap();
    assert_eq!(life_now(&all("ann"), false), None);
    assert_eq!(life_now(&all("ann"), true), Some(1));
    m.agent("ann", |_| (), true);
    // Spoilt later, it is the same one still; written anew after a Remove, another.
    assert_eq!(life_now(&all("ann"), true), Some(1));
    note_removed(&m.c, "default", "ann", m.ts).unwrap();
    assert_eq!(life_now(&all("ann"), false), Some(1));
    assert_eq!(life_now(&all("ann"), true), Some(2));
}

#[test]
fn reading_the_events_twice_or_in_parts_gives_the_same_marks() {
    let mut m = Made::new();
    m.task(1, 1, "ann", "");
    m.turn(1, "ann", "doing", "person", "done", None);
    m.event(1, "check", json!({"state": "failed", "head": "h1"}));
    let (one, two) = (marks::next(&m.c).unwrap(), marks::next(&m.c).unwrap());
    marks::keep(&m.c, &one, 1).unwrap();
    m.turn(1, "ann", "doing", "person", "done", None);
    marks::keep(&m.c, &two, 1).unwrap();
    let ann = m.agents("ann");
    assert_eq!(
        (&ann["sent_back"]["check"], &ann["follow_ups"]),
        (&json!(1), &json!(1))
    );
}

/// A large installation, 40,000 tasks with 120,000 turns and 600,000 events: how long an answer takes. Run it with
/// `cargo test -p workroom how_long_a_large -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn how_long_a_large_database_takes() {
    let m = Made::new();
    m.c.execute_batch(
        "BEGIN;
         CREATE TEMP TABLE n AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 120000) SELECT i FROM n;
         INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, workflow, workflow_sha, step)
           SELECT i, 1, 'Task ' || i, 'p', 'merged', i, 'ship', 'w1', 'build' FROM n WHERE i <= 40000;
         INSERT INTO sessions (id, task_id, role, agent, state, created_ts) SELECT id, id, 'author', 'claude', 'idle', 1 FROM tasks;
         INSERT INTO turns (id, session_id, prompt, state, started_ts) SELECT i, (i + 2) / 3, 'p', 'done', i FROM n;
         INSERT INTO meter (turn_id, task_id, started_ts, state, account, kind, model, step, workflow, cost_usd, agent, whole)
           SELECT i, (i + 2) / 3, i, 'done', 'claude', 'claude', 'one', 'build', 'ship', 1.0,
             CASE (i + 2) / 3 % 3 WHEN 0 THEN '' WHEN 1 THEN 'ann' ELSE 'bo' END, 1 FROM n;
         INSERT INTO events (ts, task_id, session_id, kind, data)
           SELECT n.i, (n.i + 2) / 3, 0, CASE k.i WHEN 1 THEN 'prompt' ELSE 'text' END,
             json_object('text', hex(zeroblob(150)), 'by', 'person', 'turn', n.i)
           FROM n, (SELECT i FROM n WHERE i <= 5) k ORDER BY n.i, k.i;
         COMMIT;",
    )
    .unwrap();
    let timed = |what: &str, f: &dyn Fn()| {
        let clock = std::time::Instant::now();
        f();
        println!("{what}: {:?}", clock.elapsed());
    };
    timed("all events read once", &|| m.read());
    timed("nothing new", &|| m.read());
    timed("everyone's short numbers", &|| {
        let work = load(&m.c, 0).unwrap();
        assert_eq!(all(&work, "default", By::Agent, 0).len(), 3);
    });
    timed("the last hundredth alone", &|| {
        load(&m.c, 118_800).unwrap();
    });
    timed("one record", &|| {
        let r = m.of(&agent("ann", 0), By::Agent, 0);
        assert!(r["numbers"]["tasks"].as_i64() > Some(13_000));
    });
}
