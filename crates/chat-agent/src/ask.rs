//! One request to the model for a conversation as it is: what goes with it, the API it goes to, and what is tried
//! when a server refuses a part of it.

use crate::api::{plain_for, refuses_tools, request_body, Failed, Part, Style, CANCELLED};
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
    let (messages, left_out) = fitting(&chat.messages, setup.context, taken);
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
    /// Tokens of the request and of the answer. The last word on each holds: a server may say them with every piece.
    used: (Option<u64>, Option<u64>),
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
        if let (Some(input), output) = self.used {
            let used = json!({"input_tokens": input, "output_tokens": output.unwrap_or(0)});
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
            Part::Usage(input, output) => {
                self.used = (input.or(self.used.0), output.or(self.used.1));
                if let (Some(size), Some(input)) = (context, input) {
                    let used = input + output.unwrap_or(0);
                    session.update(
                        json!({"sessionUpdate": "usage_update", "used": used, "size": size}),
                    );
                }
            }
            Part::Call {
                index,
                id,
                name,
                args,
            } => self.calls.add(index, id, name, &args),
            Part::Done(_) => {}
        }
    }
}

/// The tool calls of an answer by the number the server gives each, which may be any: their pieces come one by one.
#[derive(Default)]
struct Calls(BTreeMap<usize, tools::Call>);

impl Calls {
    fn add(&mut self, index: usize, id: Option<String>, name: Option<String>, args: &str) {
        let call = self.0.entry(index).or_default();
        if let Some(id) = id.filter(|i| !i.is_empty()) {
            call.id = id;
        }
        if let Some(name) = name.filter(|n| !n.is_empty()) {
            call.name = name;
        }
        call.args.push_str(args);
    }

    /// The calls in the order of their numbers. One that never got a name asks for nothing.
    fn named(self) -> Vec<tools::Call> {
        self.0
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
        let numbers = (0..100).chain([usize::MAX]);
        for i in numbers.clone() {
            calls.add(i, Some(format!("id{i}")), Some("read_file".into()), "{\"pa");
        }
        calls.add(100, Some("nameless".into()), None, "{}");
        for i in numbers.clone() {
            calls.add(i, None, Some(String::new()), &format!("th\": \"{i}\"}}"));
        }
        let expected: Vec<tools::Call> = numbers
            .map(|i| tools::Call {
                id: format!("id{i}"),
                name: "read_file".into(),
                args: format!("{{\"path\": \"{i}\"}}"),
            })
            .collect();
        assert_eq!(calls.named(), expected);
    }
}
