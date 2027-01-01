//! One request to the model for a conversation as it is: what goes with it, the API it goes to, and what is tried
//! when a server refuses a part of it.

use crate::api::{plain_for, refuses_tools, request_body, Failed, Part, Style, Used, CANCELLED};
use crate::chat::{fitting, Chat};
use crate::http::Request;
use crate::servers::Servers;
use crate::workroom::Session;
use crate::{tools, Setup, ASK_USED};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

/// What one request to the server gave: why it stopped, its words, and the tool calls it asked for.
pub(super) struct Asked {
    pub(super) stop: &'static str,
    pub(super) text: String,
    pub(super) calls: Vec<tools::Call>,
}

impl Asked {
    pub(super) fn is_cancelled(&self) -> bool {
        self.stop == CANCELLED
    }
}

/// Asks the server, and sends the answer's pieces to Workroom as they come.
///
/// The first answer of a conversation decides its API: a server without the one asked first is asked in the other. One
/// that refuses something a request holds (tools, or the question what it used) is asked again without that.
pub(super) fn ask(
    setup: &Setup,
    chat: &mut Chat,
    servers: &Servers,
    session: &Session,
) -> Result<Asked, String> {
    let offer = Offer::of(setup, chat, servers, session);
    let messages = messages_that_fit(setup, chat, offer.size, session);
    let mut asks_usage = true;
    let mut no_path = String::new();
    for style in styles_to_try(setup, chat) {
        let path = setup.path_of(style);
        if style == Style::Anthropic && chat.has_tools() {
            chat.no_tools = true;
            session.note("This server speaks only Anthropic's Messages API, where Model only gives the model no tools yet: this conversation is the model's words alone, and it reads and changes no files.");
        }
        loop {
            let tooled = chat.has_tools();
            let body = body_of(setup, chat, style, &messages, &offer, asks_usage);
            let request = Request::send(&setup.base, style, &path, &body);
            let mut answer = Answer::default();
            let ended = answer.read(&request, setup.context, session);
            let nothing_yet = answer.text.is_empty();
            match ended {
                Ok(stop) => {
                    chat.style = Some(style);
                    return Ok(Asked {
                        stop,
                        text: answer.text,
                        calls: answer.calls.named(),
                    });
                }
                Err(Failed::NoSuchPath(status)) => {
                    no_path = format!("the model server has no {path} (it answered {status})");
                    if chat.style.is_some() || setup.chat_path.is_some() {
                        return Err(no_path);
                    }
                    break; // the other API
                }
                Err(Failed::Said(why))
                    if nothing_yet
                        && asks_usage
                        && style == Style::OpenAi
                        && why.contains("stream_options") =>
                {
                    asks_usage = false;
                }
                // llama.cpp without --jinja, say: "tools param requires --jinja flag".
                Err(Failed::Said(why)) if nothing_yet && tooled && refuses_tools(&why) => {
                    chat.no_tools = true;
                    session.note(&format!(
                        "The model server does not take tools, so this conversation is the model's words alone: it reads and changes no files. It said: {}",
                        tools::clip(&why, 300)
                    ));
                }
                Err(Failed::Said(why)) => return Err(why),
            }
        }
    }
    Err(format!(
        "the model server speaks neither the OpenAI chat API nor Anthropic's Messages API: {no_path}"
    ))
}

/// The request's body: with tools, the model is also told how to use them, before the conversation.
fn body_of(
    setup: &Setup,
    chat: &Chat,
    style: Style,
    messages: &[Value],
    offer: &Offer,
    asks_usage: bool,
) -> Value {
    let tooled = chat.has_tools();
    let mut sent = plain_for(style, tooled, messages);
    if tooled {
        let cwd = Path::new(chat.cwd.as_deref().unwrap_or("."));
        let guide = tools::guide(cwd) + offer.about;
        sent.insert(0, json!({"role": "system", "content": guide}));
    }
    request_body(
        style,
        &setup.model,
        &sent,
        setup.context,
        asks_usage,
        tooled.then_some(offer.tools),
    )
}

/// A conversation keeps to the API that answered it, and a provider with a path of its own has only the one.
fn styles_to_try(setup: &Setup, chat: &Chat) -> Vec<Style> {
    match chat.style {
        _ if setup.chat_path.is_some() => vec![Style::OpenAi],
        Some(style) => vec![style],
        None => vec![Style::OpenAi, Style::Anthropic],
    }
}

