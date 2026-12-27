//! A session: the answers to what its agent asks, and the fence it runs behind.

use super::how_runs::{open_path, NoSandbox};
use super::no_sandbox::server_at;
use super::*;
use crate::keys;
use crate::settings::sandbox_off::{Began, Runs};

impl Engine {
    pub fn answer(self: &Arc<Self>, perm_id: i64, body: &Value) -> R<Value> {
        self.answer_as(perm_id, body, None)
    }

    /// [`Engine::answer`], by the person, or by an "always allow" of theirs that covers the request now (`rule`: why
    /// it is allowed), which is written down as every request a rule decides.
    pub(super) fn answer_as(
        self: &Arc<Self>,
        perm_id: i64,
        body: &Value,
        rule: Option<&str>,
    ) -> R<Value> {
        let decision = body["decision"].as_str().unwrap_or("");
        if !["allow", "allow_always", "deny"].contains(&decision) {
            return Err(no(400, "decision is allow, allow_always or deny"));
        }
        let p = self.row("permissions", perm_id)?;
        if p["state"] != "pending" {
            // The same answer again (a double tap, or the same card open in two places) is taken once, quietly.
            let was = p["state"].as_str().unwrap_or("closed");
            if (was == "allowed" && decision != "deny") || (was == "denied" && decision == "deny") {
                return Ok(json!({"ok": true, "already": true}));
            }
            return Err(no(
                409,
                format!("this request was {was} already, before this answer came"),
            ));
        }
        let (sid, task_id) = (
            p["session_id"].as_i64().unwrap_or(0),
            p["task_id"].as_i64().unwrap_or(0),
        );
        let tool = p["tool"].as_str().unwrap_or("").to_string();
        // An "always allow" holds for the rest of the task, or for every task of its project; on a command, it may
        // hold only for commands that start with the words given, which this command must itself start with.
        // A question, a plan to start work on and an ACP agent's change of mode are answered one at a time.
        let always = decision == "allow_always"
            && ![rules::QUESTION_TOOL, rules::PLAN_TOOL, rules::MODE_TOOL].contains(&tool.as_str());
        let scope = body["scope"].as_str().unwrap_or("task");
        if !["task", "project"].contains(&scope) {
            return Err(no(400, "scope is task or project"));
        }
        if always {
            let asked = p["asked_ts"].as_i64().unwrap_or(0);
            if let Some(id) = self.tool_changed_since(&tool, task_id, asked)? {
                return Err(no(
                    409,
                    format!(
                        "the tool {id}, or who may use it, was changed since this was asked, so it is not allowed \
                         always for what it is now: allow it once, or deny it"
                    ),
                ));
            }
        }
        let input = p["input"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .unwrap_or(Value::Null);
        // Where each "always allow" of this answer holds, and the words of each: none for an answer to this one
        // request, one with no words for the whole tool.
        let (scope, given) = if always {
            (scope, words_to_grant(&tool, &input, body)?)
        } else {
            ("", Vec::new())
        };
        let gone = || no(409, "the agent is not waiting for this any more");
        let live = lock(&self.live).get(&sid).cloned().ok_or_else(gone)?;
        let message = body["message"].as_str().unwrap_or("").trim().to_string();
        let answers = body["answers"].as_object().cloned().unwrap_or_default();
        // What goes to the program's input; nothing for what was asked with a tool of Workroom's own (`ask_user`, the
        // web tools), whose waiting call is handed the answer.
        let sent = {
            let mut turn = lock(&live.turn);
            let h = turn.as_mut().ok_or_else(gone)?;
            let response = match h.pending.get(&perm_id).cloned().ok_or_else(gone)? {
                Pending::Claude {
                    request_id,
                    mut input,
                } => {
                    if decision == "deny" {
                        let text = if message.is_empty() {
                            "The person declined this.".to_string()
                        } else {
                            message.clone()
                        };
                        deny_response(&request_id, &text)
                    } else {
                        if tool == rules::QUESTION_TOOL {
                            if answers.is_empty() {
                                return Err(no(400, "a question needs an answer"));
                            }
                            input["answers"] = Value::Object(answers.clone());
                        }
                        // Before the answer goes: the agent's next request, a change to a file, may come at once.
                        if tool == rules::PLAN_TOOL {
                            live.plan_approved.store(true, Ordering::SeqCst);
                        }
                        allow_response(&request_id, input)
                    }
                }
                // ACP version 1 has no place for a message with a refusal: the agent learns only that it was refused.
                Pending::Acp { id, options } => acp::answer(&id, &options, decision != "deny"),
                Pending::Workroom { to } => {
                    let question = tool == rules::QUESTION_TOOL;
                    let handed = if decision == "deny" {
                        let plain = if question {
                            "The person declined to answer."
                        } else {
                            "The person declined this."
                        };
                        json!({"declined": if message.is_empty() { plain } else { message.as_str() }})
                    } else if !question {
                        json!({"allowed": true})
                    } else if answers.is_empty() {
                        return Err(no(400, "a question needs an answer"));
                    } else {
                        json!({"answers": answers})
                    };
                    // The call stopped waiting a moment ago: nobody is there to take it.
                    let taken = to.try_send(handed).is_ok();
                    h.pending.remove(&perm_id);
                    if !taken {
                        return Err(gone());
                    }
                    Value::Null
                }
            };
            // Taken out under the lock: a second answer to the same request finds nothing to answer.
            h.pending.remove(&perm_id);
            h.held.remove(&perm_id);
            (!response.is_null()).then(|| (response.to_string(), h.stdin.clone()))
        };
        // ACP has no place for the person's words with a refusal (above): they go to the agent as the person's next
        // message instead, waiting in the box like one written while the turn runs, so the agent hears them. Put in
        // the box before the no goes: an agent that ends its turn on the no at once finds them waiting.
        let acp_note = decision == "deny" && !message.is_empty() && tool.starts_with("acp:");
        if acp_note {
            self.refusal_note_next(task_id, &p, &message);
        }
        let state = if decision == "deny" {
            "denied"
        } else {
            "allowed"
        };
        let stored =
            json!({"decision": decision, "message": message, "answers": answers}).to_string();
        // The answer is kept before it goes: an agent may end its turn the moment it reads a no, and the end of the
        // turn asks whether the person said no in it (`acp::person_said_no_in`) and cancels what is still pending.
        let person = match &rule {
            Some(_) => String::new(),
            None => people::at_hand(),
        };
        self.db(|c| {
            db::exec(
                c,
                "UPDATE permissions SET state = ?1, answer = ?2, answered_ts = ?3, person_id = ?5 WHERE id = ?4",
                params![state, stored, now(), perm_id, person],
            )
        })?;
        if let Some((line, stdin)) = &sent {
            write_line(stdin, line).map_err(|e| {
                let _ = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE permissions SET state = 'pending', answer = '', answered_ts = 0, person_id = '' WHERE id = ?1",
                        params![perm_id],
                    )
                });
                no(
                    500,
                    format!("the answer could not be sent to the agent: {e}"),
                )
            })?;
            // So that the flow check sees an agent that ends its turn before the rest of the answer is kept.
            crate::test_hooks::wait(test_hook!("WORKROOM_TEST_ANSWER_SENT_PAUSE_MS"));
        }
        if rule.is_none() {
            self.later_is_over(task_id, "answer");
        }
        let line = sent.map(|(line, _)| line);
        // An "always allow" for a project holds until taken back, or for the days `rules.project_allow_days` says.
        let lasts = self.agents().project_allow_secs;
        let until = if scope == "project" && lasts > 0 {
            now() + lasts
        } else {
            0
        };
        self.db(|c| {
            // All of them or none.
            let all = c.unchecked_transaction().map_err(|e| e.to_string())?;
            for prefix in &given {
                if scope == "task" {
                    db::exec(c, "INSERT INTO rules (task_id, tool, prefix, created_ts, person_id) VALUES (?1, ?2, ?3, ?4, ?5)", params![task_id, tool, prefix, now(), person])?;
                    continue;
                }
                db::exec(
                    c,
                    "INSERT INTO project_rules (project_id, tool, prefix, created_ts, until_ts, person_id) \
                     SELECT project_id, ?2, ?3, ?4, ?5, ?6 FROM tasks WHERE id = ?1 AND NOT EXISTS \
                     (SELECT 1 FROM project_rules r WHERE r.project_id = tasks.project_id AND r.tool = ?2 AND r.prefix = ?3)",
                    params![task_id, tool, prefix, now(), until, person],
                )?;
                // The same words given again for the project start their days again.
                db::exec(
                    c,
                    "UPDATE project_rules SET until_ts = ?4, person_id = ?5 WHERE project_id = (SELECT project_id FROM tasks WHERE id = ?1) \
                     AND tool = ?2 AND prefix = ?3",
                    params![task_id, tool, prefix, until, person],
                )?;
            }
            all.commit().map_err(|e| e.to_string())?;
            match &line {
                Some(line) => db::exec(
                    c,
                    "INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?1, ?2, ?3, 'out', ?4)",
                    params![now(), sid, p["turn_id"].as_i64().unwrap_or(0), line],
                ),
                None => Ok(0),
            }
        })?;
        if let Some(why) = rule {
            self.emit(
                task_id,
                sid,
                "answer",
                json!({"permission_id": perm_id, "tool": tool, "decision": decision, "message": why, "by": "rule"}),
            );
            self.note(
                task_id,
                "workroom",
                "permission.rule",
                json!({"session": sid, "permission": perm_id, "tool": tool, "decision": decision, "why": why}),
            );
            return Ok(json!({"ok": true}));
        }
        // The words of one alone are said as they always were; those of several are said together.
        let alone = match &given[..] {
            [one] => one.as_str(),
            _ => "",
        };
        let given = if given.len() > 1 {
            given.clone()
        } else {
            Vec::new()
        };
        self.emit(
            task_id,
            sid,
            "answer",
            json!({"permission_id": perm_id, "tool": tool, "decision": decision, "message": message, "answers": answers, "by": "person",
                "scope": scope, "prefix": alone, "prefixes": given, "goes_next": acp_note}),
        );
        self.happened(
            "person",
            "permission.answer",
            &subject(task_id),
            json!({"permission": perm_id, "tool": tool, "decision": decision, "message": clip_clean(&message, 1000), "answers": answers,
                "scope": scope, "prefix": alone, "prefixes": given, "until": until}),
        );
        if tool == rules::PLAN_TOOL && decision != "deny" {
            // One of which nothing is kept leaves the task's mode as it is.
            match self.access_of(p["turn_id"].as_i64().unwrap_or(0)) {
                Access::Writes => self.leave_plan_mode(task_id)?,
                access => self.plan_for_this_turn(task_id, access),
            }
        }
        if always {
            self.allow_covered(task_id, scope == "project");
        }
        Ok(json!({"ok": true}))
    }

    /// The person said no to an ACP agent's request and wrote why. ACP version 1 carries no words with a refusal, so
    /// the agent would only learn that it was refused: the words go as the person's next message, after the turn,
    /// naming the request they are about. A turn that has ended meanwhile is followed at once.
    fn refusal_note_next(self: &Arc<Self>, task_id: i64, asked: &Value, message: &str) {
        let input = asked["input"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .unwrap_or(Value::Null);
        let tool = asked["tool"].as_str().unwrap_or("");
        // The command or path it asked for, as the agent gave it (Antigravity CLI says `CommandLine` and `Path`).
        let what = rules::command_of(tool, &input)
            .or_else(|| {
                ["CommandLine", "command", "Path", "path", "title"]
                    .iter()
                    .find_map(|k| input[*k].as_str().filter(|s| !s.trim().is_empty()))
                    .map(str::to_string)
            })
            .unwrap_or_else(|| tool.trim_start_matches("acp:").to_string());
        let what = clip(what.trim(), 300);
        let text = format!("About the request I said no to ({what}): {message}");
        if let Err(e) = self.prompt_or_queue(task_id, &json!({ "text": text })) {
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!("Your words with the no could not wait for the agent: {}. Send them as a message.", e.text),
                    "error": true, "text_back": message}),
            );
        }
    }

    /// The person let an agent go on from its plan in a turn of which nothing is kept. One that only reads changes no
    /// file, whatever mode the task is in, so nothing is switched to let it: the agent goes on reading. One that tries
    /// things carries its plan out in its copy, by the approval of this turn alone (`Live::plan_approved`). The task
    /// keeps its mode for the next step that writes: that work has had no plan yet. The conversation says so.
    fn plan_for_this_turn(&self, task_id: i64, access: Access) {
        let goes_on = if access.tries() {
            "You approved the plan for this turn: the agent tries it in a copy, each change follows your rules for edits, and nothing of it is kept."
        } else {
            "You let the agent go on. This step only reads the work, so it changes no file here: it reads and reports what it found."
        };
        let kept = if self.task(task_id).is_ok_and(|t| t.mode == "plan") {
            " The task stays in plan mode for the next step that changes the work."
        } else {
            ""
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("{goes_on}{kept}"), "config": true}),
        );
    }

    /// The person approved the agent's plan: a task in plan mode leaves it, for the mode that asks before edits, as
    /// the agent program itself does. Its next turns start out of plan mode; the turn that runs no longer refuses
    /// changes for it (`Live::plan_approved`), and each goes to the rules and grants.
    pub(super) fn leave_plan_mode(&self, task_id: i64) -> R<()> {
        let task = self.task(task_id)?;
        if task.mode != "plan" {
            return Ok(());
        }
        let row = self.row("tasks", task_id)?;
        let who = match row["agent_name"].as_str() {
            Some(name) if who_runs::another_is_on(&row) && !name.is_empty() => name,
            _ => "the task",
        };
        self.put_out_of_plan(task_id)?;
        self.happened(
            "person",
            "task.config",
            &subject(task_id),
            json!({"mode": {"from": "plan", "to": "ask"}, "why": "the person approved the agent's plan"}),
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("You approved the plan, so {who} left plan mode: the mode is now asks before edits, and each change follows your rules for edits."),
                "config": true}),
        );
        Ok(())
    }

    /// Take back an "always allow" given for a project. Requests it covered ask again from the next one on.
    pub fn remove_project_rule(&self, project_id: i64, rule_id: i64) -> R<Value> {
        let rule = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT * FROM project_rules WHERE id = ?1 AND project_id = ?2",
                    params![rule_id, project_id],
                )
            })?
            .ok_or_else(|| no(404, "this project has no such rule"))?;
        self.db(|c| {
            db::exec(
                c,
                "DELETE FROM project_rules WHERE id = ?1",
                params![rule_id],
            )
        })?;
        self.happened(
            "person",
            "project.rule_removed",
            &format!("project/{project_id}"),
            json!({"project": project_id, "tool": rule["tool"], "prefix": rule["prefix"]}),
        );
        self.emit(0, 0, "state", json!({"project": project_id}));
        Ok(json!({"ok": true}))
    }

    /// Take back an "always allow" given for one task. Requests it covered ask again from the next one on.
    pub fn remove_task_rule(&self, task_id: i64, rule_id: i64) -> R<Value> {
        let rule = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT * FROM rules WHERE id = ?1 AND task_id = ?2",
                    params![rule_id, task_id],
                )
            })?
            .ok_or_else(|| no(404, "this task has no such rule"))?;
        // The same words can have been allowed twice, by two requests that waited at once: taken back once, they are
        // gone.
        self.db(|c| {
            db::exec(
                c,
                "DELETE FROM rules WHERE task_id = ?1 AND tool = ?2 AND prefix = ?3",
                params![task_id, rule["tool"].as_str(), rule["prefix"].as_str()],
            )
        })?;
        self.happened(
            "person",
            "task.rule_removed",
            &subject(task_id),
            json!({"task": task_id, "tool": rule["tool"], "prefix": rule["prefix"]}),
        );
        self.emit(task_id, 0, "state", json!({"task": task_id}));
        Ok(json!({"ok": true}))
    }

    // ------------------------------------------------------------------ a session's fence

    /// The session's fence, made on first use in this process: a private folder, the work copy handed in from the
    /// worktree, the agent's own settings folder, and the proxy that is its only way to the network.
    ///
    /// In a turn of a step that only reads (`access: read`) the work copy is shown read-only inside the fence; in one
    /// that tries things (`access: try`) it can be written, as in a turn that writes. The sandbox of either is made anew
    /// for each turn, from the worktree as it is then, and is never the one a turn that writes runs in: they differ in
    /// what they are made of, so one is ended before the other is made.
    ///
    /// Where the person chose no sandbox for the project and it holds for who `began` the turn, the session is made the
    /// same way without one (`no_sandbox.rs`): it is asked here, before each turn, and is a reason of its own to make the
    /// session again.
    pub(super) fn live_for(
        &self,
        sid: i64,
        task: &Value,
        access: Access,
        began: Began,
    ) -> R<Arc<Live>> {
        // The agent chosen for the task, with the project's own network list, tool folders and folders shown, when it
        // has them.
        let task_id = task["id"].as_i64().unwrap_or(0);
        let agent = self.task_agent_for(task_id, access.keeps_nothing())?;
        let shares = self.shares_shown(task_id, &agent);
        Self::test_slow_start(task);
        // Workroom's own server (`messages/`): its message tools, and `ask_user` for an agent with no question tool
        // of its own (`asking.rs`). Reached through the sandbox's proxy, so the sandbox has the proxy when it is
        // given, with no place on its list if the agent has none.
        let messages = self.workroom_server_for(task_id);
        let (with_messages, with_ask) = (self.messaging_for(task_id), self.asks_here(task_id));
        let mut built_for = fence_of(&agent);
        match access {
            Access::Writes => {}
            Access::Reads => built_for.push_str(" with the work read-only"),
            Access::Tries => built_for.push_str(" with the work to try things in"),
        }
        if with_messages {
            built_for.push_str(" with messages");
        }
        if with_ask {
            built_for.push_str(" with questions");
        }
        // The program reads its list of tools and its notes as it starts: a change of what it may look up is a new
        // start.
        match self.web_for(task_id) {
            Some(web::WebTools {
                searches: Some(to), ..
            }) => {
                built_for.push_str(&format!(" with web pages and searches with {}", to.said()));
            }
            Some(_) => built_for.push_str(" with web pages"),
            None => {}
        }
        // The other projects the task changes, each in a copy of its own.
        if !self.is_side(task_id) {
            self.parts_again(task_id)?;
        }
        let parts = self.copies_of_parts(task_id)?;
        for part in &parts {
            built_for.push_str(&format!(" with {} for {}", part.here(), part.id));
        }
        // A sandbox made before the project had a check has no way to Workroom's run_check: it is made again.
        if self.check_tool_for(task_id) {
            built_for.push_str(" with the check tool");
        }
        let browsers = self.browsers_for(task_id);
        if browsers {
            built_for.push_str(" with browsers");
        }
        let runs = self.agent_runs(task_id, &agent, began)?;
        let is_open = runs == Runs::Open;
        // Asked as the turn began (`choose_agent`), and again here, where it is made: the settings may have changed since.
        if is_open && access.tries() {
            return Err(no(409, access::NEEDS_SANDBOX));
        }
        if is_open {
            built_for.push_str(" with no sandbox");
        }
        // Which levels of thinking the model takes, for Pi: the server is asked, unless it was lately. A launcher of the
        // person's is told them in a variable, which a sandbox has from its start: a change is a new one.
        let pi_thinks =
            pi_thinking::PiThinks::of(&agent, task["effort"].as_str().unwrap_or_default());
        let pi_told = pi_thinks.as_ref().and_then(|t| t.told_launcher());
        if let (Some(told), false) = (&pi_told, pi_thinks.as_ref().is_none_or(|t| t.is_pi)) {
            built_for.push_str(&format!(" with the model's thinking {told:?}"));
        }
        let kept = lock(&self.live).get(&sid).cloned();
        if let Some(live) = kept {
            let at = task["worktree"]
                .as_str()
                .filter(|w| !w.is_empty())
                .and_then(|w| worktree::head(Path::new(w)).ok())
                .unwrap_or_default();
            let holds = *lock(&live.handed_from) == at
                && Self::holds_parts(&live)
                && !live.remake.load(Ordering::SeqCst);
            if live.built_for == built_for && !access.keeps_nothing() && holds {
                *lock(&live.pi_thinks) = pi_thinks;
                return Ok(live);
            }
            // The settings changed what this sandbox is made of since it was made (the program, its network, its
            // folders), or the task's branch moved to a commit its work copy does not hold (a commit by hand in the
            // worktree): it ends between turns, as a restart would end it, and the new one is made below. A turn
            // never runs here (the caller starts no turn in a session that has one), so nothing is cut off.
            let pending = self.row("sessions", sid)?["work_pending"] != "";
            self.drop_live(sid, !pending);
        }
        let fail = |what: &str, e: String| no(500, format!("{what}: {e}"));
        if let Some(why) = agent.program_problem() {
            return Err(no(409, why));
        }
        // Making the sandbox copies the work copy in, which takes seconds for a large one (its build output too): the
        // page says so while it lasts, under the message the person just sent, instead of seeming to do nothing.
        self.emit_passing(
            task_id,
            "preparing",
            json!({"text": if is_open { "Getting the work copy ready" } else { "Getting the sandbox ready: copying the work copy in" }}),
        );
        // A model server's address that is this page: the page answers the agent's own requests, so it is never one.
        if let Some(server) = &agent.server {
            if self.is_this_page(&server.host, server.port) {
                return Err(no(
                    409,
                    format!(
                        "the account's base_url names Workroom's own page ({}:{}): an agent must not reach the page that \
                         answers its requests. Point base_url at the model server's own port.",
                        server.host, server.port
                    ),
                ));
            }
        }
        // A place on the network list that is this page: the same, for the list the person wrote. (The proxy itself
        // joins no other listed name to this machine: `proxy::is_inner`.)
        // With no sandbox no list holds the agent, which reaches the page as any program of the person's does.
        for (setting, places) in [
            ("agent.egress", &agent.egress),
            ("agent.commands_egress", &agent.commands_egress),
        ]
        .into_iter()
        .filter(|_| !is_open)
        {
            if let Some((host, port)) = places
                .iter()
                .find(|(host, port)| self.is_this_page(host, *port))
            {
                return Err(no(
                    409,
                    format!(
                        "the network list names Workroom's own page ({host}:{port}): an agent must not reach the \
                         page that answers its requests. Take it out of {setting}."
                    ),
                ));
            }
        }
        // A key account, or one whose own server asks for a password: the key is there and is for the place the account
        // names now, and TLS can be checked, before anything is made. The key itself is not kept here: the proxy asks
        // for it at each connection.
        let (keyed, password) = match agent.server.as_ref().and_then(keys::Bound::of) {
            Some(bound) => {
                keys::for_place(&self.home, keys::Owner::Login(&agent.id), &bound)
                    .map_err(|why| no(409, why))?;
                let plain = agent
                    .server
                    .as_ref()
                    .is_some_and(|s| s.scheme == agent::server::Scheme::Http);
                let tls = match plain {
                    true => None,
                    false => {
                        let more = keys::extra_roots();
                        let (tls, _) = proxy::tls_config(more.as_deref()).map_err(|why| {
                            no(
                                409,
                                format!(
                                    "no TLS connection can be checked, so the key is not sent: {why}"
                                ),
                            )
                        })?;
                        Some(tls)
                    }
                };
                let (home, id, place) = (self.home.clone(), agent.id.clone(), bound.clone());
                let header = agent.server.as_ref().and_then(|s| s.key.clone());
                let value: proxy::KeyValue = Arc::new(move || {
                    let key = keys::for_place(&home, keys::Owner::Login(&id), &place)?;
                    Ok(match &header {
                        Some(header) => header.value(&key),
                        // A password (`agent::server::PASSWORD_HEADER`).
                        None => format!("Bearer {key}"),
                    })
                });
                if bound.own_server {
                    let unencrypted = agent
                        .server
                        .as_ref()
                        .is_some_and(agent::server::ModelServer::password_in_plain);
                    let password = proxy::Password {
                        value,
                        tls,
                        unencrypted,
                    };
                    (None, Some(password))
                } else {
                    let keyed = proxy::Keyed {
                        host: bound.host.clone(),
                        port: bound.port,
                        header: bound.header.clone(),
                        value,
                        tls,
                    };
                    (Some(keyed), None)
                }
            }
            None => (None, None),
        };
        let dir = self.home.join("sessions").join(format!("s{sid}"));
        let pending = self.row("sessions", sid)?["work_pending"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if dir.exists() && !pending.is_empty() {
            // The last attempt to bring this session's work out failed, so the folder holds the only copy of it.
            // It is set aside, whole, and the session gets a new folder.
            let aside = crate::fsutil::free_name(
                &self.home.join("sessions"),
                &format!("s{sid}-kept-{}", now()),
            );
            std::fs::rename(&dir, &aside).map_err(|e| {
                fail(
                    "the session folder with work still in it cannot be set aside",
                    e.to_string(),
                )
            })?;
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE sessions SET work_pending = '' WHERE id = ?1",
                    params![sid],
                )
            });
            // With the other projects' copies beside it, where the task has them: then the folder of them all.
            let shown = match aside.join("more").is_dir() {
                true => aside,
                false => aside.join("work"),
            };
            let shown = shown.to_string_lossy().into_owned();
            self.emit(task_id, sid, "note", json!({"text": format!("Work that could not be brought out of the sandbox earlier ({pending}) is kept in {shown}. The new sandbox starts from the task's worktree."), "error": true}));
            self.note(task_id, "workroom", "work.problem", json!({"session": sid, "what": "kept aside", "folder": shown, "why": clip(&pending, 600)}));
        } else if dir.exists() {
            let top = fence::sys::open_dir_readable(&dir)
                .map_err(|e| fail("the session folder cannot be opened", e.to_string()))?;
            fence::remove::empty_dir(&top)
                .map_err(|e| fail("the old session folder cannot be emptied", e.to_string()))?;
        }
        crate::fsutil::private_dir(&dir).map_err(|e| no(500, e))?;
        let login = self.home.join("login").join(format!("s{sid}"));
        crate::fsutil::private_dir(&login).map_err(|e| no(500, e))?;
        let claude = agent.protocol() == Protocol::ClaudeStream;
        let open = match is_open {
            true => Some(
                self.open_session(sid, NoSandbox { task_id, began }, &agent)
                    .map_err(|e| no(500, e))?,
            ),
            // What an agent with no sandbox could change is not gone on with in one.
            false => {
                self.forget_open(sid);
                None
            }
        };

        let mut start = self.start_for(&agent.id, &dir, is_open);
        start.limits = crate::copy_size::limits();
        start.login_dir = Some(login.clone());
        // Its home folder stays in memory (`home_on_disk` is off): an agent has a sign-in.
        start.scratch = self.scratch_root().map_err(|e| no(500, e))?;
        if claude {
            // Claude Code keeps the socket of its background program here, and what goes with it. Its own sandbox hides
            // the folder from the commands it runs, so it may hold a key: it is not put on the disk.
            start
                .memory_dirs
                .push(format!("/tmp/cc-daemon-{}", fence::sys::uid()));
        }
        start.work_read_only = access.read_only();
        // A way out is needed for a place on the network list, and for a local-model account's own server.
        let tunnels = !agent.tunnel_places().is_empty();
        let net = tunnels || agent.server.is_some() || messages;
        // With no sandbox the program connects by itself: only Workroom's own tools are reached through the socket.
        start.relay = if is_open { messages } else { net };
        start.socat_bridge = net && !is_open;
        // With a way out, hold the Node debugger's port inside the fence before the agent begins, so that a command
        // cannot open the inspector (`SIGUSR1` on a Node runtime) and drive the agent out with its sign-in. The holder is
        // the `workroom` binary shown at `wall::FENCED_WORKROOM`, bound just below for every agent with egress. Without a
        // way out the door leads nowhere, so it is not held. Harmless for an agent that is not Node and for Claude Code,
        // which ends at the signal rather than opening the port.
        start.hold_inspector = (net && !is_open).then(|| wall::FENCED_WORKROOM.to_string());
        // Where a place is for the agent program itself alone, the session's proxy must know which process that is.
        let open_places = agent.open_places();
        let agent_alone = !is_open && agent.egress.iter().any(|p| !open_places.contains(p));
        start.say_bridge = agent_alone;
        // The bridge's second port only for the message tools, which are reached on it: without them a program of
        // the agent's own may listen on 127.0.0.1:8081.
        start.workroom_port = messages && !is_open;
        // Where the sandbox is shown Workroom itself, it is this start's own copy (`programs.rs`): the installed file
        // may be the next version's by now. For Model only that is the agent program too.
        let this_program = crate::programs::own(&self.cfg.program_bin.to_string_lossy());
        start.ro_binds.extend(
            agent
                .program_binds()
                .into_iter()
                .map(|(from, to)| (crate::programs::own(&from), to)),
        );
        // The sign-in is shown through a folder of Workroom's (`entry::SignInShown`). An agent other than Claude Code
        // has no wall of its own, so for it the file is there only until its conversation is open. Claude Code's stays
        // for the turn, behind its wall, and a renewed sign-in replaces it while the turn runs. Where a folder cannot
        // be used, the file itself is shown for the whole turn, and the sandbox's description says so.
        let mut sign_in = None;
        let mut not_taken_out = None;
        // Claude Code with no sandbox is told where the person's own is kept instead (below).
        let shown_file = agent.login_file.as_ref().filter(|_| !(claude && is_open));
        if let Some(file) = shown_file.filter(|f| f.exists()) {
            let shown_dir = self.home.join("sign-in").join(format!("s{sid}"));
            match crate::fsutil::private_dir(&shown_dir)
                .and_then(|()| entry::SignInShown::try_new(file, &shown_dir))
            {
                Ok(shown) => sign_in = Some(shown),
                Err(why) => not_taken_out = Some(why),
            }
            match &sign_in {
                Some(shown) => start.ro_binds.push((
                    shown.dir().to_string_lossy().into_owned(),
                    entry::FENCED_LOGIN_DIR.to_string(),
                )),
                None => start.ro_binds.push((
                    file.to_string_lossy().into_owned(),
                    entry::FENCED_LOGIN_FILE.to_string(),
                )),
            }
        }
        // The wall, for Claude Code. Its settings go in before the operator's extra binds: of two binds at one place
        // the later wins, and the record says when that happened.
        if let Some(open) = &open {
            start.ro_binds.extend(open.binds());
        } else if claude {
            start.ro_binds.push((
                self.home.join("wall").to_string_lossy().into_owned(),
                wall::FENCED_SETTINGS_DIR.to_string(),
            ));
            start
                .ro_binds
                .push((this_program.clone(), wall::FENCED_WORKROOM.to_string()));
            // Behind the wall Claude Code starts a sandbox of its own for every command, inside this one. No other
            // agent's sandbox may make one.
            start.claude_commands = true;
        } else if net {
            // For every other agent with a way out, show the `workroom` binary at the same place, so the port holder
            // (`hold_inspector`) can run it inside the fence. It is bound read-only and otherwise unused by the agent.
            start.ro_binds.push((
                self.cfg.program_bin.to_string_lossy().into_owned(),
                wall::FENCED_WORKROOM.to_string(),
            ));
        }
        // A real folder only: a link there would show whatever it leads to.
        if std::fs::symlink_metadata(entry::SYSTEM_LINKS).is_ok_and(|m| m.is_dir()) {
            start.ro_binds.push((
                entry::SYSTEM_LINKS.to_string(),
                entry::SYSTEM_LINKS.to_string(),
            ));
        }
        // The system's certificate list, for an agent program that reads it (Claude Code carries its own).
        if !claude {
            start.ro_binds.extend(entry::cert_binds());
        }
        let tools = agent.tool_binds();
        start.ro_binds.extend(tools.iter().cloned());
        // Workroom's run_check as a command (`run_check_cli.rs`), for an agent program that takes no remote tools:
        // this program, read-only, under the one name it answers to there, first on the PATH. Not for Claude Code,
        // which has the tool, and whose commands run with no network; nor when the program is not there to show.
        let run_check_cmd =
            !claude && self.check_tool_for(task_id) && Path::new(&this_program).is_file();
        if run_check_cmd && !is_open {
            start.ro_binds.push((
                this_program.clone(),
                crate::run_check_cli::FENCED_RUN_CHECK.to_string(),
            ));
        }
        // Workroom's own tools as a program (`tools_bridge.rs`), shown the same way: whether the agent program takes
        // remote tools is known only once it runs.
        if !claude && messages && !is_open {
            start.ro_binds.push((
                this_program.clone(),
                agent::mcp::WORKROOM_BRIDGE.to_string(),
            ));
        }
        // The project's check uses a browser: so may the agent, with the same read-only browsers (`check_fix.rs`).
        let shown_browsers = if browsers {
            check_fix::BrowserParts::find(&self.home)
        } else {
            check_fix::BrowserParts::default()
        };
        start.ro_binds.extend(shown_browsers.binds.iter().cloned());
        // The task's tools (MCP servers): a program's file where the fence does not show it already, and for
        // Claude Code the list of exactly these servers, in a folder of Workroom's that the sandbox cannot write.
        start.ro_binds.extend(agent.mcp_binds());
        if claude && (!agent.mcp.is_empty() || messages) {
            let shown = self.home.join("mcp").join(format!("s{sid}"));
            let list = if is_open {
                agent::mcp::claude_programs(&programs_here(&agent, messages, &start))
            } else {
                agent::mcp::claude_config(&agent.mcp, messages)
            }
            .to_string();
            crate::fsutil::private_dir(&shown)
                .and_then(|()| {
                    std::fs::write(shown.join("servers.json"), list)
                        .map_err(|e| format!("cannot write {}: {e}", shown.display()))
                })
                .map_err(|e| fail("the list of the agent's tools could not be written", e))?;
            start.ro_binds.push((
                shown.to_string_lossy().into_owned(),
                entry::FENCED_MCP_DIR.to_string(),
            ));
        }
        start.ro_binds.extend(agent.extra_ro.iter().cloned());
        let wall_lines = if is_open {
            vec!["wall: none: the agent's own commands and tools can read its sign-in, and every other file of yours".into()]
        } else if claude {
            let mut lines = wall::lines(wall::replaced_by(&agent.extra_ro));
            if sign_in.is_some() {
                lines.push("sign-in: shown from Workroom's data folder; when another Claude session renews it during a turn, the agent is shown the new one".into());
            } else if let Some(why) = &not_taken_out {
                lines.push(format!("sign-in: the file itself is shown, so a renewal by another Claude session during a turn ends the turn's sign-in, and Workroom starts the turn again once ({why})"));
            }
            lines
        } else {
            let scope = crate::machine_checks::ptrace_guard().scope_text();
            acp_wall_lines(
                agent.kind.name(),
                agent.login_file.is_some(),
                sign_in.is_some(),
                not_taken_out.as_deref(),
                wall::replaced_by_at(&agent.extra_ro, entry::FENCED_LOGIN_DIR),
                scope.as_deref(),
            )
        };
        // Hermes Agent: its managed settings, which win over any it writes for itself, from a folder of Workroom's that
        // the sandbox cannot write (`agent::hermes`), and a folder of its own for the state of its install.
        let hermes_state = login.join(".hermes-install-state");
        if agent.hermes.is_some() {
            let managed = self.home.join("hermes").join(format!("s{sid}"));
            let text = match &agent.server {
                Some(server) => agent::hermes::managed_config(server, &server_at(server, is_open)),
                None => {
                    return Err(no(
                        409,
                        "Hermes Agent runs only as an account with a model server of your own",
                    ))
                }
            };
            crate::fsutil::private_dir(&managed)
                .and_then(|()| {
                    std::fs::write(managed.join("config.yaml"), text)
                        .map_err(|e| format!("cannot write {}: {e}", managed.display()))
                })
                .map_err(|e| fail("Hermes Agent's settings could not be written", e))?;
            start.ro_binds.push((
                managed.to_string_lossy().into_owned(),
                agent::hermes::FENCED_MANAGED_DIR.to_string(),
            ));
            // In the folder the agent writes: made without following a link it may have left in its place.
            login_folder(&login, ".hermes-install-state", true)
                .map_err(|e| no(500, format!("cannot make {}: {e}", hermes_state.display())))?;
        }
        // Pi: the task's tools, through an extension of Workroom's own, since its adapter passes none on. From a folder
        // of Workroom's that the sandbox cannot write.
        let pi_tools = match &agent.pi {
            Some(install) => {
                let shown = self.home.join("pi").join(format!("s{sid}"));
                let (servers, at) = if is_open {
                    let at = shown.to_string_lossy().into_owned();
                    (programs_here(&agent, messages, &start), at)
                } else {
                    let at = agent::pi::FENCED_TOOLS_DIR.to_string();
                    (agent::mcp::acp_servers(&agent.mcp, false, messages), at)
                };
                if !servers.is_empty() {
                    crate::fsutil::private_dir(&shown)
                        .and_then(|()| {
                            install.tools_files(&servers, &at).iter().try_for_each(
                                |(name, text, program)| {
                                    let file = shown.join(name);
                                    use std::os::unix::fs::PermissionsExt;
                                    let mode = if *program { 0o700 } else { 0o600 };
                                    std::fs::write(&file, text)
                                        .and_then(|()| {
                                            std::fs::set_permissions(
                                                &file,
                                                std::fs::Permissions::from_mode(mode),
                                            )
                                        })
                                        .map_err(|e| {
                                            format!("cannot write {}: {e}", file.display())
                                        })
                                },
                            )
                        })
                        .map_err(|e| fail("the agent's tools could not be written", e))?;
                    start.ro_binds.push((
                        shown.to_string_lossy().into_owned(),
                        agent::pi::FENCED_TOOLS_DIR.to_string(),
                    ));
                }
                !servers.is_empty()
            }
            None => false,
        };
        // Pi: told the account's server as the sandbox reaches it. Its model list and settings say the same, written
        // in its own folder before each turn ([`Engine::write_pi_files`]).
        let pi_base_url = match (&agent.pi, &agent.server) {
            (None, _) => None,
            (Some(_), Some(server)) => Some(server_at(server, is_open)),
            (Some(_), None) => {
                return Err(no(
                    409,
                    "Pi runs only as an account with a model server of your own",
                ))
            }
        };
        let mut env = BTreeMap::new();
        // The agent's own folder: Claude Code's settings folder, or another program's home folder. It is kept with
        // the session, so a conversation can be resumed in the next turn.
        let own = if claude { "CLAUDE_CONFIG_DIR" } else { "HOME" };
        env.insert(own.to_string(), login.to_string_lossy().into_owned());
        for (name, value) in agent.kind.env() {
            env.insert(name.to_string(), value.to_string());
        }
        // Claude Code keeps its sign-in in this folder, apart from its settings: the person's own, with the lock their
        // other sessions take to renew it.
        let own_sign_in = agent.login_file.as_ref().filter(|_| claude && is_open);
        if own_sign_in.is_some_and(|f| !f.ends_with(CLAUDE_SIGN_IN)) {
            return Err(no(
                409,
                format!("with no sandbox Claude Code finds its sign-in only in a file named {CLAUDE_SIGN_IN}, and this account's has another name: give the account the folder it was signed in to"),
            ));
        }
        if let Some(folder) = own_sign_in.and_then(|f| f.parent()) {
            env.insert(
                "CLAUDE_SECURESTORAGE_CONFIG_DIR".into(),
                folder.to_string_lossy().into_owned(),
            );
        }
        if !claude {
            // This program's home folder is its own (above), not the sandbox's, where a read-only bind of a tool's
            // packages is put (`/tmp/home/.cargo/registry`): such a tool is told the place with its own variable.
            for (name, value) in crate::sandbox_tools::tool_homes(&agent.extra_ro) {
                env.insert(name.to_string(), value);
            }
        }
        // Where the project's downloaded Python packages are, for pip and uv (`packages.rs`); not to ask the
        // package index where this agent's network does not reach it.
        if let Some(dir) = self.packages_shown(&agent) {
            for (name, value) in
                super::packages::env_for(&dir, !super::packages::reaches_index(&agent))
            {
                env.insert(name.to_string(), value);
            }
        }
        if agent.hermes.is_some() {
            // Its own folder in the session's, its managed settings where the sandbox shows them, and the folder a
            // sandbox launcher names for its install's state: Hermes then runs on the Python it was given and
            // repairs, updates and builds nothing.
            env.insert(
                "HERMES_HOME".into(),
                login.join(".hermes").to_string_lossy().into_owned(),
            );
            env.insert(
                "HERMES_MANAGED_DIR".into(),
                agent::hermes::FENCED_MANAGED_DIR.into(),
            );
            env.insert(
                "HERMES_INSTALL_STATE_DIR".into(),
                hermes_state.to_string_lossy().into_owned(),
            );
        }
        // Not CLAUDE_CODE_SUBPROCESS_ENV_SCRUB: with it the program (2.1.339) puts empty .env, package.json and lock
        // files into every work folder and commands cannot change them. There is no
        // credential in this environment to remove.
        // The task's repository, read-only (`worktree::view`): its folder and the repository's objects are shown at
        // their own paths, and a `.git` file at the top of the work copy names the view (`git_view_to`, before each
        // turn), so git in the work copy reads the repository Workroom laid out. Nothing names it in the environment:
        // a repository a command or test makes elsewhere (a project's tests that `git init` in /tmp) is its own, as on
        // any computer. A quick chat gets none (its repository holds every other chat), nor does a worktree whose
        // objects cannot be found: their `.git` file names a place that is not there.
        let git_view = self.git_view_place(task_id, sid);
        let of_parts = parts
            .iter()
            .filter_map(|part| self.view_place_of_part(sid, part));
        for (view, objects) in git_view.iter().chain(&of_parts.collect::<Vec<_>>()) {
            crate::fsutil::private_dir(view).map_err(|e| no(500, e))?;
            for p in [view, objects] {
                let p = p.to_string_lossy().into_owned();
                start.ro_binds.push((p.clone(), p));
            }
        }
        if let Some(b) = &shown_browsers.browsers {
            env.insert("PLAYWRIGHT_BROWSERS_PATH".into(), b.clone());
        }
        let path = shown_browsers.path(agent.fenced_path());
        let path = if is_open {
            let own = match run_check_cmd {
                true => format!("{}:", crate::run_check_cli::FENCED_BIN_DIR),
                false => String::new(),
            };
            Some(format!("{own}{}", open_path(path)))
        } else if run_check_cmd {
            Some(format!(
                "{}:{}",
                crate::run_check_cli::FENCED_BIN_DIR,
                path.unwrap_or_else(|| agent::entry::FENCED_PATH.to_string())
            ))
        } else {
            path
        };
        if let Some(path) = path {
            env.insert("PATH".into(), path);
        }
        if tunnels && !is_open {
            for name in ["HTTPS_PROXY", "https_proxy"] {
                env.insert(
                    name.to_string(),
                    fence::bwrap::SANDBOX_PROXY_URL.to_string(),
                );
            }
        }
        // A local-model account: the program is pointed at the person's own server, with a placeholder for a token.
        // These variables are set for such an account only. An account with a sign-in is never given a base
        // address, a token or a key: Claude Code would prefer them to its sign-in.
        if let Some(server) = agent.server.as_ref().filter(|_| claude) {
            for (name, value) in server.env(&server_at(server, is_open)) {
                env.insert(name.to_string(), value);
            }
        }
        if let (Some(install), Some(base_url), Some(server)) =
            (&agent.pi, &pi_base_url, &agent.server)
        {
            for (name, value) in install.env(pi_tools) {
                env.insert(name.to_string(), value);
            }
            for (name, value) in agent::pi::server_env(server, base_url, pi_told.as_ref()) {
                env.insert(name.to_string(), value);
            }
        }
        // Model only: Workroom's own chat agent is told the server, the model and its size. It speaks plain HTTP,
        // so it reaches only a server behind the bridge: one of plain HTTP, or one with a key or a password the
        // proxy adds.
        if agent.kind == AgentKind::Model {
            match &agent.server {
                Some(server) if server.bridged() => {
                    for (name, value) in chat_agent::env_for(server, &server_at(server, is_open)) {
                        env.insert(name.to_string(), value);
                    }
                }
                Some(server) => {
                    return Err(no(
                        409,
                        format!(
                            "Model only reaches a model server through Workroom's own bridge: one at an http:// \
                             address, or one with a key or a password. {} is an https:// address with neither",
                            server.base_url()
                        ),
                    ))
                }
                None => {
                    return Err(no(
                        409,
                        "Model only runs only as an account with a model server of your own",
                    ))
                }
            }
        }
        // Hermes is told its server in its managed settings, and Pi in its model list; for one behind the bridge it
        // speaks to the bridge itself, never through a proxy, which refuses a request that names a place.
        if let Some(server) = agent
            .server
            .as_ref()
            .filter(|s| (agent.hermes.is_some() || agent.pi.is_some()) && s.bridged())
        {
            for (name, value) in server.env(&server_at(server, is_open)) {
                if name.contains("PROXY") || name.contains("proxy") {
                    env.insert(name.to_string(), value);
                }
            }
        }
        // The message tools are reached on the bridge's second port itself, never through a proxy: a program that
        // would send `http://` there through one is told not to, for that one address.
        if messages && !is_open {
            for name in ["NO_PROXY", "no_proxy"] {
                let have = env.get(name).cloned().unwrap_or_default();
                env.insert(name.to_string(), no_proxy_with_messages(&have));
            }
        }
        start.env = env;
        let scoped = std::env::var_os("XDG_RUNTIME_DIR").is_some()
            && Path::new(fence::bwrap::SYSTEMD_RUN).exists();
        if scoped {
            start.scope = Some(Scope {
                unit: None,
                // A browser runs many processes and threads: the agent's sandbox then gets what a check with one gets.
                memory_max: if browsers { "8G" } else { "4G" }.to_string(),
                tasks_max: if browsers { 4096 } else { 512 },
                extra_props: Vec::new(),
            });
        }
        let mut fence = Session::start(start)
            .map_err(|e| fail("the sandbox could not be made", e.to_string()))?;
        // The commit the copy is made of, read before it is made: a commit made by hand while it is made is not
        // one the agent is said to start from.
        let worktree_dir = Path::new(task["worktree"].as_str().unwrap_or(""));
        let handed_from = worktree::head(worktree_dir).unwrap_or_default();
        let handed = self.hand_in_or_clear(&mut fence, task, sid, worktree_dir)?;
        let parts = self.hand_in_parts(&mut fence, &dir, parts)?;
        let egress = if is_open {
            match fence.sock_dir().map(|dir| dir.join("relay.sock")) {
                Some(sock) => {
                    if let Some(open) = &open {
                        self.open_programs(open, &this_program, &sock)
                            .map_err(|e| no(500, e))?;
                    }
                    // Workroom's tools and nothing else: no place is reached through it.
                    let local = Some(self.workroom_local(sid));
                    let started = Proxy::start_checked(&sock, vec![], vec![], None, None, local);
                    Some(
                        started.map_err(|e| {
                            fail("Workroom's tools could not be given", e.to_string())
                        })?,
                    )
                }
                None => None,
            }
        } else if net {
            let sock = fence
                .sock_dir()
                .ok_or_else(|| no(500, "the sandbox has no socket folder"))?
                .join("relay.sock");
            // The place with a key is reached by the proxy's own TLS, with the key's header set there. The proxy's own
            // path is answered by Workroom's message tools, as this session's agent.
            let server = match keyed {
                Some(_) => None,
                None => agent.server.as_ref().and_then(|s| {
                    let (host, port) = s.joined()?;
                    let model = Some(s.model.clone()).filter(|m| !m.is_empty());
                    Some(proxy::Server {
                        host,
                        port,
                        model,
                        password,
                    })
                }),
            };
            let local = messages.then(|| self.workroom_local(sid));
            // Only the agent program itself gets a tunnel, and commands and tool programs to what is open to them.
            let listed = agent.tunnel_places();
            let started = Proxy::start_checked(&sock, listed, open_places, server, keyed, local);
            Some(started.map_err(|e| fail("the network proxy could not start", e.to_string()))?)
        } else {
            None
        };
        let mut lines = fence.describe().map(|d| d.lines).unwrap_or_default();
        if let Runs::Held(why) = runs {
            lines.push(format!("sandbox: on: {}", why.why()));
        }
        lines.extend(wall_lines.iter().cloned());
        let place = if is_open {
            "with no sandbox"
        } else {
            "inside this sandbox"
        };
        lines.push(match &git_view {
            Some((view, _)) if is_open => format!(
                "git: a copy of the task's repository at {}, named by the work copy's .git file. Workroom commits the \
                 work, as before; nothing keeps the agent from the project's own repository",
                view.display()
            ),
            Some((view, _)) => format!(
                "git: the task's repository, read-only at {} (named by the work copy's .git file): its branches, history and an index of the \
                 commit the work copy holds, brought up to date before each turn; git status, diff and log work there, \
                 and nothing in it can be changed. Workroom commits the work, as before",
                view.display()
            ),
            None => "git: none (a quick chat, or a repository whose objects were not found)".into(),
        });
        lines.extend(parts.iter().map(|part| {
            format!(
                "other project: a copy of the task's work in {}, at {}, which comes back to its own branch there",
                part.project,
                part.here()
            )
        }));
        let tools: Vec<String> = tools
            .iter()
            .map(|(src, dst)| match is_open {
                true => format!("tools: {src}"),
                false => format!("tools: {src}, read-only at {dst}"),
            })
            .collect();
        lines.extend(tools.iter().cloned());
        let mcp: Vec<String> = agent
            .mcp
            .iter()
            .map(|m| match (&m.server.transport, &m.bind) {
                (agent::mcp::Transport::Http { url, .. }, _) => format!(
                    "tool (MCP server) {}: the service {url}, which Workroom calls itself for each call you allow{}",
                    m.server.id,
                    if is_open { "" } else { "; this sandbox does not reach it" }
                ),
                (_, Some((src, dst))) if !is_open => format!(
                    "tool (MCP server) {}: the program {src}, read-only at {dst}, run {place}",
                    m.server.id
                ),
                (_, Some((src, _))) => {
                    format!("tool (MCP server) {}: the program {src}, run {place}", m.server.id)
                }
                (_, None) => format!(
                    "tool (MCP server) {}: the program {}, run {place}",
                    m.server.id, m.command
                ),
            })
            .collect();
        lines.extend(mcp.iter().cloned());
        let tools_at = if is_open {
            "as a program of the session's".to_string()
        } else {
            format!("at {}", agent::mcp::WORKROOM_URL)
        };
        if with_messages {
            lines.push(format!(
                "messages: Workroom's own tools (list_peers, send_message, read_messages) {tools_at}, answered by Workroom{}",
                if is_open {
                    ""
                } else {
                    " through this sandbox's proxy, which reaches no other place for them"
                }
            ));
        }
        if self.check_tool_for(task_id) {
            let command = if run_check_cmd {
                format!(
                    "; the same as a command at {} (`run-check [--quick | COMMAND]`)",
                    fence.here(crate::run_check_cli::FENCED_RUN_CHECK)
                )
            } else {
                String::new()
            };
            lines.push(format!(
                "check: Workroom's own tool run_check {tools_at}, which runs the project's check, its quick check, or one \
                 command of the agent's, on the work copy as it is, in the check's sandbox with what you let the check \
                 use{command}"
            ));
        }
        match (&shown_browsers.browsers, &shown_browsers.path_front) {
            (Some(b), _) if is_open => lines.push(format!(
                "browsers: this machine's Playwright browsers, {b} (PLAYWRIGHT_BROWSERS_PATH), since the project's check \
                 uses a browser"
            )),
            (Some(b), front) => lines.push(format!(
                "browsers: this machine's Playwright browsers, read-only at {b} (PLAYWRIGHT_BROWSERS_PATH){}, and \
                 /etc/fonts, since the project's check uses a browser; they reach no more of the network than the agent \
                 does",
                front.as_ref().map_or(String::new(), |f| format!(", with its Chromium first on the PATH ({f})"))
            )),
            (None, _) if browsers => lines.push(
                "browsers: none: the project's check uses a browser, and this machine has no Playwright browsers \
                 (npx playwright install chromium)"
                    .into(),
            ),
            (None, _) => {}
        }
        if with_ask {
            lines.push(format!(
                "questions: Workroom's own tool ask_user {tools_at}, which shows the agent's question to you and gives it \
                 your answer"
            ));
        }
        let network = agent.reaches();
        if agent_alone {
            let opened = agent.commands_reach();
            lines.push(format!(
                "network: only the agent program itself reaches its places, by the very process Workroom started; a \
                 command it runs, or a tool that is a program, reaches {}",
                match (opened.is_empty(), claude) {
                    (true, _) => "none of them".to_string(),
                    (false, false) => format!("only {}", opened.join(", ")),
                    (false, true) => format!(
                        "only {} (a tool), or nothing (a command)",
                        opened.join(", ")
                    ),
                }
            ));
        }
        match &agent.server {
            Some(server) if server.key.is_some() => lines.push(format!(
                "key: this agent reaches only {}, through Workroom's proxy, which adds your key outside the \
                 sandbox (header {}); the sandbox holds a placeholder and no sign-in",
                server.base_url(),
                server.key.as_ref().map_or("", |k| k.header.as_str())
            )),
            Some(server) if is_open => lines.push(format!(
                "model: {} on your own server {}; no sign-in is given to it",
                server.model,
                server.base_url()
            )),
            Some(server) => lines.push(format!(
                "model: {} on your own server {}, the only place this agent reaches; no sign-in is shown to it{}",
                server.model,
                server.base_url(),
                if server.password.is_some() {
                    ". The server's password is added by Workroom's proxy, outside the sandbox, which holds a placeholder"
                } else {
                    ""
                }
            )),
            None => {}
        }
        let left_out: Vec<Value> = handed
            .left_out
            .iter()
            .map(|(p, why)| json!([p, why]))
            .collect();
        let ready = if is_open {
            format!(
                "No sandbox, as you chose for this project: the agent runs as you, on this computer. {} files handed in. \
                 Network: open.",
                handed.files
            )
        } else {
            format!(
                "Sandbox ready ({}). {} files handed in. Network: {}.",
                Backend::Bwrap.label(),
                handed.files,
                if network.is_empty() {
                    "none".to_string()
                } else {
                    format!("only {}", network.join(", "))
                }
            )
        };
        self.emit(task_id, sid, "note", json!({"text": ready, "lines": lines}));
        // Nothing holds the network of an agent with no sandbox, and Workroom does not see it.
        let not_held = is_open.then(|| json!("open: not held, and not seen by Workroom"));
        let held_to = |places: Vec<String>| not_held.clone().unwrap_or(json!(places));
        self.note(
            task_id,
            "workroom",
            "session.sandbox",
            json!({
                "session": sid, "backend": if is_open { Backend::None.label() } else { Backend::Bwrap.label() }, "scope": scoped, "network": held_to(network),
                "commands_network": held_to(if claude { Vec::new() } else { agent.commands_reach() }),
                "tools_network": held_to(agent.commands_reach()),
                "work": if access.read_only() { "read-only" } else { "writable" },
                "model_server": agent.server.as_ref().map(|s| match &s.key {
                    // That a key is added, and in which header. Nothing of the key.
                    Some(key) => json!({"address": s.base_url(), "model": s.model, "key_header": key.header,
                        "key": "added by the proxy, outside the sandbox"}),
                    None => {
                        let mut told = json!({"address": s.base_url(), "model": s.model});
                        if let Some(tokens) = s.context_tokens {
                            told["context_tokens"] = json!(tokens.get());
                        }
                        if s.password.is_some() {
                            told["password"] = json!("added by the proxy, outside the sandbox");
                        }
                        told
                    }
                }),
                "sign_in": match (&agent.login_file, &sign_in) {
                    (None, _) => "none",
                    (Some(_), None) if is_open => "the agent program's own sign-in file, used where it is",
                    (Some(_), Some(_)) => "the agent program's own sign-in file, shown read-only until its conversation is open",
                    (Some(_), None) => "the agent program's own sign-in file, bound read-only",
                },
                "handed_in": {"files": handed.files, "dirs": handed.dirs, "bytes": handed.bytes, "left_out": left_out},
                "fence": lines, "wall": wall_lines, "tools": tools,
                "mcp": agent.mcp.iter().map(|m| m.server.json()).collect::<Vec<_>>(),
                "messages": messages,
            }),
        );
        let live = Arc::new(Live {
            task_id,
            sid,
            fence: Mutex::new(fence),
            open,
            ended_for: Mutex::new(None),
            ended_early: Mutex::new(None),
            messages_in: AtomicUsize::new(0),
            egress,
            started: super::launchers::Started::of(&agent),
            pi_thinks: Mutex::new(pi_thinks),
            turn: Mutex::new(None),
            stop_asked: AtomicBool::new(false),
            lingered: AtomicBool::new(false),
            plan_approved: AtomicBool::new(false),
            steerable: Mutex::new(None),
            sign_in,
            built_for,
            shares,
            given: agent.mcp.iter().map(|m| m.server.clone()).collect(),
            services: services::OfSession::default(),
            handed_from: Mutex::new(handed_from),
            parts: Mutex::new(parts),
            remake: AtomicBool::new(false),
            warm: Mutex::new(None),
            set_up: AtomicBool::new(false),
            may_park: AtomicI64::new(0),
            park: AtomicI64::new(0),
            refused: Mutex::new(Vec::new()),
        });
        lock(&self.live).insert(sid, live.clone());
        Ok(live)
    }

    pub(super) fn say_placeholders(&self, task_id: i64, sid: i64, gone: Vec<String>) {
        if !gone.is_empty() {
            self.emit(task_id, sid, "note", json!({"text": format!("{} empty read-only files removed from the sandbox's work folder. They are not yours and not the agent's work: claude's command sandbox puts them over names such as .bashrc while a command runs, and leaves them when it is cut short.", gone.len()), "lines": gone}));
        }
    }

    /// Settings that the account's organisation sent may have put the wall's out of force (`wall::REMOTE_SETTINGS`).
    /// Workroom sees only that the file is there and says so, in the page and in the record.
    pub(super) fn say_remote_settings(&self, task_id: i64, sid: i64) {
        let file = self
            .home
            .join("login")
            .join(format!("s{sid}"))
            .join(wall::REMOTE_SETTINGS);
        if std::fs::symlink_metadata(&file).is_ok() {
            self.emit(task_id, sid, "note", json!({"text": "This Claude account gets settings from its organisation. They can switch the wall off, so do not count on it here: the agent's tools may be able to read the sign-in.", "error": true}));
            self.note(task_id, "workroom", "wall.unsure", json!({"session": sid, "why": "the account's organisation sends settings, which outrank Workroom's"}));
        }
    }

    /// The sign-in is taken out of the sandbox's folder (`entry::SignInShown`). Nothing to take out is fine.
    pub(super) fn sign_in_out(&self, live: &Live) -> Result<(), String> {
        match &live.sign_in {
            Some(shown) => shown.take_out(),
            None => Ok(()),
        }
    }

    /// At the end of a turn, however it ended: the sign-in is taken out, and a failure to is told.
    pub(super) fn take_sign_in_out(&self, live: &Live, ctx: &TurnCtx) {
        if let Err(why) = self.sign_in_out(live) {
            self.emit(ctx.task_id, ctx.sid, "note", json!({"text": format!("{why}. Remove it by hand from Workroom's data folder (sign-in/s{}).", ctx.sid), "error": true}));
            self.note(
                ctx.task_id,
                "workroom",
                "agent.sign_in_left",
                json!({"session": ctx.sid, "why": clip(&why, 600)}),
            );
        }
    }

    /// The agent's own folder holds a link to where its sign-in file is shown inside the fence, at the place its
    /// program looks. If the agent program put a file of its own there, the file is removed unread and the link is
    /// made again. Nothing on the way there is followed: the folder is the agent's to write, and a link it made on
    /// the way (`.copilot` leading to the person's own `~/.copilot`) is removed, not walked through ([`login_place`]).
    pub(super) fn keep_login_link(&self, login: &Path, agent: &AgentEntry, live: &Live) {
        let Some(name) = agent.login_link().filter(|_| agent.login_file.is_some()) else {
            return;
        };
        let Ok(Some((dir, last))) = login_place(login, name, true) else {
            return;
        };
        let shown = lock(&live.fence).here(entry::FENCED_LOGIN_FILE);
        let right = fence::sys::readlink_at(&dir, &last)
            .is_ok_and(|to| Path::new(&to) == Path::new(&shown));
        if !right {
            let _ = fence::sys::unlink_at(&dir, &last);
            let _ = fence::sys::symlink_at(shown.as_ref(), &dir, &last);
        }
    }

    /// Settings files in the agent's own folder are removed, unused, before each turn. Workroom puts none there, so
    /// one that is there was written from inside the sandbox, and could allow tools without asking. Claude Code does
    /// not load settings files in the work copy at all (it is started with its user settings only).
    ///
    /// Each removal is written to the record. The person is warned only of a file that held something: Antigravity
    /// writes an empty `mcp_config.json` each time it starts, and Pi an `auth.json` that says `{}`, which allow nothing,
    /// and a red note before every turn for it would teach the person to pass over the one that matters
    /// ([`holds_nothing`]).
    ///
    /// Says whether a file that held something was removed: a program kept ready since the last turn
    /// (`warm.rs`) may have read it, so it is not kept on.
    pub(super) fn drop_agent_settings(
        &self,
        login: &Path,
        agent: &AgentEntry,
        task_id: i64,
        sid: i64,
    ) -> bool {
        let mut held = false;
        for name in agent.kind.own_settings() {
            // Found and removed without following a link on the way, as for the sign-in's link above.
            let Ok(Some((dir, last))) = login_place(login, name, false) else {
                continue;
            };
            let Ok(Some(meta)) = fence::sys::meta_at(&dir, &last) else {
                continue;
            };
            if meta.kind == fence::sys::Kind::Dir {
                continue;
            }
            // Asked before it is removed, by handle: a link or anything but a plain file is never called empty.
            let empty = holds_nothing(&dir, &last, &meta);
            if fence::sys::unlink_at(&dir, &last).is_err() {
                continue;
            }
            if !empty {
                held = true;
                self.emit(task_id, sid, "note", json!({"text": format!("A settings file the agent had written for itself ({name}) was removed before this turn."), "error": true}));
            }
            self.note(
                task_id,
                "workroom",
                "session.settings_removed",
                json!({"session": sid, "file": name, "empty": empty}),
            );
        }
        held
    }

    /// Pi's model list and settings for the session ([`agent::pi`]), written in its own folder before each turn in
    /// place of any the agent wrote there, without following a link it left on the way or in their place. They name
    /// the account's model at the address the sandbox reaches its server by, and how much it thinks (`pi_thinking.rs`).
    ///
    /// Says whether a file was not as it is to be now: the agent had changed it, or something else is said of the model
    /// than at the last turn. A program kept ready since then (`warm.rs`) may have read it, so it is not kept on.
    pub(super) fn write_pi_files(
        &self,
        login: &Path,
        agent: &AgentEntry,
        live: &Live,
    ) -> Result<bool, String> {
        let (Some(_), Some(server)) = (&agent.pi, &agent.server) else {
            return Ok(false);
        };
        let base_url = server_at(server, live.open.is_some());
        // Pi's folder was there before this turn: a file missing from it now, or a link on the way, was the agent's.
        let had = std::fs::symlink_metadata(login.join(".pi")).is_ok();
        let mut changed = false;
        let (told, level) = match lock(&live.pi_thinks).as_ref() {
            Some(thinks) => (thinks.told.clone(), thinks.settings_level()),
            None => (None, None),
        };
        for (rel, text) in [
            (
                agent::pi::MODELS_FILE,
                agent::pi::models_json(server, &base_url, told.as_ref()),
            ),
            (
                agent::pi::SETTINGS_FILE,
                agent::pi::settings_json(server, level),
            ),
        ] {
            let place = login.join(rel);
            let wrote = lock(&PI_WROTE).get(&place).cloned();
            let most = text.len().max(wrote.as_ref().map_or(0, String::len));
            let was = match login_place(login, rel, false) {
                Ok(Some((dir, last))) => match fence::sys::meta_at(&dir, &last) {
                    Ok(Some(meta)) => Some(read_plain(&dir, &last, &meta, most as u64)),
                    _ => None,
                },
                _ => None,
            };
            if was
                .as_ref()
                .is_some_and(|held| held.as_deref() == Some(text.as_bytes()))
            {
                lock(&PI_WROTE).insert(place, text);
                continue;
            }
            write_login_file(login, rel, &text)?;
            // Only now: had the write failed, the file would still hold what was written before.
            lock(&PI_WROTE).insert(place, text);
            // As Workroom left it, and something else to say now: no work of the agent's.
            let ours = was.as_ref().zip(wrote).is_some_and(|(held, wrote)| {
                held.as_deref().is_some_and(|held| held == wrote.as_bytes())
            });
            changed |= ours;
            if !ours && (was.is_some() || had) {
                changed = true;
                self.note(
                    live.task_id,
                    "workroom",
                    "session.settings_replaced",
                    json!({"session": live.sid, "file": rel}),
                );
            }
        }
        Ok(changed)
    }
}

