//! The second way out: a model server that speaks plain HTTP and wants no key, held to the account's one model.
//!
//! A server may offer more models than the account names, and load one when a request asks for it (llama.cpp's router,
//! Ollama, LM Studio): an agent that tried another model of the list once made the server load it beside the one other
//! agents were using, until it ran out of memory. So with a model named ([`Server::model`]) this proxy reads each
//! request before it passes it on, and refuses one that asks for another model ([`another_model`]) or that manages the
//! server's models ([`manages_models`]). Which model an agent runs on is the person's choice, made in Workroom.
//!
//! One request passes on each connection: its head is sent on with `Connection: close`, and the connection ends with
//! its answer, so no later request goes by unread. Everything else of the head passes as it was, and the answer goes
//! back as its bytes arrive.

use super::*;
use crate::keyed::{chunk_line, chunk_size, parse_head, Body};

/// The most of a request's body that is read: a long conversation with pictures is some megabytes.
const MOST_BODY: u64 = 64 * 1024 * 1024;

/// A model server that speaks plain HTTP and wants no key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub host: String,
    pub port: u16,
    /// The one model a request may ask for. None: requests pass unread.
    pub model: Option<String>,
}

/// Is this the same model? Claude Code writes `[1m]` after a name to ask for the longer conversation, and leaves it
/// out of its requests.
fn same_model(asked: &str, model: &str) -> bool {
    let plain = |m: &str| m.strip_suffix("[1m]").unwrap_or(m).to_string();
    plain(asked) == plain(model)
}

/// Does a request of `method` to `path` (without its query) manage the server's models rather than ask one? What
/// llama.cpp's router, Ollama, LM Studio and vLLM offer for it: a model loaded, unloaded, downloaded, made, copied or
/// deleted.
fn manages_models(method: &str, path: &str) -> bool {
    if matches!(method, "GET" | "HEAD" | "OPTIONS") {
        return false;
    }
    if method != "POST" {
        return true;
    }
    const VERBS: [&str; 9] = [
        "models", "load", "unload", "download", "pull", "push", "create", "copy", "delete",
    ];
    let path = percent_decoded(path).to_ascii_lowercase();
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    parts.clone().any(|p| p == "models" || p.contains("lora"))
        || parts.next_back().is_some_and(|last| VERBS.contains(&last))
}

/// The text with each `%XX` as the byte it stands for, as a server reads a path or a query.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let coded = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(coded.unwrap_or(bytes[at]));
        at += if coded.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The models a query asks for (`GET /props?model=NAME` makes llama.cpp's router load it).
fn models_of_query(query: &str) -> Vec<String> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(name, _)| percent_decoded(name) == "model")
        .map(|(_, value)| percent_decoded(&value.replace('+', " ")))
        .collect()
}

/// Every value a JSON object gives a model's name in at its top: `model`, and `name`, which Ollama reads as the same.
/// All of them, for a name said twice: which one counts is the server's choice.
struct Models(Vec<serde_json::Value>);

impl<'de> serde::Deserialize<'de> for Models {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Top;
        impl<'de> serde::de::Visitor<'de> for Top {
            type Value = Models;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Models, A::Error> {
                let mut found = Vec::new();
                while let Some(key) = map.next_key::<String>()? {
                    if key == "model" || key == "name" {
                        found.push(map.next_value()?);
                    } else {
                        map.next_value::<serde::de::IgnoredAny>()?;
                    }
                }
                Ok(Models(found))
            }
        }
        from.deserialize_map(Top)
    }
}

/// Why a request may not pass for the model it asks for, or None. One that names no model is the server's to answer:
/// with the one it has, or not at all.
fn another_model(query: &str, body: &[u8], model: &str) -> Option<String> {
    let mut asked: Vec<serde_json::Value> = models_of_query(query)
        .into_iter()
        .map(serde_json::Value::from)
        .collect();
    if !body.iter().all(u8::is_ascii_whitespace) {
        match serde_json::from_slice::<Models>(body) {
            Ok(Models(more)) => asked.extend(more),
            Err(_) => {
                return Some(
                    "only a request whose body is a JSON object passes to the model server".into(),
                )
            }
        }
    }
    let other = asked
        .iter()
        .find(|m| !m.as_str().is_some_and(|m| same_model(m, model)))?;
    let other: String = other
        .as_str()
        .map_or_else(|| other.to_string(), str::to_string)
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    Some(format!(
        "this agent runs on the model {model}, and on no other of this server's ({other} was asked for). Which model \
         it runs on is the person's choice, made in Workroom"
    ))
}

/// The body of a request, whole.
fn read_body(mut from: impl BufRead, body: &Body) -> std::io::Result<Vec<u8>> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let mut out = Vec::new();
    let mut take = |from: &mut dyn BufRead, n: u64| {
        if n > MOST_BODY - out.len() as u64 {
            return Err(bad());
        }
        match from.take(n).read_to_end(&mut out)? as u64 {
            got if got == n => Ok(()),
            _ => Err(std::io::ErrorKind::UnexpectedEof.into()),
        }
    };
    match body {
        Body::None => {}
        Body::Length(n) => take(&mut from, *n)?,
        Body::Chunked => loop {
            let size = chunk_size(&chunk_line(&mut from)?)?;
            take(&mut from, size)?;
            // After a chunk its line's end; after the last one the body's, with no trailer before it.
            if !chunk_line(&mut from)?.is_empty() {
                return Err(bad());
            }
            if size == 0 {
                break;
            }
        },
    }
    Ok(out)
}

