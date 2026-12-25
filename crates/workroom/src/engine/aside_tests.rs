//! Area: Turns.
//!
//! A side question is no task a person sees (`aside.rs`): not in any list, search or count, while what it costs is
//! counted, once. And what is copied of a task's conversation.

use super::aside::{copy_conversation, last_read, LastRead};
use super::finish_line::tests::{place, Place};
use super::*;
use crate::test_script::{name_in_source, sources};

/// A word that stands in the side question alone.
const WORD: &str = "zebrafish";

/// The reads of the table `tasks` that need the rows of side questions too, by file, and why. Everything else reads
/// `seen_tasks`, one row by its id, or the row another table names.
const READS_ALL: [(&str, usize, &str); 15] = [
    ("db.rs", 1, "the view itself"),
    (
        "db/together.rs",
        2,
        "a part goes with its task, and neither is finished alone",
    ),
    (
        "engine/aside_gone.rs",
        1,
        "the side questions of one task, for its own list",
    ),
    (
        "engine/placing.rs",
        2,
        "which organization a row is in, and the rules that go with a project",
    ),
    (
        "engine/parts_worktrees.rs",
        1,
        "the parts of one task that was discarded with them",
    ),
    (
        "engine/project_controls.rs",
        2,
        "a pause stops what runs of a side question too, and tasks with a part in the project",
    ),
    (
        "engine/recover.rs",
        1,
        "a side question whose answer ended just before Workroom did comes to rest too",
    ),
    (
        "engine/task_agent.rs",
        2,
        "what was allowed for a tool is taken back everywhere",
    ),
    (
        "engine/who_runs.rs",
        1,
        "the program of a row is settled before its next turn",
    ),
    (
        "engine/task_facts.rs",
        1,
        "the project of one row named by its id",
    ),
    (
        "engine/task_parts.rs",
        1,
        "the tasks that have parts, by the parts' own rows",
    ),
    (
        "engine/together.rs",
        1,
        "the parts of one task in other projects",
    ),
    (
        "engine/trials.rs",
        1,
        "whether a task changed other projects too, by its parts' own rows",
    ),
    (
        "engine/versions.rs",
        1,
        "the task whose part in a project a commit there is",
    ),
    (
        "track/marks.rs",
        1,
        "the workflow of one row named by its id",
    ),
];

/// The reads of `tasks` in a source that go over more than one row named by its id.
fn wide_reads(source: &str) -> usize {
    let words: Vec<&str> = source.split_whitespace().collect();
    (1..words.len())
        .filter(|i| {
            let bare = words[*i].trim_end_matches(['"', ')', ',', ';', '\\']);
            matches!(words[i - 1].trim_start_matches('('), "FROM" | "JOIN") && bare == "tasks"
        })
        .filter(|i| {
            // An alias, then `ON` or `WHERE`, then its id.
            let rest: Vec<&str> = words[i + 1..]
                .iter()
                .filter(|w| **w != "\\")
                .take(4)
                .copied()
                .collect();
            let at = rest
                .iter()
                .take(2)
                .position(|w| ["ON", "WHERE"].contains(w));
            let by_id = at.is_some_and(|at| {
                let column = rest.get(at + 1).copied().unwrap_or("");
                (column == "id" || column.ends_with(".id")) && rest.get(at + 2) == Some(&"=")
            });
            !by_id
        })
        .count()
}

