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

/// The same from a row of `pull_requests`, with the commit the task is `at`.
pub(super) fn stands(row: &Value) -> Stands {
    let state = text(row, "state");
    if row.is_null() || state == "sending" {
        return Stands::None;
    }
    if state == "merged" {
        return match text(row, "way") {
            "folder" | "line" => Stands::Yours,
            _ => Stands::Waits,
        };
    }
    if !text(row, "at").is_empty() && row["at"] != row["seen"] {
        return Stands::MovedOn;
    }
    let yours = state == "closed" || !["", "queued"].contains(&text(row, "way")) || unknown(row);
    if yours {
        Stands::Yours
    } else {
        Stands::Waits
    }
}

/// The rows of `pull_requests`, each with the commit its task is `at`. `of` says which.
pub(super) fn rows_sql(of: &str) -> String {
    format!("SELECT p.*, t.head_sha AS at FROM pull_requests p JOIN tasks t ON t.id = p.task_id WHERE {of}")
}

/// GitHub could not be asked about it for so long that nobody knows how it stands.
pub(super) fn unknown(row: &Value) -> bool {
    let since = row["unread"].as_i64().unwrap_or(0);
    since > 0 && now() - since > LONG_UNKNOWN
}
