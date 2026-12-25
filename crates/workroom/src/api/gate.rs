//! The page password's side of the server: has a request's browser signed in, and what one that has not may reach (the
//! sign-in page and the one-time setup). The password, the kept sign-ins, the count of wrong guesses and the setup code
//! are a crate of their own, `crates/signin`, which knows of no request: here the token is taken out of the request's
//! cookie, and what the crate says is passed on.

use super::*;
use crate::people::{Standing, STRANGE};
pub(super) use signin::SESSION_SECS;
use signin::{Account, Asks, Change, Device, SignIns, Step};
#[cfg(test)]
pub(super) use signin::{SESSION_KEEP_SECS, TRIES_PER_HOUR_ALL, TRIES_PER_MINUTE};

/// The name of the cookie that carries a signed-in browser's session.
pub(super) const COOKIE: &str = "workroom_session";

/// The sign-ins ([`SignIns`]), asked with a request. What needs no request is asked of them directly.
pub(crate) struct Gate {
    sign_ins: SignIns,
}

impl std::ops::Deref for Gate {
    type Target = SignIns;
    fn deref(&self) -> &SignIns {
        &self.sign_ins
    }
}

/// What a browser elsewhere is told while the page waits for its first password.
const NO_PASSWORD_YET: &str =
    "no page password yet: open the one-time setup link printed where Workroom was started";

pub(super) fn cookie_of(req: &Request) -> Option<&str> {
    cookie_in(&req.headers)
}

pub(super) fn cookie_in(headers: &HashMap<String, String>) -> Option<&str> {
    headers.get("cookie")?.split(';').find_map(|pair| {
        let (name, value) = pair.trim().split_once('=')?;
        (name == COOKIE).then_some(value)
    })
}

impl Gate {
    pub(crate) fn new(settings_file: Option<PathBuf>) -> Gate {
        Gate {
            sign_ins: SignIns::new(settings_file),
        }
    }

    /// A person used the page with this browser's sign-in, which makes it last on ([`SignIns::used`]). Returns the
    /// cookie line that has the browser keep it as long; none for a sign-in that has ended, which stays ended.
    pub(super) fn used(&self, req: &Request, at: i64) -> Option<String> {
        let token = cookie_of(req)?;
        self.sign_ins
            .used(token, at)
            .then(|| session_cookie(req, token))
    }

    /// Whose sign-in, one that holds now, a request with this head brings: the person's id. None without one, and for
    /// everyone while the password or whose it is cannot be read. What the database knows of the person is not asked here
    /// (`person_of`).
    pub(super) fn who(&self, headers: &HashMap<String, String>, at: i64) -> Option<String> {
        let token = cookie_in(headers)?;
        let account = self.sign_ins.account().ok()??;
        self.sign_ins
            .holds(token, &account, at)
            .then_some(account.person)
    }

    pub(super) fn sign_out(&self, req: &Request) {
        if let Some(token) = cookie_of(req) {
            self.sign_ins.sign_out(token);
        }
    }
}

/// Is this request use of the page by a person? Opening or reloading it is, and so is what the page sends, at most
/// once an hour, when the person presses, types or scrolls in it (`web-app/src/lib/signin.ts`). No other request is:
/// an open page makes them by itself too, whenever an agent does something.
pub(super) fn is_use(req: &Request) -> bool {
    matches!(
        (req.method.as_str(), req.path.as_str()),
        ("GET", "/" | "/index.html") | ("POST", "/api/used")
    )
}

/// The cookie line for a session, new or used, or for ending one (`token` empty). Marked Secure when the browser came
/// over HTTPS: to Workroom itself, or to a proxy in front that says so.
pub(super) fn session_cookie(req: &Request, token: &str) -> String {
    let secure = req.secure
        || req
            .headers
            .get("x-forwarded-proto")
            .is_some_and(|p| p.eq_ignore_ascii_case("https"));
    let age = if token.is_empty() { 0 } else { SESSION_SECS };
    format!(
        "Set-Cookie: {COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{}\r\n",
        if secure { "; Secure" } else { "" }
    )
}