#[test]
fn what_lists_tasks_reads_those_a_person_sees() {
    assert_eq!(wide_reads("\"SELECT * FROM tasks WHERE id = ?1\""), 0);
    assert_eq!(wide_reads("x JOIN tasks t ON t.id = m.task_id"), 0);
    assert_eq!(wide_reads("\"SELECT * FROM tasks\", []"), 1);
    assert_eq!(wide_reads("(SELECT id FROM tasks WHERE state = 'idle')"), 1);
    assert_eq!(wide_reads("JOIN tasks t ON t.project_id = p.id"), 1);
    assert_eq!(wide_reads("SELECT * FROM seen_tasks ORDER BY id"), 0);

    let (mut folders, mut files, mut wrong) = (sources(), 0, Vec::new());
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
            files += 1;
            let source = std::fs::read_to_string(&path).unwrap();
            let source = source.split("#[cfg(test)]\nmod ").next().unwrap();
            let code: String = source
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            let may = READS_ALL
                .iter()
                .find(|(f, _, _)| *f == name)
                .map_or(0, |(_, n, _)| *n);
            let reads = wide_reads(&code);
            if reads != may {
                wrong.push(format!("{name}: {reads}, not {may}"));
            }
        }
    }
    assert!(files > 100, "{files}");
    assert!(
        wrong.is_empty(),
        "these read the table `tasks`, which holds side questions too. Read `seen_tasks` (db::SEEN_TASKS), or say here \
         why every row is needed: {wrong:#?}"
    );
}

/// A task at rest, and beside it a side question that is being answered.
fn with_side(p: &Place) -> (i64, i64) {
    let task = p.task("a.txt", "two\n");
    let other = p.task("b.txt", "two\n");
    assert_ne!(task, other);
    (task, other)
}

fn ask(p: &Place, task: i64) -> i64 {
    let row = p.e.row("tasks", task).unwrap();
    let side = p.e.new_side(&row, &format!("What is a {WORD}?")).unwrap();
    let sid = p.e.author_session(side).unwrap()["id"].as_i64().unwrap();
    p.e.db(|c| {
        db::exec(
            c,
            "INSERT INTO turns (session_id, prompt, state, started_ts) VALUES (?1, ?2, 'running', 1)",
            params![sid, WORD],
        )?;
        db::exec(c, "UPDATE sessions SET state = 'running' WHERE id = ?1", params![sid])?;
        db::exec(c, "UPDATE tasks SET state = 'working' WHERE id = ?1", params![side])
    })
    .unwrap();
    p.e.emit(side, sid, "prompt", json!({"text": WORD, "by": "person"}));
    p.e.emit(
        side,
        sid,
        "say",
        json!({"text": format!("A {WORD} is a fish.")}),
    );
    side
}

/// Every list, search and count of tasks, by name: the page's, the terminal's and the agents'.
fn lists(p: &Place, other: i64) -> Vec<(&'static str, Value)> {
    let e = &p.e;
    let org = crate::orgs::DEFAULT;
    let flow = crate::workflows::BUILTIN;
    let mut state = e.state().unwrap();
    // The number of the newest event of all, which every event moves.
    state["last_event"] = Value::Null;
    let mut items = e.workflow_items(org, flow).unwrap();
    items["last"] = Value::Null;
    let row = e.row("tasks", other).unwrap();
    let agents = |name: &str, args: Value| {
        json!(e
            .reading_call(other, 0, name, &args)
            .unwrap_or_else(|e| e.text)
            .lines()
            // The mark around what is quoted is new each time.
            .filter(|l| !l.contains("mark"))
            .collect::<Vec<_>>())
    };
    vec![
        ("the page's state", state),
        ("workroom task list", e.tasks_standing(None, false).unwrap()),
        (
            "workroom task list --all",
            e.tasks_standing(Some(p.project), true).unwrap(),
        ),
        ("the board", e.board(p.project, None).unwrap()),
        ("a workflow's items", items),
        ("the workflows", e.workflows_view(org).unwrap()),
        ("the goals", e.goals_view(org).unwrap()),
        ("the bell", e.notices_view(None).unwrap()),
        ("Ctrl K", e.find(None, WORD, "", 1).unwrap()),
        ("what a restart would cut", json!(e.still_at_work())),
        ("the peers", json!(e.peers(other).unwrap())),
        (
            "an agent's reach",
            json!(e
                .within_reach(&row, "sessions.reach", "project", true)
                .unwrap()
                .iter()
                .map(|(t, _)| t["id"].clone())
                .collect::<Vec<_>>()),
        ),
        ("list_sessions", agents("list_sessions", json!({}))),
        (
            "search_sessions",
            agents("search_sessions", json!({"query": WORD})),
        ),
    ]
}

