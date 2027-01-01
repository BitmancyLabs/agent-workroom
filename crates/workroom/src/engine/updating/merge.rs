//! An update brings the project's newest files into the task's branch: what has to come before the merge, the files a
//! command writes, and the merge.
//!
//! Area: Finish.

use super::*;

/// What came with the merge, for each of its outcomes.
pub(super) struct Came {
    /// What others added to its pull request came in.
    pub added: bool,
    /// The commit of the base that was merged.
    pub base_tip: String,
    /// What came of the files that a command of the person's writes.
    pub made: made::AtUpdate,
    /// What the conversation is told where that command wrote them.
    pub wrote: Option<Value>,
    /// Files an earlier update left to be written.
    pub due: made::Due,
    /// What the agent is asked to do about those, where the command does not write them.
    pub unmade: Option<String>,
}

impl Engine {
    /// The caller holds the task's start, and gives it here: it is held until the outcome is seen to.
    pub(super) fn merge_the_newest<'a>(
        self: &'a Arc<Self>,
        resting: &Resting,
        one_at_a_time: made::Held<'a>,
        found: ToCombine,
    ) -> R<Brought> {
        let (asked, task, project, wt) = resting.each();
        let (task_id, by) = (asked.task_id, asked.by);
        let (branch, base) = (task["branch"].as_str().unwrap_or(""), project.base_branch());
        let (added, first) = self.before_the_merge(resting)?;
        let base_tip =
            worktree::head_of(Path::new(project.folder()), base).map_err(|e| no(409, e))?;
        let message = format!("Merge {base} into {branch} (Workroom)");
        // Files a command of the person's writes, which both sides changed: written again from the two
        // together, with no turn of the agent's where nothing else clashes (`made.rs`).
        let (_one_at_a_time, made) = self.made_at_update(
            one_at_a_time,
            task,
            project,
            &base_tip,
            by,
            &message,
            asked.ran,
        )?;
        if matches!(made, made::AtUpdate::TurnRuns) {
            return self
                .update_when_turn_ends(task_id, task, by)
                .map(Brought::Done);
        }
        // The base may have moved while the command ran.
        let mut base_tip =
            worktree::head_of(Path::new(project.folder()), base).map_err(|e| no(409, e))?;
        // The look online and the command may have taken long.
        if self.called_off(asked) && !matches!(made, made::AtUpdate::Wrote(..)) {
            return self.task_view(task_id).map(Brought::Done);
        }
        let mut wrote = None;
        let outcome = match &made {
            made::AtUpdate::Wrote(sha, tip, note) => {
                base_tip = tip.clone();
                wrote = Some(note.clone());
                worktree::Updated::Merged(sha.clone())
            }
            _ => {
                worktree::merge_base_in(wt, task["base_sha"].as_str().unwrap_or(""), base, &message)
                    .map_err(|e| no(409, e))?
            }
        };
        // Files an earlier update left to be written, which the command does not write: the agent sees to it.
        let due = made::Due::of(&self.row("tasks", task_id)?);
        let unmade = match &made {
            made::AtUpdate::Failed(why) if !due.files.is_empty() => {
                Some(self.unmade_told(&due.files, project, why))
            }
            _ => None,
        };
        self.say_of_the_remote(task_id, first, &outcome);
        let came = Came {
            added,
            base_tip,
            made,
            wrote,
            due,
            unmade,
        };
        match outcome {
            worktree::Updated::UpToDate => self.was_up_to_date(resting, came, found),
            worktree::Updated::Merged(sha) => self.was_merged(resting, &sha, came, found),
            worktree::Updated::Conflicts(files) => {
                self.has_two_versions(resting, files, came, found)
            }
        }
    }

    /// What goes onto the task's branch, or into the base, before the two are merged. Gives whether others added something
    /// to its pull request, and what there is to say of the base's remote branch.
    fn before_the_merge(&self, resting: &Resting) -> R<(bool, Option<Value>)> {
        let (task_id, project) = (resting.asked.task_id, resting.project);
        // Anything Workroom brought back and could not commit goes onto the branch first.
        self.save_rest(
            task_id,
            resting.wt,
            "work not yet committed, before an update",
        )
        .map_err(|e| no(409, e))?;
        // What others added to its pull request comes first: the person looks at both together.
        let added = self.pull_added_in(resting.task, project)?;
        // With base.check_remote = "update", the base is brought up to date with its remote branch first.
        let first = self.base_up_at_update(task_id, task_id, project)?;
        // A plain folder: the person's newest files are what the task is brought up to.
        self.save_kept(project, &format!("task {task_id} was brought up to date"))?;
        Ok((added, first))
    }

    /// What `base_up_at_update` gave goes into the conversation, or the remote is looked at where it did not look.
    fn say_of_the_remote(&self, task_id: i64, first: Option<Value>, outcome: &worktree::Updated) {
        match first {
            Some(Value::Null) => {}
            Some(note) => {
                self.emit(task_id, 0, "note", note);
            }
            // Off the update's path, whatever it brought: a note follows when the base is behind its remote.
            None => self.look_at_base_remote(
                task_id,
                0,
                if matches!(outcome, worktree::Updated::UpToDate) {
                    base_remote::Look::UpdateUpToDate
                } else {
                    base_remote::Look::Update
                },
            ),
        }
    }
}
