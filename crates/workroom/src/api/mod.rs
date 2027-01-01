//! The HTTP API and the page. It listens on 127.0.0.1 unless told another address, takes changes only as JSON from
//! its own page, and holds no logic of its own (`engine.rs` has it).
//!
//! A request straight from the user who started it, on this machine and addressed to this machine, is let in as
//! it always was. Any other request (another machine, another account here, a proxy, another host name) needs the
//! page password: without one it is refused, and with one it gets the sign-in page until its browser signs in. On
//! another address with no password yet, the start prints a one-time setup link: until it is used, a request from
//! elsewhere gets only the page that chooses the password.
//!
//! One address is answered without the page password, to anyone who can reach the port: `POST /hooks/ID`, a
//! webhook (`engine/intake.rs`). The request's signature, made with that hook's key, is what lets it in. It is
//! handled before the password is asked for and reaches nothing else: no route of `/api/`, no file of the page.
//!
//!   workroom start [--home DIR] [--host ADDRESS] [--port N]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use signin::address_key;

use crate::checks;
use crate::engine::whose_move::Sender;
use crate::engine::{lock, no, now, Afresh, Config, Engine, Refusal, Seen, R};
use crate::machine_checks;
use crate::password;
use crate::people::Standing;
use crate::settings::{self, Settings};

// The parts of the module, whose items are named as the module's own.
mod apart;
mod conn;
use conn::Conn;
mod gate;
use gate::*;
mod http;
use http::*;
mod key_notice;
use key_notice::route;
mod place;
mod restart;
mod routes;
use routes::*;
mod secure;
use secure::*;
mod starting;

const MAX_HEAD: usize = 64 * 1024;
/// The most a signed-in or local request may carry: enough for MAX_ATTACHMENTS (6) base64 images or documents plus
/// JSON overhead. Unsigned requests stay capped at [`MAX_BODY_SIGNED_OUT`].
const MAX_BODY: usize = 12 * 1024 * 1024;
/// The most a request may carry from a browser that has not signed in, or come from this user: a password or a setup
/// code, and nothing larger. A body is read before the request is answered, so without this anyone who reaches the
/// port could have the server hold [`MAX_BODY`] for each of their connections.
const MAX_BODY_SIGNED_OUT: usize = 16 * 1024;
/// The most connections served at once. One more is closed at once: a page and its live updates take a few, and
/// anyone who reaches the port could otherwise open one thread each until the machine runs out.
const MAX_OPEN: usize = 256;
/// The most of them one address holds at once, unless it is this user's own program on this machine: a page and its
/// live updates take a few, a few browsers behind one router a few more.
const MAX_OPEN_PER_ADDRESS: usize = 32;
/// The connections kept for this user's own programs on this machine: all other addresses together hold at most
/// `MAX_OPEN - KEPT_FOR_ME`, so the page on this machine always gets in.
const KEPT_FOR_ME: usize = 32;

const INDEX_HTML: &str = include_str!("../../web/index.html");
/// The page's React program (the whole page but its markup), built from `web-app/` by scripts/build_page.sh and put here
/// by `build.rs`.
const UI_JS: &str = include_str!(concat!(env!("OUT_DIR"), "/ui.js"));
/// The pages and dialogs a visit does not start with, which ui.js fetches a moment after the page shows.
const UI_PAGES_JS: &str = include_str!(concat!(env!("OUT_DIR"), "/ui-pages.js"));
/// The workflow graph's part of it, which ui.js fetches only when it shows a graph, so a first visit fetches less.
const UI_GRAPH_JS: &str = include_str!(concat!(env!("OUT_DIR"), "/ui-graph.js"));
const UI_CSS: &str = include_str!(concat!(env!("OUT_DIR"), "/ui.css"));
/// The licences of the packages whose code is in ui.js and ui.css, written by its build.
const UI_LICENCES: &str = include_str!(concat!(env!("OUT_DIR"), "/ui-licences.txt"));
const SIGNIN_HTML: &str = include_str!("../../web/signin.html");
const SIGNIN_JS: &str = include_str!("../../web/signin.js");
const SIGNIN_CSS: &str = include_str!("../../web/signin.css");
const STARTING_JS: &str = include_str!("../../web/starting.js");
/// The design system's colours: a copy exported from the design source and pinned in `web/design/DESIGN-SOURCE` (see
/// `web/design/README.md`). ui.css carries it built in; the sign-in page loads it from here. Never edited here.
const DESIGN_THEME: &str = include_str!("../../web/design/theme.css");