/// The request as it goes to the server: its head without what is this connection's own, and its body with a length.
fn whole_request(first: &str, lines: &[(String, &[u8])], body: &Body, said: &[u8]) -> Vec<u8> {
    const OWN: [&str; 7] = [
        "connection",
        "keep-alive",
        "proxy-connection",
        "upgrade",
        "expect",
        "content-length",
        "transfer-encoding",
    ];
    let mut out = Vec::with_capacity(said.len() + 1024);
    out.extend_from_slice(first.as_bytes());
    out.extend_from_slice(b"\r\n");
    for (_, line) in lines.iter().filter(|(n, _)| !OWN.contains(&n.as_str())) {
        out.extend_from_slice(line);
        out.extend_from_slice(b"\r\n");
    }
    if *body != Body::None || first.starts_with("POST ") {
        out.extend_from_slice(format!("Content-Length: {}\r\n", said.len()).as_bytes());
    }
    out.extend_from_slice(b"Connection: close\r\n\r\n");
    out.extend_from_slice(said);
    out
}

/// Why a request of `first` (its request line) with this body may not pass to a server held to `model`, or None.
fn refusal(first: &str, body: &[u8], model: &str) -> Option<String> {
    let mut words = first.split(' ');
    let (method, target) = (
        words.next().unwrap_or_default(),
        words.next().unwrap_or_default(),
    );
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if manages_models(method, path) {
        return Some(format!(
            "this agent runs on the model {model} and does not load, unload or change the models of its server"
        ));
    }
    another_model(query, body, model)
}

/// A request to the session's model server, whose head is already read.
pub(super) fn serve_server(conn: UnixStream, head: &[u8], server: &Server, counts: &Counts) {
    let place = format!("{}:{}", server.host, server.port);
    let fail = |code: &str, why: &str| {
        count(counts, &place, false);
        refuse(&conn, code, why);
    };
    let read = match &server.model {
        None => None,
        Some(model) => {
            let read = match parse_head(head) {
                Ok(read) => read,
                Err(why) => return fail("400 Bad Request", &format!("refused: {why}")),
            };
            // A program that asks first whether to send its body waits for this.
            let asks = |(name, _): &(String, &[u8])| name == "expect";
            if read.lines.iter().any(asks) {
                let _ = (&conn).write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
            }
            let _ = conn.set_read_timeout(Some(Duration::from_secs(60)));
            let Ok(body) = read_body(BufReader::new(&conn), &read.body) else {
                return fail(
                    "400 Bad Request",
                    "refused: the request's body could not be read, or is too long",
                );
            };
            if let Some(why) = refusal(read.first, &body, model) {
                return fail("403 Forbidden", &format!("refused: {why}"));
            }
            Some(whole_request(read.first, &read.lines, &read.body, &body))
        }
    };
    // The same rule as a listed place: a name is never joined to an address of this machine. Workroom's page
    // trusts this user's programs, and a name whose DNS answer turned to 127.0.0.1 would reach it.
    let mut far = match reach_listed(&server.host, server.port) {
        Ok(far) => far,
        Err(why) if why.starts_with("refused") => {
            return fail(
                "403 Forbidden",
                &format!(
                    "refused: the model server's name {} resolves to an address of this machine or a link-local one; \
                     write the address itself in the account's base_url if that is meant",
                    server.host
                ),
            )
        }
        Err(_) => {
            return fail(
                "502 Bad Gateway",
                &format!("the model server {place} could not be reached"),
            )
        }
    };
    // With no model named the head goes on as it was read: nothing in it chose the place, and nothing is added to it.
    let one_request = read.is_some();
    if far.write_all(read.as_deref().unwrap_or(head)).is_err() {
        return fail(
            "502 Bad Gateway",
            &format!("the model server {place} closed the connection"),
        );
    }
    count(counts, &place, true);
    let _ = conn.set_read_timeout(None);
    if one_request {
        answer_only(&conn, &far);
    } else {
        join(conn, far);
    }
}

/// Pass the one answer back. The fenced side is still listened to: when it lets go of the connection the server is
/// told, so it stops writing an answer nobody reads; and anything more it sends ends the connection unread.
fn answer_only(conn: &UnixStream, far: &TcpStream) {
    let (Ok(conn_up), Ok(far_up)) = (conn.try_clone(), far.try_clone()) else {
        return;
    };
    let up = std::thread::spawn(move || {
        let more = (&conn_up).read(&mut [0u8; 1]);
        let _ = far_up.shutdown(if matches!(more, Ok(0)) {
            Shutdown::Write
        } else {
            Shutdown::Both
        });
    });
    pump(far, conn);
    let _ = conn.shutdown(Shutdown::Both);
    let _ = up.join();
}
