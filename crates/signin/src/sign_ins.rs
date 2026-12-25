//! Who has signed in, the wrong guesses counted, and the one-time setup code.

use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use basics::random::random;
use ledger::hex::hex;

use crate::{account, password, Account, Device};

pub mod backup_code;
mod own;
pub use own::{Asks, Change, Changed, Shown, Step};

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
/// The most sign-ins kept at once (Latchwise's SI-8). One more ends the one that was not used for the longest time.
pub(crate) const SESSIONS_MOST: usize = 100;

#[derive(Clone, PartialEq, Debug)]
struct Session {
    /// When it ends if it is not used again.
    expires: i64,
    /// When a person last used it.
    used: i64,
    /// `expires` and `used` as the sessions file has them.
    kept: (i64, i64),
    /// When the browser signed in.
    made: i64,
    /// The fingerprint of the password it was made under.
    under: [u8; 32],
    /// Whose it is: the person's id. Empty for one from before sign-ins had a person, which is the account's.
    person: String,
    /// What it was made on. None for one from before this was kept.
    device: Option<Device>,
}

impl Session {
    fn new(right: Right, device: Device, at: i64) -> Session {
        Session {
            expires: at + SESSION_SECS,
            used: at,
            kept: (at + SESSION_SECS, at),
            made: at,
            under: right.under,
            person: right.person,
            device: Some(device),
        }
    }

    /// Does it hold at `at`, for this account with the password whose fingerprint is `under`?
    fn holds(&self, under: &[u8; 32], account: &Account, at: i64) -> bool {
        self.expires > at && self.under == *under && self.is_of(&account.person)
    }

    fn is_of(&self, person: &str) -> bool {
        self.person.is_empty() || self.person == person
    }
}

/// A password that was right, or was just chosen: what [`SignIns::begin`] makes a sign-in of. Only a check that was
/// passed gives one.
#[derive(Debug)]
pub struct Right {
    pub(crate) person: String,
    pub(crate) under: [u8; 32],
}

impl Right {
    fn to(account: &Account) -> Right {
        Right {
            person: account.person.clone(),
            under: password::fingerprint(&account.hash), // leak-gate: allow password module call, no secret
        }
    }
}

/// The page password's side of the server: who has signed in, and the recent wrong guesses.
pub struct SignIns {
    /// The settings file, beside which the password is kept. It is read at each sign-in and each signed-in request,
    /// so `workroom password set` or `clear` takes effect at once.
    settings_file: Option<PathBuf>,
    /// The id of the one person there is, whose the password is while no file names somebody ([`SignIns::belongs_to`]).
    own: OnceLock<String>,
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
    /// Held while a person ends a sign-in or changes the password or the backup code, from the last look at what is there to
    /// the end.
    changing: Mutex<()>,
    /// How many changes of the password are past their check, for a test to wait for.
    #[cfg(test)]
    checked: std::sync::atomic::AtomicUsize,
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
/// [`SESSION_SECS`] before its end. One of four is from before it said whose it is: its last use is the one its end was
/// counted from.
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
            let person = words.next().unwrap_or_default().to_string();
            let used = match words.next() {
                Some(word) => word.parse().ok()?,
                None => expires.checked_sub(SESSION_SECS)?.max(made),
            };
            let session = Session {
                expires,
                used,
                kept: (expires, used),
                made,
                under,
                person,
                device: Device::from_words(&words.collect::<Vec<_>>().join(" ")),
            };
            (expires > at).then_some((key, session))
        })
        .collect()
}

/// A session's line in the file. New words go at its end, so that an older Workroom still reads it.
fn line(key: &[u8; 32], s: &Session) -> String {
    let mut words = vec![
        hex(key),
        s.expires.to_string(),
        hex(&s.under),
        s.made.to_string(),
    ];
    if !s.person.is_empty() {
        words.extend([s.person.clone(), s.used.to_string()]);
        words.extend(s.device.map(|d| d.to_string()));
    }
    words.join(" ") + "\n"
}

fn write_sessions(file: &Path, sessions: &HashMap<[u8; 32], Session>) -> Result<(), String> {
    let mut lines: Vec<String> = sessions.iter().map(|(key, s)| line(key, s)).collect();
    lines.sort();
    basics::fsutil::write_atomic(
        file,
        lines.concat().as_bytes(),
        basics::fsutil::WriteOpts::PRIVATE,
    )
    .map_err(|e| format!("cannot write {}: {e}", file.display()))
}

