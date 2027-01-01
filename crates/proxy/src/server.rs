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
    fn plain(m: &str) -> &str {
        m.strip_suffix("[1m]").unwrap_or(m)
    }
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
pub(super) fn percent_decoded(text: &str) -> String {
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
        .filter(|(name, _)| percent_decoded(name).eq_ignore_ascii_case("model"))
        .map(|(_, value)| percent_decoded(&value.replace('+', " ")))
        .collect()
}

/// The first model a JSON object asks for at its top that is not the one given, as it is told: in `model`, or in
/// `name`, which Ollama reads as the same, in any letter case, as servers written in Go read them. Every one of them
/// counts, for a name said twice: which one holds is the server's choice. A value that is no text is another model too,
/// and it is passed over, not kept.
struct OtherIn<'a>(&'a str);

impl<'de> serde::de::DeserializeSeed<'de> for OtherIn<'_> {
    type Value = Option<String>;
    fn deserialize<D: serde::Deserializer<'de>>(self, from: D) -> Result<Self::Value, D::Error> {
        from.deserialize_map(self)
    }
}

impl<'de> serde::de::Visitor<'de> for OtherIn<'_> {
    type Value = Option<String>;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a JSON object")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut other = None;
        while let Some(key) = map.next_key::<String>()? {
            if key.eq_ignore_ascii_case("model") || key.eq_ignore_ascii_case("name") {
                let asked = map.next_value_seed(OtherName(self.0))?;
                other = other.or(asked);
            } else {
                map.next_value::<serde::de::IgnoredAny>()?;
            }
        }
        Ok(other)
    }
}

/// One such value: None where it is the model given.
struct OtherName<'a>(&'a str);

const NO_NAME: &str = "something that is no name";

impl<'de> serde::de::DeserializeSeed<'de> for OtherName<'_> {
    type Value = Option<String>;
    fn deserialize<D: serde::Deserializer<'de>>(self, from: D) -> Result<Self::Value, D::Error> {
        from.deserialize_any(self)
    }
}

impl<'de> serde::de::Visitor<'de> for OtherName<'_> {
    type Value = Option<String>;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a model's name")
    }
    fn visit_str<E>(self, asked: &str) -> Result<Self::Value, E> {
        Ok((!same_model(asked, self.0)).then(|| told(asked)))
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok(Some(NO_NAME.into()))
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok(Some(NO_NAME.into()))
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok(Some(NO_NAME.into()))
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok(Some(NO_NAME.into()))
    }
    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(Some(NO_NAME.into()))
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut of: A) -> Result<Self::Value, A::Error> {
        while of.next_element::<serde::de::IgnoredAny>()?.is_some() {}
        Ok(Some(NO_NAME.into()))
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut of: A) -> Result<Self::Value, A::Error> {
        while of
            .next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?
            .is_some()
        {}
        Ok(Some(NO_NAME.into()))
    }
}

/// Another model's name as the program is told it.
fn told(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(200).collect()
}

/// [`OtherIn`] a request's body, which is that one object and nothing behind it.
fn other_in(body: &[u8], model: &str) -> serde_json::Result<Option<String>> {
    use serde::de::DeserializeSeed;
    let mut from = serde_json::Deserializer::from_slice(body);
    let other = OtherIn(model).deserialize(&mut from)?;
    from.end()?;
    Ok(other)
}

/// Why a request may not pass for the model it asks for, or None. One that names no model is the server's to answer:
/// with the one it has, or not at all.
fn another_model(query: &str, body: &[u8], model: &str) -> Option<String> {
    let asked = models_of_query(query)
        .into_iter()
        .find(|m| !same_model(m, model))
        .map(|m| told(&m));
    let other = match asked {
        None if !body.iter().all(u8::is_ascii_whitespace) => match other_in(body, model) {
            Ok(other) => other,
            Err(_) => {
                return Some(
                    "only a request whose body is a JSON object passes to the model server".into(),
                )
            }
        },
        asked => asked,
    }?;
    Some(format!(
        "this agent runs on the model {model}, and on no other of this server's ({other} was asked for). Which model \
         it runs on is the person's choice, made in Workroom"
    ))
}

/// How much of the long requests of one session is held at once, from before their bodies are read until they are with
/// the server. One that finds no room waits for it; the fenced side's own sending waits with it.
#[derive(Default)]
pub(super) struct Room {
    held: Mutex<u64>,
    less: Condvar,
}

