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
        let mut kept = worktree::kept_at(&folder, &keep)
            .filter(|k| k.message.starts_with(&format!("Merge task T{task_id}:")))
            .ok_or_else(|| {
                no(
                    409,
                    "nothing of this task's work was new for your folder, so there is nothing to undo",
                )
            })?;
        self.beginning_can_go_out(&keep)?;
        self.save_kept(
            &project,
            &format!("the keep of task {task_id}'s work was undone"),
        )?;
        // What it has in common with a task whose keep was undone before this one is its own again.
        kept.was = self.counted_from(task_id, &kept.was, &project);
        // The task gets its copy back below. One that is there and can't be read makes way first: where it can't, nothing
        // in the folder has changed yet.
        self.make_way(&task)?;
        // Before the work goes, so that a stop in between leaves nothing built of it. Refused, a check builds it again.
        self.built_counts_no_more(task["project_id"].as_i64().unwrap_or(0))?;
        let undone = worktree::undo_keep(
            &folder,
            &keep,
            &format!("Undo keeping task {task_id}'s work (Workroom)"),
        )
        .map_err(|e| {
            no(
                409,
                format!("Not undone: {e}.{}", kept::as_it_was(project.folder())),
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
            worktree::work_back(&folder, &wt, branch, base, &kept, &undone)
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
        self.beginning_went_out(&keep, &project, &undone);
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

    /// The open tasks that are counted from a commit of the work that the keep `keep` brought into a plain folder.
    fn counted_since(&self, keep: &str) -> R<Vec<Value>> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT t.*, w.was FROM common_work w JOIN seen_tasks t ON t.id = w.task_id AND t.base_sha = w.parted \
                 WHERE w.went_in = ?1 AND t.state NOT IN ('merged', 'done', 'discarded') ORDER BY t.id",
                params![keep],
            )
        })
    }

    /// Refuse to undo the keep `keep` while the work copy of a task that gets its beginning back with it
    /// ([`Engine::beginning_went_out`]) can't be changed. The caller holds `starting`, so nothing begins there meanwhile.
    fn beginning_can_go_out(&self, keep: &str) -> R<()> {
        for task in self.counted_since(keep)? {
            let id = task["id"].as_i64().unwrap_or(0);
            let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
            let why = if self.finish_busy(id).is_some() || self.is_making(id) {
                "is at work. Wait for it, or stop it first"
            } else if self.in_finish_line(id) {
                "waits in line to be finished. Wait for that, or take it out of the line first"
            } else if worktree::merge_head(wt).is_some() {
                "is combining two versions of the files. Let that end first"
            } else {
                continue;
            };
            return Err(no(
                409,
                format!(
                    "Not undone: “{}”, which has a part of this work in common with this task, {why}.",
                    task["title"].as_str().unwrap_or("")
                ),
            ));
        }
        Ok(())
    }

    /// The keep `keep` was undone by the commit `undone`, and what others have in common with that work left the folder
    /// with it. Each of those gets it back as its own, as the task itself does (`worktree::work_back`): in the folder's
    /// history it stands as taken out, and git would leave it out of every later keep.
    fn beginning_went_out(&self, keep: &str, project: &Value, undone: &str) {
        let (folder, base) = (Path::new(project.folder()), project.base_branch());
        for task in self.counted_since(keep).unwrap_or_default() {
            let text = |key: &str| task[key].as_str().unwrap_or("");
            let (id, was) = (task["id"].as_i64().unwrap_or(0), text("was"));
            let wt = Path::new(text("worktree"));
            self.drop_task_lives(id);
            let given = worktree::head(wt).and_then(|work| {
                let its = worktree::Kept {
                    was: was.to_string(),
                    work,
                    message: String::new(),
                };
                let own = worktree::work_back(folder, wt, text("branch"), base, &its, undone)?;
                self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE tasks SET base_sha = ?1, head_sha = ?2 WHERE id = ?3",
                        params![was, own, id],
                    )?;
                    // The same files: what a check said of them holds.
                    for checks in ["checks", "quick_checks"] {
                        db::exec(
                            c,
                            &format!(
                                "UPDATE {checks} SET head = ?1 WHERE task_id = ?2 AND head = ?3"
                            ),
                            params![own, id, its.work],
                        )?;
                    }
                    Ok(())
                })
                .map_err(|e| e.text)
            });
            let note = match given {
                Ok(()) => {
                    json!({"text": "Work that this task has in common with another was taken back out of your folder. It is part of the changes shown here again."})
                }
                Err(e) => {
                    json!({"text": format!("Work that this task has in common with another was taken back out of your folder, and could not be made part of this task's changes again: {e}"), "warn": true})
                }
            };
            self.emit(id, 0, "note", note);
        }
        // One that took in the folder's newest files since, or parted from a later task, has it as the folder's, not as its own.
        let others = self.db(|c| {
            db::rows(
                c,
                "SELECT t.id FROM common_work w JOIN seen_tasks t ON t.id = w.task_id AND t.base_sha != w.parted \
                 WHERE w.went_in = ?1 AND t.base_sha != w.was AND t.state NOT IN ('merged', 'done', 'discarded') ORDER BY t.id",
                params![keep],
            )
        });
        for other in others.unwrap_or_default() {
            self.emit(
                other["id"].as_i64().unwrap_or(0),
                0,
                "note",
                json!({"text": "Work that this task was begun on was taken back out of your folder. It is not part of this task's changes: ask its agent for it if you still need it.", "warn": true}),
            );
        }
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE common_work SET went_in = '' WHERE went_in = ?1",
                params![keep],
            )
        });
    }
}
