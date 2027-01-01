//! A project's coordinator starts a task of its own again that has stopped, or sends one back that is ready
//! (`restart_task` and `send_back_task`, `leads.rs`, which has looked whether the task is the coordinator's).
//!
//! **What stopped by itself** is told from what waits for the person by what is kept of the stop, never by the words that
//! are shown: where the step's own turn did not finish, gave no outcome, was cut by a restart or could not begin, the
//! item's `flow` has `stop`, with the task's last turn then. Every other wait has none, and so is the person's: a
//! `wait_for_person`, a limit, a check that could not run. It counts only while that turn is still the last. A Stop the
//! person pressed is kept too ([`task_facts::STOPPED`]), and is theirs.
//!
//! **Started again**, the item stays in its step, whose agent starts anew, with the step's prompt and the outcomes it may
//! give. It is no new visit and no new round. Where the step starts no agent on entering, or would make its items a second
//! time, and on the built-in workflow, the coordinator's message starts the agent.
//!
//! **Sent back**, an item in a final step of the kind `done` goes to the step whose agent did the work ([`back_to`]), and
//! from there through all that follows, in a new round: a reader or a check that had its last try would else end it. On
//! the built-in workflow its agent goes on where it is. The two together are few for a task ([`leads::MAX_AGAIN`]), so a
//! coordinator cannot go round in circles by them.
//!
//! What it says is a message of its agent's, and reaches the agent as every message does. It approves nothing.
//!
//! Area: Workflow.

use super::*;
use crate::engine::leads::{Again, PutsBack};

/// Where the item's `flow` keeps that its step stopped by itself: `turn`, the task's last turn then.
const STOP: &str = "stop";
/// How long the coordinator's call waits to hear whether the agent started.
const HEARS: Duration = Duration::from_secs(10);

/// The item did not stop by itself, or goes on.
pub(super) fn no_stop(flow: &mut Value) {
    if let Some(f) = flow.as_object_mut() {
        f.remove(STOP);
    }
}

impl Did {
    /// A step that was given no outcome: by its agent's turn (`by_turn`) it has stopped by itself.
    pub(super) fn no_outcome(why: String, by_turn: bool) -> Did {
        if by_turn {
            Did::Stopped(why)
        } else {
            Did::Flag(why)
        }
    }
}

/// The step whose agent did the work of an item that is ready: the one in which its files were changed last (`wrote`).
/// Where none were, or that step is none to go back to, the last one with a finished turn (`notes`) that may change the
/// work, first of the agent that wrote it. None where no such step is there.
fn back_to(parsed: &Value, wrote: &Value, notes: &[Value]) -> Option<String> {
    let open = |id: &str| step_of(parsed, id).filter(|s| s["final"] != json!(true));
    let its = |v: &Value| v["step"].as_str().unwrap_or("").to_string();
    if open(&its(wrote)).is_some() {
        return Some(its(wrote));
    }
    notes
        .iter()
        .filter(|n| open(&its(n)).is_some_and(|s| !Access::of_step(s).keeps_nothing()))
        .max_by_key(|n| {
            let same = wrote.is_object() && n["agent"] == wrote["name"];
            (same, n["turn"].as_i64())
        })
        .map(its)
}

/// Refused: the task is as it was.
fn stays(why: impl Into<String>) -> Refusal {
    no(409, why)
}

