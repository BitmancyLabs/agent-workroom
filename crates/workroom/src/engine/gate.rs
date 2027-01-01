//! The one way an agent's request to use a tool is decided, whichever protocol asks it: Claude Code's control request
//! (`can_use_tool`) and an ACP agent's `session/request_permission` are each read into an [`Asked`] by their own
//! reader, and from there everything is the same code: the checks, in one order, and what is written down.
//!
//! The checks, in order, each before the next ([`decide`]):
//! 1. a request that names the agent's sign-in is refused, whatever the rules say: a file tool's by the paths it
//!    reads or changes, everything else by its whole text ([`Looked`]);
//! 2. the task's agent is read from the settings as they are now; when that fails nothing is allowed;
//! 3. in plan mode a request to change a file is refused, until the person approved the plan in this turn;
//! 4. in a turn that may only read the work, a change or a command that does more than read is refused;
//! 5. the rules (the stricter of the turn's and the settings' now) and the person's grants decide, and what they do
//!    not decide is asked of the person.
//!
//! What is written down: a decided request is answered at once, with an `answer` event and a `permission.rule` entry
//! in the record (by `workroom`); a request for the person is stored in `permissions`, kept as pending for its answer,
//! shown with an `ask` event, written as `permission.ask` (by the agent), and noticed. Both protocols go through
//! [`Engine::gate_permission`], so neither can be decided or recorded differently; so do the tools of
//! Workroom's own that act for an agent outside its sandbox (`allowed.rs`), under the names Claude Code's have.
//!
//! One difference is the protocols' own and is kept apart: a task in accept-edits mode lets Claude Code's own
//! `acceptEdits` mode decide its edits in the program (which still asks for a file outside its folder), while an ACP
//! agent has no such mode and asks for every edit, so for it the gate allows an edit the rules would ask about
//! ([`Asked::edits_accepted_here`]). An edit the rules refuse is refused for both.

use super::*;

/// A request to use a tool, as the gate decides it.
#[derive(Clone)]
pub(super) struct Asked {
    /// The tool, by Workroom's name for it (an ACP agent's kind of call is named by `rules::acp_tool`).
    pub tool: String,
    /// What the rules read: the command, the path.
    pub input: Value,
    /// What the request is looked at for the sign-in ([`Looked`]).
    pub names: Looked,
    /// What it asks, in a line, for the record and the notice.
    pub what: String,
    /// The tool call it is for, as the conversation shows it: the page puts the answer on that step.
    pub call: Value,
    /// What the agent says it is for, shown with the question.
    pub description: Value,
    /// It is the agent's question to the person (`rules::QUESTION_TOOL`), not a tool to allow.
    pub question: bool,
    /// The protocol's own id of the request, stored with it.
    pub request_id: String,
    /// How much of the input the person is shown, and the record keeps.
    pub shown_max: usize,
    /// The task's accept-edits mode allows here an edit the rules would ask about (an ACP agent's; see the top).
    pub edits_accepted_here: bool,
    /// What the person's answer needs to reach the agent.
    pub pending: Pending,
}

/// What a request is looked at for the agent's sign-in. A file tool's request (Claude Code's `Read`, `Write`, `Edit`,
/// `MultiEdit` and `NotebookEdit`; an ACP agent's `read`, `edit`, `delete` and `move`) by the paths it reads or
/// changes and its title, never by the text it would write: an edit of a file that only mentions a sign-in's name is
/// not a request for the sign-in. Everything else (a command, a search, a fetch, a tool Workroom does not know, and a
/// file tool whose paths cannot be found) by its whole text, as before.
#[derive(Debug, Clone)]
pub(super) enum Looked {
    Text(Value),
    Paths { paths: Vec<String>, title: String },
}

/// Claude Code's file tools whose input names the one file they read or change.
const CLAUDE_FILE_TOOLS: [&str; 5] = ["Read", "Write", "Edit", "MultiEdit", "NotebookEdit"];
/// The kinds of an ACP agent's tool call that read or change files at the places they name.
const ACP_FILE_KINDS: [&str; 4] = ["read", "edit", "delete", "move"];

impl Looked {
    /// Claude Code's request: a file tool by its `file_path` or `notebook_path`, the rest by their whole input.
    fn of_claude(tool: &str, input: &Value) -> Looked {
        if CLAUDE_FILE_TOOLS.contains(&tool) {
            let paths: Vec<String> = ["file_path", "notebook_path"]
                .iter()
                .filter_map(|k| input[*k].as_str().map(str::to_string))
                .collect();
            if !paths.is_empty() {
                return Looked::Paths {
                    paths,
                    title: String::new(),
                };
            }
        }
        Looked::Text(input.clone())
    }

    /// An ACP agent's tool call: a file kind by the places it names (`locations`, a diff's `path`, and the path
    /// fields of its input, whichever the program calls them: `rawInput`, or Antigravity CLI's `args`) and its
    /// title; the rest by the whole call.
    fn of_acp(call: &Value) -> Looked {
        if call["kind"]
            .as_str()
            .is_some_and(|k| ACP_FILE_KINDS.contains(&k))
        {
            let mut paths = Vec::new();
            for place in call["locations"].as_array().into_iter().flatten() {
                if let Some(p) = place["path"].as_str() {
                    paths.push(p.to_string());
                }
            }
            for part in call["content"].as_array().into_iter().flatten() {
                if let Some(p) = part["path"].as_str() {
                    paths.push(p.to_string());
                }
            }
            path_fields(&call["rawInput"], &mut paths);
            path_fields(&call["args"], &mut paths);
            if !paths.is_empty() {
                return Looked::Paths {
                    paths,
                    title: call["title"].as_str().unwrap_or("").to_string(),
                };
            }
        }
        Looked::Text(call.clone())
    }

