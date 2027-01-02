//! A turn with an agent program that speaks the Agent Client Protocol, version 1 (`agent::kinds`).
//!
//! The program is started in its ACP mode behind the session's fence, as Claude Code is, and spoken to in JSON-RPC 2.0,
//! one message per line. Each turn is one run of the program: `initialize`, then `session/load` of the session's
//! conversation (or `session/new`), then one `session/prompt`; or, where programs are kept ready between turns
//! (`warm.rs`), the next `session/prompt` in the conversation the kept program holds open. What the agent sends back is turned into the same events
//! a Claude Code turn makes (`say`, `think`, `tool`, `tool_result`, `ask`, `result`), so the page and the record read
//! both alike.
//!
//! Workroom offers the agent neither its file system nor a terminal: the agent works with its own tools, inside the
//! sandbox, on the work copy. Each tool call it asks about comes to the same rules as Claude Code's, by the kind of
//! tool the agent names (`rules::acp_tool`). A call the agent makes without asking is not seen before it runs; it is
//! shown as it is reported.

use super::*;

/// The protocol version Workroom speaks.
pub(super) const PROTOCOL_VERSION: i64 = 1;
/// The ids of Workroom's own requests in a turn. Each is sent once.
pub(super) const INIT: i64 = 1;
const LOAD: i64 = 2;
const NEW: i64 = 3;
const PROMPT: i64 = 4;
/// The first id of the requests that set the task's model, thinking level and mode, one after another, before the prompt.
const CHOICE: i64 = 10;
/// How a turn's error begins when the agent refused to open a conversation, for another reason than its sign-in.
pub(super) const NOT_OPENED: &str = "the agent did not open a conversation";
/// A JSON-RPC error: the method is not offered.
pub(super) const NO_SUCH_METHOD: i64 = -32601;

/// Whether the agent takes pictures in a prompt, from its answer to `initialize`. Read here and at start
/// (`probe.rs`) alike.
pub(super) fn takes_images(init: &Value) -> bool {
    init["agentCapabilities"]["promptCapabilities"]["image"]
        .as_bool()
        .unwrap_or(false)
}

/// The commands an `available_commands_update` offers, as the reply box's menu takes them. Read here and at start
/// (`probe.rs`) alike.
pub(super) fn commands_offered(update: &Value) -> Value {
    offers::commands_of(&update["availableCommands"], |c| c["input"]["hint"].clone())
}

/// Told a Model only conversation that was told of files a person merges, once there are none.
const NONE_HELD: &str = "\n- No file of this project is kept for a person to merge now.";

/// Where an ACP turn stands, kept between the lines the agent sends.
#[derive(Default)]
pub(super) struct AcpTurn {
    /// The agent's id of the conversation, once it is known.
    session: String,
    /// The working folder as the agent sees it inside the fence.
    cwd: String,
    /// While an earlier conversation is loaded, the agent sends it again. That is not new, so it is neither shown nor
    /// stored.
    replaying: bool,
    /// Text of the agent's message and of its thinking, gathered from their parts until something else comes. The
    /// message's parts are kept as they came: see [`Engine::on_program_mark`].
    message: Vec<String>,
    /// When the current message began arriving (Unix seconds), for a relative reset time in a quota line.
    message_at: Option<i64>,
    thought: String,
    /// The agent's id of the message its last part belongs to, where it says one (`messageId`, optional).
    message_id: Option<String>,
    /// Whether the model is writing a message now, for an agent whose program marks where one begins and ends (Pi,
    /// with Workroom's extension); `None` until its first mark of the turn. Words that come outside a message are the
    /// program's own.
    writing: Option<bool>,
    /// The program itself said something in the turn that is not the model's words.
    program_said: bool,
    /// The tool calls already shown, so that an update is not shown as a second call.
    tools: HashSet<String>,
    /// The tool calls begun and not yet ended, in the order they began.
    open_calls: Vec<String>,
    /// Tool calls announced before the agent knew what they do: Pi's adapter, for one, names a call `bash` or
    /// `read` as the model starts writing it, and sends the command or the file in updates. Such a call is kept,
    /// with what its updates add, and shown once it runs (or a question about it comes, or the turn ends), so that
    /// the person sees the command and the file rather than the tool's bare name.
    unshown: HashMap<String, Value>,
    /// The agent said how full its conversation is during this turn.
    usage_seen: bool,
    /// The turn's prompt has gone to the agent: what it says it cost from here on is this turn's too.
    prompted: bool,
    /// What each command has printed so far, from the terminal output an agent sends in a call's updates (the
    /// `terminal_output` of `_meta`, as Zed's terminals take it): the call's answer when its last update has no text.
    printed: HashMap<String, String>,
    /// A Pi extension's question waiting for the person (its request's id), with the tool call it holds: when that
    /// call ends, the extension stopped waiting for the answer (it gives up after a while and goes on as if refused).
    held: Vec<(Value, String)>,
    /// Workroom's note and the project's instructions, sent ahead of the first prompt of a new conversation.
    preamble: String,
    /// The project's note on how its work gets done around the agent's turns (`setup.rs`), as it is for this turn;
    /// and, once it is in the text sent, its digest, kept for the conversation when the prompt has gone
    /// (`sessions.told_work`).
    work_note: Option<String>,
    told: Option<String>,
    /// The agent is told the project's note on its work: for Model only, which has only its own file and command tools
    /// and is told where they work by itself, no more of it than which files a person merges.
    tells_work: bool,
    /// The agent takes images in a prompt.
    images: bool,
    /// Requests that set the task's choices, still to be sent before the prompt, and how many were sent.
    choices: Vec<(String, Value)>,
    sent_choices: i64,
    /// The task's tools as `mcpServers` of `session/new` and `session/load`: those the agent said it takes.
    mcp: Vec<Value>,
    /// The agent is given Workroom's own tools (its server).
    workroom_tools: bool,
    /// The agent's mode when the turn's choices were made, before any was sent. With the modes Workroom itself
    /// chooses (plan and `default`), the modes the agent may be in during the turn.
    mode_start: Option<String>,
}

/// Where an ACP agent's conversation stands after a turn whose program is kept ready (`warm.rs`): what the next turn
/// in it goes on from, in place of `initialize` and `session/load`.
pub(super) struct AcpKept {
    tells_work: bool,
    session: String,
    cwd: String,
    images: bool,
    mcp: Vec<Value>,
    workroom_tools: bool,
    mode_start: Option<String>,
    model: String,
    /// Where the program's own count of tokens stands, for one that counts from its start.
    pub(super) stands: Option<crate::budgets::Tokens>,
}

impl AcpTurn {
    /// The agent's id of the conversation; empty until it is known.
    pub(super) fn conversation(&self) -> &str {
        &self.session
    }

    /// The turn's prompt has gone to the agent.
    pub(super) fn has_prompted(&self) -> bool {
        self.prompted
    }

    /// No conversation was opened or loaded in the turn.
    pub(super) fn never_opened(&self) -> bool {
        self.session.is_empty()
    }

    /// The agent used a tool in the turn.
    pub(super) fn ran_a_tool(&self) -> bool {
        !self.tools.is_empty()
    }

    /// What a kept program's next turn goes on from.
    pub(super) fn kept(&self, model: &str, stands: Option<crate::budgets::Tokens>) -> AcpKept {
        AcpKept {
            tells_work: self.tells_work,
            session: self.session.clone(),
            cwd: self.cwd.clone(),
            images: self.images,
            mcp: self.mcp.clone(),
            workroom_tools: self.workroom_tools,
            mode_start: self.mode_start.clone(),
            model: model.to_string(),
            stands,
        }
    }
}

/// May the agent be in `mode` during a turn? Plan and `default`, the modes Workroom chooses, and the mode it was in
/// when the turn began (an agent whose usual mode has another name, which Workroom could not change).
fn mode_is_chosen(mode: &str, at_start: Option<&str>) -> bool {
    mode == "plan" || mode == "default" || at_start == Some(mode)
}

/// The answer to an ACP permission request: the option of the agent's that allows (or refuses) once, else the one that
/// allows (or refuses) always. When the agent offered no fitting option the request is cancelled, which allows nothing.
pub(super) fn answer(id: &Value, options: &[Value], allow: bool) -> Value {
    let kinds: [&str; 2] = if allow {
        ["allow_once", "allow_always"]
    } else {
        ["reject_once", "reject_always"]
    };
    let chosen = kinds
        .iter()
        .find_map(|k| options.iter().find(|o| o["kind"] == *k))
        .and_then(|o| o["optionId"].as_str());
    let outcome = match chosen {
        Some(option) => json!({"outcome": "selected", "optionId": option}),
        None => json!({"outcome": "cancelled"}),
    };
    json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": outcome}})
}

/// What an ACP agent that stopped on a rule's refusal is told, in a turn Workroom starts for it: what was refused
/// and why, which ACP's answer to a request has no place for. Antigravity CLI ends its turn without a word on any
/// refusal, cancelling the calls it had lined up with the refused one, as it does after a person's no.
pub(super) fn refusal_follow_up(refused: &[(String, String)]) -> String {
    let lines: Vec<String> = refused
        .iter()
        .map(|(what, why)| {
            format!(
                "- {}: {why}",
                if what.trim().is_empty() {
                    "a tool call"
                } else {
                    what.trim()
                }
            )
        })
        .collect();
    let (them, these) = if refused.len() == 1 {
        ("it", "this request")
    } else {
        ("them", "these requests")
    };
    format!(
        "Workroom refused {these} of yours by the task's rules, and the tool calls you had sent with {them} were \
         cancelled:\n{}\nNothing else was done for {them}. Go on with the task: redo the cancelled calls you still \
         need, and do not ask for a refused one again in the same form. If you cannot go on without it, say why and \
         stop.",
        lines.join("\n")
    )
}