impl PutsBack for Engine {
    fn lead_again(me: &Arc<Self>, ask: &Again) -> R<String> {
        let claim = me.flow_claim(ask.task)?;
        // Read once nothing else can act on it.
        let task = me.row("tasks", ask.task)?;
        me.may_go_again(&task, ask.back)?;
        let times = me.lead_agains(ask.task) + 1;
        if times > leads::MAX_AGAIN {
            return Err(no(
                429,
                format!(
                    "task {} was started again or sent back {} times by the project's coordinator, which is the most: it is left to the person now. Tell them what is wrong",
                    ask.task,
                    leads::MAX_AGAIN
                ),
            ));
        }
        let chain = me.lead_chain(ask.turn)?;
        let own = Self::on_own_workflow(&task);
        let at = if own {
            me.at_step(&task, "enter").map_err(stays)?
        } else {
            None
        };
        if own && at.is_none() {
            return Err(stays(
                "the task's workflow has no such step any more: tell the person",
            ));
        }
        let to = match &at {
            Some(at) if ask.back => Some(me.goes_back_to(at)?),
            _ => None,
        };
        me.agent_hears(&task, at.as_ref(), to.as_deref())?;
        let actor = if ask.back {
            leads::SENDS_BACK
        } else {
            leads::RESTARTS
        };
        let message = me.lead_message((ask.lead, ask.turn), chain, ask.task, ask.text, actor)?;
        let before = me.last_turn(ask.task).0;
        let went = match (&at, &to) {
            (Some(at), Some(to)) => me.sent_back(claim, at, to, ask),
            (Some(at), None) if runs_anew(&at.step) => {
                me.step_anew(claim, at, ask);
                Ok(())
            }
            _ => me.woken_again(claim, &task),
        };
        if let Err(why) = went {
            // Nobody was given it. It counts all the same, or a start that always fails would be tried for ever.
            me.close_message(&message, "the task did not go on");
            return Err(stays(format!(
                "{why}. That was {times} of at most {} times for this task",
                leads::MAX_AGAIN
            )));
        }
        // From here on the task has moved, or its step has run: that is told also where no agent began.
        let began = me.did_begin(ask.task, before);
        let went = (times, &message, began);
        Ok(me.said_again(&task, ask, to.as_deref(), at.as_ref(), went))
    }
}

/// Whether the step can be entered again to start its agent: not where that would make its items a second time.
fn runs_anew(step: &Value) -> bool {
    let makes = step["on"]["enter"]
        .as_array()
        .is_some_and(|a| a.iter().any(|x| !x["create_items"].is_null()));
    starts_on_enter(step) && !makes
}

impl Engine {
    /// The step's agent did not do its turn, and nothing else was decided: the item has stopped by itself.
    pub(super) fn stopped_by_itself(&self, task_id: i64) {
        let turn = self.last_turn(task_id).0;
        self.flow_put(task_id, |f| f[STOP] = json!({"turn": turn}));
    }

    /// Whether the coordinator may start the task again, or send it back. The caller holds the item.
    fn may_go_again(&self, task: &Value, back: bool) -> R<()> {
        let id = task["id"].as_i64().unwrap_or(0);
        if TaskState::is_closed(task) {
            return Err(stays(
                "this task is finished, closed or discarded already: start a new one for what is still to do",
            ));
        }
        if let Some(why) = self.task_held(id) {
            return Err(stays(format!("{why}. Only the person can")));
        }
        if self.starts_no_turns() {
            return Err(stays(
                "Workroom is about to restart and starts no agent until it has: try again after that",
            ));
        }
        self.has_come_to_rest(task)?;
        self.is_the_persons(task)?;
        let flow = Flow::of(task);
        let (turn, state) = self.last_turn(id);
        let ended = self.has_ended(task);
        if back {
            let ready = if Self::on_own_workflow(task) {
                ended
            } else {
                state == "done"
            };
            return if ready {
                Ok(())
            } else {
                Err(stays("this task is not ready: send_back_task is for one at its last step. restart_task starts one that has stopped, and send_message reaches its agent"))
            };
        }
        if ended {
            return Err(stays("this task has not stopped, it is ready: send_back_task sends it back with what is wrong"));
        }
        let by_itself = match flow.waiting() {
            "flagged" => flow.0[STOP]["turn"] == json!(turn),
            "" => task["state"] != TaskState::New && state != "done",
            _ => false,
        };
        if by_itself {
            Ok(())
        } else if flow.waiting().is_empty() && task["state"] == TaskState::New {
            Err(stays("this task has not begun, so there is nothing to start again. Where it waits for other tasks it begins by itself; else only the person can start it: tell them"))
        } else if flow.waiting().is_empty() {
            Err(stays("this task has not stopped: its agent's last turn ended as it should. send_message with needs_reply starts it on what you write"))
        } else {
            Err(stays("this task waits for the person, and what it waits for is theirs to decide: tell them what you would do"))
        }
    }