/// What this Workroom last wrote in each file of [`Engine::write_pi_files`], by its path: a file that holds it still was
/// not changed by the agent. After a restart nothing is known of it, and a file that differs is said to be the agent's.
static PI_WROTE: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());

/// The file Claude Code keeps its sign-in in, in the folder named to it.
const CLAUDE_SIGN_IN: &str = ".credentials.json";

/// The agent's tools as programs, for one with no sandbox: Workroom's own and the services among them, and the
/// programs, each where it is on this machine. `start` has the places they are named by already.
fn programs_here(agent: &AgentEntry, messages: bool, start: &Start) -> Vec<Value> {
    let places = fence::none::Places::new(&start.ro_binds);
    agent::mcp::placed(
        agent::mcp::acp_servers(&agent.mcp, false, messages),
        |word| places.here(word),
    )
}

/// The most of a settings file read to see whether it holds anything ([`holds_nothing`]). One larger holds something.
const BLANK_READ: u64 = 4096;

/// Does the entry `name` of `dir`, which `meta` describes, hold nothing: a plain file of no bytes, of white space
/// alone, or of an empty JSON object (`{}`), which sets nothing in any of the files it is asked of? Opened through a handle that follows no link ([`fence::sys::pin_at`]), and only if that handle names the
/// same file `meta` does; at most [`BLANK_READ`] bytes are read. Anything that cannot be read so holds something.
fn holds_nothing(
    dir: &std::os::fd::OwnedFd,
    name: &std::ffi::OsStr,
    meta: &fence::sys::Meta,
) -> bool {
    read_plain(dir, name, meta, BLANK_READ).is_some_and(|held| {
        let said: Vec<u8> = held
            .into_iter()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        matches!(said.as_slice(), b"" | b"{}")
    })
}

