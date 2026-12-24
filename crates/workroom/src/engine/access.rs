//! Area: Base.
//!
//! What a turn's agent may do with the item's work, and what becomes of what it did. The step the item is in says it
//! (`access` in a workflow's file); it is decided once for a turn, as it begins (`turn/begin.rs`), and kept in its row.
//!
//! These are two questions, and a place in the engine asks the one it needs:
//!
//! - [`Access::keeps_nothing`]: does nothing of the turn come back? So it is where the agent only reads, and where it
//!   tries things in a copy that is thrown away.
//! - [`Access::read_only`]: may the agent change nothing at all? The folder it works in cannot be written, and requests
//!   to change something are refused. So it is only where the agent only reads.
//!
//! **What is stored is safe with an older Workroom**, which knows only the column `read_only` and the step's `access:
//! read`, and takes both for "nothing comes back". A turn that tries things is stored as one that reads, with `tries`
//! beside it. So the older one refuses it too much and never brings its files back. Such a Workroom can also leave a
//! `tries` of its own time in a row it writes again, so `tries` counts only where the row says `read_only` too.
//!
//! What a turn that begins may do is asked of the step the item is in then, also where the turn waited or was cut: the
//! row it waited in says nothing of it. What a turn that ran brings back is asked of that turn's own row.

use super::*;
use crate::workflows::{ACCESS_READ, ACCESS_TRY, ACCESS_WRITE};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Access {
    /// The agent changes the work: what it did is brought back and committed.
    #[default]
    Writes,
    /// The agent changes nothing.
    Reads,
    /// The agent changes what it likes in a copy of the work, by the rules of a turn that writes, and nothing of it is
    /// kept.
    Tries,
}

impl Access {
    /// Of a step as a stored workflow version has it (`Workflow::json`).
    pub fn of_step(step: &Value) -> Access {
        Access::from_stored(step["access"] == ACCESS_READ, step["tries"] == json!(true))
    }

    /// Of a row with the columns `read_only` and `tries`: a turn, or a turn that waits in line.
    pub fn of_row(row: &Value) -> Access {
        let set = |column: &str| row[column].as_i64().unwrap_or(0) != 0;
        Access::from_stored(set("read_only"), set("tries"))
    }

    /// The one place that says what the two stored values mean together.
    fn from_stored(reads: bool, tries: bool) -> Access {
        match (reads, tries) {
            (true, true) => Access::Tries,
            (true, false) => Access::Reads,
            (false, _) => Access::Writes,
        }
    }

    /// The agent may change nothing: its folder cannot be written, and requests to change something are refused.
    pub fn read_only(self) -> bool {
        self == Access::Reads
    }

    /// Nothing of the turn is brought back or committed, however it ends.
    pub fn keeps_nothing(self) -> bool {
        self != Access::Writes
    }

    pub fn tries(self) -> bool {
        self == Access::Tries
    }

    /// The word of it in a workflow's file, for the page and the record.
    pub fn word(self) -> &'static str {
        match self {
            Access::Writes => ACCESS_WRITE,
            Access::Reads => ACCESS_READ,
            Access::Tries => ACCESS_TRY,
        }
    }

    /// What a turn that starts again is told of the work of the one before: `usual`, but where that was thrown away.
    pub fn goes_on(self, usual: &'static str) -> &'static str {
        if self.tries() {
            "What you tried is gone with its copy: go on from what you had found."
        } else {
            usual
        }
    }

    /// What the person is told of the work of a turn that was ended before its time.
    pub fn so_far(self) -> &'static str {
        if self.tries() {
            "Nothing of what it tried is kept."
        } else {
            "Its work so far is kept."
        }
    }
}

/// What the agent is told in each turn that tries things.
pub(super) const TOLD_TRIES: &str = "This step tries things in a copy: you may change anything in your working folder to try it, and \
nothing of it is kept, whatever you write or build there. The copy is made anew from the item's work for each turn, so what \
an earlier turn tried is not in it. Say what you found in your last message.";

/// What it is told once, at the first turn that changes the work after one that tried things in the same conversation. It
/// says no more: what to do is the turn's own task, which may be to combine an update and nothing else.
pub(super) const TOLD_TRIED_IS_GONE: &str =
    "What you tried earlier in a copy is not in your working folder: that copy was thrown away.";

/// Why no such turn starts where its agent would have no sandbox.
pub(super) const NEEDS_SANDBOX: &str = "This step tries things in a copy that is thrown away, and the sandbox is off for this \
project, so nothing would keep what the agent tries to that copy. Turn the sandbox on in the project's settings, or \
choose one of the other two for the step in its workflow: \u{201c}Changes the work\u{201d} or \u{201c}Only reads \
it\u{201d}.";

/// What the answer of a run of the project's check says in such a turn.
pub(super) const CHECKED_TRIED: &str =
    "\n\nThis was of the files as you tried them in this turn's copy, not of the item's work: it \
says nothing of how the project's check stands for the item, and nothing that was built is kept.";

/// The same of a run whose result is asked for later, when only the conversation has it still.
pub(super) const CHECKED_TRIED_BEFORE: &str = "\n\nIt was of the files as you tried them then, in a copy that is thrown away, not of the item's work: it says nothing of \
how the project's check stands for the item.";

impl Engine {
    /// What the turn that runs in a task now may do. Where none runs, or it cannot be read, the least.
    pub(super) fn access_now(&self, task_id: i64) -> Access {
        let turn = self.db(|c| {
            db::one(
                c,
                "SELECT t.read_only, t.tries FROM turns t JOIN sessions s ON s.id = t.session_id \
                 WHERE s.task_id = ?1 AND t.state = 'running' ORDER BY t.id DESC LIMIT 1",
                params![task_id],
            )
        });
        turn.ok()
            .flatten()
            .map_or(Access::Reads, |r| Access::of_row(&r))
    }

    /// What a turn may do, by its row; where that cannot be read, only read.
    pub(super) fn access_of(&self, turn_id: i64) -> Access {
        self.db(|c| {
            db::one(
                c,
                "SELECT read_only, tries FROM turns WHERE id = ?1",
                params![turn_id],
            )
        })
        .ok()
        .flatten()
        .map_or(Access::Reads, |r| Access::of_row(&r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_may_be_changed_and_what_is_kept_are_two_questions() {
        let asked = |a: Access| (a.read_only(), a.keeps_nothing());
        assert_eq!(asked(Access::Writes), (false, false));
        assert_eq!(asked(Access::Reads), (true, true));
        assert_eq!(asked(Access::Tries), (false, true));
    }

    #[test]
    fn a_row_tries_only_where_an_older_workroom_would_bring_nothing_back() {
        let of = |read_only: i64, tries: i64| {
            Access::of_row(&json!({"read_only": read_only, "tries": tries}))
        };
        assert_eq!(of(1, 1), Access::Tries);
        assert_eq!(of(1, 0), Access::Reads);
        assert_eq!(of(0, 0), Access::Writes);
        // Left by an older Workroom that wrote the row again for a turn that writes.
        assert_eq!(of(0, 1), Access::Writes);
        // A row from before the column was there.
        assert_eq!(Access::of_row(&json!({"read_only": 1})), Access::Reads);
    }
}