impl Engine {
    /// The ACP agent ended its turn without a word after a rule refused one of its requests. The first time in a
    /// row, the turn is not a failure: Workroom tells the agent why in a turn it starts at once
    /// ([`refusal_follow_up`]), and the conversation says so. When the agent stops on a refusal again, or a
    /// person's message waits to go to it, the conversation says plainly what was refused and why.
    fn after_refusal(
        &self,
        ctx: &TurnCtx,
        end: &mut TurnEnd,
        name: &str,
        refused: &[(String, String)],
    ) -> Value {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let (what, why) = &refused[0];
        let first = format!("{}: {why}", clip(what.trim(), 200));
        let more = match refused.len() {
            1 => String::new(),
            n => format!(" (and {} more)", n - 1),
        };
        let waits = self.queued(task_id).map(|q| !q.is_empty()).unwrap_or(false);
        let tell = !waits && lock(&self.refusal_told).insert(sid);
        self.note(
            task_id,
            "workroom",
            "agent.no_reply",
            json!({"session": sid, "tools": end.acp.tools.len(), "after_refusal": true, "told": tell}),
        );
        if tell {
            self.emit(task_id, sid, "note", json!({"text": format!(
                "{name} stopped without a reply after Workroom refused a request by rule ({first}){more}. Workroom tells it why and lets it go on."
            ), "after_refusal": true}));
            end.follow_up = Some(refusal_follow_up(refused));
            return json!({"subtype": "end_turn", "is_error": false, "result": ""});
        }
        if waits {
            self.emit(task_id, sid, "note", json!({"text": format!(
                "{name} stopped without a reply after Workroom refused a request by rule ({first}){more}. Your message goes to it now."
            ), "after_refusal": true}));
            return json!({"subtype": "end_turn", "is_error": false, "result": ""});
        }
        end.answered = true;
        end.error = Some(format!(
            "{name} stopped without a reply after Workroom refused a request by rule ({first}){more}, again after it \
             was told why. Change the rule if the request should be allowed, or send a follow-up to say what to do instead"
        ));
        json!({"subtype": "error", "is_error": true, "result": "stopped after a refusal"})
    }

    /// The agent's reply reached its model's length limit (`stopReason` `max_tokens`): what it wrote stops mid-way,
    /// or, when its thinking used the room up, there is no reply at all. That is never the answer the person asked
    /// for, so it is not shown as finished. As Claude Code does on its own output limit, the agent is asked to go on
    /// from where it stopped, in a turn Workroom starts at once, up to [`CUT_OFF_GOES_ON`] times in a row; then, or
    /// when a person's message waits to go to it, the conversation says so plainly and the person decides.
    fn after_cut_off(&self, ctx: &TurnCtx, end: &mut TurnEnd, name: &str) -> Value {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        end.cut_off = true;
        let waits = self.queued(task_id).map(|q| !q.is_empty()).unwrap_or(false);
        let (goes_on, times) = {
            let mut told = lock(&self.cut_off_told);
            let n = told.entry(sid).or_insert(0);
            let goes_on = !waits && *n < CUT_OFF_GOES_ON;
            if goes_on {
                *n += 1;
            }
            (goes_on, *n)
        };
        self.note(
            task_id,
            "workroom",
            "agent.cut_off",
            json!({"session": sid, "said": end.said.trim().len(), "goes_on": goes_on, "times": times}),
        );
        let what = if end.said.trim().is_empty() {
            format!("{name} used up its model's room for one reply before it wrote anything")
        } else {
            format!("{name}'s reply reached its model's length limit and was cut off")
        };
        if goes_on {
            self.emit(task_id, sid, "note", json!({"text": format!("{what}. Workroom asks it to go on from where it stopped."), "cut_off": true}));
            end.follow_up = Some(CUT_OFF_FOLLOW_UP.to_string());
            return json!({"subtype": "end_turn", "is_error": false, "result": end.said});
        }
        if waits {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("{what}. Your message goes to it now."), "cut_off": true}),
            );
            return json!({"subtype": "end_turn", "is_error": false, "result": end.said});
        }
        lock(&self.cut_off_told).remove(&sid);
        end.error = Some(format!(
            "{what}, again after it was asked to go on. Send a follow-up to ask for a smaller part of the work, or give \
             its model more room for a reply in the model's settings"
        ));
        json!({"subtype": "error", "is_error": true, "result": "cut off at the length limit"})
    }

    /// Did the person say no to a request of the agent's in this turn?
    fn person_said_no_in(&self, turn_id: i64) -> bool {
        self.db(|c| {
            db::one(
                c,
                "SELECT id FROM permissions WHERE turn_id = ?1 AND state = 'denied' LIMIT 1",
                params![turn_id],
            )
        })
        .ok()
        .flatten()
        .is_some()
    }
}

/// How many times in a row Workroom asks an agent whose reply was cut off at its model's length limit to go on.
const CUT_OFF_GOES_ON: u32 = 2;

/// What an agent whose reply was cut off at its model's length limit is told, in a turn Workroom starts for it.
const CUT_OFF_FOLLOW_UP: &str =
    "Your last reply reached your model's length limit and was cut off. Go on from \
    where you stopped, without repeating what you already wrote, and do the rest in smaller steps.";

/// The most of a command's printed output kept while it runs; the start and the end of it are kept past that.
const PRINTED_KEPT: usize = 16_000;

/// A tool call's update laid over what was known of the call: the fields it sends replace those it was sent with.
pub(super) fn merge_call(call: &mut Value, update: &Value) {
    for key in ["title", "kind", "rawInput", "locations", "status"] {
        if !update[key].is_null() {
            call[key] = update[key].clone();
        }
    }
}

/// The call does not yet say what it does: it has no input, or only the part the model has written so far (Pi's
/// adapter sends that as `partialArgs`), and it has not started.
fn input_unknown(call: &Value) -> bool {
    let started = matches!(
        call["status"].as_str(),
        Some("in_progress" | "completed" | "failed")
    );
    let partial = call["rawInput"].is_null() || !call["rawInput"]["partialArgs"].is_null();
    partial && !started
}

