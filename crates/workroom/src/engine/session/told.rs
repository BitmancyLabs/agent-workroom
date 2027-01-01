//! What the person reads of an agent's sandbox: the lines in the conversation, and the entry `session.sandbox` in the
//! record.
//!
//! Area: Turns.

use super::making::{Made, Making};
use super::shown::Shown;
use super::*;

/// What stands between the agent and its sign-in.
pub(super) fn wall_lines(making: &Making, shown: &Shown) -> Vec<String> {
    let (agent, sign_in) = (&making.agent, &shown.sign_in);
    let not_taken_out = &shown.not_taken_out;
    if making.is_open {
        vec!["wall: none: the agent's own commands and tools can read its sign-in, and every other file of yours".into()]
    } else if making.claude {
        let mut lines = wall::lines(wall::replaced_by(&agent.extra_ro));
        if sign_in.is_some() {
            lines.push("sign-in: shown from Workroom's data folder; when another Claude session renews it during a turn, the agent is shown the new one".into());
        } else if let Some(why) = not_taken_out {
            lines.push(format!("sign-in: the file itself is shown, so a renewal by another Claude session during a turn ends the turn's sign-in, and Workroom starts the turn again once ({why})"));
        }
        lines
    } else {
        let scope = crate::machine_checks::ptrace_guard().scope_text();
        acp_wall_lines(
            agent.kind.name(),
            agent.login_file.is_some(),
            sign_in.is_some(),
            not_taken_out.as_deref(),
            wall::replaced_by_at(&agent.extra_ro, entry::FENCED_LOGIN_DIR),
            scope.as_deref(),
        )
    }
}

/// The repositories the agent has, and its tools.
fn work_lines(
    making: &Making,
    made: &Made,
    git_view: &Option<(PathBuf, PathBuf)>,
    tools: &[String],
    lines: &mut Vec<String>,
) {
    let (agent, is_open) = (&making.agent, making.is_open);
    let place = if is_open {
        "with no sandbox"
    } else {
        "inside this sandbox"
    };
    lines.push(match git_view {
        Some((view, _)) if is_open => format!(
            "git: a copy of the task's repository at {}, named by the work copy's .git file. Workroom commits the \
             work, as before; nothing keeps the agent from the project's own repository",
            view.display()
        ),
        Some((view, _)) => format!(
            "git: the task's repository, read-only at {} (named by the work copy's .git file): its branches, history and an index of the \
             commit the work copy holds, brought up to date before each turn; git status, diff and log work there, \
             and nothing in it can be changed. Workroom commits the work, as before",
            view.display()
        ),
        None => "git: none (a quick chat, or a repository whose objects were not found)".into(),
    });
    lines.extend(made.parts.iter().map(|part| {
        format!(
            "other project: a copy of the task's work in {}, at {}, which comes back to its own branch there",
            part.project,
            part.here()
        )
    }));
    lines.extend(tools.iter().cloned());
    let mcp: Vec<String> = agent
        .mcp
        .iter()
        .map(|m| match (&m.server.transport, &m.bind) {
            (agent::mcp::Transport::Http { url, .. }, _) => format!(
                "tool (MCP server) {}: the service {url}, which Workroom calls itself for each call you allow{}",
                m.server.id,
                if is_open { "" } else { "; this sandbox does not reach it" }
            ),
            (_, Some((src, dst))) if !is_open => format!(
                "tool (MCP server) {}: the program {src}, read-only at {dst}, run {place}",
                m.server.id
            ),
            (_, Some((src, _))) => {
                format!("tool (MCP server) {}: the program {src}, run {place}", m.server.id)
            }
            (_, None) => format!(
                "tool (MCP server) {}: the program {}, run {place}",
                m.server.id, m.command
            ),
        })
        .collect();
    lines.extend(mcp.iter().cloned());
}