/// What a new sign-in's cookie holds.
fn new_token() -> Result<String, (u16, String)> {
    let bytes = random::<32>().map_err(|_| (500, "no random bytes for a session".to_string()))?;
    Ok(hex(&bytes))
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
            own: OnceLock::new(),
            sessions: Mutex::new(kept),
            sessions_file,
            wrong: Mutex::new(HashMap::new()),
            setup: Mutex::new(None),
            checking: Mutex::new(()),
            changing: Mutex::new(()),
            #[cfg(test)]
            checked: Default::default(),
        }
    }

    /// Say who the one person is (`own`, their id), once, at the start. A password that is nobody's yet is theirs from
    /// here on: one from before there were accounts, or one whose account's file is gone. So are the sign-ins from before,
    /// unless the account is somebody else's: they stay as they are then, for when it is mended.
    pub fn belongs_to(&self, own: &str) {
        let _ = self.own.set(own.to_string());
        if let Ok(Some(account)) = self.account() {
            self.name(&account.person);
            if account.person != own {
                return;
            }
            for s in lock(&self.sessions).values_mut() {
                if s.person.is_empty() {
                    s.person.clone_from(&account.person);
                }
            }
        }
    }

    /// Whose the password is, or will be once one is chosen: the person the account's file names, else the one person.
    /// An error, in words for the person, when the file is damaged or cannot be read.
    pub fn person(&self) -> Result<String, String> {
        let named = account::named(self.settings_file.as_deref())?;
        Ok(named.unwrap_or_else(|| self.own.get().cloned().unwrap_or_default()))
    }

    /// The account that can be signed in to now. None when no password is set; an error, in words for the person, when
    /// its password or whose it is cannot be read: then nobody is let in.
    pub fn account(&self) -> Result<Option<Account>, String> {
        let person = self.person()?;
        let hash = password::stored(self.settings_file.as_deref())?; // leak-gate: allow password module call, no secret
        Ok(hash.map(|hash| Account { person, hash }))
    }

    /// Write down whose the password is, where nothing says so yet. A failure is said in the log and tried again at the
    /// next sign-in and the next start: until then it is the one person's all the same.
    fn name(&self, person: &str) {
        if let Err(e) = account::name(self.settings_file.as_deref(), person) {
            eprintln!("workroom: whose the page password is was not written down: {e}");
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
    fn guessed_wrong(&self, from: &str, at: i64) {
        lock(&self.wrong)
            .entry(from.to_string())
            .or_default()
            .push_back(at);
    }

    /// Begin a sign-in, after a password that was right or was just chosen: its token, for the cookie.
    pub fn begin(&self, right: Right, device: Device, at: i64) -> Result<String, (u16, String)> {
        let token = new_token()?;
        self.name(&right.person);
        let mut sessions = lock(&self.sessions);
        sessions.retain(|_, s| s.expires > at);
        while sessions.len() >= SESSIONS_MOST {
            let longest = sessions.iter().min_by_key(|(_, s)| s.used);
            let Some(key) = longest.map(|(key, _)| *key) else {
                break;
            };
            sessions.remove(&key);
        }
        sessions.insert(session_key(&token), Session::new(right, device, at));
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
        s.used = s.used.max(at);
        // The end stands still in the last week before the 90 days are over; the last use goes on.
        if s.expires - s.kept.0 >= SESSION_KEEP_SECS || s.used - s.kept.1 >= SESSION_KEEP_SECS {
            self.keep(&mut sessions);
        }
        true
    }

    /// Write the sessions down, so that the next start knows them. A failure is said in the log and changes nothing
    /// else: the session holds until the program stops, as it did before sessions were kept. False for a failure, for
    /// whoever has to say that a sign-in which ended is still in the file.
    fn keep(&self, sessions: &mut HashMap<[u8; 32], Session>) -> bool {
        // Counted as kept even when the write fails, so a full disk is tried again after an hour, not every request.
        for s in sessions.values_mut() {
            s.kept = (s.expires, s.used);
        }
        if let Some(file) = &self.sessions_file {
            if let Err(e) = write_sessions(file, sessions) {
                eprintln!("workroom: page sign-ins are not kept across a restart: {e}");
                return false;
            }
        }
        true
    }

    /// Choose the first password with the setup code. The right code, unused, and an acceptable password: `record` <!-- leak-gate: allow names the password step, no secret -->
    /// writes it down or refuses it, the password is kept as [`SignIns::person`]'s and the code is used up. The browser
    /// is then signed in with [`SignIns::begin`].
    pub fn set_up(
        &self,
        code: &str,
        given: &str,
        from: &str,
        at: i64,
        record: impl FnOnce() -> Result<(), (u16, String)>,
    ) -> Result<Right, (u16, String)> {
        let from = &counted_as(from);
        // Held to the end, so two browsers with the code cannot both choose.
        let mut setup = lock(&self.setup);
        if self.account().map_err(|why| (403, why))?.is_some() {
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
        let person = self.person().map_err(|why| (403, why))?;
        record()?;
        let kept = password::choose(self.settings_file.as_deref(), given); // leak-gate: allow password module call, no secret
        let hash = kept.map_err(|why| (500, why))?;
        *setup = None;
        Ok(Right::to(&Account { person, hash }))
    }

    /// Is this the token of a sign-in of this account that holds now, made under the password it has now?
    pub fn holds(&self, token: &str, account: &Account, at: i64) -> bool {
        let under = password::fingerprint(&account.hash); // leak-gate: allow password module call, no secret
        let sessions = lock(&self.sessions);
        sessions
            .get(&session_key(token))
            .is_some_and(|s| s.holds(&under, account, at))
    }

    /// Check a password against the account's. Too many wrong ones lately: refused without a check. A right one is no
    /// sign-in yet: that is [`SignIns::begin`].
    pub fn check(
        &self,
        given: &str,
        account: &Account,
        from: &str,
        at: i64,
    ) -> Result<Right, (u16, String)> {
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
            password::verify(given, &account.hash) // leak-gate: allow password module call, no secret
        };
        if !right {
            return Err((401, "that is not the page password".into()));
        }
        self.forgive(from, at);
        Ok(Right::to(account))
    }

    /// End every sign-in of this person, who was removed.
    pub fn end_all(&self, person: &str) {
        let mut sessions = lock(&self.sessions);
        let before = sessions.len();
        sessions.retain(|_, s| !s.is_of(person));
        if sessions.len() < before {
            self.keep(&mut sessions);
        }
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
