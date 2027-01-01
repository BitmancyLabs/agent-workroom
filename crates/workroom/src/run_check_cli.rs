//! `run-check`: Workroom's `run_check` tool as a command, for an agent program that takes no remote tools (MCP servers
//! over HTTP), such as Pi through its ACP adapter. Inside a task's sandbox this program is shown at
//! [`FENCED_RUN_CHECK`], first on the PATH (`engine/session/shown.rs`), and the agent runs it from its shell:
//!
//! ```text
//! run-check [COMMAND...]        COMMAND's words joined by spaces; none runs the project's whole check
//! run-check --quick             the project's quick check, on what the task has changed so far
//! ```
//!
//! It asks the same tool the agent's MCP client would, on Workroom's own path (`proxy::LOCAL_PATH`) through the
//! sandbox's relay socket ([`fence::bwrap::SANDBOX_EGRESS_SOCK`]), which the session's proxy answers as that session's
//! agent and passes nowhere. So it can do nothing an agent with Workroom's tools cannot, and outside a task's sandbox
//! there is no such socket and it sends nothing anywhere. It prints what the tool says and ends with 0 when the run
//! passed (a quick check: found nothing), 1 when it failed (found something), 3 when nothing failed that could be seen
//! and it is not known to have passed, and 2 when it could not run or could not be asked.
use std::os::unix::net::UnixStream;
use std::process::ExitCode;

use serde_json::{json, Value};

/// Where a task's sandbox shows this program under the name the agent calls it by.
pub const FENCED_RUN_CHECK: &str = "/opt/workroom/bin/run-check";
/// The folder put first on the sandbox's PATH, so `run-check` is found by its name.
pub const FENCED_BIN_DIR: &str = "/opt/workroom/bin";
/// What it ends with for a run that is neither a pass nor a failure.
const UNSURE: u8 = 3;
const USAGE: &str = "usage: run-check [COMMAND...]   (no command: the project's whole check)\n       \
                     run-check --quick        (the project's quick check, on what this task has changed)";

/// Is this program started under the name `run-check` (the sandbox's bind), not `workroom`?
pub fn called_so(argv0: Option<&str>) -> bool {
    argv0
        .and_then(|a| std::path::Path::new(a).file_name())
        .is_some_and(|n| n == "run-check")
}

pub fn main(args: &[String]) -> ExitCode {
    main_at(
        std::path::Path::new(fence::bwrap::SANDBOX_EGRESS_SOCK),
        args,
    )
}

/// The same through the socket at `sock`: for an agent with no sandbox, which finds it where it is on this machine.
pub fn main_at(sock: &std::path::Path, args: &[String]) -> ExitCode {
    if args.first().is_some_and(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let (text, code) = outcome(to_the_end(arguments_of(args), |tool, arguments| {
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments}});
        ask(sock, &call.to_string())
    }));
    // How the run ended, passed or failed, is the command's output; that it could not be asked is an error.
    if code != 2 {
        println!("{text}");
    } else {
        eprintln!("{text}");
    }
    ExitCode::from(code)
}

/// What the tool is asked for, from this program's words.
fn arguments_of(args: &[String]) -> Value {
    if matches!(args, [one] if one == "--quick") {
        return json!({"quick": true});
    }
    let command = command_of(args);
    if command.trim().is_empty() {
        json!({})
    } else {
        json!({"command": command})
    }
}

/// Ask for the run, and wait for it to end: the tool comes back while a long run goes on, or waits in line, and
/// `wait_for` then gives its result. A shell command is over when its work is, so this one stays; it says on standard
/// error when its run waits for another, and for which. Who runs it has no `wait_for` to ask for more of the output with,
/// so it always asks for the long end.
fn to_the_end(
    mut arguments: Value,
    ask: impl Fn(&str, Value) -> Result<Value, String>,
) -> Result<Value, String> {
    arguments["output"] = json!("long");
    let mut answer = ask("run_check", arguments)?;
    let mut told = false;
    loop {
        let result = &answer["result"];
        let state = result["_meta"]["workroom/state"].as_str();
        let run = &result["_meta"]["workroom/run"];
        if !matches!(state, Some("running" | "waiting")) || !run.is_i64() {
            return Ok(answer);
        }
        if state == Some("waiting") && !told {
            told = true;
            eprintln!(
                "run-check: {}",
                result["content"][0]["text"].as_str().unwrap_or("it waits")
            );
        }
        let run = run.clone();
        answer = ask("wait_for", json!({"run": run, "output": "long"}))?;
    }
}

