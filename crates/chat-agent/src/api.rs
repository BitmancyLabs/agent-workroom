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

/// A piece of the server's answer.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Part {
    Text(String),
    Thought(String),
    /// Tokens of the request and of the answer, as far as the server said.
    Usage(Option<u64>, Option<u64>),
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
}
