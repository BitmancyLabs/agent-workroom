//! How `workroom task` asks the Workroom that runs on this machine: the page's own HTTP API, on the page's own port, as
//! this user. That is what lets it in without the page password (`api/mod.rs`, `own`), so there is no key to keep.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::engine::whose_move::Driver;
use crate::settings::{self, Settings};

/// Longer than any request takes: a start makes a sandbox, a finish merges and runs the repository's hooks.
const ANSWER_WAIT: Duration = Duration::from_secs(15 * 60);
/// For a request whose end [`Client::post_in_line`] looks after itself: a year.
const NO_END: Duration = Duration::from_secs(365 * 24 * 60 * 60);
/// How often it looks.
const LOOK: Duration = Duration::from_secs(1);
/// The most of an answer read.
const MOST: u64 = 64 << 20;

pub struct Client {
    at: SocketAddr,
    /// How long an answer may take.
    wait: Duration,
    /// Who asks, when that is said (`engine::whose_move::Driver`), as the header's value.
    driver: Option<String>,
}

/// Letters, digits and a few marks as they are, all else as `%XX`: a name in any alphabet fits in a header.
fn encoded(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b':' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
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
            driver: None,
        })
    }

    /// Say with each request who asks.
    pub fn driven_by(self, driver: &Driver) -> Client {
        Client {
            driver: Some(encoded(&driver.kept())),
            ..self
        }
    }

    /// For questions that are answered at once: one that takes longer than `wait` is given up.
    pub fn answered_within(self, wait: Duration) -> Client {
        Client { wait, ..self }
    }

    /// Where the page shows a task.
    pub fn page_of(&self, task: i64) -> String {
        self.page_at(&format!("task-{task}"))
    }

    /// The page at one of its own places, such as `task-7`.
    pub fn page_at(&self, place: &str) -> String {
        format!("http://{}/#{place}", self.at)
    }

    pub fn get(&self, path: &str) -> Result<Value, Refused> {
        self.ask("GET", path, None)
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, Refused> {
        self.ask("POST", path, Some(body.to_string()))
    }

    /// [`Client::post`] of what may have to wait for room on the machine first, for as long as that takes. `waits` is
    /// asked about every second whether it does; that time is none of the time the answer may take.
    pub fn post_in_line(
        &self,
        path: &str,
        body: &Value,
        mut waits: impl FnMut() -> bool,
    ) -> Result<Value, Refused> {
        let (tell, told) = mpsc::channel();
        let asks = Client {
            at: self.at,
            wait: NO_END,
            driver: self.driver.clone(),
        };
        let (path, body) = (path.to_string(), body.clone());
        std::thread::spawn(move || tell.send(asks.post(&path, &body)));
        let mut since = Instant::now();
        loop {
            match told.recv_timeout(LOOK) {
                Ok(answer) => return answer,
                Err(mpsc::RecvTimeoutError::Timeout) if waits() => since = Instant::now(),
                Err(mpsc::RecvTimeoutError::Timeout) if since.elapsed() < self.wait => {}
                Err(_) => {
                    return Err(Refused::NoAnswer(
                        "Workroom has not answered for too long. It may still be at it: look at the task's page".into(),
                    ))
                }
            }
        }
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
        let who = self
            .driver
            .as_ref()
            .map_or(String::new(), |d| format!("Workroom-Driver: {d}\r\n"));
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {at}\r\nUser-Agent: workroom\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             {who}Connection: close\r\n\r\n",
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
            let mut why = v["error"].as_str().unwrap_or("").to_string();
            // The notice of a key (`api/key_notice.rs`): what the page has buttons for is said here.
            if v["api"]["key"].is_object() {
                why.push_str(
                    " Nothing was sent. Take it out, or add --anyway to send it as it is.",
                );
            }
            Err(Refused::Said(why))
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
    fn a_wait_for_room_is_none_of_the_time_an_answer_may_take() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        // Answers once the client has looked three times, three seconds in, a client that gives an answer one and a half.
        let looks = Arc::new(AtomicUsize::new(0));
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = Client {
            at: server.local_addr().unwrap(),
            wait: Duration::from_millis(1500),
            driver: None,
        };
        let seen = Arc::clone(&looks);
        std::thread::spawn(move || {
            for mut conn in server.incoming().flatten() {
                let seen = Arc::clone(&seen);
                std::thread::spawn(move || {
                    // The whole request, which comes in pieces: closed with some of it unread, the connection is reset.
                    let (mut got, mut part) = (Vec::new(), [0; 4096]);
                    while !got.ends_with(b"\r\n\r\nnull") {
                        match conn.read(&mut part) {
                            Ok(n) if n > 0 => got.extend_from_slice(&part[..n]),
                            _ => return,
                        }
                    }
                    while seen.load(Ordering::SeqCst) < 3 {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    let _ = conn
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}");
                });
            }
        });
        let ask = |waits: bool| {
            looks.store(0, Ordering::SeqCst);
            client.post_in_line("/", &Value::Null, || {
                if waits {
                    looks.fetch_add(1, Ordering::SeqCst);
                }
                waits
            })
        };
        assert_eq!(ask(true).unwrap()["ok"], true);
        assert!(matches!(ask(false), Err(Refused::NoAnswer(_))));
    }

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
        let notice =
            r#"{"error":"This looks like a key.","api":{"key":{"found":[{"key":"made-up"}]}}}"#;
        match whole("409 Conflict", notice).unwrap() {
            Err(Refused::Said(why)) => assert!(
                why.starts_with("This looks like a key. Nothing was sent.")
                    && why.contains("--anyway")
                    && !why.contains("made-up"),
                "{why}"
            ),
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
