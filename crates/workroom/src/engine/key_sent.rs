//! What the notice of a key in a person's message (`api/key_notice.rs`) reads of a task.

use rusqlite::params;

use super::Engine;
use crate::db;

impl Engine {
    /// What the agent of the task, or of the side question, was sent last.
    pub(crate) fn last_prompt(&self, task_id: i64) -> Option<String> {
        self.db(|c| {
            db::one(
                c,
                "SELECT t.prompt FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1 \
                 ORDER BY t.id DESC LIMIT 1",
                params![task_id],
            )
        })
        .ok()??["prompt"]
            .as_str()
            .map(str::to_string)
    }

    /// The task whose agent made a request; 0 when there is no such request.
    pub(crate) fn task_that_asked(&self, permission: i64) -> i64 {
        self.row("permissions", permission)
            .map_or(0, |p| p["task_id"].as_i64().unwrap_or(0))
    }

    /// The organization of the agent that a suggested note is for.
    pub(crate) fn org_of_suggestion(&self, id: i64) -> Option<String> {
        let suggestion = self.row("suggestions", id).ok()?;
        suggestion["org"].as_str().map(str::to_string)
    }
}
