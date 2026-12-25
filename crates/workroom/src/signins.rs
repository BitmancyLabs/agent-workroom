//! What a person's sign-in to a service gave Workroom, kept and renewed: one file for each tool, `keys/signins/ID.json`
//! in the data folder, by the same rules as a key (`keys.rs`): outside every sandbox, readable by its owner alone, in no
//! setting, record, log, backup or answer of the API. How one signs in and renews is spoken in `web/sign_in.rs`.
//!
//! - **Bound to one address.** It is given out only for the tool's whole address it was made for, and renewed only at
//!   the place that gave it.
//! - **One at a time.** Many places take back everything when what renews a sign-in is used twice. So whoever changes
//!   the file holds its lock ([`Lock`]), a second program on this data folder too, and looks at the file again once it
//!   has it: another may have renewed it meanwhile.
//! - **On the disk before it is used.** What a renewal gives is written first. Whether the disk takes anything at all is
//!   tried before the place is asked, while the old one still counts.
//! - **Ended is not the same as out of reach.** Only the place's own word that it does not take the sign-in any more ends it
//!   ([`NotRenewed::Ended`]). What it was made of is then deleted, and the file says that it was there and is over.
//! - A tool has a key or a sign-in, never both: whoever keeps one takes the other away.

use crate::keys::{self, Bound};
use crate::web::sign_in::{Client, Given, NotRenewed, Proof};
use crate::web::{Secret, Trouble, Way, HAS_ENDED};
use serde_json::{json, Value};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The most a file can hold: two secrets of the longest kind, the program's own, and the addresses.
const MAX_FILE: u64 = 64 << 10;
/// It is renewed this many seconds before it ends, so that none ends on its way.
const EARLY: i64 = 60;
/// A renewal may take this long. Who waits for it waits as long.
const RENEW_TIME: Duration = Duration::from_secs(15);

/// A sign-in as it is kept.
#[derive(Clone, PartialEq, Eq)]
pub struct SignIn {
    /// The tool's address and header it is for.
    pub bound: Bound,
    pub client: Client,
    /// What opens the service; empty once it has ended.
    access: String,
    refresh: Option<String>,
    ends_at: Option<i64>,
    /// The rights it has.
    pub rights: String,
    /// Rights the service wanted for something since, and the sign-in does not have.
    pub more: String,
    /// When the person signed in, and when it was renewed last, in seconds since 1970.
    pub since: i64,
    renewed: i64,
    pub ended: bool,
}

impl SignIn {
    pub fn new(bound: Bound, client: Client, given: Given, asked: &str, now: i64) -> SignIn {
        let mut one = SignIn {
            bound,
            client,
            access: String::new(),
            refresh: None,
            ends_at: None,
            rights: asked.to_string(),
            more: String::new(),
            since: now,
            renewed: now,
            ended: false,
        };
        one.take(given, now);
        one
    }

    /// Put what a place gave in the place of what was there. What it leaves out stays as it was.
    fn take(&mut self, given: Given, now: i64) {
        self.access = given.access;
        self.refresh = given.refresh.or(self.refresh.take());
        self.ends_at = given.lasts.map(|n| now.saturating_add(n));
        if let Some(rights) = given.rights {
            self.rights = rights;
        }
        self.renewed = now;
    }

    fn secret(&self) -> Secret {
        let more = [&self.refresh, &self.client.secret];
        Secret {
            word: self.access.clone(),
            hide: more.into_iter().flatten().cloned().collect(),
        }
    }

    fn to_json(&self) -> Value {
        let c = &self.client;
        json!({
            "schema_version": 1,
            "host": self.bound.host, "port": self.bound.port, "url": self.bound.url, "header": self.bound.header,
            "access": self.access, "refresh": self.refresh, "ends_at": self.ends_at, "rights": self.rights,
            "more": self.more, "since": self.since, "renewed": self.renewed, "ended": self.ended,
            "client": {
                "service": c.service, "resource": c.resource, "issuer": c.issuer, "token": c.token,
                "revoke": c.revoke, "id": c.id, "secret": c.secret, "proof": c.proof.word(),
            },
        })
    }

