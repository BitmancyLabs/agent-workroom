//! One request to the model server and its answer, in plain HTTP: the bytes. What they mean is in `api.rs`.

use crate::api::{event_parts, whole_answer, Failed, Part, Style, CANCELLED};
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};

/// The most of a server's refusal said back, in bytes.
const MOST_SAID: usize = 600;
/// The longest line read from the server.
const MOST_LINE: usize = 1 << 20;

/// A request being answered on a thread of its own: its pieces come out of `parts`, the last of them [`Part::Done`].
pub(super) struct Request {
    pub(super) parts: mpsc::Receiver<Part>,
    stopped: Arc<AtomicBool>,
    conn: Arc<Mutex<Option<TcpStream>>>,
}

impl Request {
    pub(super) fn send(base: &(String, u16), style: Style, path: &str, body: &Value) -> Request {
        let (tx, parts) = mpsc::channel::<Part>();
        let stopped = Arc::new(AtomicBool::new(false));
        let conn = Arc::new(Mutex::new(None));
        let wire = Wire {
            base: base.clone(),
            style,
            path: path.to_string(),
            body: body.to_string(),
            parts: tx,
            stopped: stopped.clone(),
            conn: conn.clone(),
        };
        std::thread::spawn(move || {
            let done = wire.ask();
            let _ = wire.parts.send(Part::Done(done));
        });
        Request {
            parts,
            stopped,
            conn,
        }
    }

    /// Ends the answer: the connection is closed, whatever the server was about to say.
    pub(super) fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(c) = self.conn.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = c.shutdown(Shutdown::Both);
        }
    }
}

/// The thread's side of a [`Request`].
struct Wire {
    base: (String, u16),
    style: Style,
    path: String,
    body: String,
    parts: mpsc::Sender<Part>,
    stopped: Arc<AtomicBool>,
    conn: Arc<Mutex<Option<TcpStream>>>,
}

impl Wire {
    /// Sends the request and reads its answer, piece by piece, until it ends or is stopped. Gives why it ended.
    fn ask(&self) -> Result<&'static str, Failed> {
        let conn = self
            .send()
            .map_err(|e| Failed::Said(format!("could not reach the model server: {e}")))?;
        let mut reader = BufReader::new(conn);
        let head = Head::read(&mut reader).map_err(|e| {
            Failed::Said(format!("the model server's answer could not be read: {e}"))
        })?;
        let body = head.body(reader);
        match head.status {
            status @ (404 | 405) => Err(Failed::NoSuchPath(status)),
            200..300 if head.is_stream() => self.read_stream(body),
            200..300 => self.read_whole(body),
            status => Err(refusal(status, body)),
        }
    }

    fn send(&self) -> std::io::Result<TcpStream> {
        let (host, port) = (self.base.0.as_str(), self.base.1);
        let mut conn = TcpStream::connect((host, port))?;
        *self.conn.lock().unwrap_or_else(|e| e.into_inner()) = conn.try_clone().ok();
        let version = match self.style {
            Style::OpenAi => "",
            Style::Anthropic => "anthropic-version: 2023-06-01\r\n",
        };
        let head = format!(
            "POST {} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nAccept: text/event-stream\r\n\
             Content-Length: {}\r\nConnection: close\r\nUser-Agent: workroom-chat-agent\r\n{version}\r\n",
            self.path,
            self.body.len()
        );
        conn.write_all(head.as_bytes())?;
        conn.write_all(self.body.as_bytes())?;
        Ok(conn)
    }

    /// An answer the server did not stream: one JSON value.
    fn read_whole(&self, body: impl Read) -> Result<&'static str, Failed> {
        let mut all = Vec::new();
        body.take(16 << 20)
            .read_to_end(&mut all)
            .map_err(|e| Failed::Said(format!("the answer could not be read: {e}")))?;
        let answer: Value = serde_json::from_slice(&all)
            .map_err(|_| Failed::Said("the model server's answer is not JSON".into()))?;
        let (parts, stop) = whole_answer(self.style, &answer);
        for part in parts {
            let _ = self.parts.send(part);
        }
        Ok(stop)
    }

    /// An answer as server-sent events: a line `data: JSON` for each piece. Any other line says nothing of use here.
    fn read_stream(&self, mut body: impl BufRead) -> Result<&'static str, Failed> {
        let mut why = "end_turn";
        let mut line = Vec::new();
        loop {
            if self.stopped.load(Ordering::SeqCst) {
                return Ok(CANCELLED);
            }
            line.clear();
            let n = body
                .by_ref()
                .take(MOST_LINE as u64)
                .read_until(b'\n', &mut line)
                .map_err(|e| Failed::Said(format!("the answer was cut off: {e}")))?;
            if n == 0 {
                return Ok(why);
            }
            let text = String::from_utf8_lossy(&line);
            // Both halves of a cut piece would be passed over as lines of no use, and what it says be lost without a word.
            if n == MOST_LINE && !line.ends_with(b"\n") && text.starts_with("data:") {
                return Err(Failed::Said(format!(
                    "the model server sent {} MB or more in one piece of its answer, too much to read, so the turn ends here",
                    MOST_LINE >> 20
                )));
            }
            let Some(data) = text.trim_end().strip_prefix("data:").map(str::trim) else {
                continue;
            };
            if data == "[DONE]" {
                return Ok(why);
            }
            let Ok(event) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            let (parts, said_why) = event_parts(self.style, &event);
            for part in parts {
                match part {
                    // The end itself gives no reason: the one said before it holds.
                    Part::Done(ended) => return ended.map(|_| why),
                    part => {
                        let _ = self.parts.send(part);
                    }
                }
            }
            why = said_why.unwrap_or(why);
        }
    }
}

