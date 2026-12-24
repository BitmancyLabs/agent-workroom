//! What the person's own model server answers when asked: for its account's `usage` in `GET /api/accounts`, for how
//! many agents it answers at once (`serving.rs`) and for whether its model reads pictures (`offers.rs`).
//!
//! - [`server_answers`]: whether it answers `GET /v1/models` within three seconds, its status, and, from a list in its
//!   answer, the names of the models it offers and whether the account's model is one of them.
//! - [`server_props`]: what a server says of the model it serves, read by [`share_of`], [`room_of`] and [`vision_of`]:
//!   llama.cpp's `GET /props`, or the size vLLM and SGLang give in their list of models. [`props_lately`] asks it only
//!   when it was not asked lately, and [`known_props`] never asks: the answer is kept once, here ([`KNOWN`]), for
//!   everything that reads it.
//! - [`thinking`]: which levels of thinking its model takes, kept beside that answer.
//! - [`find`]: which model servers run on this machine, with what each says of its models, for the form that adds an
//!   account. [`try_it`]: one short question with one tool in it, for the same form.
//! - [`key_usage`]: an account with a provider's key is not asked, and says why.
//!
//! A question to a server that asks for a password carries it as a task's requests do: the one kept for the account
//! ([`Password::kept`]), or the one just typed in the form, over plain HTTP to this computer's loopback alone. It is in no
//! answer here, nor in the words quoted from a server.
//!
//! An HTTPS server is not asked: this check speaks no TLS. [`server_answers`], [`find`] and [`try_it`] always ask: they
//! say how the server is now. What the server says of itself on the way takes the kept answer's place
//! ([`keep_newer`]), so tasks go by it at once, also after the server was started again with other settings. When it
//! says nothing, the kept answer is dropped where a person asked, or where nothing listens there any more; a server that
//! was only slow to answer Workroom's own asking keeps it ([`Asker`]).

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Instant;

use agent::server::{ModelServer, Scheme, PLACEHOLDER_TOKEN};

use super::*;
use crate::keys;

mod find;
mod thinking;
mod try_it;

use thinking::Thought;
pub(in crate::engine) use thinking::{thinking_lately, Thinks};

/// How long a model server is given to answer.
const SERVER_TIME: Duration = Duration::from_secs(3);
/// The most of a model server's answer that is read, and the most model names kept from it.
const MAX_ANSWER: usize = 1 << 20;
const MAX_MODELS_LISTED: usize = 50;

/// A key account's usage: not known, with why. A provider's key has no documented request that says what is left
/// of its budget without an administrator's key or a request that costs tokens, and Workroom sends neither: the key
/// leaves its file only for the requests of a task.
pub(super) fn key_usage(server: &ModelServer) -> Value {
    json!({
        "known": false,
        "why": format!(
            "a key's use is not asked: {} has no request that says what is left of a key's budget without spending \
             from it, and Workroom sends the key only with a task's own requests. Its use is on the provider's own \
             page",
            server.place()
        ),
    })
}

/// The password a question to a model server goes with. It is never printed: it has no `Debug`.
#[derive(Clone)]
struct Password(String);

impl Password {
    /// The password kept for the server's account, for this place. None for a server that asks for none; an error says why
    /// one that asks can't be given it.
    fn kept(server: &ModelServer) -> Result<Option<Password>, String> {
        let (Some(at), Some(bound)) = (&server.password, keys::Bound::of(server)) else {
            return Ok(None);
        };
        let whose = keys::Owner::Login(&at.account);
        keys::for_place(&at.data, whose, &bound).map(|word| Some(Password(word)))
    }

    /// One typed in a form for this server, not kept yet, or why it is not sent. None for an empty one.
    fn typed(word: &str, server: &ModelServer) -> Result<Option<Password>, String> {
        if word.is_empty() {
            return Ok(None);
        }
        agent::server::password_may_go(server.scheme, &server.host)?;
        let bound = keys::Bound {
            host: server.host.clone(),
            port: server.port,
            url: String::new(),
            header: agent::server::PASSWORD_HEADER.into(),
            own_server: true,
        };
        bound.accepts(word)?;
        Ok(Some(Password(word.to_string())))
    }

    /// Words of a server without the password, should it repeat it.
    fn out_of(&self, words: &str) -> String {
        words.replace(&self.0, "…")
    }
}

/// Why there is no connection to a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoConn {
    /// Nothing listens at its address.
    Refused,
    /// It did not take the connection in time, or its name or network was not to be reached.
    Slow,
}

/// A connection to the person's model server, from this machine, outside any sandbox, made before `until`. One that a
/// password goes over is made to the loopback alone: a name that says "this computer" can be given another address.
fn connect(
    server: &ModelServer,
    password: Option<&Password>,
    until: Instant,
) -> Result<TcpStream, NoConn> {
    let mut why = NoConn::Slow;
    let addrs = (server.host.as_str(), server.port).to_socket_addrs();
    let may = |addr: &std::net::SocketAddr| {
        password.is_none() || server.scheme == Scheme::Https || addr.ip().is_loopback()
    };
    for (i, addr) in addrs.into_iter().flatten().filter(may).enumerate() {
        let wait = until.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return Err(NoConn::Slow);
        }
        match TcpStream::connect_timeout(&addr, wait) {
            Ok(conn) => return Ok(conn),
            // Refused only when every address of the name refuses.
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                if i == 0 {
                    why = NoConn::Refused;
                }
            }
            Err(_) => why = NoConn::Slow,
        }
    }
    Err(why)
}

/// Why a server that took a connection gave no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoAnswer {
    /// It ended the connection before it had read the request.
    Closed,
    /// What came is no HTTP answer, or the connection ended with none.
    NoHttp,
    /// The time was over before an answer began.
    Slow,
    /// Nobody waits for the answer any more.
    LetGo,
}

/// What came back on a connection.
struct Answer {
    status: u16,
    /// Head and body, as much of them as was read.
    text: Vec<u8>,
    /// The time was over before the body was whole.
    cut: bool,
}

/// How long a read lasts at most while somebody has to be there for its answer: then it is seen whether they still are.
const LOOK_UP: Duration = Duration::from_millis(250);

/// [`ask_on`] with a `GET`, and why there is no answer in words.
fn get_on(
    conn: TcpStream,
    password: Option<&Password>,
    place: &str,
    path: &str,
    until: Instant,
    body: impl Fn(u16) -> bool,
) -> Result<(u16, Vec<u8>), String> {
    match ask_on(conn, password, place, path, None, until, None, body) {
        Ok(answer) => Ok((answer.status, answer.text)),
        Err(NoAnswer::Closed) => Err(format!("{place} closed the connection")),
        Err(_) => Err(format!(
            "{place} gave no HTTP answer within {} seconds",
            SERVER_TIME.as_secs()
        )),
    }
}

