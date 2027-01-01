//! Area: Checks.
//!
//! What follows a check that failed: whether it goes back to the agent within the project's rounds, and what
//! follows it at Finish.

use super::fix_rounds;
use super::words::{
    fix_prompt, online_told, quick_prompt, Which, FINISH_OPENING, FIX_OPENING, ONLINE_OPENING,
    QUICK_OPENING,
};
use super::COMBINED_DID_NOT_PASS;
use super::DID_NOT_PASS;
use super::*;

impl Engine {
    /// After a check Workroom ran by itself failed: send it to the agent, when the project's rounds allow one more.
    /// Not called for one that the item's workflow waits for (`run_check`): the workflow follows what it said.
    ///
    /// The same for what its quick check found after a turn (`which`), within the same number of rounds. Its marks in the
    /// conversation are its own (`quick_held`, `quick_fix`, `quick_fix_done`): no page takes them for a check's. So are
    /// those of a check that failed online (`online_held` and so on), whose rounds count with those of the project's
    /// check.
    pub(in crate::engine) fn after_failed_check(
        self: &Arc<Self>,
        (task_id, which): (i64, Which),
        (by, head): (&str, &str),
        (state, why): (&str, &str),
        command: &str,
        output: &str,
    ) {
        let (quick, line) = (which == Which::Quick, which == Which::Line);
        let online = line || which == Which::Online;
        // Its marks, and how it reads: that it failed, that it did so again, and what is sent.
        let (mark, how, again, what) = match which {
            Which::Full => (
                "check",
                "its check failed",
                "The check failed again",
                "the failed check",
            ),
            Which::Quick => (
                "quick",
                "its quick check found something",
                "The quick check found something again",
                "what the quick check found",
            ),
            Which::Online | Which::Line => (
                "online",
                "a check of it failed online",
                "A check failed again, this time online",
                "what failed online",
            ),
        };
        let mark = |end: &str| format!("{mark}_{end}");
        // The person's own ask is theirs to act on.
        if by != "workroom" {
            return;
        }
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        // The project's coordinator hears of a check only when it is left to someone: one that failed and that the
        // agent was not given, or that could not run. Not of one that passed, nor of one its agent works on.
        let lead_hears = |how: &str| self.lead_news(task_id, "check", how);
        // A check that could not run says nothing of the work, and one that may have passed has no failure to fix.
        if !matches!(state, "failed" | "found") {
            let how = match state {
                "error" if quick => "its quick check could not run",
                "unsure" if quick => "its quick check is not known to have looked at everything",
                "error" => "its check could not run",
                "unsure" => "its check is not known to have passed",
                _ => return,
            };
            if !TaskState::is_closed(&task) {
                lead_hears(&format!("{how}: {}", clip(why, 300)));
            }
            return;
        }
        // Why a failed check was not sent, said under the check (`check_held`), so the person knows the agent does
        // not have it, and whether pressing Send it to the agent makes sense (`send`).
        let held = |held: &str, text: &str, send: bool| {
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": text, (mark("held")): held, "send": send}),
            );
            // At work on something else: the end of that turn is news, and project_status then says the check failed.
            if send && held != "busy" {
                lead_hears(&format!("{how}: {}. {text}", clip(why, 300)));
            }
        };
        if TaskState::is_closed(&task) {
            return held(
                "closed",
                "Not sent to the agent: the task is finished.",
                false,
            );
        }
        let Ok(project) = self.row("projects", task["project_id"].as_i64().unwrap_or(0)) else {
            return;
        };
        if let Some(why) = self.held_by_its_workflow(&task, &project, online) {
            return held("workflow", &format!("Not sent to the agent: {why}."), true);
        }
        let rounds = fix_rounds(&project);
        if rounds == 0 {
            return held(
                "never",
                if quick {
                    "Not sent to the agent: this project's settings say not to send back what a check found."
                } else {
                    "Not sent to the agent: this project's settings say not to send a failed check back."
                },
                true,
            );
        }
        let at_finish = check::check_when(&project) == check::AT_FINISH;
        // The work moved on while the check ran: the check of the newer commit says how that went.
        let now =
            worktree::head(Path::new(task["worktree"].as_str().unwrap_or(""))).unwrap_or_default();
        if now != head {
            return held(
                "moved",
                if at_finish && quick_check::command_of(&project).is_some() {
                    "Not sent to the agent: it has changed the work since; the quick check of its newer work says how that went."
                } else if at_finish {
                    "Not sent to the agent: it has changed the work since; the newer work is checked before it goes in."
                } else {
                    "Not sent to the agent: it has changed the work since; the check of its newer work says how that went."
                },
                false,
            );
        }
        // The person wrote meanwhile, or a message of theirs waits: the agent works on theirs first.
        if self.on_a_message(task_id) {
            return held(
                "busy",
                "Not sent to the agent: it was working on your message when the check ended.",
                true,
            );
        }
        // What the person can do now. An attempt takes no message and no other agent before it is kept.
        let can = |of_its_own: &'static str| {
            if matches!(self.trial_of(task_id), Ok(Some(_))) {
                "In a trial you cannot send it either."
            } else if self.is_unkept_attempt(task_id) {
                "You can send it to the agent once you have kept this attempt."
            } else if online {
                "Write to the agent what to do next."
            } else {
                of_its_own
            }
        };
        // Sent this, an agent whose turn Workroom ended itself would start again by itself. Once somebody has written to
        // it, its last turn is another one.
        if self.workroom_ended_last_turn(task_id) {
            return held(
                "ended",
                &format!(
                    "Not sent to the agent: Workroom ended its last turn, and does not start it again by itself. {}",
                    can("Tell the agent what to do next, or press Send it to the agent.")
                ),
                true,
            );
        }
        // An agent whose account can do no more would only fail on it again.
        // While its model server is off its turn waits for that.
        let stop = self.account_stop(task_id);
        if let Some(stop) = stop.filter(|s| s["why"] != "server") {
            let name = stop["name"].as_str().unwrap_or("its account");
            return held(
                "account",
                &format!(
                    "Not sent to the agent: {name} {}. {}",
                    if stop["why"] == "limit" {
                        "has reached its usage limit"
                    } else {
                        "is not signed in"
                    },
                    can("Switch this task to another agent or account, or send it later.")
                ),
                true,
            );
        }
        // Each of the two alone: neither says "N times in a row" of the other's.
        let used = self.fix_rounds_used(task_id, which);
        if used >= rounds {
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!("{again}. Workroom sent it back to the agent {} in a row, and stops there. {}", if rounds == 1 { "1 time".to_string() } else { format!("{rounds} times") }, can("Tell the agent what to do next, or press Send it to the agent.")),
                    (mark("fix_done")): rounds}),
            );
            lead_hears(&format!(
                "{how} again: {}. Its agent was sent it {rounds} times in a row and is sent it no more.",
                clip(why, 300)
            ));
            return;
        }
        let round = used + 1;
        let Ok(session) = self.author_session(task_id) else {
            return;
        };
        let prompt = if quick {
            quick_prompt(command, why, output, round, rounds)
        } else if online {
            format!(
                "{} (Workroom sends a failed check back by itself {rounds} times in a row; this is time {round}.)",
                online_told(command, output, line)
            )
        } else {
            fix_prompt(command, (why, at_finish), output, round, rounds)
        };
        match self.begin_turn(session["id"].as_i64().unwrap_or(0), &prompt, "workroom") {
            // Said once the turn is under way, or waits: a turn that does not start uses no round.
            Ok(turn) => {
                let sent = match turn {
                    turn_line::IN_LINE => {
                        format!("sends {what} to the agent to fix once its turn in the line comes")
                    }
                    restart::HELD => {
                        format!("sends {what} to the agent to fix once Workroom has restarted")
                    }
                    _ => format!("sent {what} to the agent to fix"),
                };
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": format!("Workroom {sent} ({round} of {rounds} in a row; the project's settings say how many)."),
                        (mark("fix")): round, "of": rounds, "project": project["id"],
                        "waits": matches!(turn, turn_line::IN_LINE | restart::HELD)}),
                );
            }
            Err(e) => {
                // Marked, so that the next start does not try it again (`finish_failures_again`).
                let mut what = what.to_string();
                what[..1].make_ascii_uppercase();
                let text = format!("{what} could not be sent to the agent: {}", e.text);
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": text, "error": true, (mark("not_sent")): true}),
                );
                lead_hears(&format!(
                    "{how}: {}. It could not be sent to its agent: {}",
                    clip(why, 300),
                    e.text
                ));
            }
        }
    }

    /// Is the newest turn of the task's agent one that failed because Workroom ended it itself (`end_by_workroom`)?
    fn workroom_ended_last_turn(&self, task_id: i64) -> bool {
        let last = self.db(|c| {
            db::one(
                c,
                "SELECT t.state, t.ended_why FROM turns t JOIN sessions s ON s.id = t.session_id \
                 WHERE s.task_id = ?1 AND s.role = 'author' ORDER BY t.id DESC LIMIT 1",
                params![task_id],
            )
        });
        matches!(last, Ok(Some(t)) if t["state"] == "failed" && t["ended_why"] != "")
    }

    /// Why what a check found in an item on a workflow of the person's own is not sent to its agent, if it is not: the
    /// workflow says what follows a step, not Workroom. Also once it is over: Workroom starts nothing by itself on an
    /// item it called ended. Only where the check waits for Finish does the item still have its checks before it then,
    /// so what they find goes to its agent as in every other task; not where it was ended as stopped, unless the person
    /// pressed Finish on it (its row in the line of finished work, which a message of theirs takes away). `online`: it
    /// failed there, so the person did press Finish, whenever the project's own check runs.
    pub(in crate::engine) fn held_by_its_workflow(
        &self,
        task: &Value,
        project: &Value,
        online: bool,
    ) -> Option<&'static str> {
        if !Self::on_own_workflow(task) {
            return None;
        }
        if !online && check::check_when(project) != check::AT_FINISH {
            return Some("the item's workflow says what comes next");
        }
        let ended = self.ended_in_flow(task, &mut HashMap::new());
        if ended.is_null() {
            return Some("the item's workflow is not over, and says what comes next");
        }
        let finished = || {
            self.db(|c| {
                db::one(
                    c,
                    "SELECT 1 AS n FROM finish_line WHERE task_id = ?1",
                    params![task["id"].as_i64().unwrap_or(0)],
                )
            })
            .is_ok_and(|r| r.is_some())
        };
        (ended["category"] == "stopped" && !online && !finished())
            .then_some("the item's workflow ended it as stopped")
    }

    /// Whether its agent is at work, or about to be, on something else than a failed check: a message.
    pub(in crate::engine) fn on_a_message(&self, task_id: i64) -> bool {
        self.running_session(task_id).ok().flatten().is_some()
            || self.queued(task_id).is_ok_and(|q| !q.is_empty())
            || self.in_line(task_id)
    }

    /// Whether the check `check` of the commit `head`, which failed, failed at Finish in an item whose step says where
    /// `failed` leads: its workflow follows that (`actions/project_check.rs`), and Workroom does not send the failure
    /// itself. At Finish: the item stands in the line of finished work with this commit, or with what combining made of
    /// the one the person finished (`finish_combine.rs`), or was just sent back for this.
    pub(in crate::engine) fn failure_at_finish_leads(
        &self,
        task_id: i64,
        check: i64,
        head: &str,
    ) -> bool {
        let Ok(task) = self.row("tasks", task_id) else {
            return false;
        };
        let text = |k: &str| task[k].as_str().unwrap_or("");
        // Not known is as not named here: a failed check lets nothing in either way.
        matches!(self.step_leads(&task, crate::workflows::COMMAND_FAILED), Ok(true))
            // The step waits for this check itself, or its agent works: what follows is said there.
            && !self.waits_for_check(task_id)
            && !self.check_is_beside(task_id)
            && matches!(self.running_session(task_id), Ok(None))
            && worktree::head(Path::new(text("worktree"))).is_ok_and(|now| now == head)
            && self.failed_at_finish(task_id, check, head)
    }

    /// Whether the step an item is in, on a workflow of the person's own, says where the outcome `word` leads.
    /// An error is "not known", which is not "no": each caller says what is safe then.
    pub(in crate::engine) fn step_leads(&self, task: &Value, word: &str) -> R<bool> {
        let text = |k: &str| task[k].as_str().unwrap_or("");
        if !Self::on_own_workflow(task) || TaskState::is_closed(task) {
            return Ok(false);
        }
        let parsed = self.version(text("workflow_sha"))?;
        Ok(task_facts::step_of(&parsed, text("step"))
            .is_some_and(|s| s["outcomes"][word].is_string()))
    }

    /// Whether the task's step says where work goes that was combined with newer work at Finish (`finish_combine.rs`).
    /// Where that is not known, such work stays out.
    pub(in crate::engine) fn combined_leads(&self, task_id: i64) -> R<bool> {
        self.step_leads(&self.row("tasks", task_id)?, crate::workflows::COMBINED)
    }

    /// Whether it is being combined for that now: the reader is told of a check that failed then, and Workroom does not
    /// send the failure itself. Not known is as not named here: the work stays out (`finish_combined_one`).
    pub(in crate::engine) fn combining_leads(&self, task_id: i64) -> bool {
        self.finish_combining(task_id) && matches!(self.combined_leads(task_id), Ok(true))
    }

    /// Whether the check `check` of the commit `head`, which failed, failed at Finish, as said above. With 0, which is
    /// no check of Workroom's: whether one failed online on the work of `head` that a Finish sent there, and is to go
    /// back.
    pub(in crate::engine) fn failed_at_finish(&self, task_id: i64, check: i64, head: &str) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT 1 AS n FROM finish_line WHERE task_id = ?1 AND checked < ?2 AND CASE WHEN seen = ?3 \
                 THEN state = 'waits' OR (state = 'left' AND why = ?4) \
                 ELSE state = 'combines' OR (state = 'left' AND why = ?5) END \
                 UNION SELECT 1 FROM pull_requests WHERE task_id = ?1 AND ?2 = 0 AND seen = ?3 AND state = 'open' AND way = ?6",
                params![task_id, check, head, DID_NOT_PASS, COMBINED_DID_NOT_PASS, pull_stands::GOES_BACK],
            )
        })
        .is_ok_and(|r| r.is_some())
    }

    /// How many times in a row Workroom sent the agent a failed check, or what its quick check found (`which`), since
    /// the person last wrote. Counted by the turns that began, each round once: one that waited and never started uses
    /// none. The project's check and one online have their rounds together.
    pub(in crate::engine) fn fix_rounds_used(&self, task_id: i64, which: Which) -> i64 {
        let [one, other, third] = match which {
            Which::Quick => [QUICK_OPENING; 3],
            _ => [FIX_OPENING, FINISH_OPENING, ONLINE_OPENING],
        };
        self.db(|c| {
            db::one(
                c,
                "SELECT COUNT(DISTINCT json_extract(data, '$.text')) AS n FROM events \
                 WHERE task_id = ?1 AND kind = 'prompt' AND json_valid(data) \
                 AND json_extract(data, '$.by') = 'workroom' \
                 AND (substr(json_extract(data, '$.text'), 1, length(?2)) = ?2 \
                   OR substr(json_extract(data, '$.text'), 1, length(?3)) = ?3 \
                   OR substr(json_extract(data, '$.text'), 1, length(?4)) = ?4) \
                 AND id > COALESCE((SELECT MAX(id) FROM events WHERE task_id = ?1 AND kind = 'prompt' \
                   AND json_valid(data) AND json_extract(data, '$.by') = 'person'), 0)",
                params![task_id, one, other, third],
            )
        })
        .ok()
        .flatten()
        .and_then(|r| r["n"].as_i64())
        .unwrap_or(0)
    }

    /// The person asks for the task's last failed check to go to the agent, or for what its quick check found in the work
    /// as it is now: the same message as Workroom's own, as a turn of the person's.
    pub fn send_check_to_agent(self: &Arc<Self>, task_id: i64) -> R<Value> {
        let found = self.last_quick(task_id);
        let last = self.last_check(task_id);
        if found["state"] == "found"
            && found["current"] == json!(true)
            // A check of all the work that was stopped, as its step had no need of it, says nothing of the work.
            && (last["current"] != json!(true) || last["state"] == check::NOT_NEEDED)
        {
            let prompt = quick_prompt(
                found["command"].as_str().unwrap_or(""),
                found["why"].as_str().unwrap_or("it found something"),
                found["output"].as_str().unwrap_or(""),
                1,
                1,
            );
            let prompt = prompt
                .rsplit_once(" (Workroom sends this back")
                .map_or(prompt.as_str(), |(p, _)| p);
            return self.prompt_for(task_id, &json!({"text": prompt}), writer::Ask::Mend);
        }
        let at_finish = self
            .row("tasks", task_id)
            .and_then(|t| self.row("projects", t["project_id"].as_i64().unwrap_or(0)))
            .is_ok_and(|p| check::check_when(&p) == check::AT_FINISH);
        if last["state"].as_str() != Some("failed") {
            return Err(no(409, "the task's last check did not fail"));
        }
        let output = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT output FROM checks WHERE id = ?1",
                    params![last["id"].as_i64().unwrap_or(0)],
                )
            })?
            .and_then(|r| r["output"].as_str().map(str::to_string))
            .unwrap_or_default();
        let prompt = fix_prompt(
            last["command"].as_str().unwrap_or(""),
            (
                last["why"].as_str().unwrap_or("did not end with 0"),
                at_finish,
            ),
            &output,
            1,
            1,
        );
        let prompt = prompt
            .rsplit_once(" (Workroom sends a failed check back")
            .map(|(p, _)| p.to_string())
            .unwrap_or(prompt);
        self.prompt_for(task_id, &json!({"text": prompt}), writer::Ask::Mend)
    }
}
