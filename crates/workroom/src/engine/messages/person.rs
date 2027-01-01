//! The person's side: an item's messages, and a held one let go or dropped.

use super::*;

impl Engine {
    // ------------------------------------------------------------------ the person's side

    /// The messages an item sent and was sent, oldest first, with how many wait and are held.
    pub fn task_messages(&self, task_id: i64) -> R<Value> {
        let task = self.task(task_id)?;
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT m.*, COALESCE((SELECT x.direction FROM crossings x WHERE x.id = m.crossing), 0) AS direction FROM \
                 (SELECT * FROM messages WHERE to_task = ?1 OR from_task = ?1 ORDER BY id DESC LIMIT 500) m ORDER BY m.id",
                params![task_id],
            )
        })?;
        let held = rows
            .iter()
            .filter(|m| m["to_task"] == task_id && m["state"] == "held")
            .count();
        let waiting = rows
            .iter()
            .filter(|m| m["to_task"] == task_id && m["state"] == "waiting")
            .count();
        let list: Vec<Value> = rows
            .into_iter()
            .map(|mut m| {
                m["dir"] = json!(if m["to_task"] == task_id { "in" } else { "out" });
                m["needs_reply"] = json!(m["needs_reply"] == json!(1));
                m
            })
            .collect();
        Ok(json!({
            "messages": list, "held": held, "waiting": waiting,
            // Whose settings say what is always allowed: the project the task is of, or that it coordinates.
            "project": if task.lead_of != 0 { task.lead_of } else { task.project_id },
            "reach": self.messages_reach_of(task_id),
            "peers": self.peers(task_id).unwrap_or_default(),
        }))
    }

    /// An entry of the record about message `m`, with `more`. One that crossed projects names its ask (`ask`): agents that
    /// read the entry are not shown its two ends then (`session_reading.rs`).
    fn entry_of(m: &Value, mut more: Value) -> Value {
        more["message"] = m["id"].clone();
        more["from"] = m["from_task"].clone();
        more["to"] = m["to_task"].clone();
        if m["crossing"] != json!(0) {
            more["ask"] = m["crossing"].clone();
        }
        more
    }

    /// What became of message `m` to item `to`, on both items' pages. One that was held waits for the person no more, so
    /// what the bell told of it is read.
    pub(super) fn tell_state(&self, to: i64, m: &Value, state: Value) {
        for item in [to, m["from_task"].as_i64().unwrap_or(0)] {
            self.emit(item, 0, "message_state", state.clone());
        }
        if m["state"] == "held" {
            self.read_settled_notices(to);
        }
    }

    /// The person lets a held message go: it is given as any message is, and its chain starts again from it.
    pub fn release_message(self: &Arc<Self>, id: i64) -> R<Value> {
        let m = self.row("messages", id)?;
        if m["state"] != "held" {
            return Err(no(
                409,
                format!(
                    "message {id} is not held: it is {}",
                    m["state"].as_str().unwrap_or("")
                ),
            ));
        }
        let to = m["to_task"].as_i64().unwrap_or(0);
        let task = self.row("tasks", to)?;
        if self.ended(&task) {
            return Err(no(
                409,
                format!("item {to} has ended; drop the message instead"),
            ));
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE messages SET state = 'waiting', chain = id, hop = 0 WHERE id = ?1 AND state = 'held'",
                params![id],
            )
        })?;
        self.happened(
            "person",
            "message.release",
            &subject(to),
            Self::entry_of(&m, json!({})),
        );
        self.tell_state(
            to,
            &m,
            json!({"id": id, "state": "waiting", "by": "person"}),
        );
        let said = self.deliver(id);
        let state = self.row("messages", id)?["state"].clone();
        Ok(json!({"id": id, "state": state, "said": said}))
    }

    /// An item that has ended (merged, discarded, or in a final step of its workflow) is given no more messages:
    /// each one that waits for it, or is held for it, is closed as dropped, with why, in the record as Workroom's,
    /// and both items' pages are told. Otherwise a sender that asked for an answer would wait for one that never
    /// comes, and the message would count against the item for good.
    pub(in crate::engine) fn messages_to_ended(&self, task_id: i64) {
        // What a discarded item asked to send to another project is closed with it (`crossing.rs`).
        self.close_asks(task_id);
        let open = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT * FROM messages WHERE to_task = ?1 AND state IN ('waiting', 'held') ORDER BY id",
                    params![task_id],
                )
            })
            .unwrap_or_default();
        if open.is_empty() || !self.row("tasks", task_id).is_ok_and(|t| self.ended(&t)) {
            return;
        }
        let why = format!("item {task_id} ended before it was given this message");
        for m in open {
            self.close_message(&m, &why);
        }
    }

    /// Workroom drops a message that nobody was given yet, with why.
    pub(in crate::engine) fn close_message(&self, m: &Value, why: &str) {
        let (id, to) = (
            m["id"].as_i64().unwrap_or(0),
            m["to_task"].as_i64().unwrap_or(0),
        );
        let closed = self
            .db(|c| {
                db::exec(
                    c,
                    "UPDATE messages SET state = 'dropped', why = ?2 WHERE id = ?1 AND state IN ('waiting', 'held')",
                    params![id, why],
                )
            })
            .unwrap_or(0);
        if closed == 0 {
            return;
        }
        self.happened(
            "workroom",
            "message.drop",
            &subject(to),
            Self::entry_of(m, json!({"was": m["state"], "why": why})),
        );
        self.tell_state(
            to,
            m,
            json!({"id": id, "state": "dropped", "by": "workroom", "why": why}),
        );
    }

    /// The person drops a held or waiting message: it is kept, as dropped, and never given.
    pub fn drop_message(&self, id: i64) -> R<Value> {
        let m = self.row("messages", id)?;
        if !["held", "waiting"].contains(&m["state"].as_str().unwrap_or("")) {
            return Err(no(
                409,
                format!(
                    "message {id} cannot be dropped: it is {}",
                    m["state"].as_str().unwrap_or("")
                ),
            ));
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE messages SET state = 'dropped' WHERE id = ?1 AND state IN ('held', 'waiting')",
                params![id],
            )
        })?;
        let to = m["to_task"].as_i64().unwrap_or(0);
        self.happened(
            "person",
            "message.drop",
            &subject(to),
            Self::entry_of(&m, json!({"was": m["state"]})),
        );
        self.tell_state(
            to,
            &m,
            json!({"id": id, "state": "dropped", "by": "person"}),
        );
        Ok(json!({"id": id, "state": "dropped"}))
    }
}
