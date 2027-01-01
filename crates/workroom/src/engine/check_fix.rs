//! What follows a failed check: which tests failed, read from its output, and the failure sent back to the agent.
//!
//! The project's check (`check.rs`) runs after each turn that committed work. When it fails, the person should not be
//! the one who carries the output back to the agent. So Workroom sends it itself: the command, how it ended, the
//! tests it names as failed and the end of what it printed, as a turn of Workroom's own. The agent fixes the work and
//! ends its turn, and the check runs again on the new commit. It goes on up to the project's number of rounds in a row
//! (`check_fix`, 2 when it says nothing, 0 for never). A message of the person's starts the count again.
//!
//! The tests are found by the words test programs print for a failure: cargo's `test NAME ... FAILED`, pytest's
//! `FAILED NAME`, Go's `--- FAIL: NAME`, Jest and Vitest's `✕`/`×` and `FAIL FILE`, TAP's `not ok`, RSpec's
//! `rspec FILE`, and compiler errors (`error[E0425]: ...`, `error: ...`) when no test is named. A program that says
//! it another way gets no names, and the end of its output still goes to the agent.
//!
//! What a check may use besides its files (`check_needs`), each only when the person turns it on: `nested`, sandboxes
//! of its own (tests that start bubblewrap or a container), and `browsers`, the Playwright browsers of this machine,
//! read-only. The check still has no network and no sign-in.
//!
//! The file keeps the project's settings and the reading of them; the rest is in files by subject:
//! `output.rs` what a test program printed, `words.rs` what Workroom sends or tells of a check and its runs,
//! `browsers.rs` this machine's browsers, `own_runs.rs` an agent's own runs, `after_failed.rs` what follows
//! a failed check.

mod after_failed;
mod browsers;
mod output;
mod own_runs;
mod words;

use super::*;
pub(super) use browsers::BrowserParts;
pub(super) use output::{
    failures, failures_list, failures_words, fenced_end, names_a_test, says_failure, seen_block,
    told_end, MAX_SEEN,
};
pub(super) use words::{
    check_instructions, check_tool, end_told, long_asked, online_told, quick_printed, sent_a_check,
    Which, ONLINE_OPENING, RUN_CHECK_OUTPUT,
};
#[cfg_attr(not(test), allow(unused_imports))]
pub(super) use words::{fix_prompt, quick_prompt, FIX_OPENING};

/// Rounds in a row Workroom sends a failed check back to the agent when the project says nothing.
pub(super) const DEFAULT_FIX_ROUNDS: i64 = 2;

/// The most rounds a project may ask for.
pub(super) const MAX_FIX_ROUNDS: i64 = 5;

/// What a project may let its check use, by the word kept in `check_needs`.
pub(super) const CHECK_NEEDS: [&str; 2] = ["nested", "browsers"];

/// Why a task whose check failed at Finish leaves the line of finished work.
pub(super) const DID_NOT_PASS: &str = "its check did not pass";

/// The same for one that its agent had combined with newer work there.
pub(super) const COMBINED_DID_NOT_PASS: &str = "combined, but its check did not pass then";

/// A project's rounds: what its row says, [`DEFAULT_FIX_ROUNDS`] when it says nothing.
pub(super) fn fix_rounds(project: &Value) -> i64 {
    match project["check_fix"].as_str().map(str::trim) {
        None | Some("") => DEFAULT_FIX_ROUNDS,
        Some(n) => n
            .parse::<i64>()
            .unwrap_or(DEFAULT_FIX_ROUNDS)
            .clamp(0, MAX_FIX_ROUNDS),
    }
}

/// What a project lets its check use, of [`CHECK_NEEDS`].
pub(super) fn check_needs(project: &Value) -> Vec<&'static str> {
    let said = project["check_needs"].as_str().unwrap_or("");
    CHECK_NEEDS
        .iter()
        .copied()
        .filter(|n| said.split(',').any(|w| w.trim() == *n))
        .collect()
}