#[test]
fn no_list_search_or_count_has_a_side_question() {
    let p = place("side-lists", false);
    let (task, other) = with_side(&p);
    let before = lists(&p, other);
    let side = ask(&p, task);
    for ((what, before), (_, after)) in before.iter().zip(lists(&p, other)) {
        assert_eq!(before, &after, "{what} has the side question {side}");
    }
    let read =
        p.e.reading_call(other, 0, "read_session", &json!({"item": side}));
    assert_eq!(read.unwrap_err().status, 404);
    // Nor does a coordinator find it by its number.
    assert_eq!(p.e.lead_reads(p.project, side).unwrap_err().status, 404);
    assert!(p.e.lead_reads(p.project, task).is_ok());
    // Nor does the person link it, or attach its summary, by typing its number.
    let linked = |n: i64| {
        let link = json!({"task": n, "as": "relates"});
        p.e.add_link(other, &link, "person")
    };
    let attached = |n: i64| {
        p.e.with_referred(other, &json!({"attachments": [{ "task": n }]}))
    };
    assert_eq!(linked(side).unwrap_err().status, 404);
    assert_eq!(attached(side).unwrap_err().status, 404);
    assert!(linked(task).is_ok() && attached(task).is_ok());
    // Nor brings the project up to date with it, shares a folder with it, or asks for its record.
    let updated = |body: Value| p.e.update_base(p.project, &body).unwrap_err().status;
    assert_eq!(updated(json!({ "task": side })), 404);
    assert_eq!(updated(json!({ "combine": side })), 404);
    assert_eq!(updated(json!({"task": task, "combine": task})), 409);
    let share = |n: i64| p.e.add_share(&json!({ "task_id": n })).unwrap_err().status;
    assert_eq!((share(side), share(task)), (404, 400));
    let record = |n: i64| p.e.record_entries(Some(n), None, 9);
    assert_eq!(record(side).unwrap_err().status, 404);
    assert!(record(task).is_ok());
    // It has a list of its own, and its task is no other for it.
    let own = p.e.sides_view(task).unwrap();
    assert_eq!(own["sides"][0]["id"], side);
    assert_eq!(own["sides"][0]["running"], true);
    assert_eq!(p.e.side_view(other, side).unwrap_err().status, 404);
    assert_eq!(p.e.sides_view(side).unwrap_err().status, 404);
    assert_eq!(
        p.e.no_side_as_task(&side.to_string()).unwrap_err().status,
        404
    );
    assert!(p.e.no_side_as_task(&task.to_string()).is_ok());
}

#[test]
fn it_only_reads_has_no_tools_and_counts_on_its_task() {
    let p = place("side-facts", false);
    let (task, _) = with_side(&p);
    let side = ask(&p, task);
    let row = p.e.row("tasks", side).unwrap();
    assert_eq!(p.e.step_access(&row).unwrap(), Access::Reads);
    // Also where the step lets the task's agent try things in a copy.
    let parsed = r#"{"steps": [{"id": "try", "access": "read", "tries": true}]}"#;
    p.e.db(|c| {
        let sql = "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'mine', '', ?1, 1)";
        db::exec(c, sql, params![parsed])
    })
    .unwrap();
    let mut tries = json!({"workflow": "mine", "workflow_sha": "w1", "step": "try"});
    assert_eq!(p.e.step_access(&tries).unwrap(), Access::Tries);
    tries["side_of"] = json!(task);
    assert_eq!(p.e.step_access(&tries).unwrap(), Access::Reads);
    assert!(p.e.workroom_server_for(task) && !p.e.workroom_server_for(side));
    assert!(p.e.messaging_for(task) && !p.e.messaging_for(side));
    // Its agent suggests no notes, should it find the tool all the same.
    let note = p.e.suggestions_call(side, 0, "suggest_note", &json!({}));
    assert_eq!(note.unwrap_err().text, "a side question suggests nothing");
    assert!(p.e.checked_project(side).is_none());
    let agent = p.e.agent_of_task(side).unwrap();
    let turn =
        p.e.db(|c| db::one(c, "SELECT MAX(id) AS id FROM turns", []))
            .unwrap()
            .unwrap()["id"]
            .as_i64()
            .unwrap();
    p.e.meter_begin(turn, &row, &agent, "person");
    let metered =
        p.e.db(|c| {
            db::rows(
                c,
                "SELECT task_id FROM meter WHERE turn_id = ?1",
                params![turn],
            )
        })
        .unwrap();
    assert_eq!(metered.len(), 1);
    assert_eq!(metered[0]["task_id"], task);
}

