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
//! - **A word can settle it before that, where the step says which** (`stop_rest_on`). Whichever of the two says one of
//!   these words, the other is stopped and not waited for: a check that failed ends the agent's turn (or keeps it from
//!   starting), and an agent that wants changes ends the check. What was stopped says nothing of the work, and whoever
//!   works on the item next is told so.
//! - **Each side ends alone.** A Stop of the agent's turn leaves the check running, and [`Engine::stop_check`] ends the
//!   check and leaves the agent at work.
//!
//! The project's quick check runs beside an agent in the same way (`beside: [run_quick_check]`), with words of its own
//! (`quick_step.rs`).

use super::project_check::Look;
use super::quick_step::{action_of, called};
use super::*;
use crate::workflows::{check_name, check_words, CHECK_ACTIONS, RUN_QUICK_CHECK};
use task_facts::is_quick;

/// Which of the project's checks runs beside the step's agent, by its action.
pub(super) fn check_of(step: &Value) -> Option<&'static str> {
    let beside = step["beside"].as_array()?;
    CHECK_ACTIONS
        .into_iter()
        .find(|check| beside.iter().any(|w| w == check))
}

/// The words the step's agent may report: all of the step's, but for those the check beside it reports.
pub(super) fn agents_words(step: &Value) -> Vec<String> {
    let mut words = words_of(step);
    if let Some(check) = check_of(step) {
        words.retain(|w| !check_words(check).contains(&w.as_str()));
    }
    words
}

/// Why a word the step's agent reported is none of its own.
pub(super) fn not_the_agents(step: &Value, word: &str) -> Option<String> {
    let check = check_of(step).filter(|check| check_words(check).contains(&word))?;
    Some(format!(
        "the outcome {word:?} is what the {} says here, not the agent (it has {})",
        check_name(check),
        agents_words(step).join(", ")
    ))
}

/// Does this word, from the check or from the agent, settle at once where the item goes from the step?
fn settles(step: &Value, word: &str) -> bool {
    step["stop_rest_on"]
        .as_array()
        .is_some_and(|words| words.iter().any(|w| w == word))
}

/// How the outcome of a turn begins that the check beside it ended (`ended_early.rs`).
pub(in crate::engine) const ENDED_EARLY: &str = "ended early: ";

/// What the check beside the agent says, as words that follow its name.
fn check_says_it(word: &str) -> &'static str {
    match word {
        COMMAND_FAILED => "had failed already",
        QUICK_FOUND => "had found something already",
        // It could not run, or it is not known whether it passed.
        _ => "gave no result",
    }
}

/// What the agent is told of the check beside it.
pub(super) fn told(check: &str) -> String {
    format!("The {} looks at this same commit beside you. What it says goes to whoever takes the item next, together with what you say: do not wait for it, and do not judge what only the check can show.", check_name(check))
}

