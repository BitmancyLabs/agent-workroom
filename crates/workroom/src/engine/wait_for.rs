//! `wait_for`: the one tool of Workroom's an agent waits in, for something slow it asked for before.
//!
//! The rule all of Workroom's tools keep: what takes long goes on by itself, and the call that asked for it comes back
//! within seconds ([`check_line::HELD`]), so nothing else the agent asked for at the same time waits for it. The
//! agent then waits here, when it has nothing else to do: for a run of a check (`run_check`), or for another agent's
//! answer (`send_message` with `wait_seconds`), or for a call of a service's tool (`services/`). Three tools stay open for longer, while the person decides:
//! `ask_user`, whose answer is what it is for, and `web_search` and `read_web_page`, which are asked about first
//! and then stay open while the web answers (`web.rs`).
//!
//! The tools that change nothing say so to the agent program ([`mark`]): one that runs only such calls side by side
//! (Claude Code) then does. A tool that saves something never says so, though the program holds it back behind a call
//! that is open: it would be untrue, and two saves of one file would no longer be sent in their order.

use super::*;

/// Workroom's tools that change nothing of the person's, the project's or another agent's. `run_check` works on a
/// copy, with no network. `read_messages` is not one: what it gives is not given again.
const CHANGE_NOTHING: [&str; 15] = [
    "agent_notes",
    "read_skill",
    "list_peers",
    "list_sessions",
    "read_session",
    "search_sessions",
    "memory_list",
    "memory_read",
    "project_files",
    "project_file_read",
    "read_office_file",
    "project_status",
    "task_summary",
    "run_check",
    "wait_for",
];

/// Say of a tool that it changes nothing, when that is so (MCP's `readOnlyHint`).
pub(super) fn mark(tool: &mut Value) {
    if tool["name"]
        .as_str()
        .is_some_and(|n| CHANGE_NOTHING.contains(&n))
    {
        tool["annotations"] = json!({"readOnlyHint": true});
    }
}

/// The tool, as `tools/list` gives it: for `runs` of a check, for answers to `messages`, or both; waiting at most
/// `most` seconds in one call. With `calls`, for a slow call of a service's tool too.
pub(super) fn wait_tool(runs: bool, messages: bool, calls: bool, most: i64) -> Value {
    let mut what = Vec::new();
    let mut properties = json!({
        "seconds": {"type": "integer", "minimum": 1, "maximum": most, "description": format!("wait at most this long ({most} when not given)")},
    });
    if runs {
        what.push("the result of a run of run_check (run)");
        properties["run"] =
            json!({"type": "integer", "description": "the run's number, as run_check gave it"});
        properties["output"] = json!({"type": "string", "enum": ["long"], "description": "with run: \"long\" gives the long end of its output if it passed too, where you get a short one otherwise"});
    }
    if messages {
        what.push("the answer to a message you sent with needs_reply (message)");
        properties["message"] = json!({"type": "integer", "description": "the id of your message, as send_message gave it"});
    }
    if calls {
        what.push("the result of a call of a service's tool that takes long (call)");
        properties["call"] =
            json!({"type": "integer", "description": "the call's number, as the tool gave it"});
    }
    let beside = if runs {
        " A wait for a run also comes back when another of your runs has ended without passing, and says which."
    } else {
        ""
    };
    json!({
        "name": "wait_for",
        "description": format!("Wait for something slow you asked for before: {}. Give one. It comes back as soon as it is there, or after {most} seconds saying that it is not over yet; then call it again.{beside} Call it when you have nothing else to do: calls you make after it in the same step may wait until it is back.", what.join(", or ")),
        "inputSchema": {"type": "object", "properties": properties, "additionalProperties": false},
    })
}

/// What a call of `wait_for` came back with: the words, how a run stands (for a program that goes by it), and what
/// to do once the agent has it.
pub(super) struct Waited {
    pub text: String,
    pub run: Option<(i64, &'static str)>,
    /// The result of a service's tool, given as it is in place of the words.
    pub result: Option<Value>,
    pub sent: proxy::Sent,
}

impl Engine {
    /// `wait_for`, called by the agent of `task_id` in its turn `turn_id`.
    pub(super) fn wait_for(
        self: &Arc<Self>,
        (sid, task_id): (i64, i64),
        turn_id: i64,
        args: &Value,
        caller: proxy::Caller,
    ) -> R<Waited> {
        let most = self.wait_most(task_id);
        let seconds = match &args["seconds"] {
            Value::Null => most,
            v => v
                .as_i64()
                .filter(|s| (1..=most).contains(s))
                .ok_or_else(|| no(400, format!("seconds is a whole number from 1 to {most}")))?,
        };
        let long = check_fix::long_asked(args)?;
        let of = |key: &str| args[key].as_i64();
        match (of("run"), of("message"), of("call")) {
            (None, Some(_), None) | (None, None, Some(_)) if long => Err(no(
                400,
                "output \"long\" goes with run alone: a message or a call has no long end to ask for",
            )),
            (Some(n), None, None) => {
                let most = Duration::from_secs(seconds as u64);
                let (text, state) =
                    self.wait_for_run((task_id, turn_id), (n, long), most, &caller)?;
                Ok(Waited {
                    text,
                    run: Some((n, state)),
                    result: None,
                    sent: proxy::Sent::default(),
                })
            }
            (None, Some(id), None) => {
                let (text, sent) = self.wait_for_answer(task_id, turn_id, id, seconds, caller)?;
                Ok(Waited {
                    text,
                    run: None,
                    result: None,
                    sent,
                })
            }
            (None, None, Some(n)) => {
                let most = Duration::from_secs(seconds as u64);
                let (what, result) = self.wait_for_call(sid, turn_id, n, most, &caller)?;
                Ok(Waited {
                    text: format!("Call {n}, {what}, is not over yet. Wait for it again."),
                    run: None,
                    result,
                    sent: proxy::Sent::default(),
                })
            }
            _ => Err(no(
                400,
                "give one of run (a run's number), message (the id of a message of yours) and call (a call's number)",
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_tool_that_changes_nothing_says_so() {
        let marked = |name: &str| {
            let mut tool = json!({ "name": name });
            mark(&mut tool);
            tool["annotations"]["readOnlyHint"] == true
        };
        for name in CHANGE_NOTHING {
            assert!(marked(name), "{name}");
        }
        for name in [
            "memory_write",
            "memory_delete",
            "project_file_save",
            "send_message",
            "read_messages",
            "start_task",
            "restart_task",
            "send_back_task",
            "end_task",
            "propose_task",
            "suggest_note",
            "suggest_skill",
            "pull_request_text",
            "ask_for_folder",
            "bring_in_newest",
        ] {
            assert!(!marked(name), "{name}");
        }
    }

    #[test]
    fn the_tool_names_only_what_the_agent_can_wait_for() {
        let props = |t: &Value| t["inputSchema"]["properties"].clone();
        let both = wait_tool(true, true, false, messages::MAX_WAIT);
        assert!(props(&both)["run"].is_object() && props(&both)["message"].is_object());
        let one = wait_tool(false, true, false, 50);
        assert!(props(&one)["run"].is_null() && props(&one)["seconds"]["maximum"] == 50);
        assert!(props(&one)["call"].is_null());
        let says = |t: &Value| {
            t["description"]
                .as_str()
                .unwrap()
                .contains("another of your runs")
        };
        assert!(says(&both) && !says(&one));
        assert!(props(&wait_tool(false, false, true, 50))["call"].is_object());
    }
}
