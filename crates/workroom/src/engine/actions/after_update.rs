//! An agent of a step asked for the newest version of the project (`bring_in_newest`) and ended its turn: what its step
//! says follows the turn waits until that update is made and, where files had two versions, those are one. A check that
//! the outcome leads to then runs on the merged work, not on the work the agent found too old.
//!
//! An Update that the person asked for while the turn ran does not hold the workflow up: it is made once the workflow is
//! through with the item (`update_waits.rs`).
//!
//! The list that waits is in the item's row ([`WAITS`]), so a restart loses nothing. It is dropped where the item is put
//! somewhere (`Flow::rested`) and where another turn of the step ends: that turn has its own word.

use super::*;
use update_waits::{ASKED, NOT_MADE, OUTCOME as WAITS};

/// Nothing waits for an update any more: the item was put somewhere.
pub(super) fn no_wait(flow: &mut Value) {
    if let Some(f) = flow.as_object_mut() {
        f.remove(ASKED);
        f.remove(WAITS);
    }
}

/// A turn ended. Did its agent ask for the newest version? `steps_own`: what waited from a turn before gives way.
pub(super) fn turn_ended(flow: &mut Value, steps_own: bool) -> bool {
    let asked = flow[ASKED] == json!(true);
    if let Some(f) = flow.as_object_mut() {
        f.remove(ASKED);
        if steps_own {
            f.remove(WAITS);
        }
    }
    asked
}

fn waits(task: &Value) -> Value {
    Flow::of(task).0[WAITS].clone()
}

impl Engine {
    /// Keep the list that follows a turn until the update its agent asked for is made. False where it is to run now: no
    /// update comes, or the work is not what the agent left.
    pub(super) fn waits_for_update(&self, task_id: i64, chain: &Chain) -> bool {
        let as_left = chain.stale.is_none()
            && chain
                .about
                .as_ref()
                .is_some_and(|(head, _)| *head == self.head_now(task_id));
        if !as_left || !self.update_comes(task_id) {
            return false;
        }
        let mut kept = chain.kept();
        kept[people::FIELD] = json!(people::at_hand());
        self.flow_keep(task_id, NOT_MADE, &Value::Null);
        self.flow_put(task_id, |f| f[WAITS] = kept);
        true
    }

    /// The list that waited for the update runs, once that is made and no file has two versions. Called wherever either
    /// may have come about; it does nothing before. Where the update could not be made, the list isn't carried out on the
    /// old work, and the person decides.
    pub(in crate::engine) fn outcome_after_update(self: &Arc<Self>, task_id: i64) {
        let waiting = |t: &Value| waits(t).is_object();
        if !self.row("tasks", task_id).is_ok_and(|t| waiting(&t)) {
            return;
        }
        let claim = {
            // No turn begins and no update is made meanwhile. One that is owed is in the row until what came of it is
            // written (`update_settled`), so only its result lets the list go on.
            let _one_at_a_time = self.starting.of(task_id);
            let Ok(task) = self.row_at_rest(task_id) else {
                return;
            };
            if task["state"] != TaskState::Idle
                || self.update_comes(task_id)
                || self.combining(task_id)
                || self.made_waits(task_id)
                || self.in_line(task_id)
                || !matches!(self.running_session(task_id), Ok(None))
            {
                return;
            }
            // Whoever holds the item looks again when it lets it go (`let_go`).
            let Some(claim) = self.flow_try_claim(task_id) else {
                return;
            };
            claim
        };
        // Read again, now that nothing else can move the item.
        let kept = self
            .row("tasks", task_id)
            .map_or(Value::Null, |t| waits(&t));
        if kept.is_object() {
            self.flow_put(task_id, |f| {
                no_wait(f);
                between::acts(f, "turn_end");
            });
            let not_made = self.flow_kept(task_id, NOT_MADE);
            match (not_made["why"].as_str(), Chain::of_kept(&kept)) {
                (Some(why), _) => self.flow_stuck(
                    task_id,
                    &format!(
                        "the agent asked for the newest version of the project, and it was not brought in: {}. So what the \
                         step says follows a turn was not carried out. Press Update when the item is ready for it, then \
                         choose an outcome",
                        why.trim_end_matches('.')
                    ),
                ),
                (None, Some(mut chain)) => {
                    // The outcome is about the work with the newest version in it.
                    if let Some((head, _)) = &mut chain.about {
                        *head = self.head_now(task_id);
                    }
                    people::by(people::of(&kept), || {
                        self.flow_chain(task_id, "turn_end", chain);
                    });
                }
                (None, None) => self.flow_stuck(
                    task_id,
                    "what was to follow the agent's turn after the update cannot be read, so it was not carried out",
                ),
            }
        }
        self.flow_done(claim);
    }
}
