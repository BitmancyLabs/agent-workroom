//! Signing in to a service, for a tool that wants that and not a key: begun by the person on the Tools page, gone
//! through in their own browser at the service, and kept as a key is (`signins.rs`). How it is spoken is `web/sign_in.rs`.
//!
//! - It takes two presses. The first finds out where one signs in and changes nothing; the person is shown that place's
//!   name and the rights that are asked for, and opens it with the second.
//! - The way back is a small listener of its own ([`listen`]): on this machine alone, at a free port, for ten minutes at
//!   most and one sign-in. It is no part of the page's server, and answers nothing but the one address it was made for. A
//!   browser on another device cannot reach it, so the person can paste the address it was sent to ([`Engine::connect_back`]):
//!   the same checks hold for it.
//! - A sign-in is for the organizations it was given in, as a key is, and what was allowed for the tool asks again unless
//!   it is one more at the same place. It takes the place of a key, and a key takes its place.
//! - Signing out deletes what is kept first, and then tells the service.

use super::super::settings_page::SAVING_SETTINGS;
use super::key::orgs_named;
use super::*;
use crate::keys;
use crate::keys_cli::SUBJECT;
use crate::settings::{McpText, Settings};
use crate::signins::{self, SignIn};
use crate::web::sign_in::{self, Asked, Given, NotBack};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};

/// How long finding out where one signs in may take in all, and changing what came back.
const FIND_TIME: Duration = Duration::from_secs(20);
/// How long the person has to come back.
const BACK_TIME: Duration = Duration::from_secs(600);

fn back_time() -> Duration {
    crate::test_hooks::number(test_hook!("WORKROOM_TEST_SIGN_IN_MS"))
        .map_or(BACK_TIME, Duration::from_millis)
}

/// How long a browser may take to say what it wants of the listener, how much it may say, and how many may at a time.
const HEAR_TIME: Duration = Duration::from_secs(5);
const MOST_HEAD: usize = 16 << 10;
const MOST_CALLERS: usize = 8;
/// The path a browser is sent back to.
const BACK: &str = "/back";

fn back_at(port: u16) -> String {
    format!("http://127.0.0.1:{port}{BACK}")
}

/// The sign-ins that wait for the person to come back, the last for each tool.
#[derive(Default)]
pub(in crate::engine) struct Connecting(Mutex<HashMap<String, Arc<One>>>);

/// One sign-in on its way.
struct One {
    id: String,
    /// The tool's address when it was begun.
    url: String,
    orgs: Vec<String>,
    /// Who began it: what comes of it is theirs, though it arrives with no request of theirs to Workroom.
    person: String,
    site: String,
    port: u16,
    until: Instant,
    ends_at: i64,
    stage: Mutex<Stage>,
}

enum Stage {
    Waiting(Box<Asked>),
    /// The person is back, and what they came with is being changed.
    Changing,
    Done,
    Failed(Trouble),
    /// Another was begun for the tool, or the person let it be.
    Left,
}

impl One {
    /// Where its browser is sent back to: no two that wait have the same, so it says which of them is meant.
    fn back(&self) -> String {
        back_at(self.port)
    }

    fn waits(&self) -> bool {
        self.until > Instant::now()
            && matches!(*lock(&self.stage), Stage::Waiting(_) | Stage::Changing)
    }

    fn told(&self) -> Value {
        let (stage, trouble) = match &*lock(&self.stage) {
            Stage::Waiting(_) if self.until <= Instant::now() => ("late", None),
            Stage::Waiting(_) => ("waiting", None),
            Stage::Changing => ("changing", None),
            Stage::Done => ("done", None),
            Stage::Failed(trouble) => ("failed", Some(trouble.clone())),
            Stage::Left => ("left", None),
        };
        let mut told =
            json!({"stage": stage, "site": self.site, "until": self.ends_at, "back": self.back()});
        if let Some(trouble) = trouble {
            told["why"] = json!(trouble.why);
            told["details"] = json!(trouble.details);
        }
        told
    }
}