/// What kind of device a request comes from, in words of our own.
fn device_of(req: &Request) -> Device {
    Device::of(req.headers.get("user-agent").map_or("", String::as_str))
}

/// What a request is told when it could not be read just now whether its person may be let in.
const CANNOT_TELL: &str =
    "Workroom cannot tell just now whether you may be let in: try again in a moment";

/// The person showed that the account is theirs. Let them in, unless they were removed or this data folder does not know
/// them: `action`, which until now was nobody's, goes into the record as theirs. One that is not in the record does not
/// count.
pub(super) fn let_in(
    engine: &Engine,
    person: &str,
    action: &str,
    detail: Value,
) -> Result<(), (u16, String)> {
    match engine.person_standing(person) {
        Ok(Standing::Here) => {}
        Ok(Standing::Removed) => {
            return Err((
                403,
                "the person whose page password this is was removed from this Workroom".into(),
            ))
        }
        Ok(Standing::Unknown) => return Err((403, STRANGE.into())),
        Err(_) => return Err((503, CANNOT_TELL.into())),
    }
    crate::people::by(person, || engine.rec("person", action, "page", detail))
        .map(|_| ())
        .map_err(|e| {
            let why = "nobody was let in: it could not be written to the record";
            (500, format!("{why}: {e}"))
        })
}

/// The account that can be signed in to here now ([`SignIns::account`]). An error too, in words for the person, when it is
/// of somebody this data folder does not know: another one's Workroom may have written it.
pub(super) fn account_here(engine: &Engine, gate: &Gate) -> Result<Option<Account>, String> {
    let account = gate.account()?;
    match engine.person_standing(&gate.person()?) {
        Ok(Standing::Unknown) => Err(STRANGE.into()),
        // Where it cannot be read, who signs in is asked about again (`let_in`).
        _ => Ok(account),
    }
}

/// A request with a sign-in that holds, of which it cannot be told just now whether its person may still be let in. That
/// is no sign-in that ended: it stays, and the page asks again.
pub(super) fn cannot_tell(req: &Request, stream: &mut Conn) {
    let (kind, body) = if req.path.starts_with("/api/") {
        let body = json!({"error": CANNOT_TELL}).to_string();
        ("application/json; charset=utf-8", body)
    } else {
        ("text/plain; charset=utf-8", format!("{CANNOT_TELL}\n"))
    };
    respond_with(stream, 503, kind, body.as_bytes(), "Retry-After: 2\r\n")
}

/// A request from elsewhere that nobody can sign in with now, and why.
pub(super) fn refused(req: &Request, stream: &mut Conn, why: &str) {
    if req.path.starts_with("/api/") {
        return respond_json(stream, 403, &json!({"error": why}));
    }
    let text = format!("{why}\n");
    respond(stream, 403, "text/plain; charset=utf-8", text.as_bytes())
}

/// A request that needs the password and has not signed in: the sign-in page and what it needs, the sign-in
/// itself, and nothing else.
pub(super) fn signed_out(
    engine: &Arc<Engine>,
    gate: &Gate,
    req: &Request,
    stream: &mut Conn,
    account: &Account,
    from: &str,
) {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/" | "/index.html") => respond(
            stream,
            200,
            "text/html; charset=utf-8",
            page_text("signin.html", SIGNIN_HTML).as_bytes(),
        ),
        ("GET", "/signin.js" | "/signin.css" | "/design/theme.css") => {
            if let Some((kind, text)) = asset(&req.path) {
                respond(stream, 200, kind, text.as_bytes())
            }
        }
        ("GET", "/api/signin") => respond_json(stream, 200, &json!({"password_set": true})),
        ("POST", "/api/setup") => respond_json(
            stream,
            409,
            &json!({"error": "a page password is already set: sign in with it"}),
        ),
        ("POST", "/api/signin") => {
            if let Err((status, why)) = admit(req) {
                return respond_json(stream, status, &json!({"error": why}));
            }
            let given: Value = serde_json::from_slice(&req.body).unwrap_or_default();
            let password = given["password"].as_str().unwrap_or_default(); // leak-gate: allow form field, no secret
            let signed_in = gate
                .check(password, account, from, now())
                .and_then(|right| {
                    let detail = json!({"from": from});
                    let_in(engine, &account.person, "page.sign_in", detail)?;
                    gate.begin(right, device_of(req), now())
                });
            answer_sign_in(req, stream, signed_in)
        }
        ("POST", "/api/signin/backup-code") => {
            if let Err((status, why)) = admit(req) {
                return respond_json(stream, status, &json!({"error": why}));
            }
            answer_own(req, stream, with_code(engine, gate, req, account, from))
        }
        (_, path) if path.starts_with("/api/") => {
            respond_json(stream, 401, &json!({"error": "sign in first"}))
        }
        _ => respond(stream, 401, "text/plain; charset=utf-8", b"sign in first\n"),
    }
}

