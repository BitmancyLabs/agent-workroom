//! An item a webhook made waits for the person to read it and let it in (docs/intake.md). Until then no agent is told
//! what it says: not its title, and nothing of its conversation, summary or record. Agents know it by its number.
//!
//! Area: Project setup.

use super::*;

impl Engine {
    /// Whether the item was made by a webhook and the person has not let it in. On the built-in workflow nothing holds
    /// it, as nothing runs there by itself: it is let in by its start, unless the settings let such items run at once.
    pub(super) fn not_let_in(&self, task: &Value) -> bool {
        let flow = task["flow"].as_str().unwrap_or("");
        let flow: Value = serde_json::from_str(flow).unwrap_or(Value::Null);
        if flow["waiting"] == "held" {
            return true;
        }
        let begun = flow.as_object().is_some_and(|f| !f.is_empty())
            || !(task["state"] == TaskState::New || task["state"] == TaskState::Discarded)
            || attempts::could_not_start(&task["state"], &task["note"]);
        let from_hook = task["source"]
            .as_str()
            .is_some_and(|s| s.starts_with("hook:"));
        from_hook && !begun && !self.agents().hooks_run && !self.had_a_conversation(task)
    }

    fn had_a_conversation(&self, task: &Value) -> bool {
        let id = task["id"].as_i64().unwrap_or(0);
        self.db(|c| {
            db::one(
                c,
                "SELECT 1 FROM sessions WHERE task_id = ?1 LIMIT 1",
                params![id],
            )
        })
        .is_ok_and(|s| s.is_some())
    }

    /// The task's title as an agent may read it, also in what is kept with another task: that one's agent can read it.
    pub(super) fn title_for_agents(&self, task: &Value) -> String {
        match self.not_let_in(task) {
            true => format!("item {} from a webhook, not let in", task["id"]),
            false => task["title"].as_str().unwrap_or("").into(),
        }
    }

    /// What an agent that asks for such an item's words is told instead; nothing of any other.
    pub(super) fn not_shown_yet(&self, task: &Value) -> Option<String> {
        self.not_let_in(task).then(|| {
            format!(
                "Item {} was made by a webhook and waits for the person: what it says is shown once they have let it in.",
                task["id"]
            )
        })
    }
}