/// A file of the page (`name` below `web/`), as it is sent: `built`, the text this program was built with.
/// `WORKROOM_TEST_WEB_DIR` (`test_hooks.rs`) names a folder to read the page's files from instead, each once, so that
/// the page tests see a page built again without the program being built again.
fn page_text(name: &str, built: &'static str) -> &'static str {
    if let Some(dir) = test_hook!("WORKROOM_TEST_WEB_DIR") {
        static READ: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);
        let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
        return read
            .get_or_insert_with(HashMap::new)
            .entry(name.to_string())
            .or_insert_with(|| {
                let at = std::path::Path::new(&dir).join(name);
                let text = std::fs::read_to_string(&at)
                    .unwrap_or_else(|e| panic!("the page tests' folder: {}: {e}", at.display()));
                Box::leak(text.into_boxed_str())
            });
    }
    built
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
    /// It came over HTTPS, to Workroom itself.
    secure: bool,
}

/// Is this request addressed to this machine's own loopback name, at this port?
fn addressed_here(headers: &HashMap<String, String>, port: u16) -> bool {
    let host = headers.get("host").map(String::as_str).unwrap_or("");
    [format!("127.0.0.1:{port}"), format!("localhost:{port}")]
        .iter()
        .any(|n| n == host)
}

/// Did a proxy pass this request on? A proxy on this machine may run as this user, and it must not lend its
/// connection to whoever it serves.
fn forwarded(headers: &HashMap<String, String>) -> bool {
    [
        "forwarded",
        "x-forwarded-for",
        "x-forwarded-host",
        "x-real-ip",
    ]
    .iter()
    .any(|h| headers.contains_key(*h))
}

/// Who is at the other end of a connection, as far as the kernel says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Peer {
    /// A program of the user who started Workroom, on this machine.
    Me,
    /// Something on this machine that is not shown to be this user: another account, or a connection whose owner
    /// cannot be found.
    Here,
    /// Another machine.
    Away,
}

/// Is this request straight from this user's own browser on this machine? Then it needs no sign-in, as before there
/// was a password. A request through a proxy or addressed to another name is not, even from this user.
fn own(peer: Peer, req: &Request, port: u16) -> bool {
    own_head(peer, &req.headers, port)
}

/// [`own`], from a request's head alone.
fn own_head(peer: Peer, headers: &HashMap<String, String>, port: u16) -> bool {
    peer == Peer::Me && addressed_here(headers, port) && !forwarded(headers)
}

/// Why a request that is not this user's own is refused when there is no page password.
fn without_password(peer: Peer, req: &Request, port: u16) -> &'static str {
    match peer {
        Peer::Me if !addressed_here(&req.headers, port) => {
            "Workroom answers only requests addressed to 127.0.0.1"
        }
        Peer::Me => {
            "a request passed on by a proxy needs a page password: run `workroom password set` on the machine"
        }
        Peer::Here => "this Workroom belongs to another user of this machine",
        Peer::Away => {
            "this Workroom has no page password, so it answers only its own user on its own machine: run \
             `workroom password set` there, or start it again for a new setup link"
        }
    }
}

/// The answer to a change that is not sent as JSON: what to send, to be copied.
const NOT_JSON: &str = "a change is sent as JSON, also one with no body. With curl, add -H 'content-type: application/json' \
     and the body; for a change with no body: -H 'content-type: application/json' -d '{}'";

/// If it changes something, does the request come from Workroom's own page? A page on another site can then not
/// post to it. Its origin must be the very host it is addressed to.
fn admit(req: &Request) -> Result<(), (u16, &'static str)> {
    // A read of the API from another site's page (an image, a script, a form) is refused too: some reads run
    // programs (the accounts' sign-in checks, `doctor`), and no answer is meant for another site. The browser says
    // where a request comes from (`Sec-Fetch-Site`); one that does not say is let through, as before.
    if req.path.starts_with("/api/")
        && req
            .headers
            .get("sec-fetch-site")
            .is_some_and(|s| s == "cross-site" || s == "same-site")
    {
        return Err((403, "the API answers only Workroom's own page"));
    }
    if req.method == "GET" {
        return Ok(());
    }
    if req.method != "POST" {
        return Err((405, "only GET and POST are used here"));
    }
    // Also for a change with no body: a second lock beside the origin below, since another site's page cannot send this
    // type without the browser asking first.
    if !req
        .headers
        .get("content-type")
        .is_some_and(|c| c.starts_with("application/json"))
    {
        return Err((415, NOT_JSON));
    }
    if let Some(origin) = req.headers.get("origin") {
        let host = req.headers.get("host").map(String::as_str).unwrap_or("");
        if host.is_empty()
            || (*origin != format!("http://{host}") && *origin != format!("https://{host}"))
        {
            return Err((403, "changes are taken only from Workroom's own page"));
        }
    }
    if req
        .headers
        .get("sec-fetch-site")
        .is_some_and(|s| s != "same-origin" && s != "none")
    {
        return Err((403, "changes are taken only from Workroom's own page"));
    }
    Ok(())
}