/// `POST /api/signin/backup-code` with `{"code", "new"}`, of who has forgotten the password: a new one is chosen, the code is
/// used up and this browser is signed in. The answer has the next code, this once.
fn with_code(engine: &Engine, gate: &Gate, req: &Request, account: &Account, from: &str) -> Own {
    let given: Value = serde_json::from_slice(&req.body).unwrap_or_default();
    let device = device_of(req);
    let asked = Change {
        now: given["code"].as_str().unwrap_or_default(),
        new: given["new"].as_str().unwrap_or_default(),
        from,
        device,
    };
    let person = &account.person;
    let changed = gate.change_with_code(account, asked, now(), |step| {
        let detail = json!({"from": from, "device": device.to_string()});
        match step {
            Step::Changed => let_in(engine, person, "page.password_by_code", detail),
            Step::NotSaved => {
                crate::people::by(person, || {
                    engine.happened("person", "page.password_not_saved", "page", detail)
                });
                Ok(())
            }
        }
    })?;
    let said = json!({"ok": true, "signed_in": true, "code": changed.code});
    Ok((said, changed.token))
}

/// When this person's password was last changed with a backup code, by the record: whoever has the code and not the
/// password cannot take it out of there. None when it never was, or the record cannot be read now.
fn last_changed_with_code(engine: &Engine, person: &str) -> Option<i64> {
    let all = engine.record_entries(None, Some("page.password_"), usize::MAX);
    let (mut before, mut last) = (None, None);
    // Oldest first. One that was written down and then not saved has that said right after it.
    for e in all.ok()?["entries"].as_array()? {
        match e["action"].as_str() {
            Some("page.password_by_code") if e["detail"][crate::people::FIELD] == person => {
                before = last;
                last = e["ts"].as_i64();
            }
            Some("page.password_not_saved") => last = before,
            _ => before = last,
        }
    }
    last
}

/// Answer a sign-in: with the cookie of the one that began, or why there is none.
fn answer_sign_in(req: &Request, stream: &mut Conn, signed_in: Result<String, (u16, String)>) {
    match signed_in {
        Ok(token) => respond_with(
            stream,
            200,
            "application/json; charset=utf-8",
            b"{\"ok\":true,\"signed_in\":true}",
            &session_cookie(req, &token),
        ),
        Err((status, why)) => respond_json(stream, status, &json!({"error": why})),
    }
}

