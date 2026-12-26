//! How an item goes on that keeps what the person said for the agent that starts next (`actions/command_wait.rs`): its step
//! is run again. A line that would else ask them to send or choose the same again asks here first, or its agent would be
//! told twice.
//!
//! Such a line is often said while a start is being refused, before its words are kept: so `begin_turn_with` says for the
//! whole start whether they will be ([`with_words_kept`]), and whoever refuses it asks [`go_on`]. What is said later, by
//! itself, asks for the item ([`Engine::goes_on_where_kept`]).
//!
//! Area: Base.

use std::cell::Cell;

use super::task_facts::{starts_on_enter, step_of};
use super::*;

/// The kind under which is kept what the person said and no agent was told: with a command whose wait they stopped, for a
/// turn that waits (`Engine::line_up`, `Engine::hold_turn`), for a check a step waits for, for a list that ended without
/// an agent, and a message that a move or an outcome takes along. It is of the item's present round ([`drop_said`]).
pub(super) const SAID: &str = "said_before";

/// The item's round is over: it was closed, came into a final step, or is taken up again. What the person said in it and
/// no agent was told goes.
pub(super) fn drop_said(c: &Connection, task_id: i64) -> Result<(), String> {
    db::exec(
        c,
        "DELETE FROM workflow_kept WHERE task_id = ?1 AND kind IN ('said_before', 'choice', 'room_message')",
        params![task_id],
    )
    .map(|_| ())
}

thread_local! {
    /// How the item goes on whose start this thread is making, where the words of that start stay with it.
    static KEPT: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Make a start whose words stay with the item where it is refused, which then goes on by `kept`; none where they do not.
pub(super) fn with_words_kept<T>(kept: Option<&'static str>, start: impl FnOnce() -> T) -> T {
    let outer = KEPT.replace(kept);
    let out = start();
    KEPT.set(outer);
    out
}

/// What the person does to go on after the start that is being refused: `otherwise`, unless its words are kept.
pub(super) fn go_on(otherwise: &'static str) -> &'static str {
    KEPT.get().unwrap_or(otherwise)
}

/// Whether something is kept for the item.
pub(super) fn said_waits(c: &Connection, task_id: i64) -> Result<bool, String> {
    let row = db::one(
        c,
        "SELECT 1 FROM workflow_kept WHERE task_id = ?1 AND kind = ?2",
        params![task_id, SAID],
    )?;
    Ok(row.is_some())
}

impl Engine {
    /// Whether what the person said before is kept for the agent that starts next.
    pub(super) fn said_before_waits(&self, task_id: i64) -> bool {
        self.db(|c| said_waits(c, task_id)).unwrap_or(false)
    }

    /// The same of any item, for words that name none.
    pub(super) fn said_before_anywhere(&self) -> bool {
        let sql = "SELECT 1 FROM workflow_kept WHERE kind = ?1 LIMIT 1";
        self.db(|c| db::one(c, sql, params![SAID]))
            .is_ok_and(|row| row.is_some())
    }

    /// What brings the item's agent to what is kept: running its step again, as the page's button says it, or a message,
    /// where that would start no agent.
    pub(super) fn goes_on_by(&self, task_id: i64) -> &'static str {
        let starts = self.row("tasks", task_id).is_ok_and(|t| {
            let parsed = self.version(t["workflow_sha"].as_str().unwrap_or(""));
            parsed.is_ok_and(|p| {
                step_of(&p, t["step"].as_str().unwrap_or("")).is_some_and(starts_on_enter)
            })
        });
        if starts {
            "run this step again"
        } else {
            "write to the agent"
        }
    }

    /// The same where something is kept, and else none.
    pub(super) fn goes_on_where_kept(&self, task_id: i64) -> Option<&'static str> {
        self.said_before_waits(task_id)
            .then(|| self.goes_on_by(task_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_asks_for_the_words_again_only_where_the_start_does_not_keep_them() {
        let said = crate::engine::task_agent::no_program_said;
        assert!(said().ends_with("choose it for this task. Then send again."));
        with_words_kept(Some("run this step again"), || {
            assert!(said().ends_with("choose it for this task. Then run this step again."));
            // A start of another turn from within says what is so for its own words.
            with_words_kept(None, || assert_eq!(go_on("send again"), "send again"));
            assert_eq!(go_on("send again"), "run this step again");
        });
        assert_eq!(go_on("send again"), "send again");
    }
}
