//! How `workroom task` asks the Workroom that runs on this machine: the page's own HTTP API, on the page's own port, as
//! this user. That is what lets it in without the page password (`api/mod.rs`, `own`), so there is no key to keep.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::Value;

use crate::settings::{self, Settings};

/// Longer than any request takes: a start makes a sandbox, a finish merges and runs the repository's hooks.
const ANSWER_WAIT: Duration = Duration::from_secs(15 * 60);
/// The most of an answer read.
const MOST: u64 = 64 << 20;

pub struct Client {
    at: SocketAddr,
    /// How long an answer may take.
    wait: Duration,
}

/// Why a request was not carried out.
#[derive(Debug)]
pub enum Refused {
    /// Nothing answered, or not all of an answer came.
    NoAnswer(String),
    /// Workroom said no, in its own words.
    Said(String),
}

impl Client {
    /// The Workroom at the port given, else at the address and port of the settings, as `workroom start` takes them.
    pub fn new(port: Option<&str>) -> Result<Client, String> {
        let settings = Settings::load()?;
        let port = match port {
            Some(p) => Some(p.parse().map_err(|_| "--port needs a number")?),
            None => None,
        };
        let port = settings::port(port, &settings)?;
        let host = match settings::host(None, &settings)? {
            // Listening on every address includes this machine's own.
            h if h.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            h => h,
        };
        Ok(Client {
            at: SocketAddr::new(host, port),
            wait: ANSWER_WAIT,
        })
    }

    /// For questions that are answered at once: one that takes longer than `wait` is given up.
    pub fn answered_within(self, wait: Duration) -> Client {
        Client { wait, ..self }
    }

    /// Where the page shows a task.
    pub fn page_of(&self, task: i64) -> String {
        format!("http://{}/#task-{task}", self.at)
    }

    pub fn get(&self, path: &str) -> Result<Value, Refused> {
        self.ask("GET", path, None)
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, Refused> {
        self.ask("POST", path, Some(body.to_string()))
    }

    fn ask(&self, method: &str, path: &str, body: Option<String>) -> Result<Value, Refused> {
        let at = self.at;
        let none = |why: String| {
            Refused::NoAnswer(format!(
                "no Workroom answers at {at} ({why}). Start it with `workroom start`, or name its port with --port N"
            ))
        };
        let mut conn = TcpStream::connect_timeout(&at, Duration::from_secs(5))
            .map_err(|e| none(e.to_string()))?;
        let body = body.unwrap_or_default();
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {at}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n",
            body.len()
        );
        let mut got = Vec::new();
        conn.set_read_timeout(Some(self.wait))
            .and_then(|()| conn.write_all(head.as_bytes()))
            .and_then(|()| conn.write_all(body.as_bytes()))
            .and_then(|()| conn.take(MOST).read_to_end(&mut got))
            .map_err(|e| none(e.to_string()))?;
        read_answer(&got).unwrap_or_else(|why| Err(none(why)))
    }
}

/// What an HTTP answer says: what was carried out, or why not. `Err`: it is not a whole answer of Workroom's.
fn read_answer(got: &[u8]) -> Result<Result<Value, Refused>, String> {
    let at = got
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("the connection ended before an answer")?;
    let head = String::from_utf8_lossy(&got[..at]);
    let body = &got[at + 4..];
    let length = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, n)| n.trim().parse::<usize>().ok());
    if length.is_some_and(|n| body.len() < n) {
        return Err("the connection ended in the middle of an answer".into());
    }
    let status = head.split(' ').nth(1).unwrap_or("");
    let said: Option<Value> = serde_json::from_slice(body).ok();
    Ok(match (status, said) {
        ("200", Some(v)) => Ok(v),
        (_, Some(v)) if v["error"].is_string() => {
            Err(Refused::Said(v["error"].as_str().unwrap_or("").to_string()))
        }
        _ => {
            return Err(format!(
                "what answers there is not Workroom: {}",
                head.lines().next().unwrap_or("")
            ))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_what_was_done_or_workrooms_own_words_for_why_not() {
        let whole = |status: &str, body: &str| {
            read_answer(
                format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
        };
        assert_eq!(whole("200 OK", r#"{"id":4}"#).unwrap().unwrap()["id"], 4);
        match whole("409 Conflict", r#"{"error":"this project is paused"}"#).unwrap() {
            Err(Refused::Said(why)) => assert_eq!(why, "this project is paused"),
            other => panic!("{other:?}"),
        }
        // Another program on the port, an answer cut short (Workroom restarts), and none.
        assert!(whole("200 OK", "<html>")
            .unwrap_err()
            .contains("not Workroom"));
        let cut = b"HTTP/1.1 200 OK\r\nContent-Length: 90\r\n\r\n{\"id\":4}";
        assert!(read_answer(cut).unwrap_err().contains("in the middle"));
        assert!(read_answer(b"").is_err());
    }
}