impl Engine {
    /// What the turn that starts now keeps of the check beside it: which of the item's checks are an answer. Null for a
    /// step with none.
    pub(super) fn beside_begins(&self, at: &At, chain: &Chain) -> Value {
        let Some(check) = check_of(&at.step) else {
            return Value::Null;
        };
        // As for a step that only waits for the check (`act_run_check`).
        let mut beside = self.which_answer(at.task_id, check == RUN_QUICK_CHECK, chain);
        beside["check"] = json!(check);
        beside["moves"] = json!(chain.moves);
        beside["stop_rest_on"] = at.step["stop_rest_on"].clone();
        beside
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
            if self.start_for_step(task_id, &beside).is_ok() {
                self.says_once_more(task_id, &beside, &started);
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
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let last = self.last_cut_check(task_id, &Flow::of(&task).0["running"]["beside"]);
        self.flow_put(task_id, |f| {
            let beside = &mut f["running"]["beside"];
            beside["after"] = json!(beside["after"].as_i64().unwrap_or(0).max(last));
            beside["started"] = Value::Null;
        });
    }

    /// Whether the check beside the item's agent settles where the item goes, while that agent is at work: which check
    /// it was and how it ended, as words that follow "The".
    pub(in crate::engine) fn settled_by_check(&self, task_id: i64) -> Option<String> {
        let task = self.row("tasks", task_id).ok()?;
        let running = Flow::of(&task).0["running"].clone();
        let beside = &running["beside"];
        if running["action"] != "start_agent"
            || running["step"] != task["step"]
            || beside["stop_rest_on"].is_null()
            || TaskState::is_closed(&task)
            || !Self::on_own_workflow(&task)
            || self.task_held(task_id).is_some()
        {
            return None;
        }
        match self.check_says(&task, beside) {
            Look::Said(word, _, _) if settles(beside, word) => Some(format!(
                "{} {}",
                check_name(action_of(beside)),
                check_says_it(word)
            )),
            _ => None,
        }
    }

    /// The step's agent says no word (`ran`: what was kept of its turn), as the check settled where the item goes: the
    /// item follows the check once the caller lets it go.
    pub(super) fn beside_cut(&self, task_id: i64, ran: &Value) {
        let beside = &ran["beside"];
        self.flow_put(task_id, |f| {
            f["waiting"] = json!("");
            f["why"] = json!("");
            f["running"] = json!({"action": action_of(beside), "step": ran["step"], "trigger": "turn_end", "since": now(),
                "from": beside["from"], "after": beside["after"], "started": beside["started"],
                "once_more": beside["once_more"], "moves": beside["moves"], "cut": true});
        });
        self.flow_state(task_id);
    }

    /// The same for an agent that waited in line and leaves it.
    pub(in crate::engine) fn beside_never_began(&self, task_id: i64) {
        if let Ok(task) = self.row("tasks", task_id) {
            self.beside_cut(task_id, &Flow::of(&task).0["running"]);
        }
    }

    /// Whether a check that has looked at this commit before the step's agent begins settles where the item goes: the
    /// agent is not started then, and the end of this list of actions follows the check. Where a person wrote to the
    /// item, the agent is to read that.
    pub(super) fn beside_needs_no_agent(&self, at: &At, chain: &Chain, task: &Value) -> bool {
        if at.step["stop_rest_on"].is_null()
            || chain.comment.is_some()
            || self.said_before_waits(at.task_id)
            || !matches!(self.running_session(at.task_id), Ok(None))
        {
            return false;
        }
        let beside = self.beside_begins(at, chain);
        let word = match self.check_says(task, &beside) {
            Look::Said(word, check, _) if check.is_object() && settles(&at.step, word) => word,
            _ => return false,
        };
        self.beside_cut(at.task_id, &json!({"step": at.step_id(), "beside": beside}));
        self.flow_log(
            at,
            chain,
            "start_agent",
            "not needed",
            &format!(
                "{} of this commit {}, so its agent is not started",
                called(&beside),
                check_says_it(word)
            ),
            json!({"word": word}),
        );
        // A person who chose this step meant "look again": they are told why nothing was looked at, and what helps. Not
        // where the workflow led here since, nor where the check passed.
        if chain.cause.principal == "person" && chain.moves == 0 && word != COMMAND_OK {
            let said = if word == COMMAND_FAILED {
                "failed"
            } else {
                "gave no result"
            };
            let text = format!("The project's check {said} on this version before, so this step's agent was not started. If that was not the work's doing, run the check again (Run the check), then choose this again.");
            // `warn`: a line of its own in the conversation, not folded away with the notes around it.
            self.emit(at.task_id, 0, "note", json!({"text": text, "warn": true}));
        }
        true
    }

    /// Whether the word the step's agent reported settles where the item goes though the check beside it has not ended:
    /// that check is then stopped, and the next agent told that it says nothing. Where the check has ended, the two are
    /// put together as ever.
    pub(super) fn beside_word_settles(&self, at: &At, chain: &mut Chain, word: &str) -> bool {
        if !settles(&at.step, word) {
            return false;
        }
        let Ok(task) = self.row("tasks", at.task_id) else {
            return false;
        };
        if matches!(self.check_says(&task, &chain.beside), Look::Said(..)) {
            return false;
        }
        if is_quick(&chain.beside) {
            self.happened(
                "workroom",
                "check.stop",
                &subject(at.task_id),
                json!({"quick": true, "word": word}),
            );
            self.drop_quick_because(
                at.task_id,
                "the step's agent had already said where the item goes",
            );
        } else {
            self.check_not_needed(&task, word);
        }
        chain.command = Some(format!(
            "The {} had not ended when the agent of the step {:?} reported `{word}`, and was not waited for: what it says of this commit is not known.",
            check_name(action_of(&chain.beside)),
            at.step_name()
        ));
        chain.told_check = true;
        true
    }

    /// Stop the check that runs on the item, and drop one that waits behind it. One the person asked for goes on.
    fn check_not_needed(&self, task: &Value, word: &str) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        if let Some(next) = lock(&self.checking).get_mut(&task_id) {
            next.take_if(|next| next.actor != "person");
        }
        // The way to stop it before whose it is: the check of a person's that begins in between is then seen as theirs.
        let Some(stop) = lock(&self.check_stops).get(&task_id).cloned() else {
            return;
        };
        let last = self.last_check(task_id);
        if last["state"] != "running" || last["by"] == "person" {
            return;
        }
        self.happened(
            "workroom",
            "check.stop",
            &subject(task_id),
            json!({"check": last["id"], "word": word}),
        );
        stop.not_needed();
    }

