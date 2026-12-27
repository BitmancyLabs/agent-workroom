//! When Workroom's trial finds a problem in the rules an agent wrote, the agent is given what it said and mends them, in
//! turns of its own: the person can do nothing with it. At most [`ROUNDS`] times in a row, counted since the person last
//! wrote to the task; then they are told in plain words what could not be made to work.
//!
//! What the check finds in the person's own files is no problem of the rules, and is theirs to read on the card.

use super::*;

/// What follows a trial that found a problem in the rules.
#[derive(Debug, PartialEq)]
enum Next {
    /// The agent mends them, in this round.
    Mend(i64),
    /// It has tried as often as it may.
    Over,
    /// It is left to the person: they stopped the agent or wrote to it, its turn failed, or a workflow of their own says
    /// what comes next.
    Person,
}

/// What is owed after a trial, in `owed` of what the project keeps, so that a restart of Workroom and a turn that comes
/// between do not lose it: the person is told how it stands, or the rules go back to the agent.
const TELL: &str = "tell";
/// The same while the agent mends its rules: once more after its turn, whether it changed them or not.
const MENDS: &str = "mends";

impl Engine {
    /// After a turn: when this task has new files of its project's check, try them and show them in it. True when the
    /// person hears of this turn from the trial, or has already: then the turn's own notice is not for them. That is
    /// decided here and not when the notice is due, as the trial may be over by then.
    pub(in crate::engine) fn own_words_after_turn(&self, task_id: i64) -> bool {
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_TRIAL_HOLD"));
        let Some((task, project, kept)) = self.own_words_seen_from(task_id) else {
            return false;
        };
        if TaskState::is_closed(&task) {
            return false;
        }
        // The trial after the turn before may have ended since this turn did, and told them.
        let heard = kept["task"].as_i64() == Some(task_id)
            && kept["heard"].as_i64() == Some(self.last_turn(task_id).0);
        let mut tells = false;
        let project_id = project["id"].as_i64().unwrap_or(0);
        let files = self.own_words_files(&task, &project);
        if kept["task"].as_i64() != Some(task_id) {
            // Another task's agent changed the rules the person said yes to: the card is in that task now.
            if !files.in_project
                && !files.tree.is_empty()
                && !used_tree(&kept).is_empty()
                && files.tree != used_tree(&kept)
                && self.own_words_closed(&kept)
            {
                self.show_own_words_in(project_id, task_id);
            }
        } else if unwritten(&files, &kept) {
            // Its turn is over and there is nothing to try. Without a word the person would wait for it. The turn's own
            // notice tells them, unless a trial still runs: then they hear of it once that is over.
            let trying = if self.own_words_trying(task_id) {
                self.trying_own_words(task_id, true)
            } else {
                None
            };
            let held = trying.is_some();
            let kept = self.change_own_words(project_id, |now| {
                let new = now["shown"].is_null() || now["shown"]["tree"] != "";
                if new {
                    now["yes"] = json!("");
                    now["shown"] = json!({"state": "not_ready", "rows": [], "tree": "", "ms": 0,
                        "why": "the agent ended its turn and has not written the check"});
                }
                now["owed"] = if held { json!(TELL) } else { Value::Null };
                true
            });
            let begun = self.try_own_words_then(task_id, trying, Self::after_own_words_trial);
            tells = begun && matches!(kept, Ok(true));
        } else {
            // Until it is tried, the card is not about the files of before. A trial that ended for a reason the rules are
            // not at fault for said nothing of them: they are tried again.
            let shown = &kept["shown"];
            let new = shown["tree"].as_str() != Some(files.tree.as_str())
                || shown["state"] == "not_ready" && shown["told"].as_str().unwrap_or("").is_empty();
            let owes = !kept["owed"].is_null() || new && self.last_turn(task_id).1 == "done";
            let trying = self.trying_own_words(task_id, owes);
            let kept = self.change_own_words(project_id, |now| {
                if new {
                    now["shown"] = Value::Null;
                    now["yes"] = json!("");
                }
                if owes && now["owed"].is_null() {
                    now["owed"] = json!(TELL);
                }
                new || owes
            });
            let begun = self.try_own_words_then(task_id, trying, Self::after_own_words_trial);
            // Only where it is sure that the trial's end tells them.
            tells = owes && begun && matches!(kept, Ok(true));
        }
        heard || tells
    }

