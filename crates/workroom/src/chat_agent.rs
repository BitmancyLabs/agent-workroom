//! `workroom chat-agent`: Model only, the agent that is nothing but the model. Workroom starts this program in the
//! session's sandbox as it starts any ACP agent, and it speaks the Agent Client Protocol (version 1) on its standard
//! input and output: each prompt is added to the conversation, the whole conversation is sent to the account's model
//! server, and the answer comes back as it is written. It has no tools: nothing in the work copy is read, run or
//! changed, and no permission is ever asked.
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

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// The server's address as the sandbox reaches it.
pub const BASE_VAR: &str = "WORKROOM_CHAT_BASE_URL";
/// The model the account names.
pub const MODEL_VAR: &str = "WORKROOM_CHAT_MODEL";
/// The most tokens the model takes, when the account says (`context_tokens`).
pub const CONTEXT_VAR: &str = "WORKROOM_CHAT_CONTEXT";
/// The path of the OpenAI chat API, when the account's provider has one of its own.
pub const PATH_VAR: &str = "WORKROOM_CHAT_PATH";
/// The folder in `HOME` where conversations are kept.
const CHATS: &str = ".workroom-chat";
/// The ACP version spoken.
const PROTOCOL_VERSION: i64 = 1;
/// The most an answer may be asked to hold, in tokens, when the API needs a number (Anthropic's `max_tokens`).
const MOST_ANSWER: u64 = 8192;
/// The most of a server's refusal said back, in bytes.
const MOST_SAID: usize = 600;
/// The longest line read from the server.
const MOST_LINE: usize = 1 << 20;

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

/// The API a conversation's server speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Style {
    OpenAi,
    Anthropic,
}

impl Style {
    fn word(self) -> &'static str {
        match self {
            Style::OpenAi => "openai",
            Style::Anthropic => "anthropic",
        }
    }
    fn path(self) -> &'static str {
        match self {
            Style::OpenAi => "/v1/chat/completions",
            Style::Anthropic => "/v1/messages",
        }
    }
}

/// One conversation, as its file keeps it.
#[derive(Debug, Clone, Default)]
struct Chat {
    style: Option<Style>,
    /// `{"role": "user" | "assistant", "content": TEXT}`, oldest first.
    messages: Vec<Value>,
}

impl Chat {
    fn to_json(&self) -> Value {
        json!({"style": self.style.map(Style::word), "messages": self.messages})
    }
    fn of_json(v: &Value) -> Chat {
        Chat {
            style: match v["style"].as_str() {
                Some("openai") => Some(Style::OpenAi),
                Some("anthropic") => Some(Style::Anthropic),
                _ => None,
            },
            messages: v["messages"].as_array().cloned().unwrap_or_default(),
        }
    }
}

/// What the program waits on: a line from Workroom, or the end of its input.
enum Event {
    Line(String),
    InputEnded,
}