#[test]
fn a_budget_of_the_task_refuses_its_side_question() {
    let p = place("side-budget", false);
    let file = p.dir.join("settings.toml");
    std::fs::write(
        &file,
        "[agent]\nprogram = \"/bin/true\"\n[budgets.each]\nscope = \"item\"\nmeasure = \"turns\"\nlimit = 1\nperiod = \"total\"\n",
    )
    .unwrap();
    let e = open_again(&p, &file);
    let task = p.task("a.txt", "two\n");
    let row = e.row("tasks", task).unwrap();
    let side = e.new_side(&row, "why?").unwrap();
    let side_row = e.row("tasks", side).unwrap();
    let agent = e.agent_of_task(side).unwrap();
    assert!(e.budget_gate(&side_row, &agent, "person").is_ok());
    e.meter_begin(1, &side_row, &agent, "person");
    // The one turn is used, for the task as for what is asked beside it.
    for row in [&row, &side_row] {
        assert_eq!(
            e.budget_gate(row, &agent, "person").unwrap_err().status,
            409
        );
    }
    // More is allowed for the task, not by the number of the side question.
    let allow = |n: i64| e.allow_budget("each", &json!({"turns": 1, "item": n}));
    assert_eq!(allow(side).unwrap_err().status, 404);
    // Said in the conversation of the one that was refused, and not in the other's.
    let said = |id: i64| {
        e.db(|c| {
            db::rows(
                c,
                "SELECT id FROM events WHERE task_id = ?1 AND data LIKE '%Budget%'",
                params![id],
            )
        })
        .unwrap()
        .len()
    };
    assert_eq!((said(task), said(side)), (1, 1));
}

fn open_again(p: &Place, file: &Path) -> Arc<Engine> {
    let settings = crate::settings::Settings::load_from(Some(file.to_path_buf())).unwrap();
    crate::engine::tests::engine_with(&p.dir, &settings, None)
}

#[test]
fn discarding_it_leaves_its_tasks_worktree() {
    let p = place("side-discard", false);
    let (task, _) = with_side(&p);
    let row = p.e.row("tasks", task).unwrap();
    let side = p.e.new_side(&row, WORD).unwrap();
    let sid = p.e.author_session(side).unwrap()["id"].as_i64().unwrap();
    let worktree = PathBuf::from(row["worktree"].as_str().unwrap());
    let login = p.e.home.join(format!("login/s{sid}/projects"));
    std::fs::create_dir_all(&login).unwrap();
    // The way a task is discarded takes its worktree: a side question does not go that way.
    assert_eq!(p.e.discard(side).unwrap_err().status, 404);
    assert!(worktree.exists());
    p.e.emit(side, sid, "say", json!({"text": WORD}));
    p.e.discard_aside(task, side).unwrap();
    assert!(worktree.exists() && !login.exists());
    assert_eq!(p.e.sides_view(task).unwrap()["sides"], json!([]));
    let left =
        p.e.db(|c| db::rows(c, "SELECT id FROM events WHERE data LIKE '%zebrafish%'", []))
            .unwrap();
    assert_eq!(left.len(), 0);
    // And with its task.
    let side = p.e.new_side(&row, WORD).unwrap();
    p.e.discard(task).unwrap();
    assert!(!worktree.exists());
    assert_eq!(p.state(side), "discarded");
}