    fn of_json(v: &Value) -> Option<SignIn> {
        let text = |v: &Value| v.as_str().map(str::to_string);
        let c = &v["client"];
        if v["schema_version"] != 1 {
            return None;
        }
        Some(SignIn {
            bound: Bound {
                own_server: false,
                host: text(&v["host"])?,
                port: u16::try_from(v["port"].as_u64()?).ok()?,
                url: text(&v["url"])?,
                header: text(&v["header"])?,
            },
            client: Client {
                service: text(&c["service"])?,
                resource: text(&c["resource"])?,
                issuer: text(&c["issuer"])?,
                token: text(&c["token"])?,
                revoke: text(&c["revoke"]),
                id: text(&c["id"])?,
                secret: text(&c["secret"]),
                proof: Proof::of(c["proof"].as_str()?)?,
            },
            access: text(&v["access"])?,
            refresh: text(&v["refresh"]),
            ends_at: v["ends_at"].as_i64(),
            rights: text(&v["rights"])?,
            more: text(&v["more"])?,
            since: v["since"].as_i64()?,
            renewed: v["renewed"].as_i64()?,
            ended: v["ended"].as_bool()?,
        })
    }

    /// What is told of it: never what it is made of.
    pub fn told(&self, want: &Bound) -> Value {
        let site = proxy::WebAddress::parse(&self.client.issuer)
            .map_or_else(|_| String::new(), |at| at.host().to_string());
        json!({
            "since": self.since, "site": site, "ended": self.ended, "moved": self.bound != *want,
            "usable": !self.ended && self.bound == *want,
            "rights": self.rights.split(' ').filter(|r| !r.is_empty()).collect::<Vec<_>>(),
            "more": self.more.split(' ').filter(|r| !r.is_empty()).collect::<Vec<_>>(),
        })
    }

    /// Tell the place that it is not used any more, within a few seconds. False: it has no way to be told.
    pub fn end(&self, web: &proxy::Web) -> Result<bool, Trouble> {
        if self.ended {
            return Ok(true);
        }
        let way = Way {
            web,
            until: Instant::now() + RENEW_TIME,
            wanted: &|| true,
        };
        self.client.end(&way, &self.access, self.refresh.as_deref())
    }
}

fn folders(home: &Path) -> [PathBuf; 2] {
    [keys::dir(home), keys::dir(home).join("signins")]
}

fn file(home: &Path, id: &str, end: &str) -> Result<PathBuf, String> {
    // The id becomes a file's name.
    agent::mcp::id_ok(id)?;
    Ok(folders(home)[1].join(format!("{id}.{end}")))
}

/// The right to change one tool's sign-in, held by one at a time on this machine. Given back when it is dropped.
pub struct Lock {
    _held: std::fs::File,
}

impl Lock {
    pub fn of(home: &Path, id: &str) -> Result<Lock, String> {
        let path = file(home, id, "lock")?;
        let failed = |e: std::io::Error| format!("cannot lock {}: {e}", path.display());
        loop {
            keys::private_folders(home, &folders(home))?;
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .mode(0o600)
                .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
                .open(&path)
                .map_err(failed)?;
            match rustix::fs::flock(&file, rustix::fs::FlockOperation::LockExclusive) {
                Err(rustix::io::Errno::INTR) => continue,
                taken => taken.map_err(|e| failed(e.into()))?,
            }
            // Whoever took the sign-in away took this file with it: then another is there by now.
            let mine = file.metadata().map_err(failed)?;
            if std::fs::symlink_metadata(&path).is_ok_and(|m| m.ino() == mine.ino()) {
                return Ok(Lock { _held: file });
            }
        }
    }
}