/// A status that is a refusal, with the start of what the server said.
fn refusal(status: u16, body: impl Read) -> Failed {
    let mut said = Vec::new();
    let _ = body.take(64 * 1024).read_to_end(&mut said);
    let said = String::from_utf8_lossy(&said);
    let said: String = said.trim().chars().take(MOST_SAID).collect();
    Failed::Said(format!("the model server answered {status}: {said}"))
}

/// The status and the headers (names in lower case) of an HTTP answer.
struct Head {
    status: u16,
    headers: Vec<(String, String)>,
}

impl Head {
    fn read(r: &mut impl BufRead) -> std::io::Result<Head> {
        let bad =
            |what: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, what.to_string());
        let mut line = String::new();
        r.by_ref().take(8192).read_line(&mut line)?;
        let status = line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| bad("no HTTP status line"))?;
        let mut headers = vec![];
        for _ in 0..200 {
            line.clear();
            r.by_ref().take(8192).read_line(&mut line)?;
            let l = line.trim_end();
            if l.is_empty() {
                return Ok(Head { status, headers });
            }
            if let Some((k, v)) = l.split_once(':') {
                headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
            }
        }
        Err(bad("too many headers"))
    }

    fn header(&self, name: &str) -> Option<&str> {
        let (_, value) = self.headers.iter().find(|(k, _)| k == name)?;
        Some(value)
    }

    fn is_stream(&self) -> bool {
        self.header("content-type")
            .is_some_and(|t| t.contains("text/event-stream"))
    }

    /// The bytes of the answer behind this head: in chunks, of a length it says, or until the connection closes.
    fn body(&self, reader: impl BufRead + 'static) -> Box<dyn BufRead> {
        let chunked = self
            .header("transfer-encoding")
            .is_some_and(|te| te.to_ascii_lowercase().contains("chunked"));
        let length = self.header("content-length").and_then(|n| n.parse().ok());
        match length {
            _ if chunked => Box::new(BufReader::new(Chunked::new(reader))),
            Some(n) => Box::new(reader.take(n)),
            None => Box::new(reader),
        }
    }
}

/// A body sent in chunks (`Transfer-Encoding: chunked`), read as the bytes it carries.
struct Chunked<R: BufRead> {
    inner: R,
    left: u64,
    done: bool,
}

impl<R: BufRead> Chunked<R> {
    fn new(inner: R) -> Self {
        Chunked {
            inner,
            left: 0,
            done: false,
        }
    }
}

impl<R: BufRead> Read for Chunked<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut size = String::new();
            self.inner.by_ref().take(1024).read_line(&mut size)?;
            let hex = size.trim().split(';').next().unwrap_or("").trim();
            if hex.is_empty() && size.is_empty() {
                self.done = true;
                return Ok(0);
            }
            self.left = u64::from_str_radix(hex, 16).map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "a bad chunk size")
            })?;
            if self.left == 0 {
                self.done = true;
                return Ok(0);
            }
        }
        let most = buf.len().min(self.left as usize);
        let n = self.inner.read(&mut buf[..most])?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "the answer ended inside a chunk",
            ));
        }
        self.left -= n as u64;
        if self.left == 0 {
            let mut end = String::new();
            self.inner.by_ref().take(4).read_line(&mut end)?;
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunked_body_is_read_as_the_bytes_it_carries() {
        let raw = b"5\r\nhello\r\n7;ext=1\r\n, world\r\n0\r\n\r\n";
        let mut got = String::new();
        Chunked::new(&raw[..]).read_to_string(&mut got).unwrap();
        assert_eq!(got, "hello, world");
        let cut = b"5\r\nhel";
        assert!(Chunked::new(&cut[..])
            .read_to_string(&mut String::new())
            .is_err());
    }

    #[test]
    fn an_answers_head_gives_its_status_and_headers() {
        let raw = b"HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nX-A: b\r\n\r\nbody";
        let mut r = &raw[..];
        let Head { status, headers } = Head::read(&mut r).unwrap();
        assert_eq!(status, 404);
        assert_eq!(
            headers[0],
            ("content-type".into(), "application/json".into())
        );
        assert_eq!(r, b"body");
    }

    #[test]
    fn a_path_the_server_does_not_have_is_told_with_the_status_it_gave() {
        for status in [404, 405] {
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let base = ("127.0.0.1".to_string(), server.local_addr().unwrap().port());
            let request = Request::send(&base, Style::OpenAi, "/v1/x", &serde_json::json!({}));
            let mut conn = BufReader::new(server.accept().unwrap().0);
            // The whole request is read first: what is left unread would reset the connection.
            let mut line = String::new();
            while line != "\r\n" {
                line.clear();
                conn.read_line(&mut line).unwrap();
            }
            conn.read_exact(&mut [0; 2]).unwrap();
            write!(conn.get_mut(), "HTTP/1.1 {status} No\r\n\r\n").unwrap();
            assert_eq!(
                request.parts.recv().unwrap(),
                Part::Done(Err(Failed::NoSuchPath(status)))
            );
        }
    }
}
