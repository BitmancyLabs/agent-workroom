//! The page while the database is not ready: a new version keeps a copy of it before it changes it, which takes a while
//! for a large one, and a start may find that it cannot go on (no room for the copy, a database that a newer Workroom
//! changed). Without this the address would answer nothing, and the person would see a browser's error page.
//!
//! An ordinary start does nothing of this: its database needs no change, and the page comes up as ever. What went wrong
//! is said only to whoever may use the page; anyone else gets the one line that Workroom is not ready.

use super::*;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use crate::checks::{check, Status};
use crate::database;
use crate::db::Trouble;

const STARTING_HTML: &str = include_str!("../../web/starting.html");
const BUSY: &str = "Workroom is being brought up to date. It keeps a copy of its data first, so that there is a way back, then changes it. That takes a moment, longer with much history.";
const NOT_READY: &str =
    "Workroom is not ready yet. The person who runs it sees why on the machine it runs on.";
/// How long until a start that could not go on looks again.
const AGAIN: Duration = Duration::from_secs(30);
/// How often the listener is asked for a connection, and whether it is still wanted.
const LOOK: Duration = Duration::from_millis(50);

/// [`AGAIN`]; a flow check does not wait that long (`WORKROOM_TEST_LOOK_AGAIN_MS`, in a debug build only).
fn again() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("WORKROOM_TEST_LOOK_AGAIN_MS")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        return Duration::from_millis(ms);
    }
    AGAIN
}

/// What the answers need besides what is said.
pub(super) struct At<'a> {
    pub(super) listener: &'a TcpListener,
    pub(super) port: u16,
    pub(super) https: Option<Arc<crate::https::Served>>,
    pub(super) gate: Arc<Gate>,
}

/// Open the database once and bring it to what this program needs, answering the page meanwhile. Comes back when it
/// is ready. A start that waits for room, or for a copy to be put back, looks again by itself.
pub(super) fn database_ready(home: &Path, at: &At) -> Result<(), String> {
    let mut answering: Option<Answering> = None;
    loop {
        let mut begun = false;
        let opened = database::open_saying(home, || {
            if !std::mem::replace(&mut begun, true) {
                println!("Workroom has to change its database for this version, and copies it first. This can take a while.");
            }
            say(&mut answering, at, BUSY);
        });
        let trouble = match opened {
            Ok(_) => return Ok(()),
            Err(t) => t,
        };
        let words = database::words(&trouble);
        let waits = matches!(trouble, Trouble::NoRoom(_) | Trouble::Newer(_));
        // As ever: a database that cannot be opened at all ends the start.
        if !waits && !begun && answering.is_none() {
            return Err(words);
        }
        if say(&mut answering, at, &words) {
            eprintln!("workroom: {words}");
        }
        if begun && !waits {
            // The change itself failed. It would fail again, after another copy: it stays as it is, and the page
            // says why, until somebody starts a Workroom again.
            loop {
                std::thread::park();
            }
        }
        std::thread::sleep(again());
    }
}

/// Have the page say this from now on. Was something else said until now?
fn say(answering: &mut Option<Answering>, at: &At, words: &str) -> bool {
    match answering {
        Some(a) => {
            let mut said = lock(&a.said);
            let news = *said != words;
            *said = words.to_string();
            news
        }
        None => {
            *answering = Answering::begin(at, words);
            true
        }
    }
}

/// The thread that answers. It ends, and leaves the listener as it was, when this is dropped.
struct Answering {
    said: Arc<Mutex<String>>,
    done: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    listener: TcpListener,
}

impl Answering {
    fn begin(at: &At, words: &str) -> Option<Answering> {
        let listener = at.listener.try_clone().ok()?;
        let taking = listener.try_clone().ok()?;
        // Of the listener itself, so of `at.listener` too: taken back in `drop`.
        listener.set_nonblocking(true).ok()?;
        let said = Arc::new(Mutex::new(words.to_string()));
        let done = Arc::new(AtomicBool::new(false));
        let (port, https, gate) = (at.port, at.https.clone(), at.gate.clone());
        let (says, ends) = (said.clone(), done.clone());
        let thread = std::thread::Builder::new()
            .name("starting".into())
            .spawn(move || {
                let open = Arc::new(Slots::default());
                while !ends.load(Ordering::Relaxed) {
                    let Ok((stream, _)) = taking.accept() else {
                        std::thread::sleep(LOOK);
                        continue;
                    };
                    let peer = peer_of(&stream);
                    let Some(slot) = open.take(counted(peer, &stream).as_deref()) else {
                        continue;
                    };
                    let (says, gate, https) = (says.clone(), gate.clone(), https.clone());
                    let _ = std::thread::Builder::new()
                        .name("http".into())
                        .spawn(move || {
                            let _slot = slot;
                            let said = lock(&says).clone();
                            answer(&said, &gate, stream, peer, port, https)
                        });
                }
            })
            .ok();
        Some(Answering {
            said,
            done,
            thread,
            listener,
        })
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = self.listener.set_nonblocking(false);
    }
}