/// What the entry `name` of `dir`, which `meta` describes, holds: read through a handle that follows no link
/// ([`fence::sys::pin_at`]), and only if it is a plain file of at most `most` bytes that the handle names as `meta` does.
fn read_plain(
    dir: &std::os::fd::OwnedFd,
    name: &std::ffi::OsStr,
    meta: &fence::sys::Meta,
    most: u64,
) -> Option<Vec<u8>> {
    use std::io::Read;
    if meta.kind != fence::sys::Kind::File || meta.size > most {
        return None;
    }
    let pin = fence::sys::pin_at(dir, name).ok()?;
    let same = fence::sys::meta_of(&pin)
        .is_ok_and(|m| m.kind == fence::sys::Kind::File && (m.dev, m.ino) == (meta.dev, meta.ino));
    if !same {
        return None;
    }
    let file = fence::sys::open_pinned_file(&pin).ok()?;
    let mut held = Vec::new();
    file.take(most + 1).read_to_end(&mut held).ok()?;
    (held.len() as u64 <= most).then_some(held)
}

/// What the Sandbox tab and the record say about the wall of an agent other than Claude Code.
fn acp_wall_lines(
    name: &str,
    has_sign_in: bool,
    taken_out: bool,
    not_taken_out: Option<&str>,
    replaced: bool,
    ptrace_scope: Option<&str>,
) -> Vec<String> {
    if !has_sign_in {
        return vec![format!("wall: {name} is shown no sign-in file")];
    }
    if !taken_out {
        let why = not_taken_out.unwrap_or("Workroom's data folder cannot hold a second name of it");
        return vec![format!(
            "wall: none for {name}; its sign-in file is inside the sandbox read-only for the whole turn, and its own tools can read it ({why}; a sign-in file on the same file system as Workroom's data folder can be taken out before the prompt)"
        )];
    }
    let mut lines = vec![
        format!("wall: {name} is shown its sign-in file only until its conversation is open; the file is taken out of the sandbox before the prompt is sent, so the agent's tools and commands do not find it"),
        "wall: not yet proven with the real program; a program that reads its sign-in again later in the turn says that it is not signed in".to_string(),
    ];
    if replaced {
        lines.push(format!(
            "wall: changed by whoever started this program (an extra bind at {})",
            entry::FENCED_LOGIN_DIR
        ));
    }
    match ptrace_scope.map(str::trim) {
        Some(scope) if scope != "0" => {}
        found => lines.push(format!(
            "wall: this machine may let a program read the memory of another of the same user (kernel.yama.ptrace_scope is {}), so a command could look for the sign-in in the agent program's memory",
            found.unwrap_or("not known")
        )),
    }
    lines
}