/// The user id that owns the other end of a connection made on this machine, read from the kernel's table of TCP
/// sockets (`/proc/net/tcp`): the row whose own address is the peer's and whose far address is Workroom's.
fn owner_in(table: &str, peer: (Ipv4Addr, u16), here: (Ipv4Addr, u16)) -> Option<u32> {
    let place = |(ip, port): (Ipv4Addr, u16)| {
        format!("{:08X}:{:04X}", u32::from_ne_bytes(ip.octets()), port)
    };
    let (local, remote) = (place(peer), place(here));
    table.lines().skip(1).find_map(|line| {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() > 7 && f[1] == local && f[2] == remote {
            f[7].parse().ok()
        } else {
            None
        }
    })
}

/// Who is at the other end of this connection. On this machine, the kernel's table of sockets names the user that
/// owns it: 127.0.0.1 is reachable by every account here, so the address alone does not say whose browser asks.
fn peer_of(stream: &TcpStream) -> Peer {
    let (Ok(peer), Ok(here)) = (stream.peer_addr(), stream.local_addr()) else {
        return Peer::Here;
    };
    match (peer.ip().to_canonical(), here.ip().to_canonical()) {
        (ip, _) if !ip.is_loopback() => Peer::Away,
        (IpAddr::V4(p), IpAddr::V4(h)) => {
            let Ok(table) = std::fs::read_to_string("/proc/net/tcp") else {
                return Peer::Here;
            };
            if owner_in(&table, (p, peer.port()), (h, here.port()))
                == Some(rustix::process::getuid().as_raw())
            {
                Peer::Me
            } else {
                Peer::Here
            }
        }
        _ => Peer::Here,
    }
}

/// The longest body a request may send, from its head. A body is read before anything is answered: only this user's
/// own request (by the rule that lets it in without a password, [`own`]), or a browser signed in now, may send a
/// large one. A proxy of this user's, or a name that was made to point at 127.0.0.1, is neither.
fn body_limit(
    gate: &Gate,
    peer: Peer,
    headers: &HashMap<String, String>,
    port: u16,
    at: i64,
) -> usize {
    let trusted = own_head(peer, headers, port) || gate.who(headers, at).is_some();
    if trusted {
        MAX_BODY
    } else {
        MAX_BODY_SIGNED_OUT
    }
}

/// The longest body a request to `/hooks/ID` may send: a hook's ([`crate::hooks::MAX_BODY`]) for a hook that is
/// there, and for any other id no more than a request that has not signed in may send. Anyone may send to a hook,
/// so a made-up id must not let a stranger have the server hold more.
fn hook_body_limit(known: bool) -> usize {
    if known {
        crate::hooks::MAX_BODY
    } else {
        MAX_BODY_SIGNED_OUT
    }
}

