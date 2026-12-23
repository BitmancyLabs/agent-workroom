//! The task's tool servers for Model only: programs that speak MCP on their standard input and output, as `session/new`
//! and `session/load` name them (`mcpServers`), Workroom's own among them (`workroom/src/tools_bridge.rs`).
//!
//! Each is started once for the conversation, inside the sandbox this program runs in, and its tools are offered to
//! the model beside the built-in ones, under the names other agents know them by (`mcp__SERVER__TOOL`). A call of a
//! program the person added is asked about first, as the other agents ask; Workroom's own tools, and those of a
//! service it reaches, ask for themselves where they need to. A server that does not start, or is slow to, is left out, and the answer's thinking says so.
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::tools::{clip, Shown, MOST_BACK};

/// How long a server may take to start and list its tools.
const START: Duration = Duration::from_secs(20);
/// The most tools taken from one server.
const MOST_TOOLS: usize = 128;
/// Model servers take a name of at most this many letters, digits, `_` and `-`.
const MOST_NAME: usize = 64;

/// One server that is running.
struct Server {
    name: String,
    /// The person is asked here before a call: not for what Workroom answers, where it asks itself.
    asks: bool,
    child: Child,
    to: Option<ChildStdin>,
    from: mpsc::Receiver<Value>,
    next: u64,
}

/// The conversation's servers and what they offer.
#[derive(Default)]
pub(super) struct Servers {
    running: Vec<Server>,
    /// Each tool as the OpenAI chat API takes it (`tools`).
    pub offered: Vec<Value>,
    /// A tool's name as offered: its server's place in `running`, and its name there.
    tools: HashMap<String, (usize, String)>,
    /// What the servers say of their tools as a whole (`instructions`), for the model.
    pub about: String,
    /// What could not be started, in words, until it is said.
    pub problems: Vec<String>,
}

/// Is the person asked here before a call of this server's tools? Not where Workroom answers: its own server, and the
/// services it reaches.
fn asked_here(entry: &Value) -> bool {
    entry["name"] != agent::mcp::WORKROOM && entry["command"] != agent::mcp::WORKROOM_BRIDGE
}

impl Server {
    fn start(entry: &Value) -> Result<Server, String> {
        let mut command = Command::new(entry["command"].as_str().unwrap_or(""));
        command
            .args(
                entry["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str),
            )
            .envs(
                entry["env"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| match (v["name"].as_str(), v["value"].as_str()) {
                        (Some(name), Some(value)) => Some((name, value)),
                        _ => None,
                    }),
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut child = command
            .spawn()
            .map_err(|e| format!("it could not be started: {e}"))?;
        let (to, out) = (child.stdin.take(), child.stdout.take());
        let (tx, from) = mpsc::channel();
        std::thread::spawn(move || {
            for line in out.map(BufReader::new).into_iter().flat_map(|r| r.lines()) {
                let Ok(line) = line else { return };
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if tx.send(v).is_err() {
                    return;
                }
            }
        });
        let name = entry["name"].as_str().unwrap_or("tool").to_string();
        Ok(Server {
            asks: asked_here(entry),
            name,
            child,
            to,
            from,
            next: 1,
        })
    }

    fn send(&mut self, v: &Value) -> Result<(), String> {
        let to = self.to.as_mut().ok_or("it takes no more requests")?;
        writeln!(to, "{v}")
            .and_then(|()| to.flush())
            .map_err(|e| format!("it takes no more requests: {e}"))
    }

    /// One request and its answer. `stop` is asked while it waits: a true answer gives the request up, and tells the
    /// server so.
    fn request(
        &mut self,
        method: &str,
        params: Value,
        stop: &dyn Fn() -> bool,
    ) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        loop {
            match self.from.recv_timeout(Duration::from_millis(100)) {
                Ok(v) if v.get("method").is_some() => {
                    // A request of the server's own: only `ping` is answered with more than a refusal.
                    if let Some(theirs) = v.get("id") {
                        let answer = if v["method"] == "ping" {
                            json!({"jsonrpc": "2.0", "id": theirs, "result": {}})
                        } else {
                            json!({"jsonrpc": "2.0", "id": theirs, "error": {"code": -32601, "message": "not offered here"}})
                        };
                        self.send(&answer)?;
                    }
                }
                Ok(v) if v["id"] == id => {
                    return match v.get("error") {
                        Some(e) => Err(e["message"].as_str().unwrap_or("refused").to_string()),
                        None => Ok(v["result"].clone()),
                    }
                }
                // An answer to a request that was given up.
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("it ended".into()),
            }
            if stop() {
                let _ = self.send(
                    &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                    "params": {"requestId": id, "reason": "stopped"}}),
                );
                return Err("given up".into());
            }
        }
    }

    /// Opens the conversation with the server: its tools, and what it says of them as a whole.
    fn open(&mut self) -> Result<(Vec<Value>, String), String> {
        let begun = Instant::now();
        let late = || begun.elapsed() > START;
        let slow = |why: String| {
            if late() {
                format!("it did not answer in {} seconds", START.as_secs())
            } else {
                why
            }
        };
        let hello = self
            .request(
                "initialize",
                json!({"protocolVersion": "2025-06-18", "capabilities": {},
                    "clientInfo": {"name": "workroom-chat-agent", "version": env!("CARGO_PKG_VERSION")}}),
                &late,
            )
            .map_err(slow)?;
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        let mut tools = Vec::new();
        let mut params = json!({});
        loop {
            let page = self.request("tools/list", params, &late).map_err(slow)?;
            tools.extend(page["tools"].as_array().cloned().unwrap_or_default());
            match page["nextCursor"].as_str() {
                Some(next) if tools.len() < MOST_TOOLS => params = json!({ "cursor": next }),
                _ => break,
            }
        }
        tools.truncate(MOST_TOOLS);
        let about = hello["instructions"].as_str().unwrap_or("").to_string();
        Ok((tools, about))
    }
}