fn request(id: i64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// The agent as "Agent started" names it to the person: with its version where it is a program of its own that says
/// one. The protocol it speaks is Workroom's business, not the person's.
fn started_as(kind: AgentKind, name: &str, version: &str) -> String {
    if kind.part_of_workroom() || matches!(version, "" | "0.0.0") {
        return name.to_string();
    }
    format!("{name} {version}")
}

/// Who wrote a part of an answer, as the program's own marks say it. Never read from the words.
#[derive(Debug, PartialEq)]
enum Wrote {
    /// The program, about itself.
    Program,
    /// Nobody: Workroom's extension in Pi says that a message of the model's begins or ends here.
    Mark { begins: bool },
    /// Nobody: Workroom's extension in Pi says what one request to the model used.
    Used(Value),
    /// The program said nothing about it.
    Unmarked,
}

/// Pi's adapter marks what an extension tells the person (`_meta.piAcp.notify`, from pi-acp 0.0.32), and Workroom's own
/// agent for a model alone marks what it adds itself (`_meta.workroom.program`). The model writes only the text of a
/// part, so it cannot set either.
fn who_wrote(u: &Value, text: &str) -> Wrote {
    let meta = &u["_meta"];
    if meta["piAcp"]["notify"].is_object() {
        return match text {
            agent::pi::MESSAGE_BEGINS => Wrote::Mark { begins: true },
            agent::pi::MESSAGE_ENDS => Wrote::Mark { begins: false },
            _ => match text.strip_prefix(agent::pi::MODEL_USED) {
                Some(used) => Wrote::Used(serde_json::from_str(used).unwrap_or(Value::Null)),
                None => Wrote::Program,
            },
        };
    }
    if meta["workroom"]["program"] == true {
        return Wrote::Program;
    }
    Wrote::Unmarked
}

/// The text of an ACP content block, or of a tool call's content list: text parts as they are, a diff as its path.
fn text_of(content: &Value) -> String {
    match content {
        Value::Array(parts) => parts
            .iter()
            .map(text_of)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(o) => match o.get("type").and_then(Value::as_str) {
            Some("text") => o.get("text").and_then(Value::as_str).unwrap_or("").into(),
            Some("content") => o.get("content").map(text_of).unwrap_or_default(),
            Some("diff") => format!(
                "changed {}",
                o.get("path").and_then(Value::as_str).unwrap_or("a file")
            ),
            Some("terminal") => "a command's output".into(),
            Some("resource_link") => o
                .get("uri")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        },
        Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

impl Engine {
    /// The program, then the words that start its ACP mode.
    pub(super) fn acp_argv(
        &self,
        live: &Live,
        agent: &AgentEntry,
        ctx: &TurnCtx,
        end: &mut TurnEnd,
    ) -> Vec<OsString> {
        let mut argv: Vec<OsString> = vec![agent.fenced_program().into()];
        argv.extend(agent.args.iter().map(OsString::from));
        end.acp.cwd = lock(&live.fence).work_copy().to_string_lossy().into_owned();
        if agent.kind == AgentKind::Model {
            // Model only tells its model itself where its tools work (`chat-agent/src/tools.rs`), and what the task's
            // tool servers say of theirs, Workroom's own among them: here it is told only who it is, what the
            // project asks, and which files a person merges, when anyone said.
            let mut preamble = String::new();
            let work = self.work_note_for(ctx, false);
            end.acp.told = work.as_ref().map(|t| ledger::hex::sha256_hex(t.as_bytes()));
            (end.acp.tells_work, end.acp.work_note) = (true, work.clone());
            for text in [
                self.named_agent_note(ctx),
                self.instructions_note(ctx),
                work,
            ]
            .into_iter()
            .flatten()
            {
                preamble.push_str(&text);
            }
            let preamble = preamble.trim();
            end.acp.preamble = if preamble.is_empty() {
                String::new()
            } else {
                format!("[Workroom] {preamble}")
            };
            return argv;
        }
        // Every agent is given Workroom's own tools: over HTTP, or as a program where it takes no remote tools
        // (`agent::mcp::acp_servers`).
        end.acp.workroom_tools = self.workroom_server_for(ctx.task_id);
        self.acp_preamble(ctx, &agent.told_network(), end);
        argv
    }

    /// The note and project instructions Claude Code is given as its system prompt; ACP has no such place, so they go
    /// ahead of the first prompt of a conversation. What it is told of Workroom's own tools (memory, project files,
    /// `run_check`) is said only when it has them (`end.acp.workroom_tools`): an agent promised a tool it lacks plans around it.
    fn acp_preamble(&self, ctx: &TurnCtx, network: &ToldNetwork, end: &mut TurnEnd) {
        let tools = end.acp.workroom_tools;
        let note = format!(
            "{}{}{}{}",
            where_it_runs(
                &with_decide(
                    &for_folder(AUTHOR_NOTE_ACP, self.task_is_kept(ctx.task_id)),
                    tools && self.asks_here(ctx.task_id),
                ),
                ctx.open.is_some(),
                network,
                self.web_for(ctx.task_id).filter(|_| tools).as_ref(),
            ),
            // That a turn tries things is said with each turn's message (`tell_first`).
            if ctx.access.read_only() {
                reads_only(ctx.open.is_some())
            } else {
                ""
            },
            self.chat_note(ctx.task_id),
            self.guidance_note(ctx)
        );
        let mut preamble = format!("[Workroom] {note}");
        if let Some(text) = self.org_note(ctx) {
            preamble.push_str(&text);
        }
        if let Some(text) = self.workspace_note(ctx) {
            preamble.push_str(&text);
        }
        if let Some(text) = self.goal_note(ctx) {
            preamble.push_str(&text);
        }
        if let Some(text) = self.instructions_note(ctx) {
            preamble.push_str(&text);
        }
        if let Some(text) = self.memory_note_with(ctx, tools && self.memory_for(ctx.task_id)) {
            preamble.push_str(&text);
        }
        if tools {
            if let Some(text) = self.files_note(ctx) {
                preamble.push_str(&text);
            }
        }
        if let Some(text) = self.named_agent_note(ctx) {
            preamble.push_str(&text);
        }
        if let Some(text) = self.shares_note(ctx) {
            preamble.push_str(&text);
        }
        end.acp.tells_work = true;
        end.acp.work_note = self.work_note_for(ctx, tools);
        if let Some(text) = &end.acp.work_note {
            preamble.push_str(text);
            end.acp.told = Some(ledger::hex::sha256_hex(text.as_bytes()));
        }
        preamble.push_str(&self.project_notes(ctx));
        preamble.push_str(&self.parts_note(ctx));
        end.acp.preamble = preamble;
    }

    /// The first message: `initialize`, with no file system and no terminal offered.
    pub(super) fn acp_first(&self) -> Value {
        let mut caps =
            json!({"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false});
        // GitHub's Copilot treats a client as automation unless it says that a person is there. One is: every turn
        // is started by a person, who answers what the rules leave to them.
        caps["_meta"] = json!({"github.com/copilot": {"interactive": true}});
        request(
            INIT,
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "clientCapabilities": caps,
                "clientInfo": {"name": "workroom", "title": "Agent Workroom", "version": env!("CARGO_PKG_VERSION")},
            }),
        )
    }

    pub(super) fn on_acp_line(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        line: &str,
        end: &mut TurnEnd,
    ) {
        if line.trim().is_empty() {
            return;
        }
        end.heard = true;
        // Before anything is stored or shown: a sign-in token an agent printed goes no further than this line.
        let line = &*redact(line);
        let read = serde_json::from_str::<Value>(line);
        // The earlier conversation, sent again while it is loaded, is stored from when it was said (`repeats.rs`).
        if end.acp.replaying && read.as_ref().is_ok_and(repeats::sent_again) {
            return;
        }
        self.frame(ctx, "in", line);
        let Ok(v) = read else {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "raw",
                json!({"text": clip(line, 2000)}),
            );
            return;
        };
        let method = v["method"].as_str();
        let has_id = v.get("id").is_some_and(|id| !id.is_null());
        match (method, has_id) {
            (Some("session/request_permission"), true) => {
                self.on_acp_permission(live, ctx, &v, end)
            }
            (Some(_), true) => {
                // Workroom offered no file system and no terminal, and has nothing else to give.
                let refuse = json!({"jsonrpc": "2.0", "id": v["id"], "error": {"code": NO_SUCH_METHOD,
                    "message": "Workroom does not offer this"}});
                let _ = self.send(live, ctx, &refuse);
            }
            (Some("session/update"), false) => {
                if !end.acp.replaying {
                    let update = &v["params"]["update"];
                    let is_call = matches!(
                        update["sessionUpdate"].as_str(),
                        Some("tool_call" | "tool_call_update")
                    );
                    // What a program kept ready says before the prompt is none of this turn's.
                    let step = (is_call && end.acp.prompted).then(|| {
                        let went_in = live.messages_in.load(Ordering::SeqCst);
                        end.rounds.acp(update, went_in, std::time::Instant::now())
                    });
                    self.on_acp_update(live, ctx, update, end);
                    if let Some(step) = step {
                        self.after_round(live, ctx, step, end);
                    }
                }
            }
            (Some(_), false) => {}
            (None, _) if self.steer_answered(live, ctx, &v) => {}
            (None, _) => self.on_acp_response(live, ctx, &v, end),
        }
    }

    /// An answer to one of Workroom's requests moves the turn on.
    fn on_acp_response(&self, live: &Arc<Live>, ctx: &TurnCtx, v: &Value, end: &mut TurnEnd) {
        let error = v.get("error").filter(|e| !e.is_null());
        let said = |e: &Value| {
            let text = e["message"].as_str().unwrap_or("an error").to_string();
            match e["data"].as_str() {
                Some(more) if !more.is_empty() => format!("{text} ({})", clip(more, 600)),
                _ => text,
            }
        };
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let fail = |end: &mut TurnEnd, why: String| {
            end.error = Some(why);
            self.close_after_result(live, ctx);
        };
        // Before the prompt, at each answer that comes ahead of it, a refusal too: a program that cannot connect says
        // that it is not signed in, and the reason is that Workroom started only its launcher (`launchers.rs`).
        if !end.acp.prompted {
            if let Some(why) = launchers::before_the_prompt(live) {
                return fail(end, why);
            }
        }
        match v["id"].as_i64() {
            Some(INIT) => {
                if let Some(e) = error {
                    return fail(end, format!("the agent refused to start: {}", said(e)));
                }
                let r = &v["result"];
                let version = r["protocolVersion"].as_i64().unwrap_or(0);
                if version != PROTOCOL_VERSION {
                    return fail(end, format!("the agent speaks version {version} of the Agent Client Protocol, and Workroom speaks version {PROTOCOL_VERSION}"));
                }
                end.init_seen = true;
                let info = &r["agentInfo"];
                end.acp.tools.clear();
                let name = info["title"]
                    .as_str()
                    .or(info["name"].as_str())
                    .unwrap_or("the agent");
                let version = info["version"].as_str().unwrap_or("");
                self.note(task_id, "workroom", "agent.acp", json!({"session": sid, "agent": clip(name, 200), "version": clip(version, 100), "protocol": PROTOCOL_VERSION}));
                end.acp.images = takes_images(r);
                // What the agent offers is kept with the task, and for the tasks of the same agent that have not run
                // (their menus, and the New task form): its answer here and those below, each a part of it.
                let said = json!({"protocol": "acp", "images": end.acp.images});
                self.refresh_offer(task_id, &said);
                self.report(task_id, said);
                let can_load = r["agentCapabilities"]["loadSession"]
                    .as_bool()
                    .unwrap_or(false);
                // The task's tools (MCP servers). Every ACP agent takes a program; one that says it takes servers over
                // HTTP is given Workroom's own address for those Workroom answers itself.
                let takes_http = r["agentCapabilities"]["mcpCapabilities"]["http"]
                    .as_bool()
                    .unwrap_or(false);
                // Workroom's own server (its message tools, `ask_user`): every agent is given it.
                let messages = self.workroom_server_for(task_id);
                // As the turn's start resolved them. When that cannot be done again now (a tool taken out of the
                // settings since), the turn ends here: a conversation is not opened with fewer tools, or none.
                let entry = match self.agent_in_turn(task_id, live) {
                    Ok(entry) => entry,
                    Err(e) => {
                        return fail(
                            end,
                            format!(
                                "the task's tools could not be given to the agent: {}",
                                e.text
                            ),
                        )
                    }
                };
                let servers = match live.open {
                    None => agent::mcp::acp_servers(&entry.mcp, takes_http, messages),
                    // With no sandbox there is no address of Workroom's to call: the same tools as programs.
                    Some(_) => {
                        let fence = lock(&live.fence);
                        agent::mcp::placed(
                            agent::mcp::acp_servers(&entry.mcp, false, messages),
                            |word| fence.here(word),
                        )
                    }
                };
                // Pi's adapter takes the list and passes nothing on: Pi was started with the tools instead
                // (`agent::pi`, `Install::tools_files`).
                let servers = if ctx.kind == AgentKind::Pi {
                    Vec::new()
                } else {
                    servers
                };
                end.acp.mcp = servers;
                if let Some(why) = Self::own_list_refuses(live, ctx) {
                    return fail(end, why);
                }
                let next = if !ctx.resume.is_empty() && can_load {
                    end.acp.replaying = true;
                    request(
                        LOAD,
                        "session/load",
                        json!({"sessionId": ctx.resume, "cwd": end.acp.cwd, "mcpServers": end.acp.mcp}),
                    )
                } else {
                    if !ctx.resume.is_empty() {
                        self.emit(task_id, sid, "note", json!({"text": "This agent cannot resume an earlier conversation, so this prompt starts a new one in the same worktree."}));
                    }
                    request(
                        NEW,
                        "session/new",
                        json!({"cwd": end.acp.cwd, "mcpServers": end.acp.mcp}),
                    )
                };
                let said = started_as(ctx.kind, name, version);
                self.emit(
                    task_id,
                    sid,
                    "note",
                    // Its conversation opens next, which costs no call to the model; then the turn waits for the model.
                    json!({"text": format!("Agent started: {said}."), "waiting": self.waiting_on(task_id, &ctx.prompt)}),
                );
                if let Err(e) = self.send(live, ctx, &next) {
                    fail(end, e);
                }
            }
            Some(LOAD) => {
                end.acp.replaying = false;
                if let Some(e) = error {
                    self.emit(task_id, sid, "note", json!({"text": format!("The agent could not find its earlier conversation ({}). This prompt starts a new one in the same worktree.", clip(&said(e), 300))}));
                    let next = request(
                        NEW,
                        "session/new",
                        json!({"cwd": end.acp.cwd, "mcpServers": end.acp.mcp}),
                    );
                    if let Err(e) = self.send(live, ctx, &next) {
                        fail(end, e);
                    }
                    return;
                }
                end.acp.session = ctx.resume.clone();
                end.acp.preamble.clear();
                self.work_note_again(ctx, end);
                self.acp_offered(live, ctx, &v["result"], end);
                self.acp_open(live, ctx, end);
            }
            Some(NEW) => {
                if let Some(e) = error {
                    let why = said(e);
                    let sign_in = e["code"].as_i64() == Some(-32000) || why.contains("uthentic");
                    return fail(
                        end,
                        if sign_in {
                            format!("the agent is not signed in: {why}. If you have not signed in, do it once with the program itself in a terminal; if you have, the program could not renew its sign-in from the sandbox, and its own log says why. Then send a follow-up")
                        } else {
                            format!("{NOT_OPENED}: {why}")
                        },
                    );
                }
                let id = v["result"]["sessionId"].as_str().unwrap_or("").to_string();
                self.save(&format!("the conversation of task {task_id}"), |c| {
                    db::exec(
                        c,
                        "UPDATE sessions SET agent_session = ?1 WHERE id = ?2",
                        params![id, sid],
                    )?;
                    if id.is_empty() {
                        return Ok(());
                    }
                    cut_before::named_in(c, ctx.task_id)
                });
                end.acp.session = id;
                self.acp_offered(live, ctx, &v["result"], end);
                self.acp_open(live, ctx, end);
            }
            Some(PROMPT) => {
                let kind = self.agent_of_task(task_id).map(|a| a.kind).ok();
                let stop = v["result"]["stopReason"].as_str().unwrap_or("end_turn");
                let limit =
                    self.flush_acp_prompt(live, ctx, kind, error.is_none().then_some(stop), end);
                let result = match (error, limit) {
                    (Some(e), _) => {
                        json!({"subtype": "error", "is_error": true, "result": said(e)})
                    }
                    (None, Some(r)) => r,
                    (None, None) => {
                        if stop != "max_tokens" {
                            lock(&self.cut_off_told).remove(&ctx.sid);
                        }
                        if kind
                            .is_some_and(|k| k.reply_is_error(&end.said, !end.acp.tools.is_empty()))
                        {
                            // The program's request to its model service failed, and it sent the error as its reply.
                            let name = kind.map_or("The agent", |k| k.name());
                            end.error = Some(format!(
                                "{name} sent an error as its reply; nothing was done"
                            ));
                            self.note(
                                task_id,
                                "workroom",
                                "agent.reply_error",
                                json!({"session": sid, "text": clip_clean(end.said.trim(), 600)}),
                            );
                            json!({"subtype": "error", "is_error": true, "result": end.said.trim()})
                        } else if stop == "end_turn"
                            && end.said.trim().is_empty()
                            && self.person_said_no_in(ctx.turn_id)
                        {
                            // The person said no, and the agent stopped there without a word, as Antigravity CLI
                            // does (it cancels the calls it had lined up, which come back as failed with nothing in
                            // them). That is the turn ending on the person's answer, not a failure: any words they
                            // gave with the no that did not go into the turn wait as their next message
                            // (`session::refusal_note_next`).
                            let name = kind.map_or("The agent", |k| k.name());
                            let waits =
                                self.queued(task_id).map(|q| !q.is_empty()).unwrap_or(false);
                            self.emit(task_id, sid, "note", json!({"text": format!(
                                "{name} stopped after you said no, without a reply.{}",
                                if waits { " Your message goes to it now." } else { " Send a follow-up to say what to do instead." }
                            ), "after_no": true}));
                            self.note(
                                task_id,
                                "workroom",
                                "agent.no_reply",
                                json!({"session": sid, "tools": end.acp.tools.len(), "after_no": true}),
                            );
                            json!({"subtype": "end_turn", "is_error": false, "result": ""})
                        } else if stop == "end_turn"
                            && end.said.trim().is_empty()
                            && !lock(&live.refused).is_empty()
                        {
                            let refused = lock(&live.refused).clone();
                            let name = kind.map_or("The agent", |k| k.name());
                            self.after_refusal(ctx, end, name, &refused)
                        } else if stop == "end_turn"
                            && end.said.trim().is_empty()
                            && end.acp.program_said
                            && end.acp.writing.is_none()
                            && end.acp.tools.is_empty()
                            && super::rest::is_agent_command(&ctx.prompt)
                        {
                            // A command of the program's own, which it answered itself: the model wrote no message and
                            // called no tool. A command that does ask the model (`/skill:name`) owes a reply.
                            json!({"subtype": "end_turn", "is_error": false, "result": ""})
                        } else if stop == "end_turn" && end.said.trim().is_empty() {
                            // An agent that ends its turn without a word (Antigravity CLI 1.5.30 did, after a refused
                            // command) leaves the person nothing to go on: the turn is not shown as finished.
                            let name = kind.map_or("The agent", |k| k.name());
                            let tools = end.acp.tools.len();
                            end.error = Some(format!(
                                "{name} ended its turn without a reply{}; look at its tool calls above, or send a follow-up",
                                if tools == 0 { String::new() } else { format!(" after {tools} tool call{}", if tools == 1 { "" } else { "s" }) }
                            ));
                            self.note(
                                task_id,
                                "workroom",
                                "agent.no_reply",
                                json!({"session": sid, "tools": tools}),
                            );
                            json!({"subtype": "error", "is_error": true, "result": "no reply"})
                        } else if stop == "max_tokens" {
                            let name = kind.map_or("The agent", |k| k.name());
                            self.after_cut_off(ctx, end, name)
                        } else if stop == "max_turn_requests" {
                            // The agent reached the most steps it takes in one turn: its work may be half done, so
                            // the turn is not shown as finished, and no next step starts from it.
                            let name = kind.map_or("The agent", |k| k.name());
                            end.answered = true;
                            end.error = Some(format!(
                                "{name} stopped at the most steps it takes in one turn, so its work may not be \
                                 finished. Send a follow-up to let it go on"
                            ));
                            self.note(
                                task_id,
                                "workroom",
                                "agent.step_limit",
                                json!({"session": sid, "tools": end.acp.tools.len()}),
                            );
                            json!({"subtype": "error", "is_error": true, "result": "stopped at its step limit"})
                        } else {
                            if stop == "end_turn"
                                && !end.acp.usage_seen
                                && super::turn::is_compact(&ctx.prompt)
                            {
                                self.summarised(task_id);
                            }
                            json!({"subtype": stop, "is_error": stop == "refusal", "result": end.said})
                        }
                    }
                };
                // The conversation's cost so far in US dollars, where the agent said one, is kept as Claude
                // Code's total is: the turn's own share is what was added since the turn before.
                let mut result = result;
                let total = end
                    .acp_cost
                    .as_ref()
                    .filter(|(_, unit)| unit.eq_ignore_ascii_case("USD"))
                    .map(|(amount, _)| *amount);
                if let Some(total) = total {
                    result["total_cost_usd"] = json!(total);
                }
                self.acp_answer_used(ctx, &v["result"], end);
                end.count.answered(&result);
                self.emit(
                    task_id,
                    sid,
                    "result",
                    json!({"subtype": result["subtype"], "is_error": result["is_error"],
                        "text": clip(result["result"].as_str().unwrap_or(""), MAX_SAY_BYTES),
                        "cost_usd": end.count.used().0,
                        "num_turns": null, "duration_ms": null}),
                );
                end.result = Some(result);
                self.close_after_result(live, ctx);
            }
            Some(n) if n >= CHOICE => {
                if let Some(e) = error {
                    let (method, params) = end
                        .acp
                        .choices
                        .get((n - CHOICE) as usize)
                        .cloned()
                        .unwrap_or_default();
                    self.emit(task_id, sid, "note", json!({"text": format!(
                        "The agent did not take the task's choice ({method} {params}): {}. It goes on with its own.",
                        clip(&said(e), 300))}));
                } else if v["result"]["configOptions"].is_array() {
                    let offer = Self::acp_offer_of(live, &v["result"]);
                    Self::acp_model(end, &offer["model_now"]);
                    self.refresh_offer(task_id, &offer);
                    self.report(task_id, offer);
                } else if let Some((_, params)) = end.acp.choices.get((n - CHOICE) as usize) {
                    // `session/set_model` is answered with nothing: the model asked for is the one now.
                    let model = params["modelId"].clone();
                    Self::acp_model(end, &model);
                }
                self.acp_next(live, ctx, end);
            }
            _ => {}
        }
    }

    /// What the agent's program says it offers, with Pi's thinking levels as its model server takes them
    /// (`pi_thinking.rs`).
    fn acp_offer_of(live: &Live, said: &Value) -> Value {
        let mut offer = offers::acp_offer(said);
        if let Some(thinks) = lock(&live.pi_thinks).as_ref() {
            thinks.pin(&mut offer);
        }
        offer
    }

    /// What the agent offers, as its conversation opened: kept for the menus, and compared with the task's choices.
    fn acp_offered(&self, live: &Live, ctx: &TurnCtx, result: &Value, end: &mut TurnEnd) {
        let offer = offers::acp_offer(result);
        // The level is looked for in what the program itself says: one that does nothing is not offered to the person,
        // but may be what the turn needs.
        let (effort, left_out) = match lock(&live.pi_thinks).as_ref() {
            Some(thinks) => (thinks.level(&offer).to_string(), thinks.left_out(&offer)),
            None => (ctx.effort.clone(), None),
        };
        if let Some(text) = left_out {
            self.emit(ctx.task_id, ctx.sid, "note", json!({"text": text}));
        }
        let model = if offer["models"].is_array() {
            ctx.model.as_str()
        } else {
            ""
        };
        if !ctx.model.is_empty() && model.is_empty() {
            self.emit(ctx.task_id, ctx.sid, "note", json!({"text": format!(
                "The task names the model {}, but this agent offers no choice of model: it uses the one in its own settings.",
                ctx.model)}));
        } else if !model.is_empty()
            && !offer["models"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|m| m["value"] == model)
        {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "note",
                json!({"text": format!(
                "The task names the model {model}, which this agent does not offer; it uses {}.",
                offer["model_now"].as_str().unwrap_or("its own"))}),
            );
        }
        Self::acp_model(end, &offer["model_now"]);
        end.acp.mode_start = offer["mode_now"].as_str().map(str::to_string);
        end.acp.choices = offers::acp_choices(&offer, &ctx.model, &effort, &ctx.mode);
        end.acp.sent_choices = 0;
        let offer = Self::acp_offer_of(live, result);
        self.refresh_offer(ctx.task_id, &offer);
        self.report(ctx.task_id, offer);
    }

    /// The next of the task's choices, or the prompt when they are all set.
    fn acp_next(&self, live: &Arc<Live>, ctx: &TurnCtx, end: &mut TurnEnd) {
        let i = end.acp.sent_choices as usize;
        if let Some((method, params)) = end.acp.choices.get(i).cloned() {
            let mut params = params;
            params["sessionId"] = json!(end.acp.session);
            end.acp.sent_choices += 1;
            if let Err(e) = self.send(live, ctx, &request(CHOICE + i as i64, &method, params)) {
                end.error = Some(e);
                self.close_after_result(live, ctx);
            }
            return;
        }
        self.acp_prompt(live, ctx, end);
    }

    /// The conversation is open: the program has its sign-in by now. It is taken out of the sandbox before the
    /// prompt, so no tool call, which can only follow the prompt, finds it. If it cannot be, the prompt is not sent.
    fn acp_open(&self, live: &Arc<Live>, ctx: &TurnCtx, end: &mut TurnEnd) {
        if let Err(why) = self.sign_in_out(live) {
            end.error = Some(format!("{why}; the prompt was not sent"));
            self.close_after_result(live, ctx);
            return;
        }
        if live.sign_in.is_some() {
            self.note(
                ctx.task_id,
                "workroom",
                "agent.sign_in_out",
                json!({"session": ctx.sid, "turn": ctx.turn_id}),
            );
        }
        self.acp_next(live, ctx, end);
    }

    /// A file of the project would make Copilot itself connect to one of its places with somebody's sign-in
    /// (`own_lists.rs`): looked at before a conversation is opened or loaded, since an earlier turn may have written
    /// it, and before each prompt, since a kept conversation goes on.
    fn own_list_refuses(live: &Live, ctx: &TurnCtx) -> Option<String> {
        // With no sandbox its commands reach every place anyway.
        if ctx.kind != AgentKind::Copilot || live.open.is_some() {
            return None;
        }
        let work = lock(&live.fence).work_copy().to_path_buf();
        let why = own_lists::refused(&work, &live.started.alone)?;
        live.remake.store(true, Ordering::SeqCst);
        Some(why)
    }

    fn acp_prompt(&self, live: &Arc<Live>, ctx: &TurnCtx, end: &mut TurnEnd) {
        if let Some(why) = Self::own_list_refuses(live, ctx) {
            end.error = Some(why);
            return self.close_after_result(live, ctx);
        }
        let mut text = std::mem::take(&mut end.acp.preamble);
        // A command of the agent's own (`/compact`) is one only at the start of the prompt: nothing goes ahead of it,
        // and the note it would have carried goes with the next prompt of words instead.
        if super::rest::is_agent_command(&ctx.prompt) {
            text.clear();
            end.acp.told = None;
        }
        if !text.is_empty() {
            text.push_str("\n\n[The person's request]\n\n");
        }
        // An agent that said it takes no pictures is given them as files in its work copy, and told where.
        let mut extra = ctx.extra.clone();
        if !extra.images.is_empty() && !end.acp.images {
            self.pictures_as_files(ctx.task_id, ctx.sid, &mut extra);
            self.save_attached(ctx.task_id, ctx.sid, live, &mut extra);
        }
        text.push_str(&extra.text_after(&ctx.prompt, ctx.persons_message()));
        let mut blocks = vec![json!({"type": "text", "text": ctx.words(&text)})];
        // A file the person pointed at with @: the agent is given where it is in its working folder.
        for path in &ctx.extra.mentions {
            blocks.push(json!({"type": "resource_link", "name": path,
                "uri": format!("file://{}/{}", end.acp.cwd.trim_end_matches('/'), path)}));
        }
        blocks.extend(
            extra
                .images
                .iter()
                .map(|(kind, data, _)| json!({"type": "image", "mimeType": kind, "data": data})),
        );
        self.acp_before_prompt(ctx, end);
        self.steer_session(live, &end.acp.session);
        let prompt = request(
            PROMPT,
            "session/prompt",
            json!({"sessionId": end.acp.session, "prompt": blocks}),
        );
        end.acp.prompted = true;
        if let Err(e) = self.send(live, ctx, &prompt) {
            end.error = Some(e);
            self.close_after_result(live, ctx);
        } else if let Some(told) = end.acp.told.take() {
            self.save_may_lose("what an agent was told of its work (told again)", |c| {
                db::exec(
                    c,
                    "UPDATE sessions SET told_work = ?1 WHERE id = ?2",
                    params![told, ctx.sid],
                )
                .map(|_| ())
            });
        }
    }

    /// A conversation that goes on (loaded again, or kept open) was told the project's note on its work when it
    /// began: what Workroom does around the agent's turns (its setup, its check and the `run_check` tool, what
    /// Finish does). When that note is not what the conversation was last told (the person changed the project's
    /// settings, or Workroom gave the agent something new), it goes ahead of this prompt, said to be the note as it
    /// is now, so the agent does not go on by the old one.
    fn work_note_again(&self, ctx: &TurnCtx, end: &mut TurnEnd) {
        let told = self
            .row("sessions", ctx.sid)
            .map(|s| s["told_work"].as_str().unwrap_or("").to_string())
            .unwrap_or_default();
        let note = match end.acp.work_note.clone() {
            Some(note) => note,
            // All that Model only was told is which files a person merges.
            None if ctx.kind == AgentKind::Model && !told.is_empty() => NONE_HELD.into(),
            None => return,
        };
        let digest = ledger::hex::sha256_hex(note.as_bytes());
        if told == digest {
            return;
        }
        end.acp.preamble = format!(
            "[Workroom] What Workroom does around your turns changed since this conversation began; this is how it \
             is now, and it replaces what you were told before.{note}"
        );
        end.acp.told = Some(digest);
    }

    /// A turn in a program kept ready since the last one: its conversation is open, with the task's choices made
    /// and the sign-in out of the sandbox, so the prompt goes at once. Nothing is shown of the sign-in for it: the
    /// program renews in memory, as it does within a turn.
    pub(super) fn acp_again(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        end: &mut TurnEnd,
        kept: AcpKept,
        late: &[Vec<u8>],
    ) {
        end.init_seen = true;
        end.acp.session = kept.session;
        end.acp.cwd = kept.cwd;
        end.acp.images = kept.images;
        end.acp.mcp = kept.mcp;
        end.acp.workroom_tools = kept.workroom_tools;
        end.acp.mode_start = kept.mode_start;
        end.model = kept.model;
        // The note and the project's instructions go ahead of a conversation's first prompt only; the project's note
        // on its work again when it changed since the conversation was last told it.
        end.acp.preamble.clear();
        end.acp.tells_work = kept.tells_work;
        end.acp.work_note = if kept.tells_work {
            self.work_note_for(ctx, kept.workroom_tools)
        } else {
            None
        };
        self.work_note_again(ctx, end);
        end.acp.choices.clear();
        end.acp.sent_choices = 0;
        // What the program said after its last answer is read before the prompt goes, so that none of it is taken for
        // this turn's use. An answer to a request of that turn is nobody's any more.
        for line in late {
            let line = String::from_utf8_lossy(line);
            let line = line.trim_end_matches(['\n', '\r']);
            if serde_json::from_str::<Value>(line).is_ok_and(|v| v["method"].is_string()) {
                self.on_acp_line(live, ctx, line, end);
            }
        }
        // Its last words are shown by themselves, and are none of what the agent says in this turn.
        self.flush_acp(ctx, end);
        end.said.clear();
        end.parts = Parts::default();
        self.acp_prompt(live, ctx, end);
    }

    /// The agent summarised its conversation and did not say how full it is now (Pi's adapter has no count it trusts
    /// until the model's next answer): the count from before the summary is not shown as if it held.
    fn summarised(&self, task_id: i64) {
        let size = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| {
                t["agent_report"]
                    .as_str()
                    .and_then(|r| serde_json::from_str::<Value>(r).ok())
            })
            .and_then(|r| r["context"]["size"].as_i64());
        self.report(
            task_id,
            json!({"context": {"used": null, "size": size, "summarised": true}}),
        );
    }

    /// Flush the turn's last message: if Antigravity CLI ended on its usage limit, show it as a note and return the
    /// failed result. On a stop while the plan was asked, the warning line is still kept out of the agent's reply and
    /// the turn's result, with no limit.
    fn flush_acp_prompt(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        kind: Option<AgentKind>,
        stop: Option<&str>,
        end: &mut TurnEnd,
    ) -> Option<Value> {
        let (limit, as_note) = stop
            .map(|stop| {
                let pending = end.acp.message.concat();
                self.acp_quota_limit(live, ctx, kind, stop, &pending, end)
            })
            .unwrap_or((None, false));
        self.flush_acp_as(ctx, end, as_note);
        self.show_unshown(ctx, end);
        let limit = limit?;
        let name = kind.map_or("The agent", |k| k.name());
        end.limit = Some(limit);
        end.said.clear();
        end.error = Some(format!("{name} reached its usage limit"));
        Some(json!({"subtype": "error", "is_error": true, "result": "usage limit reached"}))
    }

    /// Whether an Antigravity CLI turn's last message stopped it on its account's usage limit: asks the plan anew
    /// outside any lock, and yields to a stop asked meanwhile. Returns the limit (if not stopped) and whether to
    /// keep the line out of the agent's reply and the turn's result.
    fn acp_quota_limit(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        kind: Option<AgentKind>,
        stop: &str,
        text: &str,
        end: &TurnEnd,
    ) -> (Option<super::rest::Limit>, bool) {
        let Some(kind) = kind else {
            return (None, false);
        };
        if !super::rest::checks_quota_line(kind, stop, text) {
            return (None, false);
        }
        let at = end.acp.message_at.unwrap_or_else(crate::clock::clock);
        let plan = self.ask_plan(&ctx.account, accounts::Afresh::Programs);
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_PLAN_HOLD"));
        let model = if end.model.is_empty() {
            &ctx.model
        } else {
            &end.model
        };
        let limit = super::rest::antigravity_limit(text, model, plan.as_ref(), at);
        let is_limit = limit.is_some();
        if live.stop_asked.load(Ordering::SeqCst) {
            return (None, is_limit);
        }
        (limit, is_limit)
    }

    /// What the agent says or thinks comes in parts; it is shown whole, when something else comes.
    fn flush_acp(&self, ctx: &TurnCtx, end: &mut TurnEnd) {
        self.flush_acp_as(ctx, end, false);
    }

    fn flush_acp_as(&self, ctx: &TurnCtx, end: &mut TurnEnd, as_note: bool) {
        let thought = std::mem::take(&mut end.acp.thought);
        if !thought.trim().is_empty() {
            end.parts.saw("thinking");
            self.emit(
                ctx.task_id,
                ctx.sid,
                "think",
                json!({"text": clip(&thought, 4000)}),
            );
        }
        end.acp.message_at = None;
        let message = std::mem::take(&mut end.acp.message).concat();
        if !message.trim().is_empty() {
            if as_note {
                self.tell(ctx.task_id, ctx.sid, &clip(message.trim(), MAX_SAY_BYTES));
            } else {
                end.parts.saw("text");
                self.emit(
                    ctx.task_id,
                    ctx.sid,
                    "say",
                    json!({"text": clip(&message, MAX_SAY_BYTES)}),
                );
                end.said = message;
            }
        }
    }

    /// What the agent's program says of itself (it summarises the conversation, tries again, waits) and the model did
    /// not write: a line of its own in the conversation, never part of what the agent said, so that it counts for
    /// nothing that is read from the agent's words. It stays visible, under the program's name.
    fn program_says(&self, ctx: &TurnCtx, text: &str, end: &mut TurnEnd) {
        let said = clip(text.trim(), MAX_SAY_BYTES);
        if said.is_empty() {
            return;
        }
        end.acp.program_said = true;
        let line = if ctx.kind.part_of_workroom() {
            said
        } else {
            format!("{} wrote, not the model: {said}", ctx.kind.name())
        };
        self.tell(ctx.task_id, ctx.sid, &line);
    }

    /// The program marked where a message of the model's begins or ends. What came before the turn's first message is
    /// the program's own: until its first mark nobody could tell, so it was kept as it came, part by part.
    fn on_program_mark(&self, ctx: &TurnCtx, begins: bool, end: &mut TurnEnd) {
        if begins && end.acp.writing.is_none() {
            for part in std::mem::take(&mut end.acp.message) {
                self.program_says(ctx, &part, end);
            }
        }
        self.flush_acp(ctx, end);
        end.acp.writing = Some(begins);
    }

    /// A part of an answer: the model's words, or the program's own where it says which they are.
    fn on_words(&self, live: &Live, ctx: &TurnCtx, u: &Value, end: &mut TurnEnd) {
        let text = text_of(&u["content"]);
        match who_wrote(u, &text) {
            Wrote::Mark { begins } => return self.on_program_mark(ctx, begins, end),
            Wrote::Used(said) => return self.pi_used(ctx, &said, end),
            Wrote::Program => return self.program_says(ctx, &text, end),
            Wrote::Unmarked if end.acp.writing == Some(false) => {
                return self.program_says(ctx, &text, end)
            }
            Wrote::Unmarked => {}
        }
        // A message with another id is another message: it does not go on in the line of the one before it.
        if let Some(id) = u["messageId"].as_str() {
            if end.acp.message_id.as_deref().is_some_and(|was| was != id) {
                // What it has thought since comes after the message it had ended.
                let thought = std::mem::take(&mut end.acp.thought);
                self.flush_acp(ctx, end);
                end.acp.thought = thought;
            }
            end.acp.message_id = Some(id.to_string());
        }
        if !end.acp.thought.is_empty() {
            let thought = std::mem::take(&mut end.acp.thought);
            if !thought.trim().is_empty() {
                end.parts.saw("thinking");
            }
            self.emit(
                ctx.task_id,
                ctx.sid,
                "think",
                json!({"text": clip(&thought, 4000)}),
            );
        }
        if end.acp.message.is_empty() {
            end.acp.message_at = Some(crate::clock::clock());
        }
        if !text.is_empty() {
            self.steer_heard(live);
        }
        end.acp.message.push(text);
    }

    fn on_acp_thought(&self, live: &Live, u: &Value, end: &mut TurnEnd) {
        let text = text_of(&u["content"]);
        if !text.is_empty() {
            self.steer_heard(live);
        }
        end.acp.thought.push_str(&text);
    }

    fn on_acp_update(&self, live: &Arc<Live>, ctx: &TurnCtx, u: &Value, end: &mut TurnEnd) {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        match u["sessionUpdate"].as_str().unwrap_or("") {
            "agent_message_chunk" => self.on_words(live, ctx, u, end),
            "agent_thought_chunk" => self.on_acp_thought(live, u, end),
            "available_commands_update" => {
                let said = json!({"commands": commands_offered(u)});
                self.refresh_offer(task_id, &said);
                self.report(task_id, said);
            }
            // Pi's adapter says a thinking level so, beside its options.
            "current_mode_update"
                if pi_thinking::is_level(ctx.kind, u["currentModeId"].as_str().unwrap_or("")) => {}
            "current_mode_update" => {
                self.report(task_id, json!({"mode_now": u["currentModeId"]}));
                // The agent changed its own mode, to one Workroom did not choose: one that may act without asking,
                // when Workroom's rules no longer see what it does. The turn ends at once, not at its next step.
                let mode = u["currentModeId"].as_str().unwrap_or("");
                if !mode_is_chosen(mode, end.acp.mode_start.as_deref()) && end.error.is_none() {
                    let why = format!("the agent changed its own mode to {}, which Workroom does not choose: only plan and its default are, so that the person's rules see what it does", clip(mode, 80));
                    self.note(
                        task_id,
                        "workroom",
                        "agent.mode_refused",
                        json!({"session": sid, "mode": clip(mode, 80)}),
                    );
                    end.error = Some(why);
                    super::turn::end_at_once(live);
                }
            }
            "config_option_update" => {
                let offer = Self::acp_offer_of(live, u);
                Self::acp_model(end, &offer["model_now"]);
                self.refresh_offer(task_id, &offer);
                self.report(task_id, offer);
            }
            // How full the conversation is: tokens in it and the most it holds.
            "usage_update" => {
                if let (Some(used), Some(size)) = (u["used"].as_i64(), u["size"].as_i64()) {
                    end.acp.usage_seen = true;
                    self.report(task_id, json!({"context": {"used": used, "size": size}}));
                }
                // An agent may say what its conversation has cost so far (`cost`, optional): an amount and its
                // unit. The last one of the turn is kept; only one in US dollars is a cost Workroom meters.
                if let Some(amount) = u["cost"]["amount"]
                    .as_f64()
                    .filter(|a| a.is_finite() && *a >= 0.0)
                {
                    let unit = u["cost"]["currency"].as_str().unwrap_or("").to_string();
                    if unit.eq_ignore_ascii_case("USD") {
                        let total = crate::budgets::Total {
                            cost: Some(amount),
                            tokens: None,
                        };
                        // Before the prompt has gone it is where the conversation stands as the turn begins.
                        if end.acp.prompted {
                            end.count.stands_at(total);
                            self.used_so_far(ctx, end);
                        } else {
                            end.count.starts_at(total);
                        }
                    }
                    if end.acp.prompted {
                        end.acp_cost = Some((amount, unit));
                    }
                }
                self.acp_used(ctx, u, end);
            }
            "tool_call" => {
                self.flush_acp(ctx, end);
                let id = u["toolCallId"].as_str().unwrap_or("").to_string();
                let done = matches!(u["status"].as_str(), Some("completed" | "failed"));
                if !end.acp.tools.contains(&id) {
                    let known = end.acp.unshown.remove(&id);
                    let call = match known {
                        Some(mut was) => {
                            merge_call(&mut was, u);
                            was
                        }
                        None => u.clone(),
                    };
                    if done || !input_unknown(&call) {
                        self.show_call(ctx, end, &id, &call);
                    } else {
                        end.parts.saw("tool_use");
                        end.acp.unshown.insert(id.clone(), call);
                    }
                }
                if done {
                    self.acp_tool_done(ctx, end, u);
                    self.acp_call_ended(live, ctx, &id, end);
                } else if !end.acp.open_calls.contains(&id) {
                    end.acp.open_calls.push(id);
                }
            }
            "tool_call_update" => {
                let id = u["toolCallId"].as_str().unwrap_or("").to_string();
                if let Some(data) = u["_meta"]["terminal_output"]["data"].as_str() {
                    let printed = end.acp.printed.entry(id.clone()).or_default();
                    printed.push_str(data);
                    if printed.len() > PRINTED_KEPT {
                        *printed = clip_ends(printed, PRINTED_KEPT / 2);
                    }
                }
                let done = matches!(u["status"].as_str(), Some("completed" | "failed"));
                if let Some(mut call) = end.acp.unshown.remove(&id) {
                    merge_call(&mut call, u);
                    if done || u["status"] == "in_progress" || !input_unknown(&call) {
                        self.flush_acp(ctx, end);
                        self.show_call(ctx, end, &id, &call);
                    } else {
                        end.acp.unshown.insert(id.clone(), call);
                    }
                }
                if done {
                    self.flush_acp(ctx, end);
                    self.acp_tool_done(ctx, end, u);
                    self.acp_call_ended(live, ctx, &id, end);
                }
            }
            "plan" => {
                let lines: Vec<String> = u["entries"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|e| {
                        format!(
                            "[{}] {}",
                            e["status"].as_str().unwrap_or("pending"),
                            clip(e["content"].as_str().unwrap_or(""), 300)
                        )
                    })
                    .take(40)
                    .collect();
                if !lines.is_empty() {
                    self.emit(
                        task_id,
                        sid,
                        "note",
                        json!({"text": "The agent's plan:", "lines": lines}),
                    );
                }
            }
            _ => {}
        }
    }

    /// A tool call is shown: its name and what it was given, or, where the agent sent no input, its title (for a
    /// command, the command itself) and the places it names.
    fn show_call(&self, ctx: &TurnCtx, end: &mut TurnEnd, id: &str, call: &Value) {
        if !end.acp.tools.insert(id.to_string()) {
            return;
        }
        end.parts.saw("tool_use");
        // The protocol's word for a call that gets something from outside. A web search that a program calls a plain
        // `search`, as it calls one through files, cannot be told apart.
        if call["kind"] == "fetch" {
            let of = |key: &str| call["rawInput"][key].as_str();
            let place = of("url").or(of("query")).or(call["title"].as_str());
            end.own_web
                .insert(id.to_string(), place.unwrap_or("").to_string());
        }
        let input = if call["rawInput"].is_null() {
            let mut shown = json!({"title": call["title"], "locations": call["locations"]});
            if call["kind"] == "execute" && call["title"].is_string() {
                shown["command"] = call["title"].clone();
            }
            shown
        } else {
            call["rawInput"].clone()
        };
        self.emit(
            ctx.task_id,
            ctx.sid,
            "tool",
            json!({"id": id, "name": call["title"].as_str().unwrap_or("a tool"),
                "kind": rules::acp_tool(call["kind"].as_str()), "input": clip_value(&input, 3000)}),
        );
    }

    /// The tool calls still waiting to be shown are shown now: a question about one is coming, or the turn ended.
    fn show_unshown(&self, ctx: &TurnCtx, end: &mut TurnEnd) {
        let mut calls: Vec<(String, Value)> = end.acp.unshown.drain().collect();
        // In the order they began, where known.
        calls.sort_by_key(|(id, _)| {
            end.acp
                .open_calls
                .iter()
                .position(|c| c == id)
                .unwrap_or(usize::MAX)
        });
        for (id, call) in calls {
            self.show_call(ctx, end, &id, &call);
        }
    }

    fn acp_tool_done(&self, ctx: &TurnCtx, end: &mut TurnEnd, u: &Value) {
        let id = u["toolCallId"].as_str().unwrap_or("");
        let printed = end.acp.printed.remove(id).unwrap_or_default();
        let asked = end.own_web.remove(id);
        if let Some(place) = asked.filter(|_| u["status"] == "completed") {
            self.outside_came(ctx.task_id, note_origins::Outside::Web, &place);
        }
        let mut text = text_of(&u["content"]);
        if text.is_empty() && !printed.trim().is_empty() {
            // A command's answer is what it printed: the end of it, where its errors and its summary are.
            self.emit(
                ctx.task_id,
                ctx.sid,
                "tool_result",
                json!({"id": u["toolCallId"], "text": clip_ends(&printed, 3000), "is_error": u["status"] == "failed"}),
            );
            return;
        }
        if text.is_empty() && !u["rawOutput"].is_null() {
            text = match &u["rawOutput"] {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
        }
        self.emit(
            ctx.task_id,
            ctx.sid,
            "tool_result",
            json!({"id": u["toolCallId"], "text": clip(&text, 3000), "is_error": u["status"] == "failed"}),
        );
    }

    /// The agent asks before a tool call. A rule or the role answers at once; otherwise a person is asked in the page.
    fn on_acp_permission(&self, live: &Arc<Live>, ctx: &TurnCtx, v: &Value, end: &mut TurnEnd) {
        // The question is about a call the person must be able to see.
        self.show_unshown(ctx, end);
        let id = v["id"].clone();
        let options: Vec<Value> = v["params"]["options"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        // Decided as Claude Code's request is, by the one gate (`gate.rs`). A Pi launcher's own question about a
        // command or a write is asked as that command or write, so the person's rules answer it as they would the
        // call itself, and nobody is asked twice.
        let pi_call = match (ctx.kind, pi_confirm_as_call(&v["params"]["toolCall"])) {
            (AgentKind::Pi, Some(call)) => Some(call),
            _ => None,
        };
        let params = match &pi_call {
            Some(call) => {
                let mut p = v["params"].clone();
                p["toolCall"] = call.clone();
                p
            }
            None => v["params"].clone(),
        };
        let asked = gate::asked_of_acp(&id, &params);
        self.gate_permission(live, &ctx.gate(), asked, &|allowed, _| {
            let _ = self.send(live, ctx, &answer(&id, &options, allowed));
        });
        // A Pi extension's question still waiting for the person holds the call the agent is making now.
        if pi_call.is_some() && self.acp_waiting(live, &id).is_some() {
            if let Some(call) = end.acp.open_calls.last() {
                end.acp.held.push((id, call.clone()));
            }
        }
    }

    /// The person's question waiting for the agent's request `id`, if one is.
    fn acp_waiting(&self, live: &Arc<Live>, id: &Value) -> Option<i64> {
        lock(&live.turn).as_ref().and_then(|h| {
            h.pending
                .iter()
                .find(|(_, p)| matches!(p, Pending::Acp { id: r, .. } if r == id))
                .map(|(perm, _)| *perm)
        })
    }

    /// A tool call ended. A Pi extension's question that held it no longer has anyone waiting for its answer: the
    /// question is taken away, and the person is told why, rather than left with a card nobody reads.
    fn acp_call_ended(&self, live: &Arc<Live>, ctx: &TurnCtx, call: &str, end: &mut TurnEnd) {
        end.acp.open_calls.retain(|c| c != call);
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut end.acp.held)
            .into_iter()
            .partition(|(_, c)| c == call);
        end.acp.held = kept;
        for (id, _) in gone {
            let Some(perm_id) = self.acp_waiting(live, &id) else {
                continue;
            };
            let options = match lock(&live.turn)
                .as_mut()
                .and_then(|h| h.pending.remove(&perm_id))
            {
                Some(Pending::Acp { options, .. }) => options,
                _ => continue,
            };
            let tool = self
                .row("permissions", perm_id)
                .map(|r| r["tool"].clone())
                .unwrap_or(Value::Null);
            // Its request is closed too, though nothing waits for the answer any more.
            let _ = self.send(live, ctx, &answer(&id, &options, false));
            let why = "The agent stopped waiting for your answer: its own permission check gives up after a while and goes on as if you had said no.";
            let (task_id, sid) = (ctx.task_id, ctx.sid);
            let told = json!({"permission_id": perm_id, "tool": tool, "decision": "deny", "by": "workroom", "message": why});
            self.save_soon(
                &format!("that a question of task {task_id} waits for no answer any more"),
                move |c| {
                    db::exec(
                        c,
                        "UPDATE permissions SET state = 'cancelled', answered_ts = ?1 WHERE id = ?2 AND state = 'pending'",
                        params![now(), perm_id],
                    )
                },
                move |eng| {
                    eng.emit(task_id, sid, "answer", told);
                },
            );
            self.note(
                ctx.task_id,
                "workroom",
                "permission.gone",
                json!({"session": ctx.sid, "permission": perm_id, "why": why}),
            );
        }
    }
}

/// A question a Pi extension asks before a call (a launcher's permission gate: "Dangerous command", "Bash write
/// outside working directory", "Write outside working directory"), as the pi-acp adapter sends it: a tool call of
/// kind `other`, id `pi-ui-N`, whose `rawInput` is the extension's `confirm` with its title and message. When the
/// message names a command (`Allow: COMMAND?`) it is given back as that command (`execute`), when it names a write of
/// a file (`Allow write on PATH?`) as that write (`edit`), and when it names a tool the person added
/// (`Allow tool NAME with INPUT?`) as that tool's call; any other question stays as it is, which the rule for other
/// tools answers.
fn pi_confirm_as_call(call: &Value) -> Option<Value> {
    let raw = &call["rawInput"];
    if !call["toolCallId"]
        .as_str()
        .is_some_and(|i| i.starts_with("pi-ui-"))
        || raw["method"] != "confirm"
    {
        return None;
    }
    let title = raw["title"].as_str().unwrap_or("").trim();
    let message = raw["message"].as_str()?.trim();
    let id = call["toolCallId"].clone();
    if let Some(command) = message
        .strip_prefix("Allow: ")
        .and_then(|m| m.strip_suffix('?'))
    {
        let command = command.trim();
        return (!command.is_empty()).then(|| {
            json!({"toolCallId": id, "kind": "execute", "status": "pending",
                   "title": format!("{title}: {command}"), "rawInput": {"command": command}})
        });
    }
    let rest = message.strip_prefix("Allow ")?.strip_suffix('?')?;
    // Workroom's own extension, before a tool the person added (`agent/src/pi_tools.mjs`).
    if let Some((tool, input)) = rest
        .strip_prefix("tool ")
        .and_then(|r| r.split_once(" with "))
    {
        let input = serde_json::from_str::<Value>(input).ok()?;
        return tool.starts_with("mcp__").then(|| {
            json!({"toolCallId": id, "kind": "other", "status": "pending", "title": tool, "rawInput": input})
        });
    }
    let (tool, path) = rest.split_once(" on ")?;
    if !matches!(tool, "write" | "edit" | "hashline_edit") || path.trim().is_empty() {
        return None;
    }
    let path = path.trim();
    Some(
        json!({"toolCallId": id, "kind": "edit", "status": "pending", "title": format!("{title}: {tool} {path}"),
                "locations": [{"path": path}], "rawInput": {"path": path}}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pi_launchers_question_is_asked_as_the_call_it_is_about() {
        let confirm = |title: &str, message: &str| {
            json!({"toolCallId": "pi-ui-3", "kind": "other", "title": title,
                   "rawInput": {"method": "confirm", "title": title, "message": message}})
        };
        let run =
            pi_confirm_as_call(&confirm("Dangerous command", "Allow: rm -rf target?")).unwrap();
        assert_eq!(
            (run["kind"].as_str(), run["rawInput"]["command"].as_str()),
            (Some("execute"), Some("rm -rf target"))
        );
        assert_eq!(run["toolCallId"], "pi-ui-3");
        let write = pi_confirm_as_call(&confirm(
            "Write outside working directory",
            "Allow write on /tmp/x.txt?",
        ))
        .unwrap();
        assert_eq!(
            (
                write["kind"].as_str(),
                write["locations"][0]["path"].as_str()
            ),
            (Some("edit"), Some("/tmp/x.txt"))
        );
        let tool = pi_confirm_as_call(&confirm(
            "Use a tool",
            r#"Allow tool mcp__echo__say with {"text":"a with b?"}?"#,
        ))
        .unwrap();
        assert_eq!(tool["title"], "mcp__echo__say");
        assert_eq!(tool["rawInput"], json!({"text": "a with b?"}));
        assert!(
            pi_confirm_as_call(&confirm("Use a tool", "Allow tool mcp__echo__say with x?"))
                .is_none()
        );
        // Anything else is left as the question it is: another wording, another kind of dialog, another program's call.
        assert!(pi_confirm_as_call(&confirm("Pick one", "Shall I go on?")).is_none());
        assert!(pi_confirm_as_call(&confirm("Odd", "Allow delete on /tmp/x?")).is_none());
        let mut select = confirm("Dangerous command", "Allow: ls?");
        select["rawInput"]["method"] = json!("select");
        assert!(pi_confirm_as_call(&select).is_none());
        let mut other = confirm("Dangerous command", "Allow: ls?");
        other["toolCallId"] = json!("call_1");
        assert!(pi_confirm_as_call(&other).is_none());
    }

    fn options() -> Vec<Value> {
        vec![
            json!({"optionId": "yes", "name": "Allow", "kind": "allow_once"}),
            json!({"optionId": "always", "name": "Always", "kind": "allow_always"}),
            json!({"optionId": "no", "name": "Reject", "kind": "reject_once"}),
        ]
    }

    #[test]
    fn an_answer_picks_the_agents_option_for_once() {
        let yes = answer(&json!(7), &options(), true);
        assert_eq!(yes["id"], 7);
        assert_eq!(yes["result"]["outcome"]["optionId"], "yes");
        let no = answer(&json!("r-1"), &options(), false);
        assert_eq!(no["id"], "r-1");
        assert_eq!(no["result"]["outcome"]["optionId"], "no");
        // Only an "always" option to allow: that one. No option to refuse: cancelled, which allows nothing.
        let only_always = vec![json!({"optionId": "a", "kind": "allow_always"})];
        assert_eq!(
            answer(&json!(1), &only_always, true)["result"]["outcome"]["optionId"],
            "a"
        );
        assert_eq!(
            answer(&json!(1), &only_always, false)["result"]["outcome"],
            json!({"outcome": "cancelled"})
        );
        assert_eq!(
            answer(&json!(1), &[], true)["result"]["outcome"]["outcome"],
            "cancelled"
        );
    }

    #[test]
    fn model_only_starts_with_no_version_whatever_workrooms_is() {
        for version in [env!("CARGO_PKG_VERSION"), "0.0.2", "1.4.0"] {
            assert_eq!(
                started_as(AgentKind::Model, "Model only", version),
                "Model only"
            );
        }
        // A program of its own keeps the version it says, the same number as Workroom's or not.
        for version in [env!("CARGO_PKG_VERSION"), "1.4.0"] {
            assert_eq!(
                started_as(AgentKind::Copilot, "Copilot", version),
                format!("Copilot {version}")
            );
        }
        assert_eq!(started_as(AgentKind::Acp, "Some agent", ""), "Some agent");
    }

    #[test]
    fn content_is_read_as_text() {
        assert_eq!(text_of(&json!({"type": "text", "text": "hi"})), "hi");
        let list = json!([
            {"type": "content", "content": {"type": "text", "text": "ran"}},
            {"type": "diff", "path": "/w/a.txt", "oldText": "x", "newText": "y"},
            {"type": "image", "data": "...."},
        ]);
        assert_eq!(text_of(&list), "ran\nchanged /w/a.txt");
    }

    #[test]
    fn a_model_that_was_told_files_a_person_merges_is_told_once_that_there_are_none() {
        let o = crate::engine::finish_pull::tests::Online::on("acp-model-files");
        let e = &o.p.e;
        let set = |hold: &str| {
            let columns = "finish_by = 'pull_request', finish_merge = 'rules', finish_hold = ?1";
            let sql = crate::project_folder::set(columns, 2);
            e.db(|c| db::exec(c, &sql, params![hold, o.p.project]))
                .unwrap();
        };
        let task_id = o.p.task("a.txt", "two\n");
        let sql = "SELECT id FROM sessions WHERE task_id = ?1";
        let row = e.db(|c| db::one(c, sql, params![task_id])).unwrap();
        let ctx = TurnCtx {
            task_id,
            sid: row.unwrap()["id"].as_i64().unwrap(),
            kind: AgentKind::Model,
            ..TurnCtx::for_tests()
        };
        // What the conversation, which goes on, is told ahead of its next prompt.
        let told = || {
            let mut end = TurnEnd::default();
            end.acp.work_note = e.work_note_for(&ctx, false);
            e.work_note_again(&ctx, &mut end);
            if let Some(told) = &end.acp.told {
                let sql = "UPDATE sessions SET told_work = ?1 WHERE id = ?2";
                e.db(|c| db::exec(c, sql, params![told, ctx.sid])).unwrap();
            }
            end.acp.preamble
        };
        assert_eq!(told(), "", "it was never told of any");
        set("prices.csv");
        assert!(told().contains("prices.csv"));
        assert_eq!(told(), "");
        set("");
        assert!(told().contains("No file of this project is kept for a person to merge now"));
        assert_eq!(told(), "");
        set("prices.csv");
        assert!(told().contains("prices.csv"));
    }
}