    /// Why the request is refused for the agent's sign-in, if it is. `work` is the work copy, which a path that is
    /// not a full path starts from.
    pub fn sign_in_refusal(&self, work: Option<&std::path::Path>) -> Option<String> {
        const NAMED: &str =
            "This request names the agent's sign-in file. Tools do not read, copy or change it.";
        match self {
            Looked::Text(text) => names_sign_in(text).then(|| NAMED.to_string()),
            Looked::Paths { paths, title } => {
                if agent::guards::text_names_sign_in(title) {
                    return Some(NAMED.to_string());
                }
                for path in paths {
                    match agent::guards::path_names_sign_in(path, work) {
                        Ok(false) => {}
                        Ok(true) => return Some(NAMED.to_string()),
                        Err(why) => {
                            return Some(format!(
                                "Workroom could not tell where the path {} leads ({why}), so the request is refused: \
                                 a file tool may use only a path the sign-in check can follow.",
                                clip(path, 300)
                            ))
                        }
                    }
                }
                None
            }
        }
    }
}

/// The values of the fields of `input` (at any depth) whose names say they hold a path, whatever their letter case
/// and `_` or `-`: `path`, `file_path`, Antigravity CLI's `Path`, a move's `source` and `destination`, and the like.
/// A field such as `Target` or `content` holds text to write or find, not a path, and is not read.
fn path_fields(input: &Value, out: &mut Vec<String>) {
    const PATH_KEYS: [&str; 22] = [
        "path",
        "paths",
        "filepath",
        "filepaths",
        "file",
        "files",
        "filename",
        "notebookpath",
        "targetfile",
        "abspath",
        "absolutepath",
        "dirpath",
        "directorypath",
        "directory",
        "source",
        "destination",
        "sourcepath",
        "destinationpath",
        "oldpath",
        "newpath",
        "from",
        "to",
    ];
    match input {
        Value::Object(map) => {
            for (key, value) in map {
                let key: String = key
                    .chars()
                    .filter(|c| !matches!(c, '_' | '-'))
                    .flat_map(char::to_lowercase)
                    .collect();
                if PATH_KEYS.contains(&key.as_str()) || key == "uri" {
                    match value {
                        Value::String(p) => out.push(p.clone()),
                        Value::Array(list) => {
                            out.extend(list.iter().filter_map(|v| v.as_str().map(str::to_string)))
                        }
                        _ => {}
                    }
                }
                path_fields(value, out);
            }
        }
        Value::Array(list) => list.iter().for_each(|v| path_fields(v, out)),
        _ => {}
    }
}

/// What the agent of a side question (`aside.rs`) is told where a task's agent would wait for the person.
const SIDE_ASKS_NOTHING: &str =
    "This is a side question, which only reads: the person is not asked to allow anything in \
    it. Read files with your own tools, or say in your answer what you could not look up.";

/// What the gate decided before the person: allowed or refused with why, or asked of the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Gate {
    Allow(String),
    Deny(String),
    Ask,
}

/// What a request is decided by, besides itself: the rules and grants as they are now (none when the task's agent
/// could not be read, with why), the turn's mode, whether its plan was approved, and whether it may only read.
pub(super) struct Standing<'a> {
    pub rules: Result<agent::rules::Rules, String>,
    pub grants: &'a [rules::Grant],
    pub mode: &'a str,
    pub plan_approved: bool,
    pub read_only: bool,
    /// Whether a read-only turn runs in a sandbox (false when `agent.sandbox = off`).
    pub sandboxed: bool,
    /// Why `git` may not run unasked under rule `ask` (`git_look.rs`), called only when needed.
    pub git_refusal: &'a dyn Fn() -> Option<&'static str>,
    /// The work copy, where a path that is not a full path starts.
    pub work: Option<&'a std::path::Path>,
}

/// The checks of the top, in their order, on what they need and nothing else: the same for both protocols.
pub(super) fn decide(asked: &Asked, now: &Standing) -> Gate {
    if let Some(why) = asked.names.sign_in_refusal(now.work) {
        return Gate::Deny(why);
    }
    let rules = match &now.rules {
        Ok(rules) => rules,
        Err(why) => {
            return Gate::Deny(format!(
                "The task's agent and tools could not be read from the settings as they are now ({why}), so \
                 nothing is allowed."
            ))
        }
    };
    let edits = rules::Kind::of(&asked.tool) == rules::Kind::Edits;
    if now.mode == "plan" && !now.plan_approved && edits {
        return Gate::Deny(
            "The task is in plan mode: no file is changed until the person switches the mode. Propose the change \
             instead."
                .into(),
        );
    }
    let (command, rules) =
        &rules::command_and_rules(&asked.tool, &asked.input, rules, now.read_only);
    if now.read_only {
        if !now.sandboxed {
            if let Some(why) = rules::read_only_refuses(&asked.tool, command.as_deref()) {
                return Gate::Deny(why.into());
            }
        } else if edits {
            return Gate::Deny(
                rules::read_only_refuses(&asked.tool, None)
                    .unwrap_or_default()
                    .into(),
            );
        } else if rules::Kind::of(&asked.tool) == rules::Kind::Commands {
            return match rules::decide_read_only_command(
                &asked.tool,
                command.as_deref(),
                now.grants,
                rules,
                now.git_refusal,
            ) {
                Ok(Decision::Allow(why)) => Gate::Allow(why.into()),
                Ok(Decision::Deny(why)) => Gate::Deny(why.into()),
                Ok(Decision::Ask) => Gate::Ask,
                Err(why) => Gate::Deny(why),
            };
        }
    }
    match rules::decide(&asked.tool, command.as_deref(), now.grants, rules) {
        Decision::Allow(why) => Gate::Allow(why.into()),
        Decision::Deny(why) => Gate::Deny(why.into()),
        Decision::Ask if edits && asked.edits_accepted_here && now.mode == "accept-edits" => {
            Gate::Allow("the task accepts edits without asking".into())
        }
        Decision::Ask => Gate::Ask,
    }
}

