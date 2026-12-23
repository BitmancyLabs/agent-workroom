//! Who has signed in, the wrong guesses counted, and the one-time setup code.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use basics::random::random;
use ledger::hex::hex;

use crate::password;

/// How long a sign-in lasts without use by a person (the server says what that is), and how long the browser keeps
/// its cookie. Each use starts both again.
/// A session also ends when the password changes or clears, and at sign-out. It outlives a restart
/// of the program: sessions are kept in `page-sessions` beside the password ([`password::sessions_file_for`]).
pub const SESSION_SECS: i64 = 7 * 24 * 3600;
/// The longest a sign-in lasts, however much it is used.
const SESSION_MOST_SECS: i64 = 90 * 24 * 3600;
/// Use is written to the sessions file only once it moved a session's end by this much, not at every use. A
/// restart may so end a sign-in this much early, never late.
pub const SESSION_KEEP_SECS: i64 = 3600;
/// Wrong passwords taken before the page stops checking for a while: in a minute, and in an hour.
/// They are counted for each address a guess comes from (an IPv6 address by its /64, which one network is given
/// whole), so one address cannot lock out another; all addresses together get [`TRIES_PER_HOUR_ALL`], so many
/// addresses cannot guess much faster than one. None of it ever stops this user's own browser on this machine, which
/// needs no password: the server does not ask here about it.
pub const TRIES_PER_MINUTE: usize = 5;
const TRIES_PER_HOUR: usize = 30;
pub const TRIES_PER_HOUR_ALL: usize = 300;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Session {
    /// When it ends if it is not used again.
    expires: i64,
    /// `expires` as the sessions file has it.
    kept: i64,
    /// When the browser signed in.
    made: i64,
    /// The fingerprint of the password it was made under.
    under: [u8; 32],
}

/// The page password's side of the server: who has signed in, and the recent wrong guesses.
pub struct SignIns {
    /// The settings file, beside which the password is kept. It is read at each sign-in and each signed-in request,
    /// so `workroom password set` or `clear` takes effect at once.
    settings_file: Option<PathBuf>,
    sessions: Mutex<HashMap<[u8; 32], Session>>,
    /// Where the sessions are kept, so that a restart (an update, a deploy) does not sign every browser out. None
    /// when there is no settings file, and so no password either.
    sessions_file: Option<PathBuf>,
    /// The times of recent wrong guesses, by the address they came from.
    wrong: Mutex<HashMap<String, VecDeque<i64>>>,
    /// While no password is set on an address other machines reach: the fingerprint of the one-time setup code that
    /// was printed at the start. The browser that brings it chooses the password. Used up then, or gone at the stop.
    setup: Mutex<Option<[u8; 32]>>,
    /// Held while a password is checked, so that one is checked at a time.
    checking: Mutex<()>,
}

/// Take a lock, also after a thread that held it panicked.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn unhex32(word: &str) -> Option<[u8; 32]> {
    if word.len() != 64 || !word.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&word[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

/// The sessions kept in `file` that have not ended by `at`. A line that does not read is passed over: the browser
/// it was for signs in again. A line of three words is from before a sign-in was renewed by use: it was made
/// [`SESSION_SECS`] before its end.
fn read_sessions(file: &Path, at: i64) -> HashMap<[u8; 32], Session> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return HashMap::new();
    };
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let key = unhex32(words.next()?)?;
            let expires: i64 = words.next()?.parse().ok()?;
            let under = unhex32(words.next()?)?;
            let made = match words.next() {
                Some(word) => word.parse().ok()?,
                None => expires.checked_sub(SESSION_SECS)?,
            };
            let session = Session {
                expires,
                kept: expires,
                made,
                under,
            };
            (expires > at).then_some((key, session))
        })
        .collect()
}

fn write_sessions(file: &Path, sessions: &HashMap<[u8; 32], Session>) -> Result<(), String> {
    let mut lines: Vec<String> = sessions
        .iter()
        .map(|(key, s)| format!("{} {} {} {}\n", hex(key), s.expires, hex(&s.under), s.made))
        .collect();
    lines.sort();
    basics::fsutil::write_atomic(
        file,
        lines.concat().as_bytes(),
        basics::fsutil::WriteOpts::PRIVATE,
    )
    .map_err(|e| format!("cannot write {}: {e}", file.display()))
}

fn session_key(token: &str) -> [u8; 32] {
    password::fingerprint(token) // leak-gate: allow password module call, no secret
}