impl Servers {
    /// Starts the servers of a session's `mcpServers`: those that are programs, which is all this agent says it takes.
    pub(super) fn start(list: &Value) -> Servers {
        let mut all = Servers::default();
        for entry in list.as_array().into_iter().flatten() {
            let opened = Server::start(entry).and_then(|mut s| match s.open() {
                Ok(offer) => Ok((s, offer)),
                Err(why) => {
                    s.end();
                    Err(why)
                }
            });
            match opened {
                Ok((server, (tools, about))) => all.add(server, &tools, &about),
                Err(why) => all.problems.push(format!(
                    "The tool {} is not there in this turn: {why}.",
                    entry["name"].as_str().unwrap_or("")
                )),
            }
        }
        all
    }

    fn add(&mut self, server: Server, tools: &[Value], about: &str) {
        for tool in tools {
            let own = tool["name"].as_str().unwrap_or("");
            let name = offered_name(&server.name, own);
            if own.is_empty() || self.tools.contains_key(&name) {
                continue;
            }
            let schema = match &tool["inputSchema"] {
                Value::Object(s) => json!(s),
                _ => json!({"type": "object", "properties": {}}),
            };
            self.offered
                .push(json!({"type": "function", "function": {"name": name,
                "description": tool["description"].as_str().unwrap_or(own), "parameters": schema}}));
            self.tools
                .insert(name, (self.running.len(), own.to_string()));
        }
        if !about.trim().is_empty() {
            self.about.push_str("\n\n");
            self.about.push_str(about.trim());
        }
        self.running.push(server);
    }

    /// What a call of one of these tools is, before it runs; `None` when no server has the tool.
    pub(super) fn shown(&self, name: &str, args: &Value) -> Option<Shown> {
        let (at, _) = self.tools.get(name)?;
        Some(Shown {
            kind: "other",
            title: name.to_string(),
            raw: args.clone(),
            path: None,
            ask: self.running[*at].asks,
        })
    }