    /// The step's agent has said its word: the item waits for the check with it. Where the check has ended already, the
    /// end of this list of actions looks at once (`check_look_after_list`).
    pub(super) fn beside_waits(&self, at: &At, chain: &Chain, word: &str, about: Option<&str>) {
        let beside = &chain.beside;
        let after = beside["after"].as_i64().unwrap_or_else(|| {
            let quick = check_of(&at.step) == Some(RUN_QUICK_CHECK);
            self.last_ended_check(at.task_id, quick, "state != 'running'")
        });
        let action = check_of(&at.step).unwrap_or(action_of(beside));
        self.flow_put(at.task_id, |f| {
            f["waiting"] = json!("");
            f["why"] = json!("");
            f["running"] = json!({"action": action, "step": at.step_id(), "trigger": at.trigger, "since": now(),
                "from": beside["from"].as_i64().unwrap_or(0), "after": after, "started": beside["started"],
                "once_more": beside["once_more"], "moves": chain.moves, "said": {"word": word, "about": about}});
        });
        self.flow_log(
            at,
            chain,
            "use_outcome",
            "waiting",
            &format!(
                "the agent reported {word}; the item goes on once {} has ended too",
                called(&json!({ "action": action }))
            ),
            json!({"word": word, "from": "message", "about": about}),
        );
        self.flow_state(at.task_id);
    }

    /// End the check that runs on a task, at a person's word, and nothing else: its agent works on. It then says nothing
    /// of the work, as one that could not run.
    pub fn stop_check(&self, task_id: i64) -> R<Value> {
        self.row("tasks", task_id)?;
        if self.quick_for_a_step(task_id).is_some() {
            self.rec(
                "person",
                "check.stop",
                &subject(task_id),
                json!({"quick": true}),
            )
            .map_err(|e| no(500, e))?;
            self.stop_quick_by_person(task_id);
            return Ok(json!({"ok": true}));
        }
        let Some(stop) = lock(&self.check_stops).get(&task_id).cloned() else {
            return Err(no(409, "no check runs on this task now"));
        };
        self.rec("person", "check.stop", &subject(task_id), json!({}))
            .map_err(|e| no(500, e))?;
        stop.by_a_person();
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
        assert!(!settles(&step, "failed"));
        step["stop_rest_on"] = json!(["failed"]);
        assert!(settles(&step, "failed") && !settles(&step, "changes"));
        assert!(not_the_agents(&step, "failed")
            .is_some_and(|why| why.contains("(it has approve, changes)")));
        // The quick check has words of its own, and `failed` is not among them.
        let quick = json!({"beside": ["run_quick_check"],
            "outcomes": {"approve": "a", "failed": "b", "found": "b", "not-run": "c"}});
        assert_eq!(agents_words(&quick), ["approve", "failed"]);
        assert!(not_the_agents(&quick, "found")
            .is_some_and(|why| why.contains("what the project's quick check says here")));
    }
}