/// The task's tool servers' tools as they go with a request, what the servers say of them, and about how many tokens
/// they take.
struct Offer<'a> {
    tools: &'a [Value],
    about: &'a str,
    size: u64,
}

impl<'a> Offer<'a> {
    /// They go with every request, so that much less room is left for the conversation. A model that takes so little
    /// that they would fill a third of it is given the built-in tools alone, and the person is told so once.
    fn of(setup: &Setup, chat: &mut Chat, servers: &'a Servers, session: &Session) -> Offer<'a> {
        let size = Value::from(servers.offered.clone()).to_string().len() as u64 / 3;
        let fits = setup.context.is_none_or(|most| size <= most / 3);
        if fits {
            return Offer {
                tools: &servers.offered,
                about: &servers.about,
                size: if chat.has_tools() { size } else { 0 },
            };
        }
        if !chat.few_tools && chat.has_tools() {
            chat.few_tools = true;
            session.note(&format!(
                "This model takes {} tokens, too few for Workroom's own tools, such as asking you a question: it has only those for files and commands.",
                setup.context.unwrap_or(0)
            ));
        }
        Offer {
            tools: &[],
            about: "",
            size: 0,
        }
    }
}

/// The conversation's messages for a request; what is left out of it is said.
fn messages_that_fit(setup: &Setup, chat: &Chat, taken: u64, session: &Session) -> Vec<Value> {
    let all = chat.messages_for(setup.chat_path.as_deref());
    let (messages, left_out) = fitting(&all, setup.context, taken);
    if left_out > 0 {
        let (s, was) = if left_out == 1 {
            ("", "was")
        } else {
            ("s", "were")
        };
        session.note(&format!(
            "The oldest {left_out} message{s} of this conversation {was} left out of this request, to fit the model's {} tokens.",
            setup.context.unwrap_or(0)
        ));
    }
    messages
}

/// The answer to one request, as far as it has come.
#[derive(Default)]
struct Answer {
    text: String,
    calls: Calls,
    /// What the request used, as far as the server said.
    used: Used,
}

impl Answer {
    /// Reads the answer to its end, or until the person cancels. Gives why it ended.
    fn read(
        &mut self,
        request: &Request,
        context: Option<u64>,
        session: &Session,
    ) -> Result<&'static str, Failed> {
        let ended = loop {
            match request.parts.recv_timeout(Duration::from_millis(100)) {
                Ok(Part::Done(ended)) => break ended,
                Ok(part) => self.take(part, context, session),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    break Err(Failed::Said("the answer ended".into()))
                }
            }
            if session.is_cancelled() {
                request.stop();
                break Ok(CANCELLED);
            }
        };
        // What this request used, for the turn's use: Workroom adds the requests of a turn up.
        if let Some(input) = self.used.input {
            let used = json!({"input_tokens": input, "output_tokens": self.used.output.unwrap_or(0),
                "cache_read_input_tokens": self.used.cache_read.unwrap_or(0),
                "cache_creation_input_tokens": self.used.cache_write.unwrap_or(0)});
            session.update(json!({"sessionUpdate": "usage_update", "_meta": {(ASK_USED): used}}));
        }
        ended
    }

    fn take(&mut self, part: Part, context: Option<u64>, session: &Session) {
        match part {
            Part::Text(text) => {
                session.words("agent_message_chunk", &text);
                self.text.push_str(&text);
            }
            Part::Thought(text) => session.words("agent_thought_chunk", &text),
            Part::Usage(used) => {
                self.used = self.used.and(used);
                if let (Some(size), Some(_)) = (context, self.used.input) {
                    session.update(json!({"sessionUpdate": "usage_update", "used": self.used.in_all(), "size": size}));
                }
            }
            Part::Call {
                index,
                id,
                name,
                args,
                extra,
            } => self.calls.add(index, id, name, &args, extra),
            Part::Done(_) => {}
        }
    }
}

/// The tool calls of an answer by the number the server gives each, which may be any: their pieces come one by one.
#[derive(Default)]
struct Calls {
    /// Wider than a server's numbers, so that there is always one after them.
    by_number: BTreeMap<u128, tools::Call>,
    /// The number of the call begun last.
    newest: u128,
}

