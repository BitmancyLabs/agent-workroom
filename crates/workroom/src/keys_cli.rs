//! `workroom config account ID key`: give a key account its key from a terminal, take it away, or ask about it; and
//! `workroom config mcp ID key`, the same for a service whose tools want a key.
//!
//!   workroom config account ID key            read the key from standard input and keep it
//!   workroom config account ID key remove     take it away
//!   workroom config account ID key status     say whether one is set, when, and its last four characters
//!   workroom config mcp ID key [remove|status]
//!
//! The key is read from standard input (typed without being shown, or piped in), never from the command line: a
//! command line is in the shell's history and in the list of processes. It goes to the key file (`keys.rs`) and
//! nowhere else; the record gets an entry that a key was set or removed, with what [`keys::Held`] tells.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{json, Value};

use crate::keys::{self, Bound, Owner};
use crate::settings::{self, Settings};

/// What the record's entries about a key are about.
pub const SUBJECT: &str = "settings";

/// Write that a key was set or removed to the record of the data folder, as the person.
fn append(home: &Path, action: &str, detail: Value) -> Result<(), String> {
    crate::record_entry::append_as_person(home, action, SUBJECT, detail)
}

/// The data folder, and the place and header the key of this one is for. One that takes no key has none to set.
fn place_of(
    settings: &Settings,
    home: Option<String>,
    whose: Owner,
) -> Result<(PathBuf, Bound), String> {
    let data = settings::home_folder(home, settings).ok_or(crate::paths::NO_DATA_FOLDER)?;
    let bound = match whose {
        Owner::Account(id) => {
            let user_home = crate::paths::user_home();
            let accounts = settings::accounts_of(settings, user_home.as_deref(), &data, &[])?;
            let account = accounts
                .iter()
                .find(|a| a.id == id)
                .ok_or_else(|| format!("there is no account {id:?} in the settings file"))?;
            account.server.as_ref().and_then(Bound::of).ok_or_else(|| {
                format!(
                    "the account {id} is not a key account: it has no `api`, and no `base_url` with `key_header`, so \
                     there is no place a key would be sent to"
                )
            })?
        }
        Owner::Tool(id) => {
            let text = settings
                .mcp_text(id)
                .ok_or_else(|| format!("there is no tool {id:?} in the settings file"))?;
            Bound::of_tool(&text.server(id)?).ok_or_else(|| tool_takes_none(id))?
        }
    };
    Ok((data, bound))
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

fn set(data: &Path, whose: Owner, bound: &Bound) -> Result<String, String> {
    let key = crate::password::read_secret(&format!(
        "Key for the {whose} ({}), not shown: ",
        bound.words()
    ))?;
    let key = key.trim();
    keys::acceptable(key)?;
    let held = set_recorded(data, whose, key, bound, "terminal", |detail| match whose {
        Owner::Account(_) => append(data, "account.key.set", detail),
        Owner::Tool(_) => append(data, "mcp.key.set", detail),
    })?;
    Ok(format!(
        "key kept for the {whose}{}, in {} (readable by you alone). It is sent only to {}, by Workroom itself; no \
         agent's sandbox holds it. A running Workroom uses it from the next {}.",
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
        Owner::Account(_) => "connection",
        Owner::Tool(_) => "request",
    }
}

fn remove(data: &Path, whose: Owner, bound: &Bound) -> Result<String, String> {
    let removed = remove_recorded(
        data,
        whose,
        |last4| detail(whose, bound, last4, "terminal"),
        |detail| match whose {
            Owner::Account(_) => append(data, "account.key.remove", detail),
            Owner::Tool(_) => append(data, "mcp.key.remove", detail),
        },
    )?;
    if !removed {
        return Ok(format!("the {whose} had no key"));
    }
    Ok(format!(
        "key of the {whose} removed. A running Workroom sends it nowhere from the next {} on. To end the key itself, \
         revoke it where it was made.",
        next(whose)
    ))
}

fn status(data: &Path, whose: Owner, bound: &Bound) -> Result<String, String> {
    Ok(match keys::status(data, whose)? {
        None => format!("the {whose} has no key ({})", bound.words()),
        Some(held) => format!(
            "the {whose} has a key{}, set at {} (seconds since 1970) for {}{}",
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
                    "; the {} now names {}, so the key is not used until it is set again",
                    whose.word(),
                    bound.words()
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
    let run: fn(&Path, Owner, &Bound) -> Result<String, String> = match words {
        ["key"] => set,
        ["key", "remove"] => remove,
        ["key", "status"] => status,
        _ => return None,
    };
    let done = place_of(settings, home, whose).and_then(|(data, bound)| run(&data, whose, &bound));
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