/// One request on a plain-HTTP connection to the server, with the password or a placeholder, read until `until`: a
/// `POST` of `sent` when there is one, else a `GET`. The body is read only when `body` says so of the status, until the
/// server ends it, it is whole, or [`MAX_ANSWER`] is read. `gone` says that nobody waits for the answer any more: the
/// connection is then ended, so that the server can stop its work too.
#[allow(clippy::too_many_arguments)]
fn ask_on(
    mut conn: TcpStream,
    password: Option<&Password>,
    place: &str,
    path: &str,
    sent: Option<&Value>,
    until: Instant,
    gone: Option<&dyn Fn() -> bool>,
    body: impl Fn(u16) -> bool,
) -> Result<Answer, NoAnswer> {
    let left = || until.saturating_duration_since(Instant::now());
    let method = if sent.is_some() { "POST" } else { "GET" };
    let token = password.map_or(PLACEHOLDER_TOKEN, |p| &p.0);
    let mut ask = format!(
        "{method} {path} HTTP/1.1\r\nHost: {place}\r\nAuthorization: Bearer {token}\r\nAccept: \
         application/json\r\nConnection: close\r\n"
    );
    if let Some(sent) = sent {
        let sent = sent.to_string();
        // The version is Anthropic's Messages API's own header; a server of another API reads past it.
        ask.push_str(&format!(
            "Content-Type: application/json\r\nAnthropic-Version: 2023-06-01\r\nContent-Length: {}\r\n\r\n{sent}",
            sent.len()
        ));
    } else {
        ask.push_str("\r\n");
    }
    let _ = conn.set_write_timeout(Some(left().max(Duration::from_millis(1))));
    if conn.write_all(ask.as_bytes()).is_err() {
        return Err(NoAnswer::Closed);
    }
    let mut text = Vec::new();
    let mut buf = [0u8; 8192];
    // Some more of the answer: false when the server ended it.
    let mut read = |text: &mut Vec<u8>| -> Result<bool, NoAnswer> {
        loop {
            if gone.is_some_and(|gone| gone()) {
                return Err(NoAnswer::LetGo);
            }
            let wait = left();
            if wait.is_zero() {
                return Err(NoAnswer::Slow);
            }
            let wait = if gone.is_some() {
                wait.min(LOOK_UP)
            } else {
                wait
            };
            if conn.set_read_timeout(Some(wait)).is_err() {
                return Ok(false);
            }
            use std::io::ErrorKind::{Interrupted, TimedOut, WouldBlock};
            match conn.read(&mut buf) {
                Ok(n) => {
                    text.extend_from_slice(&buf[..n]);
                    return Ok(n > 0);
                }
                Err(e) if matches!(e.kind(), WouldBlock | TimedOut | Interrupted) => {}
                Err(_) => return Ok(false),
            }
        }
    };
    while !text.contains(&b'\n') && text.len() < 1024 && read(&mut text)? {}
    let Some(status) = status_of(&text) else {
        return Err(NoAnswer::NoHttp);
    };
    let mut cut = false;
    if body(status) {
        while text.len() < MAX_ANSWER && !whole(&text) {
            match read(&mut text) {
                Ok(true) => {}
                Ok(false) => break,
                Err(NoAnswer::Slow) => {
                    cut = true;
                    break;
                }
                Err(why) => return Err(why),
            }
        }
    }
    Ok(Answer { status, text, cut })
}

/// How a model server of the person's own stands for a turn that wants it (`server_off.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stands {
    /// It gives an answer, whatever that says. An HTTPS server takes a connection: this check speaks no TLS.
    Answers,
    /// Nothing listens at its address, or what does ends the connection without an answer.
    Off,
    /// It says itself that it can't serve yet.
    Loading,
    /// Nothing came in time: gone, or busy.
    Silent,
}

/// Ask the server whether it is there: one `GET /v1/models` with the account's password, given [`SERVER_TIME`]. What it
/// says of itself is not read, and the kept answer stays as it is.
pub(super) fn stands(server: &ModelServer) -> Stands {
    let until = Instant::now() + SERVER_TIME;
    // One without its password starts no turn, and says why.
    let Ok(password) = Password::kept(server) else {
        return Stands::Answers;
    };
    let password = password.as_ref();
    let conn = match connect(server, password, until) {
        Ok(_) if server.scheme == Scheme::Https => return Stands::Answers,
        Ok(conn) => conn,
        Err(NoConn::Refused) => return Stands::Off,
        Err(NoConn::Slow) => return Stands::Silent,
    };
    let (place, path, head) = (server.place(), "/v1/models", |_| false);
    match ask_on(conn, password, &place, path, None, until, None, head) {
        Ok(Answer { status: 503, .. }) => Stands::Loading,
        Ok(Answer {
            status: 502 | 504, ..
        }) => Stands::Off,
        Ok(_) => Stands::Answers,
        Err(NoAnswer::Closed | NoAnswer::NoHttp) => Stands::Off,
        Err(NoAnswer::Slow | NoAnswer::LetGo) => Stands::Silent,
    }
}

/// Who has a server asked how it is. It decides what becomes of the kept answer when the server says nothing: a person
/// asks because something changed, and Workroom asks by itself, also while the server is busy with a long answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asker {
    Person,
    Workroom,
}

