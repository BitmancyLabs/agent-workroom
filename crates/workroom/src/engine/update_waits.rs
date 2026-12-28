//! Update from the base while a turn runs. The person need not wait for the agent, stop it, or start a new task to
//! bring a task up to date: asked for while its turn runs, the update waits for that turn to end and happens then,
//! before a message the person wrote meanwhile goes, so the next turn starts from the updated files.
//!
//! - What waits is kept on the task (`tasks.update_after`, the actor who asked, and which person), so it survives a restart of
//!   Workroom: its first look after starting (`actions::status`) makes it.
//! - It is made where a waiting message would go (`send_queued`): when the task is at rest and no workflow acts on it,
//!   however the turn ended (done, failed, stopped). A task that ends (finished or discarded) meanwhile drops it.
//! - Asked for again, it is not asked twice; Update from the base asked for at rest makes it at once.
//! - The task's agent may ask for it too (`bring_in_newest`), when the person asks it to finish and the base has moved
//!   on: the person is then not sent to press a button first. It only ever brings the project's own base into the
//!   task's own branch; what goes into the project stays the person's Finish. In a workflow's step, what follows the
//!   turn then waits for the update (`actions/after_update.rs`); a person's Update waits for the workflow instead.

use super::*;

/// The key of the item's `flow` that says that its agent asked for the newest version in the turn that runs.
pub(super) const ASKED: &str = "newest_asked";
/// The key that holds what is to follow that turn once the update is made.
pub(super) const OUTCOME: &str = "after_update";
/// The key of the item's kept facts that says why the update that this waits for was not made.
pub(super) const NOT_MADE: &str = "update_not_made";

/// Does what follows a turn of the item wait for an update?
pub(super) fn holds_an_outcome(task: &Value) -> bool {
    task["flow"]
        .as_str()
        .and_then(|f| serde_json::from_str::<Value>(f).ok())
        .is_some_and(|f| f[OUTCOME].is_object())
}

/// A thread makes the update of this task that waited, until this is dropped.
struct Updating<'a>(&'a Engine, i64);

impl Drop for Updating<'_> {
    fn drop(&mut self) {
        lock(&self.0.updating).remove(&self.1);
    }
}

/// The tool, as `tools/list` gives it. `kept`: a plain folder, whose person is not told of git.
pub(super) fn newest_tool(base: &str, kept: bool) -> Value {
    let (what, clash) = if kept {
        (
            "the person's folder as it is now",
            "their folder and your work both changed the same part of a file",
        )
    } else {
        (base, "both sides changed the same lines")
    };
    json!({
        "name": "bring_in_newest",
        "description": format!("Bring the newest version of the project ({what}) into your work copy, once this turn ends. Use it when the person wants the task finished, or you need newer work, and the project has moved on since the task started: do not ask the person to press Update. End your turn after it. Where {clash}, Workroom starts a turn of yours that says which files and where both versions of each are, and you combine the two; otherwise nothing more is asked of you. Workroom then runs the project's check on the result, if it has one. It puts nothing into the project: that stays the person's step."),
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
    })
}

