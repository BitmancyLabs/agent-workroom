//! The second way out: a model server of the person's own, held to the account's one model. It speaks plain HTTP and
//! wants nothing, or it asks for a password ([`Password`]), in plain HTTP on this computer or over TLS elsewhere.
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
//!
//! With a password every request is read, as for a place with a key (`keyed.rs`): the headers of the fenced program
//! that could carry a credential are left out, `Host` names the server, and the password's header is written here,
//! outside the fence. It is asked for at each connection. In plain HTTP it goes to an address of this computer's
//! loopback and no other, whatever the server's name turns out to be ([`reach`]).

use super::*;
use crate::keyed::{
    chunk_line, chunk_size, header_value_ok, parse_head, Body, Far, KeyValue, NEVER_PASSED,
};

/// The most of a request's body that is read: a long conversation with pictures is some megabytes.
const MOST_BODY: u64 = 64 * 1024 * 1024;

/// A model server of the person's own.
#[derive(Clone)]
pub struct Server {
    pub host: String,
    pub port: u16,
    /// The one model a request may ask for. None: requests pass unread, unless there is a password.
    pub model: Option<String>,
    /// What the server asks for, when it asks. None: it speaks plain HTTP and wants nothing.
    pub password: Option<Password>,
}

/// How a model server is given its password.
#[derive(Clone)]
pub struct Password {
    /// The value of the `Authorization` header, asked for at each connection.
    pub value: KeyValue,
    /// How TLS is spoken to the server ([`tls_config`]). None: plain HTTP, to this computer alone, or with
    /// `unencrypted` to a private network too.
    pub tls: Option<Arc<rustls::ClientConfig>>,
    /// The person's own yes that the password may be read on the way to a server of a private network.
    pub unencrypted: bool,
}

/// Is this an address that only a network of somebody's own has, and no computer of the internet: those of RFC 1918, of
/// a carrier's or an overlay network (100.64.0.0/10), and IPv6's unique local ones (fc00::/7)?
pub fn on_private_network(ip: std::net::IpAddr) -> bool {
    match ip.to_canonical() {
        std::net::IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            v4.is_private() || (a == 100 && (64..128).contains(&b))
        }
        std::net::IpAddr::V6(v6) => v6.segments()[0] & 0xfe00 == 0xfc00,
    }
}

/// May a password go to this address in plain HTTP? To this computer; and to a private network when the person said so.
/// It is asked of the address a connection has, as which one a name has is a name service's word.
pub fn plain_may_reach(ip: std::net::IpAddr, unencrypted: bool) -> bool {
    ip.to_canonical().is_loopback() || (unencrypted && on_private_network(ip))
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
/// With a password, `signed` is the lines this proxy writes in place of the program's own ([`signed_lines`]).
fn whole_request(
    first: &str,
    lines: &[(String, &[u8])],
    body: &Body,
    said: &[u8],
    signed: Option<&str>,
) -> Vec<u8> {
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
    out.extend_from_slice(signed.unwrap_or_default().as_bytes());
    let left_out =
        |name: &str| OWN.contains(&name) || (signed.is_some() && NEVER_PASSED.contains(&name));
    for (_, line) in lines.iter().filter(|(n, _)| !left_out(n)) {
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

/// The lines of a request's head that go with a password: the server's name, and the password.
fn signed_lines(server: &Server, password: &Password, value: &str) -> String {
    let usual = if password.tls.is_some() { 443 } else { 80 };
    let port = if server.port == usual {
        String::new()
    } else {
        format!(":{}", server.port)
    };
    format!("Host: {}{port}\r\nAuthorization: {value}\r\n", server.host)
}

/// A connection to the server: to a listed place's address ([`reach_listed`]), and with a password in plain HTTP only
/// where it may go ([`plain_may_reach`]). Which address a name has is a name service's word, and the password would be read by
/// whoever is there and on the way.
fn reach(server: &Server) -> Result<TcpStream, String> {
    let far = reach_listed(&server.host, server.port)?;
    let Some(plain) = server.password.as_ref().filter(|p| p.tls.is_none()) else {
        return Ok(far);
    };
    if !far
        .peer_addr()
        .is_ok_and(|a| plain_may_reach(a.ip(), plain.unencrypted))
    {
        return Err(format!(
            "refused: the password of {} is sent in plain HTTP to this computer alone{}",
            server.host,
            match plain.unencrypted {
                true => ", or on a private network",
                false => "",
            }
        ));
    }
    Ok(far)
}

/// A request to the session's model server, whose head is already read.
pub(super) fn serve_server(conn: UnixStream, head: &[u8], server: &Server, counts: &Counts) {
    let place = format!("{}:{}", server.host, server.port);
    let fail = |code: &str, why: &str| {
        count(counts, &place, false);
        refuse(&conn, code, why);
    };
    let read = match &server.model {
        None if server.password.is_none() => None,
        model => {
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
            if let Some(why) = model
                .as_ref()
                .and_then(|model| refusal(read.first, &body, model))
            {
                return fail("403 Forbidden", &format!("refused: {why}"));
            }
            // Asked for last, when all else of the request may pass.
            let signed = match server.password.as_ref().map(|p| (p, (p.value)())) {
                None => None,
                Some((p, Ok(value))) if header_value_ok(&value) => {
                    Some(signed_lines(server, p, &value))
                }
                // Why is not said here: it names files of this machine. The page says it to the person.
                Some(_) => {
                    return fail(
                        "502 Bad Gateway",
                        &format!(
                            "no usable password for {place}; the person sets it in Workroom, on Accounts"
                        ),
                    )
                }
            };
            Some(whole_request(
                read.first,
                &read.lines,
                &read.body,
                &body,
                signed.as_deref(),
            ))
        }
    };
    // The same rule as a listed place: a name is never joined to an address of this machine. Workroom's page
    // trusts this user's programs, and a name whose DNS answer turned to 127.0.0.1 would reach it.
    let far = match reach(server) {
        Ok(far) => far,
        Err(why) if why.starts_with("refused: the password") => {
            return fail("403 Forbidden", &why)
        }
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
    let tls = server.password.as_ref().and_then(|p| p.tls.as_ref());
    let far = match Far::open(far, &server.host, tls) {
        Ok(far) => far,
        Err(why) => {
            return fail(
                "502 Bad Gateway",
                &format!("no trusted TLS connection to {place}: {why}"),
            )
        }
    };
    // With no model named the head goes on as it was read: nothing in it chose the place, and nothing is added to it.
    if far.write_all(read.as_deref().unwrap_or(head)).is_err() {
        return fail(
            "502 Bad Gateway",
            &format!("the model server {place} closed the connection"),
        );
    }
    count(counts, &place, true);
    let _ = conn.set_read_timeout(None);
    match far {
        Far::Plain(far) if read.is_none() => {
            if let Ok(far) = far.try_clone() {
                join(conn, far);
            }
        }
        far => answer_only(&conn, far),
    }
}

/// Pass the one answer back. The fenced side is still listened to: when it lets go of the connection the server is
/// told, so it stops writing an answer nobody reads; and anything more it sends ends the connection unread.
fn answer_only(conn: &UnixStream, far: Far) {
    let Ok(conn_up) = conn.try_clone() else {
        return;
    };
    let far_up = far.clone();
    let up = std::thread::spawn(move || {
        let more = (&conn_up).read(&mut [0u8; 1]);
        if matches!(more, Ok(0)) {
            far_up.end_writing();
        } else {
            far_up.close();
        }
    });
    far.pump_down(conn);
    let _ = conn.shutdown(Shutdown::Both);
    let _ = up.join();
    far.close();
}
