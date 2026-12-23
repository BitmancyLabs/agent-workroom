//! Workroom's side of the program: the lines of the Agent Client Protocol that come in and go out.

use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

/// What Workroom sends, and what is sent to it. A line that comes while something else is being done waits until
/// [`Workroom::next`] takes it, but a `session/cancel`, which [`Session::is_cancelled`] sees at once.
pub(super) struct Workroom {
    /// The lines of standard input; the channel closes where the input ends.
    lines: mpsc::Receiver<String>,
    waiting: RefCell<VecDeque<String>>,
}

impl Workroom {
    pub(super) fn listen() -> Workroom {
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    return;
                }
            }
        });
        Workroom::of(lines)
    }

    pub(super) fn of(lines: mpsc::Receiver<String>) -> Workroom {
        Workroom {
            lines,
            waiting: Default::default(),
        }
    }

    /// The next line, waited for; None when the input has ended.
    pub(super) fn next(&self) -> Option<String> {
        let waited = self.waiting.borrow_mut().pop_front();
        waited.or_else(|| self.lines.recv().ok())
    }

    fn send(&self, v: &Value) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{v}");
        let _ = out.flush();
    }

    pub(super) fn answer(&self, id: &Value, result: Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    pub(super) fn refuse(&self, id: &Value, code: i64, message: &str) {
        self.send(
            &json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        );
    }

    pub(super) fn session<'a>(&'a self, id: &'a str) -> Session<'a> {
        Session { workroom: self, id }
    }
}

/// Workroom, spoken to about one conversation.
pub(super) struct Session<'a> {
    workroom: &'a Workroom,
    id: &'a str,
}

impl Session<'_> {
    pub(super) fn update(&self, update: Value) {
        self.workroom
            .send(&json!({"jsonrpc": "2.0", "method": "session/update",
            "params": {"sessionId": self.id, "update": update}}));
    }

    /// A piece of words, as `kind` of a `session/update` (`agent_message_chunk`, say).
    pub(super) fn words(&self, kind: &str, text: &str) {
        self.update(json!({"sessionUpdate": kind, "content": {"type": "text", "text": text}}));
    }

    /// Something this program has to say itself, in the answer's thinking: a line of its own, in brackets.
    pub(super) fn note(&self, text: &str) {
        self.words("agent_thought_chunk", &format!("({text})\n"));
    }

    /// Did the person cancel the turn (or the input end) meanwhile? Doesn't wait.
    pub(super) fn is_cancelled(&self) -> bool {
        loop {
            match self.workroom.lines.try_recv() {
                Ok(line) if is_cancel(&line) => return true,
                Ok(line) => self.workroom.waiting.borrow_mut().push_back(line),
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => return true,
            }
        }
    }

    /// Asks the person about a call (`session/request_permission`) and waits for the answer: allowed, refused, or None
    /// when the turn was cancelled meanwhile.
    pub(super) fn may_run(&self, tool_call: &Value) -> Option<bool> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = format!("chat-agent-{}", NEXT.fetch_add(1, Ordering::SeqCst));
        self.workroom.send(
            &json!({"jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
            "sessionId": self.id, "toolCall": tool_call,
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                        {"optionId": "always", "name": "Always allow", "kind": "allow_always"},
                        {"optionId": "reject", "name": "Reject", "kind": "reject_once"}]}}),
        );
        loop {
            let line = self.workroom.lines.recv().ok()?;
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if v["method"] == "session/cancel" {
                return None;
            }
            if v["id"] == json!(id) && v.get("method").is_none() {
                let outcome = &v["result"]["outcome"];
                return match outcome["outcome"].as_str() {
                    Some("selected") => Some(matches!(
                        outcome["optionId"].as_str(),
                        Some("allow" | "always")
                    )),
                    Some("cancelled") => None,
                    _ => Some(false),
                };
            }
            self.workroom.waiting.borrow_mut().push_back(line);
        }
    }
}

fn is_cancel(line: &str) -> bool {
    serde_json::from_str::<Value>(line).is_ok_and(|v| v["method"] == "session/cancel")
}
