//! Starting a turn's program: the waiting messages it is given, the notes it is told, its command line, and the process itself.

use super::super::warm::{self, Program};
use super::*;
use std::os::unix::process::ExitStatusExt;
use std::time::Instant;

fn has_ended(child: &Mutex<Child>) -> bool {
    matches!(lock(child).try_wait(), Ok(Some(_)))
}

impl Engine {
    /// Give the running Claude Code turn the person's waiting messages (or only the one `only` names), in their
    /// order. It reads them in once its tool calls end, within the same turn. Returns how many went in.
    pub(in crate::engine) fn steer(&self, live: &Live, only: Option<i64>) -> usize {
        let Some(ctx) = lock(&live.steerable).clone() else {
            return 0;
        };
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT * FROM queued WHERE task_id = ?1 AND (?2 IS NULL OR id = ?2) ORDER BY now DESC, pos, id",
                    params![ctx.task_id, only],
                )
            })
            .unwrap_or_default();
        let mut sent = 0;
        for listed in rows {
            let id = listed["id"].as_i64().unwrap_or(0);
            // One about the next sandbox (a folder just shared) waits for this turn to end: this sandbox lacks it. So do
            // those after it, which go in their order, after it.
            if composer::Extra::stored_in(&listed).after_turn {
                break;
            }
            // What a reopening has to tell first goes along, as it does with a message that starts a turn.
            let mut told = composer::Extra {
                queued: Some(id),
                ..Default::default()
            };
            let text = listed["text"].as_str().unwrap_or("");
            let Ok(first) = self.with_told_first(ctx.task_id, text, &mut told) else {
                // It can't be read, and would be lost with the message, which waits.
                break;
            };
            // Taken out of the line first: a message is given to the agent once, whichever asks first. It goes as
            // it is when it leaves the line.
            let Ok(Some(row)) = self.db(|c| composer::take_queued(c, id)) else {
                continue;
            };
            let text = row["text"].as_str().unwrap_or("").to_string();
            let mut extra = composer::Extra::stored_in(&row);
            extra.preface = told.preface;
            extra.mentions = composer::mentions_in(&text, &ctx.worktree);
            self.save_attached(ctx.task_id, ctx.sid, live, &mut extra);
            self.marks_now(ctx.task_id, &mut extra);
            let mut content =
                vec![json!({"type": "text", "text": ctx.words(&extra.text_after(&text, true))})];
            content.extend(extra.images.iter().map(|(kind, data, _)| {
                json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}})
            }));
            let message = json!({"type": "user", "message": {"role": "user", "content": content}, "parent_tool_use_id": null});
            if let Err(why) = self.send(live, &ctx, &message) {
                // The turn is ending: the message waits for the next one, as it would have.
                let _ = self.db(|c| composer::queued_back(c, &row));
                eprintln!("workroom: a waiting message could not go into the running turn: {why}");
                break;
            }
            sent += 1;
            self.first_was_told(ctx.task_id, ctx.turn_id, &first);
            let attached = extra.shown();
            let mut said = json!({"text": text, "by": "person", "role": ctx.role, "turn": ctx.turn_id, "attachments": attached,
                "mentions": extra.mentions, "steered": true, "agent": self.speaker(ctx.task_id)});
            extra.show_marks(&mut said);
            self.emit(ctx.task_id, ctx.sid, "prompt", said);
            let whose = people::of(&row);
            let mut entry = json!({"session": ctx.sid, "turn": ctx.turn_id, "queued": id, "text": clip_clean(&text, 2000),
                "attachments": attached, "mentions": extra.mentions});
            extra.count_marks(&mut entry);
            people::by(whose, || {
                self.note(ctx.task_id, "person", "prompt.steer", entry);
            });
        }
        if sent > 0 {
            if let Ok(q) = self.queued(ctx.task_id) {
                self.emit(ctx.task_id, 0, "queue", json!({"queued": q}));
            }
        }
        sent
    }

    pub(in crate::engine) fn send(
        &self,
        live: &Live,
        ctx: &TurnCtx,
        value: &Value,
    ) -> Result<(), String> {
        let line = value.to_string();
        let stdin = lock(&live.turn)
            .as_ref()
            .map(|h| h.stdin.clone())
            .ok_or("the agent's input is closed")?;
        write_line(&stdin, &line)?;
        self.frame(ctx, "out", &line);
        Ok(())
    }

    /// Start the agent program behind the session's fence, give it the prompt, and read what it sends until it
    /// ends. This runs on the turn's own thread, which lives until the program has ended: the kernel ends the
    /// program when the thread that started it is gone, so a killed Workroom leaves nothing running.
    pub(in crate::engine) fn drive(&self, live: &Arc<Live>, ctx: &TurnCtx) -> TurnEnd {
        let mut end = TurnEnd::default();
        // The project's agent: a project can run another program than the rest.
        let agent = match self.agent_in_turn(ctx.task_id, live) {
            Ok(agent) => agent,
            Err(e) => {
                end.error = Some(format!(
                    "the task's agent cannot be started as its settings say: {}",
                    e.text
                ));
                return end;
            }
        };
        // A machine with no agent program, where the task runs as the default login: nothing to start. Said before
        // the sandbox is set up, so the person reads at once what to install or add.
        if !agent.program_found() {
            end.error = Some(crate::engine::task_agent::no_program_said());
            return end;
        }
        // A side question reads and answers: nothing is set up for it, and the notices below are the task's.
        if self.is_side(ctx.task_id) {
            return self.run_turn(live, ctx, &agent);
        }
        // A sandbox new to this turn gets the project's setup first, in a sandbox of its own (`setup.rs`).
        // The person learns at the start, not from the agent's last lines, that nothing will check this work.
        self.no_check_notice(ctx);
        self.initiative_notice(ctx);
        self.packages_notice(ctx);
        self.runtime_notice(ctx);
        self.serving_notice(ctx);
        // In the task that makes a quick check from the person's sentences, what its agent needs is there before it starts.
        // Before the setup, which may leave files that are not the person's.
        let more = self.own_words_before_turn(live, ctx).map(|prompt| TurnCtx {
            prompt,
            ..ctx.clone()
        });
        let ctx = more.as_ref().unwrap_or(ctx);
        if !live.set_up.load(Ordering::SeqCst) {
            self.set_up_sandbox(live, ctx);
        }
        self.run_turn(live, ctx, &agent)
    }

    /// Give the turn to the agent's program, one kept ready or a new one, with nothing counted yet.
    fn run_turn(&self, live: &Arc<Live>, ctx: &TurnCtx, agent: &AgentEntry) -> TurnEnd {
        let mut end = TurnEnd {
            count: crate::budgets::Count::new(ctx.total_before),
            ..TurnEnd::default()
        };
        let acp = agent.protocol() == Protocol::Acp;
        let argv = if acp {
            self.acp_argv(live, agent, ctx, &mut end)
        } else {
            self.claude_argv(agent, ctx)
        };
        let key = self.warm_key(ctx, &argv);
        self.run_agent(live, ctx, argv, acp, end, key)
    }

    /// Claude Code's words: its headless stream, Workroom's note and the project's instructions, and settings from
    /// nowhere but its user settings.
    pub(super) fn claude_argv(&self, agent: &AgentEntry, ctx: &TurnCtx) -> Vec<OsString> {
        let mut argv: Vec<OsString> = [
            agent.fenced_program().as_str(),
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-prompt-tool",
            "stdio",
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let mut add = |words: &[&str]| argv.extend(words.iter().map(OsString::from));
        if ctx.mode == "accept-edits"
            && self
                .agent_of_task(ctx.task_id)
                .is_ok_and(|a| a.rules.edits != rules::Answer::Deny)
        {
            // A task made before the rules refused file edits does not edit without asking now: the request comes
            // to the rules, which refuse it. The rules are the project's, when it has its own.
            add(&["--permission-mode", "acceptEdits"]);
        } else if ctx.mode == "plan" {
            add(&["--permission-mode", "plan"]);
        }
        if let Some(model) = model_flag(agent.server.as_ref(), &ctx.model) {
            add(&["--model", model]);
        }
        if !ctx.effort.is_empty() {
            add(&["--effort", &ctx.effort]);
        }
        if !ctx.resume.is_empty() {
            add(&["--resume", &ctx.resume]);
            // The first turn of a side question, or of a task begun from an earlier message of another, goes on in a copy,
            // under a name of its own.
            if self.is_copy(ctx.task_id, &ctx.resume)
                || self.begins_in_copy(ctx.task_id, &ctx.resume)
            {
                add(&["--fork-session"]);
            }
        }
        // The program is started with its user settings only (below), so it does not load the project's CLAUDE.md
        // itself. Workroom hands the text over, with the project's AGENTS.md: the project's instructions are
        // followed, its settings are not.
        let web = self.web_for(ctx.task_id);
        let mut system = format!(
            "{}{}",
            where_it_runs(
                &for_folder(AUTHOR_NOTE, self.task_is_kept(ctx.task_id)),
                ctx.open.is_some(),
                &agent.told_network(),
                web.as_ref(),
            ),
            self.chat_note(ctx.task_id)
        );
        system.push_str(&may_do(ctx.access, ctx.open.is_some()));
        system.push_str(&self.guidance_note(ctx));
        if let Some(text) = self.org_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.workspace_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.goal_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.instructions_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.memory_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.files_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.named_agent_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.shares_note(ctx) {
            system.push_str(&text);
        }
        if let Some(text) = self.work_note_for(ctx, self.workroom_server_for(ctx.task_id)) {
            system.push_str(&text);
        }
        system.push_str(&self.project_notes(ctx));
        system.push_str(&self.parts_note(ctx));
        add(&["--append-system-prompt", &ctx.words(&system)]);
        // The folders the person shared are read-only binds below /opt/ref: the program's file tools refuse a path
        // outside its working folders (`blockReadsOutsideWorkingDirectories`, the wall), so the place is named as one
        // of them. Nothing there can be written: the binds are read-only. `--add-dir` takes every word up to the next
        // flag, so a flag follows it.
        if self.has_shares(ctx) {
            add(&["--add-dir", super::super::shares::SHARE_ROOT]);
            // With no sandbox the folders are links there, and the program looks at where a link leads.
            for (folder, _) in agent.extra_ro.iter().filter(|_| ctx.open.is_some()) {
                add(&[folder]);
            }
        }
        // The other projects' copies are working folders of the turn as well: its file tools refuse a path outside them.
        for part in &ctx.parts {
            add(&["--add-dir", &part.here()]);
        }
        // Settings files in the work copy (the project's, or ones an agent wrote there) are not loaded: what a
        // tool may do is decided in Workroom's page and nowhere else.
        add(&["--setting-sources", "user"]);
        if let Some(open) = &ctx.open {
            add(&["--settings", &open.claude_settings().to_string_lossy()]);
        }
        // Of its own web tools, those that do not work here are off: it is given Workroom's (`web.rs`), and not two of
        // each. The flag takes every word up to the next flag, and one always follows it.
        if let Some(off) = web.as_ref().and_then(|w| w.switched_off()) {
            add(&["--disallowedTools", off]);
        }
        // MCP servers: exactly those of the task's agent (`agent::mcp`), from a list Workroom wrote where the
        // sandbox cannot change it, and no other. `--strict-mcp-config` keeps out every list the program would
        // find itself: a `.mcp.json` in the work copy, its own `.claude.json`, a plugin's. With no tools there is
        // no list, and so no server at all.
        // `--mcp-config` takes every word up to the next flag, so the flag after it must stay where it is.
        if !agent.mcp.is_empty() || self.workroom_server_for(ctx.task_id) {
            add(&["--mcp-config", entry::FENCED_MCP_CONFIG]);
        }
        add(&["--strict-mcp-config"]);
        argv
    }

    /// The standing notes of the organization the task was made in, as they were when the task was made, for its
    /// author. They are the person's words for all of the organization's work, so they come before the named
    /// agent's own and the project's file.
    pub(in crate::engine) fn org_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.task(ctx.task_id).ok()?;
        let name = task.org_name.as_str().trim();
        let notes = task.org_notes.as_str().trim();
        (!notes.is_empty()).then(|| {
            format!("\n\nThis task belongs to the person's organization {name:?}. Its standing notes, which you follow:\n\n{notes}")
        })
    }

    /// The standing notes of the workspace the task's project was in when the task was made, as they were then. They come
    /// right after the organization's, which it is a part of.
    pub(in crate::engine) fn workspace_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.task(ctx.task_id).ok()?;
        let name = task.workspace_name.as_str().trim();
        let notes = task.workspace_notes.as_str().trim();
        (!notes.is_empty()).then(|| {
            format!("\n\nThis task belongs to {name:?}, a workspace (a part) of the person's organization. Its standing notes, which you follow:\n\n{notes}")
        })
    }

    /// The goal the task is in, and its notes as the task was given them, for its author. A goal is what the work
    /// is for across projects, so it comes after the organization's notes and before the named agent's own.
    pub(in crate::engine) fn goal_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.task(ctx.task_id).ok()?;
        if task.goal.is_empty() {
            return None;
        }
        let name = task.goal_name.as_str().trim();
        let notes = task.goal_notes.as_str().trim();
        let mut out = format!(
            "\n\nThis task is part of the person's goal {name:?}, which other tasks, in this project and others, work toward too."
        );
        if !notes.is_empty() {
            out.push_str(&format!(" The goal's notes, which you follow:\n\n{notes}"));
        }
        Some(out)
    }

    /// What the agent is told before its next prompt when its last turn's files were put back for holding something
    /// shaped like a sign-in token ([`tokens_note_of`]).
    pub(super) fn tokens_note(&self, sid: i64) -> Option<String> {
        self.db(|c| tokens_note_of(c, sid)).ok().flatten()
    }

    /// The instructions of the named agent the task was started as, as they were when the task was made, for its
    /// author. They are the person's words, so they come before the project's file. After them its notes, which the
    /// person approved, and how it may suggest a change of them (`suggestions.rs`).
    pub(in crate::engine) fn named_agent_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.task(ctx.task_id).ok()?;
        let name = task.agent_name.as_str().trim();
        let instructions = task.agent_notes.as_str().trim();
        let mut out = String::new();
        if !name.is_empty() && !instructions.is_empty() {
            out.push_str(&format!("\n\nThe person set this task up for their agent {name:?}. Their instructions for it, which you follow:\n\n{instructions}"));
        }
        out.push_str(&self.notes_note(&task));
        (!out.is_empty()).then_some(out)
    }

    /// The project's own instructions for its agent, each of [`PROJECT_NOTE_FILES`] the project has, in that order, each
    /// said with its file's name, together no longer than [`MAX_PROJECT_NOTES`]; empty when it has none. Claude Code
    /// is given them in its system prompt, an ACP agent ahead of its conversation's first prompt.
    ///
    /// Each file is read as the task's worktree has it, a plain file and not a link. A turn that only reads the work, or
    /// tries things in a copy of it, gets them as they were at the task's base commit, before the task's own changes: an
    /// agent that changed the work could otherwise write the instructions of the agent that judges it. So does an agent of a team chat, whose
    /// folder holds what its teammates wrote.
    pub(in crate::engine) fn project_notes(&self, ctx: &TurnCtx) -> String {
        let base = if self.notes_from_base(ctx) {
            let Some(base) = self
                .task(ctx.task_id)
                .ok()
                // Never as another task's agent left them in a turn: what the person let into the project counts.
                .map(|t| self.counted_in_project(t.id, &t.base_sha))
                .filter(|b| !b.is_empty())
            else {
                return String::new();
            };
            Some(base)
        } else {
            None
        };
        let mut left = MAX_PROJECT_NOTES;
        notes_in(&ctx.worktree, base.as_deref(), &mut left)
            .iter()
            .map(|(name, text)| {
                format!(
                    "\n\nThe project's own instructions (its {name}), which you follow:\n\n{text}"
                )
            })
            .collect()
    }

    /// Is the agent given a project's instructions as they were where the task began, and not as the work has them?
    pub(super) fn notes_from_base(&self, ctx: &TurnCtx) -> bool {
        ctx.access.keeps_nothing() || self.in_a_team(ctx.task_id)
    }

    /// Start the program behind the fence and read what it sends until it ends. With `key` (`agent.warm_minutes`),
    /// the program kept ready after the session's last turn takes this one when it was started with the same, and
    /// this turn's program is kept after its answer when the turn went well (`warm.rs`).
    pub(super) fn run_agent(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        argv: Vec<OsString>,
        acp: bool,
        mut end: TurnEnd,
        key: Option<String>,
    ) -> TurnEnd {
        live.may_park.store(0, Ordering::SeqCst);
        if end.error.is_some() {
            return end;
        }
        if live.is_ended() {
            end.error = Some("stopped before the agent's program was started".into());
            return end;
        }
        // A program kept from the last turn, started with what this one would be. One that was not is ended.
        let taken = match &key {
            Some(key) => warm::take(live, key, &ctx.resume, acp),
            None => {
                warm::end_kept(live);
                warm::Taken::None
            }
        };
        let (kept, late) = match taken {
            warm::Taken::Kept(kept, late) => (Some(*kept), late),
            warm::Taken::Gone => {
                self.kept_gone(ctx, "");
                (None, Vec::new())
            }
            warm::Taken::None => (None, Vec::new()),
        };
        let again = kept.is_some();
        end.kept = again;
        let answers = kept.as_ref().is_some_and(|k| k.answers);
        let (program, acp_kept) = match kept {
            Some(kept) => (kept.program, kept.acp),
            None => match self.start_agent(live, ctx, &argv) {
                Ok(program) => (program, None),
                Err(why) => {
                    end.error = Some(why);
                    return end;
                }
            },
        };
        // The sign-in is shown from here: an ACP agent's until its conversation is open, Claude Code's for the turn.
        // An ACP agent kept ready has its conversation open: it is not shown its sign-in again.
        if again && !acp {
            if let Some(shown) = live.sign_in.as_ref() {
                if let Err(why) = shown.show() {
                    self.emit(
                        ctx.task_id,
                        ctx.sid,
                        "note",
                        json!({"text": format!("{why}. The agent goes on without it."), "error": true}),
                    );
                }
            }
        }
        let Program {
            stdin,
            child,
            unit,
            lines,
            tail,
            errors,
            run,
            scratch,
        } = program;
        if let Some(unit) = &unit {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE turns SET unit = ?1 WHERE id = ?2",
                    params![unit, ctx.turn_id],
                )
            });
        }
        lock(&tail).clear();
        *lock(&live.turn) = Some(TurnHandle {
            stdin: stdin.clone(),
            child: child.clone(),
            unit: unit.clone(),
            pending: HashMap::new(),
            held: HashMap::new(),
        });
        if key.is_some() {
            live.may_park.store(ctx.turn_id, Ordering::SeqCst);
        }
        // A stop that came while the program was being started found nothing to end. It is ended now.
        if live.is_ended() {
            live.end_program(&child);
            if let Some(unit) = &unit {
                kill_unit(unit);
            }
        }
        if again {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "note",
                // The program is running: from here the turn waits for the model, not for anything to start.
                json!({"text": "The agent was kept ready from the last turn: it goes on without starting again.", "kept_ready": true,
                    "waiting": self.waiting_on(ctx.task_id, &ctx.prompt)}),
            );
            self.note(
                ctx.task_id,
                "workroom",
                "agent.kept_ready",
                json!({"session": ctx.sid, "turn": ctx.turn_id, "resumes": ctx.resume}),
            );
        }
        // The commands it runs may be paused while memory is short. Until this is dropped, which lets them go.
        let root = lock(&child).id();
        let memory = Arc::new(self.watch_agent(root, ctx.task_id, ctx.sid));
        // While Claude Code runs, a sign-in that another Claude session renews is shown in place of the old one, whose
        // token stops working then. Looked at twice a second.
        let watching = Arc::new(Watching::default());
        let renewed = Arc::new(AtomicUsize::new(0));
        let watcher = (!acp && live.sign_in.is_some()).then(|| {
            let (live, watching, renewed) = (live.clone(), watching.clone(), renewed.clone());
            std::thread::spawn(move || {
                let mut said = false;
                while watching.pause(Duration::from_millis(500)) {
                    match live.sign_in.as_ref().map(|s| s.refresh()) {
                        Some(Ok(true)) => {
                            renewed.fetch_add(1, Ordering::SeqCst);
                        }
                        Some(Err(why)) if !said => {
                            said = true;
                            eprintln!("workroom: {why}");
                        }
                        _ => {}
                    }
                }
            })
        });
        // A program that sends nothing for `agent.quiet_minutes`, while no request of its waits for the person, is
        // ended: a turn that hangs (a model server that stopped answering, a program stuck on its own) would otherwise
        // hold its sandbox and its item for good, and a schedule that skips while its last item runs would never
        // fire again. Looked at every few seconds.
        // Measured on a clock that only goes forward (`Instant`): a step of the wall clock (a time server's
        // correction, a clock set by hand) neither ends a turn early nor keeps a hung one. `heard` is the
        // milliseconds since `since` at the last line.
        let quiet = self.agents().quiet_secs;
        let since = std::time::Instant::now();
        let heard = Arc::new(AtomicU64::new(0));
        let quieted = Arc::new(AtomicBool::new(false));
        let quiet_watch = (quiet > 0).then(|| {
            let (live, child, memory, watching, heard, quieted) = (
                live.clone(),
                child.clone(),
                memory.clone(),
                watching.clone(),
                heard.clone(),
                quieted.clone(),
            );
            std::thread::spawn(move || {
                while watching.pause(Duration::from_millis(QUIET_LOOK_MS)) {
                    let waits_for_person = lock(&live.turn)
                        .as_ref()
                        .is_some_and(|t| !t.pending.is_empty());
                    let at = since.elapsed().as_millis() as u64;
                    if waits_for_person || memory.paused() {
                        heard.store(at, Ordering::SeqCst);
                    } else if at.saturating_sub(heard.load(Ordering::SeqCst))
                        >= minutes_waited(quiet) * 1000
                    {
                        quieted.store(true, Ordering::SeqCst);
                        // As a stop does: the program's group, and its whole systemd scope when it has one, so that
                        // a process of the turn that left the group and holds its output does not keep the turn
                        // reading.
                        live.end_program(&child);
                        end_at_once(&live);
                        break;
                    }
                }
            })
        });
        let user_message = || {
            let mut content = vec![
                json!({"type": "text", "text": ctx.words(&ctx.extra.text_after(&ctx.prompt, ctx.persons_message()))}),
            ];
            content.extend(ctx.extra.images.iter().map(|(kind, data, _)| {
                json!({"type": "image", "source": {"type": "base64", "media_type": kind, "data": data}})
            }));
            json!({"type": "user", "message": {"role": "user", "content": content}})
        };
        let first = match (acp, again) {
            (true, false) => vec![self.acp_first()],
            // A kept ACP agent's conversation is open: its prompt goes below.
            (true, true) => Vec::new(),
            // A kept Claude Code said what it offers when it started. Where its running total stands is asked before
            // the prompt, so that this turn's own use can be told from it.
            (false, true) => vec![Self::total_first(ctx), user_message()],
            // What the program offers (its models and commands) comes back first; it costs no call to the model.
            (false, false) => vec![
                json!({"type": "control_request", "request_id": OFFER_REQUEST, "request": {"subtype": "initialize"}}),
                Self::total_first(ctx),
                user_message(),
            ],
        };
        if !acp {
            end.asking.early = again;
            for line in &late {
                let line = String::from_utf8_lossy(line);
                self.on_line(live, ctx, line.trim_end_matches(['\n', '\r']), &mut end);
            }
            Self::early_over(&mut end);
            end.asking.early = answers;
            if again {
                end.count.program_goes_on();
            }
        }
        for message in &first {
            if let Err(e) = self.send(live, ctx, message) {
                end.error = Some(e);
                break;
            }
        }
        Self::acp_starts_at(ctx, acp_kept.as_ref().and_then(|k| k.stands), &mut end);
        if let Some(kept) = acp_kept {
            self.acp_again(live, ctx, &mut end, kept, &late);
        }
        // Nothing is sent into a kept program after its prompt before it has said something: it may have ended.
        let mut steers = !acp && end.error.is_none();
        if steers && !again {
            *lock(&live.steerable) = Some(ctx.clone());
        }
        let mut silent = true;
        // Read until the output ends; or, for a program that may be kept, until its answer asks for that and the
        // turn went well enough to keep it.
        let mut asked_to_keep = false;
        let mut parked = false;
        let mut left_ended = false;
        // An agent program that only starts another one never reaches its model (`launchers.rs`).
        let mut launcher = launchers::Watch::new(!again);
        let ran_a_tool = |end: &TurnEnd| end.parts.tools > 0 || end.acp.ran_a_tool();
        loop {
            if end.error.is_none() {
                if let Some(why) = launcher.look(live, ran_a_tool(&end)) {
                    end.error = Some(why);
                    live.end_program(&child);
                    end_at_once(live);
                }
            }
            match lines.recv_timeout(Duration::from_millis(100)) {
                Ok(warm::Out::Line(buf)) => {
                    heard.store(since.elapsed().as_millis() as u64, Ordering::SeqCst);
                    silent = false;
                    if std::mem::take(&mut steers) && again {
                        *lock(&live.steerable) = Some(ctx.clone());
                    }
                    let line = String::from_utf8_lossy(&buf);
                    let line = line.trim_end_matches(['\n', '\r']);
                    if acp {
                        self.on_acp_line(live, ctx, line, &mut end);
                    } else {
                        self.on_line(live, ctx, line, &mut end);
                    }
                }
                Ok(warm::Out::TooLong) => {
                    end.error =
                        Some("the agent sent a line longer than 16 MiB; the turn was ended".into());
                    live.end_program(&child);
                    break;
                }
                Ok(warm::Out::End) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                // With no sandbox what the program left running does not end with it, and may hold its output open.
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                    if live.open.is_some() && has_ended(&child) =>
                {
                    lock(&live.fence).end_left();
                    if std::mem::replace(&mut left_ended, true) {
                        break;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            if !acp {
                self.total_again(live, ctx, &mut end);
            }
            if !asked_to_keep && live.park.load(Ordering::SeqCst) >= ctx.turn_id {
                asked_to_keep = true;
                if self.keeps_after(live, &end) {
                    lock(&live.turn).take();
                    parked = true;
                    break;
                }
                // Not kept: the turn ends as any other, its program with it.
                close_input(live);
            }
        }
        let answered = end
            .result
            .as_ref()
            .is_some_and(|r| !r["is_error"].as_bool().unwrap_or(false));
        if end.error.is_none() && !answered && !live.stop_asked.load(Ordering::SeqCst) {
            end.error = launcher.at_the_end(live, ran_a_tool(&end));
        }
        watching.end();
        if let Some(watcher) = watcher {
            let _ = watcher.join();
        }
        if let Some(watch) = quiet_watch {
            let _ = watch.join();
        }
        // Before the program is held for the next turn, or waited for until it has ended.
        drop(memory);
        if parked {
            self.take_sign_in_out(live, ctx);
            end.stderr = redact(&lock(&tail)).into_owned();
            let program = Program {
                stdin,
                child,
                unit,
                lines,
                tail,
                errors,
                run,
                scratch,
            };
            let conversation = self
                .row("sessions", ctx.sid)
                .ok()
                .and_then(|s| s["agent_session"].as_str().map(str::to_string))
                .unwrap_or_default();
            let acp_kept = acp.then(|| end.acp.kept(&end.model, end.count.program_stands()));
            let secs = self.agents().warm_secs;
            match warm::keep(
                live,
                program,
                key.unwrap_or_default(),
                conversation,
                acp_kept,
                end.asking.answered,
                secs,
            ) {
                Ok(_) => {
                    end.parked = true;
                    self.warm_cap();
                    return end;
                }
                Err(not_kept) => {
                    let (program, why) = *not_kept;
                    // It could not be held still: it is not kept, and ends as any other turn's program.
                    eprintln!("workroom: the agent program was not kept ready: {why}");
                    *lock(&live.turn) = Some(TurnHandle {
                        stdin: program.stdin.clone(),
                        child: program.child.clone(),
                        unit: program.unit.clone(),
                        pending: HashMap::new(),
                        held: HashMap::new(),
                    });
                    close_input(live);
                    return self.program_ended(live, ctx, program, end, None);
                }
            }
        }
        let program = Program {
            stdin,
            child,
            unit,
            lines,
            tail,
            errors,
            run,
            scratch,
        };
        // It ended as it was let go on (one that was gone before is found by `warm::take`): it takes nothing any more, so
        // nobody has read the prompt, and a new program is started for the turn as if none had been kept. Claude Code is
        // asked where its total stands ahead of the prompt, and answers that at once: without a word it has read
        // neither. Another agent may work on a prompt it has read and say nothing for a while: it is not sent twice.
        let unread = match &end.error {
            None => !acp,
            Some(why) => why.starts_with(NOT_WRITTEN),
        };
        let gone = again
            && silent
            && unread
            && !live.stop_asked.load(Ordering::SeqCst)
            && !quieted.load(Ordering::SeqCst)
            && program.scratch.as_ref().and_then(|w| w.ended()).is_none();
        let ended = self.program_ended(live, ctx, program, end, Some((quieted, quiet, renewed)));
        if !gone {
            return ended;
        }
        match self.agent_in_turn(ctx.task_id, live) {
            Ok(agent) => {
                self.kept_gone(ctx, &ended.stderr);
                // The one that is gone may have asked to be kept after this turn: the new one has not answered yet.
                live.park.store(0, Ordering::SeqCst);
                self.run_turn(live, ctx, &agent)
            }
            Err(_) => ended,
        }
    }

    /// Say that the program kept ready had ended, and that another is started for the turn.
    fn kept_gone(&self, ctx: &TurnCtx, stderr: &str) {
        self.emit(
            ctx.task_id,
            ctx.sid,
            "note",
            json!({"text": "The agent that was kept ready had ended meanwhile, so it is started again. Nothing is lost."}),
        );
        self.note(
            ctx.task_id,
            "workroom",
            "agent.kept_gone",
            json!({"session": ctx.sid, "turn": ctx.turn_id, "stderr": clip(stderr, 600)}),
        );
    }

    /// Start the turn's program behind the session's fence.
    fn start_agent(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        argv: &[OsString],
    ) -> Result<Program, String> {
        // The sign-in is shown from here: an ACP agent's until its conversation is open, Claude Code's for the turn.
        if let Some(shown) = live.sign_in.as_ref() {
            if let Err(why) = shown.show() {
                self.emit(
                    ctx.task_id,
                    ctx.sid,
                    "note",
                    json!({"text": format!("{why}. The agent starts without it."), "error": true}),
                );
            }
        }
        let mut run = match lock(&live.fence).command(argv) {
            Ok(run) => run,
            Err(e) => {
                self.take_sign_in_out(live, ctx);
                return Err(format!("the sandbox refused to start the agent: {e}"));
            }
        };
        run.command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: the closure runs in the child between fork and exec and makes one system call (prctl), which is
        // async-signal-safe; it touches no memory of the parent's.
        #[allow(unsafe_code)]
        unsafe {
            run.command.pre_exec(|| {
                rustix::process::set_parent_process_death_signal(Some(
                    rustix::process::Signal::KILL,
                ))?;
                Ok(())
            });
        }
        // Its own process group, so that a stop ends whatever it started even while the sandbox is being set up.
        run.command.process_group(0);
        let mut program = warm::start(run).map_err(|e| {
            self.take_sign_in_out(live, ctx);
            format!("the sandbox program could not be started: {e}")
        })?;
        let (weak, child, unit) = (
            Arc::downgrade(live),
            program.child.clone(),
            program.unit.clone(),
        );
        // How it is ended when the disk is almost full: as a stop does, or as a program kept ready is.
        let end = move || {
            match weak.upgrade() {
                Some(live) if warm::end_if_kept(&live, &child) => return true,
                Some(live) => live.end_program(&child),
                None => end_program(&child),
            }
            if let Some(unit) = &unit {
                kill_unit(unit);
            }
            false
        };
        let agent = scratch::Agent {
            task_id: ctx.task_id,
            sid: ctx.sid,
            end: Box::new(end),
        };
        program.scratch = self.watch_scratch(&program.run, Some(agent));
        Ok(program)
    }

    /// Whether the turn's program is kept ready now that its answer asked for that: only after a turn that went as a
    /// finished one does (an answer that is no error, nothing stopped, refused or cut by a limit, no request waiting
    /// for the person, no person's message still to be answered in it).
    fn keeps_after(&self, live: &Live, end: &TurnEnd) -> bool {
        let answered = end
            .result
            .as_ref()
            .is_some_and(|r| !r["is_error"].as_bool().unwrap_or(false));
        let waits = lock(&live.turn)
            .as_ref()
            .is_some_and(|t| !t.pending.is_empty());
        answered
            && end.error.is_none()
            && end.limit.is_none()
            && !waits
            && lock(&live.steerable).is_none()
            && !live.stop_asked.load(Ordering::SeqCst)
            && !live.lingered.load(Ordering::SeqCst)
    }

    /// The turn's program has been told to end (or ended): wait for it, and say how the turn went from the program's
    /// side. `watched`: what the turn's watchers saw, when they ran.
    fn program_ended(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        program: Program,
        mut end: TurnEnd,
        watched: Option<(Arc<AtomicBool>, u64, Arc<AtomicUsize>)>,
    ) -> TurnEnd {
        // The rest of its output, which no turn reads any more.
        loop {
            match program.lines.recv_timeout(Duration::from_millis(100)) {
                Ok(warm::Out::End) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                // Something that was not found holds it open (as in the turn's loop).
                Err(_) if live.open.is_some() && has_ended(&program.child) => break,
                _ => {}
            }
        }
        let status = loop {
            match lock(&program.child).try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break None,
            }
        };
        if let (Some(unit), Some(_)) = (&program.unit, status.and_then(|s| s.signal())) {
            end_killed_unit(unit);
        }
        if live.open.is_some() {
            lock(&live.fence).end_left();
        }
        if let Some(errors) = program.errors {
            let since = Instant::now();
            while live.open.is_some() && !errors.is_finished() && since.elapsed() < LEFT_WAIT {
                std::thread::sleep(Duration::from_millis(20));
            }
            if live.open.is_none() || errors.is_finished() {
                let _ = errors.join();
            }
        }
        if let Some((quieted, quiet, renewed)) = watched {
            if quieted.load(Ordering::SeqCst) {
                let minutes = quiet / 60;
                let said = format!(
                    "the agent sent nothing for {} and waited for no answer of yours, so Workroom ended the turn \
                     (agent.quiet_minutes). {} Send a message to go on.",
                    if quiet.is_multiple_of(60) {
                        format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" })
                    } else {
                        format!("{quiet} seconds")
                    },
                    ctx.access.so_far()
                );
                end.error = Some(match end.error.take() {
                    Some(other) => format!("{said} ({other})"),
                    None => said,
                });
            }
            let times = renewed.load(Ordering::SeqCst);
            if times > 0 {
                self.emit(ctx.task_id, ctx.sid, "note", json!({"text": "Another Claude session renewed the sign-in during this turn. The agent was shown the new one."}));
                self.note(
                    ctx.task_id,
                    "workroom",
                    "agent.sign_in_renewed",
                    json!({"session": ctx.sid, "turn": ctx.turn_id, "times": times}),
                );
            }
        }
        self.take_sign_in_out(live, ctx);
        end.stderr = redact(&lock(&program.tail)).into_owned();
        if let Some(status) = status {
            end.outcome = Some(lock(&live.fence).outcome(&program.run, status));
        }
        if let Some(why) = lock(&live.ended_for).take() {
            end.error = Some(why);
        }
        if let Some(why) = program.scratch.as_ref().and_then(|w| w.ended()) {
            let said = format!(
                "Workroom stopped the agent: {why}. {} Free some space on the disk, then send a \
                 message to go on.",
                ctx.access.so_far()
            );
            end.error = Some(match end.error.take() {
                Some(other) => format!("{said} ({other})"),
                None => said,
            });
        }
        scratch::clear_later(program.run, program.scratch);
        end
    }
}