/// Does the person's model server answer? One `GET /v1/models`, from this machine, outside any sandbox, with the
/// account's password or a placeholder; the whole of it is given [`SERVER_TIME`]. The status of the answer is read and,
/// for an answer of 2xx, the names of the models it lists (`models`, at most [`MAX_MODELS_LISTED`]) and whether the
/// account's model is one of them (`model_listed`); both are left out when the answer holds no list. `password` is
/// there when something is the matter with one: `wanted` (the server asks and the account names none), `refused` (it did
/// not take the account's) or `missing` (the account names one, and there is none to give: the server is not asked).
pub(super) fn server_answers(server: &ModelServer, asker: Asker) -> Value {
    let place = server.place();
    let source = format!("GET {}/v1/models", server.base_url());
    let asked = Instant::now();
    let until = asked + SERVER_TIME;
    let nothing_said = || {
        if asker == Asker::Person {
            drop_kept(server, asked);
        }
    };
    let password = match Password::kept(server) {
        Ok(password) => password,
        Err(why) => {
            return json!({"known": false, "source": source, "password": "missing", "why": why})
        }
    };
    let password = password.as_ref();
    let conn = connect(server, password, until);
    if server.scheme == Scheme::Https {
        return json!({
            "known": false,
            "source": source,
            "connects": conn.is_ok(),
            "why": "an HTTPS server is not asked: this check speaks no TLS. Only whether its port takes a \
                    connection is told",
        });
    }
    let no =
        |why: String| json!({"known": true, "source": source, "server_answers": false, "why": why});
    let conn = match conn {
        Ok(conn) => conn,
        Err(why) => {
            if why == NoConn::Refused {
                drop_kept(server, asked);
            }
            nothing_said();
            return no(format!(
                "{place} took no connection within {} seconds",
                SERVER_TIME.as_secs()
            ));
        }
    };
    match get_on(conn, password, &place, "/v1/models", until, |s| {
        (200..300).contains(&s)
    }) {
        Ok((status, answer)) => {
            let mut v = json!({
                "known": true, "source": source, "server_answers": true, "status": status,
                "ok": (200..300).contains(&status),
            });
            if let Some(models) = models_in(&answer).filter(|_| (200..300).contains(&status)) {
                v["model_listed"] = json!(models.contains(&server.model));
                v["models"] = json!(models
                    .into_iter()
                    .take(MAX_MODELS_LISTED)
                    .collect::<Vec<_>>());
            }
            let not_let_in = if password.is_some() {
                "refused"
            } else {
                "wanted"
            };
            if matches!(status, 401 | 403) {
                v["password"] = json!(not_let_in);
            }
            // How many agents it answers at once (llama.cpp's says so), and the room each gets, when it says.
            let asked_itself = Instant::now();
            let said = (200..300)
                .contains(&status)
                .then(|| {
                    let props = props_until(server, password, asked_itself + SERVER_TIME);
                    // An older build of llama.cpp's gives its list to anyone, and nothing else without its password.
                    if props.as_ref().is_some_and(|(s, _)| matches!(s, 401 | 403))
                        && is_llama(&answer)
                    {
                        v["password"] = json!(not_let_in);
                    }
                    let props = props.and_then(|(_, said)| said);
                    let listed = || listed_size(&json_in(&answer)?, &server.model);
                    props.clone().filter(tells).or_else(listed).or(props)
                })
                .flatten();
            if let Some(said) = &said {
                if let Some(at_once) = share_of(said) {
                    v["at_once"] = json!(at_once);
                }
                if let Some(room) = room_of(said) {
                    v["room"] = json!(room);
                }
            }
            match said {
                Some(said) => {
                    keep_newer(server, asked_itself, Ok(said));
                }
                None => nothing_said(),
            }
            v
        }
        Err(why) => {
            nothing_said();
            no(why)
        }
    }
}

/// llama.cpp's server puts its name in every answer's head.
fn is_llama(answer: &[u8]) -> bool {
    split_answer(answer)
        .and_then(|(head, _)| Some(header(&head, "server")?.contains("llama.cpp")))
        .unwrap_or(false)
}

/// What a plain-HTTP model server of the person's own with no key says of the model it serves: what llama.cpp's server
/// answers to `GET /props` ([`props_until`]), or, where a server has no such page or says nothing there, the size its
/// list of models gives ([`listed_size`]). [`Nothing`]: not known (it says neither, a key account, HTTPS, no answer, not JSON).
fn server_props(server: &ModelServer) -> Result<Value, Nothing> {
    let until = Instant::now() + SERVER_TIME;
    let password = Password::kept(server).map_err(|_| Nothing::Now)?;
    let password = password.as_ref();
    let (status, props) = props_until(server, password, until).ok_or(Nothing::Now)?;
    if let Some(props) = props.as_ref().filter(|props| tells(props)) {
        return Ok(props.clone());
    }
    // The size in the list, or that a list there gives none; None when no list was to be had.
    let listed = || {
        let conn = connect(server, password, until).ok()?;
        let ask = |s| s == 200;
        match get_on(conn, password, &server.place(), "/v1/models", until, ask).ok()? {
            (200, answer) => Some(listed_size(&json_in(&answer)?, &server.model)),
            (404, _) => Some(None),
            _ => None,
        }
    };
    let listed = listed();
    let why = match (status, &listed) {
        (404, Some(_)) => Nothing::Other,
        (404, None) => Nothing::NoProps,
        _ => Nothing::Now,
    };
    listed.flatten().or(props).ok_or(why)
}

/// Why a server says nothing of the model it serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nothing {
    /// Not now: it is slow, off or still loading, or a router that has unloaded the model (a 400, at once). None of
    /// that says that it serves another one.
    Now,
    /// It has no `/props`, and its list of models gave no answer.
    NoProps,
    /// It has no `/props`, and no list that gives this model's size: another program is there, or another model.
    Other,
}

/// The size a server's `GET /v1/models` gives for this model, as vLLM and SGLang do: `max_model_len`, the most tokens
/// of one conversation, answer included. Kept in the words of the server, as an answer to `GET /props` is.
fn listed_size(list: &Value, model: &str) -> Option<Value> {
    let entry = list["data"].as_array()?.iter().find(|m| m["id"] == model)?;
    let said = json!({MAX_MODEL_LEN: entry[MAX_MODEL_LEN]});
    room_of(&said).is_some().then_some(said)
}

/// How vLLM and SGLang name a model's size in their list.
const MAX_MODEL_LEN: &str = "max_model_len";

/// llama.cpp's `GET /props?model=MODEL&autoload=false`, asked until `until`, with the status of the answer: a server
/// with a password refuses it (401), also an older one whose list of models is open. A router reads the model from the
/// query, and with `autoload=false` it answers only of a model it has loaded, instead of loading one (many gigabytes)
/// to answer a question; a server of one model reads neither.
fn props_until(
    server: &ModelServer,
    password: Option<&Password>,
    until: Instant,
) -> Option<(u16, Option<Value>)> {
    if server.scheme == Scheme::Https || server.key.is_some() || server.model.is_empty() {
        return None;
    }
    // A model's name holds letters, digits and `. _ : / - @ +` (`agent::server::model_ok`); of these a query reads
    // only `+` as something else, a blank.
    let path = format!(
        "/props?model={}&autoload=false",
        server.model.replace('+', "%2B")
    );
    let (status, answer) = get_on(
        connect(server, password, until).ok()?,
        password,
        &server.place(),
        &path,
        until,
        |s| (200..300).contains(&s),
    )
    .ok()?;
    let said = (200..300)
        .contains(&status)
        .then(|| json_in(&answer).filter(Value::is_object))
        .flatten();
    Some((status, said))
}

/// What a server said of itself is kept this long: it is started again with other settings, or its model loaded again
/// with its vision part, now and then, not every minute.
const KEPT: Duration = Duration::from_secs(600);
/// No answer, or one that says nothing Workroom reads, is kept a minute: a server that was down, or still loading its
/// model, is asked again soon.
const NO_ANSWER_KEPT: Duration = Duration::from_secs(60);

/// What is kept of a server.
struct Kept {
    /// When it was asked.
    at: Instant,
    /// What it said of itself.
    said: Option<Arc<Value>>,
    /// How much its model thinks, and when that was asked ([`thinking`]): only where somebody needed to know.
    thinks: Option<Thought>,
    /// What was last found of that, with what the server said of itself then: it counts on while the server is only slow
    /// ([`thinking::same_model`]).
    found: Option<(Arc<Value>, Thinks)>,
}

/// What each server answered to [`server_props`], by [`kept_as`].
static KNOWN: Mutex<BTreeMap<String, Kept>> = Mutex::new(BTreeMap::new());

/// One name for a server and the model asked of it: two accounts with the same one share the server.
pub(in crate::engine) fn server_key(server: &ModelServer) -> String {
    format!("{} {}", server.base_url(), server.model)
}