fn handle(
    engine: Arc<Engine>,
    gate: Arc<Gate>,
    tcp: TcpStream,
    peer: Peer,
    port: u16,
    https: Option<Arc<crate::https::Served>>,
) {
    let mut stream = Conn::open(
        tcp,
        https.as_ref().map(|h| &h.config),
        Duration::from_secs(30),
    );
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    // Another account on this machine is refused before it says anything, as it always was, unless a password lets
    // it sign in. Where there are hooks its request is read first: a sender on this
    // machine (a tunnel's program, under an account of its own) reaches a hook and nothing else.
    if peer == Peer::Here && !gate.in_setup() && !engine.has_hooks() {
        let why = match account_here(&engine, &gate) {
            Ok(Some(_)) => None,
            Ok(None) => Some(without_password(peer, &Request::empty(), port).to_string()),
            Err(why) => Some(why),
        };
        if let Some(why) = why {
            respond_json(&mut stream, 403, &json!({"error": why}));
            // Or the sender may be reset before it reads why.
            return close_unread(&mut stream);
        }
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let most = |path: &str, headers: &HashMap<String, String>| match hook_of(path) {
        Some(id) => hook_body_limit(engine.has_hook(id)),
        None => body_limit(&gate, peer, headers, port, now()),
    };
    let req = match read_request(&mut stream, &most) {
        Ok(req) => req,
        Err((status, why, hook)) => {
            if let Some(id) = hook {
                let kind = if status == 411 {
                    "no length"
                } else {
                    "too large"
                };
                engine.hook_unread(&id, kind);
            }
            respond_json(&mut stream, status, &json!({"error": why}));
            if status == 411 {
                close_unread(&mut stream);
            }
            return;
        }
    };
    // A webhook: answered before the password is asked for, to anyone, and let in by its signature alone.
    if let Some(id) = hook_of(&req.path) {
        let header = |name: &str| req.headers.get(name).map(String::as_str);
        let (status, said) = if req.method == "POST" {
            engine.hook_receive(
                id,
                header("webhook-id"),
                header("webhook-timestamp"),
                header("webhook-signature"),
                &req.body,
            )
        } else {
            (405, json!({"error": "a hook takes POST"}))
        };
        return respond_json(&mut stream, status, &said);
    }
    if let Some(https) = &https {
        // What a device needs to trust Workroom's local authority, to anyone, over plain HTTP too: it is fetched
        // before the device can trust the HTTPS page.
        if req.method == "GET" {
            match req.path.as_str() {
                "/https" => return respond_https_page(&mut stream, &req, https, port),
                "/workroom-ca.crt" => {
                    return match &https.source {
                        crate::https::Source::Local { authority, .. } => respond_with(
                            &mut stream,
                            200,
                            "application/x-x509-ca-cert",
                            authority,
                            "Content-Disposition: attachment; filename=\"workroom-ca.crt\"\r\n",
                        ),
                        crate::https::Source::Own { .. } => respond(
                            &mut stream,
                            404,
                            "text/plain; charset=utf-8",
                            b"this Workroom serves a certificate of its own, not one of its local authority\n",
                        ),
                    };
                }
                "/signin.css" | "/design/theme.css" if !stream.secure() => {
                    if let Some((kind, text)) = asset(&req.path) {
                        return respond(&mut stream, 200, kind, text.as_bytes());
                    }
                }
                _ => {}
            }
        }
        // Plain HTTP is for this machine's own browser at its own address, which the browser counts as secure. Any
        // other plain request is sent to the same address over HTTPS, before anything else is read from it.
        if !stream.secure() && !addressed_here(&req.headers, port) {
            return to_https(&mut stream, &req);
        }
    }
    // Let in by its sign-in, not as this user's own.
    let by_sign_in = !own(peer, &req, port);
    let Ok(person) = person_of(&engine, &gate, &req, by_sign_in) else {
        return cannot_tell(&req, &mut stream);
    };
    crate::people::by(&person, || {
        if person.is_empty() {
            return not_let_in(&engine, &gate, &req, &mut stream, peer, port);
        }
        sender_of(&req).asks(|| answer(&engine, &gate, &req, &mut stream, by_sign_in));
    });
}

/// Whether a person or a program sent a request: a pull request may say it (`engine::pull_text`).
fn sender_of(req: &Request) -> Sender {
    let said = req.headers.get("workroom-driver");
    Sender::of(&percent_decode(said.map_or("", |s| s.trim())))
}

/// Which person a request is from, for all that is written down of it. The one place that says so. Empty: nobody's, and
/// it is not let in.
///
/// One that is let in by its sign-in is from who signed in, unless they were removed: their sign-ins then end here. One
/// that needs none (`by_sign_in` false: a browser on this computer, and the `workroom` commands, whose requests come from
/// here too) is from the person who runs the computer. A request that is only signing in, or choosing the first password,
/// is nobody's; what it did is written down as the account's person's once it succeeded (`gate.rs`).
///
/// An error: the sign-in holds, and it could not be read just now whether its person was removed. The request is not let in
/// either, but the sign-in stays: whoever asks says "try again", never that it ended.
fn person_of(
    engine: &Engine,
    gate: &Gate,
    req: &Request,
    by_sign_in: bool,
) -> Result<String, String> {
    if !by_sign_in {
        return Ok(engine.own_person.clone());
    }
    let Some(person) = gate.who(&req.headers, now()) else {
        return Ok(String::new());
    };
    Ok(match engine.person_standing(&person)? {
        Standing::Here => person,
        Standing::Removed => {
            gate.end_all(&person);
            String::new()
        }
        // Another data folder's person (`account_here` says so). Their sign-ins are not this one's to end.
        Standing::Unknown => String::new(),
    })
}

/// Answer a request that is nobody's: what there is to sign in with, or why there is nothing.
fn not_let_in(
    engine: &Arc<Engine>,
    gate: &Gate,
    req: &Request,
    stream: &mut Conn,
    peer: Peer,
    port: u16,
) {
    let from = stream_peer(stream);
    match account_here(engine, gate) {
        Ok(Some(account)) => signed_out(engine, gate, req, stream, &account, &from),
        Ok(None) if gate.in_setup() => setting_up(engine, gate, req, stream, &from),
        Ok(None) => refused(req, stream, without_password(peer, req, port)),
        Err(why) => refused(req, stream, &why),
    }
}

/// Answer a person's request: what is written down of it is theirs.
fn answer(engine: &Arc<Engine>, gate: &Gate, req: &Request, stream: &mut Conn, by_sign_in: bool) {
    if let Err((status, why)) = admit(req) {
        return respond_json(stream, status, &json!({"error": why}));
    }
    // Use by a person makes the sign-in last on, in the browser too.
    let cookie = if by_sign_in && is_use(req) {
        gate.used(req, now()).unwrap_or_default()
    } else {
        String::new()
    };
    if req.method == "POST" && req.path == "/api/used" {
        let kind = "application/json; charset=utf-8";
        return respond_with(stream, 200, kind, b"{\"ok\":true}", &cookie);
    }
    if req.method == "GET" && req.path == "/api/signin" {
        // An open page asks this to tell a sign-in that ended (`not_let_in` answers it then) from a server that is only
        // out of reach.
        return respond_json(stream, 200, &json!({"signed_in": true}));
    }
    if req.method == "POST" && req.path == "/api/signout" {
        gate.sign_out(req);
        engine.happened(
            "person",
            "page.sign_out",
            "page",
            json!({"from": stream_peer(stream)}),
        );
        return respond_with(
            stream,
            200,
            "application/json; charset=utf-8",
            b"{\"ok\":true,\"signed_in\":false}",
            &session_cookie(req, ""),
        );
    }
    if req.method == "POST" {
        // The person's own sign-ins and the page password. By no other way: nothing an agent can ask has them.
        if let Some(answer) = own_sign_ins(engine, gate, req, &stream_peer(stream), by_sign_in) {
            return answer_own(req, stream, answer);
        }
    }
    if req.method == "GET" && req.path == "/api/events" {
        let _ = stream.set_read_timeout(None);
        // A stream outlives the request that opened it, so its sign-in is asked for again while it runs.
        let still = || match person_of(engine, gate, req, by_sign_in) {
            Ok(person) if person.is_empty() => Still::Ended,
            Ok(_) => Still::Holds,
            Err(_) => Still::CannotTell,
        };
        let still: Option<&dyn Fn() -> Still> = if by_sign_in { Some(&still) } else { None };
        return events(engine, req, stream, still);
    }
    if req.method == "GET" && req.path == "/api/health" {
        // Its own status: 503 when Workroom cannot go on with its work, so a monitor needs read nothing else.
        // It waits for no write: that nothing can be saved is what it is asked for.
        let health = crate::page_reads::reading(|| engine.health());
        let status = if health["status"] == "fail" { 503 } else { 200 };
        return respond_json(stream, status, &health);
    }
    if req.path.starts_with("/api/") {
        // A restart that this request asks for is not made before its answer is written, end and all.
        let answering = restart::answering(req);
        let carried = route(engine, req, &|| stream.gone());
        if answering.is_some() {
            restart::held_for_a_test(false);
        }
        match carried {
            Ok(v) => respond_json_to(stream, req, 200, &carried_out(&req.method, v)),
            Err(Refusal { status, text, api }) => {
                let mut answer = json!({"error": text});
                if let Some(api) = api {
                    answer["api"] = api;
                }
                respond_json(stream, status, &answer)
            }
        };
        if answering.is_some() {
            stream.end_writing();
            restart::held_for_a_test(true);
        }
        return;
    }
    match asset(&req.path).filter(|_| req.method == "GET") {
        Some(_) if matches!(req.path.as_str(), "/" | "/index.html") => {
            respond_page(stream, &cookie)
        }
        Some((kind, text)) => respond_kept(stream, req, kind, text),
        None => respond(stream, 404, "text/plain; charset=utf-8", b"not found\n"),
    }
}

fn stream_peer(stream: &Conn) -> String {
    stream
        .peer_addr()
        .map(|a| a.ip().to_canonical().to_string())
        .unwrap_or_default()
}

impl Request {
    /// A request with nothing in it, for a refusal made before one is read.
    fn empty() -> Request {
        Request {
            method: String::new(),
            path: String::new(),
            query: HashMap::new(),
            headers: HashMap::new(),
            body: Vec::new(),
            secure: false,
        }
    }

    #[cfg(test)]
    fn with_cookie(token: &str) -> Request {
        let mut r = Request::empty();
        r.headers
            .insert("cookie".into(), format!("{COOKIE}={token}"));
        r
    }
}

struct Args {
    home: Option<String>,
    host: Option<String>,
    port: Option<u16>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut out = Args {
        home: None,
        host: None,
        port: None,
    };
    let mut words = crate::cmdline::Words::new(args);
    while let Some(word) = words.next() {
        match word {
            "--home" => out.home = Some(words.value(word)?),
            "--host" => out.host = Some(words.value(word)?),
            "--port" => {
                out.port = Some(
                    words
                        .value(word)?
                        .parse()
                        .map_err(|_| "--port needs a number".to_string())?,
                )
            }
            other => {
                return Err(format!(
                    "unknown word {other}; usage: workroom start [--home DIR] [--host ADDRESS] [--port N]"
                ))
            }
        }
    }
    Ok(out)
}

fn start(words: &[String]) -> Result<(), String> {
    let args = parse_args(words)?;
    let settings_seen = Seen::of_settings();
    let settings = Settings::load_to_change()?;
    let flags: Vec<(&'static str, String)> = [
        args.home.clone().map(|h| ("home", h)),
        args.host.clone().map(|h| ("host", h)),
        args.port.map(|p| ("port", p.to_string())),
    ]
    .into_iter()
    .flatten()
    .collect();
    let settings_at_start = settings.resolve(&flags);
    let user_home = crate::paths::user_home();
    let home = settings::data_folder(args.home, &settings)?;
    let port = settings::port(args.port, &settings)?;
    // Another address than this machine's own asks every other browser for the page password, with no flag to go
    // without one. With none set yet, the start prints a one-time link to choose it.
    let host = settings::host(args.host.clone(), &settings)?;
    let exe =
        std::env::current_exe().map_err(|e| format!("cannot find this program's own path: {e}"))?;
    // This start's own copy of the sandbox program, which the check below tries out.
    let fence_bin = crate::programs::keep(&home, &exe);
    // What every agent needs from this machine. A task would fail without it, later and with less to go on.
    let machine =
        machine_checks::machine_as_set(&fence_bin, &machine_checks::Places::system(), &settings);
    if checks::blocking(&machine) > 0 {
        let failed: Vec<checks::Check> = machine
            .into_iter()
            .filter(|c| c.status == checks::Status::Fail)
            .collect();
        return Err(format!(
            "this machine is not ready for agents:\n{}Run `workroom doctor` for every check.",
            checks::render(&failed)
        ));
    }
    let agents = settings::Agents::of(&settings, user_home.as_deref(), &home)?;
    for why in &agents.left_out {
        eprintln!("workroom: warning: {why}");
    }
    // A warning, not a stop: other agents work without it, and the page says it too. Not asked on a computer that makes no
    // sandbox at all, where the person turned it off.
    let sandbox = machine
        .iter()
        .find(|c| c.name == "sandbox" && c.status != checks::Status::Pass);
    if let Some(none) = sandbox {
        let shown = checks::render(std::slice::from_ref(none));
        eprint!("workroom: warning:\n{shown}");
    }
    let commands = match sandbox {
        Some(_) => None,
        None => machine_checks::commands_check(
            &fence_bin,
            &machine_checks::Places::system(),
            &settings,
            user_home.as_deref(),
            &home,
        ),
    };
    if let Some(problem) = machine_checks::commands_problem(commands.as_slice()) {
        let shown = checks::render(std::slice::from_ref(problem));
        eprint!("workroom: warning:\n{shown}");
    }
    let https = crate::https::load(&settings, host)
        .map_err(|e| format!("https: {e}"))?
        .map(Arc::new);
    let listener = TcpListener::bind((host, port)).map_err(|e| {
        format!(
            "cannot listen on {}: {e} (is another Workroom running? try --port)",
            shown_at(host, port)
        )
    })?;
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let _ = restart::STARTED.set((words.to_vec(), port));
    let program = if agents.every.program_found() {
        let off = crate::orgs::sandbox_off_here(agents.sandbox_off.clone());
        let but = off.open().map_or("", |_| ", but where you turned it off");
        format!(
            "{} (in a bubblewrap sandbox{but})",
            agents.every.program.display()
        )
    } else {
        "no agent program on this machine yet: install one, or add an account on the page"
            .to_string()
    };
    let gate = Arc::new(Gate::new(settings.path.clone()));
    crate::fsutil::private_dir(&home)?;
    starting::database_ready(
        &home,
        &starting::At {
            listener: &listener,
            port,
            https: https.clone(),
            gate: gate.clone(),
        },
    )?;
    // Whose the page password is, settled before anything asks who runs this computer. Where the account's file cannot be
    // read, or names another data folder's person, nobody signs in, which is said below, and the person here goes on as
    // they are.
    let named = signin::account::named(settings.path.as_deref()).unwrap_or_default();
    let own = crate::people::at_start(&crate::paths::db_file(&home), named.as_deref())?;
    gate.belongs_to(&own);
    let engine = Engine::open(
        home.clone(),
        Config {
            fence_bin,
            program_bin: exe,
            agents,
            settings_seen,
            flags,
            settings_at_start,
            page_port: Some(port),
        },
    )?;
    // 0.0.0.0 takes 127.0.0.1 as well, so this machine's own browser keeps its usual address.
    let here = match host {
        IpAddr::V4(v4) if v4.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        _ => host,
    };
    println!(
        "Workroom {} is at http://{}/",
        env!("CARGO_PKG_VERSION"),
        shown_at(here, port)
    );
    let scheme = if https.is_some() { "https" } else { "http" };
    let at = outward(host).map_or("THIS-MACHINE".to_string(), |ip| shown_at(ip, port));
    let account = account_here(&engine, &gate);
    match &account {
        Err(why) => eprintln!("workroom: warning: {why}"),
        // Removed while Workroom was stopped: their sign-ins end now, not at their next request.
        Ok(Some(a)) if engine.person_standing(&a.person)? == Standing::Removed => {
            gate.end_all(&a.person)
        }
        Ok(_) => {}
    }
    if !host.is_loopback() {
        println!(
            "  open to other machines on {}: a browser there signs in with the page password",
            shown_at(host, port)
        );
        if matches!(account, Ok(None)) {
            let code = gate.open_setup()?;
            println!("  no page password yet: open this link once, in the browser you will use, to choose one");
            println!(
                "  (it works until it is used or Workroom stops; only this terminal shows it):"
            );
            println!("  {scheme}://{at}/#setup={code}");
        }
    }
    match https.as_deref().map(|h| &h.source) {
        Some(crate::https::Source::Local {
            name, fingerprint, ..
        }) => {
            println!("  https: signed by Workroom's local authority \"{name}\"");
            println!("    SHA-256 {fingerprint}");
            println!(
                "    to trust it on a phone or another computer, open http://{at}/https there"
            );
        }
        Some(crate::https::Source::Own { cert }) => {
            println!("  https: with your certificate {}", cert.display());
        }
        None if !host.is_loopback() => {
            println!("  https: off, so browsers elsewhere keep the microphone and the clipboard from the page");
        }
        None => {}
    }
    println!("  home:  {}", home.display());
    println!("  agent: {program}");
    println!("  check the record: {}", engine.verify_command());
    if engine.require_consent().is_err() {
        println!("  before an agent starts: read \"Before you start\" on the page, or run `workroom setup`");
    }
    let open = Arc::new(Slots::default());
    engine.page_opened();
    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        // Over the cap, the connection is closed unanswered: answering would take the thread it has no room for.
        let peer = peer_of(&stream);
        let Some(slot) = open.take(counted(peer, &stream).as_deref()) else {
            continue;
        };
        // Each live event is one small write, sent at once: with Nagle's rule a second event in a row would wait for
        // the browser to acknowledge the first, which it may hold back for up to 200 ms (delayed ACK).
        let _ = stream.set_nodelay(true);
        let (engine, gate, https) = (engine.clone(), gate.clone(), https.clone());
        let _ = std::thread::Builder::new()
            .name("http".into())
            .spawn(move || {
                let _slot = slot;
                handle(engine, gate, stream, peer, port, https)
            });
    }
    Ok(())
}