/// A piece of the server's answer.
#[derive(Debug, Clone, PartialEq)]
enum Part {
    Text(String),
    Thought(String),
    /// Tokens of the request and of the answer, as far as the server said.
    Usage(Option<u64>, Option<u64>),
    /// The answer ended: why (`end_turn`, `max_tokens`), or an error in words. A 404 or 405 says the path is not there.
    Done(Result<&'static str, Failed>),
}

#[derive(Debug, Clone, PartialEq)]
enum Failed {
    NoSuchPath,
    Said(String),
}

struct Out(Mutex<std::io::Stdout>);

impl Out {
    fn send(&self, v: &Value) {
        let mut o = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(o, "{v}");
        let _ = o.flush();
    }
    fn answer(&self, id: &Value, result: Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }
    fn refuse(&self, id: &Value, code: i64, message: &str) {
        self.send(
            &json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        );
    }
    fn update(&self, session: &str, update: Value) {
        self.send(&json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": session, "update": update}}));
    }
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

pub fn main(_args: &[String]) -> ExitCode {
    let setup = match setup_of(&|n| std::env::var(n).ok()) {
        Ok(s) => s,
        Err(why) => {
            eprintln!("workroom chat-agent: {why}");
            return ExitCode::from(2);
        }
    };
    let out = Arc::new(Out(Mutex::new(std::io::stdout())));
    let (tx, rx) = mpsc::channel::<Event>();
    {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                match line {
                    Ok(l) => {
                        if tx.send(Event::Line(l)).is_err() {
                            return;
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = tx.send(Event::InputEnded);
        });
    }
    let mut waiting: std::collections::VecDeque<String> = Default::default();
    loop {
        let line = match waiting.pop_front() {
            Some(l) => l,
            None => match rx.recv() {
                Ok(Event::Line(l)) => l,
                Ok(Event::InputEnded) | Err(_) => return ExitCode::SUCCESS,
            },
        };
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = v.get("id").cloned().unwrap_or(Value::Null);
        let method = v["method"].as_str().unwrap_or("");
        let params = &v["params"];
        match method {
            "initialize" => out.answer(
                &id,
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "agentCapabilities": {"loadSession": true, "promptCapabilities": {"image": false, "audio": false, "embeddedContext": false},
                        "mcpCapabilities": {"http": false, "sse": false}},
                    "agentInfo": {"name": "workroom-chat-agent", "title": "Model only", "version": env!("CARGO_PKG_VERSION")},
                    "authMethods": [],
                }),
            ),
            "session/new" => {
                let sid = new_id();
                match save(&setup.dir, &sid, &Chat::default()) {
                    Ok(()) => out.answer(&id, json!({"sessionId": sid})),
                    Err(why) => out.refuse(&id, -32603, &why),
                }
            }
            "session/load" => {
                let sid = params["sessionId"].as_str().unwrap_or("");
                match load(&setup.dir, sid) {
                    Some(chat) => {
                        // What was said, again, as a program that loads a conversation sends it.
                        for m in &chat.messages {
                            let kind = if m["role"] == "user" { "user_message_chunk" } else { "agent_message_chunk" };
                            out.update(sid, json!({"sessionUpdate": kind, "content": {"type": "text", "text": m["content"]}}));
                        }
                        out.answer(&id, json!({}));
                    }
                    None => out.refuse(&id, -32002, "no such conversation"),
                }
            }
            "session/prompt" => {
                let sid = params["sessionId"].as_str().unwrap_or("").to_string();
                let Some(mut chat) = load(&setup.dir, &sid) else {
                    out.refuse(&id, -32002, "no such conversation");
                    continue;
                };
                let text = prompt_text(&params["prompt"]);
                chat.messages.push(json!({"role": "user", "content": text}));
                let ended = answer(&setup, &mut chat, &sid, &out, &rx, &mut waiting);
                match ended {
                    Ok(stop) => {
                        if let Err(why) = save(&setup.dir, &sid, &chat) {
                            out.refuse(&id, -32603, &why);
                        } else {
                            out.answer(&id, json!({"stopReason": stop}));
                        }
                    }
                    Err(why) => {
                        // The person's words are kept, so a follow-up has them; the failed answer is not.
                        let _ = save(&setup.dir, &sid, &chat);
                        out.refuse(&id, -32603, &why);
                    }
                }
            }
            "session/cancel" => {}
            _ if v.get("id").is_some_and(|i| !i.is_null()) && !method.is_empty() => {
                out.refuse(&id, -32601, "Model only does not offer this");
            }
            _ => {}
        }
    }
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

/// A conversation's id: 16 random bytes, in hex.
fn new_id() -> String {
    let mut b = [0u8; 16];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .is_err()
    {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        b[..16].copy_from_slice(&t.as_nanos().to_le_bytes());
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A conversation's file, for an id that is one this program made (hex only): no other path is ever opened.
fn file_of(dir: &Path, sid: &str) -> Option<PathBuf> {
    (!sid.is_empty() && sid.len() <= 64 && sid.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| dir.join(format!("{sid}.json")))
}

fn load(dir: &Path, sid: &str) -> Option<Chat> {
    let text = std::fs::read_to_string(file_of(dir, sid)?).ok()?;
    Some(Chat::of_json(&serde_json::from_str(&text).ok()?))
}

fn save(dir: &Path, sid: &str, chat: &Chat) -> Result<(), String> {
    let file = file_of(dir, sid).ok_or("no such conversation")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot keep the conversation: {e}"))?;
    let part = dir.join(format!("{sid}.json.part"));
    std::fs::write(&part, chat.to_json().to_string())
        .and_then(|()| std::fs::rename(&part, &file))
        .map_err(|e| format!("cannot keep the conversation: {e}"))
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

/// The messages sent for `chat`: all of them when no size is known, else the newest that fit in `context` tokens with
/// room for the answer, counted at about three characters a token. The newest message is always sent. Gives how many
/// were left out too.
fn fitting(messages: &[Value], context: Option<u64>) -> (Vec<Value>, usize) {
    let Some(context) = context else {
        return (messages.to_vec(), 0);
    };
    let room = context.saturating_sub(answer_room(Some(context)));
    let cost = |m: &Value| {
        m["content"]
            .as_str()
            .map_or(0, |t| t.chars().count() as u64)
            / 3
            + 4
    };
    let mut used = 0u64;
    let mut start = messages.len();
    while start > 0 {
        let c = cost(&messages[start - 1]);
        if start < messages.len() && used + c > room {
            break;
        }
        used += c;
        start -= 1;
    }
    // A conversation sent starts with a person's message, as the APIs want.
    while start < messages.len().saturating_sub(1) && messages[start]["role"] != "user" {
        start += 1;
    }
    (messages[start..].to_vec(), start)
}

/// Tokens kept free for the answer.
fn answer_room(context: Option<u64>) -> u64 {
    context.map_or(MOST_ANSWER, |c| (c / 4).clamp(256, MOST_ANSWER))
}

/// Ask the server for the answer to the conversation's newest message, sending its pieces to Workroom as they come.
/// Gives the stop reason, or why there is no answer. Lines Workroom sends meanwhile wait in `waiting`, but a
/// `session/cancel`, which ends the answer here.
fn answer(
    setup: &Setup,
    chat: &mut Chat,
    sid: &str,
    out: &Out,
    rx: &mpsc::Receiver<Event>,
    waiting: &mut std::collections::VecDeque<String>,
) -> Result<&'static str, String> {
    let (sent, left_out) = fitting(&chat.messages, setup.context);
    if left_out > 0 {
        out.update(sid, json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": format!(
            "(The oldest {left_out} message{} of this conversation {} left out of this request, to fit the model's {} tokens.)\n",
            if left_out == 1 { "" } else { "s" }, if left_out == 1 { "was" } else { "were" },
            setup.context.unwrap_or(0))}}));
    }
    let styles: Vec<Style> = match (chat.style, &setup.chat_path) {
        (_, Some(_)) => vec![Style::OpenAi],
        (Some(s), None) => vec![s],
        (None, None) => vec![Style::OpenAi, Style::Anthropic],
    };
    let mut last_error = String::new();
    // Usage is asked for with the answer (`stream_options`); a provider that refuses the field is asked again without.
    let mut usage = true;
    let mut tries = styles
        .into_iter()
        .collect::<std::collections::VecDeque<_>>();
    while let Some(style) = tries.pop_front() {
        let path = match (style, &setup.chat_path) {
            (Style::OpenAi, Some(p)) => p.clone(),
            _ => style.path().to_string(),
        };
        let body = request_body(style, &setup.model, &sent, setup.context, usage);
        let (tx, parts) = mpsc::channel::<Part>();
        let stop = Arc::new(AtomicBool::new(false));
        let conn: Arc<Mutex<Option<TcpStream>>> = Arc::new(Mutex::new(None));
        let (base, stopped, held, at) =
            (setup.base.clone(), stop.clone(), conn.clone(), path.clone());
        std::thread::spawn(move || {
            let done = stream(&base, style, &at, &body, &tx, &stopped, &held);
            let _ = tx.send(Part::Done(done));
        });
        let mut text = String::new();
        let mut cancelled = false;
        let ended = loop {
            // What the server sends, and in between what Workroom sends: a cancel ends the answer.
            match parts.recv_timeout(Duration::from_millis(100)) {
                Ok(Part::Text(t)) => {
                    text.push_str(&t);
                    out.update(sid, json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": t}}));
                }
                Ok(Part::Thought(t)) => {
                    out.update(sid, json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": t}}));
                }
                Ok(Part::Usage(input, output)) => {
                    if let (Some(size), Some(used)) =
                        (setup.context, input.map(|i| i + output.unwrap_or(0)))
                    {
                        out.update(
                            sid,
                            json!({"sessionUpdate": "usage_update", "used": used, "size": size}),
                        );
                    }
                }
                Ok(Part::Done(d)) => break d,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    break Err(Failed::Said("the answer ended".into()))
                }
            }
            while let Ok(e) = rx.try_recv() {
                match e {
                    Event::Line(l) => {
                        if serde_json::from_str::<Value>(&l)
                            .is_ok_and(|v| v["method"] == "session/cancel")
                        {
                            cancelled = true;
                        } else {
                            waiting.push_back(l);
                        }
                    }
                    Event::InputEnded => cancelled = true,
                }
            }
            if cancelled {
                stop.store(true, Ordering::SeqCst);
                if let Some(c) = conn.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                    let _ = c.shutdown(Shutdown::Both);
                }
                break Ok("cancelled");
            }
        };
        match ended {
            Err(Failed::NoSuchPath) if chat.style.is_none() && setup.chat_path.is_none() => {
                last_error = format!("the model server has no {path} (it answered 404)");
                continue;
            }
            Err(Failed::NoSuchPath) => {
                return Err(format!("the model server has no {path} (it answered 404)"))
            }
            Err(Failed::Said(why))
                if usage
                    && style == Style::OpenAi
                    && text.is_empty()
                    && why.contains("stream_options") =>
            {
                usage = false;
                tries.push_front(style);
                continue;
            }
            Err(Failed::Said(why)) => return Err(why),
            Ok(stop) => {
                chat.style = Some(style);
                if !text.is_empty() {
                    chat.messages
                        .push(json!({"role": "assistant", "content": text}));
                }
                return Ok(if cancelled { "cancelled" } else { stop });
            }
        }
    }
    Err(format!(
        "the model server speaks neither the OpenAI chat API nor Anthropic's Messages API: {last_error}"
    ))
}

fn request_body(
    style: Style,
    model: &str,
    messages: &[Value],
    context: Option<u64>,
    usage: bool,
) -> Value {
    match style {
        Style::OpenAi if usage => {
            json!({"model": model, "messages": messages, "stream": true, "stream_options": {"include_usage": true}})
        }
        Style::OpenAi => json!({"model": model, "messages": messages, "stream": true}),
        Style::Anthropic => {
            json!({"model": model, "messages": messages, "stream": true, "max_tokens": answer_room(context)})
        }
    }
}

/// Send the request and read its answer, piece by piece, into `tx`, until it ends or `stop` is set.
fn stream(
    base: &(String, u16),
    style: Style,
    path: &str,
    body: &Value,
    tx: &mpsc::Sender<Part>,
    stop: &AtomicBool,
    held: &Mutex<Option<TcpStream>>,
) -> Result<&'static str, Failed> {
    let reach = |e: std::io::Error| Failed::Said(format!("could not reach the model server: {e}"));
    let mut conn = TcpStream::connect((base.0.as_str(), base.1)).map_err(reach)?;
    *held.lock().unwrap_or_else(|e| e.into_inner()) = conn.try_clone().ok();
    let data = body.to_string();
    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nAccept: text/event-stream\r\n\
         Content-Length: {}\r\nConnection: close\r\nUser-Agent: workroom-chat-agent\r\n",
        path,
        base.0,
        base.1,
        data.len()
    );
    if style == Style::Anthropic {
        head.push_str("anthropic-version: 2023-06-01\r\n");
    }
    head.push_str("\r\n");
    conn.write_all(head.as_bytes())
        .and_then(|()| conn.write_all(data.as_bytes()))
        .map_err(reach)?;
    let mut reader = BufReader::new(conn);
    let (status, headers) = read_head(&mut reader)
        .map_err(|e| Failed::Said(format!("the model server's answer could not be read: {e}")))?;
    let header = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    };
    let mut body: Box<dyn BufRead> = match (
        header("transfer-encoding"),
        header("content-length").and_then(|n| n.parse::<u64>().ok()),
    ) {
        (Some(te), _) if te.to_ascii_lowercase().contains("chunked") => {
            Box::new(BufReader::new(Chunked::new(reader)))
        }
        (_, Some(n)) => Box::new(reader.take(n)),
        _ => Box::new(reader),
    };
    if status == 404 || status == 405 {
        return Err(Failed::NoSuchPath);
    }
    if !(200..300).contains(&status) {
        let mut said = Vec::new();
        let _ = body.take(64 * 1024).read_to_end(&mut said);
        let said = String::from_utf8_lossy(&said);
        let said = said.trim();
        let said: String = said.chars().take(MOST_SAID).collect();
        return Err(Failed::Said(format!(
            "the model server answered {status}: {said}"
        )));
    }
    let streaming = header("content-type").is_some_and(|t| t.contains("text/event-stream"));
    if !streaming {
        let mut all = Vec::new();
        body.take(16 << 20)
            .read_to_end(&mut all)
            .map_err(|e| Failed::Said(format!("the answer could not be read: {e}")))?;
        let v: Value = serde_json::from_slice(&all)
            .map_err(|_| Failed::Said("the model server's answer is not JSON".into()))?;
        let (parts, stop) = whole_answer(style, &v);
        for p in parts {
            let _ = tx.send(p);
        }
        return Ok(stop);
    }
    let mut stop_reason = "end_turn";
    let mut line = Vec::new();
    loop {
        if stop.load(Ordering::SeqCst) {
            return Ok("cancelled");
        }
        line.clear();
        let n = body
            .by_ref()
            .take(MOST_LINE as u64)
            .read_until(b'\n', &mut line)
            .map_err(|e| Failed::Said(format!("the answer was cut off: {e}")))?;
        if n == 0 {
            return Ok(stop_reason);
        }
        let text = String::from_utf8_lossy(&line);
        let Some(data) = text.trim_end().strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data == "[DONE]" {
            return Ok(stop_reason);
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        let (parts, stop_now) = event_parts(style, &v);
        for p in parts {
            match p {
                Part::Done(d) => return d.map(|s| if s == "end_turn" { stop_reason } else { s }),
                p => {
                    let _ = tx.send(p);
                }
            }
        }
        if let Some(s) = stop_now {
            stop_reason = s;
        }
    }
}