/// The name its answers are kept under: one asked without the password it wants says nothing, which is no answer for
/// an account that has one.
fn kept_as(server: &ModelServer) -> String {
    let with = match &server.password {
        Some(at) => format!(" with the password of {}", at.account),
        None => String::new(),
    };
    format!("{}{with}", server_key(server))
}

/// Whether what a server said still counts. An answer is kept whole: one that says any of what Workroom reads is as
/// good as it gets for [`KEPT`], since a server that leaves a part out leaves it out the next minute too.
fn fresh(kept: &Kept) -> bool {
    let tells = kept.said.as_deref().is_some_and(tells);
    kept.at.elapsed() < if tells { KEPT } else { NO_ANSWER_KEPT }
}

/// Whether an answer says any of what Workroom reads.
fn tells(said: &Value) -> bool {
    share_of(said).is_some() || room_of(said).is_some() || vision_of(said).is_some()
}

/// What was kept of a server, while it counts; the inner None is a server that gave no answer.
fn kept(server: &ModelServer) -> Option<Option<Arc<Value>>> {
    lock(&KNOWN)
        .get(&kept_as(server))
        .filter(|kept| fresh(kept))
        .map(|kept| kept.said.clone())
}

/// What the server last said of itself, when it was asked lately; nothing is asked.
pub(in crate::engine) fn known_props(server: &ModelServer) -> Option<Arc<Value>> {
    kept(server).flatten()
}

/// What the server says of itself ([`server_props`]), asked of it unless it was asked lately. The question takes at
/// most a few seconds; call it outside every lock.
pub(in crate::engine) fn props_lately(server: &ModelServer) -> Option<Arc<Value>> {
    if let Some(said) = kept(server) {
        return said;
    }
    let asked = Instant::now();
    keep_newer(server, asked, server_props(server))
}

/// Keep what a server said when it was asked at `asked`, unless the answer to a later question is there already: two
/// can be under way at once, and the slower one is not the newer one. Gives the one that counts now. What was found of its
/// thinking stays beside it when it says the same of itself, or nothing that tells of another model ([`Nothing`]).
fn keep_newer(
    server: &ModelServer,
    asked: Instant,
    said: Result<Value, Nothing>,
) -> Option<Arc<Value>> {
    let mut known = lock(&KNOWN);
    let key = kept_as(server);
    if let Some(newer) = known.get(&key).filter(|kept| kept.at > asked) {
        return newer.said.clone();
    }
    let found = known.remove(&key).and_then(|kept| kept.found);
    let found = found.filter(|(of, _)| match &said {
        Ok(said) => thinking::same_model(of, said),
        Err(Nothing::Now) => true,
        // What was found by its list of models may still hold: such a server never had the page.
        Err(Nothing::NoProps) => of.get(MAX_MODEL_LEN).is_some(),
        Err(Nothing::Other) => false,
    });
    let said = said.ok().map(Arc::new);
    let kept = Kept {
        at: asked,
        said: said.clone(),
        thinks: None,
        found,
    };
    known.insert(key, kept);
    said
}

/// Drop the kept answer when the server was asked at `asked` and said nothing. It is not replaced by a "no answer" that
/// would count for a minute: the server may be starting again right now, and what needs it next asks again.
fn drop_kept(server: &ModelServer, asked: Instant) {
    let mut known = lock(&KNOWN);
    let key = kept_as(server);
    if known.get(&key).is_some_and(|kept| kept.at <= asked) {
        known.remove(&key);
    }
}

/// Drop what was kept of every model of the server at this place, when a person has it asked as a whole: it may serve
/// others now, or the same ones in another way. `localhost` and `127.0.0.1` are one place here.
fn forget(server: &ModelServer) {
    let mut places = vec![format!("{} ", server.base_url())];
    for (one, other) in [("127.0.0.1", "localhost"), ("localhost", "127.0.0.1")] {
        if server.host == one {
            places.push(format!(
                "{}://{other}:{} ",
                server.scheme.word(),
                server.port
            ));
        }
    }
    lock(&KNOWN).retain(|key, _| !places.iter().any(|p| key.starts_with(p)));
}

/// Put an answer in the kept ones, as if the server had given it `ago`.
#[cfg(test)]
pub(in crate::engine) fn said_before(server: &ModelServer, ago: Duration, said: Option<Value>) {
    let kept = Kept {
        at: Instant::now() - ago,
        said: said.map(Arc::new),
        thinks: None,
        found: None,
    };
    lock(&KNOWN).insert(server_key(server), kept);
}

/// Can the account's model read pictures, from what its server's `GET /props` said? llama.cpp says
/// `modalities.vision`, which is false when the model was loaded without its vision part (an mmproj file). Such a
/// server answers a picture in a message with an error, and the turn fails. None: not known; the account's program is
/// then taken at its word.
pub(in crate::engine) fn vision_of(props: &Value) -> Option<bool> {
    props["modalities"]["vision"].as_bool()
}

/// The most requests a server can be said to answer at once, and the most tokens of room it can be said to give each:
/// a larger number in an answer is not a count of anything, and is read as no answer.
const MAX_AT_ONCE: u64 = 4096;
const MAX_ROOM: u64 = 100_000_000;

/// How many requests a model server answers at once, from what it said: llama.cpp's `total_slots` (its `--parallel`).
/// A server with one slot answers one request and keeps the next waiting until it ends. None when it does not say:
/// vLLM and SGLang don't, and nothing is guessed of them.
pub(in crate::engine) fn share_of(said: &Value) -> Option<u32> {
    said["total_slots"]
        .as_u64()
        .filter(|n| (1..=MAX_AT_ONCE).contains(n))
        .map(|n| n as u32)
}

/// How many tokens of room a model server gives each conversation, from what it said: llama.cpp's slots' `n_ctx`
/// (`default_generation_settings`), or the `max_model_len` of a list of models ([`listed_size`]).
pub(in crate::engine) fn room_of(said: &Value) -> Option<u32> {
    let room = |n: &Value| n.as_u64().filter(|n| (1..=MAX_ROOM).contains(n));
    room(&said["default_generation_settings"]["n_ctx"])
        .or_else(|| room(&said[MAX_MODEL_LEN]))
        .map(|n| n as u32)
}

/// An HTTP answer's head and body, when the head has ended.
fn split_answer(answer: &[u8]) -> Option<(String, &[u8])> {
    let at = answer.windows(4).position(|w| w == b"\r\n\r\n")?;
    Some((
        String::from_utf8_lossy(&answer[..at]).to_lowercase(),
        &answer[at + 4..],
    ))
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim() == name)
        .map(|(_, v)| v.trim())
}