impl SignIns {
    pub fn new(settings_file: Option<PathBuf>) -> SignIns {
        let sessions_file = password::sessions_file_for(settings_file.as_deref()); // leak-gate: allow password module call, no secret
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let kept = sessions_file
            .as_deref()
            .map(|f| read_sessions(f, now))
            .unwrap_or_default();
        SignIns {
            settings_file,
            sessions: Mutex::new(kept),
            sessions_file,
            wrong: Mutex::new(HashMap::new()),
            setup: Mutex::new(None),
            checking: Mutex::new(()),
        }
    }

    /// Make the one-time setup code, in place of any earlier one, and return it to be shown in the terminal alone.
    pub fn open_setup(&self) -> Result<String, String> {
        let bytes = random::<16>()?;
        let code = hex(&bytes);
        let print = password::fingerprint(&code); // leak-gate: allow password module call, no secret
        *lock(&self.setup) = Some(print);
        Ok(code)
    }

    /// Is a setup code waiting to be used?
    pub fn in_setup(&self) -> bool {
        lock(&self.setup).is_some()
    }

    /// Too many wrong passwords or codes lately, from this address or from all together? Then nothing is checked
    /// for a while.
    fn too_many(&self, from: &str, at: i64) -> bool {
        too_many_in(&mut lock(&self.wrong), from, at)
    }

    /// Take one try from `from`: refused (false) when it has too many lately, else counted as wrong at once, under
    /// the same lock, before anything is checked. A right one is then forgiven ([`SignIns::forgive`]). So however many
    /// sign-ins arrive together, no more are checked than the limits allow.
    fn take_try(&self, from: &str, at: i64) -> bool {
        let mut wrong = lock(&self.wrong);
        if too_many_in(&mut wrong, from, at) {
            return false;
        }
        wrong.entry(from.to_string()).or_default().push_back(at);
        true
    }

    /// A try taken with [`SignIns::take_try`] that was right after all.
    fn forgive(&self, from: &str, at: i64) {
        let mut wrong = lock(&self.wrong);
        if let Some(times) = wrong.get_mut(from) {
            if let Some(i) = times.iter().rposition(|t| *t == at) {
                times.remove(i);
            }
        }
    }

    /// Count a wrong guess from `from`, taken as the name it is counted under.
    pub fn guessed_wrong(&self, from: &str, at: i64) {
        lock(&self.wrong)
            .entry(from.to_string())
            .or_default()
            .push_back(at);
    }

    /// A new session under this password hash: its token, for the cookie.
    fn new_session(&self, hash: &str, at: i64) -> Result<String, (u16, String)> {
        let bytes = random::<32>();
        let token = hex(&bytes.map_err(|_| (500, "no random bytes for a session".to_string()))?);
        let mut sessions = lock(&self.sessions);
        sessions.retain(|_, s| s.expires > at);
        sessions.insert(
            session_key(&token),
            Session {
                expires: at + SESSION_SECS,
                kept: at + SESSION_SECS,
                made: at,
                under: password::fingerprint(hash), // leak-gate: allow password module call, no secret
            },
        );
        self.keep(&mut sessions);
        Ok(token)
    }

    /// A person used the page with the sign-in of this token: it now lasts [`SESSION_SECS`] from here, but never past
    /// [`SESSION_MOST_SECS`] from when it was made. False for a sign-in that has ended, which stays ended.
    pub fn used(&self, token: &str, at: i64) -> bool {
        let mut sessions = lock(&self.sessions);
        let Some(s) = sessions.get_mut(&session_key(token)) else {
            return false;
        };
        if s.expires <= at {
            return false;
        }
        let end = (at + SESSION_SECS).min(s.made.saturating_add(SESSION_MOST_SECS));
        s.expires = s.expires.max(end);
        if s.expires - s.kept >= SESSION_KEEP_SECS {
            self.keep(&mut sessions);
        }
        true
    }

    /// Write the sessions down, so that the next start knows them. A failure is said in the log and changes nothing
    /// else: the session holds until the program stops, as it did before sessions were kept.
    fn keep(&self, sessions: &mut HashMap<[u8; 32], Session>) {
        // Counted as kept even when the write fails, so a full disk is tried again after an hour, not every request.
        for s in sessions.values_mut() {
            s.kept = s.expires;
        }
        if let Some(file) = &self.sessions_file {
            if let Err(e) = write_sessions(file, sessions) {
                eprintln!("workroom: page sign-ins are not kept across a restart: {e}");
            }
        }
    }