/// The status and the headers (names in lower case) of an HTTP answer.
fn read_head(r: &mut impl BufRead) -> std::io::Result<(u16, Vec<(String, String)>)> {
    let bad = |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, what.to_string());
    let mut line = String::new();
    r.by_ref().take(8192).read_line(&mut line)?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| bad("no HTTP status line"))?;
    let mut headers = vec![];
    for _ in 0..200 {
        line.clear();
        r.by_ref().take(8192).read_line(&mut line)?;
        let l = line.trim_end();
        if l.is_empty() {
            return Ok((status, headers));
        }
        if let Some((k, v)) = l.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    Err(bad("too many headers"))
}

/// A body sent in chunks (`Transfer-Encoding: chunked`), read as the bytes it carries.
struct Chunked<R: BufRead> {
    inner: R,
    left: u64,
    done: bool,
}

impl<R: BufRead> Chunked<R> {
    fn new(inner: R) -> Self {
        Chunked {
            inner,
            left: 0,
            done: false,
        }
    }
}

impl<R: BufRead> Read for Chunked<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut size = String::new();
            self.inner.by_ref().take(1024).read_line(&mut size)?;
            let hex = size.trim().split(';').next().unwrap_or("").trim();
            if hex.is_empty() && size.is_empty() {
                self.done = true;
                return Ok(0);
            }
            self.left = u64::from_str_radix(hex, 16).map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "a bad chunk size")
            })?;
            if self.left == 0 {
                self.done = true;
                return Ok(0);
            }
        }
        let most = buf.len().min(self.left as usize);
        let n = self.inner.read(&mut buf[..most])?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "the answer ended inside a chunk",
            ));
        }
        self.left -= n as u64;
        if self.left == 0 {
            let mut end = String::new();
            self.inner.by_ref().take(4).read_line(&mut end)?;
        }
        Ok(n)
    }
}

