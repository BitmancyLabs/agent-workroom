//! Archive, as in Claude Code: a task the person archives leaves its project's list in the side column, and nothing
//! else changes. Its work copy, branch, conversation and record stay as they are, a turn that runs goes on, and it can
//! be opened, continued or merged as before; the Board and the search still find it. It also leaves Needs you, where
//! what the person has seen and put away would only bury what they have not: an agent of it that asks for something
//! still shows there, and so does what happens on it after the archive (`whose_move.rs`). Unarchive brings it
//! back, and so does a message the person sends it.
//!
//! The task's `archived_ts` says when it was archived (0: not). Each change is a `task.archive` or `task.unarchive`
//! entry of the record; one that changes nothing writes none.

use super::*;

impl Engine {
    /// `POST /api/tasks/ID/archive`: archive the task, or bring it back with `{"archived": false}`.
    pub fn archive(&self, task_id: i64, body: &Value) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        // Only true or false: a word such as "false" read as true would archive what was to come back.
        let archived = match &body["archived"] {
            Value::Null => true,
            Value::Bool(b) => *b,
            _ => return Err(no(400, "archived is true or false")),
        };
        // A quick chat (a coordinator's conversation is one) is in no project's list, so there is nothing to leave.
        if self.is_chat(task_id) {
            return Err(no(
                400,
                "a quick chat is not archived: it is in no project's list",
            ));
        }
        if archived && TaskState::of(&task) == Some(TaskState::Discarded) {
            return Err(no(
                409,
                "this task is discarded: it has left the list already",
            ));
        }
        self.set_archived(task_id, archived, json!({}))?;
        Ok(json!({"ok": true, "archived": archived}))
    }

    /// `POST /api/tasks/ID/prompt`: the person's message, sent or queued. A message to an archived task brings it back
    /// to the list, as the person is working on it again. Workroom's own messages (`prompt_or_queue`) do not. With
    /// `{"new_copy": true}` it is no message, but the press to go on in a new copy (`new_copy.rs`).
    pub fn prompt_from_person(self: &Arc<Self>, task_id: i64, body: &Value) -> R<Value> {
        let sent = match &body["new_copy"] {
            Value::Null => self.prompt_or_queue(task_id, body)?,
            _ => self.go_on_in_new_copy(task_id, body)?,
        };
        let _ = self.set_archived(task_id, false, json!({"because": "message"}));
        self.later_is_over(task_id, "message");
        Ok(sent)
    }

    /// The change and its entry in the record happen only when the task was the other way: one statement looks and
    /// changes, so two requests at once make one change and one entry, never two. It also keeps whether the task worked
    /// then (`attempts_row::put_away`).
    fn set_archived(&self, task_id: i64, archived: bool, detail: Value) -> R<()> {
        let ts = if archived { now().max(1) } else { 0 };
        let changed = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET archived_ts = ?1, archived_working = (?3 AND state = 'working') \
                 WHERE id = ?2 AND (archived_ts > 0) != ?3",
                params![ts, task_id, archived],
            )
        })?;
        if changed == 0 {
            return Ok(());
        }
        let action = if archived {
            "task.archive"
        } else {
            "task.unarchive"
        };
        self.happened("person", action, &subject(task_id), detail);
        // Every open page reads the list again; the task's own conversation is not told.
        self.emit(0, 0, "state", json!({"archived": task_id}));
        if archived {
            self.later_is_over(task_id, "archive");
            self.read_settled_notices(task_id);
        }
        Ok(())
    }
}
