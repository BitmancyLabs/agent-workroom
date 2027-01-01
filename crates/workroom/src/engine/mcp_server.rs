//! Workroom's own MCP server (`/.workroom/mcp`), answered directly by the session's proxy.
//!
//! Each sandboxed session that needs any Workroom tool connects to `http://127.0.0.1:8081/.workroom/mcp` over the
//! fence's relay socket. The proxy hands those requests straight to [`Engine::mcp_answer`] without forwarding them
//! anywhere, so the caller is always the session and running turn Workroom bound to that connection.
//!
//! This module owns only the streamable-HTTP JSON-RPC framing, tool listing, `initialize` instructions, and dispatch
//! to each feature module:
//! - `messages`: `list_peers`, `send_message`, `read_messages`
//! - `session_reading`: `list_sessions`, `read_session`, `search_sessions`
//! - `asking`: `ask_user` (agents with no question tool of its own)
//! - `proposals`: `propose_task`
//! - `shares`: `ask_for_folder`
//! - `suggestions`: `suggest_note` and `suggest_skill` (a named agent), `agent_notes` (one that may suggest for others),
//!   `read_skill` (one that has skills, or may suggest for others)
//! - `pull_text`: `pull_request_text` (a task whose finished work goes online)
//! - `leads`: `project_status`, `task_summary`, `start_task`, `restart_task`, `send_back_task`, `end_task` (a project's
//!   coordinator)
//! - `memory`: `memory_list`, `memory_read`, `memory_write`, `memory_delete` (a project's memory)
//! - `project_files`: `project_files`, `project_file_read`, `project_file_save` (a project's files)
//! - `update_waits`: `bring_in_newest` (the project's newest version, into the task when the turn ends)
//! - `check_fix`: `run_check` (the project's check, its quick check (`quick_check`), or a command of the agent's, in
//!   the check's sandbox)
//! - `web`: `read_web_page` (every agent), `web_search` (agents with no working search of their own)
//! - `office_files`: `make_word_file`, `make_excel_file` (every agent)
//! - `office_read`: `read_office_file` (every agent)
//! - `wait_for`: `wait_for` (what a slow call started: a run's result, another agent's answer), and which tools say
//!   that they change nothing
//!
//! The tools of a service the person added are answered on a path of their own, `/.workroom/mcp/ID` (`services/`): a
//! server of their own to the agent, so that nothing a service names can pass for one of these.
//!
//! Each request has a thread of its own, here and in the proxy, so no call waits for another in Workroom. What makes
//! one wait is the agent program, which may keep a call back while another is open (`wait_for.rs`): so a tool that may
//! take long comes back early.

use super::allowed::Called;
use super::*;
use proxy::{LocalAnswer, LocalRequest};

/// The MCP protocol versions this server speaks, newest first.
const PROTOCOLS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

const ASK_INSTRUCTIONS: &str =
    "ask_user asks the person a question, with the answers to pick from when there are \
any, and gives you their answer. Ask only what you need to go on.";

const PROPOSE_INSTRUCTIONS: &str =
    "propose_task proposes a follow-up task to the person, who starts it or \
dismisses it; nothing starts by itself.";

/// An answer for the agent, as a tool's result.
pub(super) fn said(text: String, error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": error})
}