    /// Choose the first password with the setup code. The right code, unused, and an acceptable password: `record` <!-- leak-gate: allow names the password step, no secret -->
    /// writes it down, the password is kept, the code is used up and this browser is signed in. Returns the
    /// session's token.
    pub fn set_up(
        &self,
        code: &str,
        given: &str,
        from: &str,
        at: i64,
        record: impl FnOnce() -> Result<(), String>,
    ) -> Result<String, (u16, String)> {
        let from = &counted_as(from);
        // Held to the end, so two browsers with the code cannot both choose.
        let mut setup = lock(&self.setup);
        if self.password_hash().is_some() {
            return Err((
                409,
                "a page password is already set: sign in with it".into(),
            ));
        }
        let Some(expected) = *setup else {
            return Err((403, "the setup link was used already, or there is none: start Workroom again for a new one".into()));
        };
        if self.too_many(from, at) {
            return Err((
                429,
                "too many wrong tries: wait a minute and try again".into(),
            ));
        }
        let given_print = password::fingerprint(code); // leak-gate: allow password module call, no secret
        if given_print != expected {
            self.guessed_wrong(from, at);
            return Err((
                403,
                "that is not this start's setup link: use the one printed in the terminal".into(),
            ));
        }
        let fits = password::acceptable(given); // leak-gate: allow password module call, no secret
        fits.map_err(|why| (400, why))?;
        record().map_err(|e| {
            (
                500,
                format!("the new password could not be written to the record: {e}"),
            )
        })?;
        let kept = password::choose(self.settings_file.as_deref(), given); // leak-gate: allow password module call, no secret
        let hash = kept.map_err(|why| (500, why))?;
        *setup = None;
        self.new_session(&hash, at)
    }

    /// The stored hash of the password that is set now; None when there is none.
    pub fn password_hash(&self) -> Option<String> {
        password::stored(self.settings_file.as_deref()) // leak-gate: allow password module call, no secret
    }

    /// Is this the token of a sign-in that holds now, made under the password that is set now (`hash`)?
    pub fn holds(&self, token: &str, hash: &str, at: i64) -> bool {
        let under = password::fingerprint(hash); // leak-gate: allow password module call, no secret
        let sessions = lock(&self.sessions);
        sessions
            .get(&session_key(token))
            .is_some_and(|s| s.expires > at && s.under == under)
    }

    /// Check a password. Right: a new session's token. Too many wrong ones lately: refused without a check.
    pub fn sign_in(
        &self,
        given: &str,
        hash: &str,
        from: &str,
        at: i64,
    ) -> Result<String, (u16, String)> {
        let from = &counted_as(from);
        // Counted before it is checked, and checked one at a time: each check holds some 19 MB for a moment
        // (Argon2id), so many at once from anyone who reaches the port could take the machine's memory.
        if !self.take_try(from, at) {
            return Err((
                429,
                "too many wrong passwords: wait a minute and try again".into(),
            ));
        }
        let right = {
            let _one = lock(&self.checking);
            password::verify(given, hash) // leak-gate: allow password module call, no secret
        };
        if !right {
            return Err((401, "that is not the page password".into()));
        }
        self.forgive(from, at);
        self.new_session(hash, at)
    }

    /// End the sign-in of this token.
    pub fn sign_out(&self, token: &str) {
        let mut sessions = lock(&self.sessions);
        if sessions.remove(&session_key(token)).is_some() {
            self.keep(&mut sessions);
        }
    }
}

/// What a wrong try from `from` is counted under: an address by [`address_key`] (an IPv6 one by its /64), anything
/// else as it is.
fn counted_as(from: &str) -> String {
    from.parse::<IpAddr>().map_or(from.to_string(), address_key)
}

/// [`SignIns::too_many`], on the table of wrong tries held already.
fn too_many_in(wrong: &mut HashMap<String, VecDeque<i64>>, from: &str, at: i64) -> bool {
    for times in wrong.values_mut() {
        while times.front().is_some_and(|t| *t <= at - 3600) {
            times.pop_front();
        }
    }
    wrong.retain(|_, times| !times.is_empty());
    let all: usize = wrong.values().map(VecDeque::len).sum();
    let Some(here) = wrong.get(from) else {
        return all >= TRIES_PER_HOUR_ALL;
    };
    let last_minute = here.iter().filter(|t| **t > at - 60).count();
    last_minute >= TRIES_PER_MINUTE || here.len() >= TRIES_PER_HOUR || all >= TRIES_PER_HOUR_ALL
}

/// The address a connection is counted under: an IPv4 address as it is, an IPv6 one by its /64, the block one
/// network is given, so that the many addresses of one network count as one.
pub fn address_key(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            format!("{}/64", Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
    }
}
