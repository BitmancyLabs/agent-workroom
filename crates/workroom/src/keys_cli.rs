//! `workroom config account ID key`: give a key account its key from a terminal, take it away, or ask about it; and
//! `workroom config mcp ID key`, the same for a service whose tools want a key.
//!
//!   workroom config account ID key            read the key from standard input and keep it
//!   workroom config account ID key remove     take it away
//!   workroom config account ID key status     say whether one is set, when, and its last four characters
//!   workroom config mcp ID key [remove|status]
//!
//! An account whose own model server asks for a password (`wants_password`) is given that password in the same way.
//!
//! A tool the person signed in to has that in place of a key: `status` says so, `remove` takes it away, and a key given
//! here takes its place. Signing in is done in the page, since it takes a browser.
//!
//! The key is read from standard input (typed without being shown, or piped in), never from the command line: a
//! command line is in the shell's history and in the list of processes. It goes to the key file (`keys.rs`) and
//! nowhere else; the record gets an entry that a key was set or removed, with what [`keys::Held`] tells.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{json, Value};

use crate::keys::{self, Bound, Owner};
use crate::settings::{self, Settings};
use crate::signins;

/// What the record's entries about a key are about.
pub const SUBJECT: &str = "settings";

/// Write that a key was set or removed to the record of the data folder, as the person.
fn append(home: &Path, action: &str, detail: Value) -> Result<(), String> {
    crate::record_entry::append_as_person(home, action, SUBJECT, detail)
}

/// A key's place on this machine and out of it: the data folder, the place and header it is for, and, for a tool's, the
/// organizations it works in.
struct Place {
    data: PathBuf,
    bound: Bound,
    orgs: Option<Vec<String>>,
}

impl Place {
    /// The entry of the record, as `detail` has it, by whom the key is for too.
    fn append(&self, action: &str, mut detail: Value) -> Result<(), String> {
        if let Some(orgs) = &self.orgs {
            detail["orgs"] = json!(orgs);
        }
        append(&self.data, action, detail)
    }
}

/// Where the key of this one is kept and goes. One that takes no key has none to set.
fn place_of(settings: &Settings, home: Option<String>, whose: Owner) -> Result<Place, String> {
    let data = settings::home_folder(home, settings).ok_or(crate::paths::NO_DATA_FOLDER)?;
    let mut orgs = None;
    let bound = match whose {
        Owner::Login(id) => {
            let user_home = crate::paths::user_home();
            let accounts = settings::accounts_of(settings, user_home.as_deref(), &data, &[])?;
            let account = accounts
                .iter()
                .find(|a| a.id == id)
                .ok_or_else(|| format!("there is no account {id:?} in the settings file"))?;
            let bound = account.server.as_ref().and_then(Bound::of);
            bound.ok_or_else(|| takes_none(id))?
        }
        Owner::Tool(id) => {
            let text = settings
                .mcp_text(id)
                .ok_or_else(|| format!("there is no tool {id:?} in the settings file"))?;
            orgs = Some(text.org_ids());
            Bound::of_tool(&text.server(id)?).ok_or_else(|| tool_takes_none(id))?
        }
    };
    Ok(Place { data, bound, orgs })
}

/// Why an account has no key and no password to set, and what to do.
pub fn takes_none(id: &str) -> String {
    format!(
        "the account {id} takes no key and no password: it has no `api`, no `base_url` with `key_header`, and no \
         `base_url` with `wants_password`, so there is no place one would be sent to"
    )
}

/// Why a tool has no key to set, and what to do.
pub fn tool_takes_none(id: &str) -> String {
    format!(
        "the tool {id} takes no key yet: give it one on the Tools page, or say in [mcp.{id}] of the settings file which \
         header takes it (key_header = \"authorization\") and for which organizations it is used (orgs = \"default\"). \
         Only a service on the internet (url) can have one"
    )
}