fn rpc_result(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn answer_json(status: u16, v: &Value) -> LocalAnswer {
    LocalAnswer {
        status,
        content_type: "application/json".into(),
        body: v.to_string().into_bytes(),
        sent: proxy::Sent::default(),
    }
}

/// The server's `initialize` instructions, assembled from the tool groups this task's agent has.
fn instructions_for(
    messaging: bool,
    reading: bool,
    asks: bool,
    lead: bool,
    memory: bool,
) -> String {
    let mut out = Vec::new();
    if messaging {
        out.push(messages::INSTRUCTIONS);
    }
    if reading {
        out.push(session_reading::INSTRUCTIONS);
    }
    if asks {
        out.push(ASK_INSTRUCTIONS);
    }
    if lead {
        out.push(leads::INSTRUCTIONS);
    }
    // The project's memory and its files come together: an agent of a project, on Workroom's server.
    if memory {
        out.push(memory::INSTRUCTIONS);
        out.push(project_files::INSTRUCTIONS);
    }
    out.push(PROPOSE_INSTRUCTIONS);
    out.push(shares::SHARE_INSTRUCTIONS);
    out.push(office_read::INSTRUCTIONS);
    out.push(office_files::INSTRUCTIONS);
    out.join(" ")
}

/// Which of Workroom's tools the agent of a task is given. A tool is handed out here and nowhere else, so what the
/// Tools page says of them (`abilities.rs`) is tested against [`Given::tools`]. A new kind of tool is a new field.
pub(super) struct Given {
    /// The message tools, and whether it may send.
    pub messages: Option<bool>,
    /// A message of it may go to another project, by the person's yes to each.
    pub across: bool,
    pub reads: bool,
    pub asks: bool,
    /// What every agent with the server has: `propose_task`, `ask_for_folder`, `read_office_file`, `make_word_file`,
    /// `make_excel_file`.
    pub server: bool,
    /// The project's base, and whether it is a plain folder.
    pub newest: Option<(String, bool)>,
    /// It coordinates a project, and whether it may start tasks itself.
    pub leads: Option<bool>,
    pub memory: bool,
    pub files: bool,
    /// Its project, when that has a check, a quick check or both.
    pub check: Option<Value>,
    /// The time a command it runs with that check may take, none for as long as it needs.
    pub check_time: Option<Duration>,
    pub web: Option<web::WebTools>,
    /// Whose notes and skills it may suggest a change of: a named agent the person has not set to suggest nothing.
    pub suggests: Option<suggestions::May>,
    /// Whose skills it may read, where there are any for it.
    pub skills: Option<suggestions::May>,
    /// Its work goes online: it may draft what the pull request says, by this template of the repository's.
    pub pull_text: Option<String>,
    /// It has tools of a service, whose calls may take long.
    pub services: bool,
    /// The longest it may wait in one call, in seconds.
    pub wait_most: i64,
}

impl Given {
    /// The tools, as `tools/list` gives them.
    pub fn tools(&self) -> Vec<Value> {
        let mut l = Vec::new();
        if let Some(send) = self.messages {
            if let Value::Array(tools) = messages::message_tools(send, self.wait_most, self.across)
            {
                l.extend(tools);
            }
        }
        if self.reads {
            l.extend(session_reading::tools());
        }
        if self.asks {
            l.push(asking::ask_tool());
        }
        if self.server {
            l.push(proposals::propose_tool());
            l.push(shares::share_tool());
            l.push(office_read::tool());
            l.extend(office_files::tools());
        }
        if let Some((base, kept)) = &self.newest {
            l.push(update_waits::newest_tool(base, *kept));
        }
        if let Some(may_make) = self.leads {
            l.extend(leads::lead_tools(may_make));
        }
        if self.memory {
            l.extend(memory::memory_tools());
        }
        if self.files {
            l.extend(project_files::file_tools());
        }
        if let Some(project) = &self.check {
            l.push(check_fix::check_tool(project, self.check_time));
        }
        if let Some(web) = &self.web {
            l.extend(web.list());
        }
        if let Some(may) = self.suggests {
            l.extend(suggestions::tools(may));
        }
        if let Some(may) = self.skills {
            l.push(suggestions::read_tool(may));
        }
        if let Some(template) = &self.pull_text {
            l.push(pull_text::tool(template));
        }
        let sends = self.messages == Some(true);
        let runs = self.check.is_some();
        if runs || sends || self.services {
            l.push(wait_for::wait_tool(
                runs,
                sends,
                self.services,
                self.wait_most,
            ));
        }
        l.iter_mut().for_each(wait_for::mark);
        l
    }
}

impl Engine {
    /// Is the agent at work on this task given Workroom's own server: its message tools, session reading,
    /// `ask_user` (an agent with no question tool of its own, `asking.rs`), the web tools (`web.rs`),
    /// or a project coordinator's tools?
    /// With it come `propose_task` and `ask_for_folder` (`shares.rs`). Every agent reads web pages through it, so
    /// every one has it; only a task whose agent cannot be read from the settings may have none. A side question has
    /// none: it reads the task's files and answers (`aside.rs`).
    pub(super) fn workroom_server_for(&self, task_id: i64) -> bool {
        !self.is_side(task_id)
            && (self.messaging_for(task_id)
                || self.asks_here(task_id)
                || self.reading_for(task_id)
                || self.is_lead(task_id)
                || self.check_tool_for(task_id)
                || self.web_for(task_id).is_some())
    }

    /// What answers the proxy's own path for one session: Workroom's own MCP tools, as that session's agent.
    pub(super) fn workroom_local(&self, sid: i64) -> proxy::Local {
        let me = self.me.get().cloned().unwrap_or_default();
        Arc::new(move |req: LocalRequest| match me.upgrade() {
            Some(engine) => engine.mcp_answer(sid, req),
            None => answer_json(503, &json!({"error": "Workroom is stopping"})),
        })
    }

    /// One request of the MCP client in the sandbox (streamable HTTP, JSON answers only).
    fn mcp_answer(self: &Arc<Self>, sid: i64, req: LocalRequest) -> LocalAnswer {
        let path = req.path.split('?').next().unwrap_or("");
        let service = path.strip_prefix("/.workroom/mcp/");
        if path != "/.workroom/mcp" && service.is_none() {
            return answer_json(404, &json!({"error": "not here"}));
        }
        if req.method != "POST" {
            // No stream of the server's own, and no session to end.
            return answer_json(405, &json!({"error": "only POST is taken here"}));
        }
        let Ok(msg) = serde_json::from_slice::<Value>(&req.body) else {
            return answer_json(400, &rpc_error(&Value::Null, -32700, "not JSON"));
        };
        if !msg.is_object() {
            return answer_json(
                400,
                &rpc_error(&Value::Null, -32600, "one request at a time"),
            );
        }
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let method = msg["method"].as_str().unwrap_or("");
        // A notification, or an answer to a request this server never makes: taken, nothing to say.
        if msg.get("id").is_none() || msg.get("method").is_none() {
            return LocalAnswer {
                status: 202,
                content_type: String::new(),
                body: Vec::new(),
                sent: proxy::Sent::default(),
            };
        }
        let asked = msg["params"]["protocolVersion"].as_str().unwrap_or("");
        let version = PROTOCOLS
            .iter()
            .find(|v| **v == asked)
            .unwrap_or(&PROTOCOLS[0]);
        if let Some(service) = service {
            let answer = self.service_answer(sid, service, method, &msg["params"], &req.caller);
            return match answer {
                None => answer_json(404, &json!({"error": "not here"})),
                Some(Err((code, why))) => answer_json(200, &rpc_error(&id, code, why)),
                Some(Ok(mut result)) => {
                    if method == "initialize" {
                        result["protocolVersion"] = json!(version);
                    }
                    answer_json(200, &rpc_result(&id, result))
                }
            };
        }
        let mut then = proxy::Sent::default();
        let result = match method {
            "initialize" => {
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "workroom", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": self.instructions(self.task_of_session(sid)),
                })
            }
            "ping" => json!({}),
            "tools/list" => self.mcp_tools(sid),
            "tools/call" => {
                let name = msg["params"]["name"].as_str().unwrap_or("");
                let args = &msg["params"]["arguments"];
                let (value, sent) = self.mcp_call(sid, name, args, req.caller);
                then = sent;
                value
            }
            _ => return answer_json(200, &rpc_error(&id, -32601, "no such method")),
        };
        let mut answer = answer_json(200, &rpc_result(&id, result));
        answer.sent = then;
        answer
    }

    /// The tools exposed to a session's agent on `tools/list`.
    fn mcp_tools(&self, sid: i64) -> Value {
        let task_id = self.task_of_session(sid);
        let server = self.workroom_server_for(task_id);
        let given = Given {
            messages: self.messaging_for(task_id).then(|| self.may(task_id).0),
            across: self.may_ask_across(task_id),
            reads: self.reading_for(task_id),
            asks: self.asks_here(task_id),
            server,
            newest: server.then(|| self.newest_for(task_id)).flatten(),
            leads: self.lead_project(task_id).map(|p| leads::may_make(&p)),
            memory: self.memory_for(task_id),
            files: self.files_for(task_id),
            check: self.checked_project(task_id),
            check_time: self.command_limit(),
            web: self.web_for(task_id),
            suggests: self.may_suggest_for(task_id),
            skills: self.may_read_skills(task_id),
            pull_text: self.pull_text_for(task_id),
            services: self.has_services(sid),
            wait_most: self.wait_most(task_id),
        };
        json!({"tools": self.tools_for_attempt(task_id, given.tools())})
    }

    /// The answer to a call of `run_check` ([`Engine::check_call`]).
    fn run_check_said(
        self: &Arc<Self>,
        sid: i64,
        task_id: i64,
        args: &Value,
        caller: &proxy::Caller,
    ) -> Value {
        let ran = self.running_turn(sid).and_then(|turn_id| {
            let called = Called {
                sid,
                task_id,
                turn_id,
                caller,
            };
            self.check_call(&called, args)
        });
        match ran {
            // How it ended, for a client that acts on it (`run-check`'s exit code) and not on the words. In `_meta`, not
            // `structuredContent`, which some MCP clients show the model in place of the text.
            Ok((text, state, run)) => {
                let mut v = said(text, false);
                v["_meta"] = json!({ "workroom/state": state, "workroom/run": run });
                v
            }
            Err(e) => said(e.text, true),
        }
    }

    /// Dispatch a single `tools/call` to the owning feature module.
    fn mcp_call(
        self: &Arc<Self>,
        sid: i64,
        name: &str,
        args: &Value,
        caller: proxy::Caller,
    ) -> (Value, proxy::Sent) {
        // Which person an agent works for is Workroom's to say.
        if !args[people::FIELD].is_null() {
            let why = "person_id cannot be given: Workroom keeps by itself for whom you work. Call the tool without it.";
            return (said(why.to_string(), true), proxy::Sent::default());
        }
        let task_id = self.task_of_session(sid);
        if let Err(e) = self.call_for_attempts(task_id, name, args) {
            return (said(e.text, true), proxy::Sent::default());
        }
        match name {
            "ask_user" => {
                let asked = self
                    .running_turn(sid)
                    .and_then(|turn_id| self.ask_user(sid, task_id, turn_id, &caller, args));
                match asked {
                    Ok((text, answered)) => {
                        let sent = if answered {
                            let engine = Arc::clone(self);
                            proxy::Sent::then(move |written| engine.answer_sent(task_id, written))
                        } else {
                            proxy::Sent::default()
                        };
                        (said(text, false), sent)
                    }
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "list_sessions" | "read_session" | "search_sessions" => {
                let read = self
                    .running_turn(sid)
                    .and_then(|turn_id| self.reading_call(task_id, turn_id, name, args));
                match read {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "project_status" | "task_summary" | "start_task" | "restart_task"
            | "send_back_task" | "end_task" => {
                let done = self
                    .running_turn(sid)
                    .and_then(|turn_id| self.lead_call(task_id, turn_id, name, args));
                match done {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "memory_list" | "memory_read" | "memory_write" | "memory_delete" => {
                let done = self
                    .running_turn(sid)
                    .and_then(|turn_id| self.memory_call(task_id, turn_id, name, args));
                match done {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "project_files" | "project_file_read" | "project_file_save" => {
                let done = self
                    .running_turn(sid)
                    .and_then(|turn_id| self.files_call(task_id, turn_id, name, args));
                match done {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "read_office_file" => {
                let read = self
                    .running_turn(sid)
                    .and_then(|_| self.office_read_call(sid, args));
                match read {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "run_check" => (
                self.run_check_said(sid, task_id, args, &caller),
                proxy::Sent::default(),
            ),
            "web_search" | "read_web_page" | "make_word_file" | "make_excel_file" => {
                let done = self.running_turn(sid).and_then(|turn_id| {
                    let called = Called {
                        sid,
                        task_id,
                        turn_id,
                        caller: &caller,
                    };
                    match name {
                        "make_word_file" | "make_excel_file" => {
                            self.office_call(&called, name, args)
                        }
                        _ => self.web_call(&called, name, args),
                    }
                });
                match done {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "wait_for" => {
                let waited = self
                    .running_turn(sid)
                    .and_then(|turn_id| self.wait_for((sid, task_id), turn_id, args, caller));
                match waited {
                    Ok(w) => {
                        let mut v = w.result.unwrap_or_else(|| said(w.text, false));
                        if let Some((run, state)) = w.run {
                            v["_meta"] = json!({ "workroom/state": state, "workroom/run": run });
                        }
                        (v, w.sent)
                    }
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "bring_in_newest" => {
                let kept = self
                    .running_turn(sid)
                    .and_then(|_| self.bring_in_newest(task_id));
                match kept {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "ask_for_folder" => {
                let asked = self
                    .running_turn(sid)
                    .and_then(|turn_id| self.ask_for_folder(task_id, turn_id, args));
                match asked {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "suggest_note" | "suggest_skill" | "agent_notes" | "read_skill" => {
                let done = self
                    .running_turn(sid)
                    .and_then(|turn_id| self.suggestions_call(task_id, turn_id, name, args));
                match done {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "pull_request_text" => {
                let kept = self
                    .running_turn(sid)
                    .and_then(|turn_id| self.pull_text_call(task_id, turn_id, args));
                match kept {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            "propose_task" => {
                let proposed = if self.workroom_server_for(task_id) {
                    self.running_turn(sid)
                        .and_then(|turn_id| self.propose_task(task_id, turn_id, args))
                } else {
                    Err(no(404, "there is no tool \"propose_task\" here"))
                };
                match proposed {
                    Ok(text) => (said(text, false), proxy::Sent::default()),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
            _ => {
                let done = self
                    .running_turn(sid)
                    .and_then(|turn_id| self.messages_call(task_id, turn_id, name, args, caller));
                match done {
                    Ok((text, sent)) => (said(text, false), sent),
                    Err(e) => (said(e.text, true), proxy::Sent::default()),
                }
            }
        }
    }

    /// The turn running in a session; refused when none runs: tools are called in a turn.
    pub(super) fn running_turn(&self, sid: i64) -> R<i64> {
        let turn = self.db(|c| {
            db::one(
                c,
                "SELECT id FROM turns WHERE session_id = ?1 AND state = 'running' ORDER BY id DESC LIMIT 1",
                params![sid],
            )
        })?;
        turn.and_then(|t| t["id"].as_i64())
            .ok_or_else(|| no(409, "no turn of yours is running"))
    }

    /// The task a session is of (0 when it cannot be read).
    pub(super) fn task_of_session(&self, sid: i64) -> i64 {
        self.row("sessions", sid)
            .map(|s| s["task_id"].as_i64().unwrap_or(0))
            .unwrap_or(0)
    }

    /// What the server says of itself at `initialize`, for the tools this task's agent has.
    fn instructions(&self, task_id: i64) -> String {
        let mut said = instructions_for(
            self.messaging_for(task_id),
            self.reading_for(task_id),
            self.asks_here(task_id),
            self.lead_project(task_id).is_some(),
            self.memory_for(task_id),
        );
        if let Some(p) = self.checked_project(task_id) {
            said.push(' ');
            said.push_str(&check_fix::check_instructions(&p));
        }
        if let Some(web) = self.web_for(task_id) {
            said.push(' ');
            said.push_str(&web.note());
        }
        if self.pull_text_for(task_id).is_some() {
            said.push(' ');
            said.push_str(pull_text::INSTRUCTIONS);
        }
        said.push_str(&self.not_given_words(task_id));
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_include_only_enabled_tool_groups_including_coordinator() {
        let plain = instructions_for(true, false, false, false, false);
        assert!(plain.contains("list_peers"));
        assert!(!plain.contains("read_session"));
        assert!(!plain.contains("ask_user"));
        assert!(!plain.contains("project_status"));
        assert!(plain.contains("propose_task"));
        assert!(plain.contains("ask_for_folder"));
        assert!(plain.contains("make_excel_file"));
        assert!(!plain.contains("memory_write"));
        assert!(!plain.contains("project_file_save"));
        assert!(instructions_for(true, false, false, false, true).contains("memory_write"));
        assert!(instructions_for(true, false, false, false, true).contains("project_file_save"));

        let lead = instructions_for(true, false, true, true, false);
        assert!(lead.contains("project_status"));
        assert!(lead.contains("task_summary"));
        assert!(lead.contains("start_task"));
        assert!(lead.contains("ask_user"));
        assert!(!lead.contains("read_session"));
    }

    #[test]
    fn said_sets_text_content_and_error_flag() {
        let ok = said("done".into(), false);
        assert_eq!(ok["isError"], false);
        assert_eq!(ok["content"][0]["text"], "done");
        let err = said("nope".into(), true);
        assert_eq!(err["isError"], true);
        assert_eq!(err["content"][0]["text"], "nope");
    }
}
