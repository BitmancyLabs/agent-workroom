//! `workroom chat-agent`: Model only, the bare model behind a small ACP shim. Workroom starts this program in the
//! session's sandbox as it starts any ACP agent, and it speaks the Agent Client Protocol (version 1) on its standard
//! input and output: each prompt is added to the conversation, the whole conversation is sent to the account's model
//! server, and the answer comes back as it is written. Over the OpenAI chat API it gives the model tools (`tools.rs`):
//! it reads, searches and changes the work copy's files and runs commands there, in the sandbox, asking Workroom
//! before a change or a command as every ACP agent does; and it has the task's own tools, Workroom's among them, from
//! the tool servers it is told of (`servers.rs`). A model server that does not take tools (llama.cpp started
//! without `--jinja`, say), and one that speaks only Anthropic's Messages API, gets the conversation alone, and the
//! answer's thinking says so once.
//!
//! The server is reached through the sandbox's bridge (`http://127.0.0.1:8080`), in plain HTTP; for an account with a
//! key the proxy adds the key outside. It is asked in the OpenAI chat API (`POST /v1/chat/completions`), which
//! llama.cpp, vLLM, Ollama, LM Studio and most gateways speak; a server that has no such path (404 or 405) is asked in
//! Anthropic's Messages API (`POST /v1/messages`) instead, and the conversation keeps to the one that answered.
//!
//! A conversation is kept in the agent's own folder (`HOME`, the session's login folder) as one JSON file, so a
//! later turn, which starts this program again, picks it up with `session/load`. When the account says how many
//! tokens its model takes (`context_tokens`), the oldest messages are left out of a request that would not fit, and
//! the answer's thinking says so; they stay in the file.
//!
//! An account with a key for a provider that speaks the OpenAI chat API at a path of its own (Google's Gemini at
//! `/v1beta/openai/chat/completions`, OpenRouter at `/api/v1/chat/completions`) is told that path
//! ([`PATH_VAR`]): it is asked there, in that API only. The key itself is never here; the proxy adds it outside.
//!
//! The parts: `workroom.rs` speaks with Workroom; `turn.rs` answers a prompt, one request (`ask.rs`) and its tools after
//! the other; `api.rs` knows the two APIs and `http.rs` carries them; `chat.rs` keeps the conversation.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod api;
mod ask;
mod chat;
mod http;
mod servers;
mod tools;
mod turn;
mod workroom;

use api::Style;
use chat::Chat;
use servers::Servers;
use workroom::Workroom;

/// The key of a `usage_update`'s `_meta` under which this program says what one request to its model used, in the names
/// of Claude Code's `usage`.
pub const ASK_USED: &str = "workroom/ask-used";

/// The server's address as the sandbox reaches it.
const BASE_VAR: &str = "WORKROOM_CHAT_BASE_URL";
/// The model the account names.
const MODEL_VAR: &str = "WORKROOM_CHAT_MODEL";
/// The most tokens the model takes, when the account says (`context_tokens`).
const CONTEXT_VAR: &str = "WORKROOM_CHAT_CONTEXT";
/// The path of the OpenAI chat API, when the account's provider has one of its own.
const PATH_VAR: &str = "WORKROOM_CHAT_PATH";
/// The folder in `HOME` where conversations are kept.
const CHATS: &str = ".workroom-chat";
/// The ACP version spoken.
const PROTOCOL_VERSION: i64 = 1;

/// The variables the program is started with for `server`, reached at `bridge` in the sandbox.
pub fn env_for(server: &agent::server::ModelServer, bridge: &str) -> Vec<(&'static str, String)> {
    let mut out = vec![
        (BASE_VAR, bridge.to_string()),
        (MODEL_VAR, server.model.clone()),
    ];
    if let Some(n) = server.context_tokens {
        out.push((CONTEXT_VAR, n.to_string()));
    }
    if let Some(api) = server.api().filter(|a| !a.chat_path.is_empty()) {
        out.push((PATH_VAR, api.chat_path.to_string()));
    }
    out
}

/// The settings it was started with.
struct Setup {
    base: (String, u16),
    /// The OpenAI chat API's path, when the provider has one of its own: then it is the only API asked.
    chat_path: Option<String>,
    model: String,
    context: Option<u64>,
    dir: PathBuf,
}

impl Setup {
    /// The path the server is asked at in `style`.
    fn path_of(&self, style: Style) -> String {
        match (style, &self.chat_path) {
            (Style::OpenAi, Some(own)) => own.clone(),
            _ => style.path().to_string(),
        }
    }
}