/// What [`Engine::check_extras`] reads: the rounds, what the check may use, where it runs (`check_ci`) and what its CI
/// does about a failure (`check_ci_again`); `None` for what was not sent.
pub(super) type CheckExtras = (Option<i64>, Option<String>, Option<String>, Option<String>);

impl Engine {
    /// Nothing is cleared under an agent that works: when its work copy was too big for a run, it is told what is big,
    /// and deletes that itself. Said in the run's end, so the agent reads it in the answer to run_check and in that to
    /// wait_for alike.
    pub(super) fn say_what_is_big(
        &self,
        task_id: i64,
        end: &mut check::CheckEnd,
        (repo, work): (&Path, &Path),
    ) {
        if end.state != "error" || !crate::copy_size::too_big(&end.why) {
            return;
        }
        let task = self.row("tasks", task_id).unwrap_or(Value::Null);
        let tree = worktree::made_again::Tree {
            worktree: repo,
            copy: Some(work),
        };
        end.why = format!(
            "your work copy is too big for the check's sandbox: {} Workroom deleted nothing, as your turn is still \
             running. Delete what you do not need there yourself, the caches first, then run it again",
            self.big_words(&task, tree)
        );
    }

    /// The rounds, what the check may use, where it runs and what its CI does about a failure, when the person sends
    /// them with the check (`set_check_command`). Checked before anything is changed; `None` for what was not sent.
    pub(super) fn check_extras(body: &Value) -> R<CheckExtras> {
        let rounds = match &body["fix_rounds"] {
            Value::Null => None,
            v => match v.as_i64() {
                Some(n) if (0..=MAX_FIX_ROUNDS).contains(&n) => Some(n),
                _ => {
                    return Err(no(
                        400,
                        format!("fix_rounds is a number from 0 (never) to {MAX_FIX_ROUNDS}"),
                    ))
                }
            },
        };
        let needs = match &body["needs"] {
            Value::Null => None,
            Value::Array(list) => {
                let mut words = Vec::new();
                for w in list {
                    match w.as_str() {
                        Some(w) if CHECK_NEEDS.contains(&w) => {
                            if !words.contains(&w) {
                                words.push(w)
                            }
                        }
                        _ => {
                            return Err(no(
                                400,
                                format!("needs lists some of {}", CHECK_NEEDS.join(", ")),
                            ))
                        }
                    }
                }
                // Kept in the order of CHECK_NEEDS, so the same choice is the same text.
                Some(
                    CHECK_NEEDS
                        .iter()
                        .filter(|n| words.contains(n))
                        .copied()
                        .collect::<Vec<_>>()
                        .join(","),
                )
            }
            _ => return Err(no(400, "needs is a list")),
        };
        let ci = match &body["in_ci"] {
            Value::Null => None,
            Value::Bool(true) => Some("github".to_string()),
            Value::Bool(false) => Some(String::new()),
            _ => {
                return Err(no(
                    400,
                    "in_ci is true (the project's CI on GitHub runs the check) or false",
                ))
            }
        };
        // Whether the project's CI runs what failed once more before the check counts as failed (`check_ci.rs`).
        let again = match &body["ci_again"] {
            Value::Null => None,
            Value::Bool(true) => Some("once".to_string()),
            Value::Bool(false) => Some(String::new()),
            _ => {
                return Err(no(
                    400,
                    "ci_again is true (the project's CI runs what failed once more before the check counts as failed) or false",
                ))
            }
        };
        Ok((rounds, needs, ci, again))
    }

