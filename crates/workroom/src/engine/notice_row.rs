//! The row of a notice, written and told to the pages. What is told, when and to whom is in `notices.rs`; an area below
//! that one writes here what it has to tell the person of a project and no item of it.
//!
//! Area: Base.

use super::notices::{Notice, MAX_BODY, MAX_KEPT};
use super::*;

impl Engine {
    /// Put a notice into the table with these words, once for its key: its number, or 0 when it is there already.
    pub(super) fn put_notice(&self, n: &Notice, body: &str) -> R<i64> {
        self.db(|c| {
            let written = db::exec(
                c,
                "INSERT OR IGNORE INTO notices (key, kind, task_id, room_id, title, body, ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![n.key, n.kind, n.task_id, n.room_id, glance::shorten(&n.title, 200), glance::shorten(body, MAX_BODY), now()],
            )?;
            if written == 0 {
                return Ok(0);
            }
            let id = c.last_insert_rowid();
            db::exec(
                c,
                "DELETE FROM notices WHERE id <= (SELECT id FROM notices ORDER BY id DESC LIMIT 1 OFFSET ?1)",
                params![MAX_KEPT],
            )?;
            Ok(id)
        })
    }

    /// The pages read the notices again when one was written.
    pub(super) fn tell_of_notice(&self, made: R<i64>, kind: &str) {
        if let Some(id) = made.ok().filter(|id| *id > 0) {
            self.emit(0, 0, "notice", json!({"id": id, "kind": kind}));
        }
    }
}
