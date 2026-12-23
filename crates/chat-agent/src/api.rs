//! The two APIs a model server may speak: what a request to each holds, and what the pieces of its answers say. How
//! they travel is in `http.rs`.

use crate::chat::answer_room;
use crate::tools;
use serde_json::{json, Value};

/// Why an answer ended when the person stopped it.
pub(super) const CANCELLED: &str = "cancelled";

/// The API a conversation's server speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    OpenAi,
    Anthropic,
}

impl Style {
    pub(super) fn word(self) -> &'static str {
        match self {
            Style::OpenAi => "openai",
            Style::Anthropic => "anthropic",
        }
    }
    pub(super) fn of_word(word: &str) -> Option<Style> {
        [Style::OpenAi, Style::Anthropic]
            .into_iter()
            .find(|s| s.word() == word)
    }
    pub(super) fn path(self) -> &'static str {
        match self {
            Style::OpenAi => "/v1/chat/completions",
            Style::Anthropic => "/v1/messages",
        }
    }
}

/// The tokens of one request, each none when the server did not say. What was read from the server's cache, or written
/// to it, stands beside `input` and is not part of it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Used {
    /// What was sent, the cached ones with it, from a server that says it so.
    sent: Option<u64>,
    pub(super) input: Option<u64>,
    pub(super) output: Option<u64>,
    pub(super) cache_read: Option<u64>,
    pub(super) cache_write: Option<u64>,
}

/// More tokens than any request has: a larger number of a server's is taken for this one.
const MOST: u64 = 1_000_000_000_000;

fn count(v: &Value) -> Option<u64> {
    v.as_u64().map(|n| n.min(MOST))
}

impl Used {
    /// `prompt_tokens` has the cached ones in it. How many they are is said in one of two places.
    fn openai(u: &Value) -> Used {
        let details = &u["prompt_tokens_details"];
        Used {
            sent: count(&u["prompt_tokens"]),
            input: None,
            output: count(&u["completion_tokens"]),
            cache_read: count(&details["cached_tokens"]).or(count(&u["prompt_cache_hit_tokens"])),
            cache_write: count(&details["cache_write_tokens"]),
        }
        .parted()
    }

    /// Of what was sent with the cached ones in it, those that were not cached.
    fn parted(mut self) -> Used {
        if let Some(sent) = self.sent {
            let cached = self.cache_read.unwrap_or(0) + self.cache_write.unwrap_or(0);
            self.input = Some(sent.saturating_sub(cached));
        }
        self
    }

    fn anthropic(u: &Value) -> Used {
        Used {
            sent: None,
            input: count(&u["input_tokens"]),
            output: count(&u["output_tokens"]),
            cache_read: count(&u["cache_read_input_tokens"]),
            cache_write: count(&u["cache_creation_input_tokens"]),
        }
    }

    /// With what the server said later of the same request. Its numbers only grow: a server says them with every piece,
    /// or those of the request at its start and those of the answer at its end.
    pub(super) fn and(self, later: Used) -> Used {
        Used {
            sent: self.sent.max(later.sent),
            input: self.input.max(later.input),
            output: self.output.max(later.output),
            cache_read: self.cache_read.max(later.cache_read),
            cache_write: self.cache_write.max(later.cache_write),
        }
        .parted()
    }

    /// How many tokens the conversation holds with this answer.
    pub(super) fn in_all(&self) -> u64 {
        [self.input, self.output, self.cache_read, self.cache_write]
            .into_iter()
            .flatten()
            .sum()
    }
}

