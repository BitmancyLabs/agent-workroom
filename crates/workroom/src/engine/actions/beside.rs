//! Beside a step's agent: the project's own check of the same commit, while the agent reads the work
//! (`beside: [run_check]`).
//!
//! - **Only beside an agent that reads.** The step's agent changes nothing and the check runs on a copy of the commit, so
//!   both look at the same work and neither can spoil it for the other. The reader of the file refuses it anywhere else
//!   (`workflows/parse.rs`).
//! - **The item moves once, when both have ended.** The agent's word is kept in the wait for the check
//!   (`project_check.rs`), which is there already when the check ended first. So a restart, a pause, a Stop and work that
//!   changed meanwhile are what they are for every wait of that kind.
//! - **Which answer counts is fixed, and written in the docs.** A check that failed goes before the agent's word, and so
//!   does one that could not run: neither is hidden by an agent that approved. Where it passed, the agent's word leads.
//!   Whoever works on the item next is told both.
//! - **Each side ends alone.** A Stop of the agent's turn leaves the check running, and [`Engine::stop_check`] ends the
//!   check and leaves the agent at work.

use super::project_check::Look;
use super::*;
use crate::workflows::{BESIDE_CHECK, CHECK_WORDS};

/// Does the project's check run beside the step's agent?
pub(super) fn has_check(step: &Value) -> bool {
    step["beside"]
        .as_array()
        .is_some_and(|b| b.iter().any(|w| w == BESIDE_CHECK))
}

/// The words the step's agent may report: all of the step's, but for those the check beside it reports.
pub(super) fn agents_words(step: &Value) -> Vec<String> {
    let mut words = words_of(step);
    if has_check(step) {
        words.retain(|w| !CHECK_WORDS.contains(&w.as_str()));
    }
    words
}

/// Why a word the step's agent reported is none of its own.
pub(super) fn not_the_agents(step: &Value, word: &str) -> Option<String> {
    (has_check(step) && CHECK_WORDS.contains(&word)).then(|| {
        format!(
            "the outcome {word:?} is what the project's check says here, not the agent (it has {})",
            agents_words(step).join(", ")
        )
    })
}

/// What the agent is told of the check beside it.
pub(super) const TOLD: &str = "The project's check looks at this same commit beside you. What it says goes to whoever takes the item next, together with what you say: do not wait for it, and do not judge what only the check can show.";

impl Engine {
    /// What the turn that starts now keeps of the check beside it: which of the item's checks are an answer. Null for a
    /// step with none.
    pub(super) fn beside_begins(&self, at: &At, chain: &Chain) -> Value {
        if !has_check(&at.step) {
            return Value::Null;
        }
        let last = self.last_ended_check(at.task_id, "state != 'running'");
        // As for a step that only waits for the check (`act_run_check`).
        json!({"from": if chain.cause.by == "again" { last } else { 0 }, "after": last})
    }

    /// The step's agent begins, or stands in line to: start the check beside it, unless one has looked at this commit
    /// already or does now. One that cannot start is tried again when the agent has said its word, and what is wrong is
    /// said then.
    pub(super) fn beside_starts(self: &Arc<Self>, task_id: i64) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let beside = Flow::of(&task).0["running"]["beside"].clone();
        if !beside.is_object() || self.task_held(task_id).is_some() {
            return;
        }
        if let Look::Start(started) = self.check_says(&task, &beside) {
            if self.start_check(task_id, "workflow").is_ok() {
                self.flow_put(task_id, |f| {
                    if f["running"]["beside"].is_object() {
                        f["running"]["beside"]["started"] = started;
                    }
                });
            }
        }
    }

    /// The turn goes on after a restart: what a check that the restart cut left is no answer. One a person stopped is.
    pub(super) fn beside_kept(&self, task_id: i64) {
        if !self.check_is_beside(task_id) {
            return;
        }
        let last = self.last_cut_check(task_id);
        self.flow_put(task_id, |f| {
            let beside = &mut f["running"]["beside"];
            beside["after"] = json!(beside["after"].as_i64().unwrap_or(0).max(last));
            beside["started"] = Value::Null;
        });
    }

    /// The step's agent has said its word: the item waits for the check with it. Where the check has ended already, the
    /// end of this list of actions looks at once (`check_look_after_list`).
    pub(super) fn beside_waits(&self, at: &At, chain: &Chain, word: &str, about: Option<&str>) {
        let beside = &chain.beside;
        let after = beside["after"]
            .as_i64()
            .unwrap_or_else(|| self.last_ended_check(at.task_id, "state != 'running'"));
        self.flow_put(at.task_id, |f| {
            f["waiting"] = json!("");
            f["why"] = json!("");
            f["running"] = json!({"action": "run_check", "step": at.step_id(), "trigger": at.trigger, "since": now(),
                "from": beside["from"].as_i64().unwrap_or(0), "after": after, "started": beside["started"],
                "moves": chain.moves, "said": {"word": word, "about": about}});
        });
        self.flow_log(
            at,
            chain,
            "use_outcome",
            "waiting",
            &format!("the agent reported {word}; the item goes on once the project's check has ended too"),
            json!({"word": word, "from": "message", "about": about}),
        );
        self.flow_state(at.task_id);
    }

    /// Does a check run on the task that a person can end: here, not in the project's CI?
    pub(super) fn check_can_be_stopped(&self, task: &Value) -> bool {
        lock(&self.check_stops).contains_key(&task["id"].as_i64().unwrap_or(0))
            && self
                .row("projects", task["project_id"].as_i64().unwrap_or(0))
                .is_ok_and(|p| !check_ci::in_ci(&p))
    }

    /// End the check that runs on a task, at a person's word, and nothing else: its agent works on. It then says nothing
    /// of the work, as one that could not run.
    pub fn stop_check(&self, task_id: i64) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let Some(stop) = lock(&self.check_stops).get(&task_id).cloned() else {
            return Err(no(409, "no check runs on this task now"));
        };
        if !self.check_can_be_stopped(&task) {
            return Err(no(
                409,
                "this check runs in the project's CI, which Workroom cannot stop: stop it there",
            ));
        }
        self.rec("person", "check.stop", &subject(task_id), json!({}))
            .map_err(|e| no(500, e))?;
        stop.store(true, Ordering::SeqCst);
        Ok(json!({"ok": true}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checks_words_are_not_the_agents() {
        let mut step =
            json!({"outcomes": {"approve": "a", "changes": "b", "failed": "b", "not-run": "c"}});
        assert_eq!(agents_words(&step).len(), 4);
        assert_eq!(not_the_agents(&step, "failed"), None);
        step["beside"] = json!(["run_check"]);
        assert_eq!(agents_words(&step), ["approve", "changes"]);
        assert_eq!(not_the_agents(&step, "approve"), None);
        assert!(not_the_agents(&step, "failed")
            .is_some_and(|why| why.contains("(it has approve, changes)")));
    }
}