    /// Save what [`Engine::check_extras`] read, each only when it changed, and record it.
    pub(super) fn set_check_extras(
        &self,
        project: &Value,
        (rounds, needs, ci, again): CheckExtras,
    ) -> R<()> {
        let project_id = project["id"].as_i64().unwrap_or(0);
        let rounds = rounds
            .filter(|n| {
                *n != fix_rounds(project) || project["check_fix"].as_str().unwrap_or("").is_empty()
            })
            .map(|n| n.to_string())
            .filter(|n| project["check_fix"].as_str() != Some(n.as_str()));
        let needs = needs.filter(|n| project["check_needs"].as_str().unwrap_or("") != n);
        let ci = ci.filter(|c| project["check_ci"].as_str().unwrap_or("") != c);
        let again = again.filter(|a| project["check_ci_again"].as_str().unwrap_or("") != a);
        if let Some(rounds) = rounds {
            self.save_project_word(project_id, "check_fix", &rounds)?;
            self.happened(
                "person",
                "project.check_fix",
                &format!("project/{project_id}"),
                json!({"project": project_id, "rounds": rounds}),
            );
        }
        if let Some(needs) = needs {
            self.save_project_word(project_id, "check_needs", &needs)?;
            self.happened(
                "person",
                "project.check_needs",
                &format!("project/{project_id}"),
                json!({"project": project_id, "needs": if needs.is_empty() { "nothing more".to_string() } else { needs.clone() }}),
            );
        }
        if ci.is_some() || again.is_some() {
            // One line of the record for where the check runs, with what its CI does about a failure.
            let was = |column: &str| project[column].as_str().unwrap_or("").to_string();
            if let Some(ci) = &ci {
                self.save_project_word(project_id, "check_ci", ci)?;
            }
            if let Some(again) = &again {
                self.save_project_word(project_id, "check_ci_again", again)?;
            }
            let again_sent = again.is_some();
            let place = match (
                ci.unwrap_or_else(|| was("check_ci")).as_str(),
                again.unwrap_or_else(|| was("check_ci_again")).as_str(),
            ) {
                ("", _) => "this machine",
                (_, "") if again_sent => "the project's CI on GitHub, with nothing run once more",
                (_, "") => "the project's CI on GitHub",
                _ => "the project's CI on GitHub, which runs what failed once more before the check counts as failed",
            };
            self.happened(
                "person",
                "project.check_ci",
                &format!("project/{project_id}"),
                json!({"project": project_id, "where": place}),
            );
        }
        Ok(())
    }

    /// One of the project's check columns of this module, written.
    fn save_project_word(&self, project_id: i64, column: &str, value: &str) -> R<()> {
        let word = match column {
            "check_fix" => "check_fix = ?1",
            "check_ci" => "check_ci = ?1",
            // Turned off, no refusal is shown any more, and each sign-in's `{}` stays: the person was told (`ci_ask_went`).
            "check_ci_again" => {
                "check_ci_again = ?1, check_ci_refused = CASE WHEN ?1 = '' AND check_ci_refused != '' \
                THEN (SELECT json_group_object(key, json('{}')) FROM json_each(check_ci_refused)) \
                ELSE check_ci_refused END"
            }
            _ => "check_needs = ?1",
        };
        let sql = project_folder::set(word, 2);
        self.db(|c| db::exec(c, &sql, params![value, project_id]))?;
        self.emit(0, 0, "state", json!({"project": project_id}));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounds_and_needs_are_read_with_their_defaults() {
        assert_eq!(fix_rounds(&json!({})), DEFAULT_FIX_ROUNDS);
        assert_eq!(fix_rounds(&json!({"check_fix": "0"})), 0);
        assert_eq!(fix_rounds(&json!({"check_fix": "9"})), MAX_FIX_ROUNDS);
        assert_eq!(
            check_needs(&json!({"check_needs": "browsers,nested"})),
            ["nested", "browsers"]
        );
        assert!(check_needs(&json!({"check_needs": "docker"})).is_empty());
        assert!(Engine::check_extras(&json!({"fix_rounds": 6})).is_err());
        assert!(Engine::check_extras(&json!({"needs": ["docker"]})).is_err());
        assert_eq!(
            Engine::check_extras(
                &json!({"fix_rounds": 0, "needs": ["browsers", "nested", "nested"]})
            )
            .unwrap(),
            (Some(0), Some("nested,browsers".to_string()), None, None)
        );
    }
}