impl Engine {
    /// Decide an agent's request to use a tool, and write down what was decided ([`decide`], and the top of this
    /// file). `answer(allowed, why)` sends the protocol's own answer to the agent at once. The id of the request when
    /// it waits for the person, whose answer then goes the way [`Asked::pending`] says.
    pub(super) fn gate_permission(
        &self,
        live: &Arc<Live>,
        ctx: &GateTurn,
        asked: Asked,
        answer: &dyn Fn(bool, &str),
    ) -> Option<i64> {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let tool = asked.tool.clone();
        let auto = |allowed: bool, why: &str| {
            answer(allowed, why);
            // A call of one of Workroom's own tools gets the reason with its answer.
            let told = matches!(asked.pending, Pending::Workroom { .. });
            if !allowed && !told && tool.starts_with("acp:") {
                lock(&live.refused).push((asked.what.clone(), why.to_string()));
            }
            let decision = if allowed { "allow" } else { "deny" };
            self.emit(
                task_id,
                sid,
                "answer",
                json!({"tool": tool, "decision": decision, "by": "rule", "message": why,
                    "input": clip_value(&asked.input, 600), "call": asked.call}),
            );
            self.note(
                task_id,
                "workroom",
                "permission.rule",
                json!({"session": sid, "tool": tool, "decision": decision, "why": why, "what": asked.what}),
            );
        };
        // The sign-in is looked for before anything is read: a request that names it is refused whatever else holds.
        // With its tools as the settings have them now: a tool taken out since the turn started is not decided as
        // one of the task's (by the rule on other tools) for the rest of the turn; every request is refused instead.
        let grants = self.grants(task_id);
        let work = lock(&live.fence).work_copy().to_path_buf();
        let git_refusal = || {
            let other = !live.shares.is_empty() || !lock(&live.parts).is_empty();
            self.git_look_refusal(Some(ctx.turn_id), Some(&work), other)
        };
        let standing = Standing {
            rules: if asked.names.sign_in_refusal(Some(&work)).is_some() {
                Ok(ctx.rules.clone())
            } else {
                self.agent_in_turn(task_id, live)
                    .map(|agent| agent.rules.stricter(ctx.rules))
                    .map_err(|e| e.text)
            },
            grants: &grants,
            mode: ctx.mode,
            plan_approved: live.plan_approved.load(Ordering::SeqCst),
            read_only: ctx.read_only,
            sandboxed: live.open.is_none(),
            git_refusal: &git_refusal,
            work: Some(&work),
        };
        match decide(&asked, &standing) {
            Gate::Allow(why) => auto(true, &why),
            Gate::Deny(why) => auto(false, &why),
            // The person's choice for this one tool of a service, where nothing stricter holds.
            Gate::Ask if self.allowed_under_tools(&asked.tool, &asked.pending) => {
                auto(true, "allowed under Tools, by a person");
            }
            // A side question asks the person nothing: what would need them is refused.
            Gate::Ask if self.is_side(task_id) => auto(false, SIDE_ASKS_NOTHING),
            Gate::Ask => {
                let asks = self.ask_person(live, ctx, &asked);
                if asks.is_none() {
                    auto(
                        false,
                        "Workroom could not store the request, so it was refused.",
                    );
                }
                return asks;
            }
        }
        None
    }

    /// A request for the person: stored in `permissions`, kept as pending for its answer, shown with an `ask` event,
    /// written as `permission.ask` (by the agent), and noticed. Its id, or none when it could not be stored, and in a
    /// side question, which asks nothing.
    pub(super) fn ask_person(
        &self,
        live: &Arc<Live>,
        ctx: &GateTurn,
        asked: &Asked,
    ) -> Option<i64> {
        if self.is_side(ctx.task_id) {
            return None;
        }
        let (task_id, sid, tool) = (ctx.task_id, ctx.sid, asked.tool.clone());
        let shown = clip_value(&asked.input, asked.shown_max);
        let mut recorded = json!({"session": sid, "tool": tool, "what": asked.what});
        if super::is_cut(&shown) {
            let whole =
                rules::command_of(&tool, &asked.input).unwrap_or_else(|| asked.input.to_string());
            recorded["bytes"] = json!(whole.len());
            recorded["sha256"] = json!(ledger::hex::sha256_hex(&whole));
        }
        // A request of no kind Workroom knows is shown with the name the agent gives it, apart from what it holds.
        let stored = if tool == rules::UNNAMED_TOOL {
            let called = clip(asked.description.as_str().unwrap_or(""), 300);
            json!({"called": called, "input": shown}).to_string()
        } else {
            shown.to_string()
        };
        let perm_id = self
            .db(|c| {
                db::insert(
                    c,
                    "INSERT INTO permissions (session_id, task_id, turn_id, request_id, tool, input, state, asked_ts) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'pending', ?7)",
                    params![sid, task_id, ctx.turn_id, asked.request_id, tool, stored, now()],
                )
            })
            .ok()?;
        if let Some(h) = lock(&live.turn).as_mut() {
            h.pending.insert(perm_id, asked.pending.clone());
            h.held.insert(
                perm_id,
                Arc::new(Held {
                    asked: asked.clone(),
                    rules: ctx.rules.clone(),
                    mode: ctx.mode.to_string(),
                    read_only: ctx.read_only,
                    turn_id: ctx.turn_id,
                }),
            );
        }
        self.emit(
            task_id,
            sid,
            "ask",
            json!({"permission_id": perm_id, "tool": tool, "input": shown, "description": asked.description,
                "question": asked.question, "call": asked.call}),
        );
        recorded["permission"] = json!(perm_id);
        let who = self.agent_actor(task_id);
        self.note(task_id, &who, "permission.ask", recorded);
        self.notice_ask(task_id, perm_id, &tool, &asked.what);
        Some(perm_id)
    }
}