/// A piece of the server's answer.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Part {
    Text(String),
    Thought(String),
    /// What the request used, as far as the server said.
    Usage(Used),
    /// A piece of a tool call: which call of the answer (`index`), and what this piece adds to it.
    Call {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        args: String,
    },
    /// The answer ended: why (`end_turn`, `max_tokens`), or an error in words. See [`Failed`].
    Done(Result<&'static str, Failed>),
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Failed {
    /// The server has nothing at this path: the status that says so (404 or 405).
    NoSuchPath(u16),
    /// Any other failure, in words.
    Said(String),
}

/// Does a server's refusal say it takes no tools?
pub(super) fn refuses_tools(why: &str) -> bool {
    let w = why.to_ascii_lowercase();
    (w.contains("answered 400")
        || w.contains("answered 422")
        || w.contains("answered 500")
        || w.contains("answered 501"))
        && (w.contains("tool") || w.contains("jinja") || w.contains("function"))
}

/// The conversation as a request without tools takes it: a tool's result as words of the person, and an
/// assistant's calls as words, since such a request may not hold either. With tools, as it is.
pub(super) fn plain_for(style: Style, tooled: bool, messages: &[Value]) -> Vec<Value> {
    if tooled {
        return messages.to_vec();
    }
    let mut out: Vec<Value> = Vec::new();
    for m in messages {
        let role = m["role"].as_str().unwrap_or("");
        let text = m["content"].as_str().unwrap_or("").to_string();
        let (role, text) = match role {
            "system" => continue,
            "tool" => ("user", format!("[What the tool gave back]\n{text}")),
            "assistant" if m.get("tool_calls").is_some() => {
                let calls = m["tool_calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|c| {
                        format!(
                            "[Called {} with {}]",
                            c["function"]["name"].as_str().unwrap_or(""),
                            c["function"]["arguments"].as_str().unwrap_or("")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                (
                    "assistant",
                    [text, calls]
                        .into_iter()
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            }
            r => (r, text),
        };
        // The Messages API wants the two sides in turn: words that follow words of the same side join them.
        match out.last_mut() {
            Some(last) if style == Style::Anthropic && last["role"] == role => {
                let joined = format!("{}\n\n{text}", last["content"].as_str().unwrap_or(""));
                last["content"] = json!(joined);
            }
            _ => out.push(json!({"role": role, "content": text})),
        }
    }
    out
}

pub(super) fn request_body(
    style: Style,
    model: &str,
    messages: &[Value],
    context: Option<u64>,
    usage: bool,
    with_tools: Option<&[Value]>,
) -> Value {
    match style {
        Style::OpenAi => {
            let mut body = json!({"model": model, "messages": messages, "stream": true});
            if usage {
                body["stream_options"] = json!({"include_usage": true});
            }
            if let Some(more) = with_tools {
                let mut all = tools::definitions();
                if let Some(list) = all.as_array_mut() {
                    list.extend(more.iter().cloned());
                }
                body["tools"] = all;
            }
            body
        }
        Style::Anthropic => {
            json!({"model": model, "messages": messages, "stream": true, "max_tokens": answer_room(context)})
        }
    }
}

/// The pieces of tool calls in an answer's `tool_calls` (a streamed delta's, or a whole message's): each with the
/// call it belongs to, by `index` (by its place when a whole message has none).
fn call_parts(calls: &Value) -> Vec<Part> {
    calls
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, c)| {
            let args = match &c["function"]["arguments"] {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            Part::Call {
                index: c["index"].as_u64().map_or(i, |n| n as usize),
                id: c["id"].as_str().map(str::to_string),
                name: c["function"]["name"].as_str().map(str::to_string),
                args,
            }
        })
        .collect()
}

/// The pieces of one streamed event, and the stop reason it gives, if any.
pub(super) fn event_parts(style: Style, v: &Value) -> (Vec<Part>, Option<&'static str>) {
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
                parts.extend(call_parts(&d["tool_calls"]));
                stop = match c["finish_reason"].as_str() {
                    Some("length") => Some("max_tokens"),
                    Some(_) => Some("end_turn"),
                    None => None,
                };
            }
            if v["usage"].is_object() {
                parts.push(Part::Usage(Used::openai(&v["usage"])));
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
                parts.push(Part::Usage(Used::anthropic(&v["message"]["usage"])));
            }
            "message_delta" => {
                // Only here is the whole answer counted: the beginning has the first few tokens of it.
                if v["usage"].is_object() {
                    parts.push(Part::Usage(Used::anthropic(&v["usage"])));
                }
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
pub(super) fn whole_answer(style: Style, v: &Value) -> (Vec<Part>, &'static str) {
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
            parts.extend(call_parts(&m["tool_calls"]));
            if v["usage"].is_object() {
                parts.push(Part::Usage(Used::openai(&v["usage"])));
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
                parts.push(Part::Usage(Used::anthropic(&v["usage"])));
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
        let of = |input, output, cache_read, cache_write| Used {
            sent: None,
            input,
            output,
            cache_read,
            cache_write,
        };
        let whole = |sent, used: Used| Used {
            sent: Some(sent),
            ..used
        };
        let first = whole(7, of(Some(7), Some(3), None, None));
        assert_eq!(p, vec![Part::Usage(first)]);
        assert_eq!(s, Some("max_tokens"));
        // The cached ones are part of `prompt_tokens`.
        for usage in [
            json!({"prompt_tokens": 100, "completion_tokens": 3, "prompt_tokens_details": {"cached_tokens": 60}}),
            json!({"prompt_tokens": 100, "completion_tokens": 3, "prompt_cache_hit_tokens": 60, "prompt_cache_miss_tokens": 40}),
        ] {
            let used = whole(100, of(Some(40), Some(3), Some(60), None));
            let (p, _) = event_parts(Style::OpenAi, &json!({"choices": [], "usage": usage}));
            assert_eq!(p, vec![Part::Usage(used)]);
            assert_eq!(used.in_all(), 103);
        }
        // Said with every piece, and how many were cached only with the last.
        let early = Used::openai(&json!({"prompt_tokens": 100, "completion_tokens": 1}));
        let last = Used::openai(&json!({"prompt_tokens": 100, "completion_tokens": 3,
            "prompt_tokens_details": {"cached_tokens": 60}}));
        assert_eq!(early.and(last), last);
        // No number of a server's is too large to be added up.
        let all = u64::MAX;
        let huge = Used::anthropic(&json!({"input_tokens": all, "output_tokens": all,
            "cache_read_input_tokens": all, "cache_creation_input_tokens": all}));
        assert_eq!(huge.and(huge).in_all(), 4 * MOST);
        // They stand beside `input_tokens`, and the answer is counted at its end.
        let (start, _) = event_parts(
            Style::Anthropic,
            &json!({"type": "message_start", "message": {"usage": {"input_tokens": 40, "output_tokens": 1,
                "cache_read_input_tokens": 60, "cache_creation_input_tokens": 5}}}),
        );
        let (end, s) = event_parts(
            Style::Anthropic,
            &json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 30}}),
        );
        assert_eq!(s, Some("end_turn"));
        let ([Part::Usage(start)], [Part::Usage(end)]) = (&start[..], &end[..]) else {
            panic!("{start:?} {end:?}");
        };
        assert_eq!(start.and(*end), of(Some(40), Some(30), Some(60), Some(5)));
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
}