/// The command to run, from this program's words: one word as it is (`run-check "cargo test x"`, a whole command
/// line), more as the shell gave them, each quoted again where the shell would read it otherwise
/// (`run-check sh -c 'echo a; exit 3'`).
fn command_of(args: &[String]) -> String {
    if let [one] = args {
        return one.clone();
    }
    let plain = |a: &str| {
        !a.is_empty()
            && a.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c))
    };
    args.iter()
        .map(|a| {
            if plain(a) {
                a.clone()
            } else {
                format!("'{}'", a.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What to print, and the exit code, from the server's answer or why there was none.
fn outcome(answer: Result<Value, String>) -> (String, u8) {
    let v = match answer {
        Ok(v) => v,
        Err(why) => {
            return (
                format!(
                    "run-check: Workroom's run_check could not be asked ({why}). It answers only inside a Workroom \
                     task's sandbox whose project has a check."
                ),
                2,
            )
        }
    };
    if let Some(e) = v.get("error") {
        return (
            format!("run-check: {}", e["message"].as_str().unwrap_or("refused")),
            2,
        );
    }
    let result = &v["result"];
    let text: String = result["content"]
        .as_array()
        .map(|parts| parts.iter().filter_map(|p| p["text"].as_str()).collect())
        .unwrap_or_default();
    if result["isError"].as_bool() == Some(true) {
        return (format!("run-check: {text}"), 2);
    }
    let code = match result["_meta"]["workroom/state"].as_str() {
        Some("passed" | "nothing") => 0,
        Some("failed" | "found") => 1,
        Some("unsure") => UNSURE,
        _ => 2,
    };
    (text, code)
}

/// The answer to `body`, asked through the relay socket at `sock`.
fn ask(sock: &std::path::Path, body: &str) -> Result<Value, String> {
    let conn = UnixStream::connect(sock).map_err(|e| format!("{}: {e}", sock.display()))?;
    crate::tools_bridge::post(conn, "mcp", body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_known_by_the_name_the_sandbox_shows_it_under() {
        assert!(called_so(Some(FENCED_RUN_CHECK)));
        assert!(called_so(Some("run-check")));
        assert!(!called_so(Some("/usr/local/bin/workroom")));
        assert!(!called_so(None));
        assert!(FENCED_RUN_CHECK.starts_with(FENCED_BIN_DIR));
    }

    #[test]
    fn its_words_are_the_command_the_shell_was_given() {
        let w = |a: &[&str]| command_of(&a.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(w(&[]), "");
        assert_eq!(w(&["cargo test -p x name"]), "cargo test -p x name");
        assert_eq!(w(&["cargo", "test", "-p", "x"]), "cargo test -p x");
        assert_eq!(w(&["sh", "-c", "echo a; exit 3"]), "sh -c 'echo a; exit 3'");
        assert_eq!(w(&["echo", "it's", ""]), "echo 'it'\\''s' ''");
        let a = |a: &[&str]| arguments_of(&a.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(a(&["--quick"]), json!({"quick": true}));
        assert_eq!(a(&[]), json!({}));
        assert_eq!(a(&["ls", "--quick"]), json!({"command": "ls --quick"}));
    }

    #[test]
    fn its_exit_code_says_how_the_run_ended() {
        let said = |state: &str| {
            json!({"result": {"content": [{"type": "text", "text": "done"}], "isError": false,
                "_meta": {"workroom/state": state}}})
        };
        assert_eq!(outcome(Ok(said("passed"))), ("done".into(), 0));
        assert_eq!(outcome(Ok(said("failed"))), ("done".into(), 1));
        assert_eq!(outcome(Ok(said("unsure"))).1, 3);
        assert_eq!(outcome(Ok(said("nothing"))).1, 0);
        assert_eq!(outcome(Ok(said("found"))).1, 1);
        assert_eq!(outcome(Ok(said("error"))).1, 2);
        let refused =
            json!({"result": {"content": [{"type": "text", "text": "no check"}], "isError": true}});
        assert_eq!(outcome(Ok(refused)), ("run-check: no check".into(), 2));
        let (why, code) = outcome(Err("connection refused".into()));
        assert!(
            code == 2 && why.contains("inside a Workroom task's sandbox"),
            "{why}"
        );
    }

    #[test]
    fn it_stays_until_its_own_run_ended() {
        let stands = |state: &str| {
            json!({"result": {"content": [{"type": "text", "text": state}], "isError": false,
                "_meta": {"workroom/state": state, "workroom/run": 4}}})
        };
        let asked = std::cell::RefCell::new(Vec::new());
        let states = ["waiting", "running", "failed"];
        let end = to_the_end(json!({"command": "make"}), |tool, args| {
            asked.borrow_mut().push((tool.to_string(), args));
            Ok(stands(states[asked.borrow().len() - 1]))
        });
        assert_eq!(outcome(end), ("failed".into(), 1));
        let wait = ("wait_for".to_string(), json!({"run": 4, "output": "long"}));
        assert_eq!(
            asked.into_inner(),
            vec![
                (
                    "run_check".to_string(),
                    json!({"command": "make", "output": "long"})
                ),
                wait.clone(),
                wait
            ]
        );
    }

    #[test]
    fn outside_a_sandbox_it_sends_nothing() {
        // No relay socket there: nothing is asked, and nothing waits.
        let why = ask(
            std::path::Path::new("/nonexistent/workroom/relay.sock"),
            "{}",
        )
        .unwrap_err();
        assert!(why.contains("relay.sock"), "{why}");
        assert!(fence::bwrap::SANDBOX_EGRESS_SOCK.starts_with("/run/workroom/"));
    }
}
