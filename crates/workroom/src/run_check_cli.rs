//! `run-check`: Workroom's `run_check` tool as a command, for an agent program that takes no remote tools (MCP servers
//! over HTTP), such as Pi through its ACP adapter. Inside a task's sandbox this program is shown at
//! [`FENCED_RUN_CHECK`], first on the PATH (`session.rs`), and the agent runs it from its shell:
//!
//! ```text
//! run-check [COMMAND...]        COMMAND's words joined by spaces; none runs the project's whole check
//! ```
//!
//! It asks the same tool the agent's MCP client would, on Workroom's own path (`proxy::LOCAL_PATH`) through the
//! sandbox's relay socket ([`fence::bwrap::SANDBOX_EGRESS_SOCK`]), which the session's proxy answers as that session's
//! agent and passes nowhere. So it can do nothing an agent with Workroom's tools cannot, and outside a task's sandbox
//! there is no such socket and it sends nothing anywhere. It prints what the tool says and ends with 0 when the run
//! passed, 1 when it failed, and 2 when it could not run or could not be asked.
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::process::ExitCode;
use std::time::Duration;

use serde_json::{json, Value};

/// Where a task's sandbox shows this program under the name the agent calls it by.
pub const FENCED_RUN_CHECK: &str = "/opt/workroom/bin/run-check";
/// The folder put first on the sandbox's PATH, so `run-check` is found by its name.
pub const FENCED_BIN_DIR: &str = "/opt/workroom/bin";
/// Longer than the longest run: the prepare step and the command may each take `check_fix::RUN_CHECK_LIMIT` (9
/// minutes), with the sandbox's making around them. Given up sooner, the run would go on with no one waiting for it.
const WAIT: Duration = Duration::from_secs(25 * 60);
/// The most of an answer read: the tool's own text is at most some thousands of characters.
const MOST: u64 = 4 * 1024 * 1024;
const USAGE: &str = "usage: run-check [COMMAND...]   (no command: the project's whole check)";

/// Is this program started under the name `run-check` (the sandbox's bind), not `workroom`?
pub fn called_so(argv0: Option<&str>) -> bool {
    argv0
        .and_then(|a| std::path::Path::new(a).file_name())
        .is_some_and(|n| n == "run-check")
}

pub fn main(args: &[String]) -> ExitCode {
    if args.first().is_some_and(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let command = command_of(args);
    let mut arguments = json!({});
    if !command.trim().is_empty() {
        arguments["command"] = json!(command);
    }
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "run_check", "arguments": arguments}});
    let answer = ask(
        std::path::Path::new(fence::bwrap::SANDBOX_EGRESS_SOCK),
        &call.to_string(),
    );
    let (text, code) = outcome(answer);
    // How the run ended, passed or failed, is the command's output; that it could not be asked is an error.
    if code < 2 {
        println!("{text}");
    } else {
        eprintln!("{text}");
    }
    ExitCode::from(code)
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
        Some("passed") => 0,
        Some("failed") => 1,
        _ => 2,
    };
    (text, code)
}

/// One POST of `body` to Workroom's own path through the relay socket at `sock`, and the JSON it answered.
fn ask(sock: &std::path::Path, body: &str) -> Result<Value, String> {
    let mut conn = UnixStream::connect(sock).map_err(|e| format!("{}: {e}", sock.display()))?;
    let authority = proxy::LOCAL_AUTHORITY;
    conn.set_read_timeout(Some(WAIT))
        .map_err(|e| e.to_string())?;
    let head = format!(
        "POST {}mcp HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\nAccept: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        proxy::LOCAL_PATH,
        body.len()
    );
    conn.write_all(head.as_bytes())
        .and_then(|()| conn.write_all(body.as_bytes()))
        .map_err(|e| format!("could not send: {e}"))?;
    let mut got = Vec::new();
    conn.take(MOST)
        .read_to_end(&mut got)
        .map_err(|e| format!("no answer: {e}"))?;
    let at = got
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("an answer with no end to its head")?;
    let status = String::from_utf8_lossy(&got[..at]);
    let line = status.lines().next().unwrap_or_default();
    if line.split(' ').nth(1) != Some("200") {
        return Err(format!("the answer was {line}"));
    }
    serde_json::from_slice(&got[at + 4..]).map_err(|e| format!("an answer that is not JSON: {e}"))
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
    }

    #[test]
    fn its_exit_code_says_how_the_run_ended() {
        let said = |state: &str| {
            json!({"result": {"content": [{"type": "text", "text": "done"}], "isError": false,
                "_meta": {"workroom/state": state}}})
        };
        assert_eq!(outcome(Ok(said("passed"))), ("done".into(), 0));
        assert_eq!(outcome(Ok(said("failed"))), ("done".into(), 1));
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
