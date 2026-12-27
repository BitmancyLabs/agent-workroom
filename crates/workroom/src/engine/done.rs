//! A task ended with nothing to bring in: it changed no file, so its answer was its work, and a Finish would have
//! nothing to add to the project (`TaskState::Done`).
//!
//! Workroom sees by itself that such a task changed nothing (`maker.rs`), and offers this ending; it never takes
//! it, for it cannot know that somebody read the answer. Who drives the task ends it: the person (the page,
//! `workroom task done`, or a Finish, which comes to the same here), the project's coordinator for a task it made
//! itself (`end_task`, `leads.rs`), or the person's own workflow, when it brings the task to a final step of the `done`
//! kind (`actions/closing.rs`).
//!
//! Closing is not finishing: nothing here calls what brings work into the project, whoever asks. A Finish chooses
//! between the two in the API's route. Tests in `finish_line_tests.rs` hold both.
//!
//! It is refused as soon as anything would be lost by it: a turn, a check or the workflow at work, a message that
//! waits, a file no commit holds, a merge under way, a branch whose files differ from the base's. The conversation
//! stays readable, the record says who ended it, and a message opens the task again, from the newest base.
//!
//! Area: Finish.

use super::maker::{Driver, ANSWER};
use super::*;

/// What became of the task's folder, for whoever never used git. A Finish says the same in git's words (`tidy.rs`).
fn copy_words(tidied: &tidy::Tidied) -> String {
    if tidied.worktree_removed {
        " The task's own copy of the project's files is removed. A message to this task makes a new copy, of the project as it is then.".into()
    } else if !tidied.stays.is_empty() {
        tidied.stays.clone()
    } else if tidied.kept.is_some() {
        " The task's own copy of the project's files stays for now: there are files in it that are kept nowhere else, or it could not be removed.".into()
    } else {
        String::new()
    }
}

/// Refuse while a copy of a project's files holds a merge under way, or files that no commit holds.
fn nothing_open(wt: &Path) -> R<()> {
    if worktree::merge_head(wt).is_some() {
        return Err(no(
            409,
            "two versions are being combined in this task: let that end first, or discard it",
        ));
    }
    match worktree::uncommitted_work(wt) {
        Ok(0) => Ok(()),
        Ok(n) => Err(no(
            409,
            format!(
                "{n} file{} in the task's folder {} not committed yet: send the task a message about {}, or discard it",
                if n == 1 { "" } else { "s" },
                if n == 1 { "is" } else { "are" },
                if n == 1 { "it" } else { "them" },
            ),
        )),
        Err(e) => Err(no(409, format!("what is in the task's folder could not be read: {e}"))),
    }
}

impl Engine {
    /// `POST /api/tasks/N/done`: the person, or whoever drives the task for them, ends it.
    pub fn end_unchanged(&self, task_id: i64, by: &Driver) -> R<Value> {
        self.mark_done(task_id, "person", json!({"driver": by.kept()}))
    }

    /// Whether a Finish of the commit `seen` has nothing to bring in: the task is at rest there, and it holds the same
    /// files as its base. Such a Finish closes the task at once, whatever stands in the project's line of finished
    /// work: it takes no place there and nobody waits for it. The work copy is asked, not only the row: the person may
    /// have made commits in it. All else is [`Engine::merge`]'s to refuse.
    pub fn nothing_to_finish(&self, task_id: i64, seen: &str) -> R<bool> {
        let task = self.counted(self.row("tasks", task_id)?);
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        Ok(!self.is_chat(task_id)
            && task["state"] == TaskState::Idle
            && self.word_at_rest(&task) == ANSWER
            && worktree::merge_head(wt).is_none()
            && worktree::head(wt).is_ok_and(|tip| {
                tip == seen
                    && worktree::same_files(wt, task["base_sha"].as_str().unwrap_or(""), &tip)
            })
            && self.parts_with_work(task_id)?.is_empty())
    }