fn answer(
    said: &str,
    gate: &Gate,
    tcp: TcpStream,
    peer: Peer,
    port: u16,
    https: Option<Arc<crate::https::Served>>,
) {
    // Accepted from a listener that does not wait: this connection does.
    let _ = tcp.set_nonblocking(false);
    let mut stream = Conn::open(
        tcp,
        https.as_ref().map(|h| &h.config),
        Duration::from_secs(30),
    );
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let most =
        |_: &str, headers: &HashMap<String, String>| body_limit(gate, peer, headers, port, now());
    let req = match read_request(&mut stream, &most) {
        Ok(req) => req,
        Err((status, why, _)) => {
            return respond_json(&mut stream, status, &json!({"error": why}));
        }
    };
    if https.is_some() && !stream.secure() && !addressed_here(&req.headers, port) {
        return to_https(&mut stream, &req);
    }
    if req.method == "GET" {
        if let "/signin.css" | "/design/theme.css" | "/starting.js" = req.path.as_str() {
            if let Some((kind, text)) = asset(&req.path) {
                return respond(&mut stream, 200, kind, text.as_bytes());
            }
        }
    }
    // Whether the person was removed cannot be asked: the database is what is not ready.
    let may_know = own(peer, &req, port) || gate.who(&req.headers, now()).is_some();
    let said = if may_know || said == BUSY {
        said
    } else {
        NOT_READY
    };
    let later = "Retry-After: 5\r\n";
    let json = "application/json; charset=utf-8";
    if req.path == "/api/health" {
        // The answer of `engine/health.rs`, with the one check there is to say anything of yet.
        let mut c = check("database:ready", Status::Fail, said, vec![]).json();
        c["output"] = json!(said);
        c["time"] = json!(now());
        let health = json!({"status": "fail", "version": env!("CARGO_PKG_VERSION"), "running_turns": 0,
            "checks": {"database:ready": [c]}});
        return respond_with(&mut stream, 503, json, health.to_string().as_bytes(), later);
    }
    // Nothing is taken in yet: a webhook's sender is told to come again.
    if req.path.starts_with("/api/") || hook_of(&req.path).is_some() || req.method != "GET" {
        let body = refusal(said).to_string();
        return respond_with(&mut stream, 503, json, body.as_bytes(), later);
    }
    let page = page(said);
    respond_with(
        &mut stream,
        503,
        "text/html; charset=utf-8",
        page.as_bytes(),
        later,
    )
}

/// The answer to a program. `being_updated`: it is at work and passes by itself, so `workroom task wait` waits through
/// it (`task_cli/client.rs`); otherwise this start cannot go on, which can last.
fn refusal(said: &str) -> Value {
    json!({"error": said, "being_updated": said == BUSY})
}

fn page(said: &str) -> String {
    let head = if said == BUSY {
        "Workroom is being brought up to date"
    } else {
        "Workroom cannot open its data yet"
    };
    page_text("starting.html", STARTING_HTML)
        .replace("{{HEAD}}", head)
        .replace("{{SAID}}", &escape(said))
        // What the heading says already is not said twice.
        .replace(
            "{{WORDS}}",
            &format!(
                "<p>{}</p>",
                code(&escape(said.trim_start_matches(&format!("{head}. "))))
            ),
        )
}

/// Words between backticks as commands.
fn code(text: &str) -> String {
    let mut out = String::new();
    for (i, part) in text.split('`').enumerate() {
        match i % 2 {
            0 => out.push_str(part),
            _ => out.push_str(&format!("<code>{part}</code>")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_told_whether_it_passes_by_itself() {
        assert_eq!(refusal(BUSY), json!({"error": BUSY, "being_updated": true}));
        assert_eq!(
            refusal(NOT_READY),
            json!({"error": NOT_READY, "being_updated": false})
        );
    }

    #[test]
    fn the_page_says_it_with_nothing_of_the_words_taken_as_html() {
        let shown = page("No <b>room</b>. Run `workroom database copies`.");
        assert!(shown.contains(
            "<p>No &lt;b&gt;room&lt;/b&gt;. Run <code>workroom database copies</code>.</p>"
        ));
        assert!(shown
            .contains("data-said=\"No &lt;b&gt;room&lt;/b&gt;. Run `workroom database copies`.\""));
        assert!(!shown.contains("{{"));
        assert!(page(BUSY).contains("<h1>Workroom is being brought up to date</h1>"));
    }
}
