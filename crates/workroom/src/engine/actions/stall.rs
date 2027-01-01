//! A step's time limit (`stall_after` and `on_stall`): an item that has stayed in such a step longer than it allows,
//! with nothing running, is moved by the workflow to the step's `on_stall`. It goes by the clock alone, never by
//! what an agent says of itself, so an item does not sit for days in a step nobody acts in: an agent's turn that
//! failed, a wait nobody answered, a flag nobody saw. A running turn or action is never cut: the time counts from
//! when the item came into the step, or from the end of its last turn when that is later.

use super::super::at_once::AtOnce;
use super::*;

/// When the item came into its step; when it was made, for one that has not moved since that was kept.
fn came_into_step(task: &Value) -> i64 {
    let ts = |key: &str| task[key].as_i64().filter(|t| *t > 0);
    ts("step_ts").or_else(|| ts("created_ts")).unwrap_or(0)
}

/// The step an item is in and its time limit in seconds, where that limit counts for the item now.
fn limit_of(task: &Value, parsed: &Value) -> Option<(Value, i64)> {
    let step = step_of(parsed, task["step"].as_str().unwrap_or(""))?;
    let secs = step["stall_secs"].as_i64().filter(|s| *s > 0)?;
    if step["final"] == json!(true) || step["on_stall"].as_str().unwrap_or("").is_empty() {
        return None;
    }
    let flow = Flow::of(task);
    // An item from outside that waits to be let in has run nothing of its step: it is the person's to let in. Nor
    // has one that starts once other tasks are finished. One that waits for room is done here, or has not begun.
    let counts = flow.waiting_for_person() != "held"
        && !flow.starts_after()
        && !task_facts::waits_for_room(task);
    counts.then(|| (step.clone(), secs))
}

