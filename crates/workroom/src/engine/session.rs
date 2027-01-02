//! A session: the answers to what its agent asks, and the fence it runs behind. The steps in which that is made are in
//! files of their own: `making` says what it is made of, makes it and keeps it, `before` refuses and clears the way,
//! `shown`, `programs` and `env` fill what it starts with, `way_out` gives it its proxy, and `told` says what was made.

use super::no_sandbox::server_at;
use super::*;
use crate::settings::sandbox_off::{Began, Runs};

mod before;
mod env;
mod for_search;
#[cfg(test)]
mod for_search_tests;
mod making;
mod programs;
mod shown;
mod told;
mod way_out;

impl Engine {
    pub fn answer(self: &Arc<Self>, perm_id: i64, body: &Value) -> R<Value> {
        self.answer_as(perm_id, body, None)
    }

    /// The answer to a request could not be sent to the agent, for the reason `e`: the request waits for one again, as long
    /// as its turn runs. Gives what the person is told.
    pub(super) fn asks_again(&self, perm_id: i64, task_id: i64, e: &str) -> Refusal {
        let waits = self.save_soon(
            &format!("that a question of task {task_id} waits for an answer again"),
            move |c| {
                db::exec(
                    c,
                    "UPDATE permissions SET answer = '', answered_ts = 0, person_id = '', state = CASE WHEN EXISTS \
                     (SELECT 1 FROM turns WHERE id = turn_id AND state = 'running') THEN 'pending' ELSE 'cancelled' END \
                     WHERE id = ?1",
                    params![perm_id],
                )
            },
            move |eng| {
                eng.emit(task_id, 0, "state", json!({"permission": perm_id}));
            },
        );
        let more = if waits {
            ""
        } else {
            ". That it still waits for one could not be saved yet, so the question may be gone from the page: Workroom goes \
             on trying, and shows it again if the turn still runs then"
        };
        no(
            500,
            format!("the answer could not be sent to the agent: {e}{more}"),
        )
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
            let taken = (h.pending.remove(&perm_id), h.held.remove(&perm_id));
            (!response.is_null()).then(|| (response.to_string(), h.stdin.clone(), taken))
        };
        // ACP version 1 carries no words with a refusal (above; Workroom's own tools do): they wait in the box first,
        // so an agent that ends its turn at once finds them. One that offers steering is given them before the no goes,
        // and takes them out of the box only when it answers "injected" (`acp_steer.rs`); otherwise they wait as one
        // message per turn.
        let acp_note =
            decision == "deny" && !message.is_empty() && tool.starts_with("acp:") && sent.is_some();
        if acp_note {
            self.refusal_note(&live, sent.as_ref().map(|s| &s.1), task_id, &p, &message);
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
        if let Some((line, stdin, taken)) = &sent {
            write_line(stdin, line).map_err(|e| {
                // The turn's program is this one still: it waits for the answer as before.
                let mut turn = lock(&live.turn);
                if let Some(h) = turn.as_mut().filter(|h| Arc::ptr_eq(&h.stdin, stdin)) {
                    h.pending.extend(taken.0.clone().map(|p| (perm_id, p)));
                    h.held.extend(taken.1.clone().map(|p| (perm_id, p)));
                }
                drop(turn);
                self.asks_again(perm_id, task_id, &e)
            })?;
            // So that the flow check sees an agent that ends its turn before the rest of the answer is kept.
            crate::test_hooks::wait(test_hook!("WORKROOM_TEST_ANSWER_SENT_PAUSE_MS"));
        }
        if rule.is_none() {
            self.later_is_over(task_id, "answer");
        }
        let line = sent.map(|(line, ..)| line);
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
                    params![now(), sid, p["turn_id"].as_i64().unwrap_or(0), redact(line)],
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

    /// Queue a person's words with a refusal to an ACP agent, naming the request they are about. Where the agent
    /// offers steering, [`Self::refusal_note`] then sends them into the running turn; otherwise they stay waiting to go
    /// as the person's next message (a turn that has ended meanwhile is followed at once).
    pub(super) fn refusal_note_next(
        self: &Arc<Self>,
        task_id: i64,
        asked: &Value,
        message: &str,
    ) -> Option<String> {
        let input = asked["input"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .unwrap_or(Value::Null);
        let tool = asked["tool"].as_str().unwrap_or("");
        // The command or path it asked for, as the agent gave it (Antigravity CLI says `CommandLine` and `Path`).
        // One of no kind Workroom knows is named as the agent named it.
        let what = rules::command_of(tool, &input)
            .or_else(|| called(tool, &input))
            .or_else(|| {
                let input = match tool == rules::UNNAMED_TOOL {
                    true => &input["input"],
                    false => &input,
                };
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
            return None;
        }
        Some(text.trim().to_string())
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
        let making = self.making(sid, task, access, began)?;
        if let Some(live) = self.still_fits(&making)? {
            *lock(&live.pi_thinks) = making.pi_thinks;
            return Ok(live);
        }
        // Before anything is made.
        self.refuse_before(&making)?;
        let key = self.key_for_proxy(&making.agent)?;
        self.fresh_folder(&making)?;
        let open = self.open_or_forget(&making)?;

        // What it is made of. Each step adds to the one `start`, and their order is part of what the sandbox is: of two
        // binds at one place the later wins, and so does the later value of a variable.
        let mut start = self.start_to_fill(&making)?;
        let shown = self.show(&making, open.as_ref(), &mut start)?;
        let wall_lines = told::wall_lines(&making, &shown);
        self.hermes_settings(&making, &mut start)?;
        let pi = self.pi_settings(&making, &mut start)?;
        self.env_of_program(&making, &mut start)?;
        let git_view = self.show_repositories(&making, &mut start)?;
        env::env_of_path(&making, &shown, &mut start);
        env::env_of_server(&making, &pi, &mut start)?;

        // The sandbox, its way out, and what is said of it.
        let made = self.make(&making, start)?;
        let egress = self.way_out(&making, open.as_ref(), &shown, &made.fence, key)?;
        self.tell_what_was_made(&making, &shown, &made, wall_lines, &git_view);
        Ok(self.keep(making, shown, open, made, egress))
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