/// A body up to this long waits for no other: with [`MAX_TUNNELS`] of them at once they come to [`MOST_BODY`].
const SHORT_BODY: u64 = 1024 * 1024;

/// Room taken, given back when it is dropped.
struct Held<'a>(&'a Room, u64);

impl Room {
    /// Room for the whole of a body that `n` is the length of, taken once, so that no two that wait hold each other up.
    fn take(&self, n: u64) -> Held<'_> {
        let n = n.min(MOST_BODY);
        let mut held = lock(&self.held);
        while *held + n > MOST_BODY {
            held = self.less.wait(held).unwrap_or_else(|e| e.into_inner());
        }
        *held += n;
        Held(self, n)
    }
}

impl Held<'_> {
    /// No more than `n` of it is needed after all.
    fn only(&mut self, n: u64) {
        let less = self.1.saturating_sub(n);
        self.1 -= less;
        *lock(&self.0.held) -= less;
        self.0.less.notify_all();
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        *lock(&self.0.held) -= self.1;
        self.0.less.notify_all();
    }
}

/// The body of a request, whole, and the room a long one takes ([`Room`]). One in chunks doesn't say how long it gets:
/// past a short one it takes all the room there is until it is read.
fn read_body<'a>(
    mut from: impl BufRead,
    body: &Body,
    room: &'a Room,
) -> std::io::Result<(Vec<u8>, Option<Held<'a>>)> {
    let bad = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    let mut out = Vec::new();
    let mut held = None;
    let mut take = |from: &mut dyn BufRead, n: u64| {
        if n > MOST_BODY - out.len() as u64 {
            return Err(bad());
        }
        if held.is_none() && out.len() as u64 + n > SHORT_BODY {
            held = Some(room.take(match body {
                Body::Chunked => MOST_BODY,
                _ => n,
            }));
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
    if let Some(held) = &mut held {
        held.only(out.len() as u64);
    }
    Ok((out, held))
}

/// The request as it goes to the server: its head without what is this connection's own, and its body with a length.
/// With a password, `signed` is the lines this proxy writes in place of the program's own ([`signed_lines`]).
fn whole_request(
    first: &str,
    lines: &[(String, &[u8])],
    body: &Body,
    mut said: Vec<u8>,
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
    let mut out = Vec::with_capacity(1024);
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
    // In front of the body where that is: a long one is not copied, and both go out in one piece.
    said.splice(0..0, out);
    said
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

/// Those lines for a server that asks for a password, as it is now. Why there is none to use is not said here: it names
/// files of this machine. The page says it to the person.
fn signed_for(server: &Server, place: &str) -> Result<Option<String>, String> {
    let Some(password) = &server.password else {
        return Ok(None);
    };
    match (password.value)() {
        Ok(value) if header_value_ok(&value) => Ok(Some(signed_lines(server, password, &value))),
        _ => Err(format!(
            "no usable password for {place}; the person sets it in Workroom, on Accounts"
        )),
    }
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
pub(super) fn serve_server(
    conn: UnixStream,
    head: &[u8],
    server: &Server,
    counts: &Counts,
    room: &Room,
) {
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
            let Ok((body, held)) = read_body(BufReader::new(&conn), &read.body, room) else {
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
            let signed = match signed_for(server, &place) {
                Ok(signed) => signed,
                Err(why) => return fail("502 Bad Gateway", &why),
            };
            let whole = whole_request(read.first, &read.lines, &read.body, body, signed.as_deref());
            Some((whole, held))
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
    let unread = read.is_none();
    let sent = far.write_while(read.as_ref().map_or(head, |(whole, _)| whole), || {
        still_there(&conn)
    });
    // The answer may take many minutes: the request is not kept for it.
    drop(read);
    if sent.is_err() {
        return fail(
            "502 Bad Gateway",
            &format!("the model server {place} closed the connection"),
        );
    }
    count(counts, &place, true);
    let _ = conn.set_read_timeout(None);
    match far {
        Far::Plain(far) if unread => {
            if let Ok(far) = far.try_clone() {
                join(conn, far);
            }
        }
        far => answer_only(&conn, far),
    }
}

/// Is the program still there to read an answer? One that only said that it writes no more is.
fn still_there(conn: &UnixStream) -> bool {
    // Nothing is written: the kernel says only whether anything could be.
    let mut conn = conn;
    !matches!(conn.write(&[]), Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe)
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