/// A `NO_PROXY` list with Workroom's own address in it (`proxy::LOCAL_AUTHORITY`, the bridge's second port), so the
/// message tools are reached on their own connection. Only that address: a bare `127.0.0.1` or `localhost` would send
/// a program straight to every place of this machine on the network list (a model server on `localhost:11434`),
/// where nothing listens inside the sandbox, instead of through the proxy that reaches it.
pub(super) fn no_proxy_with_messages(have: &str) -> String {
    let own = proxy::LOCAL_AUTHORITY;
    if have.split(',').any(|h| h == own || h == "127.0.0.1") {
        have.to_string()
    } else if have.is_empty() {
        own.to_string()
    } else {
        format!("{have},{own}")
    }
}

/// What a session's sandbox is made of, from the agent's settings: everything but its rules, which are asked at each
/// request and need no new sandbox.
pub(super) fn fence_of(agent: &AgentEntry) -> String {
    let mut a = agent.clone();
    a.rules = agent::rules::Rules::default();
    format!("{a:?}")
}

/// The folder `rel` inside a session's login folder, opened by handle with no link followed below `login`. The sandbox
/// shows that folder writable (it is the agent's home folder or `CLAUDE_CONFIG_DIR`), so whatever is there may have
/// been put there by the agent, a link to any folder of the person's included; a path joined onto it and handed to
/// `std::fs` would follow such a link, and a removal, a new link or a change of mode meant for the agent's folder
/// would land in the person's (`.copilot` made a link to their own `~/.copilot`, `.hermes` to their `~/.hermes`).
///
/// A link where a folder of `rel` should be is removed. With `make`, a missing folder is made for this user alone and
/// each one on the way is set to 0700; without it, `None` when one is missing or was a link. A file where a folder
/// should be is an error either way.
pub(crate) fn login_folder(
    login: &Path,
    rel: &str,
    make: bool,
) -> std::io::Result<Option<std::os::fd::OwnedFd>> {
    use fence::sys::{self as sys, Kind};
    let mut dir = sys::open_dir_readable(login)?;
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        let part = std::ffi::OsStr::new(part);
        match sys::meta_at(&dir, part)?.map(|m| m.kind) {
            Some(Kind::Dir) => {}
            Some(Kind::Link) => {
                sys::unlink_at(&dir, part)?;
                if !make {
                    return Ok(None);
                }
                sys::mkdir_at(&dir, part, 0o700)?;
            }
            Some(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    format!("{} is not a folder", part.to_string_lossy()),
                ))
            }
            None if make => sys::mkdir_at(&dir, part, 0o700)?,
            None => return Ok(None),
        }
        // A link put there since it was looked at is refused here, not followed.
        dir = sys::open_pinned_dir(&sys::pin_at(&dir, part)?)?;
        if make {
            sys::set_mode(&dir, 0o700)?;
        }
    }
    Ok(Some(dir))
}

