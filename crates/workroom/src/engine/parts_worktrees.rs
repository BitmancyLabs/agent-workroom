//! The worktrees of a task's parts in other projects (`task_parts.rs`): each is made, brought up to its project, taken
//! away and made again when the task's own is, by the code that does it for a task.
//!
//! A part's entries in the record are about the part, and so belong to the other project. What a person or the agent is
//! told stands in the task's conversation, since a part has none.
//!
//! Area: Finish.

use super::part_copies::has_worktree;
use super::tasks::{NewWorktree, WORKTREE_MADE};
use super::*;

impl Engine {
    /// Make the worktrees that a task's parts don't have yet. Before the task's own is made: where one can't be, the
    /// task is as it was.
    pub(super) fn parts_worktrees(&self, task_id: i64, actor: &str) -> R<()> {
        let mut missing = self.parts_of(task_id)?;
        missing.retain(|part| !has_worktree(part));
        if missing.is_empty() {
            return Ok(());
        }
        if let Some(why) = self.parts_held(&self.task(task_id)?) {
            return Err(no(409, why));
        }
        for part in missing {
            let id = part["id"].as_i64().unwrap_or(0);
            let project = self.row("projects", part["project_id"].as_i64().unwrap_or(0))?;
            let name = project["name"].as_str().unwrap_or("");
            let NewWorktree {
                branch,
                shown,
                base_sha,
                head,
                ..
            } = self
                .make_worktree(&part, &project)
                .map_err(|e| no(e.status, format!("in the project {name:?}: {}", e.text)))?;
            self.db(|c| db::exec(c, WORKTREE_MADE, params![branch, shown, base_sha, head, id]))?;
            let base = project.base_branch();
            self.happened(
                actor,
                "task.start",
                &subject(id),
                json!({"part_of": task_id, "branch": branch, "worktree": shown, "base": base, "base_sha": base_sha}),
            );
            let made = if kept::is_kept(&project) {
                format!("The task works on a copy of {name} too, with its files as they are now. That folder does not change until you keep the work.")
            } else {
                format!(
                    "The task changes {name} too: worktree made there on branch {branch}, from {base} at {}.",
                    &base_sha[..base_sha.len().min(10)]
                )
            };
            self.emit(task_id, 0, "note", json!({ "text": made }));
        }
        Ok(())
    }

    /// The task is discarded: its parts in other projects go with it, each as the task did. What lay in them is saved by
    /// now (`discard_keeps.rs`). One whose worktree stays is said in the task's conversation.
    pub(super) fn drop_parts(&self, task_id: i64) {
        for part in self.parts_of(task_id).unwrap_or_default() {
            let id = part["id"].as_i64().unwrap_or(0);
            if let Err(e) = self.take_worktree(&part) {
                self.emit(task_id, 0, "note", json!({"text": e.text, "error": true}));
            }
            self.set_task(id, TaskState::Discarded, "discarded");
        }
    }

    /// A turn begins: the task gets a copy again of each project its work went into since, from that project as it is now.
    pub(super) fn parts_again(&self, task_id: i64) -> R<()> {
        for part in self.parts_of(task_id)? {
            if part["state"] != TaskState::Merged {
                continue;
            }
            let id = part["id"].as_i64().unwrap_or(0);
            // What follows its finish may still have to be done, and looks at the row as it is.
            self.finish_not_owed(id)?;
            let project = self.row("projects", part["project_id"].as_i64().unwrap_or(0))?;
            let name = project["name"].as_str().unwrap_or("");
            let failed = |e: String| {
                no(
                    409,
                    format!("the task's copy of {name} could not be made again: {e}"),
                )
            };
            let (repo, base) = (Path::new(project.folder()), project.base_branch());
            let branch = part["branch"].as_str().unwrap_or("");
            let wt = Path::new(part["worktree"].as_str().unwrap_or(""));
            self.save_kept(&project, &format!("task {task_id} was taken up again"))?;
            if wt.is_dir() && !worktree::is_worktree(wt) {
                self.remove_worktree(repo, wt).map_err(failed)?;
            }
            if !wt.is_dir() {
                worktree::worktree_readd(repo, wt, branch, base).map_err(failed)?;
            }
            let message = format!("Merge {base} into {branch} (Workroom)");
            if let worktree::Updated::Conflicts(files) =
                worktree::restart_from_base(wt, base, &message).map_err(failed)?
            {
                worktree::leave_update(wt).map_err(failed)?;
                return Err(failed(format!(
                    "what it had there clashes with the project now, in {}",
                    files.join(", ")
                )));
            }
            let tip = worktree::head_of(repo, base).map_err(failed)?;
            self.part_is_at(id, &tip, wt).map_err(failed)?;
            self.db(|c| task_state(c, id, TaskState::New, ""))?;
            self.happened(
                "workroom",
                "task.reopen",
                &subject(id),
                json!({"part_of": task_id, "branch": branch, "base": base, "base_sha": tip}),
            );
        }
        Ok(())
    }

    /// A discarded task is taken up again: so are its parts, each back on its branch with the work it had. Those of a
    /// task that was not discarded are there already, or are made again with its turn ([`Engine::parts_again`]).
    pub(super) fn parts_back(&self, task_id: i64) -> R<()> {
        let gone = self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM tasks WHERE part_of = ?1 AND state = 'discarded' ORDER BY project_id",
                params![task_id],
            )
        })?;
        for part in gone {
            let text = |key: &str| part[key].as_str().unwrap_or("");
            // One of a task that was discarded before it started has no work, and gets its worktree at the start.
            if !text("branch").is_empty() && !has_worktree(&part) {
                let project = self.row("projects", part["project_id"].as_i64().unwrap_or(0))?;
                worktree::worktree_readd(
                    Path::new(project.folder()),
                    Path::new(text("worktree")),
                    text("branch"),
                    project.base_branch(),
                )
                .map_err(|e| {
                    let name = project["name"].as_str().unwrap_or("");
                    no(
                        409,
                        format!("the task's copy of {name} could not be made again: {e}"),
                    )
                })?;
            }
            let id = part["id"].as_i64().unwrap_or(0);
            self.db(|c| task_state(c, id, TaskState::New, ""))?;
        }
        Ok(())
    }
}