    /// Refused while something runs on the task, or it goes on without anybody.
    fn has_come_to_rest(&self, task: &Value) -> R<()> {
        let id = task["id"].as_i64().unwrap_or(0);
        let follows = lock(&self.following).contains_key(&id) || self.turn_to_follow(id);
        if follows || task["state"] == TaskState::Working || self.running_session(id)?.is_some() {
            return Err(stays("this task's agent is at work, or what follows its turn is not over: you hear when it ends"));
        }
        let flow = Flow::of(task);
        let resets = self
            .author_session(id)
            .is_ok_and(|s| self.waits_for_reset(s["id"].as_i64().unwrap_or(0)));
        // One that is combined for its Finish is told as finished.
        let goes_on = !self.finish_combining(id) && self.goes_on_by_itself(id);
        if resets
            || goes_on
            || self.whole_waits(id)
            || flow.0["running"].is_object()
            || flow.waits_for_items()
        {
            return Err(stays("this task has not stopped for good: it waits for something and goes on by itself then (project_status says for what), so it needs no start"));
        }
        if lock(&self.checking).contains_key(&id) {
            return Err(stays(
                "the project's check runs on this task now: wait for how it ends, and look again",
            ));
        }
        Ok(())
    }

    /// Refused where the next move is the person's, whatever else has stopped.
    fn is_the_persons(&self, task: &Value) -> R<()> {
        let id = task["id"].as_i64().unwrap_or(0);
        self.finish_not_owed(id)?;
        if self.in_finish_line(id) || self.finish_combining(id) {
            return Err(stays("the person has finished this task, and its work is in the line to go into the project: tell them what is wrong. Nothing was taken back"));
        }
        if self.pull_row(id).is_some() {
            return Err(stays("this task's work is online in a pull request: tell the person what is wrong. Nothing was taken back, and what the checks there send back comes back by itself"));
        }
        if self.has_row(id, "permissions", "state = 'pending'")?
            || self.has_row(id, "shares", "state = 'asked'")?
        {
            return Err(stays(
                "this task asks the person something, which only they can answer: tell them",
            ));
        }
        if !self.choice_asks(task).is_empty() || self.combining(id) {
            return Err(stays("two versions of this task's files are not combined yet, and the person says which one stays: tell them"));
        }
        if self.has_row(id, "queued", "1 = 1")? {
            return Err(stays(
                "a message the person wrote waits for this task's agent, and goes first",
            ));
        }
        let (turn, _) = self.last_turn(id);
        let ended = self.row("turns", turn).unwrap_or(Value::Null);
        let pressed = self.flow_kept(id, task_facts::STOPPED)["turn"] == json!(turn);
        let outcome = ended["outcome"].as_str().unwrap_or("");
        if pressed || (ended["state"] == "stopped" && !outcome.starts_with(ENDED_EARLY)) {
            return Err(stays(
                "the person stopped this task, so only they start it again: tell them what you would do",
            ));
        }
        Ok(())
    }

    /// Where the item goes when it is sent back.
    fn goes_back_to(&self, at: &At) -> R<String> {
        if at.step["category"] != "done" {
            return Err(stays(format!(
                "this task ended in the step “{}”, which is no end of finished work: how it goes on is the person's to say",
                at.step_name()
            )));
        }
        let (wrote, notes) = (
            self.flow_kept(at.task_id, writer::WROTE),
            self.flow_kept_all(at.task_id, "note:"),
        );
        back_to(&at.parsed, &wrote, &notes).ok_or_else(|| {
            stays("this task's workflow has no step to send it back to, in which an agent did its work: tell the person what is wrong")
        })
    }