impl Engine {
    /// Keep an update from the base for when the running turn ends. Gives whether it was not kept already.
    pub(super) fn update_after_turn(&self, task_id: i64, by: &str) -> R<bool> {
        let person = self.person_for(by, "", task_id);
        let kept = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET update_after = ?1, update_person_id = ?3 WHERE id = ?2 AND update_after = ''",
                params![by, task_id, person],
            )
        })?;
        if kept > 0 {
            self.happened(by, "task.update_waits", &subject(task_id), json!({}));
        }
        Ok(kept > 0)
    }

    /// Update from the base, asked for while a turn runs: kept for its end, and the conversation says so.
    pub(super) fn update_when_turn_ends(&self, task_id: i64, task: &Value, by: &str) -> R<Value> {
        if task["worktree"].as_str().unwrap_or("").is_empty() {
            return Err(no(409, "this task has no work copy yet to update"));
        }
        let project = self.project(task["project_id"].as_i64().unwrap_or(0))?;
        let base = project.base_branch();
        if self.update_after_turn(task_id, by)? {
            self.emit(task_id, 0, "note", json!({
                "text": format!("Update from {base} waits for this turn to end: the agent finishes on the files it has, then {base} is merged in before anything else goes to it."),
                "update_waits": true,
            }));
        }
        self.task_view(task_id)
    }

    /// Is `bring_in_newest` offered to the agent of this task: one of a project, with a work copy to bring it into? What
    /// the tool is told by: the project's base, and whether it is a plain folder. Not in a turn of which nothing is kept
    /// (its step only reads, or tries things): the merge would change the item's branch.
    pub(super) fn newest_for(&self, task_id: i64) -> Option<(String, bool)> {
        let task = self.task(task_id).ok()?;
        if self.is_chat(task_id)
            || task.worktree.is_empty()
            || self.is_unkept_attempt(task_id)
            || self.access_now(task_id).keeps_nothing()
        {
            return None;
        }
        let project = self.project(task.project_id).ok()?;
        Some((project.base_branch().to_string(), project.is_kept()))
    }

    /// `bring_in_newest`, called by the task's agent: kept for the end of its turn, as the person's own Update is.
    pub(super) fn bring_in_newest(&self, task_id: i64) -> R<String> {
        let why = match self.access_now(task_id) {
            Access::Writes => "",
            Access::Reads => "this step only reads the work",
            Access::Tries => "this step tries things in a copy, and nothing of it is kept",
        };
        if !why.is_empty() {
            return Err(no(
                409,
                format!(
                    "{why}, so the newest version is not brought into the item from here. Say in your last message that \
                     the item needs it: a step that changes the work, or the person, brings it in"
                ),
            ));
        }
        if self.newest_for(task_id).is_none() {
            return Err(no(404, "there is no tool \"bring_in_newest\" here"));
        }
        let task = self.row("tasks", task_id)?;
        self.update_when_turn_ends(task_id, &task, &self.agent_actor(task_id))?;
        // Also where the person's Update waited already: what follows this turn waits for it now.
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET flow = json_set(CASE flow WHEN '' THEN '{}' ELSE flow END, '$.' || ?1, json('true')) WHERE id = ?2",
                params![ASKED, task_id],
            )
        })?;
        Ok("The newest version comes into your work copy when this turn ends. End your turn now: if anything has to be \
            combined, Workroom starts your next turn and names the files."
            .to_string())
    }

    /// Is an update from the base made as soon as the turn that just ended is through?
    pub(super) fn update_comes(&self, task_id: i64) -> bool {
        self.row("tasks", task_id).is_ok_and(|t| {
            !t["update_after"].as_str().unwrap_or("").is_empty()
                && t["state"].as_str() == Some(TaskState::Idle.as_str())
        })
    }

    /// Update from the base was made, or is no longer to be made.
    pub(super) fn update_waits_no_more(&self, task_id: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET update_after = '', update_person_id = '' WHERE id = ?1",
                params![task_id],
            )
        });
    }

    /// The update is made now, and no longer waits. Where an outcome waits for it, it is owed until what came of it is
    /// known ([`Engine::update_settled`]): a stop in the middle, or another thread, would else take it for made.
    pub(super) fn update_is_asked_now(&self, task_id: i64) {
        if !self
            .row("tasks", task_id)
            .is_ok_and(|t| holds_an_outcome(&t))
        {
            self.update_waits_no_more(task_id);
        }
    }

    /// Make the update from the base that waited for a turn's end, when the task is at rest now. Called where a
    /// waiting message would go, before it goes.
    pub(super) fn update_waiting(self: &Arc<Self>, task_id: i64) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if task["update_after"].as_str().unwrap_or("").is_empty() {
            return;
        }
        let state = task["state"].as_str().unwrap_or("");
        if TaskState::parse(state).is_some_and(TaskState::closed) {
            self.update_waits_no_more(task_id);
            return;
        }
        if state != TaskState::Idle || !matches!(self.running_session(task_id), Ok(None)) {
            return;
        }
        // It is being made now, and kept only for a restart in the middle (`made.rs`).
        if self.is_making(task_id) {
            return;
        }
        // The turn's own thread comes here once what follows the turn is done.
        if self.turn_to_follow(task_id) {
            return;
        }
        if self.row_at_rest(task_id).is_err() {
            // Its workflow acts first, and may take long over it: the turn's work is checked meanwhile. Not where the
            // turn's agent asked for the update: the workflow has let the item go then (`actions/after_update.rs`).
            self.check_after_turn(task_id);
            return;
        }
        // One thread makes it. Another that comes meanwhile leaves it to that one.
        if !lock(&self.updating).insert(task_id) {
            return;
        }
        let _done = Updating(self, task_id);
        // Read again: since the look above that one may have been through, or the turn's end may have put away the outcome
        // that waits for this.
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        if !self.update_comes(task_id) {
            return;
        }
        let by = task["update_after"]
            .as_str()
            .unwrap_or("person")
            .to_string();
        let owed = holds_an_outcome(&task);
        self.update_is_asked_now(task_id);
        let person = task["update_person_id"].as_str().unwrap_or("");
        let made = people::by(person, || self.update_by(task_id, &by));
        if owed {
            self.update_settled(task_id, &made);
        }
        // The turn's own work, where the update changed nothing or was not made: left to this at the turn's end. A
        // turn that combines the two is running otherwise, and its end has a check of its own.
        if matches!(self.running_session(task_id), Ok(None)) {
            self.check_after_turn(task_id);
        }
        if let Err(e) = made {
            self.emit(task_id, 0, "note", json!({
                "text": format!("The update that waited for the turn to end was not made: {}. Use Update again when the task is ready.", e.text),
                "warn": true,
            }));
        }
    }
}