/// What the agent reaches: its places, and the account's own model server.
fn network_lines(making: &Making, lines: &mut Vec<String>) {
    let (agent, claude, is_open) = (&making.agent, making.claude, making.is_open);
    if making.agent_alone() {
        let opened = agent.commands_reach();
        lines.push(format!(
            "network: only the agent program itself reaches its places, by the very process Workroom started; a \
             command it runs, or a tool that is a program, reaches {}",
            match (opened.is_empty(), claude) {
                (true, _) => "none of them".to_string(),
                (false, false) => format!("only {}", opened.join(", ")),
                (false, true) => format!(
                    "only {} (a tool), or nothing (a command)",
                    opened.join(", ")
                ),
            }
        ));
    }
    match &agent.server {
        Some(server) if server.key.is_some() => lines.push(format!(
            "key: this agent reaches only {}, through Workroom's proxy, which adds your key outside the \
             sandbox (header {}); the sandbox holds a placeholder and no sign-in",
            server.base_url(),
            server.key.as_ref().map_or("", |k| k.header.as_str())
        )),
        Some(server) if is_open => lines.push(format!(
            "model: {} on your own server {}; no sign-in is given to it",
            server.model,
            server.base_url()
        )),
        Some(server) => lines.push(format!(
            "model: {} on your own server {}, the only place this agent reaches; no sign-in is shown to it{}",
            server.model,
            server.base_url(),
            if server.password.is_some() {
                ". The server's password is added by Workroom's proxy, outside the sandbox, which holds a placeholder"
            } else {
                ""
            }
        )),
        None => {}
    }
}

/// The account's model server, for the record.
fn server_entry(making: &Making) -> Option<Value> {
    making.agent.server.as_ref().map(|s| match &s.key {
        // That a key is added, and in which header. Nothing of the key.
        Some(key) => json!({"address": s.base_url(), "model": s.model, "key_header": key.header,
            "key": "added by the proxy, outside the sandbox"}),
        None => {
            let mut told = json!({"address": s.base_url(), "model": s.model});
            if let Some(tokens) = s.context_tokens {
                told["context_tokens"] = json!(tokens.get());
            }
            if s.password.is_some() {
                told["password"] = json!("added by the proxy, outside the sandbox");
            }
            told
        }
    })
}

impl Engine {
    /// Workroom's own tools, and the browsers.
    fn own_tool_lines(
        &self,
        making: &Making,
        shown: &Shown,
        fence: &Session,
        lines: &mut Vec<String>,
    ) {
        let (is_open, browsers) = (making.is_open, making.browsers);
        let (shown_browsers, run_check_cmd) = (&shown.shown_browsers, shown.run_check_cmd);
        let tools_at = if is_open {
            "as a program of the session's".to_string()
        } else {
            format!("at {}", agent::mcp::WORKROOM_URL)
        };
        if making.with_messages {
            lines.push(format!(
                "messages: Workroom's own tools (list_peers, send_message, read_messages) {tools_at}, answered by Workroom{}",
                if is_open {
                    ""
                } else {
                    " through this sandbox's proxy, which reaches no other place for them"
                }
            ));
        }
        if self.check_tool_for(making.task_id) {
            let command = if run_check_cmd {
                format!(
                    "; the same as a command at {} (`run-check [--quick | COMMAND]`)",
                    fence.here(crate::run_check_cli::FENCED_RUN_CHECK)
                )
            } else {
                String::new()
            };
            lines.push(format!(
                "check: Workroom's own tool run_check {tools_at}, which runs the project's check, its quick check, or one \
                 command of the agent's, on the work copy as it is, in the check's sandbox with what you let the check \
                 use{command}"
            ));
        }
        match (&shown_browsers.browsers, &shown_browsers.path_front) {
            (Some(b), _) if is_open => lines.push(format!(
                "browsers: this machine's Playwright browsers, {b} (PLAYWRIGHT_BROWSERS_PATH), since the project's check \
                 uses a browser"
            )),
            (Some(b), front) => lines.push(format!(
                "browsers: this machine's Playwright browsers, read-only at {b} (PLAYWRIGHT_BROWSERS_PATH){}, and \
                 /etc/fonts, since the project's check uses a browser; they reach no more of the network than the agent \
                 does",
                front.as_ref().map_or(String::new(), |f| format!(", with its Chromium first on the PATH ({f})"))
            )),
            (None, _) if browsers => lines.push(
                "browsers: none: the project's check uses a browser, and this machine has no Playwright browsers \
                 (npx playwright install chromium)"
                    .into(),
            ),
            (None, _) => {}
        }
        if making.with_ask {
            lines.push(format!(
                "questions: Workroom's own tool ask_user {tools_at}, which shows the agent's question to you and gives it \
                 your answer"
            ));
        }
    }