pub fn main(_args: &[String]) -> ExitCode {
    let setup = match setup_of(&|n| std::env::var(n).ok()) {
        Ok(s) => s,
        Err(why) => {
            eprintln!("workroom chat-agent: {why}");
            return ExitCode::from(2);
        }
    };
    let workroom = Workroom::listen();
    let mut agent = Agent {
        setup,
        servers: Servers::default(),
    };
    while let Some(line) = workroom.next() {
        if let Ok(message) = serde_json::from_str::<Value>(&line) {
            agent.take(&message, &workroom);
        }
    }
    ExitCode::SUCCESS
}

/// A refusal of a request, as JSON-RPC says it: its code and its words.
type Refused = (i64, String);

const NO_SUCH_METHOD: i64 = -32601;
const INTERNAL: i64 = -32603;
const NOT_FOUND: i64 = -32002;

struct Agent {
    setup: Setup,
    /// The tool servers of the conversation that is open: Workroom opens one for each start of this program.
    servers: Servers,
}

impl Agent {
    /// One message from Workroom, answered when it is a request (it has an id).
    fn take(&mut self, message: &Value, workroom: &Workroom) {
        let params = &message["params"];
        let answer = match message["method"].as_str().unwrap_or("") {
            "initialize" => Ok(about_this_program()),
            "session/new" => self.new_session(params),
            "session/load" => self.load_session(params, workroom),
            "session/prompt" => self.prompt(params, workroom),
            "session/cancel" | "" => return, // nothing runs that it could cancel; an answer to nothing asked
            _ if message["id"].is_null() => return,
            _ => Err((NO_SUCH_METHOD, "Model only does not offer this".into())),
        };
        match answer {
            Ok(result) => workroom.answer(&message["id"], result),
            Err((code, why)) => workroom.refuse(&message["id"], code, &why),
        }
    }

    fn new_session(&mut self, params: &Value) -> Result<Value, Refused> {
        let sid = chat::new_id();
        let chat = Chat {
            cwd: params["cwd"]
                .as_str()
                .filter(|c| c.starts_with('/'))
                .map(str::to_string),
            ..Chat::default()
        };
        self.servers = Servers::start(&params["mcpServers"]);
        self.save(&chat, &sid)?;
        Ok(json!({"sessionId": sid}))
    }

    /// Opens a kept conversation and says it again, as a program that loads one does. Only the words: a tool's call and
    /// result were shown when they ran.
    fn load_session(&mut self, params: &Value, workroom: &Workroom) -> Result<Value, Refused> {
        let sid = params["sessionId"].as_str().unwrap_or("");
        let chat = self.load(sid)?;
        self.servers = Servers::start(&params["mcpServers"]);
        for message in chat.messages.iter().filter(|m| m["role"] != "tool") {
            let kind = if message["role"] == "user" {
                "user_message_chunk"
            } else {
                "agent_message_chunk"
            };
            if let Some(text) = message["content"].as_str().filter(|t| !t.is_empty()) {
                workroom.session(sid).words(kind, text);
            }
        }
        Ok(json!({}))
    }

    fn prompt(&mut self, params: &Value, workroom: &Workroom) -> Result<Value, Refused> {
        let sid = params["sessionId"].as_str().unwrap_or("");
        let session = workroom.session(sid);
        let mut chat = self.load(sid)?;
        let text = prompt_text(&params["prompt"]);
        chat.messages.push(json!({"role": "user", "content": text}));
        for problem in std::mem::take(&mut self.servers.problems) {
            session.note(&problem);
        }
        let ended = turn::answer(&self.setup, &mut chat, &mut self.servers, &session);
        // Kept when it failed too, so that a follow-up has the person's words; the failed answer is not in it.
        let saved = self.save(&chat, sid);
        let stop = ended.map_err(|why| (INTERNAL, why))?;
        saved?;
        Ok(json!({"stopReason": stop}))
    }

    fn load(&self, sid: &str) -> Result<Chat, Refused> {
        Chat::load(&self.setup.dir, sid).ok_or((NOT_FOUND, "no such conversation".into()))
    }

    fn save(&self, chat: &Chat, sid: &str) -> Result<(), Refused> {
        chat.save(&self.setup.dir, sid)
            .map_err(|why| (INTERNAL, why))
    }
}

fn about_this_program() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "agentCapabilities": {"loadSession": true, "promptCapabilities": {"image": false, "audio": false, "embeddedContext": false},
            "mcpCapabilities": {"http": false, "sse": false}},
        "agentInfo": {"name": "workroom-chat-agent", "title": "Model only", "version": env!("CARGO_PKG_VERSION")},
        "authMethods": [],
    })
}

