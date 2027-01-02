//! The agent a step names: put on the task, and what its turn's end sets off. Its start is in `start_agent.rs`.

use super::*;
use crate::engine::combining::Told;

/// How it is said that a step's turn began and did not end well.
pub(super) const NOT_FINISHED: &str = "the agent's turn did not finish";

impl Engine {
    /// Put on the item the agent of the step it is in: the step's `agent`, one of the organization's named agents
    /// as its file is now, or, for a step that names none, the agent the item was made to run as. It is asked
    /// before every turn that starts in the step, whoever starts it (the step's `start_agent`, or a person's
    /// message): the agent of a step the item has left never takes a turn in the next one. Says whether another
    /// agent than the one that ran last is on the item now.
    pub(in crate::engine) fn put_step_agent(
        &self,
        task: &Value,
        step: &Value,
    ) -> Result<AgentPut, String> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .map_err(|r| r.text)?;
        let dir = project.folder();
        let org = self.org_of_task(task_id);
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let was = (text("kind"), text("named_agent"));
        let step_agent = step["agent"].as_str().unwrap_or("");
        let mut now_is = who_runs::who_in(task);
        if !step_agent.is_empty() {
            let unusable =
                |why: String| format!("the step's agent {step_agent:?} cannot be used: {why}");
            self.keep_note_changes();
            let a = agents_page::named_agent(&org, step_agent).map_err(|r| unusable(r.text))?;
            a.check_here(&self.agents()).map_err(unusable)?;
            let Some(entry) = self.agent_of_kind(dir, a.runs_as()) else {
                return Err(unusable(format!(
                    "it runs {}, which this project's tasks cannot run (agent.kinds names what they can)",
                    a.runs_as()
                )));
            };
            if a.mode == "accept-edits" && entry.rules.edits == agent::rules::Answer::Deny {
                return Err(unusable(
                    "it allows file edits, and your rules do not let an agent change files (rules.edits is deny)".into(),
                ));
            }
            let kind = if entry.id == self.agent_for(dir).id {
                String::new()
            } else {
                a.runs_as().to_string()
            };
            // What the task was made to run as is kept the first time a step names another.
            if text("own_agent").is_empty() {
                self.keep_own_agent(task).map_err(|r| r.text)?;
            }
            let own_mode = who_runs::mode_for_a_step(task);
            now_is = BTreeMap::from([
                ("kind", kind),
                ("named_agent", a.id.clone()),
                ("agent_file", self.agent_file_now(&org, &a)),
                ("agent_name", a.name.clone()),
                ("agent_notes", a.instructions.clone()),
                ("agent_learned", a.learned.clone()),
                ("agent_skills", crate::agent_files::skills::told(&a.skills)),
                ("agent_tools", a.tools.join(",")),
                ("agent_messages", a.messages.clone()),
                ("model", a.model.clone()),
                ("effort", a.effort.clone()),
                (
                    "mode",
                    if a.mode.is_empty() {
                        own_mode
                    } else {
                        a.mode.clone()
                    },
                ),
                ("runs_program", who_runs::program_of(&entry)),
            ]);
        } else if let Some(own) = who_runs::own_in(task) {
            now_is = own;
        }
        // The program its model and thinking level are of.
        let ran = self.program_ran(dir, &now_is);
        now_is.insert("runs_program", ran.clone().unwrap_or_default());
        // The same agent on the account `agent.fallback` moved the item to, when the one it runs as reached its
        // usage limit, is not another agent: the item stays on that account afterwards, in its conversation
        // (docs/agents.md), and is not put back on the resting account before every turn only to be moved again.
        // The same where a turn that was stopped as its agent was paused goes on (`Engine::keep_on_account`).
        if now_is.get("named_agent") == Some(&was.1)
            && (self.moved_by_fallback(dir, &was.0, now_is.get("kind").map_or("", |k| k.as_str()))
                || self.stays_on(task, &was.1))
        {
            if let Some(entry) = self.agent_of_kind(dir, &was.0) {
                // That account's program may be another one, which does not know the model the agent names.
                let to = who_runs::RunsAs::of(&was.0, &entry);
                who_runs::put_on(&mut now_is, &to, ran.as_deref());
            }
        }
        self.independent_check(task_id, step, dir, &now_is)?;
        let get = |k: &str| now_is.get(k).cloned().unwrap_or_default();
        let account = self.agent_of_kind(dir, &get("kind")).map(|a| a.id);
        let other_program = self
            .put_agent(task, &now_is, account.as_deref())
            .map_err(|r| r.text)?;
        // Whoever runs must be offered still: the task does not run with another agent or login instead.
        self.agent_of_task(task_id).map_err(|r| r.text)?;
        Ok(AgentPut {
            switched: other_program || was != (get("kind"), get("named_agent")),
            now_is,
        })
    }

    /// The model an agent runs, where it is known: the one it is set to, else the one its account fixes (a
    /// model server's). Empty: the program's own default, which Workroom does not know.
    fn model_known(&self, dir: &str, kind: &str, model: &str) -> String {
        if !model.is_empty() {
            return model.to_string();
        }
        let entry = if kind.is_empty() {
            Some(self.agent_for(dir))
        } else {
            self.agent_of_kind(dir, kind)
        };
        entry
            .and_then(|e| offers::fixed_model(&e))
            .unwrap_or_default()
    }

    /// A step that says `independent_of` takes no turn by an agent that worked the item in one of those steps: the
    /// same named agent (or the item's own, both times), or the same model where both are known. One agent, or one
    /// model, does not check its own work. It holds for every turn that starts in the step, as `put_step_agent`
    /// does, and is said as the reason the item waits for the person. Who ran last in each step is kept when a turn
    /// there is done (`flow_keep_ran`), and everybody whose work of the step was saved as its turn ends, however it does
    /// (`keep_who_wrote`); a step that nobody worked in yet stops nothing.
    pub(super) fn independent_check(
        &self,
        task_id: i64,
        step: &Value,
        dir: &str,
        now_is: &who_runs::Who,
    ) -> Result<(), String> {
        let Some(steps) = step["independent_of"].as_array() else {
            return Ok(());
        };
        let get = |k: &str| now_is.get(k).cloned().unwrap_or_default();
        let agent = get("named_agent");
        let model = self.model_known(dir, &get("kind"), &get("model"));
        let worked = steps.iter().filter_map(Value::as_str).flat_map(|other| {
            let ran = self.flow_kept(task_id, &format!("ran:{other}"));
            let wrote = self.flow_kept(task_id, &format!("wrote:{other}"));
            let all = std::iter::once(ran).chain(wrote.as_array().cloned().unwrap_or_default());
            all.filter(|who| !who.is_null())
                .map(move |who| (other, who))
        });
        for (other, ran) in worked {
            let ran_agent = ran["agent"].as_str().unwrap_or("");
            let ran_model = ran["model"].as_str().unwrap_or("");
            let step_name = ran["step_name"].as_str().unwrap_or(other);
            let who = |id: &str, name: &str| {
                if id.is_empty() {
                    "the item's own agent".to_string()
                } else if name.is_empty() {
                    format!("the agent {id}")
                } else {
                    format!("{name} ({id})")
                }
            };
            if ran_agent == agent {
                return Err(format!(
                    "this step must be done by another agent than {step_name}, and {} worked the item there: give this step another agent, or move the item on yourself",
                    who(ran_agent, ran["agent_name"].as_str().unwrap_or(""))
                ));
            }
            if !model.is_empty() && model == ran_model {
                return Err(format!(
                    "this step must be done on another model than {step_name}, and {} runs {model}, the model that worked the item there: give this step's agent another model, or move the item on yourself",
                    who(&agent, &get("agent_name"))
                ));
            }
        }
        Ok(())
    }

    /// Who took the turn that just ended in the item's step. `independent_check` reads it for steps that must be done by
    /// someone else.
    pub(super) fn flow_keep_ran(&self, task_id: i64) {
        if let Some(ran) = self.who_ran(task_id) {
            let kind = format!("ran:{}", ran["step"].as_str().unwrap_or(""));
            self.flow_keep(task_id, &kind, &ran);
        }
    }

    /// The same of a turn of the step that `wrote` what is in the worktree now, committed or not, before the turn is over
    /// and the item can be moved on. It counts however the turn ends (done, stopped, failed, cut), and beside all who
    /// wrote in the step before it. What Workroom asked for itself is no turn of the step.
    pub(in crate::engine) fn keep_who_wrote(&self, task_id: i64, turn_id: i64, wrote: bool) {
        let own = self
            .row("tasks", task_id)
            .is_ok_and(|t| Self::on_own_workflow(&t));
        if !wrote || !own || self.asked_in(task_id, turn_id)["stays"] == json!(true) {
            return;
        }
        let Some(wrote) = self.who_ran(task_id) else {
            return;
        };
        let kind = format!("wrote:{}", wrote["step"].as_str().unwrap_or(""));
        let kept = self.flow_kept(task_id, &kind);
        let mut all = kept.as_array().cloned().unwrap_or_default();
        all.retain(|w| ["agent", "kind", "model"].iter().any(|k| w[k] != wrote[k]));
        all.push(wrote);
        self.flow_keep(task_id, &kind, &json!(all));
    }

    /// Who the item runs as in its step now: the named agent (empty: the item's own), its account and the model where known.
    fn who_ran(&self, task_id: i64) -> Option<Value> {
        let task = self.task(task_id).ok()?;
        let dir = self
            .row("projects", task.project_id)
            .ok()
            .map(|p| p.folder().to_string())
            .unwrap_or_default();
        let step_name = self
            .version(&task.workflow_sha)
            .ok()
            .and_then(|p| {
                step_of(&p, &task.step).and_then(|s| s["name"].as_str().map(str::to_string))
            })
            .unwrap_or_else(|| task.step.clone());
        Some(
            json!({"step": task.step, "step_name": step_name, "agent": task.named_agent, "agent_name": task.agent_name,
            "kind": task.kind, "model": self.model_known(&dir, &task.kind, &task.model), "ts": now()}),
        )
    }

    /// Whether an item that runs as `now` (a kind or an account) where its agent runs as `kind` got there by
    /// `agent.fallback`: two accounts, both of the list. Only the fallback moves an item between them.
    pub(in crate::engine) fn moved_by_fallback(&self, dir: &str, now: &str, kind: &str) -> bool {
        if now == kind {
            return false;
        }
        let list = self.agents().fallback.clone();
        let account = |k: &str| self.agent_of_kind(dir, k).map(|a| a.id);
        match (account(now), account(kind)) {
            (Some(now), Some(kind)) => now != kind && list.contains(&now) && list.contains(&kind),
            _ => false,
        }
    }

    /// Before a turn that no step's action starts (a person's message, a start by hand, Workroom's own request
    /// to resolve a merge): the agent of the step the item is in takes it, never the one a step before left on
    /// the item. Gives what the agent is told first when it is another one than ran last, since its conversation
    /// is new and it knows nothing of the item. An item on the built-in workflow has one agent, and nothing
    /// changes for it. What it puts on the item is said (`agent_switch_said`) only once the turn has begun: the
    /// caller gives the item back as it was (`agent_back`) when no turn starts.
    pub(in crate::engine) fn agent_for_turn(
        &self,
        task: &Value,
        sid: i64,
        message: &str,
    ) -> R<Option<AgentSwitch>> {
        if !Self::on_own_workflow(task) {
            return Ok(None);
        }
        let parsed = self.version(task["workflow_sha"].as_str().unwrap_or(""))?;
        let Some(step) = step_of(&parsed, task["step"].as_str().unwrap_or("")) else {
            return Ok(None);
        };
        let put = self
            .put_step_agent(task, step)
            .map_err(|why| no(409, format!("the message was not sent: {why}")))?;
        if !put.switched {
            return Ok(None);
        }
        let of = if step["agent"].as_str().is_some_and(|a| !a.is_empty()) {
            "step"
        } else {
            "item"
        };
        self.switch_on(task, sid, message, &put, of).map(Some)
    }

    /// `put` is another agent than ran last on the item: it starts a conversation of its own. Gives what it is told
    /// before `message`, and what is said once its turn has begun. `of` is whose agent it is: the `step`'s, the
    /// `item`'s own, or the `writer` of its work (`writer.rs`).
    pub(in crate::engine) fn switch_on(
        &self,
        task: &Value,
        sid: i64,
        message: &str,
        put: &AgentPut,
        of: &str,
    ) -> R<AgentSwitch> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        self.fresh_conversation(task_id, sid)
            .map_err(|e| no(500, e))?;
        let name = put.now_is.get("agent_name").cloned().unwrap_or_default();
        let earlier = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT COUNT(*) AS n FROM turns u JOIN sessions s ON s.id = u.session_id WHERE s.task_id = ?1",
                    params![task_id],
                )
            })?
            .and_then(|r| r["n"].as_i64())
            .unwrap_or(0)
            > 0;
        let told = switch_told(
            task["title"].as_str().unwrap_or(""),
            task["prompt"].as_str().unwrap_or(""),
            message,
            earlier,
        );
        let recorded = json!({"session": sid, "step": task["step"], "agent": put.now_is.get("named_agent"), "name": name,
            "runs": self.agent_id(task_id), "of": of,
            // What it is told before the message, in full: its conversation is new.
            "new_conversation": true, "told": clip_clean(&told, 6000)});
        let who = if name.is_empty() {
            "The item's agent".to_string()
        } else {
            name
        };
        let shown = if of == "writer" {
            format!("{who} takes this turn, in a conversation of its own: it wrote this work.")
        } else if earlier {
            format!("{who} takes this turn, in a conversation of its own: the agent that worked last was another step's.")
        } else {
            format!("{who} takes this turn, as the agent of the step the item is in.")
        };
        Ok(AgentSwitch {
            told,
            recorded,
            shown,
            earlier,
            goes_on: false,
        })
    }

    /// Say, once its turn has begun, that another agent took the item over: in the record and on the item.
    pub(in crate::engine) fn agent_switch_said(
        &self,
        task_id: i64,
        sid: i64,
        switch: &AgentSwitch,
    ) {
        self.note(task_id, "workroom", "task.agent", switch.recorded.clone());
        self.tell(task_id, sid, &switch.shown);
    }

    /// Who a message a person writes to the item now would go to, for the item's view: the agent (`agent` is a
    /// named agent's id, empty for the project's own), the account it runs with, whether it is the step's agent
    /// or the item's own (`of`), what a step's agent runs with (`model`, `effort`, `mode`), and whether its turn may change the work (`access`). The same rule as
    /// `put_step_agent`, asked without changing anything.
    pub(in crate::engine) fn reply_to(&self, task: &Value) -> Value {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let dir = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()
            .map(|p| p.folder().to_string())
            .unwrap_or_default();
        let account = |kind: &str| {
            self.agent_of_kind(&dir, kind)
                .map_or(Value::Null, |a| json!(a.id))
        };
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let own = own_agent_of(task);
        let item = |access: &str, step: Value| {
            json!({"agent": own["named_agent"], "name": own["agent_name"], "account": account(own["kind"].as_str().unwrap_or("")),
                "of": "item", "access": access, "step": step, "by": "message"})
        };
        if !Self::on_own_workflow(task) {
            return item("write", Value::Null);
        }
        let parsed = self.version(&text("workflow_sha")).ok();
        let step = parsed.as_ref().and_then(|p| step_of(p, &text("step")));
        let Some(step) = step else {
            return item("write", Value::Null);
        };
        let access = Access::of_step(step).word();
        // A step that says what a message sets off: its list is what happens with the message.
        let open = !TaskState::parse(&text("state")).is_some_and(TaskState::closed);
        let listed = step["on"]["comment"]
            .as_array()
            .filter(|a| !a.is_empty() && open && step["final"] != json!(true));
        let by = if listed.is_some() {
            "comment"
        } else {
            "message"
        };
        if let Some(a) = listed.filter(|a| !a.iter().any(|x| x == "start_agent")) {
            let moves = parsed
                .as_ref()
                .and_then(|p| first_move(a, p, &text("step")))
                .map(|target| {
                    let id = target["id"].as_str().unwrap_or("");
                    let name = target["name"]
                        .as_str()
                        .filter(|n| !n.is_empty())
                        .unwrap_or(id);
                    let starts = task_facts::starts_on_enter(target);
                    let agent = if !starts {
                        Value::Null
                    } else {
                        match target["agent"].as_str().filter(|s| !s.is_empty()) {
                            Some(id) => agents_page::named_agent(&self.org_of_task(task_id), id)
                                .ok()
                                .map_or(Value::Null, |a| json!(a.name)),
                            None => own["agent_name"]
                                .as_str()
                                .filter(|s| !s.is_empty())
                                .map_or(Value::Null, |s| json!(s)),
                        }
                    };
                    json!({"step": id, "name": name, "starts": starts, "agent": agent})
                });
            return json!({"agent": null, "name": null, "account": null, "of": "workflow", "access": access,
                "step": step["id"], "by": by, "moves": moves});
        }
        let mut to = match step["agent"].as_str().filter(|a| !a.is_empty()) {
            None => item(access, step["id"].clone()),
            Some(id) => match agents_page::named_agent(&self.org_of_task(task_id), id) {
                Ok(a) => {
                    let mode = if a.mode.is_empty() {
                        who_runs::mode_for_a_step(task)
                    } else {
                        a.mode.clone()
                    };
                    json!({"agent": a.id, "name": a.name, "account": account(a.runs_as()), "of": "step",
                    "access": access, "step": step["id"], "model": a.model, "effort": a.effort, "mode": mode})
                }
                Err(r) => {
                    json!({"agent": id, "name": id, "account": null, "of": "step", "access": access,
                    "step": step["id"], "problem": r.text})
                }
            },
        };
        to["by"] = json!(by);
        to
    }

    /// The end of an author's turn in a task: where its step says what follows a turn, that is carried out with the
    /// outcome the agent's last message reports. A turn that did not finish (it failed, or was stopped) sets
    /// nothing off: the task waits for the person.
    pub(in crate::engine) fn flow_turn_end(
        self: &Arc<Self>,
        task_id: i64,
        turn_id: i64,
        said: &str,
        silence: crate::workflows::Silence,
    ) {
        let own = self
            .row("tasks", task_id)
            .is_ok_and(|t| Self::on_own_workflow(&t));
        if !own {
            self.turn_was_followed(task_id, turn_id);
            return;
        }
        // What Workroom asked for itself was no turn of the step the item is in (`writer.rs`): nothing of the step
        // follows it, and what its agent said and that it ran there stay as they were.
        // Nor does anything follow a turn of the step while another of the step's waits behind it (`turn_behind.rs`): what
        // follows a turn follows that one.
        let steps_own = self.asked_in(task_id, turn_id)["stays"] != json!(true)
            && !self.step_waits_behind(task_id);
        let Some(claim) = self.flow_claim_wait(task_id) else {
            self.flow_stuck(
                task_id,
                "the agent's turn ended while the workflow was still acting on the item, so what follows the turn was not carried out",
            );
            self.turn_was_followed(task_id, turn_id);
            return;
        };
        // Whether the workflow started this turn (`start_agent`, or asking again for an outcome), not a person's
        // message: only such a turn is asked again for an outcome it did not report.
        let ran = self
            .row("tasks", task_id)
            .map_or(Value::Null, |t| Flow::of(&t).0["running"].clone());
        let started_by_flow = ran["action"] == "start_agent";
        // A finished item stays finished: a turn that changed nothing after a reopening ends it merged, back in its
        // final step, and nothing that follows a turn runs on it.
        let listens = self.task(task_id).ok().is_some_and(|t| {
            steps_own
                && t.state != "merged"
                && t.state != "done"
                && self
                    .version(&t.workflow_sha)
                    .ok()
                    .and_then(|p| step_of(&p, &t.step).cloned())
                    .is_some_and(|s| {
                        s["on"]["turn_end"]
                            .as_array()
                            .is_some_and(|a| !a.is_empty())
                    })
        });
        let mut asked_newest = false;
        self.flow_put(task_id, |f| {
            asked_newest = after_update::turn_ended(f, steps_own);
            // One of the step's that waits to start again is under way still, whatever ran in between.
            if steps_own && f["running"]["action"] == "start_agent" {
                f["running"] = Value::Null;
            }
            between::followed(f, turn_id);
            if listens {
                between::acts(f, "turn_end");
            }
        });
        self.turn_is_taken_up(turn_id);
        let turn = self.turn(turn_id).ok();
        let state = turn.as_ref().map_or("", |t| t.state.as_str());
        if let Some(turn) = turn.as_ref().filter(|t| t.state == "done" && steps_own) {
            self.flow_keep_note(task_id, turn, said);
            self.flow_keep_ran(task_id);
        }
        // A message's turn may leave two versions of files open (`combining.rs`): it is done, and what it changed is in no
        // commit that a next step would find, so nothing follows it.
        let open = turn
            .as_ref()
            .is_some_and(|t| t.state == "done" && t.told_combine == Told::Message as i64)
            && self.combining(task_id);
        let reported = outcome_of_turn(said, silence);
        // The step's agent has said its word and the item waits for the check beside it (`beside.rs`): a turn that a
        // message of the person's set off meanwhile takes that word back only by another one.
        let waits = task_facts::is_check(&ran["action"]) && ran["said"].is_object();
        if listens && open {
            self.flow_stuck(
                task_id,
                "two versions of files in this task are not combined yet, and until they are, what this turn changed is not \
                 saved with the task's work yet. So what the step says follows a turn was not carried out, and an outcome the agent gave is not kept. \
                 Have the two versions combined first: press Update, or write a message that asks for it. Then the step can go \
                 on, or be run again",
            );
        } else if listens && waits && (state != "done" || reported.is_err()) {
            // The end of the hold on the item looks at the check.
        } else if listens
            && ran["beside"].is_object()
            && turn
                .as_ref()
                .is_some_and(|t| t.outcome.starts_with(beside::ENDED_EARLY))
        {
            // The check beside it had settled where the item goes, and the end of the hold on the item follows that.
            self.beside_cut(task_id, &ran);
        } else if listens && state != "done" {
            let outcome = turn.as_ref().map(|t| t.outcome.as_str());
            let how = clip_ends(outcome.filter(|o| !o.is_empty()).unwrap_or(state), 300);
            let why = format!(
                "{NOT_FINISHED} ({how}), so what the step says follows a turn was not carried out"
            );
            self.flow_stuck(task_id, &why);
            self.stopped_by_itself(task_id);
        } else if listens {
            let mut chain = Chain::new(Cause::event(format!("turn:{turn_id}"), "turn_end"));
            chain.reported = Some(reported);
            chain.may_ask_again = started_by_flow;
            chain.beside = if waits { ran } else { ran["beside"].clone() };
            // The commit the outcome is about: where the turn left the task's branch. It is followed only
            // while the branch is still there when the outcome is read.
            let (head_start, head_end, commit_sha) = match &turn {
                Some(t) => (
                    t.head_start.as_str(),
                    t.head_end.as_str(),
                    t.commit_sha.as_str(),
                ),
                None => ("", "", ""),
            };
            let wt = self
                .task(task_id)
                .ok()
                .map(|t| PathBuf::from(t.worktree))
                .unwrap_or_default();
            match commit_of_turn(
                head_start,
                head_end,
                commit_sha,
                worktree::parent(&wt, head_end).as_deref(),
            ) {
                Ok(head) => chain.about = Some((head, BY_AGENT)),
                Err(why) => {
                    chain.stale = Some(format!(
                        "the work changed after the agent looked at it: {why}"
                    ))
                }
            }
            // Where the agent asked for the newest version, that comes first: the item's being let go makes the update.
            if !(asked_newest && self.waits_for_update(task_id, &chain)) {
                self.flow_chain(task_id, "turn_end", chain);
            }
        }
        self.flow_done(claim);
    }

    /// What the agent said at the end of a turn, without its outcome line, is kept as the item's note: the step
    /// it was said in, who said it, the turn and the commit the turn ended on. It is shown with the item and
    /// given to the agent of a step that says `show: [last_message]`, so one agent's findings reach the next
    /// with no file in the work to carry them. The record has that it was kept, and its hash.
    pub(super) fn flow_keep_note(&self, task_id: i64, turn: &rows::Turn, said: &str) {
        let Ok(task) = self.task(task_id) else {
            return;
        };
        let text = clip(&message_without_outcome(said), MAX_NOTE);
        // The answer to being asked again for an outcome, when it is no more than the outcome, leaves the note the
        // agent's turn before kept: that one has what it found.
        let flow = Flow::of(&self.row("tasks", task_id).unwrap_or(Value::Null));
        if text.trim().is_empty() && flow.0["asked_again"]["turn"] == json!(turn.id) {
            return;
        }
        let step_id = task.step.clone();
        let step_name = self
            .version(&task.workflow_sha)
            .ok()
            .and_then(|p| {
                step_of(&p, &step_id).and_then(|s| s["name"].as_str().map(str::to_string))
            })
            .unwrap_or_else(|| step_id.clone());
        let note = json!({
            "step": step_id, "step_name": step_name, "agent": task.agent_name, "turn": turn.id,
            "head": turn.head_end, "text": text, "ts": now(),
        });
        self.note(
            task_id,
            &actor_of(&self.org_of_task(task_id), &task.workflow),
            "workflow.note",
            json!({"step": note["step"], "turn": note["turn"], "head": note["head"], "agent": note["agent"],
                "chars": text.chars().count(), "text_sha256": ledger::hex::sha256_hex(&text),
                "principal": format!("turn:{}", note["turn"])}),
        );
        self.flow_keep(task_id, "note", &note);
        self.flow_keep(
            task_id,
            &format!("note:{}", note["step"].as_str().unwrap_or("")),
            &note,
        );
    }
}

/// The step the list's first action moves the item to, where the workflow has it and it is not the step the item is
/// in: after another action the list may end before any later `move_to`.
fn first_move<'a>(listed: &[Value], parsed: &'a Value, now: &str) -> Option<&'a Value> {
    let to = listed.first()?["move_to"].as_str()?;
    (to != now).then(|| step_of(parsed, to)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_move_reads_only_a_leading_move_to_another_known_step() {
        let parsed = json!({"steps": [{"id": "ok"}, {"id": "draft", "name": "Drafting"}]});
        let id = |list: Value| {
            first_move(list.as_array().unwrap(), &parsed, "ok").and_then(|s| s["id"].as_str())
        };
        assert_eq!(id(json!([{"move_to": "draft"}])), Some("draft"));
        assert_eq!(
            id(json!([{"move_to": "draft"}, {"run_command": {"run": "true"}}])),
            Some("draft")
        );
        assert_eq!(id(json!(["wait_for_person", {"move_to": "draft"}])), None);
        assert_eq!(id(json!([{"move_to": "missing"}])), None);
        assert_eq!(id(json!([{"move_to": "ok"}])), None);
    }
}