    /// Runs a call of one of these tools: what the model is told, or why it failed.
    pub(super) fn call(
        &mut self,
        name: &str,
        args: &Value,
        stop: &dyn Fn() -> bool,
    ) -> Result<String, String> {
        let (at, own) = self.tools.get(name).cloned().ok_or("no such tool")?;
        let result = self.running[at].request(
            "tools/call",
            json!({"name": own, "arguments": args}),
            stop,
        )?;
        let text = result["content"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|part| match part["text"].as_str() {
                Some(text) => text.to_string(),
                None => match part["resource"]["text"].as_str() {
                    Some(text) => text.to_string(),
                    None => format!(
                        "({}, which this agent cannot show the model)",
                        part["type"].as_str().unwrap_or("something")
                    ),
                },
            })
            .collect::<Vec<_>>()
            .join("\n");
        let text = clip(if text.is_empty() { "(nothing)" } else { &text }, MOST_BACK);
        if result["isError"] == true {
            Err(text)
        } else {
            Ok(text)
        }
    }
}

impl Server {
    fn end(&mut self) {
        // Its input ends, which tells it to stop; and it is stopped if it does not.
        self.to = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.end();
    }
}

/// The name a server's tool is offered to the model by.
fn offered_name(server: &str, tool: &str) -> String {
    format!("mcp__{server}__{tool}")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(MOST_NAME)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in server in the shell: it answers the requests this program makes, in their order.
    fn stand_in(call: &str) -> Value {
        let script = format!(
            r#"read a; echo '{{"jsonrpc":"2.0","id":1,"result":{{"instructions":"Ask little."}}}}'
read a; read a; echo '{{"jsonrpc":"2.0","method":"notifications/message"}}'
echo '{{"jsonrpc":"2.0","id":2,"result":{{"tools":[{{"name":"say it","description":"Says it","inputSchema":{{"type":"object","properties":{{"text":{{"type":"string"}}}}}}}}]}}}}'
read a; {call}"#
        );
        json!({"command": "/bin/sh", "args": ["-c", script], "env": [{"name": "GREETING", "value": "hello"}]})
    }

    fn one(name: &str, call: &str) -> Servers {
        let mut entry = stand_in(call);
        entry["name"] = json!(name);
        Servers::start(&json!([entry]))
    }

    #[test]
    fn a_servers_tools_are_offered_asked_about_and_called() {
        let mut s = one(
            "echo",
            r#"printf '{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"%s"},{"type":"image"}]}}\n' "$GREETING""#,
        );
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        assert_eq!(s.offered[0]["function"]["name"], "mcp__echo__say_it");
        assert_eq!(s.about.trim(), "Ask little.");
        let shown = s
            .shown("mcp__echo__say_it", &json!({"text": "x"}))
            .expect("the tool is there");
        assert!(shown.ask && shown.kind == "other");
        assert!(s.shown("read_file", &json!({})).is_none());
        let said = s
            .call("mcp__echo__say_it", &json!({"text": "x"}), &|| false)
            .unwrap();
        assert!(said.starts_with("hello\n(image"), "{said}");
    }

    #[test]
    fn workrooms_own_tools_ask_for_themselves() {
        let s = one("workroom", "true");
        assert!(
            !s.shown("mcp__workroom__say_it", &json!({}))
                .expect("the tool is there")
                .ask
        );
        let bridge = agent::mcp::WORKROOM_BRIDGE;
        assert!(!asked_here(&json!({"name": "far", "command": bridge})));
        assert!(asked_here(&json!({"name": "far", "command": "/opt/far"})));
    }

    #[test]
    fn a_failure_a_stop_and_a_server_that_is_not_there_are_said() {
        let mut s = one(
            "echo",
            r#"echo '{"jsonrpc":"2.0","id":3,"result":{"isError":true,"content":[{"type":"text","text":"no"}]}}'"#,
        );
        let call = "mcp__echo__say_it";
        assert_eq!(s.call(call, &json!({}), &|| false), Err("no".into()));
        let mut s = one("echo", "read a; sleep 60");
        assert_eq!(s.call(call, &json!({}), &|| true), Err("given up".into()));
        let s = Servers::start(&json!([{"name": "gone", "command": "/no/such/program"}]));
        assert!(s.offered.is_empty() && s.problems[0].starts_with("The tool gone is not there"));
    }
}