    /// After a start: a trial that the last stop cut, or that still waited for room, is made now, and what was owed after
    /// one is done, or its person would never hear of it. A task whose cut turn's work still comes back (`later`) has it
    /// after that ([`Self::own_words_after_cut`]).
    pub(in crate::engine) fn own_words_after_restart(&self, later: impl Fn(i64) -> bool) {
        let projects = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT own_words FROM projects WHERE own_words != ''",
                    [],
                )
            })
            .unwrap_or_default();
        for p in &projects {
            let task_id = kept_in(p)["task"].as_i64().unwrap_or(0);
            if !later(task_id) {
                self.own_words_go_on(task_id);
            }
        }
    }

    /// The work of the task's cut turn is back. When the turn does not go on by itself, no end of one follows.
    pub(in crate::engine) fn own_words_after_cut(&self, task_id: i64) {
        self.own_words_go_on(task_id);
    }

    fn own_words_go_on(&self, task_id: i64) {
        let Some((task, _, kept)) = self.own_words_of(task_id) else {
            return;
        };
        // What its next turn leaves behind is what is tried.
        if self.own_words_later(task_id) {
            return;
        }
        let open = !TaskState::is_closed(&task);
        if open && (kept["shown"].is_null() || !kept["owed"].is_null()) {
            // A task whose agent has had no turn yet has nothing to be tried or told of.
            if !self.last_turn(task_id).1.is_empty() {
                self.own_words_after_turn(task_id);
            }
        } else {
            self.try_own_words_soon(task_id);
        }
    }

    /// Whether a turn of the task follows by itself, or another trial, so that what is owed is done after that: a turn
    /// runs, waits for room, its account or a restart, or a message is about to start one. Not asked: whether its workflow
    /// waits for the project's check. No turn need follow that, and the person can say yes meanwhile.
    fn own_words_later(&self, task_id: i64) -> bool {
        let waits = "SELECT 1 FROM resume_after_limit WHERE task_id = ?1";
        self.own_words_trying(task_id)
            || matches!(self.running_session(task_id), Ok(Some(_)))
            || self.in_line(task_id)
            || self
                .db(|c| db::one(c, waits, params![task_id]))
                .is_ok_and(|r| r.is_some())
            || self
                .next_message(task_id, 0, false)
                .is_ok_and(|m| m.is_some())
    }

    /// The trial is over, or there was nothing to try: rules with a problem go back to the agent. Else the person is told
    /// that the task waits for them, which the end of the turn did not say. Where the task goes on by itself meanwhile,
    /// or another turn has ended with other rules, it stays owed until that turn or that trial has ended.
    fn after_own_words_trial(self: &Arc<Self>, task_id: i64) {
        let Some((task, project, kept)) = self.own_words_of(task_id) else {
            return;
        };
        let (owed, shown) = (kept["owed"].as_str().unwrap_or(""), &kept["shown"]);
        if owed.is_empty()
            || shown.is_null()
            || TaskState::is_closed(&task)
            || self.own_words_later(task_id)
        {
            return;
        }
        // Looked at after that: a turn that has ended has its files in the task by then.
        let tree = shown["tree"].as_str().unwrap_or("");
        if !tree.is_empty() && self.own_words_files(&task, &project).tree != tree {
            return;
        }
        let project_id = project["id"].as_i64().unwrap_or(0);
        // One thread does it, and only for what it has read.
        let settle = |change: &dyn Fn(&mut Value)| {
            self.change_own_words(project_id, |now| {
                let same = now["owed"] == kept["owed"] && now["shown"]["tree"] == shown["tree"];
                if same {
                    change(now);
                }
                same
            })
            .unwrap_or(false)
        };
        let (last, ended) = self.last_turn(task_id);
        match ended.as_str() {
            // Told as what it is, now that no trial holds it back; the rest is owed after the next turn.
            "failed" | "interrupted" => return self.notice_after_turn(task_id, last, ""),
            // The person stopped the mending, and knows.
            "stopped" if owed == MENDS => {
                settle(&|now| now["owed"] = Value::Null);
                return;
            }
            _ => {}
        }
        let told = shown["told"].as_str().unwrap_or("");
        let next = if shown["state"] == "not_ready" && !told.is_empty() {
            self.own_words_next(task_id)
        } else {
            Next::Person
        };
        if let Next::Mend(round) = next {
            if settle(&|now| {
                now["shown"]["round"] = json!(round);
                now["owed"] = json!(MENDS);
            }) {
                self.mend_own_words(task_id, told, round);
            }
            return;
        }
        if !settle(&|now| {
            now["owed"] = Value::Null;
            now["heard"] = json!(last);
            now["shown"]["round"] = json!(0);
            now["shown"]["over"] = json!(next == Next::Over);
        }) {
            return;
        }
        if next == Next::Over {
            let why = shown["why"].as_str().unwrap_or("").trim_end_matches('.');
            self.emit(
                task_id,
                0,
                "note",
                json!({"warn": true, "text": format!("The agent mended its rules {ROUNDS} times, and this could not be made to work: {why}. Say it in other words, or tell the agent what to leave out.")}),
            );
        }
        let words = match shown["state"].as_str() {
            Some("ready") => "Your quick check was tried: see what it catches, and say yes or no.",
            Some("none") => "No program can check your sentences: see why.",
            _ if tree.is_empty() => {
                "The agent ended its turn and has not written your quick check."
            }
            _ if shown["slow"] == true => {
                "Your quick check could not be tried to its end: see which file is too big."
            }
            _ => "Your quick check could not be made to work: see why.",
        };
        self.notice_ready(&task, format!("own-words-{task_id}-{last}-{tree}"), words);
    }

    /// The last turn of the task's agent, and how it stands or ended; empty when it has had none.
    fn last_turn(&self, task_id: i64) -> (i64, String) {
        self.db(|c| {
            db::one(
                c,
                "SELECT t.id, t.state FROM turns t JOIN sessions s ON s.id = t.session_id \
                 WHERE s.task_id = ?1 AND s.role = 'author' ORDER BY t.id DESC LIMIT 1",
                params![task_id],
            )
        })
        .ok()
        .flatten()
        .map(|t| {
            let state = t["state"].as_str().unwrap_or("");
            (t["id"].as_i64().unwrap_or(0), state.to_string())
        })
        .unwrap_or_default()
    }

    /// How often the rules went back to the agent since the person last wrote. A turn that was started again counts once:
    /// the message names its round.
    fn own_words_rounds(&self, task_id: i64) -> i64 {
        self.db(|c| {
            db::one(
                c,
                "SELECT COUNT(DISTINCT json_extract(data, '$.text')) AS n FROM events \
                 WHERE task_id = ?1 AND kind = 'prompt' AND json_valid(data) \
                 AND json_extract(data, '$.by') = 'workroom' \
                 AND substr(json_extract(data, '$.text'), 1, length(?2)) = ?2 \
                 AND id > COALESCE((SELECT MAX(id) FROM events WHERE task_id = ?1 AND kind = 'prompt' \
                   AND json_valid(data) AND json_extract(data, '$.by') = 'person'), 0)",
                params![task_id, OPENING],
            )
        })
        .ok()
        .flatten()
        .and_then(|r| r["n"].as_i64())
        .unwrap_or(0)
    }

    /// What follows a trial in the task that was made for the check, when the rules have a problem.
    fn own_words_next(&self, task_id: i64) -> Next {
        let Some((task, _, kept)) = self.own_words_of(task_id) else {
            return Next::Person;
        };
        let theirs = kept["asked"].as_i64() != Some(task_id)
            || TaskState::is_closed(&task)
            || Self::on_own_workflow(&task)
            || self.last_turn(task_id).1 != "done"
            || self.queued(task_id).is_ok_and(|q| !q.is_empty())
            || self.account_stop(task_id).is_some();
        if theirs {
            return Next::Person;
        }
        match self.own_words_rounds(task_id) {
            used if used < ROUNDS => Next::Mend(used + 1),
            _ => Next::Over,
        }
    }

    /// Give the rules back to the agent with what the trial said of them.
    fn mend_own_words(self: &Arc<Self>, task_id: i64, told: &str, round: i64) {
        let sent = self.author_session(task_id).and_then(|s| {
            let text = prompt_for(told, Some(round));
            self.begin_turn(s["id"].as_i64().unwrap_or(0), &text, "workroom")
        });
        match sent {
            Ok(_) => {
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": format!("Workroom gave that back to the agent, which mends its rules ({round} of at most {ROUNDS} times). There is nothing for you to do.")}),
                );
            }
            // Another turn began in this moment, such as the person's: it is owed after that one.
            Err(_) if self.own_words_later(task_id) => {}
            Err(e) => {
                let project_id = self.task(task_id).map(|t| t.project_id).unwrap_or_default();
                let _ = self.change_own_words(project_id, |now| {
                    now["shown"]["round"] = json!(0);
                    now["owed"] = Value::Null;
                    true
                });
                if let Ok(task) = self.row("tasks", task_id) {
                    let key = format!("own-words-{task_id}-unsent-{}", self.last_turn(task_id).0);
                    let words = "Your quick check could not be made to work: see why.";
                    self.notice_ready(&task, key, words);
                }
                self.tell_failed(
                    task_id,
                    0,
                    &format!(
                        "It could not be given back to the agent to mend: {}",
                        e.text
                    ),
                );
            }
        }
    }
}