#[test]
fn a_conversation_is_copied_up_to_its_last_whole_line_and_no_link_is_followed() {
    let dir = testdir::TestDir::new("wr", "side-copy");
    let (from, to) = (dir.join("from"), dir.join("to"));
    let projects = from.join("projects/-work");
    std::fs::create_dir_all(&projects).unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let copied = to.join("projects/-work/a-1.jsonl");
    assert!(!copy_conversation(&from, &to, "a-1").unwrap());
    std::fs::write(projects.join("a-1.jsonl"), "{\"n\":1}\n{\"n\":2}\n{\"n\":").unwrap();
    assert!(copy_conversation(&from, &to, "a-1").unwrap());
    assert_eq!(
        std::fs::read_to_string(&copied).unwrap(),
        "{\"n\":1}\n{\"n\":2}\n"
    );
    // Copied anew, over what a first try left.
    std::fs::write(projects.join("a-1.jsonl"), "{\"n\":3}\n").unwrap();
    assert!(copy_conversation(&from, &to, "a-1").unwrap());
    assert_eq!(std::fs::read_to_string(&copied).unwrap(), "{\"n\":3}\n");
    // Whether what was read is kept for an hour, by the last answer that says so.
    let kept = |hour: u64, minutes: u64| {
        let line = json!({"message": {"usage": {"cache_creation":
            {"ephemeral_1h_input_tokens": hour, "ephemeral_5m_input_tokens": minutes}}}});
        format!("{line}\n")
    };
    for (lines, hour) in [
        (String::new(), false),
        (kept(9, 0), true),
        (kept(0, 9) + &kept(9, 0) + &kept(0, 0) + "{\"n\":", true),
        (kept(9, 0) + &kept(0, 9), false),
        ("x".repeat(3 << 20) + "\n" + &kept(9, 0), true),
    ] {
        std::fs::write(projects.join("a-1.jsonl"), lines).unwrap();
        assert_eq!(last_read(&from, "a-1").unwrap().hour, hour);
    }
    // How much there is to read, by the last answer of the task's own agent.
    let read = |new: u64, again: u64, kept: u64, beside: bool| {
        let line = json!({"isSidechain": beside, "message": {"usage": {"input_tokens": new,
            "cache_read_input_tokens": again, "cache_creation_input_tokens": kept}}});
        format!("{line}\n")
    };
    let lines = read(9, 9, 9, false) + &read(2, 300, 40, false) + &read(1, 1, 1, true);
    std::fs::write(projects.join("a-1.jsonl"), lines + "{\"n\":1}\n").unwrap();
    let last = LastRead {
        hour: false,
        tokens: Some(342),
    };
    assert_eq!(last_read(&from, "a-1").unwrap(), last);
    assert_eq!(last_read(&from, "c-1").unwrap(), LastRead::default());
    // A name that is no name of a conversation, and links the agent put there: to a file, and to a folder.
    let secret = dir.join("secret");
    std::fs::create_dir(&secret).unwrap();
    std::fs::write(secret.join("b-1.jsonl"), "a key\n").unwrap();
    assert!(!copy_conversation(&from, &to, "../../secret/b-1").unwrap());
    std::os::unix::fs::symlink(secret.join("b-1.jsonl"), projects.join("b-1.jsonl")).unwrap();
    std::os::unix::fs::symlink(&secret, from.join("projects/-other")).unwrap();
    assert!(!copy_conversation(&from, &to, "b-1").unwrap());
    assert!(!to.join("projects/-work/b-1.jsonl").exists());
}
