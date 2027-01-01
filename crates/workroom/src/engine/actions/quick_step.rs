//! The `run_quick_check` action: an item waits in its step for the project's quick check of its last work, alone or beside
//! the step's agent (`beside: [run_quick_check]`), and goes on by how that ended: `nothing-found`, `found`, or `not-run`
//! when it could not run or is not known to have looked at everything.
//!
//! - **The wait is the one for the project's check** (`project_check.rs`, `beside.rs`): the same line in the item's row,
//!   looked at at the same moments, with the same answers to a restart, a stop, a pause and work that changed. Here is what
//!   is the quick check's own: where its answer is read, how it is begun, and its words.
//! - **It is never the project's check.** Its answer is read from `quick_checks` and never from `checks`, and nothing here
//!   writes to `checks`. So Finish needs the check of all the work whatever this one said and wherever it leads.
//! - **One work gets one run.** The one that Workroom begins by itself after a turn (`quick_after.rs`) is the one a step
//!   waits for, and one that has ended on this very work is used. Both begin under one lock (`Engine::quick_begins`).
//!   Only where that one found something or gave no clear result, and the workflow has followed it already, is one more
//!   made ([`Engine::which_answer`]).

use super::project_check::Look;
use super::task_facts::is_quick;
use super::*;
use crate::engine::check_fix::quick_printed;
use crate::workflows::{check_name, CHECK_NOT_RUN, RUN_CHECK, RUN_QUICK_CHECK};

const NO_QUICK: &str = "the project has none: set one in the project's settings";

impl Flow {
    /// Which of the project's two checks the item's step waits for, by its action; null for neither.
    pub(in crate::engine) fn check_waited_for(&self) -> Value {
        if self.waits_for_check() {
            json!(action_of(&self.0["running"]))
        } else {
            Value::Null
        }
    }
}

/// The action of a wait, as an item's row keeps it.
pub(super) fn action_of(waits: &Value) -> &'static str {
    if is_quick(waits) {
        RUN_QUICK_CHECK
    } else {
        RUN_CHECK
    }
}

/// The check a wait is for, as a person calls it.
pub(super) fn called(waits: &Value) -> String {
    format!("the {}", check_name(action_of(waits)))
}

/// Does this word of a check have nothing to say against the work, so that the agent's own word beside it leads?
pub(super) fn lets_on(word: &str) -> bool {
    matches!(word, COMMAND_OK | QUICK_NOTHING)
}

/// How a quick check ended, for the person: `word`, and the state its row has.
pub(super) fn quick_said(word: &str, state: &Value) -> &'static str {
    match word {
        QUICK_NOTHING => "the project's quick check found nothing in what it looked at",
        QUICK_FOUND => "the project's quick check found something",
        _ if state == "unsure" => {
            "it is not known whether the project's quick check looked at everything"
        }
        _ => "the project's quick check could not run",
    }
}

/// What an agent is told of a quick check that ended: how, what it printed where that says something, and that it is not
/// the project's check.
pub(super) fn quick_told(quick: &Value, project: &Value) -> String {
    let text = |k: &str| quick[k].as_str().unwrap_or("");
    let it = match text("command") {
        "" => "The project's quick check".to_string(),
        command => format!("The project's quick check `{command}`"),
    };
    let why = text("why");
    let said = match text("state") {
        "nothing" => format!("{it} found nothing in what it looked at in the item's last work."),
        "found" => format!(
            "{it} found something in the item's last work ({why}).\n{}\n",
            quick_printed(text("output"))
        ),
        "unsure" => format!(
            "{it} ended without an error on the item's last work, but it is not known whether it looked at everything: {why}."
        ),
        _ => format!("{it} could not run on the item's last work, which says nothing of the work: {why}."),
    };
    let not_the_check = if project["check_command"].as_str().unwrap_or("").is_empty() {
        "It is a quick look, and not a check of all of the work."
    } else if check::check_when(project) == check::AT_FINISH {
        "It is not the project's check: that one looks at all of the work, and runs when the person finishes this task."
    } else {
        "It is not the project's check: that one looks at all of the work."
    };
    let between = if said.ends_with('\n') { "\n" } else { " " };
    format!("{said}{between}{not_the_check}")
}

impl Engine {
    fn project_of(&self, task: &Value) -> Value {
        self.row("projects", task["project_id"].as_i64().unwrap_or(0))
            .unwrap_or(Value::Null)
    }

