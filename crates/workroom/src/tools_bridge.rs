//! `workroom-tools`: Workroom's own tools as a program, for an agent that takes no remote tools (MCP servers over
//! HTTP). The Agent Client Protocol asks every agent to take a tool server that is a program (stdio), and leaves
//! servers over HTTP to those that say they take them; so an agent that does not is given this one, and has the same
//! tools as every other.
//!
//! Inside a task's sandbox this program is shown at [`agent::mcp::WORKROOM_BRIDGE`] (`engine/session/shown.rs`), and
//! the agent program starts it. It speaks MCP on its standard input and output, one JSON message a line, and hands each request
//! to Workroom's own server as an HTTP client would: a POST to Workroom's own path (`proxy::LOCAL_PATH`) through the
//! sandbox's relay socket ([`fence::bwrap::SANDBOX_EGRESS_SOCK`]), which the session's proxy answers as that session's
//! agent and passes nowhere. It keeps nothing, decides nothing and reaches no other place; outside a task's sandbox
//! there is no such socket.
//!
//! - Requests run beside each other: a question that waits for the person holds up no other call.
//! - A request the agent cancels (`notifications/cancelled`), and every one still open when its input ends, has its
//!   connection closed: that is how Workroom learns that nobody waits for the answer any more (`proxy::Caller`).
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{json, Value};

/// The most of an answer read: a tool's own text is at most some thousands of characters.
const MOST: u64 = 4 * 1024 * 1024;
/// Longer than the longest call, `ask_user`, which waits 9 minutes for the person (`asking::ASK_WAIT`). Given up
/// sooner, the answer would reach nobody.
const WAIT: Duration = Duration::from_secs(25 * 60);

/// Is this program started under the name the sandbox shows it by, not as `workroom`?
pub fn called_so(argv0: Option<&str>) -> bool {
    let name = |p: &str| Path::new(p).file_name().map(|n| n.to_os_string());
    argv0.is_some_and(|a| name(a) == name(agent::mcp::WORKROOM_BRIDGE))
}

/// With one word, the id of a service: that service's tools, which Workroom answers for beside its own.
pub fn main(args: &[String]) -> ExitCode {
    main_at(Path::new(fence::bwrap::SANDBOX_EGRESS_SOCK), args)
}

/// The same through the socket at `sock`: for an agent with no sandbox, which finds it where it is on this machine.
pub fn main_at(sock: &Path, args: &[String]) -> ExitCode {
    let path = match args {
        [] => "mcp".to_string(),
        [id] if agent::mcp::id_ok(id).is_ok() => format!("mcp/{id}"),
        _ => {
            eprintln!("workroom-tools: give nothing, or the id of one tool");
            return ExitCode::from(2);
        }
    };
    serve(
        &path,
        std::io::stdin().lock(),
        &Arc::new(Mutex::new(std::io::stdout())),
        sock,
    );
    ExitCode::SUCCESS
}

/// The connection of each request that is not answered yet, by the request's id as JSON text; none for one that could
/// not be made. A request that is not in here any more was cancelled: its answer is not sent.
type Open = Arc<Mutex<HashMap<String, Option<UnixStream>>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Answer the requests of `input`, each at `path` through the socket at `sock`, on `out`, until the input ends.
fn serve<W: Write + Send + 'static>(
    path: &str,
    input: impl BufRead,
    out: &Arc<Mutex<W>>,
    sock: &Path,
) {
    let open: Open = Open::default();
    for line in input.lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = msg.get("id").filter(|id| !id.is_null());
        match (msg["method"].as_str(), id) {
            (Some("notifications/cancelled"), None) => {
                let key = msg["params"]["requestId"].to_string();
                if let Some(Some(conn)) = lock(&open).remove(&key) {
                    let _ = conn.shutdown(Shutdown::Both);
                }
            }
            (Some(_), Some(id)) => {
                let (id, key) = (id.clone(), id.to_string());
                let conn = UnixStream::connect(sock);
                let kept = conn.as_ref().ok().and_then(|c| c.try_clone().ok());
                lock(&open).insert(key.clone(), kept);
                let (open, out, path) = (open.clone(), out.clone(), path.to_string());
                std::thread::spawn(move || {
                    let answer = conn
                        .map_err(|e| e.to_string())
                        .and_then(|conn| post(conn, &path, &line))
                        .unwrap_or_else(|why| {
                            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603,
                                "message": format!("Workroom could not be asked: {why}")}})
                        });
                    if lock(&open).remove(&key).is_none() {
                        return;
                    }
                    let mut out = lock(&out);
                    let _ = writeln!(out, "{answer}").and_then(|()| out.flush());
                });
            }
            // Any other notification, or an answer to a request the server never makes: nothing to pass on.
            _ => {}
        }
    }
    for conn in lock(&open).values().flatten() {
        let _ = conn.shutdown(Shutdown::Both);
    }
}