/// Whether an answer is all there: its body as long as its `Content-Length`, or a chunked body's last chunk read.
fn whole(answer: &[u8]) -> bool {
    let Some((head, body)) = split_answer(answer) else {
        return false;
    };
    if let Some(n) = header(&head, "content-length").and_then(|n| n.parse::<usize>().ok()) {
        return body.len() >= n;
    }
    // The chunks are walked only where the body could end here: a chunk may hold the same letters as the end does.
    header(&head, "transfer-encoding").is_some_and(|t| t.contains("chunked"))
        && body.ends_with(b"\r\n\r\n")
        && chunks(body).1
}

/// The body of an answer whose body comes in chunks, put together; what cannot be read ends it.
fn unchunk(body: &[u8]) -> Vec<u8> {
    chunks(body).0
}

/// A chunked body put together as far as it can be read, and whether its last chunk (of size 0) is there.
fn chunks(mut body: &[u8]) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    while let Some(eol) = body.windows(2).position(|w| w == b"\r\n") {
        let size = String::from_utf8_lossy(&body[..eol]);
        let Ok(n) = usize::from_str_radix(size.split(';').next().unwrap_or("").trim(), 16) else {
            break;
        };
        if n == 0 {
            return (out, true);
        }
        let start = eol + 2;
        // The size is the server's word: one past what this answer holds ends it, however large.
        let Some(end) = start.checked_add(n).filter(|&end| end <= body.len()) else {
            break;
        };
        out.extend_from_slice(&body[start..end]);
        body = body.get(end + 2..).unwrap_or(&[]);
    }
    (out, false)
}

/// The JSON an answer's body holds, put together when it came in chunks.
fn json_in(answer: &[u8]) -> Option<Value> {
    let (head, body) = split_answer(answer)?;
    if header(&head, "transfer-encoding").is_some_and(|t| t.contains("chunked")) {
        serde_json::from_slice(&unchunk(body)).ok()
    } else {
        serde_json::from_slice(body).ok()
    }
}

/// The names of the models a `/v1/models` answer lists: the OpenAI shape's `data[].id` (what llama.cpp, vLLM and
/// Ollama answer), else a `models[]` list's `id`, `model` or `name`. None when the answer holds no such list.
fn models_in(answer: &[u8]) -> Option<Vec<String>> {
    let v = json_in(answer)?;
    let named = |list: &Value, keys: &[&str]| -> Option<Vec<String>> {
        let list = list.as_array()?;
        Some(
            list.iter()
                .filter_map(|m| keys.iter().find_map(|k| m[*k].as_str()))
                .map(str::to_string)
                .collect(),
        )
    };
    named(&v["data"], &["id"]).or_else(|| named(&v["models"], &["id", "model", "name"]))
}