/// Write the file `rel` in a session's login folder, in place of whatever is there, without following a link the
/// agent may have left on the way or in the file's place ([`login_place`]): the file is removed and made anew, for
/// this user alone.
pub(crate) fn write_login_file(login: &Path, rel: &str, text: &str) -> Result<(), String> {
    use std::io::Write;
    let shown = |e: std::io::Error| format!("cannot write {}: {e}", login.join(rel).display());
    let (dir, last) = login_place(login, rel, true)
        .map_err(shown)?
        .ok_or_else(|| format!("cannot write {}", login.join(rel).display()))?;
    match fence::sys::meta_at(&dir, &last).map_err(shown)? {
        Some(m) if m.kind == fence::sys::Kind::Dir => {
            return Err(format!("{} is a folder", login.join(rel).display()))
        }
        Some(_) => fence::sys::unlink_at(&dir, &last).map_err(shown)?,
        None => {}
    }
    let mut file = fence::sys::create_at(&dir, &last, 0o600).map_err(shown)?;
    file.write_all(text.as_bytes()).map_err(shown)
}

/// The folder that holds the file `rel` inside a session's login folder ([`login_folder`]), with the file's own name.
pub(crate) fn login_place(
    login: &Path,
    rel: &str,
    make: bool,
) -> std::io::Result<Option<(std::os::fd::OwnedFd, std::ffi::OsString)>> {
    let (up, last) = rel.rsplit_once('/').unwrap_or(("", rel));
    Ok(login_folder(login, up, make)?.map(|dir| (dir, last.into())))
}

