//! What a task is and where it stands, for whoever has to know: read from its rows, and nothing else.
//!
//! Every part of the engine asks these, so they are at its bottom: nothing here starts, changes or tells anything, and
//! nothing here uses another part of the engine. What takes more than the rows to answer (what a sandbox holds, what
//! runs at this moment) is asked of the part that knows it.

use super::*;
use crate::workflows::{BUILTIN, CHECK_ACTIONS, RUN_QUICK_CHECK};

/// Kept with a task whose person pressed Stop (`workflow_kept`): `turn`, the last turn it had by then. It holds until
/// another turn has begun.
pub(super) const STOPPED: &str = "stopped_by_person";

/// The step of a stored workflow version by its id.
pub(super) fn step_of<'a>(parsed: &'a Value, id: &str) -> Option<&'a Value> {
    parsed["steps"].as_array()?.iter().find(|s| s["id"] == id)
}

/// A task's count of visits to each step, from its row.
pub(super) fn visits_of(task: &Value) -> Value {
    task["visits"]
        .as_str()
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// Whether an item that comes into the step starts the step's agent: its `on: enter` list has `start_agent`.
pub(super) fn starts_on_enter(step: &Value) -> bool {
    step["on"]["enter"]
        .as_array()
        .is_some_and(|a| a.iter().any(|x| x == "start_agent"))
}

/// Is this action of an item's workflow, as its row keeps it, a wait for one of the project's two checks?
pub(super) fn is_check(action: &Value) -> bool {
    action.as_str().is_some_and(|a| CHECK_ACTIONS.contains(&a))
}

/// Is what an item's row keeps of such a wait one for the quick check? The wait of a step says so by its action, that
/// beside an agent (`actions/beside.rs`) by its `check`; one that says nothing is of an older Workroom, and for the check.
pub(super) fn is_quick(waits: &Value) -> bool {
    waits["action"] == RUN_QUICK_CHECK || waits["check"] == RUN_QUICK_CHECK
}

/// "2 ahead of it", as every line says it, and the page too.
pub(super) fn place_words(ahead: usize) -> String {
    match ahead {
        0 => "it is next".to_string(),
        n => format!("{n} ahead of it"),
    }
}

/// What a task's row keeps of its wait for room in its workflow (`actions/room.rs`), or null when it has none. One that
/// was to begin its workflow waits no more once a turn of it has begun.
pub(super) fn room_wait(task: &Value) -> Value {
    let wait = task["flow"]
        .as_str()
        .filter(|f| f.contains("\"room\""))
        .and_then(|f| serde_json::from_str::<Value>(f).ok())
        .map_or(Value::Null, |mut f| f["room"].take());
    let waits = wait.is_object()
        && Engine::on_own_workflow(task)
        && !TaskState::is_closed(task)
        && (wait["begins"] != json!(true) || task["state"] == TaskState::New);
    if waits {
        wait
    } else {
        Value::Null
    }
}

/// Does the task's workflow wait for room, in a step or to begin? It goes on by itself, and not before.
pub(super) fn waits_for_room(task: &Value) -> bool {
    room_wait(task).is_object()
}

impl Engine {
    /// Does a turn of the task run, or has one ended that its workflow has not taken up yet? Between the two the task
    /// reads as at rest, and nothing may start on it by itself then: what follows the turn comes first. Asked BEFORE the
    /// task's row is read, so that what ends meanwhile is in the row.
    pub(super) fn turn_to_follow(&self, task_id: i64) -> bool {
        lock(&self.to_follow).values().any(|t| *t == task_id)
    }

    /// The workflow has the turn's end now, or there is nothing to follow it.
    pub(super) fn turn_is_taken_up(&self, turn_id: i64) {
        lock(&self.to_follow).remove(&turn_id);
    }

    /// Does this task's agent speak in a team chat?
    pub(super) fn in_a_team(&self, task_id: i64) -> bool {
        self.task(task_id).is_ok_and(|t| !t.room.is_empty())
    }

    /// Is this task a quick chat?
    pub(super) fn is_chat(&self, task_id: i64) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT p.kind FROM tasks t JOIN projects p ON p.id = t.project_id WHERE t.id = ?1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
        .is_some_and(|r| r["kind"] == rows::CHATS)
    }

    /// The task that this row is a side question of (`aside.rs`); 0 for a task, and for what is not there.
    pub(super) fn side_of(&self, task_id: i64) -> i64 {
        self.task(task_id).map_or(0, |t| t.side_of)
    }

    /// Is this a side question, and no task a person sees?
    pub(super) fn is_side(&self, task_id: i64) -> bool {
        self.side_of(task_id) != 0
    }

    /// A request that names a side question, or a task's part in another project, where a task belongs
    /// (`/api/tasks/N/...`, or a number in its body or query) is about nothing that is there.
    pub fn no_side_as_task(&self, id: &str) -> R<()> {
        match id.parse::<i64>() {
            Ok(id) if self.is_side(id) || self.is_part(id) => Err(not_found("task", id)),
            _ => Ok(()),
        }
    }

    /// Is this a task's part in another project (`task_parts.rs`), and no task a person sees?
    pub(super) fn is_part(&self, task_id: i64) -> bool {
        self.task(task_id).is_ok_and(|t| t.part_of != 0)
    }

    /// The row whose budgets, meter and notices a turn of `task` counts on: the task itself, and for a side question
    /// the task it is about.
    pub(super) fn counted_on(&self, task: &Value) -> Value {
        match task["side_of"].as_i64() {
            Some(of) if of != 0 => self.row("tasks", of).unwrap_or_else(|_| task.clone()),
            _ => task.clone(),
        }
    }

    /// Refuse what a quick chat has no use for: a check, an update or a finish.
    pub(super) fn not_for_a_chat(&self, task_id: i64, what: &str) -> R<()> {
        if self.is_chat(task_id) {
            return Err(no(
                409,
                format!(
                    "a quick chat has no project, so it has nothing to {what}: carry it into a task on a project first"
                ),
            ));
        }
        Ok(())
    }

    /// Whether a turn of the task waits in line (`turn_line.rs`), not only a message that is to be sent.
    pub(super) fn turn_in_line(&self, task_id: i64) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT 1 FROM turn_line WHERE task_id = ?1 AND how = 'turn'",
                params![task_id],
            )
        })
        .is_ok_and(|r| r.is_some())
    }

    /// The conversation of a task's own agent: the first one it has.
    pub(super) fn author_session(&self, task_id: i64) -> R<Value> {
        self.db(|c| {
            db::one(
                c,
                "SELECT * FROM sessions WHERE task_id = ?1 AND role = 'author' ORDER BY id LIMIT 1",
                params![task_id],
            )
        })?
        .ok_or_else(|| no(409, "this task has not been started"))
    }

    /// The last turn of the task's agent, and how it stands or ended; empty when it has had none.
    pub(super) fn last_turn(&self, task_id: i64) -> (i64, String) {
        self.db(|c| {
            db::one(
                c,
                "SELECT t.id, t.state FROM turns t JOIN sessions s ON s.id = t.session_id \
                 WHERE s.task_id = ?1 AND s.role = 'author' ORDER BY t.id DESC LIMIT 1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
        .map(|t| {
            let state = t["state"].as_str().unwrap_or("");
            (t["id"].as_i64().unwrap_or(0), state.to_string())
        })
        .unwrap_or_default()
    }

    /// The conversation that has a turn running, when one has.
    pub(super) fn running_session(&self, task_id: i64) -> R<Option<Value>> {
        self.db(|c| {
            db::one(
                c,
                "SELECT * FROM sessions WHERE task_id = ?1 AND state = 'running' ORDER BY id DESC LIMIT 1",
                params![task_id],
            )
        })
    }

    /// Does the task wait in line for room (`turn_line.rs`)?
    pub(super) fn in_line(&self, task_id: i64) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT task_id FROM turn_line WHERE task_id = ?1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
        .is_some()
    }

    /// Whether the session's last turn has ended and is kept in line, to go on once its agent is started again
    /// (`agent_stop.rs`).
    pub(super) fn turn_kept(&self, sid: i64) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT task_id FROM turn_line WHERE session_id = ?1 AND again = 'pause' \
                 AND stopped = (SELECT MAX(id) FROM turns WHERE session_id = ?1)",
                params![sid],
            )
        })
        .is_ok_and(|kept| kept.is_some())
    }

    /// What the step the task is in lets an agent do with the work (`access`). A task on the built-in workflow, and a
    /// step that does not say, lets its agent change it. When the task's own workflow cannot be read the question has
    /// no answer, and no turn starts on a guess. A side question only ever reads, whatever the step says.
    pub(super) fn step_access(&self, task: &Value) -> R<Access> {
        if task["side_of"].as_i64().unwrap_or(0) != 0 {
            return Ok(Access::Reads);
        }
        if matches!(task["workflow"].as_str(), None | Some("") | Some(BUILTIN)) {
            return Ok(Access::Writes);
        }
        let parsed = self.version(task["workflow_sha"].as_str().unwrap_or(""))?;
        Ok(step_of(&parsed, task["step"].as_str().unwrap_or(""))
            .map_or(Access::Writes, Access::of_step))
    }

    /// Whether a turn of the item is kept until Workroom has restarted.
    pub(super) fn turn_held(&self, task_id: i64) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT 1 FROM resume_after_limit WHERE task_id = ?1 AND held = 1",
                params![task_id],
            )
        })
        .is_ok_and(|r| r.is_some())
    }

    /// The task's row in the line of finished work (`finish_line.rs`).
    pub(super) fn finish_row(&self, task_id: i64) -> Option<Value> {
        self.db(|c| {
            db::one(
                c,
                "SELECT * FROM finish_line WHERE task_id = ?1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
    }

    /// Whether the task's agent combines it for the line of finished work, or did and it is not known yet how that went
    /// (`finish_combine.rs`).
    pub(super) fn finish_combining(&self, task_id: i64) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT 1 FROM finish_line WHERE task_id = ?1 AND state = 'combines'",
                params![task_id],
            )
        })
        .is_ok_and(|r| r.is_some())
    }

    /// Whether an item waits in a step of its workflow for the project's check (`run_check`, `actions/project_check.rs`)
    /// or its quick check (`run_quick_check`, `actions/quick_step.rs`).
    pub(super) fn waits_for_check(&self, task_id: i64) -> bool {
        self.row("tasks", task_id).is_ok_and(|t| {
            let flow = t["flow"].as_str().unwrap_or("");
            let flow: Value = serde_json::from_str(flow).unwrap_or_default();
            is_check(&flow["running"]["action"]) && !TaskState::is_closed(&t)
        })
    }

    /// Whether a step of an item's workflow waits for this one of the project's two checks, alone or beside its agent.
    pub(super) fn step_waits_for(&self, task_id: i64, quick: bool) -> bool {
        self.row("tasks", task_id).is_ok_and(|t| {
            let flow = t["flow"].as_str().unwrap_or("");
            let flow: Value = serde_json::from_str(flow).unwrap_or_default();
            let runs = &flow["running"];
            let waits = if runs["beside"].is_object() {
                &runs["beside"]
            } else if is_check(&runs["action"]) {
                runs
            } else {
                return false;
            };
            is_quick(waits) == quick && !TaskState::is_closed(&t)
        })
    }

    /// Whether an item's workflow has a command that waits for its place on this machine (`actions/command_wait.rs`).
    pub(super) fn waits_for_command(&self, task_id: i64) -> bool {
        self.row("tasks", task_id).is_ok_and(|t| {
            let flow = t["flow"].as_str().unwrap_or("");
            let flow: Value = serde_json::from_str(flow).unwrap_or_default();
            let runs = &flow["running"];
            runs["action"] == "run_command"
                && runs["waits"] == json!(true)
                && !TaskState::is_closed(&t)
        })
    }

    /// The items whose workflow's command runs now (`actions/command.rs`). Not one whose command waits for its place, nor
    /// the command that writes a project's made files. One that has its place and is about to begin is waited for, as it
    /// may still wait on.
    pub(super) fn commands_that_run(&self) -> Vec<i64> {
        let here: Vec<i64> = lock(&self.commands).keys().copied().collect();
        let until = std::time::Instant::now() + Duration::from_secs(1);
        let runs = |id: i64| loop {
            if !self.waits_for_command(id) {
                return self.row("tasks", id).is_ok_and(|t| {
                    let flow = t["flow"].as_str().unwrap_or("");
                    let flow: Value = serde_json::from_str(flow).unwrap_or_default();
                    let runs = &flow["running"];
                    runs["action"] == "run_command" && runs["waits"] != json!(true)
                });
            }
            if !lock(&self.commands).contains_key(&id) || std::time::Instant::now() > until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        here.into_iter().filter(|id| runs(*id)).collect()
    }

    /// Whether a turn of the step's agent is under way with the project's check beside it (`actions/beside.rs`).
    pub(super) fn check_is_beside(&self, task_id: i64) -> bool {
        self.row("tasks", task_id).is_ok_and(|t| {
            let flow = t["flow"].as_str().unwrap_or("");
            let flow: Value = serde_json::from_str(flow).unwrap_or_default();
            flow["running"]["beside"].is_object() && !TaskState::is_closed(&t)
        })
    }

    /// Whether something of the task waits for the person's answer: a permission or a question, a folder it asked for,
    /// or a step of its workflow. Also where that cannot be read.
    pub(super) fn asks_the_person(&self, task_id: i64) -> bool {
        let asked = self.db(|c| {
            db::one(
                c,
                "SELECT t.state, t.flow, \
                   EXISTS (SELECT 1 FROM permissions WHERE task_id = t.id AND state = 'pending') \
                   OR EXISTS (SELECT 1 FROM shares WHERE task_id = t.id AND state = 'asked') AS asks \
                 FROM tasks t WHERE t.id = ?1",
                params![task_id],
            )
        });
        let Ok(Some(task)) = asked else {
            return true;
        };
        let flow = task["flow"].as_str().unwrap_or("");
        let flow: Value = serde_json::from_str(flow).unwrap_or_default();
        let in_flow =
            !TaskState::is_closed(&task) && !flow["waiting"].as_str().unwrap_or("").is_empty();
        task["asks"] != 0 || in_flow
    }

    /// The workflow a task was made with, as it was then, by its hash.
    pub(super) fn version(&self, sha: &str) -> R<Value> {
        let row = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT parsed FROM workflow_versions WHERE sha = ?1",
                    params![sha],
                )
            })?
            .ok_or_else(|| {
                no(
                    500,
                    format!("the workflow version {sha} is not in the database"),
                )
            })?;
        serde_json::from_str(row["parsed"].as_str().unwrap_or("")).map_err(|e| {
            no(
                500,
                format!("the workflow version {sha} cannot be read: {e}"),
            )
        })
    }

    /// Is the task on a workflow of the person's own?
    pub(super) fn on_own_workflow(task: &Value) -> bool {
        !matches!(task["workflow"].as_str(), None | Some("") | Some(BUILTIN))
    }

    /// Whether a task (a row with its `state`, `step` and `workflow_sha`) has ended: it is in a final step of its
    /// workflow, or was merged or discarded.
    pub(super) fn has_ended(&self, t: &Value) -> bool {
        self.has_ended_in(t, &mut HashMap::new())
    }

    /// The same, for a caller that asks about many tasks: `versions` keeps the parsed versions read.
    pub(super) fn has_ended_in(
        &self,
        t: &Value,
        versions: &mut HashMap<String, Option<Value>>,
    ) -> bool {
        if TaskState::is_closed(t) {
            return true;
        }
        let sha = t["workflow_sha"].as_str().unwrap_or("");
        versions
            .entry(sha.to_string())
            .or_insert_with(|| self.version(sha).ok())
            .as_ref()
            .and_then(|p| step_of(p, t["step"].as_str().unwrap_or("")))
            .is_some_and(|s| s["final"] == json!(true))
    }

    /// The final step a task on a workflow of the person's own has come to while its work is neither merged nor
    /// discarded: `{"step", "name", "category", "changed"}` (`done` or `stopped`; whether its branch holds work since
    /// it left the base), else null. Its workflow has ended with it; its branch has not, for merging is the person's
    /// Finish and no step does it (docs/workflows.md). `versions` keeps the parsed versions read, for a caller that
    /// asks about many tasks.
    pub(super) fn ended_in_flow(
        &self,
        task: &Value,
        versions: &mut HashMap<String, Option<Value>>,
    ) -> Value {
        if TaskState::is_closed(task) || !Self::on_own_workflow(task) {
            return Value::Null;
        }
        let sha = task["workflow_sha"].as_str().unwrap_or("").to_string();
        let parsed = versions
            .entry(sha.clone())
            .or_insert_with(|| self.version(&sha).ok());
        match parsed
            .as_ref()
            .and_then(|p| step_of(p, task["step"].as_str().unwrap_or("")))
        {
            Some(s) if s["final"] == json!(true) => {
                // Whether its branch holds work since it left the base: else there is nothing to merge.
                let head = task["head_sha"].as_str().unwrap_or("");
                let changed = !head.is_empty() && task["base_sha"].as_str() != Some(head);
                json!({"step": s["id"], "name": s["name"], "category": s["category"], "changed": changed})
            }
            _ => Value::Null,
        }
    }
}