/// A request from elsewhere while the page waits for its first password: the page that chooses it, what that page
/// needs, the choosing itself with the setup code, and nothing else.
pub(super) fn setting_up(
    engine: &Arc<Engine>,
    gate: &Gate,
    req: &Request,
    stream: &mut Conn,
    from: &str,
) {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/" | "/index.html") => respond(
            stream,
            200,
            "text/html; charset=utf-8",
            page_text("signin.html", SIGNIN_HTML).as_bytes(),
        ),
        ("GET", "/signin.js" | "/signin.css" | "/design/theme.css") => {
            if let Some((kind, text)) = asset(&req.path) {
                respond(stream, 200, kind, text.as_bytes())
            }
        }
        ("GET", "/api/signin") => respond_json(stream, 200, &json!({"password_set": false})),
        ("POST", "/api/setup") => {
            if let Err((status, why)) = admit(req) {
                return respond_json(stream, status, &json!({"error": why}));
            }
            let given: Value = serde_json::from_slice(&req.body).unwrap_or_default();
            let chosen = gate.set_up(
                given["code"].as_str().unwrap_or(""),
                given["password"].as_str().unwrap_or_default(),
                from,
                now(),
                || {
                    let person = gate.person().map_err(|why| (403, why))?;
                    let detail = json!({"from": from, "with": "setup link"});
                    let_in(engine, &person, "page.password_chosen", detail)
                },
            );
            let signed_in = chosen.and_then(|right| gate.begin(right, device_of(req), now()));
            answer_sign_in(req, stream, signed_in)
        }
        (_, path) if path.starts_with("/api/") => {
            respond_json(stream, 401, &json!({"error": NO_PASSWORD_YET}))
        }
        _ => respond(
            stream,
            401,
            "text/plain; charset=utf-8",
            format!("{NO_PASSWORD_YET}\n").as_bytes(),
        ),
    }
}

/// What a person's request about their own sign-ins is answered: the answer, and the token of the sign-in that this
/// browser has from now on in place of its own.
type Own = Result<(Value, Option<String>), (u16, String)>;

/// A request of a person who was let in, about where they are signed in and the page password. None for any other
/// request. `by_sign_in`: they came with a sign-in; else from this computer, where the browser has none.
///
/// - `POST /api/sign-ins`: where they are signed in.
/// - `POST /api/sign-ins/end` with `{"id"}`: that one ends.
/// - `POST /api/sign-ins/end-others`: all but this browser's end.
/// - `POST /api/password` with `{"now", "new"}`: the password is changed, and every other sign-in ends. Who had a backup
///   code gets a new one in the answer, as `code`.
/// - `POST /api/backup-code/make` with `{"now"}`, the password of now: a new backup code, `code` in the answer, this once.
/// - `POST /api/backup-code/delete` with `{"now"}`: there is none any more.
pub(super) fn own_sign_ins(
    engine: &Engine,
    gate: &Gate,
    req: &Request,
    from: &str,
    by_sign_in: bool,
) -> Option<Own> {
    let person = crate::people::at_hand();
    let who = Asks {
        person: &person,
        // A cookie that comes along on this computer let nobody in, and is nothing to go by.
        token: by_sign_in.then(|| cookie_of(req).unwrap_or_default()),
    };
    let written = |step: Result<(), String>| {
        step.map_err(|e| {
            let why = "nothing was changed: it could not be written to the record";
            (500, format!("{why}: {e}"))
        })
    };
    Some(match req.path.as_str() {
        "/api/sign-ins" => Ok((where_signed_in(engine, gate, who), None)),
        "/api/sign-ins/end" => asked(req).and_then(|body| {
            let id = body["id"].as_str().unwrap_or_default();
            gate.end_one(who, id, now(), |device| {
                let device = device.map_or("an earlier sign-in".to_string(), |d| d.to_string());
                let detail = json!({"from": from, "device": device});
                written(engine.rec("person", "page.sign_in_ended", "page", detail))
            })?;
            Ok((json!({"ok": true}), None))
        }),
        "/api/sign-ins/end-others" => gate
            .end_others(who, now(), |count| {
                let detail = json!({"from": from, "count": count});
                written(engine.rec("person", "page.other_sign_ins_ended", "page", detail))
            })
            .map(|()| (json!({"ok": true}), None)),
        "/api/password" => asked(req).and_then(|body| {
            // A longer one could be saved here and never be sent at the sign-in, which takes no more.
            if req.body.len() > MAX_BODY_SIGNED_OUT {
                return Err((400, "that page password is too long".into()));
            }
            let (Some(old), Some(new)) = (body["now"].as_str(), body["new"].as_str()) else {
                let how = "send {\"now\": \"...\", \"new\": \"...\"}";
                return Err((400, how.into()));
            };
            let change = Change {
                now: old,
                new,
                from,
                device: device_of(req),
            };
            let changed = gate.change(who, change, now(), |step| {
                let detail = json!({"from": from});
                written(match step {
                    Step::Changed => engine.rec("person", "page.password_changed", "page", detail),
                    Step::NotSaved => {
                        engine.happened("person", "page.password_not_saved", "page", detail);
                        Ok(())
                    }
                })
            })?;
            let said = json!({"ok": true, "signed_in": by_sign_in, "code": changed.code});
            Ok((said, changed.token))
        }),
        "/api/backup-code/make" => asked(req).and_then(|body| {
            let given = body["now"].as_str().unwrap_or_default();
            let code = gate.make_backup_code(who, given, from, now(), |step| {
                let detail = json!({"from": from});
                written(match step {
                    Step::Changed => engine.rec("person", "page.backup_code_made", "page", detail),
                    Step::NotSaved => code_not_saved(engine, detail),
                })
            })?;
            Ok((json!({"ok": true, "code": code}), None))
        }),
        "/api/backup-code/delete" => asked(req).and_then(|body| {
            let given = body["now"].as_str().unwrap_or_default();
            gate.delete_backup_code(who, given, from, now(), |step| {
                let detail = json!({"from": from});
                written(match step {
                    Step::Changed => {
                        engine.rec("person", "page.backup_code_deleted", "page", detail)
                    }
                    Step::NotSaved => code_not_saved(engine, detail),
                })
            })?;
            Ok((json!({"ok": true}), None))
        }),
        _ => return None,
    })
}