/// The pieces of one streamed event, and the stop reason it gives, if any.
fn event_parts(style: Style, v: &Value) -> (Vec<Part>, Option<&'static str>) {
    let mut parts = vec![];
    let mut stop = None;
    match style {
        Style::OpenAi => {
            if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
                let said = e["message"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| e.to_string());
                parts.push(Part::Done(Err(Failed::Said(format!(
                    "the model server said: {said}"
                )))));
                return (parts, None);
            }
            if let Some(c) = v["choices"].get(0) {
                let d = &c["delta"];
                for key in ["reasoning_content", "reasoning"] {
                    if let Some(t) = d[key].as_str().filter(|t| !t.is_empty()) {
                        parts.push(Part::Thought(t.to_string()));
                    }
                }
                if let Some(t) = d["content"].as_str().filter(|t| !t.is_empty()) {
                    parts.push(Part::Text(t.to_string()));
                }
                stop = match c["finish_reason"].as_str() {
                    Some("length") => Some("max_tokens"),
                    Some(_) => Some("end_turn"),
                    None => None,
                };
            }
            if v["usage"].is_object() {
                parts.push(Part::Usage(
                    v["usage"]["prompt_tokens"].as_u64(),
                    v["usage"]["completion_tokens"].as_u64(),
                ));
            }
        }
        Style::Anthropic => match v["type"].as_str().unwrap_or("") {
            "content_block_delta" => {
                let d = &v["delta"];
                match d["type"].as_str() {
                    Some("text_delta") => {
                        parts.push(Part::Text(d["text"].as_str().unwrap_or("").to_string()))
                    }
                    Some("thinking_delta") => parts.push(Part::Thought(
                        d["thinking"].as_str().unwrap_or("").to_string(),
                    )),
                    _ => {}
                }
            }
            "message_start" => {
                let u = &v["message"]["usage"];
                parts.push(Part::Usage(
                    u["input_tokens"].as_u64(),
                    u["output_tokens"].as_u64(),
                ));
            }
            "message_delta" => {
                stop = match v["delta"]["stop_reason"].as_str() {
                    Some("max_tokens") => Some("max_tokens"),
                    Some(_) => Some("end_turn"),
                    None => None,
                };
            }
            "message_stop" => parts.push(Part::Done(Ok("end_turn"))),
            "error" => {
                let said = v["error"]["message"]
                    .as_str()
                    .unwrap_or("an error")
                    .to_string();
                parts.push(Part::Done(Err(Failed::Said(format!(
                    "the model server said: {said}"
                )))));
            }
            _ => {}
        },
    }
    (parts, stop)
}