impl Calls {
    fn add(
        &mut self,
        index: Option<u64>,
        id: Option<String>,
        name: Option<String>,
        args: &str,
        extra: Option<Value>,
    ) {
        let id = id.filter(|i| !i.is_empty());
        let number = self.number_of(index, id.as_deref());
        if !self.by_number.contains_key(&number) {
            self.newest = number;
        }
        let call = self.by_number.entry(number).or_default();
        if let Some(id) = id {
            call.id = id;
        }
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            call.name = name;
        }
        call.args.push_str(args);
        call.extra = extra.or(call.extra.take());
    }

    /// The call a piece belongs to. Without a number of the server's: the one begun under its id, a new one after the
    /// others for a new id, and the one begun last for a piece with neither.
    fn number_of(&self, index: Option<u64>, id: Option<&str>) -> u128 {
        match (index, id) {
            (Some(index), _) => index.into(),
            (None, None) => self.newest,
            (None, Some(id)) => {
                let begun = self.by_number.iter().find(|(_, c)| c.id == id);
                let after = || self.by_number.keys().last().map_or(0, |n| n + 1);
                begun.map_or_else(after, |(n, _)| *n)
            }
        }
    }

    /// The calls in the order of their numbers. One that never got a name asks for nothing.
    fn named(self) -> Vec<tools::Call> {
        self.by_number
            .into_values()
            .filter(|c| !c.name.is_empty())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_call_of_an_answer_keeps_its_own_pieces_however_many_there_are() {
        let mut calls = Calls::default();
        let numbers = (0..100).chain([u64::MAX]);
        for i in numbers.clone() {
            let id = Some(format!("id{i}"));
            calls.add(Some(i), id, Some("read_file".into()), "{\"pa", None);
        }
        calls.add(Some(100), Some("nameless".into()), None, "{}", None);
        for i in numbers.clone() {
            let rest = format!("th\": \"{i}\"}}");
            calls.add(Some(i), None, Some(String::new()), &rest, None);
        }
        let expected: Vec<tools::Call> = numbers
            .map(|i| tools::Call {
                id: format!("id{i}"),
                name: "read_file".into(),
                args: format!("{{\"path\": \"{i}\"}}"),
                extra: None,
            })
            .collect();
        assert_eq!(calls.named(), expected);
    }

    /// The calls of an answer whose pieces are these, each a number, an id and a part of the arguments: what each
    /// call's id and arguments came to.
    fn of_pieces(pieces: &[(Option<u64>, &str, &str)]) -> Vec<(String, String)> {
        let mut calls = Calls::default();
        for (index, id, args) in pieces {
            calls.add(*index, Some(id.to_string()), Some("t".into()), args, None);
        }
        calls.named().into_iter().map(|c| (c.id, c.args)).collect()
    }

    #[test]
    fn a_piece_without_a_number_goes_to_the_call_of_its_id_or_the_one_begun_last() {
        let two = [("a", "a1a2"), ("b", "b1b2")].map(|(i, a)| (i.to_string(), a.to_string()));
        // By id, in any order; a new id begins a new call, and a piece with neither goes to the one begun last.
        let by_id = [
            (None, "a", "a1"),
            (None, "b", "b1"),
            (None, "a", "a2"),
            (None, "b", "b2"),
        ];
        assert_eq!(of_pieces(&by_id), two);
        let begun_last = [
            (None, "a", "a1"),
            (None, "", "a2"),
            (None, "b", "b1"),
            (None, "", "b2"),
        ];
        assert_eq!(of_pieces(&begun_last), two);
        // After a call with any number, the largest there is too.
        let after = [
            (Some(u64::MAX), "a", "a1a2"),
            (None, "b", "b1"),
            (None, "", "b2"),
        ];
        assert_eq!(of_pieces(&after), two);
        // A number counts before the id: a server that gives each piece an id of its own is read as before.
        let numbered = [
            (Some(0), "x", "a1"),
            (Some(1), "b", "b1"),
            (Some(0), "a", "a2"),
            (Some(1), "b", "b2"),
        ];
        assert_eq!(of_pieces(&numbered), two);
    }

    #[test]
    fn the_servers_own_part_of_a_call_may_come_with_any_piece_of_it() {
        let extra = json!({"any": {"word": [1, null]}});
        for at in 0..3 {
            let mut calls = Calls::default();
            for piece in 0..3 {
                let sent = (piece == at).then(|| extra.clone());
                calls.add(None, Some("a".into()), Some("t".into()), "x", sent);
            }
            calls.add(None, Some("b".into()), Some("t".into()), "y", None);
            let extras: Vec<_> = calls.named().into_iter().map(|c| c.extra).collect();
            assert_eq!(extras, [Some(extra.clone()), None]);
        }
    }
}