impl Engine {
    /// Move each item that is due, as the clock (`now`) has it.
    pub(in crate::engine) fn stall_tick(self: &Arc<Self>, now: i64) {
        // Only items whose workflow version has a time limit at all: the file's own text says so.
        let ids: Vec<i64> = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT t.id AS id FROM seen_tasks t JOIN workflow_versions v ON v.sha = t.workflow_sha \
                     WHERE t.state NOT IN ('merged', 'done', 'discarded') AND v.parsed LIKE '%\"stall_secs\"%'",
                    [],
                )
            })
            .unwrap_or_default()
            .iter()
            .filter_map(|r| r["id"].as_i64())
            .collect();
        for id in ids {
            if self.stall_due(id, now, false).is_some() {
                self.stall_move(id, now);
            }
        }
    }

    /// The step an item is in and since when it counts, when it has stayed there longer than the step's
    /// `stall_after` with nothing running, no list of actions on it (`claimed`: but the caller's) and no move tried
    /// for this stay already.
    fn stall_due(&self, task_id: i64, now: i64, claimed: bool) -> Option<(Value, i64)> {
        // Its agent is done, and the workflow has not taken that up yet: what the agent said comes first, however far the
        // clock went on meanwhile (a computer that slept). Asked before the row is read, as what ends is in it then.
        if self.turn_to_follow(task_id) {
            return None;
        }
        let task = self.row("tasks", task_id).ok()?;
        if !Self::on_own_workflow(&task) || TaskState::is_closed(&task) {
            return None;
        }
        let parsed = self
            .version(task["workflow_sha"].as_str().unwrap_or(""))
            .ok()?;
        let (step, secs) = limit_of(&task, &parsed)?;
        let flow = Flow::of(&task);
        if (!claimed && lock(&self.flowing).contains(&task_id))
            || !matches!(self.running_session(task_id), Ok(None))
            || self.in_line(task_id)
        {
            return None;
        }
        // Waiting for one of the project's checks, which runs: something does run. It has a time limit of its own.
        let runs = if task_facts::is_quick(&flow.0["running"]) {
            self.quick_after_runs(task_id)
        } else {
            lock(&self.checking).contains_key(&task_id)
        };
        if flow.waits_for_check() && runs {
            return None;
        }
        // Its command waits for a place on this machine: that is no time the item took.
        if flow.waits_for_command() {
            return None;
        }
        // A paused project runs nothing, its workflow's moves included.
        let paused = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .is_ok_and(|p| p["paused_ts"].as_i64().unwrap_or(0) > 0);
        if paused {
            return None;
        }
        let since = self.stall_since(task_id, &task);
        if flow.0["stall_tried"] == json!(since) || now - since < secs {
            return None;
        }
        // The person finished it: it goes nowhere else while its work is on its way in. The next look asks again.
        if self.is_finishing(task_id) {
            return None;
        }
        Some((step, since))
    }

    /// When an item at rest goes on without anybody, as its step has a time limit (`later.rs`): from the rows read with
    /// it, so nothing is asked for each.
    pub(in crate::engine) fn moves_on_at(&self, task: &Value, rows: &AtOnce) -> Option<i64> {
        let id = task["id"].as_i64()?;
        let finishing = ["waits", "going", "combines"]
            .iter()
            .any(|s| rows.finish(id)["state"] == *s)
            || rows.online(id) == pull_stands::Stands::Waits;
        if !Self::on_own_workflow(task) || rows.is_busy(id) || rows.is_paused(task) || finishing {
            return None;
        }
        let sha = task["workflow_sha"].as_str().unwrap_or("").to_string();
        let mut versions = rows.versions.borrow_mut();
        let parsed = versions
            .entry(sha.clone())
            .or_insert_with(|| self.version(&sha).ok());
        let (_, secs) = limit_of(task, parsed.as_ref()?)?;
        let since = came_into_step(task).max(rows.last_turn_ts(id));
        (Flow::of(task).0["stall_tried"] != json!(since)).then_some(since + secs)
    }

    /// When the item's time in its step counts from: when it came into the step (when it was made, for one that
    /// has not moved since that was kept), or the end of its last turn when that is later.
    fn stall_since(&self, task_id: i64, task: &Value) -> i64 {
        let turned = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT COALESCE(MAX(t.ended_ts), 0) AS ended FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE s.task_id = ?1",
                    params![task_id],
                )
            })
            .ok()
            .flatten()
            .and_then(|r| r["ended"].as_i64())
            .unwrap_or(0);
        came_into_step(task).max(turned)
    }

    /// Move one item to its step's `on_stall`, then run that step's `enter` list, as a move of the workflow's own:
    /// in the record first, counted against the step's `max_visits`. When the move cannot be made, the item waits
    /// for the person with why, and this stay is not tried again.
    fn stall_move(self: &Arc<Self>, task_id: i64, now: i64) {
        let Some(claim) = self.flow_try_claim(task_id) else {
            return;
        };
        // Again, now that nothing else can act on the item.
        let Some((step, since)) = self.stall_due(task_id, now, true) else {
            return;
        };
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let (workflow, sha) = (text("workflow"), text("workflow_sha"));
        let Ok(parsed) = self.version(&sha) else {
            return;
        };
        let to = step["on_stall"].as_str().unwrap_or("").to_string();
        let after = step["stall_after"].as_str().unwrap_or("").to_string();
        let at = At {
            task_id,
            actor: actor_of(&self.org_of_task(task_id), &workflow),
            workflow,
            sha,
            parsed,
            step,
            trigger: "stall_after".into(),
        };
        self.flow_put(task_id, |f| {
            f["stall_tried"] = json!(since);
            between::acts(f, &at.trigger);
        });
        // What the last turn came to, if any: an agent that failed and a machine that did read differently.
        let last = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT t.state AS state, t.id AS id FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE s.task_id = ?1 ORDER BY t.id DESC LIMIT 1",
                    params![task_id],
                )
            })
            .ok()
            .flatten()
            .unwrap_or(Value::Null);
        self.note(
            task_id,
            &at.actor,
            "workflow.stalled",
            json!({"step": at.step_id(), "to": to, "stall_after": after, "since": since, "now": now,
                "waiting": Flow::of(&task).waiting_for_person(), "last_turn": last["id"], "last_turn_state": last["state"],
                "workflow": at.workflow, "workflow_sha": at.sha, "principal": "clock"}),
        );
        let mut chain = Chain::new(Cause::event("clock".into(), "stall_after"));
        match self.flow_enter(&at, &to, "", &mut chain) {
            Ok(true) => {
                let said = format!(
                    "The item stayed in {} for {after} with nothing running, the most its step allows, so the workflow moved it to {}.",
                    at.step_name(),
                    at.name_of(&to)
                );
                self.tell(task_id, 0, &said);
                chain.came = Some(format!(
                    "The item came to the step {:?} from {:?} because it stayed there {after} with nothing running.",
                    at.name_of(&to),
                    at.step_name()
                ));
                self.flow_go_with(claim, "enter", chain);
            }
            // The step it is to go to is full: it goes there by itself.
            Ok(false) => self.flow_done(claim),
            Err(why) => self.flow_flag(&at, &mut chain, &why),
        }
    }
}