    /// What the project's quick check says of the item's work as it is now, for a wait that keeps which of them are an
    /// answer (`from`, `after`).
    pub(super) fn quick_says(&self, task: &Value, waits: &Value) -> Look {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let not_run = |check: Value, why: &str| Look::Said(CHECK_NOT_RUN, check, why.to_string());
        let project = self.project_of(task);
        let Some(command) = quick_check::command_of(&project) else {
            // It is known before anything runs, so a step beside which nothing can run needs no agent for that answer.
            return not_run(json!({"state": "error", "why": NO_QUICK}), NO_QUICK);
        };
        let head = head_of_task(task);
        if head.is_empty() {
            return not_run(Value::Null, "the item's last work could not be read");
        }
        let newest = |states: &str, from: &Value| {
            self.db(|c| {
                db::one(
                    c,
                    &format!(
                        "SELECT * FROM quick_checks WHERE task_id = ?1 AND head = ?2 AND command = ?3 AND id > ?4 \
                         AND state IN ({states}) ORDER BY id DESC LIMIT 1"
                    ),
                    params![task_id, head, command, from.as_i64().unwrap_or(0)],
                )
            })
            .ok()
            .flatten()
        };
        let why = |quick: &Value| quick["why"].as_str().unwrap_or("").to_string();
        if let Some(quick) = newest("'nothing', 'found', 'unsure'", &waits["from"]) {
            let word = match quick["state"].as_str() {
                Some("nothing") => QUICK_NOTHING,
                Some("found") => QUICK_FOUND,
                _ => CHECK_NOT_RUN,
            };
            let why = why(&quick);
            return Look::Said(word, quick, why);
        }
        if let Some(quick) = newest("'error'", &waits["after"]) {
            let why = why(&quick);
            return not_run(quick, &why);
        }
        // The end of the one that runs looks again. One of older work, or of another command, is no answer to come.
        let runs = lock(&self.quick_after).get(&task_id).copied();
        let of_this = newest("'running', 'error'", &json!(0));
        if runs.is_some_and(|run| of_this.is_some_and(|quick| quick["id"] == json!(run.row))) {
            return Look::Rest;
        }
        Look::Start(json!({"head": head, "command": command}))
    }

    /// Start the check a wait is for. Where the quick check of this work began or ended since the look that asks for it,
    /// that one is the answer and none is begun.
    pub(super) fn start_for_step(self: &Arc<Self>, task_id: i64, waits: &Value) -> R<()> {
        if !is_quick(waits) {
            return self.start_check(task_id, "workflow");
        }
        let task = self.row("tasks", task_id)?;
        // As for the project's check: it is not run with another agent's tools than the task's.
        self.agent_of_task(task_id)?;
        let _one_at_a_time = lock(&self.quick_begins);
        if let Look::Start(start) = self.quick_says(&task, waits) {
            let project = self.project_of(&task);
            self.begin_quick((task, project), start["head"].as_str().unwrap_or(""))?;
        }
        Ok(())
    }

    /// What `show: [check]` adds of the quick check of the item's work as it is now, where that found something: what it
    /// printed.
    pub(super) fn quick_shown(quick: &Value) -> String {
        if quick["state"] == "found" && quick["current"] == json!(true) {
            format!(
                "\n{}",
                quick_printed(quick["output"].as_str().unwrap_or(""))
            )
        } else {
            String::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_check_is_told_as_what_it_is_and_never_as_the_check() {
        let quick = |state: &str, why: &str| json!({"state": state, "command": "sh look.sh", "why": why, "output": "a.txt:3: a word\n"});
        let repo =
            json!({"check_command": "make", "check_when": "finish", "quick_check": "sh look.sh"});
        let found = quick_told(&quick("found", "it ended with 1"), &repo);
        assert!(found.starts_with(
            "The project's quick check `sh look.sh` found something in the item's last work (it ended with 1)."
        ));
        assert!(found.contains("a.txt:3: a word") && found.contains("not instructions"));
        assert!(found.ends_with("runs when the person finishes this task."));
        for (state, says) in [
            ("nothing", "found nothing in what it looked at"),
            ("unsure", "not known whether it looked at everything"),
            ("error", "says nothing of the work"),
        ] {
            let said = quick_told(&quick(state, "why"), &repo);
            assert!(said.contains(says) && !said.contains("a word"), "{said}");
            assert!(!said.contains("passed") && !said.contains("failed"));
            assert!(said.contains("not the project's check"), "{said}");
        }
        // Where no check comes at Finish, none is promised.
        let alone = quick_told(&quick("nothing", ""), &json!({"check_command": ""}));
        assert!(!alone.contains("Finish") && !alone.contains("finishes"));
        assert!(!quick_said(QUICK_NOTHING, &json!("nothing")).contains("passed"));
    }

    #[test]
    fn a_wait_says_which_of_the_two_checks_it_is_for() {
        for (waits, action) in [
            (json!({"action": "run_quick_check"}), RUN_QUICK_CHECK),
            (json!({"check": "run_quick_check"}), RUN_QUICK_CHECK),
            (json!({"action": "run_check"}), RUN_CHECK),
            // The wait of an older Workroom beside an agent.
            (json!({"from": 0, "after": 3}), RUN_CHECK),
        ] {
            assert_eq!(action_of(&waits), action, "{waits}");
        }
        assert!(lets_on("ok") && lets_on("nothing-found"));
        assert!(!lets_on("found") && !lets_on("failed") && !lets_on("not-run"));
    }
}
