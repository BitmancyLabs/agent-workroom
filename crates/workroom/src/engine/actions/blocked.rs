//! The `unblocked` trigger: a task that other tasks block (links of kind `blocks`, `engine::links`) runs its step's
//! `unblocked` list once every task that blocks it has ended, in any project.
//!
//! It waits for the same moments `children_done` does: no turn of the task's agent runs, no list of its workflow
//! runs, and the task does not wait for the person. It runs once for each set of blockers: a blocker linked later,
//! that has not ended, makes it wait again, and its end sets the list off anew.

use super::*;

impl Engine {
    /// The tasks a task blocks, by id: those it is linked to with `blocks`.
    pub(in crate::engine) fn blocked_by_me(&self, task_id: i64) -> Vec<i64> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT to_task FROM links WHERE from_task = ?1 AND kind = 'blocks' ORDER BY id",
                params![task_id],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|r| r["to_task"].as_i64())
        .collect()
    }

    /// The tasks that block a task, each with its row's `id`, `title`, `state`, `step` and `project_id`, and whether
    /// it has ended (`ended`).
    pub(in crate::engine) fn blockers_of(&self, task_id: i64) -> Vec<Value> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT t.id, t.title, t.state, t.step, t.workflow_sha, t.project_id FROM links l \
                 JOIN tasks t ON t.id = l.from_task WHERE l.to_task = ?1 AND l.kind = 'blocks' ORDER BY l.id",
                params![task_id],
            )
        })
        .unwrap_or_default()
        .into_iter()
        .map(|mut t| {
            t["ended"] = json!(self.has_ended(&t));
            if let Some(o) = t.as_object_mut() {
                o.remove("workflow_sha");
            }
            t
        })
        .collect()
    }

    /// A new item on a workflow of its own is to start after other tasks (`starts_after.rs`): nothing of its first step
    /// runs until then. One on the built-in workflow runs nothing by itself, so there is nothing to keep back.
    pub(in crate::engine) fn flow_waits_after(&self, task_id: i64) {
        let own = self
            .row("tasks", task_id)
            .is_ok_and(|t| Self::on_own_workflow(&t));
        if own {
            self.flow_put(task_id, |f| f["after"] = json!(true));
        }
    }

    /// Its wait is over, and its first step begins as it would have when the item was made. False when that starts
    /// nothing by itself (or there is no workflow to begin): the item is then started as by hand, by `by`. Where it has to
    /// wait for room to begin (`room.rs`), it begins by itself from there.
    pub(in crate::engine) fn flow_begins_after(
        &self,
        task_id: i64,
        by: &str,
        cause: Cause,
    ) -> R<bool> {
        if !Flow::of(&self.row("tasks", task_id)?).starts_after() {
            return Ok(false);
        }
        let claim = self.flow_claim(task_id)?;
        let task = self.row("tasks", task_id)?;
        if TaskState::is_closed(&task) {
            return Err(no(409, "this task has ended"));
        }
        let by_itself = self.step_listens(&task, "enter") || self.step_listens(&task, "unblocked");
        let trigger = if by_itself { "enter" } else { "start" };
        if !self.room_to_begin(task_id, trigger, &cause, by, false) {
            return Ok(true);
        }
        if !by_itself {
            return Ok(false);
        }
        self.flow_arrived(claim, cause);
        Ok(true)
    }

    /// What it was to start after never comes: an item whose workflow has not begun waits for the person, who runs its
    /// step or moves it. False when its workflow has begun, or it has none of its own.
    pub(in crate::engine) fn flow_after_gone(&self, task_id: i64, why: &str) -> bool {
        let waits = self
            .row("tasks", task_id)
            .is_ok_and(|t| Flow::of(&t).starts_after());
        if waits {
            self.flow_stuck(task_id, why);
        }
        waits
    }

    /// The set of a task's blockers, as the flow keeps it once their end has been answered.
    fn blocker_set(blockers: &[Value]) -> String {
        blockers
            .iter()
            .map(|b| b["id"].as_i64().unwrap_or(0).to_string())
            .collect::<Vec<_>>()
            .join(",")
    }

    /// A task has ended: each task it blocks is told, in its conversation, and its `unblocked` list looks whether it
    /// is due.
    pub(in crate::engine) fn blocker_ended(&self, task_id: i64) {
        let blocked = self.blocked_by_me(task_id);
        if blocked.is_empty() {
            return;
        }
        let title = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| t["title"].as_str().map(str::to_string))
            .unwrap_or_default();
        for b in blocked {
            let Ok(row) = self.row("tasks", b) else {
                continue;
            };
            if TaskState::is_closed(&row) {
                continue;
            }
            let left = self
                .blockers_of(b)
                .iter()
                .filter(|x| x["ended"] != json!(true))
                .count();
            let text = if left == 0 {
                format!("“{title}”, which blocked this task, has ended. Nothing blocks it now.")
            } else {
                format!(
                    "“{title}”, which blocked this task, has ended. {left} other task{} still block{} it.",
                    if left == 1 { "" } else { "s" },
                    if left == 1 { "s" } else { "" }
                )
            };
            self.emit(
                b,
                0,
                "note",
                json!({"text": text, "links": {"ended": task_id, "left": left}}),
            );
            self.unblocked_soon(b);
        }
        self.after_soon();
    }

    /// When a task's `unblocked` list is due, carry it out in a thread of its own.
    pub(in crate::engine) fn unblocked_soon(&self, task_id: i64) {
        let Some(me) = self.me() else {
            return;
        };
        if !me.unblocked_due(task_id) {
            return;
        }
        let _ = std::thread::Builder::new()
            .name(format!("flow-{task_id}"))
            .spawn(move || me.unblocked_check(task_id));
    }

    /// Whether a task is blocked by others that have all ended, has not been answered for that set of blockers,
    /// can run a list now, and its step says what follows.
    pub(super) fn unblocked_due(&self, task_id: i64) -> bool {
        let ends = self.turn_to_follow(task_id);
        let Ok(task) = self.row("tasks", task_id) else {
            return false;
        };
        if !Self::on_own_workflow(&task) || TaskState::is_closed(&task) {
            return false;
        }
        let flow = Flow::of(&task);
        if !flow.waiting_for_person().is_empty()
            || flow.starts_after()
            || flow.waits_for_command()
            || task_facts::waits_for_room(&task)
        {
            return false;
        }
        if ends || !matches!(self.running_session(task_id), Ok(None)) {
            return false;
        }
        if !self.step_listens(&task, "unblocked") {
            return false;
        }
        let blockers = self.blockers_of(task_id);
        !blockers.is_empty()
            && blockers.iter().all(|b| b["ended"] == json!(true))
            && Flow::of(&task).0["unblocked"] != json!(Self::blocker_set(&blockers))
            && !self.finish_comes_first(task_id)
    }

    /// Carry out `unblocked` on a task when it is due: once for each set of blockers that have all ended.
    pub(super) fn unblocked_check(self: &Arc<Self>, task_id: i64) {
        if !self.unblocked_due(task_id) {
            return;
        }
        let Some(claim) = self.flow_claim_wait(task_id) else {
            return;
        };
        // An item that has not begun begins with this list: new work, which may have to wait for room.
        let cause = Cause::event("links".into(), "unblocked");
        if self.unblocked_due(task_id)
            && !self.room_to_begin(task_id, "unblocked", &cause, "workroom", true)
        {
            self.flow_done(claim);
            return;
        }
        self.unblocked_run(claim);
    }

    /// The same, for an item its caller holds, once it may begin.
    pub(super) fn unblocked_run(self: &Arc<Self>, claim: Claim) {
        let task_id = claim.task_id;
        if self.unblocked_due(task_id) {
            let set = Self::blocker_set(&self.blockers_of(task_id));
            self.flow_put(task_id, |f| {
                f["unblocked"] = json!(set);
                between::acts(f, "unblocked");
            });
            self.flow_chain(
                task_id,
                "unblocked",
                Chain::new(Cause::event("links".into(), "unblocked")),
            );
        }
        self.flow_done(claim);
    }

    /// At a start: a task whose blockers all ended while Workroom was stopped gets its `unblocked`.
    pub(in crate::engine) fn unblocked_recover(&self, not_now: &dyn Fn(i64) -> bool) {
        let Some(me) = self.me() else {
            return;
        };
        let blocked = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT DISTINCT l.to_task AS id FROM links l JOIN tasks t ON t.id = l.to_task \
                     WHERE l.kind = 'blocks' AND t.state NOT IN ('merged', 'done', 'discarded')",
                    [],
                )
            })
            .unwrap_or_default();
        for b in blocked {
            let id = b["id"].as_i64().unwrap_or(0);
            if !not_now(id) && me.unblocked_due(id) {
                let me = me.clone();
                let _ = std::thread::Builder::new()
                    .name(format!("flow-{id}"))
                    .spawn(move || me.unblocked_check(id));
            }
        }
    }
}