/// Whom a connection is counted under in [`Slots`]. Who it is decides how many it may hold: this user's own programs on
/// this machine (None) have room kept for them; any other address has its share. (A proxy on this machine running as this
/// user is counted as this user: whoever it serves shares that room, and the proxy's own limits are what holds them
/// apart.)
fn counted(peer: Peer, stream: &TcpStream) -> Option<String> {
    match peer {
        Peer::Me => None,
        _ => Some(
            stream
                .peer_addr()
                .map_or(String::new(), |a| address_key(a.ip())),
        ),
    }
}

/// The connections being served, by whom.
#[derive(Default)]
struct Slots {
    held: Mutex<Held>,
}

#[derive(Default)]
struct Held {
    /// Every connection served now.
    all: usize,
    /// Those from addresses not this user's own, by [`address_key`].
    by: HashMap<String, usize>,
}

/// One of the [`MAX_OPEN`] connections served at once, given back when dropped.
struct Slot {
    slots: Arc<Slots>,
    from: Option<String>,
}

impl Slots {
    /// A slot for a connection from `from`: None for this user's own program on this machine, which may take every
    /// slot; else the address it comes from ([`address_key`]), which holds at most [`MAX_OPEN_PER_ADDRESS`], while
    /// all such addresses together leave [`KEPT_FOR_ME`] free.
    fn take(self: &Arc<Self>, from: Option<&str>) -> Option<Slot> {
        let mut held = lock(&self.held);
        if held.all >= MAX_OPEN {
            return None;
        }
        if let Some(from) = from {
            let others: usize = held.by.values().sum();
            let here = held.by.get(from).copied().unwrap_or(0);
            if others >= MAX_OPEN - KEPT_FOR_ME || here >= MAX_OPEN_PER_ADDRESS {
                return None;
            }
            *held.by.entry(from.to_string()).or_default() += 1;
        }
        held.all += 1;
        Some(Slot {
            slots: self.clone(),
            from: from.map(str::to_string),
        })
    }

