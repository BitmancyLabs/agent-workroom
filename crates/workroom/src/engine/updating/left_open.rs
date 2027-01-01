//! An update finds the merge of the one before it still open: nothing new is brought in, and what is left is seen to.
//!
//! Area: Finish.

use super::*;

impl Engine {
    /// The caller holds the task's start.
    pub(super) fn go_on_with_the_open_merge(
        self: &Arc<Self>,
        resting: &Resting,
        mut found: ToCombine,
    ) -> R<Brought> {
        let (asked, task, project, wt) = resting.each();
        let task_id = asked.task_id;
        // The last update waits for its author: it is asked again, on what is left.
        found.open = self.open_versions(task, project).map_err(|e| no(500, e))?;
        let all = worktree::unmerged(wt).map_err(|e| no(500, e))?;
        if all.is_empty() {
            // Settled whole, and Workroom stopped before it was committed.
            self.end_update(task_id, wt)?;
            if !found.parts.clashes.is_empty() {
                return found.of_the_parts();
            }
            self.name_parts(task_id, wt)?;
            self.check_after_turn(task_id);
            return self.task_view(task_id).map(Brought::Done);
        }
        let mut left = tasks::without(all, &found.open);
        if left.is_empty() && !found.open.iter().any(|t| asked.for_the_agent(t)) {
            self.ask_which_version(task_id, 0, &found.open);
            // No turn and no new state of the task tells the lists that a choice waits now.
            self.at_rest_now(task_id);
            return self.task_view(task_id).map(Brought::Done);
        }
        left.extend(found.open.iter().map(|t| t.file.clone()));
        found.who = if self.joins_online(project, wt) {
            self.who_changed_words(task, project, &left)
        } else {
            format!("Not combined yet: {}", left.join(", "))
        };
        let how = (true, asked.look);
        found.text = self.words_to_combine(task, project, &left, &found.open, how, &found.parts)?;
        found.files = left;
        Ok(Brought::Ask(found))
    }
}
