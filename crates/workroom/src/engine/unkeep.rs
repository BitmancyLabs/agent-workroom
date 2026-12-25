//! Finished work taken back out of a plain folder ([`Engine::unkeep`]), whose history Workroom keeps (`kept.rs`).

use super::*;

impl Engine {
    /// Undo the keep of a task's work in a plain folder: what it brought into the folder goes, what the person changed
    /// since stays, and the task is back as it was before the keep, with its work, to keep again or to discard.
    /// Refused, with nothing changed, where the person changed since a file the agent's work brought.
    pub fn unkeep(self: &Arc<Self>, task_id: i64) -> R<Value> {
        self.not_for_a_chat(task_id, "undo the keep of")?;
        let _one_at_a_time = self.starting.of(task_id);
        // The other projects would keep theirs.
        self.not_with_parts(task_id, "undone")?;
        // What follows its finish would be done for work that is not there any more.
        self.finish_not_owed(task_id)?;
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let keep = task["merge_sha"].as_str().unwrap_or("").to_string();
        if !project.is_kept() {
            return Err(no(
                409,
                "only work kept in a plain folder can be taken back out here",
            ));
        }
        if task["state"] != TaskState::Merged || keep.is_empty() {
            return Err(no(
                409,
                "this task's work is not kept in your folder, so there is nothing to undo",
            ));
        }
        let folder = PathBuf::from(project.folder());
        // Where a task had nothing new for the folder, the commit it was finished at is somebody else's.
        let kept = worktree::kept_at(&folder, &keep)
            .filter(|k| k.message.starts_with(&format!("Merge task T{task_id}:")))
            .ok_or_else(|| {
                no(
                    409,
                    "nothing of this task's work was new for your folder, so there is nothing to undo",
                )
            })?;
        self.save_kept(
            &project,
            &format!("the keep of task {task_id}'s work was undone"),
        )?;
        let undone = worktree::undo_keep(
            &folder,
            &keep,
            &format!("Undo keeping task {task_id}'s work (Workroom)"),
        )
        .map_err(|e| {
            no(
                409,
                format!("Not undone: {e}. Nothing in your folder changed."),
            )
        })?;
        // The task gets its own copy back, with its work, as it was before the keep.
        let (branch, base) = (task["branch"].as_str().unwrap_or(""), project.base_branch());
        let head = task["head_sha"].as_str().unwrap_or("");
        let wt = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        // Sandboxes made before this hold the files as they were.
        self.drop_task_lives(task_id);
        let copy = if branch.is_empty() || wt.as_os_str().is_empty() {
            Err("the task had no copy of its own".to_string())
        } else {
            // One that is there but no working copy (a removal left it half done) is as good as none, as in a reopening.
            let broken = wt.is_dir() && !worktree::is_worktree(&wt);
            let moved = if broken {
                self.remove_worktree(&folder, &wt).map(|_| ())
            } else {
                Ok(())
            };
            moved.and_then(|()| worktree::work_back(&folder, &wt, branch, base, &kept, &undone))
        };
        let (now_at, was) = match &copy {
            Ok(own) => (own.as_str(), kept.was.as_str()),
            Err(_) => (head, task["base_sha"].as_str().unwrap_or("")),
        };
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET merge_sha = '', head_sha = ?1, base_sha = ?2 WHERE id = ?3",
                params![now_at, was, task_id],
            )?;
            // The same files: what a check said of them holds.
            db::exec(
                c,
                "UPDATE checks SET head = ?1 WHERE task_id = ?2 AND head = ?3",
                params![now_at, task_id, kept.work],
            )?;
            db::exec(
                c,
                "UPDATE quick_checks SET head = ?1 WHERE task_id = ?2 AND head = ?3",
                params![now_at, task_id, kept.work],
            )
        })?;
        self.happened(
            "person",
            "task.unkeep",
            &subject(task_id),
            json!({"path": folder.to_string_lossy(), "kept": keep, "undone_by": undone,
                "copy_back": copy.is_ok()}),
        );
        let text = match &copy {
            Ok(_) => "Your folder is back as it was before you kept this task's work; what you changed since stays. \
                       The task has its work again: keep it again when you like, or discard the task."
                .to_string(),
            Err(e) => format!(
                "Your folder is back as it was before you kept this task's work; what you changed since stays. \
                 The task's own copy could not be made again ({e}), so make a new task to do the work again."
            ),
        };
        self.emit(task_id, 0, "note", json!({"text": text, "unkept": true}));
        self.own_words_went_out(&task, &undone);
        let (state, note) = if copy.is_ok() {
            (TaskState::Idle, "the keep was undone")
        } else {
            (
                TaskState::Discarded,
                "the keep was undone; its copy could not be made again",
            )
        };
        self.set_task(task_id, state, note);
        Ok(json!({"ok": true, "commit": undone, "copy_back": copy.is_ok()}))
    }
}