/// The instructions a project has for its agent in the worktree `wt`, or in its commit `base`: each of
/// [`PROJECT_NOTE_FILES`] that is there, with its name, together no longer than `left`, which is made smaller by them.
pub(super) fn notes_in(
    wt: &Path,
    base: Option<&str>,
    left: &mut usize,
) -> Vec<(&'static str, String)> {
    let mut found = Vec::new();
    for name in PROJECT_NOTE_FILES {
        if *left == 0 {
            break;
        }
        let text = match base {
            Some(base) => worktree::file_at(wt, base, name, *left),
            None => plain_file_text(&wt.join(name), *left),
        };
        if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
            *left = left.saturating_sub(text.len());
            found.push((name, text.trim().to_string()));
        }
    }
    found
}

/// The text of the plain file at `path`, at most `max` bytes of it. A link there is not followed, and anything else
/// than a plain file (a pipe the agent left, that would hold the read) is not read.
fn plain_file_text(path: &Path, max: usize) -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
        .ok()?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max as u64).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::plain_file_text;

    /// A project's instruction file is read as a plain file, up to the bytes left for it; a link or a pipe in its
    /// place is not read.
    #[test]
    fn an_instruction_file_is_read_plain_and_capped() {
        let dir = std::env::temp_dir().join(format!("wr-notes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("AGENTS.md"), "abcdef").unwrap();
        std::os::unix::fs::symlink(dir.join("AGENTS.md"), dir.join("CLAUDE.md")).unwrap();
        let fifo = dir.join("pipe.md");
        rustix::fs::mknodat(
            rustix::fs::CWD,
            &fifo,
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
            0,
        )
        .unwrap();
        assert_eq!(
            plain_file_text(&dir.join("AGENTS.md"), 100).as_deref(),
            Some("abcdef")
        );
        assert_eq!(
            plain_file_text(&dir.join("AGENTS.md"), 3).as_deref(),
            Some("abc")
        );
        assert_eq!(plain_file_text(&dir.join("CLAUDE.md"), 100), None);
        assert_eq!(plain_file_text(&fifo, 100), None);
        assert_eq!(plain_file_text(&dir.join("none.md"), 100), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
