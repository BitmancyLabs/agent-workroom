//! How the pull request of a task's finished work stands, from its row in `pull_requests` (`finish_pull.rs` sends it,
//! `pull_follow.rs` keeps the row up to date): whether somebody else has it, or the person.
//!
//! Area: Base.

use super::*;

/// How long GitHub may not have been reached before the person is told that nothing is known.
const LONG_UNKNOWN: i64 = 24 * 60 * 60;

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

/// How a task's pull request stands, for whoever asks what the task waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stands {
    /// It has none, or one that its Finish is about to open.
    None,
    /// It is online, and nobody here has to do anything.
    Waits,
    /// It does not go on without the person.
    Yours,
    /// The task has newer work than its pull request: it is looked at and finished as any other.
    MovedOn,
}

/// For an UPDATE of `tasks`, the `step_ts` of a task that comes into a step now. Always later than its work was sent online, also within the
/// same second and where the clock was set back, as [`holds`] goes by which came first. One that comes into its step and
/// is sent in the same second has the same time in both.
pub(super) const IN_STEP_SINCE: &str = "MAX(CAST(strftime('%s', 'now') AS INTEGER), \
    COALESCE((SELECT since + 1 FROM pull_requests WHERE task_id = tasks.id), 0))";

/// What is in the `way` of one that was merged, and whose work is not in the branch it was sent for: it went into another
/// one, or was taken out again.
pub(super) const ELSEWHERE: &str = "elsewhere";

/// The same of one with a failed check whose lines are kept for the task's agent (`pull_failed.rs`), who gets them
/// next.
pub(super) const GOES_BACK: &str = "goes_back";

/// The same of one that waits for nothing but a person to merge it, for a file it changes (`pull_files.rs`).
pub(super) const PERSON: &str = "person";

/// Of the same work, while it waits: somebody had GitHub merge it there by itself; or the sign-in may not see its checks.
pub(super) const BY_GITHUB: &str = "by_github";
pub(super) const UNSEEN: &str = "unseen";

/// In `pull_requests.rules`: GitHub is to merge it by itself (`pull_rules.rs`). Empty: somebody does.
pub(super) const ON: &str = "on";

/// Whether it waits for others only because GitHub brings it up to date by itself.
pub(super) fn is_brought_up(row: &Value) -> bool {
    text(row, "way") == "behind" && text(row, "rules") == ON && text(row, "rules_why").is_empty()
}

/// Whether the task went on since its work was sent.
fn moved_on(row: &Value) -> bool {
    !text(row, "at").is_empty() && row["at"] != row["seen"]
}

/// Whether it is over online, and nothing of it comes here by itself: closed there, or merged elsewhere.
pub(super) fn over(row: &Value) -> bool {
    text(row, "state") == "closed"
        || (text(row, "state") == "merged" && text(row, "way") == ELSEWHERE)
}

/// The same from a row of `pull_requests`, with the commit the task is `at`.
pub(super) fn stands(row: &Value) -> Stands {
    let state = text(row, "state");
    if row.is_null() || state == "sending" {
        return Stands::None;
    }
    if state == "merged" {
        return match text(row, "way") {
            "folder" | "line" => Stands::Yours,
            ELSEWHERE if moved_on(row) => Stands::MovedOn,
            ELSEWHERE => Stands::Yours,
            _ => Stands::Waits,
        };
    }
    if moved_on(row) {
        return Stands::MovedOn;
    }
    let yours = state == "closed"
        || !(["", "queued", GOES_BACK, BY_GITHUB, UNSEEN].contains(&text(row, "way"))
            || is_brought_up(row))
        || unknown(row);
    if yours {
        Stands::Yours
    } else {
        Stands::Waits
    }
}

/// What the row keeps of a check that failed there (`pull_failed.rs`); null where nothing is known of the commit that was sent last.
pub(super) fn kept(row: &Value) -> Value {
    let failed: Value = serde_json::from_str(text(row, "failed")).unwrap_or_default();
    match failed["of"] == row["sent"] {
        true => failed,
        false => Value::Null,
    }
}

/// Whether the task's work is on its way in through it, whoever it waits for there, so that its workflow leaves the task
/// where it is. Not one with a check that failed there and goes back to the task's agent, or is with it. And only in the
/// step it was sent from: what the person, or a check that failed, moved the task to since begins there as ever
/// ([`IN_STEP_SINCE`]).
pub(super) fn holds(row: &Value) -> bool {
    if row["step_ts"].as_i64() > row["since"].as_i64() {
        return false;
    }
    match text(row, "state") {
        "open" => {
            let failed = kept(row);
            !moved_on(row) && !(failed["output"].is_string() && failed["given"] != false)
        }
        "merged" => !over(row),
        _ => false,
    }
}

/// The rows of `pull_requests`, each with the commit its task is `at`. `of` says which.
pub(super) fn rows_sql(of: &str) -> String {
    format!("SELECT p.*, t.head_sha AS at, t.step_ts FROM pull_requests p JOIN tasks t ON t.id = p.task_id WHERE {of}")
}

/// GitHub could not be asked about it for so long that nobody knows how it stands.
pub(super) fn unknown(row: &Value) -> bool {
    let since = row["unread"].as_i64().unwrap_or(0);
    since > 0 && now() - since > LONG_UNKNOWN
}
