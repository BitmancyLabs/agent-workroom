//! A turn: the model is asked, the tools it asks for are run, and it is asked again with what they gave back.

use crate::api::CANCELLED;
use crate::ask::{ask, Asked};
use crate::chat::Chat;
use crate::servers::Servers;
use crate::workroom::Session;
use crate::{tools, Setup};
use serde_json::{json, Value};
use std::cell::Cell;
use std::path::{Path, PathBuf};

/// Answers the conversation's newest message: asks the server, runs the tools it asks for (asking the person first where
/// a change or a command needs it), gives it what they gave back, and asks again, until it answers in words alone, the
/// person cancels, or [`tools::MOST_STEPS`] requests were made. Everything said and done is added to `chat`. Gives why
/// the turn ended.
pub(super) fn answer(
    setup: &Setup,
    chat: &mut Chat,
    servers: &mut Servers,
    session: &Session,
) -> Result<&'static str, String> {
    for _ in 0..tools::MOST_STEPS {
        let mut asked = ask(setup, chat, servers, session)?;
        if asked.is_cancelled() {
            // Nothing ran of what it had begun to ask for, and a server refuses a call with no answer to it.
            asked.calls.clear();
        }
        // A call and its answer belong together by the call's id, so one without gets one, new in this conversation.
        for (i, call) in asked.calls.iter_mut().enumerate() {
            if call.id.is_empty() {
                call.id = format!("call_{}_{i}", chat.messages.len());
            }
        }
        chat.messages
            .extend(message_of(&asked, setup.chat_path.as_deref()));
        if asked.calls.is_empty() {
            return Ok(asked.stop);
        }
        let cwd = PathBuf::from(chat.cwd.as_deref().unwrap_or("."));
        let (answers, cancelled) = run_calls(&asked.calls, servers, &cwd, session);
        // Every call asked for gets an answer, in the model's order, so the conversation stays one the server takes.
        for (call, back) in asked.calls.iter().zip(answers) {
            let back = back.unwrap_or_else(|| "Not run: the person stopped the turn.".into());
            chat.messages
                .push(json!({"role": "tool", "tool_call_id": call.id, "content": back}));
        }
        if cancelled {
            return Ok(CANCELLED);
        }
    }
    session.update(json!({"sessionUpdate": "agent_message_chunk", "_meta": {"workroom": {"program": true}},
        "content": {"type": "text", "text": format!(
            "Stopped after {} steps with tools in one turn. Send a message to go on.", tools::MOST_STEPS)}}));
    Ok("max_turn_requests")
}

/// What the model at `chat_path` said as the conversation keeps it; None when it said nothing.
fn message_of(asked: &Asked, chat_path: Option<&str>) -> Option<Value> {
    if asked.calls.is_empty() {
        return (!asked.text.is_empty())
            .then(|| json!({"role": "assistant", "content": asked.text}));
    }
    let text = Some(&asked.text).filter(|t| !t.is_empty());
    let calls = asked.calls.iter().map(|c| c.to_json(chat_path));
    let calls: Vec<Value> = calls.collect();
    Some(json!({"role": "assistant", "content": text, "tool_calls": calls}))
}

/// Runs the calls of one answer, one after the other. Gives what each gave back, in the order of `calls` (None for one
/// that was not run), and whether the person cancelled the turn.
fn run_calls(
    calls: &[tools::Call],
    servers: &mut Servers,
    cwd: &Path,
    session: &Session,
) -> (Vec<Option<String>>, bool) {
    let mut answers = vec![None; calls.len()];
    for i in waiting_last(calls) {
        let (status, said, back) = match use_tool(&calls[i], servers, cwd, session) {
            Used::Gave(text) => ("completed", text.clone(), text),
            Used::Failed(why) => {
                let back = format!("Error: {why}");
                ("failed", why, back)
            }
            Used::Cancelled => return (answers, true),
        };
        session.update(
            json!({"sessionUpdate": "tool_call_update", "toolCallId": calls[i].id, "status": status,
            "content": [{"type": "content", "content": {"type": "text", "text": said}}]}),
        );
        answers[i] = Some(back);
    }
    (answers, false)
}

/// The places of `calls` in the order they are made: as the model gave them, but one that waits (for the person's answer,
/// say) comes after those that do not, so that it holds up none asked for beside it. The model asked for them all before
/// it had any answer, so none of them needs another's.
fn waiting_last(calls: &[tools::Call]) -> Vec<usize> {
    let waits = |i: &usize| {
        calls[*i]
            .name
            .strip_prefix("mcp__")
            .and_then(|n| n.strip_prefix(agent::mcp::WORKROOM))
            .is_some_and(|n| ["__ask_user", "__wait_for"].contains(&n))
    };
    let (last, first): (Vec<usize>, Vec<usize>) = (0..calls.len()).partition(waits);
    [first, last].concat()
}

