//! How many files of an open task clash with the newest version of its project now, said before anyone presses Update or
//! Finish: combining costs an agent's turn, or the person's choice, and it can wait for a good moment.
//!
//! - It is **worked out when it is asked for** (`GET /api/tasks/N/clashes`), beside the task's view, never in it: with
//!   many files it takes a moment ([`worktree::Sides::beside`]). The answer is kept in memory for the two commits it was
//!   made from.
//! - It counts what the task has **saved** (its commits) against the project's base as it is here. For a plain folder
//!   that is the files in it as they are now, saved or not, so the answer is not kept there.
//! - Files the project lists as written by a command (`made.rs`) are left out: Workroom writes those again itself.
//! - It only informs: it starts nothing, holds nothing back and saves nothing. The line of finished work asks the same
//!   before it has work checked (`Engine::finish_does_not_fit`).
//!
//! Area: Finish.

use super::made::MadeFiles;
use super::*;

/// How many files are named; the rest are counted.
const NAMED: usize = 20;

/// The last answer for a task, and what it was made from.
pub(super) struct Counted {
    from: [String; 3],
    made: Vec<String>,
    found: worktree::Beside,
}

impl Engine {
    /// `GET /api/tasks/N/clashes`: whether the project has anything `newer` than the task's work, the `count` of files
    /// that clash with it, and the first of them by name. `more`: so many were changed on both sides that not all were
    /// looked at. Nothing newer for a task that has nothing to bring together: not started, finished, or a quick chat,
    /// or one whose files are being combined.
    pub fn clash_count(&self, task_id: i64) -> R<Value> {
        let found = self.beside_newest(task_id)?;
        let (mut newer, mut more) = (found.newer, !found.clashes.not_looked.is_empty());
        let mut files = found.clashes.files;
        // In the other projects it changes, each by that project's name.
        for (part, there) in self
            .parts_of(task_id)?
            .iter()
            .zip(self.parts_view(task_id)?)
        {
            let found = self.beside_newest(part["id"].as_i64().unwrap_or(0))?;
            newer |= found.newer;
            more |= !found.clashes.not_looked.is_empty();
            let name = there["project"].as_str().unwrap_or("");
            files.extend(found.clashes.files.iter().map(|f| format!("{name}: {f}")));
        }
        Ok(json!({
            "newer": newer,
            "count": files.len(),
            "files": files.iter().take(NAMED).collect::<Vec<_>>(),
            "more": more,
        }))
    }

    pub(super) fn beside_newest(&self, task_id: i64) -> R<worktree::Beside> {
        let task = self.counted(self.row("tasks", task_id)?);
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let work = Path::new(task["worktree"].as_str().unwrap_or(""));
        let was = task["base_sha"].as_str().unwrap_or("");
        if TaskState::is_closed(&task)
            || project["kind"] == chats::CHATS
            || was.is_empty()
            || !worktree::is_worktree(work)
            || worktree::merge_head(work).is_some()
        {
            lock(&self.clash_counts).remove(&task_id);
            return Ok(worktree::Beside::default());
        }
        let (repo, base) = (Path::new(project.folder()), project.base_branch());
        let failed = |e| no(500, e);
        let head = worktree::head(work).map_err(failed)?;
        let tip = worktree::head_of(repo, base).map_err(failed)?;
        let made = MadeFiles::of(&project).map_or(Vec::new(), |m| m.files);
        let sides = worktree::Sides {
            repo,
            was,
            base,
            tip: &tip,
            work: &head,
            made: &made,
        };
        if kept::is_kept(&project) {
            return sides.beside(Some(repo)).map_err(failed);
        }
        let from = [was, &tip, &head].map(str::to_string);
        if let Some(c) = lock(&self.clash_counts).get(&task_id) {
            if c.from == from && c.made == made {
                return Ok(c.found.clone());
            }
        }
        let found = sides.beside(None).map_err(failed)?;
        let counted = Counted {
            from,
            made,
            found: found.clone(),
        };
        lock(&self.clash_counts).insert(task_id, counted);
        Ok(found)
    }
}