/// The step before this one, of the backup code, was written down and then came to nothing.
fn code_not_saved(engine: &Engine, detail: Value) -> Result<(), String> {
    engine.happened("person", "page.backup_code_not_saved", "page", detail);
    Ok(())
}

/// What a request's body says.
fn asked(req: &Request) -> Result<Value, (u16, String)> {
    body_of(req).map_err(|no| (no.status, no.text))
}

/// `password`: is one set? `why`: what keeps the list from being shown, in words for the person. `sign_ins`: where they
/// are signed in, `device` null where it was not kept. `backup_code`: when the one there is was made, null for none.
/// `changed_with_code`: when the password was last changed with one, null for never.
fn where_signed_in(engine: &Engine, gate: &Gate, who: Asks) -> Value {
    let shown = match account_here(engine, gate) {
        Ok(None) => return json!({"password": false, "sign_ins": []}),
        Ok(Some(account)) => gate
            .shown(who, now())
            .map(|all| (all, account))
            .map_err(|(_, why)| why),
        Err(why) => Err(why),
    };
    match shown {
        Ok((all, account)) => {
            let line = |s: signin::Shown| {
                json!({"id": s.id, "device": s.device.map(|d| d.to_string()), "made": s.made, "used": s.used,
                    "this": s.this})
            };
            let all: Vec<Value> = all.into_iter().map(line).collect();
            json!({"password": true, "sign_ins": all, "backup_code": gate.backup_code_made(&account),
                "changed_with_code": last_changed_with_code(engine, &account.person)})
        }
        Err(why) => json!({"password": true, "why": why, "sign_ins": []}),
    }
}

/// Send the answer of [`own_sign_ins`], with the cookie of a sign-in that is new.
pub(super) fn answer_own(req: &Request, stream: &mut Conn, answer: Own) {
    match answer {
        Ok((said, token)) => {
            let cookie = token.map(|t| session_cookie(req, &t)).unwrap_or_default();
            let kind = "application/json; charset=utf-8";
            respond_with(stream, 200, kind, said.to_string().as_bytes(), &cookie)
        }
        Err((status, why)) => respond_json(stream, status, &json!({"error": why})),
    }
}