fn setup_of(var: &dyn Fn(&str) -> Option<String>) -> Result<Setup, String> {
    let base = var(BASE_VAR).ok_or(format!("{BASE_VAR} is not set"))?;
    let rest = base
        .strip_prefix("http://")
        .ok_or(format!("{BASE_VAR} is an http:// address (got {base:?})"))?
        .trim_end_matches('/');
    let (host, port) = match rest.rsplit_once(':') {
        Some((h, p)) => (
            h.to_string(),
            p.parse::<u16>()
                .map_err(|_| format!("{BASE_VAR}: no port in {base:?}"))?,
        ),
        None => (rest.to_string(), 80),
    };
    let model = var(MODEL_VAR)
        .filter(|m| !m.is_empty())
        .ok_or(format!("{MODEL_VAR} is not set"))?;
    let context = var(CONTEXT_VAR)
        .and_then(|c| c.parse::<u64>().ok())
        .filter(|c| *c > 0);
    let home = var("HOME")
        .filter(|h| !h.is_empty())
        .ok_or("HOME is not set")?;
    let chat_path = var(PATH_VAR).filter(|p| !p.is_empty());
    if let Some(p) = &chat_path {
        if !p.starts_with('/') || p.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Err(format!(
                "{PATH_VAR} is a path such as /v1/chat/completions (got {p:?})"
            ));
        }
    }
    Ok(Setup {
        base: (host, port),
        chat_path,
        model,
        context,
        dir: Path::new(&home).join(CHATS),
    })
}

/// The prompt's words: its text blocks, and what a link or a resource names.
fn prompt_text(blocks: &Value) -> String {
    let mut out = vec![];
    for b in blocks.as_array().into_iter().flatten() {
        match b["type"].as_str() {
            Some("text") => out.push(b["text"].as_str().unwrap_or("").to_string()),
            Some("resource_link") => out.push(format!("[{}]", b["uri"].as_str().unwrap_or(""))),
            Some("resource") => out.push(b["resource"]["text"].as_str().unwrap_or("").to_string()),
            _ => {}
        }
    }
    out.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_settings_come_from_its_variables() {
        let vars = |pairs: &'static [(&'static str, &'static str)]| {
            move |n: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == n)
                    .map(|(_, v)| v.to_string())
            }
        };
        let s = setup_of(&vars(&[
            (BASE_VAR, "http://127.0.0.1:8080"),
            (MODEL_VAR, "qwen"),
            (CONTEXT_VAR, "65536"),
            ("HOME", "/srv/h"),
        ]))
        .unwrap();
        assert_eq!(s.base, ("127.0.0.1".to_string(), 8080));
        assert_eq!((s.model.as_str(), s.context), ("qwen", Some(65536)));
        assert_eq!(s.dir, Path::new("/srv/h/.workroom-chat"));
        assert!(setup_of(&vars(&[
            (BASE_VAR, "https://x:1"),
            (MODEL_VAR, "q"),
            ("HOME", "/h")
        ]))
        .is_err());
        assert!(setup_of(&vars(&[(BASE_VAR, "http://x:1"), ("HOME", "/h")])).is_err());
    }

    #[test]
    fn a_provider_with_a_path_of_its_own_is_asked_there_and_a_local_server_is_not_told_one() {
        let gemini = agent::server::ModelServer::keyed("gemini", "", "", "m").unwrap();
        let env = env_for(&gemini, "http://127.0.0.1:8080");
        assert!(env.contains(&(PATH_VAR, "/v1beta/openai/chat/completions".to_string())));
        let local = agent::server::ModelServer::parse("http://127.0.0.1:8010", "q").unwrap();
        assert!(!env_for(&local, "http://127.0.0.1:8080")
            .iter()
            .any(|(n, _)| *n == PATH_VAR));
        let gate =
            agent::server::ModelServer::keyed("", "https://llm.example.org", "authorization", "m")
                .unwrap();
        assert!(!env_for(&gate, "http://127.0.0.1:8080")
            .iter()
            .any(|(n, _)| *n == PATH_VAR));
        let base = [
            (BASE_VAR, "http://127.0.0.1:8080"),
            (MODEL_VAR, "m"),
            ("HOME", "/h"),
        ];
        let vars = |pairs: Vec<(&str, &str)>| {
            let owned: Vec<(String, String)> = pairs
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            move |n: &str| owned.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone())
        };
        let with = |path: &str| {
            let mut all = base.to_vec();
            all.push((PATH_VAR, path));
            setup_of(&vars(all))
        };
        assert_eq!(
            with("/api/v1/chat/completions")
                .unwrap()
                .chat_path
                .as_deref(),
            Some("/api/v1/chat/completions")
        );
        assert!(with("v1/chat").is_err() && with("/v1/chat completions").is_err());
        assert_eq!(setup_of(&vars(base.to_vec())).unwrap().chat_path, None);
    }
}