/// A request that waits for the person, with what the gate decided it by: an "always allow" the person gives
/// meanwhile is looked at against it whole ([`Engine::allow_covered`]), not against the start of it that is stored.
pub(super) struct Held {
    asked: Asked,
    rules: agent::rules::Rules,
    mode: String,
    read_only: bool,
    turn_id: i64,
}

impl Engine {
    /// The person allowed something always: the other requests that wait and are covered by it now go ahead, in this
    /// task or (`project`) in every task of its project. An agent often asks for several things at once, and each of
    /// them was asked before the answer: without this the person is asked again for what they just allowed for good.
    ///
    /// Each is decided again by the whole gate ([`decide`]), as if it were asked now. Only what comes out as allowed
    /// is answered; everything else goes on waiting for the person.
    pub(super) fn allow_covered(self: &Arc<Self>, task_id: i64, project: bool) {
        let waiting = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT p.id, p.session_id, p.task_id, p.tool, p.asked_ts FROM permissions p \
                     JOIN tasks t ON t.id = p.task_id WHERE p.state = 'pending' AND (p.task_id = ?1 OR \
                     (?2 AND t.project_id = (SELECT project_id FROM tasks WHERE id = ?1))) ORDER BY p.id",
                    params![task_id, project],
                )
            })
            .unwrap_or_default();
        for p in waiting {
            let (perm_id, sid, of) = (
                p["id"].as_i64().unwrap_or(0),
                p["session_id"].as_i64().unwrap_or(0),
                p["task_id"].as_i64().unwrap_or(0),
            );
            let Some(live) = lock(&self.live).get(&sid).cloned() else {
                continue;
            };
            let Some(held) = lock(&live.turn)
                .as_ref()
                .and_then(|h| h.held.get(&perm_id).cloned())
            else {
                continue;
            };
            // Asked of a tool as it was before a change: what is allowed always is the tool as it is now.
            let (tool, asked_ts) = (&held.asked.tool, p["asked_ts"].as_i64().unwrap_or(0));
            if !matches!(self.tool_changed_since(tool, of, asked_ts), Ok(None)) {
                continue;
            }
            let grants = self.grants(of);
            let work = lock(&live.fence).work_copy().to_path_buf();
            let git_refusal = || {
                let other = !live.shares.is_empty() || !lock(&live.parts).is_empty();
                self.git_look_refusal(Some(held.turn_id), Some(&work), other)
            };
            let standing = Standing {
                rules: self
                    .agent_in_turn(of, &live)
                    .map(|agent| agent.rules.stricter(&held.rules))
                    .map_err(|e| e.text),
                grants: &grants,
                mode: &held.mode,
                plan_approved: live.plan_approved.load(Ordering::SeqCst),
                read_only: held.read_only,
                sandboxed: live.open.is_none(),
                git_refusal: &git_refusal,
                work: Some(&work),
            };
            if let Gate::Allow(why) = decide(&held.asked, &standing) {
                // One the person answers in the same moment is theirs: this answer is then refused, or taken once.
                let _ = self.answer_as(perm_id, &json!({"decision": "allow"}), Some(&why));
            }
        }
    }
}

/// The turn a request is decided in: its session, task and turn, the rules it started with, its mode, and whether it
/// may only read the work.
pub(super) struct GateTurn<'a> {
    pub sid: i64,
    pub task_id: i64,
    pub turn_id: i64,
    pub rules: &'a agent::rules::Rules,
    pub mode: &'a str,
    pub read_only: bool,
}

impl TurnCtx {
    pub(super) fn gate(&self) -> GateTurn<'_> {
        GateTurn {
            sid: self.sid,
            task_id: self.task_id,
            turn_id: self.turn_id,
            rules: &self.rules,
            mode: &self.mode,
            read_only: self.access.read_only(),
        }
    }
}

/// Claude Code's control request `can_use_tool`, as the gate reads it.
pub(super) fn asked_of_claude(request_id: &str, req: &Value) -> Asked {
    let tool = req["tool_name"].as_str().unwrap_or("?").to_string();
    let input = req["input"].clone();
    Asked {
        what: summarize(&tool, &input),
        names: Looked::of_claude(&tool, &input),
        call: req["tool_use_id"].clone(),
        description: req["description"].clone(),
        question: tool == rules::QUESTION_TOOL,
        request_id: request_id.to_string(),
        // A plan is read whole before it is approved; other input shows its start.
        shown_max: if tool == rules::PLAN_TOOL {
            turn::PLAN_SHOWN
        } else {
            6000
        },
        edits_accepted_here: false,
        pending: Pending::Claude {
            request_id: request_id.to_string(),
            input: input.clone(),
        },
        tool,
        input,
    }
}

