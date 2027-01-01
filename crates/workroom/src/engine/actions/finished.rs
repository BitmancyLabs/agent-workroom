//! An item that the person has finished rests where it is, as far as its workflow goes, until its work is in or its
//! Finish ends without that: its time limit, a check that passed, a blocker or an item it made that ended neither moves it
//! nor starts an agent for it.
//!
//! What came due meanwhile is not lost: whoever is turned away here is looked at again ([`Engine::after_finish_look`])
//! once the item is finishing no more, whichever way that came about (a Stop, a clash, a check that failed, a pull request
//! that was closed online). The list is in memory only, as a start of Workroom looks at all of them anyway.

use super::project_check::Look;
use super::*;

impl Engine {
    /// The person finished the item, and its work waits to go into the project or goes in now, or waits online, for
    /// GitHub, for somebody else or for the person. Not what a check that failed there sends back.
    pub(super) fn is_finishing(&self, task_id: i64) -> bool {
        self.in_finish_line(task_id)
            || self.finish_combining(task_id)
            || self
                .pull_row(task_id)
                .is_some_and(|r| pull_stands::holds(&r))
    }

    /// Its work goes in and the person has nothing to do for it, in whichever step the item is by now.
    pub(super) fn finishes_without_them(&self, task_id: i64) -> bool {
        self.in_finish_line(task_id)
            || self.finish_combining(task_id)
            || (self.pull_waits(task_id) && self.online_failure(task_id).is_none())
    }

    /// The same, asked before the item's workflow acts on something that has come due: it is looked at again then.
    pub(super) fn finish_comes_first(&self, task_id: i64) -> bool {
        let finishing = self.is_finishing(task_id);
        if finishing {
            lock(&self.finish_line.held_up).insert(task_id);
        }
        finishing
    }

    /// Whether it says that a check of the item's work failed, and the workflow follows that though the item is finished:
    /// while it waits online, as the work is not good to merge then. In line to finish, only the check that Finish waits
    /// for, as the person finished it knowing what an older one said.
    pub(super) fn fails_finish(&self, task_id: i64, says: &Look) -> bool {
        matches!(says, Look::Said(COMMAND_FAILED, check, _)
            if !(self.in_finish_line(task_id) || self.finish_combining(task_id))
                || self.failed_at_finish(task_id, check["id"].as_i64().unwrap_or(0), check["head"].as_str().unwrap_or("")))
    }

    /// Look again at the items whose Finish has ended since, with every look of the clock: no other moment knows of each
    /// way that can end. One whose work is in is closed, and nothing is due on it.
    pub(in crate::engine) fn after_finish_look(&self) {
        let held: Vec<i64> = lock(&self.finish_line.held_up).iter().copied().collect();
        for id in held.into_iter().filter(|id| !self.is_finishing(*id)) {
            // Before the look, which puts it back where the person has finished it again by then.
            lock(&self.finish_line.held_up).remove(&id);
            self.children_soon(id);
        }
    }
}

#[cfg(test)]
#[path = "finished_tests.rs"]
mod tests;