    /// End a task that changed nothing. `actor` is who did it, for the record, `more` what the entry says besides.
    pub(super) fn mark_done(&self, task_id: i64, actor: &str, more: Value) -> R<Value> {
        self.not_for_a_chat(task_id, "end")?;
        // As with a Finish: of several attempts at the same work the person chooses one first.
        self.not_an_attempt(task_id, "closed")?;
        let _one_at_a_time = self.starting.of(task_id);
        // Asked before the row is read: what follows a turn (its check, its workflow's step) and ends meanwhile leaves
        // its mark in the row.
        let follows = lock(&self.following).contains_key(&task_id);
        // With whether its workflow is acting on it, as one moment: a row of the middle of a move is not at rest.
        let (task, acted_on) = self.with_acted_on(|| self.row("tasks", task_id))?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        self.may_end(&task, follows, acted_on.has(&task), actor)?;
        self.holds_no_work(&task)?;
        self.finish_not_owed(task_id)?;
        // What is kept of its being sent back: it has nothing to go in with.
        self.finish_closed(task_id);
        // Nobody waits for what a run of its agent's says any more, and it holds a place on the machine.
        self.stop_runs(task_id);
        self.drop_task_lives(task_id);
        self.drop_task_copies(task_id);
        self.clear_versions(task_id);
        let (branch, base) = (task["branch"].as_str().unwrap_or(""), project.base_branch());
        let repo = Path::new(project.folder());
        let tidied = self.tidy_merged(&task, repo, base);
        let mut detail = json!({"branch": branch, "base": base, "head": task["head_sha"],
            "worktree_removed": tidied.worktree_removed, "branch_removed": tidied.branch_removed});
        if let (Some(detail), Value::Object(more)) = (detail.as_object_mut(), more) {
            detail.extend(more);
        }
        self.happened(actor, "task.done", &subject(task_id), detail);
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!(
                "Closed: this task changed no file, so there was nothing to bring into the project. Its answer stays here.{}",
                copy_words(&tidied)
            )}),
        );
        self.quiet_parts_end(task_id);
        self.set_task(task_id, TaskState::Done, "done");
        self.disk_room_soon(&tidied);
        Ok(json!({"ok": true}))
    }

    /// Refuse while anything of the task goes on, is about to, or waits for an answer. `follows`: whether a turn, or
    /// what follows one, held it just before `task` was read; `acting`: whether its workflow was acting on it then;
    /// `actor`: who is told so.
    fn may_end(&self, task: &Value, follows: bool, acting: bool, actor: &str) -> R<()> {
        let id = task["id"].as_i64().unwrap_or(0);
        let why = match TaskState::of(task) {
            Some(TaskState::Merged) => "this task is finished already: its work is in the project",
            Some(TaskState::Done) => "this task is closed already",
            Some(TaskState::Discarded) => "this task is discarded already",
            Some(TaskState::New) => "this task has not started: discard it when it is not wanted",
            _ => "",
        };
        if !why.is_empty() {
            return Err(no(409, why));
        }
        if task["state"] == TaskState::Working || self.running_session(id)?.is_some() {
            return Err(no(409, "a turn is running in this task; stop it first"));
        }
        if follows {
            return Err(no(
                409,
                "this task's turn has just ended, and what follows it (its check, its workflow) is not over: try again in a moment",
            ));
        }
        // A command of its workflow that waits for its place holds nothing, and would be lost with the task's end.
        if acting || self.waits_for_command(id) {
            return Err(no(
                409,
                "the task's workflow is acting on it now; wait for it, or stop it",
            ));
        }
        if lock(&self.checking).contains_key(&id) {
            return Err(no(
                409,
                "the project's check runs on this task: wait for it to end",
            ));
        }
        if self.in_finish_line(id) {
            return Err(no(
                409,
                "this task is finished and waits to go into the project: take it out of the line first",
            ));
        }
        if self.pull_row(id).is_some() {
            return Err(no(
                409,
                "this task's work is in a pull request online: take that back first, or wait until it is merged",
            ));
        }
        if self.finish_combining(id) {
            return Err(no(
                409,
                "this task's agent combines two versions for its Finish: let that end first",
            ));
        }
        if self.in_line(id) || self.turn_held(id) || self.has_row(id, "queued", "1 = 1")? {
            return Err(no(
                409,
                "the next turn of this task is about to start: there is something it has not answered yet",
            ));
        }
        if self.has_row(id, "permissions", "state = 'pending'")?
            || self.has_row(id, "shares", "state = 'asked'")?
        {
            return Err(no(409, "this task asks you something: answer that first"));
        }
        self.no_message_waits(id, actor)
    }

    /// Refuse while a message to the task was not given to its agent: a task that has ended is given none, so whoever
    /// sent it would never be answered. An agent that asks (`agent:ORG/NAME`) is told what it can do itself.
    fn no_message_waits(&self, id: i64, actor: &str) -> R<()> {
        let agent = actor.starts_with("agent:");
        let waits = self.db(|c| {
            db::one(
                c,
                "SELECT state FROM messages WHERE to_task = ?1 AND state IN ('held', 'waiting') ORDER BY state LIMIT 1",
                params![id],
            )
        })?;
        match waits.as_ref().and_then(|m| m["state"].as_str()) {
            None => Ok(()),
            Some("held") if agent => Err(no(
                409,
                "a message from another agent to this task is held until the person lets it go or drops it, and only the person can: leave the task open, and close it once that is settled",
            )),
            Some(_) if agent => Err(no(
                409,
                "a message from another agent waits for this task, and would be lost: send the task a message yourself (send_message), its agent reads both, and close it after that",
            )),
            Some("held") => Err(no(
                409,
                "a message from another agent to this task waits for you, under Needs you: let it go or drop it first",
            )),
            Some(_) => Err(no(
                409,
                "a message from another agent waits for this task, and would be lost: write to the task, and its agent reads both",
            )),
        }
    }

    /// Refuse when the task holds anything that is not in its base: files that differ, work not committed or not
    /// brought back, a merge under way.
    fn holds_no_work(&self, task: &Value) -> R<()> {
        let differs = || {
            no(
                409,
                "this task changed files: finish it to bring them in, or discard it",
            )
        };
        let task = &self.counted(task.clone());
        let id = task["id"].as_i64().unwrap_or(0);
        if self.word_at_rest(task) != ANSWER || !self.parts_with_work(id)?.is_empty() {
            return Err(differs());
        }
        for copy in self.copies_of_parts(id)? {
            nothing_open(&copy.worktree)?;
        }
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        if !wt.is_dir() || !worktree::is_worktree(wt) {
            return Ok(());
        }
        // The folder itself, not only what the row keeps of it: the person may have worked in it by hand.
        let tip = worktree::head(wt).map_err(|e| no(409, e))?;
        if !worktree::same_files(wt, task["base_sha"].as_str().unwrap_or(""), &tip) {
            return Err(differs());
        }
        nothing_open(wt)
    }
}