    /// Refused where the agent that goes on is given no messages: the coordinator's words would reach nobody.
    fn agent_hears(&self, task: &Value, at: Option<&At>, to: Option<&str>) -> R<()> {
        let id = task["id"].as_i64().unwrap_or(0);
        let step = match (at, to) {
            (Some(at), Some(to)) => step_of(&at.parsed, to).cloned().unwrap_or(Value::Null),
            (Some(at), None) => at.step.clone(),
            _ => Value::Null,
        };
        let named = step["agent"].as_str().filter(|a| !a.is_empty());
        let word = match named {
            Some(a) => agents_page::named_agent(&self.org_of_task(id), a)?.messages,
            None => own_agent_of(task)["agent_messages"]
                .as_str()
                .or(task["agent_messages"].as_str())
                .unwrap_or("")
                .to_string(),
        };
        if self.messages_reach_of(id) == "off" || ["send", "off"].contains(&word.as_str()) {
            return Err(stays("the agent that would go on is given no messages from other agents, as the person set it, so your words would not reach it: tell the person"));
        }
        Ok(())
    }

    /// The step's agent starts anew, where the item is.
    fn step_anew(&self, claim: Claim, at: &At, ask: &Again) {
        let id = at.task_id;
        self.flow_put(id, |f| {
            *f = Flow(std::mem::take(f)).rested().entering(&at.step).0
        });
        self.drop_left(id);
        self.flow_state(id);
        let mut chain = Chain::new(Cause::event(format!("turn:{}", ask.turn), "lead again"));
        chain.came = Some("The project's coordinator started this step again, because its last turn stopped before its end. What it says of that comes as a message.".into());
        self.flow_go_with(claim, "enter", chain);
    }

    /// The item goes back to the step `to`, and on from there.
    fn sent_back(&self, claim: Claim, at: &At, to: &str, ask: &Again) -> Result<(), String> {
        let mut chain = Chain::new(Cause::event(format!("turn:{}", ask.turn), BY_LEAD));
        if self.flow_enter(at, to, "", &mut chain)? {
            // What is kept of a Finish that sent it back is over, as when the person writes to it.
            self.finish_closed(at.task_id);
            self.flow_go_with(claim, "enter", chain);
        }
        Ok(())
    }

    /// The coordinator's message starts the agent. Where it does not, the item waits as it did.
    fn woken_again(self: &Arc<Self>, claim: Claim, task: &Value) -> Result<(), String> {
        let id = claim.task_id;
        let own = Self::on_own_workflow(task);
        if own {
            self.flow_put(id, |f| *f = Flow(std::mem::take(f)).rested().0);
        }
        drop(claim);
        let woke = self.wake(id, false);
        if woke.is_ok() {
            self.finish_closed(id);
        } else if own {
            let was = Flow::of(task).0;
            self.flow_put(id, |f| {
                for k in ["waiting", "why", STOP] {
                    f[k] = was[k].clone();
                }
            });
        }
        self.flow_state(id);
        woke.map(|_| ())
    }