/// The status of an HTTP answer, from its first line.
fn status_of(head: &[u8]) -> Option<u16> {
    let text = String::from_utf8_lossy(head);
    let mut words = text.lines().next()?.split(' ');
    if !words.next()?.starts_with("HTTP/1.") {
        return None;
    }
    words
        .next()?
        .parse::<u16>()
        .ok()
        .filter(|s| (100..600).contains(s))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::net::TcpListener;

    /// As a person has it asked.
    fn server_answers(server: &ModelServer) -> Value {
        super::server_answers(server, Asker::Person)
    }

    /// The end of a chunked body is its chunk of size 0, not the same letters inside a chunk, even where the answer has
    /// come just so far.
    #[test]
    fn the_end_of_a_chunked_answer_inside_a_chunk_is_not_its_end() {
        let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        let so_far = format!("{head}b\r\n{{\"a\"\r\n0\r\n\r\n");
        assert!(!whole(so_far.as_bytes()));
        assert!(whole(format!("{so_far}\r\n0\r\n\r\n").as_bytes()));
        assert!(whole(format!("{head}0\r\nX-Sum: 1\r\n\r\n").as_bytes()));
        // Sent in two parts, with the split where the first one looks like an end.
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut conn, _) = far.accept().unwrap();
            let _ = conn.read(&mut [0u8; 1024]);
            // JSON takes line ends between its parts: `{"data":` CR LF `0`... is made of blanks and a number.
            let _ = conn.write_all(format!("{head}c\r\n{{\"n\":\r\n0\r\n\r\n").as_bytes());
            std::thread::sleep(Duration::from_millis(200));
            let _ = conn.write_all(b"\r\n1\r\n}\r\n0\r\n\r\n");
            std::thread::sleep(Duration::from_secs(1));
        });
        let server = ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap();
        assert_eq!(server_props(&server), Ok(json!({"n": 0})));
    }

    #[test]
    fn a_chunk_size_past_what_the_answer_holds_ends_the_body_without_a_panic() {
        // A size so large that adding it to the start overflows: the server's word, not this program's arithmetic.
        assert_eq!(unchunk(b"ffffffffffffffff\r\nabc\r\n0\r\n\r\n"), b"");
        assert_eq!(unchunk(b"2\r\nab\r\nffffffffffffffff\r\nabc\r\n"), b"ab");
        assert_eq!(
            unchunk(b"5\r\nab\r\n"),
            b"",
            "a chunk cut short is not taken"
        );
        assert_eq!(unchunk(b"2\r\nab\r\n1\r\nc\r\n0\r\n\r\n"), b"abc");
    }

    #[test]
    fn a_server_that_is_off_is_told_from_one_that_loads_one_that_is_silent_and_one_that_is_there() {
        let (_held, port) = nobodys_port();
        let nobody = ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap();
        assert_eq!(stands(&nobody), Stands::Off);
        // A tunnel whose other end is gone takes the connection and ends it.
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut conn in far.incoming().flatten() {
                let _ = conn.read(&mut [0u8; 1024]);
            }
        });
        let tunnel = ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap();
        assert_eq!(stands(&tunnel), Stands::Off);
        assert_eq!(stands(&serve(None)), Stands::Silent);
        for (status, want) in [
            (503, Stands::Loading),
            (502, Stands::Off),
            (504, Stands::Off),
            // Waiting helps with none of these.
            (200, Stands::Answers),
            (401, Stands::Answers),
            (404, Stands::Answers),
            (500, Stands::Answers),
        ] {
            let server = serve_pages(vec![("/v1/models", status, "", json!({}))]);
            assert_eq!(stands(&server), want, "{status}");
        }
    }

    /// A port of 127.0.0.1 that refuses every connection for as long as the socket beside it is held. The socket has
    /// the port and never listens: one that was only free again could be taken by another test before it is asked.
    pub(super) fn nobodys_port() -> (std::os::fd::OwnedFd, u16) {
        use rustix::net::{bind, getsockname, socket_with, AddressFamily, SocketFlags, SocketType};
        let held = socket_with(
            AddressFamily::INET,
            SocketType::STREAM,
            SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        let any = std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, 0);
        bind(&held, &any).unwrap();
        let at = std::net::SocketAddrV4::try_from(getsockname(&held).unwrap()).unwrap();
        (held, at.port())
    }

    pub(super) fn serve(answer: Option<&'static str>) -> ModelServer {
        serve_counted(answer).0
    }

    /// The pages of a stand-in server: the path with its query, the status, more lines of the head, and the body.
    pub(super) type Pages = Vec<(&'static str, u16, &'static str, Value)>;

    /// A stand-in server that answers each path in its own way, and any other with 404.
    pub(super) fn serve_pages(pages: Pages) -> ModelServer {
        serve_to("", pages)
    }

    /// The same, but only to one that brings this password. Anybody else is told off with the words they brought, as
    /// some servers do.
    pub(super) fn serve_to(wanted: &'static str, pages: Pages) -> ModelServer {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut conn in far.incoming().flatten() {
                // The whole request is read first: an end with some of it unread would reset the connection.
                let mut asked = Vec::new();
                let mut buf = [0u8; 4096];
                while !whole(&asked) && !(asked.starts_with(b"GET") && asked.ends_with(b"\r\n\r\n"))
                {
                    match conn.read(&mut buf) {
                        Ok(n) if n > 0 => asked.extend_from_slice(&buf[..n]),
                        _ => break,
                    }
                }
                let asked = String::from_utf8_lossy(&asked).to_string();
                let path = asked.split(' ').nth(1).unwrap_or("");
                let none = ("", 404, "", json!({"error": {"message": "File Not Found"}}));
                let (_, status, head, body) = pages.iter().find(|p| p.0 == path).unwrap_or(&none);
                let brought = asked
                    .split_once("Authorization: Bearer ")
                    .map(|(_, rest)| rest);
                let brought = brought.and_then(|rest| rest.lines().next()).unwrap_or("");
                let told_off = json!({"error": {"message": format!("Invalid API Key {brought}")}});
                let (status, body) = match wanted {
                    word if word.is_empty() || word == brought => (status, body),
                    _ => (&401, &told_off),
                };
                let body = body.to_string();
                let _ = conn.write_all(
                    format!(
                        "HTTP/1.1 {status} X\r\n{head}Content-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            }
        });
        ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap()
    }

    /// The person started the server again and opened Accounts: what it says now is what the next task goes by.
    #[test]
    fn a_fresh_answer_takes_the_kept_ones_place() {
        let mut up = serve(Some(ok_with(
            &json!({"data": [{"id": "m"}], "total_slots": 4}),
        )));
        up.model = "asked-afresh".into();
        let slots = |s: &ModelServer| known_props(s).as_deref().and_then(share_of);
        said_before(&up, Duration::from_secs(5), Some(json!({"total_slots": 1})));
        server_answers(&up);
        assert_eq!(slots(&up), Some(4));
        // A server that is down for a moment: its old answer no longer counts, and it is asked again when needed.
        let (_held, port) = nobodys_port();
        let mut down = up.clone();
        down.port = port;
        said_before(
            &down,
            Duration::from_secs(5),
            Some(json!({"total_slots": 1})),
        );
        server_answers(&down);
        assert!(kept(&down).is_none());
    }

    /// Accounts asks each server again by itself. One that is busy with a long answer misses its three seconds, and
    /// what it said of its model still holds: without it, a picture would go to a model that reads none.
    #[test]
    fn a_server_that_was_only_slow_keeps_its_answer_unless_a_person_asked() {
        let blind = || Some(json!({"modalities": {"vision": false}}));
        let recent = Duration::from_secs(5);
        let vision = |s: &ModelServer| known_props(s).as_deref().and_then(vision_of);
        // The whole of it is late, or only what it says of itself.
        let silent = serve(None);
        let mut half = serve(Some(ok_with(&json!([]))));
        half.model = "no-props".into();
        let list_only = serve_pages(vec![(
            "/v1/models",
            200,
            "",
            json!({"data": [{"id": "m"}]}),
        )]);
        std::thread::scope(|scope| {
            for server in [&silent, &half, &list_only] {
                scope.spawn(move || {
                    said_before(server, recent, blind());
                    super::server_answers(server, Asker::Workroom);
                    assert_eq!(vision(server), Some(false), "{}", server.base_url());
                    server_answers(server);
                    assert_eq!(vision(server), None, "a person asked");
                });
            }
        });
        // Nothing listens there any more: it was stopped, and may come back with another model.
        let (_held, port) = nobodys_port();
        let mut down = silent.clone();
        down.port = port;
        said_before(&down, recent, blind());
        super::server_answers(&down, Asker::Workroom);
        assert_eq!(vision(&down), None);
    }

    /// The page asks the programs again by itself when one's sign-in, update or install has ended. A server that is busy
    /// just then keeps its answer; "Check again", pressed by a person, lets it go.
    #[test]
    fn a_program_that_ended_does_not_ask_a_busy_server_as_a_person_does() {
        use crate::engine::accounts::{server_usage, Afresh};
        let mut busy = serve(None);
        busy.model = "busy-when-a-program-ended".into();
        said_before(
            &busy,
            Duration::from_secs(5),
            Some(json!({"modalities": {"vision": false}})),
        );
        let vision = || known_props(&busy).as_deref().and_then(vision_of);
        server_usage(&busy, Afresh::from_query(Some("programs")));
        assert_eq!(vision(), Some(false));
        server_usage(&busy, Afresh::from_query(Some("1")));
        assert_eq!(vision(), None, "a person asked");
    }

    /// A question that began before the server was started again ends with nothing, after a newer one had its answer.
    #[test]
    fn an_older_nothing_does_not_take_a_newer_answers_place() {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        let server = ModelServer::parse(&format!("http://127.0.0.1:{port}"), "older").unwrap();
        let slow = {
            let server = server.clone();
            std::thread::spawn(move || props_lately(&server))
        };
        // Asked, and not answered yet.
        let (mut conn, _) = far.accept().unwrap();
        let _ = conn.read(&mut [0u8; 1024]);
        let newer = json!({"total_slots": 4});
        keep_newer(&server, Instant::now(), Ok(newer.clone()));
        drop(conn);
        assert_eq!(slow.join().unwrap().as_deref(), Some(&newer));
        assert_eq!(known_props(&server).as_deref(), Some(&newer));
        // Nor does it drop it.
        drop_kept(&server, Instant::now() - Duration::from_secs(60));
        assert!(known_props(&server).is_some());
    }

    /// The stand-in server, and how many times it was asked.
    fn serve_counted(answer: Option<&'static str>) -> (ModelServer, Arc<AtomicUsize>) {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        std::thread::spawn(move || {
            for conn in far.incoming().flatten() {
                count.fetch_add(1, Ordering::SeqCst);
                let mut conn = conn;
                let mut buf = [0u8; 1024];
                let _ = conn.read(&mut buf);
                match answer {
                    Some(text) => {
                        let _ = conn.write_all(text.as_bytes());
                    }
                    // Hold the connection and say nothing.
                    None => std::thread::sleep(Duration::from_secs(5)),
                }
            }
        });
        let server = ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap();
        (server, asked)
    }

    /// An answer of 200 with this body.
    fn ok_with(body: &Value) -> &'static str {
        let body = body.to_string();
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
        Box::leak((head + &body).into_boxed_str())
    }

    /// How many agents a server answers at once and whether its model reads pictures come in one answer: whichever
    /// is wanted first asks, and the other reads what was kept.
    #[test]
    fn a_server_is_asked_once_for_all_it_says_of_itself() {
        use super::super::{offers::server_vision, serving::serving};
        let both = json!({"total_slots": 4, "modalities": {"vision": false}});
        for vision_first in [true, false] {
            let (mut server, asked) = serve_counted(Some(ok_with(&both)));
            server.model = format!("asked-once-{vision_first}");
            for vision in [vision_first, !vision_first, vision_first] {
                if vision {
                    assert_eq!(server_vision(&server), Some(false));
                } else {
                    assert_eq!(serving(&server).and_then(|s| s.at_once), Some(4));
                }
            }
            assert_eq!(asked.load(Ordering::SeqCst), 1, "{}", server.model);
        }
    }

    /// An answer that says one of the two is kept whole for ten minutes. No answer, or one that says neither, is
    /// kept a minute.
    #[test]
    fn an_answer_that_says_a_part_is_kept_as_long_as_a_whole_one() {
        let now = json!({"total_slots": 9});
        for (i, (said, ago, asks)) in [
            (Some(json!({"total_slots": 4})), 120, 0),
            (Some(json!({"modalities": {"vision": true}})), 120, 0),
            (Some(json!({"total_slots": 4})), 601, 1),
            (Some(json!({"error": "no such page"})), 30, 0),
            (Some(json!({"error": "no such page"})), 61, 1),
            (None, 30, 0),
            (None, 61, 1),
        ]
        .into_iter()
        .enumerate()
        {
            let (mut server, asked) = serve_counted(Some(ok_with(&now)));
            server.model = format!("kept-a-while-{i}");
            said_before(&server, Duration::from_secs(ago), said.clone());
            let got = props_lately(&server);
            assert_eq!(asked.load(Ordering::SeqCst), asks, "{said:?} {ago} s ago");
            let want = if asks == 1 { Some(now.clone()) } else { said };
            assert_eq!(got.as_deref(), want.as_ref());
        }
    }

    fn serve_model(answer: &'static str, model: &str) -> ModelServer {
        let mut s = serve(Some(answer));
        s.model = model.to_string();
        s
    }

    #[test]
    fn a_model_servers_list_says_whether_it_offers_the_accounts_model() {
        // As llama.cpp's server answers (the shape of its answer, written for this test).
        let llama = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 105\r\n\r\n\
            {\"models\":[{\"name\":\"qwen3-coder\",\"model\":\"qwen3-coder\"}],\"object\":\"list\",\"data\":[{\"id\":\"qwen3-coder\"}]}";
        let here = server_answers(&serve_model(llama, "qwen3-coder"));
        assert_eq!(
            (&here["model_listed"], &here["models"]),
            (&json!(true), &json!(["qwen3-coder"])),
            "{here}"
        );
        let typo = server_answers(&serve_model(llama, "qwen-4"));
        assert_eq!(
            (&typo["ok"], &typo["model_listed"], &typo["models"]),
            (&json!(true), &json!(false), &json!(["qwen3-coder"])),
            "{typo}"
        );
        // In chunks, as a server that does not say the length sends it.
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
            10\r\n{\"data\":[{\"id\":\"\r\n\
            10\r\na\"},{\"id\":\"b\"}]}\r\n0\r\n\r\n";
        let two = server_answers(&serve_model(chunked, "b"));
        assert_eq!(
            (&two["model_listed"], &two["models"]),
            (&json!(true), &json!(["a", "b"])),
            "{two}"
        );
        // No list in the answer: nothing is said of the model.
        let bare = server_answers(&serve_model(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
            "m",
        ));
        assert!(
            bare.get("model_listed").is_none() && bare.get("models").is_none(),
            "{bare}"
        );
    }

    /// llama.cpp's server says whether the model it loaded reads pictures (`modalities.vision` of `GET /props`); any
    /// other answer, or none, says nothing.
    #[test]
    fn a_model_server_says_whether_its_model_reads_pictures() {
        let server_vision = |server: &ModelServer| vision_of(&server_props(server).ok()?);
        let props = |vision: &str| -> &'static str {
            let body = format!(
                "{{\"model_alias\":\"m\",\"modalities\":{{\"vision\":{vision},\"audio\":false}}}}"
            );
            Box::leak(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_boxed_str())
        };
        assert_eq!(server_vision(&serve(Some(props("false")))), Some(false));
        assert_eq!(server_vision(&serve(Some(props("true")))), Some(true));
        // In chunks, too.
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
            12\r\n{\"modalities\":{\"vi\r\n\
            d\r\nsion\":false}}\r\n0\r\n\r\n";
        assert_eq!(server_vision(&serve(Some(chunked))), Some(false));
        assert_eq!(
            server_vision(&serve(Some(
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"
            ))),
            None
        );
        assert_eq!(
            server_vision(&serve(Some(
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}"
            ))),
            None
        );
        assert_eq!(server_vision(&serve(None)), None);
        // A key account's provider is never asked.
        let mut keyed = serve(Some(props("false")));
        keyed.key = Some(agent::server::KeyHeader {
            header: "x-api-key".into(),
            api: None,
        });
        assert_eq!(server_vision(&keyed), None);
    }

    /// llama.cpp's server says how many requests it answers at once (`total_slots`, its `--parallel`) and the room
    /// each gets (`default_generation_settings.n_ctx`); Accounts shows both. Another answer says nothing.
    #[test]
    fn a_model_server_says_how_many_agents_it_answers_at_once() {
        let both = |said: &Value| (share_of(said), room_of(said));
        assert_eq!(
            both(&json!({"total_slots": 1, "default_generation_settings": {"n_ctx": 131072}})),
            (Some(1), Some(131_072))
        );
        assert_eq!(both(&json!({"total_slots": 4})), (Some(4), None));
        for not in [
            json!({}),
            json!({"total_slots": 0}),
            json!({"total_slots": -1}),
            json!({"total_slots": "4"}),
            json!({"total_slots": 1_000_000}),
        ] {
            assert_eq!(share_of(&not), None, "{not}");
        }
        // Too large a room is no room.
        assert_eq!(
            both(
                &json!({"total_slots": 2, "default_generation_settings": {"n_ctx": 1_000_000_000_u64}})
            ),
            (Some(2), None)
        );
        // Asked with the list of models: one answer that holds both, as the test server gives every request.
        let body = r#"{"data":[{"id":"m"}],"total_slots":4,"default_generation_settings":{"n_ctx":32768}}"#;
        let answer: &'static str = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_boxed_str(),
        );
        let v = server_answers(&serve_model(answer, "m"));
        assert_eq!(
            (&v["at_once"], &v["room"]),
            (&json!(4), &json!(32768)),
            "{v}"
        );
        // A server that says nothing of it: nothing is said.
        let bare = server_answers(&serve_model(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
            "m",
        ));
        assert!(
            bare.get("at_once").is_none() && bare.get("room").is_none(),
            "{bare}"
        );
    }

    /// vLLM and SGLang have no `GET /props`: they give a model's size in their list. What they say is kept like
    /// llama.cpp's answer, for tasks and for Accounts, and nothing is said of how many they answer at once.
    #[test]
    fn a_server_that_gives_the_size_in_its_list_says_the_room() {
        use super::super::serving::{serving, Serving};
        let list = json!({"object": "list", "data": [
            {"id": "Qwen/Qwen3-8B", "owned_by": "vllm", "max_model_len": 40960},
            {"id": "my-lora", "owned_by": "vllm", "max_model_len": null}]});
        let up = serve_pages(vec![("/v1/models", 200, "", list.clone())]);
        // A server that answers a page it does not have with 200 and an error, as LM Studio does.
        let odd = serve_pages(vec![
            ("/v1/models", 200, "", list),
            (
                "/props?model=Qwen/Qwen3-8B&autoload=false",
                200,
                "",
                json!({"error": "Unexpected endpoint"}),
            ),
        ]);
        let of = |server: &ModelServer, model: &str| ModelServer {
            model: model.into(),
            ..server.clone()
        };
        let room = Some(Serving {
            at_once: None,
            room: Some(40_960),
        });
        for up in [&up, &odd] {
            // A task asks by itself.
            let one = of(up, "Qwen/Qwen3-8B");
            assert_eq!(serving(&one), room);
            // Accounts asks, and tasks go by what it was told.
            drop_kept(&one, Instant::now());
            let v = super::server_answers(&one, Asker::Workroom);
            assert_eq!(v["room"], json!(40_960), "{v}");
            assert!(v.get("at_once").is_none(), "{v}");
            assert_eq!(known_props(&one).as_deref().and_then(room_of), Some(40_960));
            // One that gives no size, and one it does not list: nothing is said.
            for other in ["my-lora", "not-listed"] {
                assert_eq!(serving(&of(up, other)), None, "{other}");
                let v = server_answers(&of(up, other));
                assert!(v.get("room").is_none(), "{v}");
            }
        }
    }

    /// The account `id` of a data folder of its own at this server, which asks for a password.
    pub(super) fn wants_password(server: &ModelServer, home: &Path, id: &str) -> ModelServer {
        let at = agent::server::PasswordAt {
            data: home.to_path_buf(),
            account: id.into(),
        };
        server.clone().with_password(at).unwrap()
    }

    #[test]
    fn a_server_with_a_password_is_asked_with_the_one_kept_for_its_account() {
        const WORD: &str = "a-made-up-word";
        let place = testdir::TestDir::new("model-server", "password");
        let home = place.path().to_path_buf();
        let mut server = serve_to(
            WORD,
            vec![
                (
                    "/v1/models",
                    200,
                    "",
                    json!({"data": [{"id": "qwen", "max_model_len": 40960}]}),
                ),
                ("/health", 200, "", json!({})),
            ],
        );
        server.model = "qwen".into();
        // An account that names none is told that the server asks for one.
        let v = server_answers(&server);
        assert_eq!(
            (&v["password"], &v["ok"]),
            (&json!("wanted"), &json!(false)),
            "{v}"
        );
        assert_eq!(server_props(&server), Err(Nothing::Now));
        // One that names it and has none: the server is not asked.
        let ours = wants_password(&server, &home, "ours");
        let v = server_answers(&ours);
        assert_eq!(
            (&v["password"], &v["known"]),
            (&json!("missing"), &json!(false)),
            "{v}"
        );
        let bound = keys::Bound::of(&ours).unwrap();
        let keep = |word: &str| {
            keys::set(&home, keys::Owner::Login("ours"), word, &bound, 1).unwrap();
        };
        keep("another");
        let v = server_answers(&ours);
        assert_eq!(v["password"], "refused", "{v}");
        assert!(!v.to_string().contains("another"), "{v}");
        keep(WORD);
        let v = server_answers(&ours);
        assert_eq!(
            (&v["password"], &v["ok"], &v["room"]),
            (&Value::Null, &json!(true), &json!(40960)),
            "{v}"
        );
        assert!(!v.to_string().contains(WORD), "{v}");
        assert!(server_props(&ours).is_ok());
        // What it said to one with the password is not what one without it hears, though both share the server.
        assert_eq!(server_key(&ours), server_key(&server));
        assert!(known_props(&ours).is_some() && known_props(&server).is_none());
        // Kept for one address, it goes to no other: the server is not even asked.
        let moved = ModelServer {
            port: serve(None).port,
            ..ours
        };
        assert_eq!(server_answers(&moved)["password"], "missing");
    }

    /// llama.cpp's older builds give their list to anyone and refuse the rest; a gate of another kind that has no such
    /// page for anyone says nothing of a password.
    #[test]
    fn a_list_open_to_anyone_does_not_hide_that_a_password_is_wanted() {
        for (head, want) in [
            ("Server: llama.cpp\r\n", json!("wanted")),
            ("", Value::Null),
        ] {
            let mut server = serve_pages(vec![
                ("/v1/models", 200, head, json!({"data": [{"id": "m"}]})),
                ("/props?model=m&autoload=false", 401, head, json!({})),
            ]);
            server.model = "m".into();
            assert_eq!(server_answers(&server)["password"], want, "{head:?}");
        }
    }

    #[test]
    fn a_model_server_answers_or_does_not_within_three_seconds() {
        let up = server_answers(&serve(Some(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
        )));
        assert_eq!(
            (
                &up["known"],
                &up["server_answers"],
                &up["status"],
                &up["ok"]
            ),
            (&json!(true), &json!(true), &json!(200), &json!(true)),
            "{up}"
        );
        assert!(up["source"].as_str().unwrap().ends_with("/v1/models"));
        // A server that wants a key still answers.
        let locked = server_answers(&serve(Some("HTTP/1.1 401 Unauthorized\r\n\r\n")));
        assert_eq!(
            (&locked["server_answers"], &locked["status"], &locked["ok"]),
            (&json!(true), &json!(401), &json!(false))
        );
        let noise = server_answers(&serve(Some("SSH-2.0-something\r\n")));
        assert_eq!(noise["server_answers"], json!(false), "{noise}");

        let started = Instant::now();
        let silent = server_answers(&serve(None));
        assert_eq!(silent["server_answers"], json!(false), "{silent}");
        assert!(
            started.elapsed() < Duration::from_millis(4500),
            "it waits three seconds, not more"
        );

        let (_held, port) = nobodys_port();
        let down =
            server_answers(&ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap());
        assert_eq!(
            (&down["known"], &down["server_answers"]),
            (&json!(true), &json!(false))
        );

        let tls =
            server_answers(&ModelServer::parse(&format!("https://127.0.0.1:{port}"), "m").unwrap());
        assert_eq!(
            (&tls["known"], &tls["connects"]),
            (&json!(false), &json!(false)),
            "{tls}"
        );
    }
}
