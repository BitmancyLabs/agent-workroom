//! The page password's side of the server: has a request's browser signed in, and what one that has not may reach (the
//! sign-in page and the one-time setup). The password, the kept sign-ins, the count of wrong guesses and the setup code
//! are a crate of their own, `crates/signin`, which knows of no request: here the token is taken out of the request's
//! cookie, and what the crate says is passed on.

use super::*;
use signin::SignIns;
pub(super) use signin::SESSION_SECS;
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

    /// Has this request's browser signed in under the password that is set now?
    pub(super) fn signed_in(&self, req: &Request, hash: &str, at: i64) -> bool {
        self.signed_in_with(&req.headers, hash, at)
    }

    pub(super) fn signed_in_with(
        &self,
        headers: &HashMap<String, String>,
        hash: &str,
        at: i64,
    ) -> bool {
        let Some(token) = cookie_in(headers) else {
            return false;
        };
        self.sign_ins.holds(token, hash, at)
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

/// A request that needs the password and has not signed in: the sign-in page and what it needs, the sign-in
/// itself, and nothing else.
pub(super) fn signed_out(
    engine: &Arc<Engine>,
    gate: &Gate,
    req: &Request,
    stream: &mut Conn,
    hash: &str,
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
            match gate.sign_in(
                given["password"].as_str().unwrap_or_default(),
                hash,
                from,
                now(),
            ) {
                Ok(token) => {
                    // A sign-in that is not in the record does not count.
                    if let Err(e) =
                        engine.rec("person", "page.sign_in", "page", json!({"from": from}))
                    {
                        gate.sign_out(&Request::with_cookie(&token));
                        return respond_json(
                            stream,
                            500,
                            &json!({"error": format!("the sign-in could not be written to the record: {e}")}),
                        );
                    }
                    respond_with(
                        stream,
                        200,
                        "application/json; charset=utf-8",
                        b"{\"ok\":true,\"signed_in\":true}",
                        &session_cookie(req, &token),
                    )
                }
                Err((status, why)) => respond_json(stream, status, &json!({"error": why})),
            }
        }
        (_, path) if path.starts_with("/api/") => {
            respond_json(stream, 401, &json!({"error": "sign in first"}))
        }
        _ => respond(stream, 401, "text/plain; charset=utf-8", b"sign in first\n"),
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
                    engine
                        .rec(
                            "person",
                            "page.password_chosen",
                            "page",
                            json!({"from": from, "with": "setup link"}),
                        )
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                },
            );
            match chosen {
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