/// The detail of a record entry about a key: whose it is, the place, and what is told of the key. Never the key.
pub fn detail(whose: Owner, bound: &Bound, last4: &str, via: &str) -> Value {
    let mut detail = json!({
        whose.word(): whose.id(), "host": bound.host, "port": bound.port, "header": bound.header, "last4": last4,
        "via": via,
    });
    if !bound.url.is_empty() {
        detail["url"] = json!(bound.url);
    }
    detail
}

/// Keep `key` and write that to the record with `record` (given the entry's detail). A key the
/// record could not take is not kept: the one from before is put back.
pub fn set_recorded(
    data: &Path,
    whose: Owner,
    key: &str,
    bound: &Bound,
    via: &str,
    record: impl FnOnce(Value) -> Result<(), String>,
) -> Result<keys::Held, String> {
    let was = keys::kept_bytes(data, whose);
    let held = keys::set(data, whose, key, bound, crate::clock::now())?;
    if let Err(e) = record(detail(whose, bound, &held.last4, via)) {
        let back = keys::put_back(data, whose, was.as_deref()).is_ok();
        return Err(format!(
            "the change could not be written to the record ({e}), so the key {}",
            if back {
                "was not kept"
            } else {
                "is kept but NOT in the record"
            }
        ));
    }
    Ok(held)
}

/// Remove the key and write that to the record with `record`, given the detail `detail` makes of the
/// key's last four characters. False: it had none, and nothing is written.
pub fn remove_recorded(
    data: &Path,
    whose: Owner,
    detail: impl FnOnce(&str) -> Value,
    record: impl FnOnce(Value) -> Result<(), String>,
) -> Result<bool, String> {
    let last4 = keys::status(data, whose)
        .ok()
        .flatten()
        .map(|h| h.last4)
        .unwrap_or_default();
    if !keys::remove(data, whose)? {
        return Ok(false);
    }
    record(detail(&last4)).map_err(|e| {
        format!("the key is removed, but that could not be written to the record: {e}")
    })?;
    Ok(true)
}

fn set(place: &Place, whose: Owner) -> Result<String, String> {
    let Place { data, bound, .. } = place;
    let key = crate::password::read_secret(&format!(
        "{} for the {whose} ({}), not shown: ",
        if bound.own_server { "Password" } else { "Key" },
        bound.words()
    ))?;
    let key = key.trim();
    bound.accepts(key)?;
    // A tool has one or the other.
    sign_out(place, whose)?;
    let held = set_recorded(data, whose, key, bound, "terminal", |detail| match whose {
        Owner::Login(_) => place.append("account.key.set", detail),
        Owner::Tool(_) => place.append("tool.key.set", detail),
    })?;
    Ok(format!(
        "{} kept for the {whose}{}, in {} (readable by you alone). It is sent only to {}, by Workroom itself; no \
         agent's sandbox holds it. A running Workroom uses it from the next {}.",
        bound.word(),
        if held.last4.is_empty() {
            String::new()
        } else {
            format!(" (ends in {})", held.last4)
        },
        keys::dir(data).display(),
        bound.words(),
        next(whose)
    ))
}

/// From when on a change of a key counts in a Workroom that runs.
fn next(whose: Owner) -> &'static str {
    match whose {
        Owner::Login(_) => "connection",
        Owner::Tool(_) => "request",
    }
}

/// Delete a tool's sign-in, when it has one. Whether it had.
fn sign_out(place: &Place, whose: Owner) -> Result<bool, String> {
    let Owner::Tool(id) = whose else {
        return Ok(false);
    };
    if !signins::is_there(&place.data, id) {
        return Ok(false);
    }
    let held = signins::Lock::of(&place.data, id)?;
    if !signins::remove(&place.data, id, &held)? {
        return Ok(false);
    }
    let detail = json!({"tool": id, "url": place.bound.url, "via": "terminal"});
    place.append("tool.sign_in.remove", detail).map_err(|e| {
        format!("the sign-in is removed, but that could not be written to the record: {e}")
    })?;
    Ok(true)
}