/// How a tool call ended.
enum Used {
    Gave(String),
    Failed(String),
    Cancelled,
}

/// Shows a call, asks about it when it is a change or a command, and runs it.
fn use_tool(call: &tools::Call, servers: &mut Servers, cwd: &Path, session: &Session) -> Used {
    // One of the task's tool servers' tools, with what it was given; else one of this program's own.
    let args = tools::args_of(call);
    let given = args.clone().unwrap_or(Value::Null);
    let from_server = servers.shown(&call.name, &given);
    let is_served = from_server.is_some();
    let shown = match from_server {
        Some(shown) => args.map(|_| shown),
        None => tools::shown(call, cwd),
    };
    let shown = match shown {
        Ok(shown) => shown,
        Err(why) => {
            session.update(json!({"sessionUpdate": "tool_call", "toolCallId": call.id, "title": format!("{} (not run)", call.name),
                "kind": "other", "status": "pending", "rawInput": {"arguments": tools::clip(&call.args, 2000)}}));
            return Used::Failed(why);
        }
    };
    let locations: Vec<Value> = shown.path.iter().map(|p| json!({"path": p})).collect();
    let tool_call = json!({"toolCallId": call.id, "title": shown.title, "kind": shown.kind, "status": "pending",
        "rawInput": shown.raw, "locations": locations});
    let mut update = tool_call.clone();
    update["sessionUpdate"] = json!("tool_call");
    session.update(update);
    if shown.ask {
        match session.may_run(&tool_call) {
            Some(true) => {}
            Some(false) => {
                return Used::Failed(
                    "The person did not allow this. Do something else, or ask them.".into(),
                )
            }
            None => return Used::Cancelled,
        }
    }
    session.update(json!({"sessionUpdate": "tool_call_update", "toolCallId": call.id, "status": "in_progress"}));
    // A cancel while a command runs ends the command.
    let cancelled = Cell::new(false);
    let stop = || {
        cancelled.set(cancelled.get() || session.is_cancelled());
        cancelled.get()
    };
    let ran = if is_served {
        servers.call(&call.name, &given, &stop)
    } else {
        tools::run(call, cwd, &stop)
    };
    match ran {
        _ if cancelled.get() => Used::Cancelled,
        Ok(text) => Used::Gave(text),
        Err(why) => Used::Failed(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workroom::Workroom;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::mpsc;

    /// A model server that gives these answers (each a list of streamed events), one to a request.
    fn server(answers: Vec<Vec<Value>>) -> Setup {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for events in answers {
                let mut conn = BufReader::new(server.accept().unwrap().0);
                let (mut line, mut length) = (String::new(), 0);
                while line != "\r\n" {
                    line.clear();
                    conn.read_line(&mut line).unwrap();
                    if let Some(n) = line.strip_prefix("Content-Length: ") {
                        length = n.trim().parse().unwrap();
                    }
                }
                conn.read_exact(&mut vec![0; length]).unwrap();
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
                let events: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
                // The other side may have stopped the answer already.
                let _ = write!(conn.get_mut(), "{head}{events}");
            }
        });
        Setup {
            base: ("127.0.0.1".into(), port),
            chat_path: None,
            model: "m".into(),
            context: None,
            dir: PathBuf::new(),
        }
    }

    fn asks_for(calls: Value) -> Vec<Value> {
        vec![json!({"choices": [{"delta": {"tool_calls": calls}}]})]
    }

    /// A conversation with one message, answered by `setup`'s server: why its turn ended, and all its messages.
    fn answered(setup: &Setup, workroom: &Workroom) -> (&'static str, Vec<Value>) {
        let mut chat = Chat {
            cwd: Some("/nowhere".into()),
            messages: vec![json!({"role": "user", "content": "go"})],
            ..Chat::default()
        };
        let session = workroom.session("s");
        let stop = answer(setup, &mut chat, &mut Servers::default(), &session).unwrap();
        (stop, chat.messages)
    }

    #[test]
    fn a_call_the_server_gave_no_id_is_kept_under_the_one_its_answer_names() {
        let call = |i| json!({"index": i, "function": {"name": "no_such_tool", "arguments": "{}"}});
        let setup = server(vec![
            asks_for(json!([call(0), call(1)])),
            asks_for(json!([call(0)])),
            vec![json!({"choices": [{"delta": {"content": "done"}}]})],
        ]);
        let (_input, lines) = mpsc::channel();
        let (stop, messages) = answered(&setup, &Workroom::of(lines));
        assert_eq!(stop, "end_turn");
        let asked: Vec<&Value> = messages
            .iter()
            .filter_map(|m| m["tool_calls"].as_array())
            .flatten()
            .map(|c| &c["id"])
            .collect();
        let answered: Vec<&Value> = messages
            .iter()
            .filter(|m| m["role"] == "tool")
            .map(|m| &m["tool_call_id"])
            .collect();
        assert_eq!(asked, answered);
        assert_eq!(asked, ["call_1_0", "call_1_1", "call_4_0"]);
    }

    #[test]
    fn an_answer_stopped_while_it_asks_for_tools_leaves_no_call_without_an_answer() {
        let setup = server(vec![asks_for(json!([
            {"index": 0, "id": "a", "function": {"name": "read_file", "arguments": "{\"pa"}}
        ]))]);
        // It waits from the start, so it is seen after the first piece of the answer: the half call.
        let (input, lines) = mpsc::channel();
        input
            .send(json!({"method": "session/cancel"}).to_string())
            .unwrap();
        let (stop, messages) = answered(&setup, &Workroom::of(lines));
        assert_eq!(stop, CANCELLED);
        assert_eq!(messages, [json!({"role": "user", "content": "go"})]);
    }

    #[test]
    fn a_servers_own_part_of_a_call_is_kept_whole_or_ends_the_turn() {
        let (most, line) = (64 * 1024, 1 << 20);
        // The arguments of a call before it in the same piece, its own length (as long as its JSON is: the quotes count
        // too), and what is said when the turn ends. The last two pieces are longer than a line that is read.
        for (before, length, said) in [
            (0, most - 2, None),
            (0, most - 1, Some("`extra_content`")),
            (line, 10, Some("1 MB or more")),
            (0, 2 * line, Some("1 MB or more")),
        ] {
            let part = json!("s".repeat(length));
            let first = json!({"name": "no_such_tool", "arguments": "x".repeat(before)});
            let calls = json!([{"id": "a", "function": first}, {"id": "b", "extra_content": part,
                "function": {"name": "no_such_tool", "arguments": "{}"}}]);
            let done = vec![json!({"choices": [{"delta": {"content": "done"}}]})];
            let setup = server(vec![asks_for(calls), done]);
            let mut chat = Chat {
                cwd: Some("/nowhere".into()),
                messages: vec![json!({"role": "user", "content": "go"})],
                ..Chat::default()
            };
            let (_input, lines) = mpsc::channel();
            let session = Workroom::of(lines);
            let session = session.session("s");
            let ended = answer(&setup, &mut chat, &mut Servers::default(), &session);
            if let Some(said) = said {
                let why = ended.unwrap_err();
                assert!(why.contains(said), "{why}");
                assert!(why.contains("the turn ends here"), "{why}");
                assert_eq!(chat.messages.len(), 1);
                assert!(!chat.no_tools);
            } else {
                assert_eq!(ended, Ok("end_turn"));
                let call = &chat.messages[1]["tool_calls"][1];
                assert!(call["extra_content"] == part, "not as it came");
            }
        }
    }

    #[test]
    fn a_turn_ends_when_workroom_is_gone() {
        let setup = server(vec![vec![
            json!({"choices": [{"delta": {"content": "Hel"}}]}),
        ]]);
        let (input, lines) = mpsc::channel();
        drop(input);
        let workroom = Workroom::of(lines);
        assert_eq!(answered(&setup, &workroom).0, CANCELLED);
        assert_eq!(workroom.next(), None);
    }

    #[test]
    fn a_call_that_waits_is_made_after_those_asked_for_beside_it() {
        let calls = |names: &[&str]| -> Vec<tools::Call> {
            let one = |n: &&str| tools::Call {
                name: n.to_string(),
                ..Default::default()
            };
            names.iter().map(one).collect()
        };
        let mixed = [
            "mcp__workroom__ask_user",
            "mcp__workroom__memory_write",
            "mcp__docs__wait_for",
            "mcp__workroom__wait_for",
            "mcp__workroom__memory_write",
        ];
        assert_eq!(waiting_last(&calls(&mixed)), [1, 2, 4, 0, 3]);
        assert_eq!(waiting_last(&calls(&["write_file", "read_file"])), [0, 1]);
    }
}
