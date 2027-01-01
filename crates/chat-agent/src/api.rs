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
    /// `prompt_tokens` has the cached ones in it. How many they are is said in one of two places. Some servers leave the
    /// thinking out of `completion_tokens` and have it in `total_tokens` alone: what that has more was written too.
    fn openai(u: &Value) -> Used {
        let details = &u["prompt_tokens_details"];
        let (sent, said) = (count(&u["prompt_tokens"]), count(&u["completion_tokens"]));
        let beside_sent = count(&u["total_tokens"])
            .zip(sent)
            .map(|(total, sent)| total.saturating_sub(sent))
            .filter(|written| *written > said.unwrap_or(0));
        Used {
            sent,
            input: None,
            output: beside_sent.or(said),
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
    /// A piece of a tool call: which call of the answer (`index`, when the server says it), and what this piece adds to
    /// it. `extra` is the server's own part of the call ([`EXTRA`]).
    Call {
        index: Option<u64>,
        id: Option<String>,
        name: Option<String>,
        args: String,
        extra: Option<Value>,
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

/// Does a server's refusal say it takes no tools? One that misses a signature with a call does take them.
pub(super) fn refuses_tools(why: &str) -> bool {
    let w = why.to_ascii_lowercase();
    !w.contains("signature")
        && (w.contains("answered 400")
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

/// Where a server puts a part of its own beside a tool call's `id` and `function`, a signature for one. Some refuse
/// the conversation when a call comes back without it, so it is kept and sent back as it came, unread.
pub(super) const EXTRA: &str = "extra_content";
/// The longest such part of one call that is kept, in bytes of JSON.
const MOST_EXTRA: usize = 64 * 1024;

/// The pieces of tool calls in an answer's `tool_calls` (a streamed delta's, or a `whole` message's): each with the
/// call it belongs to, by `index` (by its place when a whole message has none). Too long a part of the server's own
/// ends the answer.
fn call_parts(calls: &Value, whole: bool) -> Vec<Part> {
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
            let extra = c.get(EXTRA).filter(|e| !e.is_null()).cloned();
            if extra.as_ref().is_some_and(|e| e.to_string().len() > MOST_EXTRA) {
                return Part::Done(Err(Failed::Said(format!(
                    "the model server sent more than {} KB of its own beside a tool call (`{EXTRA}`), too much to keep, so the turn ends here",
                    MOST_EXTRA / 1024
                ))));
            }
            Part::Call {
                index: c["index"].as_u64().or(whole.then_some(i as u64)),
                id: c["id"].as_str().map(str::to_string),
                name: c["function"]["name"].as_str().map(str::to_string),
                args,
                extra,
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
                parts.extend(call_parts(&d["tool_calls"], false));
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
            parts.extend(call_parts(&m["tool_calls"], true));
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
    fn what_the_total_has_beside_the_two_counts_was_written_too() {
        let out = |usage: Value| Used::openai(&usage).output;
        let thinking = json!({"prompt_tokens": 40, "completion_tokens": 5, "total_tokens": 60,
            "prompt_tokens_details": {"cached_tokens": 30}});
        let used = Used::openai(&thinking);
        assert_eq!((used.input, used.output), (Some(10), Some(20)));
        assert_eq!(used.in_all(), 60);
        // An answer that is all thinking has no count of its own.
        assert_eq!(
            out(json!({"prompt_tokens": 40, "total_tokens": 60})),
            Some(20)
        );
        // Absent, equal or smaller: the server's own count, and nothing made up where it has none.
        for total in [json!(null), json!(45), json!(44), json!(3)] {
            let usage = json!({"prompt_tokens": 40, "completion_tokens": 5, "total_tokens": total});
            assert_eq!(out(usage), Some(5), "{total}");
        }
        assert_eq!(out(json!({"prompt_tokens": 40, "total_tokens": 40})), None);
        // What was sent is not taken for written where the server does not say how much that was.
        assert_eq!(
            out(json!({"completion_tokens": 5, "total_tokens": 60})),
            Some(5)
        );
        // A count that has the thinking in it says so beside it, and is not added to.
        let has_it = json!({"prompt_tokens": 40, "completion_tokens": 20, "total_tokens": 60,
            "completion_tokens_details": {"reasoning_tokens": 15}});
        assert_eq!(out(has_it), Some(20));
    }

    #[test]
    fn a_refusal_that_speaks_of_a_signature_is_not_one_of_tools() {
        for why in [
            "the model server answered 400: tools param requires --jinja flag",
            "the model server answered 422: this model has no function calling",
            "the model server answered 500: tool use is not supported",
        ] {
            assert!(refuses_tools(why), "{why}");
        }
        for why in [
            "the model server answered 400: Function call is missing a thought_signature in functionCall parts. This is required for tools to work correctly",
            "the model server answered 400: Signature of a tool call is not valid",
            "the model server answered 401: no tools for you",
        ] {
            assert!(!refuses_tools(why), "{why}");
        }
    }

    #[test]
    fn a_whole_answers_calls_go_by_their_place_and_a_streamed_piece_has_only_the_number_it_says() {
        let calls = json!([{"id": "a"}, {"id": "b", "index": 7, "extra_content": null}]);
        let numbers = |whole| -> Vec<Option<u64>> {
            let number = |p| match p {
                Part::Call { index, extra, .. } => {
                    assert_eq!(extra, None);
                    index
                }
                other => panic!("{other:?}"),
            };
            call_parts(&calls, whole).into_iter().map(number).collect()
        };
        assert_eq!(numbers(true), [Some(0), Some(7)]);
        assert_eq!(numbers(false), [None, Some(7)]);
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
