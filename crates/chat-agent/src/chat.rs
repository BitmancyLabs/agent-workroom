//! A conversation and its file, and which of its messages fit in a request.

use crate::api::{Style, EXTRA};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The most an answer may be asked to hold, in tokens, when the API needs a number (Anthropic's `max_tokens`).
const MOST_ANSWER: u64 = 8192;
/// Beside a kept call's [`EXTRA`]: the setup's `chat_path` it came from, null for a server with none of its own.
pub(super) const EXTRA_FROM: &str = "extra_from";

/// One conversation, as its file keeps it.
#[derive(Debug, Clone, Default)]
pub(super) struct Chat {
    pub(super) style: Option<Style>,
    /// `{"role": "user" | "assistant", "content": TEXT}`, oldest first; with tools, also an assistant's
    /// `tool_calls` and each call's `{"role": "tool", "tool_call_id": ID, "content": TEXT}`. What a server put
    /// beside a call is kept with it: a request takes them from [`Chat::messages_for`].
    pub(super) messages: Vec<Value>,
    /// The working folder the session was started in (`session/new`'s `cwd`): where the tools work.
    pub(super) cwd: Option<String>,
    /// False once the server refused tools: it is not offered them again in this conversation.
    pub(super) no_tools: bool,
    /// The person was told that the model takes too little for the task's tool servers' tools.
    pub(super) few_tools: bool,
}

impl Chat {
    fn to_json(&self) -> Value {
        json!({"style": self.style.map(Style::word), "messages": self.messages, "cwd": self.cwd, "no_tools": self.no_tools, "few_tools": self.few_tools})
    }
    fn of_json(v: &Value) -> Chat {
        Chat {
            style: v["style"].as_str().and_then(Style::of_word),
            messages: v["messages"].as_array().cloned().unwrap_or_default(),
            cwd: v["cwd"].as_str().map(str::to_string),
            no_tools: v["no_tools"].as_bool().unwrap_or(false),
            few_tools: v["few_tools"].as_bool().unwrap_or(false),
        }
    }
    /// The messages as a request to the API at `chat_path` holds them: a server's own part of a call goes back only to
    /// the path it came from, and no request says which that was.
    pub(super) fn messages_for(&self, chat_path: Option<&str>) -> Vec<Value> {
        let mut messages = self.messages.clone();
        let calls = messages
            .iter_mut()
            .filter_map(|m| m.get_mut("tool_calls")?.as_array_mut());
        for call in calls.flatten().filter_map(Value::as_object_mut) {
            if call.remove(EXTRA_FROM) != Some(json!(chat_path)) {
                call.remove(EXTRA);
            }
        }
        messages
    }

    /// Is the model given tools? They work in the session's folder, so not without one.
    pub(super) fn has_tools(&self) -> bool {
        self.cwd.is_some() && !self.no_tools
    }

    /// The conversation kept in `dir` under `sid`.
    pub(super) fn load(dir: &Path, sid: &str) -> Option<Chat> {
        let text = std::fs::read_to_string(file_of(dir, sid)?).ok()?;
        Some(Chat::of_json(&serde_json::from_str(&text).ok()?))
    }

    pub(super) fn save(&self, dir: &Path, sid: &str) -> Result<(), String> {
        let file = file_of(dir, sid).ok_or("no such conversation")?;
        let part = dir.join(format!("{sid}.json.part"));
        std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&part, self.to_json().to_string()))
            .and_then(|()| std::fs::rename(&part, &file))
            .map_err(|e| format!("cannot keep the conversation: {e}"))
    }
}