/// One POST of `body` to Workroom's own server (`mcp`), or to what it answers for a service (`mcp/ID`), on a connection
/// to the sandbox's relay socket, and the JSON it answered.
pub fn post(mut conn: UnixStream, path: &str, body: &str) -> Result<Value, String> {
    let authority = proxy::LOCAL_AUTHORITY;
    conn.set_read_timeout(Some(WAIT))
        .map_err(|e| e.to_string())?;
    let head = format!(
        "POST {}{path} HTTP/1.1\r\nHost: {authority}\r\nContent-Type: application/json\r\nAccept: application/json\r\n\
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
    use std::os::unix::net::UnixListener;
    use std::sync::mpsc;

    /// A stand-in for the session's proxy: it answers a call of `now` at once, and one of `wait` never, saying when
    /// its connection was closed.
    fn stand_in(sock: &Path) -> mpsc::Receiver<String> {
        let listener = UnixListener::bind(sock).unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let mut from = std::io::BufReader::new(conn.try_clone().unwrap());
                    let mut length = 0;
                    let mut first = String::new();
                    from.read_line(&mut first).unwrap();
                    loop {
                        let mut line = String::new();
                        from.read_line(&mut line).unwrap();
                        if let Some(n) = line.strip_prefix("Content-Length: ") {
                            length = n.trim().parse().unwrap();
                        }
                        if line.trim().is_empty() {
                            break;
                        }
                    }
                    let mut body = vec![0; length];
                    from.read_exact(&mut body).unwrap();
                    let msg: Value = serde_json::from_slice(&body).unwrap();
                    if msg["method"] == "wait" {
                        tx.send("waiting".into()).unwrap();
                        let _ = from.read(&mut [0u8; 1]);
                        tx.send(format!("{} let go", msg["id"])).unwrap();
                        return;
                    }
                    let body = json!({"jsonrpc": "2.0", "id": msg["id"], "result": {"line": first.trim()}}).to_string();
                    let mut conn = conn;
                    let _ = write!(
                        conn,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });
        rx
    }

    /// The bridge on a pipe: what to write to it, and the lines it answers.
    fn bridge(sock: &Path) -> (std::io::PipeWriter, std::io::BufReader<std::io::PipeReader>) {
        let (input, to) = std::io::pipe().unwrap();
        let (from, out) = std::io::pipe().unwrap();
        let sock = sock.to_path_buf();
        std::thread::spawn(move || {
            serve(
                "mcp/far",
                std::io::BufReader::new(input),
                &Arc::new(Mutex::new(out)),
                &sock,
            );
        });
        (to, std::io::BufReader::new(from))
    }

    fn next(from: &mut impl BufRead) -> Value {
        let mut line = String::new();
        from.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    #[test]
    fn a_waiting_call_holds_up_no_other_and_a_cancelled_one_is_let_go() {
        let dir = testdir::TestDir::new("workroom", "tools-bridge");
        let sock = dir.path().join("s");
        let said = stand_in(&sock);
        let (mut to, mut from) = bridge(&sock);
        writeln!(to, r#"{{"jsonrpc":"2.0","id":"a","method":"wait"}}"#).unwrap();
        assert_eq!(said.recv().unwrap(), "waiting");
        writeln!(to, "not json").unwrap();
        writeln!(
            to,
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
        )
        .unwrap();
        writeln!(to, r#"{{"jsonrpc":"2.0","id":2,"method":"now"}}"#).unwrap();
        let answer = next(&mut from);
        assert_eq!(answer["id"], 2);
        assert_eq!(answer["result"]["line"], "POST /.workroom/mcp/far HTTP/1.1");
        writeln!(
            to,
            r#"{{"jsonrpc":"2.0","method":"notifications/cancelled","params":{{"requestId":"a"}}}}"#
        )
        .unwrap();
        assert_eq!(said.recv().unwrap(), "\"a\" let go");
        // The cancelled call is not answered: the next line is the next call's.
        writeln!(to, r#"{{"jsonrpc":"2.0","id":3,"method":"now"}}"#).unwrap();
        assert_eq!(next(&mut from)["id"], 3);
        // The input ends: what still waits is let go.
        writeln!(to, r#"{{"jsonrpc":"2.0","id":4,"method":"wait"}}"#).unwrap();
        assert_eq!(said.recv().unwrap(), "waiting");
        drop(to);
        assert_eq!(said.recv().unwrap(), "4 let go");
    }

    #[test]
    fn with_no_socket_each_request_is_answered_with_why() {
        let dir = testdir::TestDir::new("workroom", "tools-bridge-none");
        let (mut to, mut from) = bridge(&dir.path().join("none"));
        writeln!(to, r#"{{"jsonrpc":"2.0","id":1,"method":"tools/list"}}"#).unwrap();
        let answer = next(&mut from);
        assert!(answer["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("Workroom could not be asked"));
    }

    #[test]
    fn it_is_known_by_the_name_the_sandbox_shows_it_under() {
        assert!(called_so(Some(agent::mcp::WORKROOM_BRIDGE)));
        assert!(!called_so(Some("/usr/local/bin/workroom")));
        assert!(!called_so(Some("run-check")));
        assert!(!called_so(None));
    }
}