fn remove(place: &Place, whose: Owner) -> Result<String, String> {
    if sign_out(place, whose)? {
        return Ok(format!(
            "signed out of the {whose}: what was kept of the sign-in is deleted. A running Workroom sends nothing to it \
             from the next request on. The service was not told: take Workroom out of its list of connected apps too"
        ));
    }
    let Place { data, bound, .. } = place;
    let removed = remove_recorded(
        data,
        whose,
        |last4| detail(whose, bound, last4, "terminal"),
        |detail| match whose {
            Owner::Login(_) => place.append("account.key.remove", detail),
            Owner::Tool(_) => place.append("tool.key.remove", detail),
        },
    )?;
    if !removed {
        return Ok(format!("the {whose} had no {}", bound.word()));
    }
    if bound.own_server {
        return Ok(format!(
            "password of the {whose} removed. A running Workroom sends it nowhere from the next connection on"
        ));
    }
    Ok(format!(
        "key of the {whose} removed. A running Workroom sends it nowhere from the next {} on. To end the key itself, \
         revoke it where it was made.",
        next(whose)
    ))
}

/// Remove what an account that names no key and no password any more still has of one, and write that to the record.
/// Left there, it would be used again unseen once the account names one again. None: it has none.
pub fn remove_left_over(
    settings: &Settings,
    home: Option<String>,
    id: &str,
) -> Result<Option<String>, String> {
    let data = settings::home_folder(home, settings).ok_or(crate::paths::NO_DATA_FOLDER)?;
    let whose = Owner::Login(id);
    let Some(held) = keys::status(&data, whose)? else {
        return Ok(None);
    };
    remove_recorded(
        &data,
        whose,
        |last4| detail(whose, &held.bound, last4, "terminal"),
        |detail| append(&data, "account.key.remove", detail),
    )?;
    Ok(Some(format!(
        "the {} the {whose} still had is removed from this machine",
        held.bound.word()
    )))
}

fn status(place: &Place, whose: Owner) -> Result<String, String> {
    let Place { data, bound, .. } = place;
    if let Owner::Tool(id) = whose {
        if let Some(one) = signins::read(data, id)? {
            let told = one.told(bound);
            return Ok(format!(
                "the {whose} is signed in to at {} since {} (seconds since 1970) for {}{}",
                one.client.issuer,
                one.since,
                one.bound.words(),
                match (told["ended"] == true, told["moved"] == true) {
                    (true, _) => "; that has ended: sign in again on the Tools page",
                    (_, true) => "; the tool now names another address, so it is not used",
                    _ => "",
                }
            ));
        }
    }
    Ok(match keys::status(data, whose)? {
        None => format!("the {whose} has no {} ({})", bound.word(), bound.words()),
        Some(held) => format!(
            "the {whose} has a {}{}, set at {} (seconds since 1970) for {}{}",
            held.bound.word(),
            if held.last4.is_empty() {
                String::new()
            } else {
                format!(" that ends in {}", held.last4)
            },
            held.set_at,
            held.bound.words(),
            if held.bound == *bound {
                String::new()
            } else {
                format!(
                    "; the {} now names {}, so the {} is not used until it is set again",
                    whose.word(),
                    bound.words(),
                    bound.word()
                )
            }
        ),
    })
}

/// `workroom config account ID WORDS` and `workroom config mcp ID WORDS`. None: the words are not a command.
pub fn main(settings: &Settings, whose: Owner, words: &[&str]) -> Option<ExitCode> {
    let (words, home) = match words {
        [rest @ .., "--home", dir] => (rest, Some(dir.to_string())),
        rest => (rest, None),
    };
    let run: fn(&Place, Owner) -> Result<String, String> = match words {
        ["key"] => set,
        ["key", "remove"] => remove,
        ["key", "status"] => status,
        _ => return None,
    };
    let done = match (place_of(settings, home.clone(), whose), words, whose) {
        (Ok(place), ..) => run(&place, whose),
        // It names none any more: one it had before is taken away all the same.
        (Err(why), ["key", "remove"], Owner::Login(id)) if settings.account_text(id).is_some() => {
            remove_left_over(settings, home, id).and_then(|said| said.ok_or(why))
        }
        (Err(why), ..) => Err(why),
    };
    Some(match done {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom config: {why}");
            ExitCode::FAILURE
        }
    })
}