/// What each "always allow" of an answer to a request to use `tool` is to cover: the words of `prefixes`, a list with
/// one for each command of the line, or those of `prefix`, or everything the tool does when the answer holds neither.
/// One that may not be allowed refuses them all, and says which.
fn words_to_grant(tool: &str, input: &Value, body: &Value) -> R<Vec<String>> {
    let plain = |words: &str| words.split_whitespace().collect::<Vec<_>>().join(" ");
    if body["prefixes"].is_null() {
        // Words given as anything but a text never stand for everything either.
        if !body["prefix"].is_null() && !body["prefix"].is_string() {
            return Err(no(
                400,
                "prefix is a text: the words the command starts with",
            ));
        }
        let one = plain(body["prefix"].as_str().unwrap_or(""));
        if !one.is_empty() {
            may_grant(tool, input, &one)?;
        }
        return Ok(vec![one]);
    }
    // A list that names nothing never stands for everything.
    let unclear = || {
        no(
            400,
            format!(
                "prefixes is a list of 1 to {} texts, each the words some command of the line starts with",
                rules::MOST_OFFERED
            ),
        )
    };
    let list = body["prefixes"].as_array().ok_or_else(unclear)?;
    let mut given: Vec<String> = Vec::new();
    for words in list {
        let words = plain(words.as_str().ok_or_else(unclear)?);
        if words.is_empty() {
            return Err(unclear());
        }
        may_grant(tool, input, &words)?;
        if !given.contains(&words) {
            given.push(words);
        }
    }
    if given.is_empty() || list.len() > rules::MOST_OFFERED || !body["prefix"].is_null() {
        return Err(unclear());
    }
    Ok(given)
}

