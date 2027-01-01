//! What the merge of an update came to: the task had everything already, the two went together, or files have two versions
//! now.
//!
//! Area: Finish.

use super::merge::Came;
use super::*;

/// The caller holds the task's start in each of them.
impl Engine {
    pub(super) fn was_up_to_date(
        self: &Arc<Self>,
        resting: &Resting,
        came: Came,
        mut found: ToCombine,
    ) -> R<Brought> {
        let (task_id, project, wt) = (resting.asked.task_id, resting.project, resting.wt);
        let base = project.base_branch();
        if came.unmade.is_some() {
            found.ask_instead = came.unmade;
            found.files = came.due.files;
            return Ok(Brought::Ask(found));
        }
        if came.added {
            // What others built on may have been newer than what the task started from.
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET base_sha = ?1 WHERE id = ?2",
                    params![came.base_tip, task_id],
                )
            })?;
            if !found.parts.clashes.is_empty() {
                return found.of_the_parts();
            }
            self.name_parts(task_id, wt)?;
            self.check_after_turn(task_id);
            return self.task_view(task_id).map(Brought::Done);
        }
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": if kept::is_kept(project) {
                "This task already has your folder's newest files.".to_string()
            } else {
                format!("The task's branch already has everything from this project's {base}.")
            }}),
        );
        if !found.parts.clashes.is_empty() {
            return found.of_the_parts();
        }
        if found.parts.moved {
            self.name_parts(task_id, wt)?;
            self.set_task(task_id, TaskState::Idle, "updated");
            self.check_after_turn(task_id);
        }
        self.task_view(task_id).map(Brought::Done)
    }

    pub(super) fn was_merged(
        self: &Arc<Self>,
        resting: &Resting,
        sha: &str,
        came: Came,
        mut found: ToCombine,
    ) -> R<Brought> {
        let (task_id, project, wt) = (resting.asked.task_id, resting.project, resting.wt);
        let (base, base_tip) = (project.base_branch(), came.base_tip);
        self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET base_sha = ?1, head_sha = ?2 WHERE id = ?3",
                params![base_tip, sha, task_id],
            )
        })?;
        // The work copies in the sandboxes are of the files before the update.
        self.drop_task_lives(task_id);
        self.happened(
            resting.asked.by,
            "task.update",
            &subject(task_id),
            json!({"base": base, "base_sha": base_tip, "merge_commit": sha, "conflicts": []}),
        );
        self.emit(task_id, 0, "note", came.wrote.unwrap_or_else(|| json!({"text": if kept::is_kept(project) {
            "Your folder's newest files are in this task's copy now, with the task's own changes. The agent's next turn starts from them.".to_string()
        } else {
            format!("Merged {base} into the task's branch: {}. The agent's next turn starts from the updated files.", &sha[..sha.len().min(10)])
        }})));
        self.set_task(task_id, TaskState::Idle, &format!("updated from {base}"));
        if came.unmade.is_some() {
            found.ask_instead = came.unmade;
            found.files = came.due.files;
            return Ok(Brought::Ask(found));
        }
        if !found.parts.clashes.is_empty() {
            return found.of_the_parts();
        }
        self.name_parts(task_id, wt)?;
        // What the merge made is new: the last check was of the work before it.
        self.check_after_turn(task_id);
        self.task_view(task_id).map(Brought::Done)
    }

    pub(super) fn has_two_versions(
        &self,
        resting: &Resting,
        files: Vec<String>,
        came: Came,
        mut found: ToCombine,
    ) -> R<Brought> {
        let (asked, task, project) = (resting.asked, resting.task, resting.project);
        let (task_id, base) = (asked.task_id, project.base_branch());
        self.drop_task_lives(task_id);
        // The agent is asked only about the files that need a mind, unless the command does not work.
        let files = if matches!(came.made, made::AtUpdate::Others) {
            self.made_after_the_rest(task, project, files)
        } else {
            self.keep_due(task_id, &made::Due::default());
            files
        };
        // Workroom's own quick check reads this folder. One that a step waits for stays.
        let of_a_step = self.quick_for_a_step(task_id).is_some();
        if let (false, Some((_, why))) = (of_a_step, self.two_open(task, true)) {
            self.drop_quick_because(task_id, &format!("it {why}"));
        }
        self.happened(
            asked.by,
            "task.update",
            &subject(task_id),
            json!({"base": base, "base_sha": came.base_tip, "conflicts": files}),
        );
        found.open = self.open_versions(task, project).map_err(|e| no(500, e))?;
        found.who = self.who_changed_words(task, project, &files);
        let texts = tasks::without(files.clone(), &found.open);
        // One side removed each of them, and its text is nowhere else: there is nothing to combine, so
        // the person is asked at once.
        if texts.is_empty() && !found.open.iter().any(|t| asked.for_the_agent(t)) {
            self.ask_which_version(task_id, 0, &found.open);
            self.set_task(
                task_id,
                TaskState::Idle,
                "two versions wait for your choice",
            );
            return self.task_view(task_id).map(Brought::Done);
        }
        let how = (false, asked.look);
        found.text =
            self.words_to_combine(task, project, &files, &found.open, how, &found.parts)?;
        found.files = files;
        Ok(Brought::Ask(found))
    }
}