    #[cfg(test)]
    fn open(&self) -> usize {
        lock(&self.held).all
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut held = lock(&self.slots.held);
        held.all -= 1;
        if let Some(from) = &self.from {
            if let Some(n) = held.by.get_mut(from) {
                *n -= 1;
                if *n == 0 {
                    held.by.remove(from);
                }
            }
        }
    }
}

/// The address other machines most likely reach this one at, for the setup link: the address given, or for "every
/// address" the one this machine's default route leaves from. Asking the kernel which address a UDP socket would
/// use sends nothing. None when there is no such route.
fn outward(host: IpAddr) -> Option<IpAddr> {
    if !host.is_unspecified() {
        return Some(host);
    }
    // documentation addresses (RFC 5737, RFC 3849): never answered, only routed
    let (any, probe): (IpAddr, IpAddr) = match host {
        IpAddr::V4(_) => (
            Ipv4Addr::UNSPECIFIED.into(),
            Ipv4Addr::new(192, 0, 2, 1).into(),
        ),
        IpAddr::V6(_) => (
            Ipv6Addr::UNSPECIFIED.into(),
            Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1).into(),
        ),
    };
    let socket = UdpSocket::bind((any, 0)).ok()?;
    socket.connect((probe, 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// An address and port as a browser writes them: an IPv6 address in brackets.
fn shown_at(host: IpAddr, port: u16) -> String {
    match host {
        IpAddr::V6(v6) => format!("[{v6}]:{port}"),
        IpAddr::V4(v4) => format!("{v4}:{port}"),
    }
}

/// `workroom start`: serve the page until the process is ended.
pub fn main(args: &[String]) -> ExitCode {
    match start(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => crate::cmdline::failed("start", why),
    }
}

#[cfg(test)]
mod tests;