    /// Wait a moment for the agent to begin, or to stand in line. An error where it could not, with why.
    fn did_begin(&self, id: i64, before: i64) -> Result<(), String> {
        let until = std::time::Instant::now() + HEARS;
        loop {
            let acts = lock(&self.flowing).contains(&id);
            let task = self.row("tasks", id).map_err(|e| e.text)?;
            let waits = self.in_line(id) || self.turn_held(id) || task_facts::waits_for_room(&task);
            if waits || self.last_turn(id).0 > before {
                break;
            }
            let flow = Flow::of(&task);
            if !acts && flow.waiting() == "flagged" {
                return Err(format!(
                    "the task's agent did not start: {}",
                    flow.why().unwrap_or_default()
                ));
            }
            if !acts && !flow.waiting().is_empty() {
                break;
            }
            if std::time::Instant::now() >= until {
                // A command of the step may run first, for as long as it takes.
                if acts {
                    break;
                }
                return Err("the task's agent did not start: its conversation says why".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    /// It is in the record and in both conversations, and the coordinator is told how the task stands.
    fn said_again(
        &self,
        task: &Value,
        ask: &Again,
        to: Option<&str>,
        at: Option<&At>,
        (times, message, began): (i64, &Value, Result<(), String>),
    ) -> String {
        let (id, title) = (ask.task, task["title"].as_str().unwrap_or(""));
        let action = if ask.back {
            "lead.send_back"
        } else {
            "lead.restart"
        };
        let did = if ask.back {
            "sent back"
        } else {
            "started again"
        };
        self.note(
            id,
            &self.agent_actor(ask.lead),
            action,
            json!({"task": id, "message": message["id"], "from": task["step"], "to": to.map_or(task["step"].clone(), |t| json!(t)),
                "times": times, "text": ask.text, "text_sha256": ledger::hex::sha256_hex(ask.text),
                "principal": format!("turn:{}", ask.turn)}),
        );
        let most = leads::MAX_AGAIN;
        self.emit(id, 0, "note", json!({"text": format!(
            "The project's coordinator {} ({times} of at most {most} times). What it says is its own word, not yours, and approves nothing.",
            if ask.back { "sent this task back" } else { "started this task again" })}));
        self.emit(
            ask.lead,
            0,
            "note",
            json!({"text": format!("The task “{title}” was {did}."), "task": id}),
        );
        let step = match (at, to) {
            (Some(at), Some(to)) => format!(" to the step “{}”", at.name_of(to)),
            _ => String::new(),
        };
        let now = self.row("tasks", id).unwrap_or(Value::Null);
        let stands = if let Err(why) = began {
            format!("But {why}. It stands in that step now and waits for the person: tell them. Your words are kept for its agent.")
        } else if let Some(line) = self.waits_view(&waits::HoldsAll::default()).remove(&id) {
            format!(
                "It has not begun yet: {}. That is no error: it starts by itself, so do not start it again.",
                line["words"].as_str().unwrap_or("it waits in line")
            )
        } else if !Flow::of(&now).waiting().is_empty() {
            "Its workflow asks the person there first, and its agent is given your words once it starts.".into()
        } else {
            "Its agent is given your words. You hear when its turn ends.".into()
        };
        format!(
            "Task {id} \u{201c}{title}\u{201d} was {did}{step}. {stands} That was {times} of at most {most} times for this task; after that it is left to the person."
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_back_to_the_step_whose_agent_did_the_work() {
        let parsed = json!({"steps": [
            {"id": "todo"},
            {"id": "write"},
            {"id": "polish"},
            {"id": "read", "access": "read"},
            {"id": "end", "final": true, "category": "done"},
        ]});
        let note = |step: &str, agent: &str, turn: i64| json!({"step": step, "agent": agent, "turn": turn});
        let notes = [
            note("write", "Writer", 1),
            note("polish", "Editor", 2),
            note("read", "Reader", 3),
        ];
        let wrote = |step: &str| json!({"step": step, "name": "Writer"});
        let goes = |wrote: &Value, notes: &[Value]| back_to(&parsed, wrote, notes);
        // The one that changed the files, though another worked after it.
        assert_eq!(goes(&wrote("write"), &notes).as_deref(), Some("write"));
        // No file was changed: the last that may change the work, never the reader.
        assert_eq!(goes(&Value::Null, &notes).as_deref(), Some("polish"));
        // Changed in the last step, by a message there: the same agent's own step.
        assert_eq!(goes(&wrote("end"), &notes).as_deref(), Some("write"));
        // Nobody worked but a reader, or in the end itself, or in a step that is gone.
        for none in [
            note("read", "Reader", 3),
            note("end", "", 4),
            note("gone", "", 5),
        ] {
            assert_eq!(goes(&Value::Null, &[none]), None);
        }
    }

    /// Each thing alone that makes a task's next move somebody else's refuses both; without it the task goes on.
    #[test]
    fn what_waits_for_the_person_is_told_from_what_stopped_by_what_is_kept() {
        let p = crate::engine::finish_line::tests::place("lead-again", false);
        let t = p.task("a.txt", "two\n");
        let turn = "INSERT INTO turns (session_id, prompt, state, started_ts) \
                    SELECT id, 'p', 'failed', 1 FROM sessions WHERE task_id = ?1";
        p.set(turn, t);
        let may = |back: bool| p.e.may_go_again(&p.e.row("tasks", t).unwrap(), back);
        let refused = |what: &str, word: &str| {
            for back in [false, true] {
                let why = may(back).unwrap_err().text;
                assert!(why.contains(word), "{what}, back {back}: {why}");
            }
        };
        may(false).unwrap();
        let rows = [
            ("INSERT INTO queued (task_id, text, created_ts) VALUES (?1, 'x', 1)", "DELETE FROM queued WHERE task_id = ?1", "goes first"),
            ("INSERT INTO shares (project_id, task_id, state, by, ts) VALUES (1, ?1, 'asked', 'agent', 1)", "DELETE FROM shares WHERE task_id = ?1", "asks the person"),
            ("INSERT INTO permissions (task_id, session_id, turn_id, request_id, tool, input, state, asked_ts) VALUES (?1, 1, 1, 'r', 'Bash', '{}', 'pending', 1)",
             "DELETE FROM permissions WHERE task_id = ?1", "asks the person"),
            ("INSERT INTO finish_line (task_id, project_id, pos, since, run, state, kind, seen, choices) VALUES (?1, 1, 1, 1, 1, 'waits', '', '', '')",
             "DELETE FROM finish_line WHERE task_id = ?1", "Nothing was taken back"),
            ("INSERT INTO finish_line (task_id, project_id, pos, since, run, state, kind, seen, choices) VALUES (?1, 1, 1, 1, 1, 'combines', '', '', '')",
             "DELETE FROM finish_line WHERE task_id = ?1", "Nothing was taken back"),
            ("INSERT INTO pull_requests (task_id, project_id, state, repo, base, branch, number, seen, sent, way, since) VALUES (?1, 1, 'open', 'o/r', 'main', 'b', 7, 'a', 'a', '', 1)",
             "DELETE FROM pull_requests WHERE task_id = ?1", "pull request"),
            ("UPDATE turns SET state = 'stopped' WHERE ?1 > 0", "UPDATE turns SET state = 'failed' WHERE ?1 > 0", "the person stopped"),
            ("UPDATE tasks SET state = 'discarded' WHERE id = ?1", "UPDATE tasks SET state = 'idle' WHERE id = ?1", "discarded already"),
            ("UPDATE projects SET paused_ts = 1 WHERE ?1 > 0", "UPDATE projects SET paused_ts = 0 WHERE ?1 > 0", "is paused"),
        ];
        for (sql, undo, word) in rows {
            p.set(sql, t);
            refused(sql, word);
            p.set(undo, t);
            may(false).unwrap();
        }
        // One whose first start failed on the built-in workflow has not begun: no wait of the person's is made up for it.
        p.set("UPDATE tasks SET state = 'new' WHERE id = ?1", t);
        assert!(may(false).unwrap_err().text.contains("has not begun"));
        p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", t);
        // Stopped while no turn ran, as in the line: that is kept, and counts for that turn.
        let last = p.e.last_turn(t).0;
        p.e.flow_keep(t, task_facts::STOPPED, &json!({"turn": last}));
        refused("a kept stop", "the person stopped");
        p.e.flow_keep(t, task_facts::STOPPED, &json!({"turn": last - 1}));
        may(false).unwrap();

        // The same words on the page, with and without what is kept of the stop.
        let flags = || {
            p.e.flow_put(t, |f| {
                f["waiting"] = json!("flagged");
                f["why"] = json!("the agent's turn did not finish");
            });
        };
        flags();
        assert!(may(false)
            .unwrap_err()
            .text
            .contains("waits for the person"));
        p.e.stopped_by_itself(t);
        may(false).unwrap();
        p.e.flow_put(t, |f| f["waiting"] = json!("asked"));
        assert!(may(false)
            .unwrap_err()
            .text
            .contains("waits for the person"));
        // Another turn since, or another reason to wait: it is no such stop any more.
        flags();
        p.set(turn, t);
        assert!(may(false).is_err());
        p.e.stopped_by_itself(t);
        may(false).unwrap();
        p.e.flow_stuck(t, "something else");
        assert!(may(false).is_err());
        // The step's turn that a restart cut.
        p.e.flow_put(t, |f| {
            f["waiting"] = json!("");
            f["running"] = json!({"action": "start_agent"});
        });
        assert!(may(false).unwrap_err().text.contains("goes on by itself"));
        p.e.flow_recover(&p.e.left_by_stop().unwrap().flows, None);
        may(false).unwrap();
    }

    /// Both are refused where the coordinator may only propose, also for what it started before, and where a script or a
    /// named driver took the task up since. One the person only wrote to is looked at like any other.
    #[test]
    fn it_needs_the_persons_leave_and_a_task_nobody_else_drives() {
        use crate::engine::whose_move::Driver;
        let p = crate::engine::finish_line::tests::place("lead-leave", false);
        let lead = p.task("a.txt", "one\n");
        p.set("UPDATE tasks SET lead_of = project_id WHERE id = ?1", lead);
        p.set(
            "UPDATE projects SET lead_on = 1, lead_may = 'make', lead_task = ?1",
            lead,
        );
        let t = p.task("b.txt", "one\n");
        p.set(
            &format!("UPDATE tasks SET source = 'lead:{lead}', state = 'new' WHERE id = ?1"),
            t,
        );
        // A task that has not begun gets past who may ask, and no further: no agent starts here.
        let refused = |restart: &str, back: &str| {
            for (tool, word) in [("restart_task", restart), ("send_back_task", back)] {
                let args = json!({"task": t, "message": "go on"});
                let why = p.e.lead_call(lead, 0, tool, &args).unwrap_err().text;
                assert!(why.contains(word), "{tool}, {word}: {why}");
            }
        };
        let looked_at = || refused("has not begun", "is not ready");
        looked_at();
        p.set("UPDATE projects SET lead_may = 'propose' WHERE ?1 > 0", 1);
        refused("you may only propose", "you may only propose");
        p.set("UPDATE projects SET lead_may = 'make' WHERE ?1 > 0", 1);
        looked_at();

        let taken = "taken this task up";
        for driver in [Driver::Script, Driver::Named("night-build".into())] {
            p.e.driven_by(t, &driver);
            refused(taken, taken);
            // Given on to the person, who has not said a word to it yet.
            p.e.hand_over(t, &driver, "").unwrap();
            refused(taken, taken);
            p.e.driven_by(t, &Driver::Person);
            looked_at();
        }
    }

    #[test]
    fn a_step_that_makes_items_is_not_entered_again() {
        let on = |enter: Value| json!({"on": {"enter": enter}});
        assert!(runs_anew(&on(json!(["start_agent"]))));
        assert!(!runs_anew(&on(json!([]))));
        assert!(!runs_anew(&on(
            json!([{"create_items": {}}, "start_agent"])
        )));
    }
}