fn unanswered(t: Trouble) -> Refusal {
    let end = if t.details.is_empty() { "" } else { ". " };
    no(502, format!("{}{end}{}", t.why, t.details))
}

const NOT_THIS: &str = "that is not the answer to this sign-in";

impl Engine {
    /// Begin to sign in: `{"orgs"}`, as a key has them. Where the person signs in, and the rights that are asked for.
    pub fn connect_tool(self: &Arc<Self>, id: &str, body: &Value, open: Option<&str>) -> R<Value> {
        let named = orgs_named(body)?;
        let (tool, url) = self.service_now(id)?;
        let orgs = match (named, tool.key().map(|k| k.orgs.clone()), open) {
            (Some(named), ..) => named,
            (None, Some(had), _) if !had.is_empty() => had,
            (None, _, Some(open)) => {
                super::super::orgs::usable(open)?;
                vec![open.to_string()]
            }
            _ => {
                return Err(no(
                    400,
                    "say for which organizations the sign-in is, as {\"orgs\": [\"default\"]}",
                ))
            }
        };
        let had = signins::read(&self.home, id).ok().flatten();
        // What it lacked is asked for beside what it has. Otherwise only what the service names.
        let more = had
            .as_ref()
            .filter(|one| !one.more.is_empty())
            .map_or(String::new(), |one| format!("{} {}", one.rights, one.more));
        let web = web::web();
        let way = Way {
            web: &web,
            until: Instant::now() + FIND_TIME,
            wanted: &|| true,
        };
        let service = ToolService::at(&url, None).map_err(|e| no(400, e))?;
        let challenge = service.challenge(&way).map_err(unanswered)?;
        let found = sign_in::find(
            &way,
            service.address(),
            &challenge.unwrap_or_default(),
            &more,
        )
        .map_err(unanswered)?;
        let failed = |e: std::io::Error| {
            no(
                500,
                format!("no way back from the browser could be opened: {e}"),
            )
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let to = back_at(port);
        let client = sign_in::register(&way, service.address(), &found, &to).map_err(unanswered)?;
        let asked = Asked::new(&found, client, to.clone()).map_err(unanswered)?;
        let time = back_time();
        let told = json!({
            "site": found.site(), "address": asked.address, "rights": asked.rights, "orgs": orgs, "back": to,
            "until": now() + time.as_secs() as i64,
        });
        let one = Arc::new(One {
            id: id.to_string(),
            url,
            orgs,
            person: crate::people::at_hand(),
            site: found.site().to_string(),
            port,
            until: Instant::now() + time,
            ends_at: now() + time.as_secs() as i64,
            stage: Mutex::new(Stage::Waiting(Box::new(asked))),
        });
        let before = lock(&self.connecting.0).insert(id.to_string(), one.clone());
        if let Some(before) = before {
            leave(&before);
        }
        let engine = self.clone();
        std::thread::spawn(move || listen(&engine, &one, &listener));
        Ok(told)
    }

    fn on_its_way(&self, id: &str) -> Option<Arc<One>> {
        lock(&self.connecting.0).get(id).cloned()
    }

    /// How far the last sign-in that was begun is.
    pub fn connect_stage(&self, id: &str) -> R<Value> {
        Ok(self
            .on_its_way(id)
            .map_or(json!({"stage": "none"}), |one| one.told()))
    }

    /// The person let it be: what comes back is not taken any more. `{"back"}` says which one is meant, so that it is not
    /// another that was begun for the tool since; without it, whichever waits.
    pub fn connect_stop(&self, id: &str, body: &Value) -> R<Value> {
        let mut all = lock(&self.connecting.0);
        let meant = body["back"].as_str();
        if all
            .get(id)
            .is_some_and(|one| meant.is_none_or(|back| back == one.back()))
        {
            if let Some(one) = all.remove(id) {
                leave(&one);
            }
        }
        Ok(json!({"ok": true}))
    }

    /// The address the person's browser was sent back to, pasted: `{"address"}`.
    pub fn connect_back(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let text = body["address"].as_str().map_or("", str::trim);
        let one = self
            .on_its_way(id)
            .ok_or_else(|| no(409, "no sign-in waits for this: begin it again"))?;
        let query = text
            .strip_prefix(&format!("{}?", one.back()))
            .ok_or_else(|| {
                no(
                    400,
                    format!(
                        "that is not the address of the page that did not open: it begins with {}",
                        one.back()
                    ),
                )
            })?;
        match self.came_back(&one, query.split('#').next().unwrap_or("")) {
            Came::Another => Err(no(400, NOT_THIS)),
            Came::Late => Err(no(409, "that took too long: begin the sign-in again")),
            Came::Done | Came::Failed => self.connect_stage(id),
        }
    }

    /// The browser is back with `query`: check it, change what it brought, and keep what that gives.
    fn came_back(self: &Arc<Self>, one: &One, query: &str) -> Came {
        let asked = {
            let mut stage = lock(&one.stage);
            let Stage::Waiting(asked) = &*stage else {
                return Came::Late;
            };
            if one.until <= Instant::now() {
                return Came::Late;
            }
            let back = asked.back(query);
            match back {
                Err(NotBack::Another) => return Came::Another,
                Err(NotBack::Ended(trouble)) => {
                    *stage = Stage::Failed(trouble);
                    return Came::Failed;
                }
                Ok(code) => match std::mem::replace(&mut *stage, Stage::Changing) {
                    Stage::Waiting(asked) => (asked, code),
                    _ => return Came::Late,
                },
            }
        };
        let (asked, code) = asked;
        let web = web::web();
        let way = Way {
            web: &web,
            until: Instant::now() + FIND_TIME,
            wanted: &|| true,
        };
        let done = asked.change(&way, &code).and_then(|given| {
            self.keep_sign_in(one, &asked, given)
                .map_err(|e| Trouble::new("the sign-in could not be kept", e.text))
        });
        let mut stage = lock(&one.stage);
        match done {
            Ok(()) => {
                *stage = Stage::Done;
                Came::Done
            }
            Err(trouble) => {
                *stage = Stage::Failed(trouble);
                Came::Failed
            }
        }
    }

    /// Keep a sign-in, in place of the key or the sign-in the tool had.
    fn keep_sign_in(self: &Arc<Self>, one: &One, asked: &Asked, given: Given) -> R<()> {
        let id = one.id.as_str();
        let _one = lock(&SAVING_SETTINGS);
        if matches!(*lock(&one.stage), Stage::Left) {
            return Err(no(409, "it was given up meanwhile"));
        }
        let before = Settings::load().map_err(unusable)?;
        let was = before.mcp_text(id).ok_or_else(|| not_found("tool", id))?;
        if was.url != one.url {
            return Err(no(409, "the tool was put at another address meanwhile"));
        }
        for org in &one.orgs {
            super::super::orgs::usable(org)?;
        }
        let mut text = was.clone();
        text.key_header = agent::mcp::KEY_HEADER.into();
        text.orgs = one.orgs.join(", ");
        let checked = |text: &McpText| {
            text.server(id)
                .map_err(|why| no(400, format!("[mcp.{id}]: {why}")))
        };
        let (had, now_is) = (checked(&was)?, checked(&text)?);
        let bound = keys::Bound::of_tool(&now_is)
            .ok_or_else(|| no(400, "a sign-in is for a service on the internet"))?;
        let failed = |why: String| no(500, why);
        let held = signins::Lock::of(&self.home, id).map_err(failed)?;
        let old = signins::read(&self.home, id).ok().flatten();
        let mut after = before.clone();
        after.put_mcp(id, Some(&text));
        // The settings first, as for a key. Either way what was allowed for it asks again, unless the person signs in
        // once more at the same place.
        if had != now_is {
            let shown = self.mcp_in(&after, id)?;
            self.save_mcp(&before, &after, "settings.mcp.change", shown, Some(id))?;
        } else if !old
            .as_ref()
            .is_some_and(|o| o.client.issuer == asked.client.issuer)
        {
            self.drop_tool_grants(id, text.every)?;
        }
        let rights = asked.rights.join(" ");
        let new = SignIn::new(bound, asked.client.clone(), given, &rights, now());
        let mut detail = detail_of(id, &new, &text);
        detail["via"] = json!("page");
        let kept = signins::write(&self.home, id, &new, &held).and_then(|()| {
            self.rec("person", "tool.sign_in.set", SUBJECT, detail)
                .map_err(|why| {
                    let _ = match &old {
                        Some(old) => signins::write(&self.home, id, old, &held),
                        None => signins::remove(&self.home, id, &held).map(|_| ()),
                    };
                    format!("the change could not be written to the record ({why})")
                })
        });
        if let Err(why) = kept {
            if had != now_is {
                let shown = self
                    .mcp_in(&before, id)
                    .unwrap_or_else(|_| json!({"id": id}));
                let _ = self.save_mcp(&after, &before, "settings.mcp.change", shown, Some(id));
            }
            tell(new);
            return Err(no(500, why));
        }
        drop(held);
        let _ = self.drop_tool_key(id, &text);
        if let Some(old) = old {
            tell(old);
        }
        Ok(())
    }

    /// What is told of a tool's sign-in: never what it is made of. None for a tool that has none.
    pub(in crate::engine) fn sign_in_told(&self, tool: &McpServer) -> Option<Value> {
        let bound = keys::Bound::of_tool(tool)?;
        match signins::read(&self.home, &tool.id) {
            Ok(one) => one.map(|one| one.told(&bound)),
            Err(why) => Some(json!({"usable": false, "ended": false, "why": why})),
        }
    }

    /// Delete the sign-in of a tool, if there is one, and write that down. The sign-in, for the service to be told of.
    pub(in crate::engine) fn drop_sign_in(
        &self,
        id: &str,
        tool: &McpText,
    ) -> Result<Option<Option<SignIn>>, String> {
        if !signins::is_there(&self.home, id) {
            return Ok(None);
        }
        let held = signins::Lock::of(&self.home, id)?;
        let was = signins::read(&self.home, id).ok().flatten();
        if !signins::remove(&self.home, id, &held)? {
            return Ok(None);
        }
        let mut detail = match &was {
            Some(was) => detail_of(id, was, tool),
            None => json!({"tool": id, "orgs": tool.org_ids()}),
        };
        detail["via"] = json!("page");
        self.happened("person", "tool.sign_in.remove", SUBJECT, detail);
        Ok(Some(was))
    }

    /// Sign out: nothing is sent to the service from the next request on, also for a turn that runs.
    pub fn disconnect_tool(self: &Arc<Self>, id: &str) -> R<Value> {
        let was = {
            let _one = lock(&SAVING_SETTINGS);
            let settings = Settings::load().map_err(unusable)?;
            let tool = settings.mcp_text(id).ok_or_else(|| not_found("tool", id))?;
            if let Some(one) = lock(&self.connecting.0).remove(id) {
                leave(&one);
            }
            self.drop_sign_in(id, &tool).map_err(|why| no(500, why))?
        };
        const GONE: &str =
            "Signed out: what Workroom kept of the sign-in is deleted from this computer";
        let said = match &was {
            None => return Ok(json!({"ok": true, "same": true, "said": "There was no sign-in."})),
            Some(None) => format!("{GONE}. The service could not be told: end it there too."),
            Some(Some(one)) => match one.end(&web::web()) {
                Ok(true) => format!("{GONE}, and the service was told."),
                Ok(false) => format!(
                    "{GONE}. The service has no way to be told: to end it there too, take Workroom out of its list of \
                     connected apps."
                ),
                Err(t) => format!(
                    "{GONE}. But the service was not told ({}): take Workroom out of its list of connected apps.",
                    t.why
                ),
            },
        };
        Ok(json!({"ok": true, "same": false, "said": said}))
    }
}

/// Tell the service of a sign-in that is not used any more, while nobody waits for it.
pub(in crate::engine) fn tell(one: SignIn) {
    std::thread::spawn(move || one.end(&web::web()));
}

fn leave(one: &One) {
    let mut stage = lock(&one.stage);
    if matches!(*stage, Stage::Waiting(_) | Stage::Changing) {
        *stage = Stage::Left;
    }
}

fn detail_of(id: &str, one: &SignIn, tool: &McpText) -> Value {
    json!({
        "tool": id, "url": one.bound.url, "at": one.client.issuer, "rights": one.rights, "orgs": tool.org_ids(),
    })
}

/// What became of a browser that came back.
enum Came {
    Done,
    Failed,
    /// Its answer is of another sign-in, or of none.
    Another,
    /// Nothing waits for it any more.
    Late,
}

/// Answer the one browser that comes back, until it did or nobody waits for it any more.
fn listen(engine: &Arc<Engine>, one: &Arc<One>, listener: &TcpListener) {
    let callers = Arc::new(());
    while one.waits() {
        match listener.accept() {
            Ok((caller, _)) if Arc::strong_count(&callers) <= MOST_CALLERS => {
                let (engine, one, place) = (engine.clone(), one.clone(), callers.clone());
                std::thread::spawn(move || {
                    answer(&engine, &one, caller);
                    drop(place);
                });
            }
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// The head of a caller's request, when it comes in time and is not too long.
fn head_of(caller: &mut TcpStream) -> Option<String> {
    let until = Instant::now() + HEAR_TIME;
    let (mut head, mut buf) = (Vec::new(), [0u8; 2048]);
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || head.len() > MOST_HEAD {
            return None;
        }
        caller.set_read_timeout(Some(left)).ok()?;
        match caller.read(&mut buf) {
            Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
            _ => return None,
        }
    }
    String::from_utf8(head).ok()
}

/// The query of a request for the one address that is answered here, by its own name and no other: another name that
/// leads to this machine is a page of somebody else's.
fn asked_for(head: &str, port: u16) -> Option<&str> {
    let mut lines = head.split("\r\n");
    let target = lines
        .next()?
        .strip_prefix("GET ")?
        .strip_suffix(" HTTP/1.1")?;
    let mut hosts = lines.filter_map(|l| {
        let (name, value) = l.split_once(':')?;
        name.eq_ignore_ascii_case("host").then(|| value.trim())
    });
    let right =
        hosts.next() == Some(format!("127.0.0.1:{port}").as_str()) && hosts.next().is_none();
    target
        .strip_prefix(BACK)?
        .strip_prefix('?')
        .filter(|_| right)
}

fn answer(engine: &Arc<Engine>, one: &One, mut caller: TcpStream) {
    if caller.set_nonblocking(false).is_err() {
        return;
    }
    let Some(head) = head_of(&mut caller) else {
        return;
    };
    // In words of Workroom's own: nothing of what came is repeated here.
    let (status, title, words) = match asked_for(&head, one.port) {
        None => ("404 Not Found", "Nothing here", "There is nothing at this address."),
        Some(query) => match crate::people::by(&one.person, || engine.came_back(one, query)) {
            Came::Done => (
                "200 OK",
                "You are signed in",
                "Workroom can use this service for your agents now. You can close this page and go back to Workroom.",
            ),
            Came::Failed => (
                "200 OK",
                "That did not work",
                "You are not signed in. Workroom says why: you can close this page and go back to it.",
            ),
            Came::Another => (
                "400 Bad Request",
                "Not this one",
                "This is not the answer to the sign-in Workroom waits for.",
            ),
            Came::Late => (
                "409 Conflict",
                "Too late",
                "Workroom does not wait for this sign-in any more. Go back to it and begin again.",
            ),
        },
    };
    let page = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" \
         content=\"width=device-width\"><title>{title}</title><h1>{title}</h1><p>{words}</p></html>\n"
    );
    let _ = caller.set_write_timeout(Some(HEAR_TIME));
    let _ = caller.write_all(
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
             Content-Security-Policy: default-src 'none'; frame-ancestors 'none'\r\nCache-Control: no-store\r\n\
             Referrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{page}",
            page.len()
        )
        .as_bytes(),
    );
    let _ = caller.shutdown(std::net::Shutdown::Write);
}