    /// Say what was made, in the conversation and in the record.
    pub(super) fn tell_what_was_made(
        &self,
        making: &Making,
        shown: &Shown,
        made: &Made,
        wall_lines: Vec<String>,
        git_view: &Option<(PathBuf, PathBuf)>,
    ) {
        let (sid, task_id, agent) = (making.sid, making.task_id, &making.agent);
        let (claude, is_open) = (making.claude, making.is_open);
        let handed = &made.handed;
        let mut lines = made.fence.describe().map(|d| d.lines).unwrap_or_default();
        if let Runs::Held(why) = making.runs {
            lines.push(format!("sandbox: on: {}", why.why()));
        }
        lines.extend(wall_lines.iter().cloned());
        let tools: Vec<String> = shown
            .tools
            .iter()
            .map(|(src, dst)| match is_open {
                true => format!("tools: {src}"),
                false => format!("tools: {src}, read-only at {dst}"),
            })
            .collect();
        work_lines(making, made, git_view, &tools, &mut lines);
        self.own_tool_lines(making, shown, &made.fence, &mut lines);
        let network = agent.reaches();
        network_lines(making, &mut lines);
        let left_out: Vec<Value> = handed
            .left_out
            .iter()
            .map(|(p, why)| json!([p, why]))
            .collect();
        let ready = if is_open {
            format!(
                "No sandbox, as you chose for this project: the agent runs as you, on this computer. {} files handed in. \
                 Network: open.",
                handed.files
            )
        } else {
            format!(
                "Sandbox ready ({}). {} files handed in. Network: {}.",
                Backend::Bwrap.label(),
                handed.files,
                if network.is_empty() {
                    "none".to_string()
                } else {
                    format!("only {}", network.join(", "))
                }
            )
        };
        self.emit(task_id, sid, "note", json!({"text": ready, "lines": lines}));
        // Nothing holds the network of an agent with no sandbox, and Workroom does not see it.
        let not_held = is_open.then(|| json!("open: not held, and not seen by Workroom"));
        let held_to = |places: Vec<String>| not_held.clone().unwrap_or(json!(places));
        self.note(
            task_id,
            "workroom",
            "session.sandbox",
            json!({
                "session": sid, "backend": if is_open { Backend::None.label() } else { Backend::Bwrap.label() }, "scope": made.scoped, "network": held_to(network),
                "commands_network": held_to(if claude { Vec::new() } else { agent.commands_reach() }),
                "tools_network": held_to(agent.commands_reach()),
                "work": if making.access.read_only() { "read-only" } else { "writable" },
                "model_server": server_entry(making),
                "sign_in": match (&agent.login_file, &shown.sign_in) {
                    (None, _) => "none",
                    (Some(_), None) if is_open => "the agent program's own sign-in file, used where it is",
                    (Some(_), Some(_)) => "the agent program's own sign-in file, shown read-only until its conversation is open",
                    (Some(_), None) => "the agent program's own sign-in file, bound read-only",
                },
                "handed_in": {"files": handed.files, "dirs": handed.dirs, "bytes": handed.bytes, "left_out": left_out},
                "fence": lines, "wall": wall_lines, "tools": tools,
                "mcp": agent.mcp.iter().map(|m| m.server.json()).collect::<Vec<_>>(),
                "messages": making.messages,
            }),
        );
    }
}