/// Is there a sign-in for this tool, whatever is wrong with it?
pub fn is_there(home: &Path, id: &str) -> bool {
    file(home, id, "json").is_ok_and(|path| std::fs::symlink_metadata(path).is_ok())
}

/// The sign-in of a tool. None when there is none; an error says why one that is there cannot be used.
pub fn read(home: &Path, id: &str) -> Result<Option<SignIn>, String> {
    let path = file(home, id, "json")?;
    let unreadable = || {
        format!(
            "the sign-in kept in {} is not one Workroom wrote; sign in again",
            path.display()
        )
    };
    let text = keys::read_private(&folders(home), &path, MAX_FILE, &unreadable)?;
    text.map(|text| {
        let v = serde_json::from_str::<Value>(&text).ok();
        v.as_ref().and_then(SignIn::of_json).ok_or_else(unreadable)
    })
    .transpose()
}

/// Keep it, in place of any other. Whoever does holds the lock.
pub fn write(home: &Path, id: &str, one: &SignIn, _held: &Lock) -> Result<(), String> {
    let text = format!("{:#}\n", one.to_json());
    keys::write_private(
        home,
        &folders(home),
        &file(home, id, "json")?,
        text.as_bytes(),
    )
}

/// Take it away, also one that cannot be read. Whether there was one.
pub fn remove(home: &Path, id: &str, _held: &Lock) -> Result<bool, String> {
    let path = file(home, id, "json")?;
    let there = match std::fs::remove_file(&path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(format!("cannot remove {}: {e}", path.display())),
    };
    let _ = std::fs::remove_file(file(home, id, "lock")?);
    Ok(there)
}

fn ended(details: impl Into<String>) -> Trouble {
    Trouble::new(HAS_ENDED, details)
}

/// The sign-in when it is for `want` and has not ended.
fn open(home: &Path, id: &str, want: &Bound) -> Result<SignIn, Trouble> {
    let none = |why: String| Trouble::ours("there is no sign-in to it that Workroom may use", why);
    let one = read(home, id)
        .map_err(none)?
        .ok_or_else(|| none(String::new()))?;
    if one.ended {
        return Err(ended(""));
    }
    if one.bound != *want {
        return Err(none(format!(
            "it was made for {}, and the tool now names {}",
            one.bound.words(),
            want.words()
        )));
    }
    Ok(one)
}

/// What opens the service, renewed first when it is about to end.
pub fn given(
    home: &Path,
    id: &str,
    want: &Bound,
    web: &dyn Fn() -> proxy::Web,
) -> Result<Secret, Trouble> {
    let one = open(home, id, want)?;
    let left = one.ends_at.map(|at| at - crate::clock::now());
    if left.is_none_or(|left| left > EARLY) {
        return Ok(one.secret());
    }
    match renew(home, id, want, &one.access, web) {
        Ok(new) => Ok(new.secret()),
        // It still opens the service for a moment.
        Err(why) if why.why != HAS_ENDED && left > Some(0) => Ok(one.secret()),
        Err(why) => Err(why),
    }
}

/// Another in place of `refused`, which the service did not take. None when it was renewed a moment ago: one more
/// changes nothing.
pub fn another(
    home: &Path,
    id: &str,
    want: &Bound,
    refused: &str,
    web: &dyn Fn() -> proxy::Web,
) -> Option<Result<Secret, Trouble>> {
    let one = match open(home, id, want) {
        Ok(one) => one,
        Err(why) => return Some(Err(why)),
    };
    let since = crate::clock::now() - one.renewed;
    if one.access == refused && (0..EARLY).contains(&since) {
        return None;
    }
    Some(renew(home, id, want, refused, web).map(|one| one.secret()))
}