/// A conversation's id: 16 random bytes, in hex.
pub(super) fn new_id() -> String {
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

/// The messages sent for `chat`: all of them when no size is known, else the newest that fit in `context` tokens with
/// room for the answer, counted at about three characters a token. The newest message is always sent. Gives how many
/// were left out too. `taken` tokens of the room are used by something else.
pub(super) fn fitting(messages: &[Value], context: Option<u64>, taken: u64) -> (Vec<Value>, usize) {
    let Some(context) = context else {
        return (messages.to_vec(), 0);
    };
    let room = context.saturating_sub(answer_room(Some(context)) + taken);
    let cost = |m: &Value| {
        (m["content"]
            .as_str()
            .map_or(0, |t| t.chars().count() as u64)
            + m.get("tool_calls")
                .map_or(0, |c| c.to_string().len() as u64))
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
pub(super) fn answer_room(context: Option<u64>) -> u64 {
    context.map_or(MOST_ANSWER, |c| (c / 4).clamp(256, MOST_ANSWER))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(fitting(&all, None, 0).1, 0);
        // 4096 tokens, 1024 kept for the answer: about 9000 characters fit. The second message does, but a request
        // starts with a person's message, so it is left out with the first.
        let (sent, left) = fitting(&all, Some(4096), 0);
        assert_eq!(left, 2);
        assert_eq!(sent[0]["role"], "user");
        // A newest message larger than everything is still sent, alone.
        let (sent, left) = fitting(
            &[m("user", 3000), m("assistant", 10), m("user", 90_000)],
            Some(4096),
            0,
        );
        assert_eq!((sent.len(), left), (1, 2));
        // Room the tools take is the conversation's no more.
        let two = [m("user", 6000), m("user", 30)];
        assert_eq!(fitting(&two, Some(4096), 0).1, 0);
        assert_eq!(fitting(&two, Some(4096), 2000).1, 1);
    }

    #[test]
    fn a_servers_own_part_of_a_call_goes_back_only_to_the_path_it_came_from() {
        let call = |extra: Option<Value>, path| {
            let (id, name, args) = ("c1".into(), "read_file".into(), "{}".into());
            crate::tools::Call {
                id,
                name,
                args,
                extra,
            }
            .to_json(path)
        };
        let asks =
            |call: Value| json!({"role": "assistant", "content": null, "tool_calls": [call]});
        let (own, other) = (
            Some("/v1beta/openai/chat/completions"),
            Some("/v1/chat/completions"),
        );
        let extra = json!({"any": {"signature": "s".repeat(3000)}});
        for from in [own, None] {
            let chat = Chat {
                messages: vec![
                    json!({"role": "user", "content": "go"}),
                    asks(call(Some(extra.clone()), from)),
                    json!({"role": "tool", "tool_call_id": "c1", "content": "x"}),
                ],
                ..Chat::default()
            };
            // As the file gives it back.
            let chat = Chat::of_json(&chat.to_json());
            let bare = call(None, None);
            let mut with = bare.clone();
            with["extra_content"] = extra.clone();
            assert_eq!(chat.messages_for(from)[1], asks(with));
            for elsewhere in [own, None, other].into_iter().filter(|p| *p != from) {
                let sent = chat.messages_for(elsewhere);
                assert_eq!(sent[1], asks(bare.clone()));
                // What is not sent takes no room either.
                assert_eq!(fitting(&sent, Some(1024), 0).1, 0);
            }
            assert!(fitting(&chat.messages_for(from), Some(1024), 0).1 > 0);
        }
        // A conversation from before, or with a server that sends no such part, goes as it is kept.
        let before = Chat {
            messages: vec![asks(call(None, own))],
            ..Chat::default()
        };
        assert_eq!(before.messages_for(own), before.messages);
        assert_eq!(
            before.messages[0]["tool_calls"][0].to_string(),
            r#"{"function":{"arguments":"{}","name":"read_file"},"id":"c1","type":"function"}"#
        );
    }

    #[test]
    fn a_conversation_file_is_only_ever_one_this_program_named() {
        let dir = Path::new("/srv/chats");
        assert_eq!(file_of(dir, "00ff"), Some(dir.join("00ff.json")));
        assert_eq!(file_of(dir, "../x"), None);
        assert_eq!(file_of(dir, ""), None);
        assert_eq!(new_id().len(), 32);
    }
}