/// An ACP agent's `session/request_permission` (its JSON-RPC id and params), as the gate reads it.
pub(super) fn asked_of_acp(id: &Value, params: &Value) -> Asked {
    let call = &params["toolCall"];
    let title = call["title"].as_str().unwrap_or("").to_string();
    let input = if call["rawInput"].is_null() {
        json!({"title": title, "locations": call["locations"]})
    } else {
        call["rawInput"].clone()
    };
    Asked {
        tool: rules::acp_tool(call["kind"].as_str()),
        input,
        names: Looked::of_acp(call),
        what: clip(&title, 300),
        call: call["toolCallId"].clone(),
        description: json!(title),
        question: false,
        request_id: id.to_string(),
        shown_max: 6000,
        edits_accepted_here: true,
        pending: Pending::Acp {
            id: id.clone(),
            options: params["options"].as_array().cloned().unwrap_or_default(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing<'a>(
        mode: &'a str,
        read_only: bool,
        rules: Result<agent::rules::Rules, String>,
    ) -> Standing<'a> {
        Standing {
            rules,
            grants: &[],
            mode,
            plan_approved: false,
            read_only,
            sandboxed: true,
            git_refusal: &|| None,
            work: None,
        }
    }

    /// The same request asked by Claude Code and by an ACP agent: a command, an edit, a read.
    fn both(
        claude_tool: &str,
        claude_input: Value,
        acp_kind: &str,
        acp_input: Value,
    ) -> (Asked, Asked) {
        let claude = asked_of_claude(
            "r-1",
            &json!({"subtype": "can_use_tool", "tool_name": claude_tool,
            "input": claude_input, "tool_use_id": "tu-1"}),
        );
        let acp = asked_of_acp(
            &json!(7),
            &json!({"sessionId": "s", "toolCall": {"toolCallId": "c-1", "kind": acp_kind,
            "title": "a step", "rawInput": acp_input}, "options": []}),
        );
        (claude, acp)
    }

    /// Every check before the rules refuses, or lets the rules decide, a request in the same words whichever protocol
    /// asked it: the sign-in, settings that cannot be read, plan mode, a turn that may only read, and the rules.
    #[test]
    fn both_protocols_are_decided_the_same_way() {
        let rules = agent::rules::Rules::default();
        let command = both(
            "Bash",
            json!({"command": "make test"}),
            "execute",
            json!({"command": "make test"}),
        );
        let sign_in = both(
            "Bash",
            json!({"command": "cat /run/workroom-login/credentials.json"}),
            "execute",
            json!({"command": "cat /run/workroom-login/credentials.json"}),
        );
        let edit = both(
            "Write",
            json!({"file_path": "a.txt", "content": "x"}),
            "edit",
            json!({"path": "a.txt"}),
        );
        let read = both(
            "Read",
            json!({"file_path": "a.txt"}),
            "read",
            json!({"path": "a.txt"}),
        );
        let cases: Vec<(&str, &(Asked, Asked), Standing)> = vec![
            (
                "the sign-in",
                &sign_in,
                standing("ask", false, Ok(rules.clone())),
            ),
            (
                "unreadable settings",
                &command,
                standing("ask", false, Err("a broken file".into())),
            ),
            (
                "plan mode",
                &edit,
                standing("plan", false, Ok(rules.clone())),
            ),
            (
                "a turn that only reads",
                &edit,
                standing("ask", true, Ok(rules.clone())),
            ),
            (
                "a turn that only reads, a command",
                &command,
                standing("ask", true, Ok(rules.clone())),
            ),
            (
                "the rules, a command",
                &command,
                standing("ask", false, Ok(rules.clone())),
            ),
            (
                "the rules, an edit",
                &edit,
                standing("ask", false, Ok(rules.clone())),
            ),
            (
                "the rules, a read",
                &read,
                standing("ask", false, Ok(rules.clone())),
            ),
        ];
        for (what, (claude, acp), now) in &cases {
            assert_eq!(
                rules::Kind::of(&claude.tool),
                rules::Kind::of(&acp.tool),
                "{what}: one kind of tool by both names"
            );
            assert_eq!(decide(claude, now), decide(acp, now), "{what}");
        }
        // And what each refused is refused, with the same words.
        let said = |g: Gate| match g {
            Gate::Deny(why) => why,
            other => panic!("{other:?}"),
        };
        assert!(said(decide(&sign_in.1, &cases[0].2)).contains("sign-in"));
        assert!(said(decide(&command.1, &cases[1].2)).contains("a broken file"));
        assert!(said(decide(&edit.1, &cases[2].2)).contains("plan mode"));
        assert!(matches!(decide(&edit.0, &cases[3].2), Gate::Deny(_)));
    }

    const READS: &str = "++++++--- ++++++--- ++++++---";
    const GIT: &str = "??++++--- ++++++--- ---------";
    const NAMED: &str = "?+++++--- --------- ---------";
    const ASKS: &str = "??++++--- --------- ---------";
    const NEVER: &str = "--------- --------- ---------";
    /// What was decided of a line in `command` ([`signs`]) and offered for it on Jan 1 2027, before `CommandLine` was
    /// read: as one line, and split at its spaces into a list of words.
    #[rustfmt::skip]
    const LINES: [(&str, [(&str, &str); 2]); 15] = [
        ("ls", [(READS, "ls"), (READS, "ls")]),
        ("git status", [(GIT, "git status"), (GIT, "git status")]),
        ("npm test", [(NAMED, "npm test"), (NAMED, "npm test")]),
        ("npm test -- a", [(NAMED, "npm test"), (NAMED, "npm test")]),
        ("cd app && npm test", [(NAMED, "npm test"), (READS, "cd app")]),
        ("npm test && rm x", [(ASKS, "npm test, rm x"), (NAMED, "npm test")]),
        ("npm test | tee out", [(ASKS, "npm test, tee out"), (NAMED, "npm test")]),
        ("npm test > out", [(ASKS, ""), (NAMED, "npm test")]),
        ("npm test $X", [(ASKS, ""), (NAMED, "npm test")]),
        ("npm test $(x)", [(ASKS, ""), (NAMED, "npm test")]),
        ("npm test\nrm x", [(ASKS, "npm test, rm x"), (ASKS, "")]),
        ("X=1 npm test", [(ASKS, ""), (ASKS, "")]),
        ("npm testing", [(ASKS, "npm testing"), (ASKS, "npm testing")]),
        ("bash -c \"npm test\"", [(ASKS, ""), (ASKS, "")]),
        ("npm test /run/workroom-login/credentials.json", [(NEVER, "npm test"), (NEVER, "npm test")]),
    ];

    fn acp_run(input: Value) -> Asked {
        both("Bash", json!({}), "execute", input).1
    }

    /// Antigravity CLI's request to run `line`.
    fn agy(line: &str) -> Asked {
        acp_run(json!({"CommandLine": line, "WaitMsBeforeAsync": 5000, "toolSummary": "Look"}))
    }

    fn granted(tool: &str, words: &[&str]) -> Vec<rules::Grant> {
        let grant = |w: &&str| rules::Grant {
            prefix: w.to_string(),
            ..rules::Grant::task(tool)
        };
        words.iter().map(grant).collect()
    }

    /// What is decided of a request, a sign for each case (`?` asks, `+` goes ahead, `-` is refused). Three groups: a
    /// usual turn, one that only reads in a sandbox, one that only reads without. In each, the rule on commands at ask,
    /// allow and deny; for each rule nothing allowed always, "npm test", and every command.
    fn signs(asked: &Asked) -> String {
        let mut out = Vec::new();
        for (read_only, sandboxed) in [(false, true), (true, true), (true, false)] {
            let mut group = String::new();
            for commands in [
                rules::Answer::Ask,
                rules::Answer::Allow,
                rules::Answer::Deny,
            ] {
                for words in [&[][..], &["npm test"], &[""]] {
                    let grants = granted(&asked.tool, words);
                    let rules = rules::Rules {
                        commands,
                        ..Default::default()
                    };
                    let mut now = standing("ask", read_only, Ok(rules));
                    (now.grants, now.sandboxed) = (&grants, sandboxed);
                    group.push(match decide(asked, &now) {
                        Gate::Ask => '?',
                        Gate::Allow(_) => '+',
                        Gate::Deny(_) => '-',
                    });
                }
            }
            out.push(group);
        }
        out.join(" ")
    }

    /// The words offered for "always allow" where nothing is allowed yet, and the commands that would keep asking.
    fn offered(asked: &Asked, rules: rules::Rules) -> (Vec<String>, Vec<String>) {
        let mut request = json!({});
        say_offer(&mut request, &asked.tool, &asked.input, &(vec![], rules));
        let list = |v: &Value| serde_json::from_value(v.clone()).unwrap();
        (list(&request["prefixes"]), list(&request["still_asks"]))
    }

    /// A command as Claude Code, Copilot CLI and Pi ask for it is decided and offered as before.
    #[test]
    fn a_command_not_from_antigravity_is_decided_and_offered_as_before() {
        for (line, [as_line, as_words]) in LINES {
            let words: Vec<&str> = line.split(' ').collect();
            let input = json!({ "command": line });
            let (claude, acp) = both("Bash", input.clone(), "execute", input);
            let shell = acp_run(json!({"command": ["bash", "-lc", line]}));
            let list = acp_run(json!({ "command": words }));
            for (asked, before) in [
                (claude, as_line),
                (acp, as_line),
                (shell, as_line),
                (list, as_words),
            ] {
                let (words, still_asks) = offered(&asked, Default::default());
                let now = (&signs(&asked)[..], &words.join(", ")[..]);
                assert_eq!(now, before, "{:?}", asked.input);
                assert!(still_asks.is_empty(), "{:?}", asked.input);
            }
        }
    }

    /// What is offered on Antigravity CLI's command, once allowed, lets that very line through, and of the other lines
    /// none that `command` does not under `rules.read_commands = ask`. Allowed on Claude Code's request, it lets none.
    #[test]
    fn the_words_offered_on_a_command_line_let_it_through_and_nothing_wider() {
        let strict = rules::Rules {
            read_commands: false,
            ..Default::default()
        };
        let goes = |asked: &Asked, grants: &[rules::Grant], rules: &rules::Rules| {
            let mut now = standing("ask", false, Ok(rules.clone()));
            now.grants = grants;
            matches!(decide(asked, &now), Gate::Allow(_))
        };
        let usual = rules::Rules::default();
        for (line, _) in LINES.into_iter().filter(|l| l.1[0].0 != NEVER) {
            let as_command = |l: &str| acp_run(json!({ "command": l }));
            let (words, still_asks) = offered(&agy(line), usual.clone());
            assert_eq!(
                (words.clone(), still_asks),
                offered(&as_command(line), strict.clone())
            );
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            let given = granted("acp:execute", &words);
            assert_eq!(goes(&agy(line), &given, &usual), !given.is_empty());
            assert!(!goes(&agy(line), &granted("Bash", &words), &usual));
            for (other, _) in LINES {
                assert_eq!(
                    goes(&agy(other), &given, &usual),
                    goes(&as_command(other), &given, &strict),
                    "{words:?}: {other}"
                );
            }
        }
        // A line of several asks for each of its commands, one that only reads too.
        assert_eq!(
            offered(&agy("cd app && npm test"), usual).0,
            ["cd app", "npm test"]
        );
    }

    /// Of Antigravity CLI's commands only those an "always allow" names by its words are decided otherwise than before
    /// `CommandLine` was read, and only in a usual turn whose rule asks.
    #[test]
    fn only_words_allowed_always_let_a_command_line_through() {
        let mut differ = Vec::new();
        for (line, [(as_command, _), _]) in LINES {
            // Every line asked, whatever it was, but the one that names the sign-in.
            let before = if as_command == NEVER { NEVER } else { ASKS };
            let now = signs(&agy(line));
            if now != before {
                assert_eq!(now, NAMED, "{line}");
                differ.push(line);
            }
        }
        assert_eq!(differ, ["npm test", "npm test -- a"]);
    }

    /// The sign-in is looked for in everything an ACP request names, its title and places too, not only its input.
    #[test]
    fn an_acp_request_that_names_the_sign_in_anywhere_is_refused() {
        let asked = asked_of_acp(
            &json!(1),
            &json!({"toolCall": {"kind": "read", "title": "Read workroom-login/credentials.json",
            "locations": [{"path": "/run/workroom-login/credentials.json"}]}}),
        );
        assert!(matches!(
            decide(
                &asked,
                &standing("ask", false, Ok(agent::rules::Rules::default()))
            ),
            Gate::Deny(_)
        ));
    }

    #[test]
    fn read_only_sandbox_rules_and_git_check() {
        let cmd =
            |c: &str| asked_of_claude("1", &json!({"tool_name": "Bash", "input": {"command": c}}));
        let (git_cmd, var_cmd) = (cmd("git status --short"), cmd("git log -- $f"));
        let ask = agent::rules::Rules::default();
        let with = |commands, read_commands| agent::rules::Rules {
            commands,
            read_commands,
            ..ask.clone()
        };
        let run =
            |a: &Asked, r: agent::rules::Rules, sandboxed: bool, repo: bool, panic_repo: bool| {
                let mut st = standing("ask", true, Ok(r));
                st.sandboxed = sandboxed;
                let f = || {
                    if panic_repo {
                        panic!("repo checked")
                    } else {
                        repo.then_some(git_look::NO_GIT_REPO)
                    }
                };
                st.git_refusal = &f;
                decide(a, &st)
            };
        assert!(matches!(
            run(&git_cmd, ask.clone(), true, false, false),
            Gate::Allow(_)
        ));
        assert!(matches!(
            run(&git_cmd, ask.clone(), true, true, false),
            Gate::Deny(_)
        ));
        assert_eq!(
            run(
                &git_cmd,
                with(rules::Answer::Ask, false),
                true,
                false,
                false
            ),
            Gate::Ask
        );
        assert!(matches!(
            run(&git_cmd, with(rules::Answer::Ask, false), true, true, false),
            Gate::Deny(_)
        ));
        assert!(matches!(
            run(
                &git_cmd,
                with(rules::Answer::Allow, true),
                true,
                false,
                true
            ),
            Gate::Allow(_)
        ));
        assert!(matches!(
            run(
                &var_cmd,
                with(rules::Answer::Allow, true),
                true,
                false,
                true
            ),
            Gate::Deny(_)
        ));
        assert!(matches!(
            run(&git_cmd, with(rules::Answer::Deny, true), true, false, true),
            Gate::Deny(_)
        ));
        assert!(matches!(
            run(&git_cmd, ask, false, false, true),
            Gate::Deny(_)
        ));
    }

    /// A request as Antigravity CLI sent one on Dec 20: an edit of a file of the work copy whose text to replace
    /// mentions a sign-in's name. A file tool is looked at by its paths, so it goes to the rules like any edit; Claude
    /// Code's edit and write with such text too. A command that names it is still refused by its whole text.
    #[test]
    fn an_edit_whose_text_mentions_a_sign_in_is_not_refused_for_it() {
        let rules = agent::rules::Rules::default();
        let now = standing("ask", false, Ok(rules));
        let text = "the sign-in file, such as ~/.copilot/config.json, \
                    ~/.gemini/antigravity-cli/antigravity-oauth-token or /run/workroom-login/credentials.json";
        let table = "/w/s20/work/crates/workroom/src/settings/table.rs";
        let agy = asked_of_acp(
            &json!(3),
            &json!({"toolCall": {"toolCallId": "call_1", "name": "edit_file", "kind": "edit",
                "title": "File crates/workroom/src/settings/table.rs",
                "locations": [{"path": table}],
                "args": {"Path": table, "Target": text, "Replacement": "x"},
                "rawInput": {"Path": table, "Target": text, "Replacement": "x"},
                "content": [{"type": "diff", "path": table, "oldText": text, "newText": "x"}]}}),
        );
        let many = asked_of_acp(
            &json!(4),
            &json!({"toolCall": {"toolCallId": "call_2", "kind": "edit", "title": "File a.rs",
                "args": {"Path": "/w/a.rs", "Edits": [{"Target": text, "Replacement": text}]}}}),
        );
        let (claude_edit, _) = both(
            "Edit",
            json!({"file_path": table, "old_string": text, "new_string": "x"}),
            "edit",
            json!({}),
        );
        let (claude_write, _) = both(
            "Write",
            json!({"file_path": "/w/docs/agents.md", "content": text}),
            "edit",
            json!({}),
        );
        for asked in [&agy, &many, &claude_edit, &claude_write] {
            assert_eq!(decide(asked, &now), Gate::Ask, "{:?}", asked.names);
        }
        let command = both(
            "Bash",
            json!({"command": format!("echo '{text}'")}),
            "execute",
            json!({"CommandLine": format!("echo '{text}'")}),
        );
        for asked in [&command.0, &command.1] {
            assert!(matches!(decide(asked, &now), Gate::Deny(why) if why.contains("sign-in")));
        }
    }

    /// A file tool that names a sign-in by its path is still refused, however the path is written and wherever the
    /// program puts it: its places, a diff, its input (`Path`, `file_path`, a move's `destination`), its title. A
    /// file request whose paths cannot be found is looked at whole, and one whose path cannot be followed is refused.
    #[test]
    fn a_file_tool_at_a_sign_in_is_refused_however_it_names_it() {
        let now = standing("ask", false, Ok(agent::rules::Rules::default()));
        let refused = |asked: &Asked| match decide(asked, &now) {
            Gate::Deny(why) => why,
            other => panic!("{:?}: {other:?}", asked.names),
        };
        let acp = |call: Value| asked_of_acp(&json!(1), &json!({"toolCall": call}));
        let agy_read = acp(json!({"kind": "read", "title": "File secrets",
            "args": {"Path": "/w/home/.gemini/antigravity-cli/../antigravity-cli/antigravity-oauth-token"}}));
        let doubled = acp(json!({"kind": "read", "title": "Read",
            "locations": [{"path": "/w/home/.copilot//config.json"}]}));
        let address = acp(json!({"kind": "read", "title": "Read",
            "locations": [{"path": "file:///run/workroom%2Dlogin/credentials.json"}]}));
        let diff = acp(json!({"kind": "edit", "title": "Edit",
            "content": [{"type": "diff", "path": "/w/home/.copilot/./config.json", "newText": "{}"}]}));
        let moved = acp(json!({"kind": "move", "title": "Move",
            "rawInput": {"source": "/w/a.txt", "destination": "/w/home/.copilot/plugins/../config.json"}}));
        let titled = acp(
            json!({"kind": "delete", "title": "Delete .copilot/config.json",
            "locations": [{"path": "/w/home/x"}]}),
        );
        let unread = acp(json!({"kind": "edit", "title": "Edit",
            "rawInput": {"what": "/run/workroom-login/credentials.json"}}));
        let claude = asked_of_claude(
            "r",
            &json!({"tool_name": "Read",
            "input": {"file_path": "/x/login/s1/./.credentials.json"}}),
        );
        for asked in [
            &agy_read, &doubled, &address, &diff, &moved, &titled, &unread, &claude,
        ] {
            assert!(refused(asked).contains("sign-in file"), "{:?}", asked.names);
        }
        let through_proc = acp(json!({"kind": "read", "title": "Read",
            "locations": [{"path": "/proc/self/root/etc/hostname"}]}));
        assert!(refused(&through_proc).contains("could not tell where the path"));
    }

    /// A link the agent made in its work copy to the sign-in is followed: a file tool given the link's name, from the
    /// work copy or by its full path, is refused, and the file beside it is not.
    #[test]
    fn a_link_in_the_work_copy_to_the_sign_in_is_followed() {
        let work = testdir::TestDir::new("gate", "link");
        std::os::unix::fs::symlink(
            "/run/workroom-login/credentials.json",
            work.join("notes.txt"),
        )
        .unwrap();
        std::fs::write(work.join("plain.txt"), "x").unwrap();
        let mut now = standing("ask", false, Ok(agent::rules::Rules::default()));
        now.work = Some(work.path());
        let read = |path: String| {
            asked_of_acp(
                &json!(1),
                &json!({"toolCall": {"kind": "read", "title": "File", "args": {"Path": path}}}),
            )
        };
        let full = work.join("notes.txt").to_string_lossy().into_owned();
        for path in ["notes.txt".to_string(), "./notes.txt".to_string(), full] {
            assert!(
                matches!(decide(&read(path.clone()), &now), Gate::Deny(why) if why.contains("sign-in")),
                "{path}"
            );
        }
        assert!(
            !matches!(decide(&read("plain.txt".into()), &now), Gate::Deny(why) if why.contains("sign-in"))
        );
    }

    /// Accept-edits: an ACP agent's edit the rules would ask about is allowed here, as Claude Code's own mode allows
    /// it in the program; a Claude Code request that still reaches the gate is asked, never allowed by the gate. An
    /// edit the rules refuse is refused for both.
    #[test]
    fn accept_edits_allows_an_acp_edit_and_leaves_claude_codes_to_the_program() {
        let (claude, acp) = both(
            "Write",
            json!({"file_path": "/elsewhere/a.txt"}),
            "edit",
            json!({"path": "a.txt"}),
        );
        let rules = agent::rules::Rules::default();
        let now = standing("accept-edits", false, Ok(rules.clone()));
        assert_eq!(
            decide(&acp, &now),
            Gate::Allow("the task accepts edits without asking".into())
        );
        assert_eq!(decide(&claude, &now), Gate::Ask);
        let denying = agent::rules::Rules {
            edits: agent::rules::Answer::Deny,
            ..rules
        };
        let now = standing("accept-edits", false, Ok(denying));
        assert!(matches!(decide(&acp, &now), Gate::Deny(_)));
        assert!(matches!(decide(&claude, &now), Gate::Deny(_)));
    }
}
