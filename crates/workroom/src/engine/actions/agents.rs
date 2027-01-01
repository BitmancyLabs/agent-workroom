//! The agent a step names: put on the task, started on its turn, and what its turn's end sets off.

use super::*;
use crate::engine::combining::Told;
use crate::workflows::RUN_CHECK;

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
    fn independent_check(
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
        let step = self
            .version(&text("workflow_sha"))
            .ok()
            .and_then(|p| step_of(&p, &text("step")).cloned());
        let Some(step) = step else {
            return item("write", Value::Null);
        };
        let access = Access::of_step(&step).word();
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
        if listed.is_some_and(|a| !a.iter().any(|x| x == "start_agent")) {
            return json!({"agent": null, "name": null, "account": null, "of": "workflow", "access": access,
                "step": step["id"], "by": by});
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

    /// Put the step's agent on the task and begin a turn, as a person's start or follow-up does. Whoever the step
    /// names is one of the organization's named agents as its file is now; a step that names none runs as the
    /// agent the task was made to run as. When no turn starts (its prompt file cannot be read, "Before you start"
    /// is not accepted, the turn is refused), the item's agent and its conversation are given back as they were:
    /// nothing of an agent that never ran stays on the item. The person's message is then the chain's again, as it was.
    pub(super) fn act_start_agent(
        self: &Arc<Self>,
        at: &At,
        chain: &mut Chain,
    ) -> Result<(), String> {
        let task = self.row("tasks", at.task_id).map_err(|r| r.text)?;
        if self.beside_needs_no_agent(at, chain, &task) {
            return Ok(());
        }
        let session = self.author_session(at.task_id).ok();
        let said = chain.comment.clone();
        let started = self.start_step_agent(at, chain);
        if started.is_err() {
            self.agent_back(&task, session.as_ref());
            chain.comment = said;
        }
        started
    }

    /// What the person said in a cut turn of the step's run before is told as what they say now, and not as earlier words too:
    /// that turn is dropped, and gives them back, before the earlier ones are read.
    fn words_of_the_cut_turn_first(&self, task_id: i64) {
        let sql = "SELECT 1 FROM resume_after_limit WHERE task_id = ?1 AND extra LIKE '%said\":[%'";
        if let Ok(Some(_)) = self.db(|c| db::one(c, sql, params![task_id])) {
            self.drop_cut(task_id, true);
        }
    }

    pub(super) fn start_step_agent(
        self: &Arc<Self>,
        at: &At,
        chain: &mut Chain,
    ) -> Result<(), String> {
        let task_id = at.task_id;
        let task = self.row("tasks", task_id).map_err(|r| r.text)?;
        if self.running_session(task_id).map_err(|r| r.text)?.is_some() {
            return Err(
                "a turn is running in this item already, so the step's agent was not started: a turn is never started over another"
                    .into(),
            );
        }
        if beside::check_of(&at.step) == Some(RUN_CHECK) {
            self.needs_a_check(task_id)?;
        }
        let org = self.org_of_task(task_id);
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let put = self.put_step_agent(&task, &at.step)?;
        let get = |k: &str| put.now_is.get(k).cloned().unwrap_or_default();

        // What the agent is told: the step's prompt file as it is now, kept under its hash.
        let mut parts: Vec<String> = Vec::new();
        let mut prompt = Value::Null;
        if let Some(path) = at.step["prompt"].as_str() {
            let root = crate::orgs::root()
                .ok_or("there is no settings folder, so the step's prompt cannot be read")?;
            let file =
                crate::workflows::prompt_in(&crate::orgs::folder_of(&root, &org), &org, path)?;
            let said = std::fs::read_to_string(&file)
                .map_err(|e| format!("prompt {path:?} cannot be read: {e}"))?;
            let sha = ledger::hex::sha256_hex(&said);
            let new = self
                .db(|c| {
                    db::exec(
                        c,
                        "INSERT OR IGNORE INTO workflow_prompts (sha, org, path, text, created_ts) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![sha, org, path, said, now()],
                    )
                })
                .map_err(|r| r.text)?;
            if new > 0 {
                // The record gets each text once, in full: what an agent was told is there to read.
                self.rec(
                    &at.actor,
                    "workflow.prompt",
                    &format!("workflow/{org}/{}", at.workflow),
                    json!({"org": org, "path": path, "sha": sha, "text": said}),
                )
                .map_err(|e| {
                    let _ = self.db(|c| db::exec(c, "DELETE FROM workflow_prompts WHERE sha = ?1", params![sha]));
                    format!("the step's prompt could not be written to the record ({e}), so the agent was not started")
                })?;
            }
            prompt = json!({"path": path, "sha": sha});
            if !said.trim().is_empty() {
                parts.push(said.trim().to_string());
            }
        }
        // A step that only reads says so to its agent each time, whichever conversation this turn goes on in. One that
        // lets it try things says so with every turn, also one a person's message starts (`tell_first`).
        let access = Access::of_step(&at.step);
        if access.read_only() {
            parts.push(
                "This step only reads the work: your working folder is read-only in this turn, nothing you write is kept, and nothing is committed. Say what you found in your last message."
                    .to_string(),
            );
        }
        if let Some(check) = beside::check_of(&at.step) {
            parts.push(beside::told(check));
        }
        let sid = self
            .worktree_and_session(task_id, &at.actor)
            .map_err(|r| r.text)?;
        // Another agent than the one that ran last does not go on in that one's conversation, but in its own where it
        // wrote the work a short while ago. It is told the item all the same: a program that cannot find that
        // conversation starts a new one.
        if put.switched || at.step["conversation"] == crate::workflows::CONVERSATION_NEW {
            self.fresh_conversation(task_id, sid)?;
        }
        let comes_back = put.switched && self.comes_back(task_id, sid).map_err(|r| r.text)?;
        if comes_back {
            parts.push(WROTE_IT.to_string());
        }
        // The same agent, whose conversation is too old to go on in: a new one too, once the turn begins (`Extra::fresh`).
        let old = self.ended_long_ago(task_id, sid, access);
        let long_ago = !put.switched && old.map_err(|r| r.text)?;
        if long_ago && self.flow_kept(task_id, writer::WROTE)["agent"] == get("named_agent") {
            parts.push(WROTE_IT_EARLIER.to_string());
        }
        // It had the item before and its conversation is empty, whatever the reason: another agent's turn lay between, or the
        // turn that began it was cut before its first word. Or the turn's start empties it, by a move to another account,
        // which tells the item itself.
        let moves = !put.switched && self.fallback_to(task_id).is_some();
        let session = self.row("sessions", sid).map_err(|r| r.text)?;
        let empty = session["agent_session"].as_str().unwrap_or("").is_empty();
        let back_anew = (empty || moves)
            && !access.keeps_nothing()
            && at.step["conversation"] != crate::workflows::CONVERSATION_NEW
            && self.was_here(task_id).map_err(|r| r.text)?;
        let new = long_ago || empty;
        let told_item = comes_back || new;
        if told_item {
            parts.push(format!("The item: {}\n\n{}", text("title"), text("prompt")));
        }
        if let Some(came) = chain.came.take() {
            parts.push(came);
        }
        // What the step asks to have added (`show`), in the order it names them. Each is said to be what it is:
        // the work, another agent's words, a command's output. None of it is the person's instruction.
        let mut shown: Vec<Value> = Vec::new();
        let told_check = std::mem::take(&mut chain.told_check);
        let told_command = chain.command.is_some() && !told_check;
        if let Some(command) = chain.command.take() {
            parts.push(command);
        }
        let now_task = self.row("tasks", task_id).map_err(|r| r.text)?;
        let shows = |word: &str| {
            at.step["show"]
                .as_array()
                .is_some_and(|l| l.iter().any(|w| w == word))
        };
        let before_shown = parts.len();
        // The note of a turn is told once in a start: by `since_last`, else by `last_message`, else among `notes`.
        let mut since = shows("since_last")
            .then(|| self.since_last(&now_task, at.step_id()))
            .flatten();
        // Where the item's change stands in what is told, for a start again after a restart (`shown_change.rs`).
        let mut changes: Vec<Value> = Vec::new();
        let told_turns: Vec<Value> = since.iter().map(|(_, s, _)| s["turn"].clone()).collect();
        for what in at.step["show"].as_array().into_iter().flatten() {
            match what.as_str().unwrap_or("") {
                "since_last" => {
                    if let Some((told, what, at)) = since.take() {
                        parts.push(told);
                        changes.extend(at.and_then(|at| shown_change::last_of(&parts, at, &what)));
                        shown.push(what);
                    }
                }
                "diff" => {
                    let wt = Path::new(now_task["worktree"].as_str().unwrap_or(""));
                    let task = self.counted(now_task.clone());
                    let base = task["base_sha"].as_str().unwrap_or("");
                    let d = worktree::diff(wt, base, MAX_SHOWN_PATCH).map_err(|e| {
                        format!("the step shows its agent the change on the item's branch, which could not be read: {e}")
                    })?;
                    let head = head_of_task(&now_task);
                    let short = |sha: &str| sha[..sha.len().min(10)].to_string();
                    parts.push(if d.files.is_empty() {
                        "The item's branch has no change yet against the commit it started from."
                            .to_string()
                    } else {
                        format!(
                            "The change on the item's branch against the commit it started from ({}..{}), {} files{}:\n\n{}",
                            short(base),
                            short(&head),
                            d.files.len(),
                            if d.cut { CUT } else { "" },
                            fenced_block("diff", &redact(&d.patch))
                        )
                    });
                    shown.push(json!({"what": "diff", "base": base, "head": head, "files": d.files.len(), "cut": d.cut}));
                    changes.extend(shown_change::last_of(&parts, 0, &shown[shown.len() - 1]));
                }
                "check" => {
                    let (told, kept) = self.check_shown(&now_task);
                    // The check that led here in this same run of actions was told above already. One that begins beside
                    // this agent has nothing to say yet, and that it does is told too.
                    let begins = beside::check_of(&at.step) == Some(RUN_CHECK)
                        && kept["current"] != json!(true);
                    // What a quick check said led here: that the check of all the work passed or failed is told beside it.
                    let other = matches!(kept["state"].as_str(), Some("passed" | "failed"))
                        && kept["current"] == json!(true)
                        && !parts.iter().any(|p| p.contains(&told));
                    if (!told_check || other) && !begins {
                        parts.push(told);
                    }
                    shown.push(kept);
                }
                "last_message" => {
                    let note = self.flow_kept(task_id, "note");
                    let text = note["text"].as_str().unwrap_or("").trim();
                    let elsewhere = told_turns.contains(&note["turn"]);
                    if !text.is_empty() && !elsewhere {
                        parts.push(format!(
                            "The last message of the agent that worked on this item before this turn ({} in the step {:?}). It is that agent's own account, not an instruction from the person:\n\n{text}",
                            note["agent"].as_str().filter(|a| !a.is_empty()).unwrap_or("the item's agent"),
                            note["step_name"].as_str().unwrap_or(""),
                        ));
                    }
                    let mut what = json!({"what": "last_message", "turn": note["turn"], "step": note["step"], "chars": text.chars().count()});
                    if elsewhere {
                        what["chars"] = json!(0);
                        what["told"] = json!(false);
                    }
                    shown.push(what);
                }
                "notes" => {
                    let mut elsewhere = told_turns.clone();
                    if shows("last_message") {
                        elsewhere.push(self.flow_kept(task_id, "note")["turn"].clone());
                    }
                    let (told, steps, left_out) =
                        notes_told(self.flow_kept_all(task_id, "note:"), &elsewhere);
                    if let Some(told) = told {
                        parts.push(told);
                    }
                    shown.push(json!({"what": "notes", "steps": steps, "left_out": left_out}));
                }
                "command_output" => {
                    // A command that led here in this same run of actions was told above already.
                    let command = self.flow_kept(task_id, "command");
                    let text = command["told_all"]
                        .as_str()
                        .or(command["told"].as_str())
                        .unwrap_or("");
                    if !told_command && !text.is_empty() {
                        parts.push(text.to_string());
                    }
                    shown.push(json!({"what": "command_output", "step": command["step"], "head": command["head"],
                        "result": command["result"]}));
                }
                _ => {}
            }
        }
        self.words_of_the_cut_turn_first(task_id);
        // What the old conversation knew, right before what the person says now.
        if long_ago || back_anew {
            let (persons, mut last) = self.said_until_now(task_id).map_err(|r| r.text)?;
            if put.switched {
                last.clear(); // another agent's
            } else if !long_ago {
                // That is of the last turn alone, and a cut one said nothing.
                last = self.own_last(task_id).map_err(|r| r.text)?;
            }
            let last = crate::workflows::message_without_outcome(&last);
            let there = format!("\n\n{last}");
            let shown_already = parts[before_shown..].iter().any(|p| p.contains(&there));
            parts.extend(persons_told(&persons));
            if !last.is_empty() && !shown_already {
                let over = last.chars().count().saturating_sub(MAX_OWN_LAST);
                let end: String = last.chars().skip(over).collect();
                parts.push(format!("{OWN_LAST}\n\n{end}"));
            }
        }
        // The person's reason for the outcome they chose by hand, when they gave one and no agent was told yet.
        let choice = self.flow_kept(task_id, "choice");
        let chose = outcomes::choice_told(&choice);
        let own = parts.len();
        if let Some(chose) = &chose {
            parts.push(chose.clone());
        }
        let mut extra = composer::Extra::default();
        let mut apart = composer::Apart::default();
        if let Some((comment, with)) = chain.comment.take() {
            // It waited, and the words of the choice came after it.
            let at = with.ahead.as_ref().map_or(parts.len(), |_| own);
            parts.insert(at, format!("The person wrote:\n\n{comment}"));
            extra = with.clone();
            apart.said = Some((comment, with));
        }
        let persons = own..parts.len();
        // The item's text goes with what the person attached to it when it was made.
        if told_item {
            apart.extra = self.task_attached(task_id);
            extra.add(apart.extra.clone());
        }
        (extra.fresh, apart.extra.fresh) = (long_ago, long_ago);
        let go_on = || format!("Go on with the item: {}", text("title"));
        if parts.is_empty() {
            parts.push(go_on());
        }
        let words = beside::agents_words(&at.step);
        let asks = at.step["on"]["turn_end"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == "use_outcome"));
        if asks && !words.is_empty() {
            parts.push(format!(
                "When you are done, end your last message with one line of its own, `{OUTCOME_LINE}word`, where the word is one of: {}.",
                words.join(", ")
            ));
        }
        let told = parts.join("\n\n");
        // Where the turn has to wait, it is kept without what the person said, which stays with the item until it begins.
        let mut told_sha = ledger::hex::sha256_hex(&told);
        let mut waits_sha = told_sha.clone();
        let mut ends = vec![told.len()];
        if !persons.is_empty() {
            parts.drain(persons);
            if own == 0 {
                parts.insert(0, go_on());
            }
            apart.prompt = parts.join("\n\n");
            apart.chose = chose.clone();
            waits_sha = ledger::hex::sha256_hex(&apart.prompt);
            ends.push(apart.prompt.len());
            extra.apart = Some(Box::new(apart));
        }
        self.keep_shown_change(&now_task, &told, &ends, &changes);
        // The commit the turn starts on: its outcome will be about the work from here.
        let head = self.head_now(task_id);
        // Written before the turn starts: a Workroom that starts and finds it knows a turn of the workflow's was
        // under way, and runs nothing again.
        let step_id = at.step_id().to_string();
        let beside = self.beside_begins(at, chain);
        self.flow_put(task_id, |f| {
            f["waiting"] = json!("");
            f["why"] = json!("");
            f["running"] = json!({"action": "start_agent", "step": step_id, "since": now(), "head": head, "beside": beside});
        });
        // The step's agent is on the item and its turn is not in the line yet, where one of an earlier step may wait: a test
        // holds it here.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_STEP_STARTS_HOLD"));
        match self.begin_turn_with(sid, &told, &at.actor, extra) {
            Ok(turn) => {
                if matches!(turn, turn_line::IN_LINE | restart::HELD) {
                    told_sha = waits_sha;
                } else if chose.is_some() {
                    // Told once, now that the turn has begun: the next agent is not told it again.
                    self.flow_keep(task_id, "choice", &json!({}));
                    shown.push(json!({"what": "choice", "word": choice["word"],
                        "chars": choice["message"].as_str().unwrap_or("").chars().count()}));
                }
                self.flow_log(
                    at,
                    chain,
                    "start_agent",
                    "started",
                    &format!(
                        "{} {}",
                        match turn {
                            turn_line::IN_LINE => "waits in line to start",
                            restart::HELD => "starts, once Workroom has restarted,",
                            _ => "started",
                        },
                        if get("agent_name").is_empty() { "the task's agent".to_string() } else { get("agent_name") }
                    ),
                    json!({"turn": turn, "session": sid, "agent": get("named_agent"), "runs": self.agent_id(task_id),
                        "new_conversation": new,
                        "prompt": prompt, "told_sha256": told_sha, "head": head, "shown": shown,
                        "access": access.word()}),
                );
                // Workroom is about to restart, which would cut it: it runs once the agent has said its word.
                if turn != restart::HELD {
                    self.beside_starts(task_id);
                }
                Ok(())
            }
            Err(refused) => {
                self.flow_put(task_id, |f| f["running"] = Value::Null);
                Err(format!(
                    "the step's agent could not be started: {}",
                    refused.text
                ))
            }
        }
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
            self.flow_stuck(
                task_id,
                &format!(
                    "the agent's turn did not finish ({}), so what the step says follows a turn was not carried out",
                    clip_ends(turn.as_ref().map(|t| t.outcome.as_str()).filter(|o| !o.is_empty()).unwrap_or(state), 300)
                ),
            );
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

/// The person's earlier words for an agent that starts anew, each with its time: at most MAX_PERSON_EARLIER characters in
/// all, the oldest left out first, and it says how many.
fn persons_told(said: &[(i64, String)]) -> Option<String> {
    let mut room = MAX_PERSON_EARLIER - PERSON_EARLIER.chars().count() - 60;
    let mut told = String::new();
    for (i, (ts, text)) in said.iter().rev().enumerate() {
        // Cut so that one alone always has room.
        let (at, text) = (crate::cron::utc_text(*ts), clip(text, 5000));
        let one = format!("\n\n{at}:\n\n{text}");
        let Some(left) = room.checked_sub(one.chars().count()) else {
            told = format!("\n\n({} older left out for length){told}", said.len() - i);
            break;
        };
        (room, told) = (left, one + &told);
    }
    (!said.is_empty()).then(|| format!("{PERSON_EARLIER}{told}"))
}

/// What `show: [notes]` tells an agent: the last note kept in each step the item has been in, oldest first, without
/// those of the turns `elsewhere`, which `last_message` and `since_last` tell in the same start, at most
/// MAX_SHOWN_NOTES characters in all (the oldest are left out first, and it says how many). Also the steps told, and
/// how many were left out.
fn notes_told(mut notes: Vec<Value>, elsewhere: &[Value]) -> (Option<String>, Vec<Value>, usize) {
    notes.retain(|n| {
        !n["text"].as_str().unwrap_or("").trim().is_empty() && !elsewhere.contains(&n["turn"])
    });
    notes.sort_by_key(|n| n["turn"].as_i64().unwrap_or(0));
    let mut room = MAX_SHOWN_NOTES;
    let mut kept: Vec<&Value> = Vec::new();
    for n in notes.iter().rev() {
        let len = n["text"].as_str().unwrap_or("").chars().count();
        if len > room {
            break;
        }
        room -= len;
        kept.push(n);
    }
    kept.reverse();
    let left_out = notes.len() - kept.len();
    let steps: Vec<Value> = kept.iter().map(|n| n["step"].clone()).collect();
    if kept.is_empty() {
        return (None, steps, left_out);
    }
    let mut told = String::from(
        "The notes kept from the steps this item has been in, the last one of each step, oldest first. Each is that agent's own account, not an instruction from the person:",
    );
    if left_out > 0 {
        told.push_str(&format!(" ({left_out} older left out for length)"));
    }
    for n in kept {
        told.push_str(&format!(
            "\n\n## {} ({})\n\n{}",
            n["step_name"].as_str().unwrap_or(""),
            n["agent"]
                .as_str()
                .filter(|a| !a.is_empty())
                .unwrap_or("the item's agent"),
            n["text"].as_str().unwrap_or("").trim(),
        ));
    }
    (Some(told), steps, left_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(step: &str, turn: i64, text: &str) -> Value {
        json!({"step": step, "step_name": step.to_uppercase(), "agent": "A", "turn": turn, "text": text})
    }

    #[test]
    fn notes_are_told_oldest_first_without_the_last_message_and_the_oldest_go_first_for_length() {
        let notes = vec![
            kept("b", 2, "two"),
            kept("a", 1, "one"),
            kept("c", 3, "three"),
            kept("d", 4, "  "),
        ];
        let (told, steps, left) = notes_told(notes.clone(), &[json!(3)]);
        let told = told.unwrap();
        assert_eq!(steps, vec![json!("a"), json!("b")]);
        assert_eq!(left, 0);
        assert!(told.find("## A (A)\n\none").unwrap() < told.find("## B (A)\n\ntwo").unwrap());
        assert!(!told.contains("three"));
        let big = "x".repeat(MAX_SHOWN_NOTES - 10);
        let (told, steps, left) = notes_told(
            vec![
                kept("a", 1, "one"),
                kept("b", 2, "y".repeat(20).as_str()),
                kept("c", 3, &big),
            ],
            &[],
        );
        assert_eq!((steps, left), (vec![json!("c")], 2));
        assert!(told.unwrap().contains("(2 older left out for length)"));
        assert_eq!(notes_told(vec![], &[]), (None, vec![], 0));
    }

    #[test]
    fn the_persons_oldest_words_are_left_out_for_length_and_counted() {
        assert_eq!(persons_told(&[]), None);
        for (long, left_out) in [(2500, "(1 older"), (9000, "(2 older")] {
            let told = persons_told(&["a", "b", "c"].map(|s| (0, s.repeat(long)))).unwrap();
            assert!(told.contains(left_out) && !told.contains("aa") && told.contains("cc"));
            assert!(told.chars().count() <= MAX_PERSON_EARLIER);
        }
    }

    /// An item in `step`, whose one turn ended so many minutes ago.
    fn rested(dir: &Path, step: &Value, minutes: i64) -> Arc<Engine> {
        // A second account of `agent.fallback`, for an item whose own one rests.
        let more = "kinds = \"claude,b\"\nfallback = \"claude,b\"\n[accounts.b]\nkind = \"claude\"\n[machine]\nturns = \"1\"\n";
        let e = crate::engine::tests::engine_in(dir, more);
        // Its folder is one git can read, else no turn of its starts.
        let made = std::process::Command::new("git")
            .args(["init", "-q"])
            .arg(dir)
            .status();
        assert!(made.unwrap().success());
        let facts = crate::consent::Facts::of_agents(&e.agents(), &e.home);
        e.accept_consent(&crate::consent::hash(&facts)).unwrap();
        let parsed = json!({"steps": [step]});
        let sql = format!(
            "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'w', '', '{parsed}', 1); \
             INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, workflow, workflow_sha, step, worktree) \
             VALUES (1, 1, 'Bread', 'About bread.', 'idle', 1, 'w', 'w1', 'build', '{}'); \
             INSERT INTO sessions (id, task_id, role, agent, state, created_ts, agent_session) VALUES (1, 1, 'author', 'claude', 'idle', 1, 'old'); \
             INSERT INTO turns (session_id, prompt, request, state, started_ts, ended_ts) VALUES (1, 'Cut.', 'No lard.', 'done', 1, {});",
            dir.display(),
            now() - minutes * 60
        );
        e.db(|c| {
            project_folder::for_a_test(c, "p", "/nonexistent/p")?;
            c.execute_batch(&sql).map_err(|e| e.to_string())
        })
        .unwrap();
        e
    }

    /// Each agent whose work of the step was saved is one who wrote it, whatever became of its turn, and one that came after
    /// them and wrote nothing takes nobody's place.
    #[test]
    fn nobody_who_wrote_in_a_step_checks_it_however_their_turn_ended() {
        let dir = testdir::TestDir::new("wr", "who-wrote");
        let e = rested(&dir, &json!({"id": "build", "name": "Build"}), 1);
        let on = |agent: &str| {
            let sql = "UPDATE tasks SET named_agent = ?1 WHERE id = 1";
            e.db(|c| db::exec(c, sql, params![agent])).unwrap();
        };
        for (agent, wrote) in [("one", true), ("two", true), ("one", true), ("idle", false)] {
            on(agent);
            e.keep_who_wrote(1, 1, wrote);
        }
        on("last");
        e.flow_keep_ran(1);
        let check = json!({"id": "check", "independent_of": ["build"]});
        let may = |agent: &str| {
            let who = who_runs::Who::from([("named_agent", agent.to_string())]);
            e.independent_check(1, &check, "", &who)
        };
        for agent in ["one", "two", "last"] {
            let why = may(agent).unwrap_err();
            assert!(why.contains("another agent than Build"), "{agent}: {why}");
        }
        assert_eq!(may("idle"), Ok(()));
        assert_eq!(e.flow_kept(1, "wrote:build").as_array().unwrap().len(), 2);
    }

    /// The step's turn waits in line, as the caller has taken the machine's one place: what its agent is told can be read.
    fn started(e: &Arc<Engine>, step: Value) -> Value {
        let at = At {
            task_id: 1,
            actor: "workflow:default/w".into(),
            workflow: "w".into(),
            sha: "w1".into(),
            parsed: json!({"steps": [step]}),
            step,
            trigger: "enter".into(),
        };
        let mut chain = Chain::new(Cause::person("move"));
        e.act_start_agent(&at, &mut chain).unwrap();
        let row = e.db(|c| db::one(c, "SELECT prompt, extra FROM turn_line", []));
        row.unwrap().expect("it waits in line")
    }

    #[test]
    fn an_agent_that_starts_anew_after_anothers_turn_is_told_the_persons_earlier_words() {
        // Known by its name, or, renamed since, as the one that wrote the work: that goes on only where a conversation is kept.
        for (minutes, conversation, known, earlier) in [
            (61, "own", "name", true),
            (59, "own", "name", true),
            (61, "new", "name", false),
            (61, "own", "wrote", true),
            (59, "own", "wrote", true),
            (59, "own", "goes on", false),
            (61, "own", "", false),
        ] {
            let dir = testdir::TestDir::new("wr", "back-again");
            let step = json!({"id": "build", "conversation": conversation, "on": {"enter": ["start_agent"]}});
            let e = rested(&dir, &step, minutes);
            let shown = e.speaker(1);
            let first = if known == "name" { &shown } else { "Planner" };
            if ["wrote", "goes on"].contains(&known) {
                let there = if known == "wrote" { "" } else { "old" };
                let wrote = json!({"agent": "", "ts": now() - minutes * 60, "conversation": there,
                    "account": e.agent_id(1), "program": "claude"});
                e.flow_keep(1, "wrote", &wrote);
            }
            for (kind, data) in [
                ("prompt", json!({"agent": first, "turn": 1})),
                ("answer", json!({"answers": {"Which oven?": "Big."}})),
                ("say", json!({"text": "Built."})),
                ("note", json!({"moved": {"message": "No lard."}})),
                ("prompt", json!({"agent": "Reviewer", "turn": 2})),
                ("say", json!({"text": "Fine."})),
                ("note", json!({"moved": {"message": "Shorter."}})), // this round's
            ] {
                e.emit(1, 1, kind, data);
            }
            let sql = "UPDATE tasks SET named_agent = 'reviewer', agent_name = 'Reviewer', own_agent = '{\"kind\": \"\"}'";
            e.db(|c| db::exec(c, sql, [])).unwrap();
            let _taken = e.place(2, "claude", true, &Default::default()).unwrap();
            let row = started(&e, step);
            let told = row["prompt"].as_str().unwrap();
            assert_eq!(told.contains(WROTE_IT), known == "goes on", "{told}");
            for words in ["the person answered: Big.", "No lard."] {
                let times = told.matches(words).count();
                assert_eq!(times, usize::from(earlier), "{words}: {told}");
            }
            assert!(told.contains("The item: Bread"), "{told}");
            for words in ["Shorter.", "Built.", "Fine.", OWN_LAST] {
                assert!(!told.contains(words), "{words}: {told}");
            }
            assert!(e.out_of_line(1).unwrap());
        }
    }

    #[test]
    fn a_new_conversation_cut_before_its_first_word_is_told_the_same_when_it_starts_again() {
        // Who had the turn before the cut one, if anyone. "rests": the turn's start empties the conversation, by a move.
        let cases = ["own own", "own new", "Reviewer own", " own", "own rests"];
        for (before, conversation) in cases.map(|c| c.split_once(' ').unwrap()) {
            let dir = testdir::TestDir::new("wr", "cut-anew");
            let step = json!({"id": "build", "conversation": conversation, "on": {"enter": ["start_agent"]}});
            let e = rested(&dir, &step, 61);
            let own = e.speaker(1);
            let moved = |said: &str| json!({"moved": {"message": said}});
            if !before.is_empty() {
                let agent = if before == "own" { &own } else { before };
                e.emit(1, 1, "note", moved("No lard."));
                e.emit(1, 1, "prompt", json!({"agent": agent, "turn": 1}));
                e.emit(1, 1, "say", json!({"text": "Built."}));
                e.flow_keep(1, "note", &json!({"turn": 1, "text": "Built."}));
                // A later turn that kept no note, as one that combines, and that a limit then cut.
                e.emit(1, 1, "prompt", json!({"agent": agent, "turn": 1}));
                e.emit(1, 1, "say", json!({"text": "Combined."}));
                e.emit(1, 1, "say", json!({"text": "At its limit."}));
                let refused = json!({"text": "At its limit.", "is_error": true});
                e.emit(1, 1, "result", refused);
                e.emit(1, 1, "note", moved("Shorter."));
            }
            // The step starts it anew, and the person stops it before its conversation has a name.
            e.emit(1, 1, "prompt", json!({"agent": own, "turn": 2}));
            let sql = match conversation {
                "rests" => "INSERT INTO account_rest (account, until, kind, since) VALUES ('claude', 9999999999, '', 1)",
                _ => "UPDATE sessions SET agent_session = ''",
            };
            e.db(|c| db::exec(c, sql, [])).unwrap();
            let _taken = e.place(2, "claude", true, &Default::default()).unwrap();
            let row = started(&e, step);
            let told = row["prompt"].as_str().unwrap();
            let earlier = !before.is_empty() && conversation != "new";
            for words in [PERSON_EARLIER, "No lard.", "Shorter."] {
                let times = told.matches(words).count();
                assert_eq!(times, usize::from(earlier), "{words}: {told}");
            }
            for words in [OWN_LAST, "Combined."] {
                let times = told.matches(words).count();
                let its_own = earlier && before == "own";
                assert_eq!(times, usize::from(its_own), "{words}: {told}");
            }
            assert!(!told.contains("Built.") && !told.contains("At its limit."));
            // What is told of a move tells the item too.
            assert_eq!(told.contains("The item: Bread"), conversation != "rests");
            assert!(e.out_of_line(1).unwrap());
        }
    }

    #[test]
    fn a_step_starts_the_same_agent_in_a_new_conversation_once_its_last_ended_an_hour_ago() {
        for (minutes, wrote) in [(61, "wrote"), (61, "other"), (59, "wrote")] {
            let dir = testdir::TestDir::new("wr", "starts-again");
            // One of them shows the last message anyway.
            let show = if wrote == "other" { "last_message" } else { "" };
            let step = json!({"id": "build", "show": [show], "on": {"enter": ["start_agent"]}});
            let e = rested(&dir, &step, minutes);
            // When the work was written is not the time that counts.
            e.flow_keep(1, wrote, &json!({"agent": "", "ts": 1}));
            // Two earlier rounds with words of the person, a cut turn started again, its answer, and this round's words.
            let asks = format!("{} Which oven?", "x".repeat(4000));
            let card = |said: &str, answers: Value| json!({"decision": said, "answers": answers});
            let two = json!({"Which flour?": "Rye.", "How long?": "An hour."});
            for (kind, data) in [
                ("prompt", json!({"by": "person", "text": "No lard."})),
                ("say", json!({"text": "Without lard."})),
                ("note", json!({"moved": {"message": "Shorter."}})),
                ("answer", card("allow", two)),
                ("answer", card("deny", json!({"Which nuts?": "None."}))),
                ("answer", json!({"tool": "Bash", "answers": {}})),
                ("note", json!({"text": "A note of Workroom's."})),
                ("prompt", json!({"by": "person", "turn": 1, "text": "Cut."})),
                ("say", json!({"text": format!("{asks}\nOUTCOME: ask")})),
                ("note", json!({"moved": {"message": "The big one."}})),
                ("answer", card("allow", json!({"Salt?": "A pinch."}))), // written down late
            ] {
                e.emit(1, 1, kind, data);
            }
            e.flow_keep(1, "note", &json!({"turn": 1, "text": asks}));
            for access in [Access::Reads, Access::Tries] {
                assert!(!e.ended_long_ago(1, 1, access).unwrap(), "as before");
            }
            let _taken = e.place(2, "claude", true, &Default::default()).unwrap();
            let row = started(&e, step);
            let anew = minutes > 60;
            let told = row["prompt"].as_str().unwrap();
            // The person's earlier words in their order, answers too, and its own last ones once, whoever tells them.
            let flour = "Asked \"Which flour?\", the person answered: Rye.";
            let long = "Asked \"How long?\", the person answered: An hour.";
            let salt = "Asked \"Salt?\", the person answered: A pinch.";
            let others = ["The item: Bread", "No lard.", "Shorter.", "Which oven?"];
            for words in others.into_iter().chain([flour, long, salt]) {
                let times = told.matches(words).count();
                assert_eq!(times, usize::from(anew), "{words}: {told}");
            }
            assert!(told.find("No lard.") <= told.find("Shorter."));
            assert!(told.find("Shorter.") <= told.find("Rye."));
            for words in "Cut.|Without lard.|Workroom's|The big one.|Which nuts?|Bash".split('|') {
                assert!(!told.contains(words), "{words}: {told}");
            }
            // One that did not write the work is not told that it did. Of a long last message the end is told.
            let its_own = anew && wrote == "wrote";
            for words in [WROTE_IT_EARLIER, OWN_LAST] {
                assert_eq!(told.contains(words), its_own, "{told}");
            }
            assert_eq!(told.contains(&"x".repeat(4000)), anew && !its_own);
            let kept = composer::Extra::whole_in(&row);
            assert_eq!(kept.fresh, anew, "its start, later, clears it");
            // Taken out of the line, it leaves the conversation there was: the next message goes on in it.
            assert!(e.out_of_line(1).unwrap());
            assert_eq!(e.row("sessions", 1).unwrap()["agent_session"], "old");
        }
    }
}