/// Renew it, unless somebody else did since `was` was read.
fn renew(
    home: &Path,
    id: &str,
    want: &Bound,
    was: &str,
    web: &dyn Fn() -> proxy::Web,
) -> Result<SignIn, Trouble> {
    let not_kept = |why: String| {
        Trouble::ours(
            "your sign-in there could not be renewed, because this computer could not keep the new one",
            why,
        )
    };
    let held = Lock::of(home, id).map_err(not_kept)?;
    let mut one = open(home, id, want)?;
    if one.access != was {
        return Ok(one);
    }
    let Some(refresh) = one.refresh.clone() else {
        close(home, id, one, &held);
        return Err(Trouble::ours(HAS_ENDED, "it cannot be renewed"));
    };
    write(home, id, &one, &held).map_err(not_kept)?;
    let web = web();
    let way = Way {
        web: &web,
        until: Instant::now() + RENEW_TIME,
        wanted: &|| true,
    };
    match one.client.renew(&way, &refresh) {
        Ok(new) => {
            one.take(new, crate::clock::now());
            write(home, id, &one, &held).map_err(not_kept)?;
            Ok(one)
        }
        Err(NotRenewed::Ended(details)) => {
            close(home, id, one, &held);
            Err(ended(details))
        }
        Err(NotRenewed::Now(trouble)) => Err(trouble),
    }
}

/// It is over: what it was made of goes, and that it was there stays.
fn close(home: &Path, id: &str, one: SignIn, held: &Lock) {
    let over = SignIn {
        access: String::new(),
        refresh: None,
        ends_at: None,
        ended: true,
        client: Client {
            secret: None,
            proof: Proof::Nothing,
            ..one.client
        },
        ..one
    };
    // Not written, it is found out again by the next request.
    let _ = write(home, id, &over, held);
}

/// Keep that the service wanted `rights` for something, so that the person is shown them when they sign in again.
pub fn wants_more(home: &Path, id: &str, rights: &str) {
    let all = |text: &str| -> Vec<String> { text.split(' ').map(str::to_string).collect() };
    let missing = |one: &SignIn| {
        let have = [all(&one.rights), all(&one.more)].concat();
        let new = all(rights)
            .into_iter()
            .filter(|r| !r.is_empty() && !have.contains(r));
        new.take(20).collect::<Vec<_>>().join(" ")
    };
    // Seldom something new, so the file is locked only then.
    if !matches!(read(home, id), Ok(Some(one)) if !missing(&one).is_empty()) {
        return;
    }
    let Ok(held) = Lock::of(home, id) else { return };
    if let Ok(Some(mut one)) = read(home, id) {
        let more = format!("{} {}", one.more, missing(&one));
        if more.len() <= 4096 {
            one.more = more.trim().to_string();
            let _ = write(home, id, &one, &held);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_in_that_has_nothing_to_be_renewed_with_ends_in_workrooms_own_words() {
        let home = testdir::TestDir::new("wr", "sign-in-no-renewal");
        let at = || "https://notes.example/mcp".to_string();
        let bound = Bound {
            host: "notes.example".into(),
            port: 443,
            url: at(),
            header: "authorization".into(),
            own_server: false,
        };
        let client = Client {
            service: at(),
            resource: at(),
            issuer: "https://door.example".into(),
            token: "https://door.example/token".into(),
            revoke: None,
            id: "program".into(),
            secret: None,
            proof: Proof::Nothing,
        };
        let given_once = Given {
            access: "made-up".into(),
            refresh: None,
            lasts: Some(0),
            rights: None,
        };
        let one = SignIn::new(
            bound.clone(),
            client,
            given_once,
            "",
            crate::clock::now() - 5,
        );
        let held = Lock::of(&home, "notes").unwrap();
        write(&home, "notes", &one, &held).unwrap();
        drop(held);
        let nobody = || -> proxy::Web { panic!("nobody is asked") };
        let Err(why) = given(&home, "notes", &bound, &nobody) else {
            panic!("it has ended");
        };
        assert_eq!(
            (&*why.why, &*why.details),
            (HAS_ENDED, "it cannot be renewed")
        );
        assert!(!why.has_words_of_its_own());
        // What the place one signs in to says of it stays the place's.
        assert!(ended("words of its own").has_words_of_its_own());
    }
}