/// The pieces of an answer the server sent whole (it did not stream), and its stop reason.
fn whole_answer(style: Style, v: &Value) -> (Vec<Part>, &'static str) {
    let mut parts = vec![];
    match style {
        Style::OpenAi => {
            let m = &v["choices"][0]["message"];
            for key in ["reasoning_content", "reasoning"] {
                if let Some(t) = m[key].as_str().filter(|t| !t.is_empty()) {
                    parts.push(Part::Thought(t.to_string()));
                }
            }
            if let Some(t) = m["content"].as_str().filter(|t| !t.is_empty()) {
                parts.push(Part::Text(t.to_string()));
            }
            if v["usage"].is_object() {
                parts.push(Part::Usage(
                    v["usage"]["prompt_tokens"].as_u64(),
                    v["usage"]["completion_tokens"].as_u64(),
                ));
            }
            let stop = if v["choices"][0]["finish_reason"] == "length" {
                "max_tokens"
            } else {
                "end_turn"
            };
            (parts, stop)
        }
        Style::Anthropic => {
            for c in v["content"].as_array().into_iter().flatten() {
                match c["type"].as_str() {
                    Some("text") => {
                        parts.push(Part::Text(c["text"].as_str().unwrap_or("").to_string()))
                    }
                    Some("thinking") => parts.push(Part::Thought(
                        c["thinking"].as_str().unwrap_or("").to_string(),
                    )),
                    _ => {}
                }
            }
            if v["usage"].is_object() {
                parts.push(Part::Usage(
                    v["usage"]["input_tokens"].as_u64(),
                    v["usage"]["output_tokens"].as_u64(),
                ));
            }
            (
                parts,
                if v["stop_reason"] == "max_tokens" {
                    "max_tokens"
                } else {
                    "end_turn"
                },
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunked_body_is_read_as_the_bytes_it_carries() {
        let raw = b"5\r\nhello\r\n7;ext=1\r\n, world\r\n0\r\n\r\n";
        let mut got = String::new();
        Chunked::new(&raw[..]).read_to_string(&mut got).unwrap();
        assert_eq!(got, "hello, world");
        let cut = b"5\r\nhel";
        assert!(Chunked::new(&cut[..])
            .read_to_string(&mut String::new())
            .is_err());
    }

    #[test]
    fn an_answers_head_gives_its_status_and_headers() {
        let raw = b"HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nX-A: b\r\n\r\nbody";
        let mut r = &raw[..];
        let (status, headers) = read_head(&mut r).unwrap();
        assert_eq!(status, 404);
        assert_eq!(
            headers[0],
            ("content-type".into(), "application/json".into())
        );
        assert_eq!(r, b"body");
    }

    #[test]
    fn openai_and_anthropic_events_give_text_thinking_usage_and_the_stop() {
        let (p, s) = event_parts(
            Style::OpenAi,
            &json!({"choices": [{"delta": {"reasoning_content": "hm", "content": "Hi"}, "finish_reason": null}]}),
        );
        assert_eq!(p, vec![Part::Thought("hm".into()), Part::Text("Hi".into())]);
        assert_eq!(s, None);
        let (p, s) = event_parts(
            Style::OpenAi,
            &json!({"choices": [{"delta": {}, "finish_reason": "length"}], "usage": {"prompt_tokens": 7, "completion_tokens": 3}}),
        );
        assert_eq!(p, vec![Part::Usage(Some(7), Some(3))]);
        assert_eq!(s, Some("max_tokens"));
        let (p, _) = event_parts(
            Style::Anthropic,
            &json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "yo"}}),
        );
        assert_eq!(p, vec![Part::Text("yo".into())]);
        let (p, _) = event_parts(Style::Anthropic, &json!({"type": "message_stop"}));
        assert_eq!(p, vec![Part::Done(Ok("end_turn"))]);
        let (p, _) = event_parts(
            Style::OpenAi,
            &json!({"error": {"message": "context too long"}}),
        );
        assert_eq!(
            p,
            vec![Part::Done(Err(Failed::Said(
                "the model server said: context too long".into()
            )))]
        );
        let (p, s) = whole_answer(
            Style::Anthropic,
            &json!({"content": [{"type": "text", "text": "pong"}], "stop_reason": "end_turn"}),
        );
        assert_eq!((p, s), (vec![Part::Text("pong".into())], "end_turn"));
    }

    #[test]
    fn the_oldest_messages_are_left_out_to_fit_and_the_newest_is_always_sent() {
        let m = |role: &str, n: usize| json!({"role": role, "content": "x".repeat(n)});
        let all = vec![
            m("user", 6000),
            m("assistant", 6000),
            m("user", 300),
            m("assistant", 300),
            m("user", 30),
        ];
        assert_eq!(fitting(&all, None).1, 0);
        // 4096 tokens, 1024 kept for the answer: about 9000 characters fit. The second message does, but a request
        // starts with a person's message, so it is left out with the first.
        let (sent, left) = fitting(&all, Some(4096));
        assert_eq!(left, 2);
        assert_eq!(sent[0]["role"], "user");
        // A newest message larger than everything is still sent, alone.
        let (sent, left) = fitting(
            &[m("user", 3000), m("assistant", 10), m("user", 90_000)],
            Some(4096),
        );
        assert_eq!((sent.len(), left), (1, 2));
    }

    #[test]
    fn a_conversation_file_is_only_ever_one_this_program_named() {
        let dir = Path::new("/srv/chats");
        assert_eq!(file_of(dir, "00ff"), Some(dir.join("00ff.json")));
        assert_eq!(file_of(dir, "../x"), None);
        assert_eq!(file_of(dir, ""), None);
        assert_eq!(new_id().len(), 32);
    }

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