/// May commands that start with the words `prefix` always be allowed, in answer to this request to use `tool`?
fn may_grant(tool: &str, input: &Value, prefix: &str) -> R<()> {
    if !rules::runs_command(tool) {
        return Err(no(
            400,
            "only a command can be allowed by the words it starts with",
        ));
    }
    if prefix.chars().count() > 200 {
        return Err(no(400, "the words to allow are at most 200 characters"));
    }
    // Words that end at a program that runs any code it is handed, or reach its code given on the line (`bash -lc`,
    // `sudo bash`, `env python3`), would let every script and every line of code through. The same rule as the words
    // offered (`rules::runs_whatever`).
    if rules::runs_whatever(prefix) {
        return Err(no(
            400,
            format!(
                "\"{prefix}\" runs any code it is given, so it would allow everything: name the script or module it \
                 runs (\"python3 -m unittest\", \"bash scripts/check.sh\"), or allow this once"
            ),
        ));
    }
    let command = rules::command_of(tool, input).unwrap_or_default();
    // One command starts with the words; on a line of several (pipes, `;`, `&&`, `||`), one of them does.
    if rules::starts_with(&command, prefix) || rules::names(&command, prefix) {
        return Ok(());
    }
    Err(no(
        400,
        if rules::is_simple(&command) {
            format!("this command does not start with \"{prefix}\"")
        } else if agent::reading::parts(&command).is_some() {
            format!("no command in this line starts with \"{prefix}\"")
        } else {
            "this line has something no words it starts with can cover (a variable, a command inside it, output to a \
             file, or the like): allow it once, or every command"
                .to_string()
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        acp_wall_lines, fence_of, holds_nothing, login_folder, login_place, no_proxy_with_messages,
    };
    use agent::kinds::AgentKind;
    use agent::rules::{Answer, Rules};
    use std::os::unix::fs::PermissionsExt;

    /// The message tools' address goes past the proxy, and nothing else of this machine does: a place on the network
    /// list at `localhost` or `127.0.0.1` is reached through the proxy, as it was before messages.
    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("wr-login-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("login")).unwrap();
        std::fs::create_dir_all(dir.join("theirs")).unwrap();
        std::fs::write(dir.join("theirs/config.json"), "the person's own").unwrap();
        std::fs::set_permissions(dir.join("theirs"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        dir
    }

    fn untouched(dir: &std::path::Path) -> bool {
        std::fs::read_to_string(dir.join("theirs/config.json"))
            .is_ok_and(|t| t == "the person's own")
            && std::fs::metadata(dir.join("theirs"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777
                == 0o755
    }

    /// A link the agent left in its own folder where Workroom makes a folder (`.copilot` leading to the person's
    /// `~/.copilot`) is removed and a folder of the session's made in its place: nothing where it led is changed.
    #[test]
    fn a_link_on_the_way_in_the_login_folder_is_removed_not_followed() {
        let dir = temp("make");
        let login = dir.join("login");
        std::os::unix::fs::symlink(dir.join("theirs"), login.join(".copilot")).unwrap();
        let (at, name) = login_place(&login, ".copilot/config.json", true)
            .unwrap()
            .unwrap();
        assert_eq!(name, "config.json");
        fence::sys::unlink_at(&at, &name).unwrap_err();
        fence::sys::symlink_at("/run/x".as_ref(), &at, &name).unwrap();
        assert!(untouched(&dir));
        let made = std::fs::symlink_metadata(login.join(".copilot")).unwrap();
        assert!(made.is_dir() && made.permissions().mode() & 0o777 == 0o700);
        assert!(login.join(".copilot/config.json").is_symlink());

        // The same for a folder made whole (Hermes' state folder), and when only looking (settings to remove).
        std::os::unix::fs::symlink(dir.join("theirs"), login.join(".hermes-install-state"))
            .unwrap();
        login_folder(&login, ".hermes-install-state", true)
            .unwrap()
            .unwrap();
        std::os::unix::fs::symlink(dir.join("theirs"), login.join(".hermes")).unwrap();
        assert!(login_place(&login, ".hermes/.env", false)
            .unwrap()
            .is_none());
        assert!(!login.join(".hermes").exists() && login.join(".hermes-install-state").is_dir());
        assert!(untouched(&dir));
        // A link deeper down is met the same way, and a file where a folder should be is refused.
        std::fs::create_dir_all(login.join(".gemini")).unwrap();
        std::os::unix::fs::symlink(dir.join("theirs"), login.join(".gemini/config")).unwrap();
        assert!(login_place(&login, ".gemini/config/hooks.json", false)
            .unwrap()
            .is_none());
        std::fs::write(login.join(".gemini/antigravity-cli"), "").unwrap();
        assert!(login_place(&login, ".gemini/antigravity-cli/settings.json", true).is_err());
        assert!(untouched(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_message_address_goes_past_the_proxy() {
        assert_eq!(no_proxy_with_messages(""), "127.0.0.1:8081");
        assert_eq!(
            no_proxy_with_messages("models.example"),
            "models.example,127.0.0.1:8081"
        );
        // A model server behind the bridge already names the bridge's address: nothing is added.
        assert_eq!(
            no_proxy_with_messages("127.0.0.1,localhost"),
            "127.0.0.1,localhost"
        );
        assert_eq!(no_proxy_with_messages("127.0.0.1:8081"), "127.0.0.1:8081");
        assert_eq!(proxy::LOCAL_AUTHORITY, "127.0.0.1:8081");
    }

    #[test]
    fn a_rule_needs_no_new_sandbox_and_a_place_on_the_network_does() {
        let a = agent::entry::AgentEntry {
            id: "claude".into(),
            kind: AgentKind::Claude,
            args: vec![],
            program: "/usr/local/bin/claude".into(),
            program_named: "/usr/local/bin/claude".into(),
            login_file: None,
            egress: vec![("api.anthropic.com".into(), 443)],
            commands_egress: vec![],
            extra_ro: vec![],
            tools: vec![],
            user_home: None,
            rules: Rules::default(),
            kept: vec![],
            server: None,
            mcp: vec![],
            hermes: None,
            pi: None,
        };
        let mut ruled = a.clone();
        ruled.rules.edits = Answer::Allow;
        assert_eq!(fence_of(&ruled), fence_of(&a));
        let mut wider = a.clone();
        wider.egress.push(("example.com".into(), 443));
        assert_ne!(fence_of(&wider), fence_of(&a));
        let mut tools = a.clone();
        tools.tools.push("/opt/node".into());
        assert_ne!(fence_of(&tools), fence_of(&a));
    }

    #[test]
    fn the_wall_of_another_agent_says_what_holds_and_what_does_not() {
        let taken = acp_wall_lines("Copilot", true, true, None, false, Some("1\n"));
        assert!(
            taken[0].contains("only until its conversation is open"),
            "{taken:?}"
        );
        assert!(taken.iter().any(|l| l.contains("not yet proven")));
        assert!(!taken.iter().any(|l| l.contains("ptrace_scope")));
        let open = acp_wall_lines("Copilot", true, true, None, false, Some("0\n"));
        assert!(
            open.iter().any(|l| l.contains("ptrace_scope is 0")),
            "{open:?}"
        );
        let unknown = acp_wall_lines("Copilot", true, true, None, false, None);
        assert!(unknown
            .iter()
            .any(|l| l.contains("ptrace_scope is not known")));
        let replaced = acp_wall_lines("Copilot", true, true, None, true, Some("1"));
        assert!(replaced
            .iter()
            .any(|l| l.contains("changed by whoever started")));
        let whole = acp_wall_lines(
            "Copilot",
            true,
            false,
            Some("Invalid cross-device link"),
            false,
            Some("1"),
        );
        assert!(
            whole.len() == 1
                && whole[0].starts_with("wall: none for Copilot")
                && whole[0].contains("cross-device"),
            "{whole:?}"
        );
        assert_eq!(
            acp_wall_lines("Copilot", false, false, None, false, Some("1")),
            vec!["wall: Copilot is shown no sign-in file".to_string()]
        );
    }

    /// Only a plain file of nothing, of white space or of an empty object holds nothing (Antigravity's empty
    /// `mcp_config.json`, Pi's `auth.json` of `{}`); a file with anything in it, a large one, a link to an empty file
    /// and a folder all hold something.
    #[test]
    fn an_empty_settings_file_holds_nothing() {
        let dir = temp("blank");
        let login = dir.join("login");
        std::fs::write(login.join("empty.json"), "").unwrap();
        std::fs::write(login.join("blank.json"), " \n\t\r\n").unwrap();
        std::fs::write(login.join("object.json"), "{\n}\n").unwrap();
        std::fs::write(login.join("full.json"), r#"{"a": {}}"#).unwrap();
        std::fs::write(login.join("list.json"), "{}{}").unwrap();
        std::fs::write(login.join("big.json"), " ".repeat(5000)).unwrap();
        std::os::unix::fs::symlink(login.join("empty.json"), login.join("link.json")).unwrap();
        std::fs::create_dir(login.join("folder.json")).unwrap();
        let fd = fence::sys::open_dir_readable(&login).unwrap();
        let ask = |name: &str| {
            let name = std::ffi::OsStr::new(name);
            let meta = fence::sys::meta_at(&fd, name).unwrap().unwrap();
            holds_nothing(&fd, name, &meta)
        };
        assert!(ask("empty.json"));
        assert!(ask("blank.json"));
        assert!(ask("object.json"));
        assert!(!ask("full.json"));
        assert!(!ask("list.json"));
        assert!(!ask("big.json"));
        assert!(!ask("link.json"));
        assert!(!ask("folder.json"));
        // A file put in the place of the one that was looked at is not taken for it.
        let name = std::ffi::OsStr::new("full.json");
        let seen = fence::sys::meta_at(&fd, std::ffi::OsStr::new("empty.json"))
            .unwrap()
            .unwrap();
        assert!(!holds_nothing(&fd, name, &seen));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
