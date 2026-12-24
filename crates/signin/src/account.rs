//! Whose the page's password is: an account is a person's id and their password, nothing else.
//!
//! The password stays in its own file as it always was (`password.rs`), so a Workroom from before accounts opens with it
//! too. `page-account`, beside it and with its reach, says only whose it is: one line, the person's id and the SHA-256 of
//! that id. The second word is no secret: it tells a damaged file from a whole one, so that a damaged id is never taken
//! for a person. The id is plain text here: what a person is, the server knows.

use std::path::{Path, PathBuf};

use ledger::hex::hex;

use crate::password::fingerprint;

/// Who may sign in, and with what.
#[derive(Clone)]
pub struct Account {
    /// The person's id. Empty only while the server has not said yet who the one person is ([`crate::SignIns::belongs_to`]).
    pub person: String,
    /// The stored hash of their password.
    pub hash: String,
}

const DAMAGED: &str = "nobody can sign in: the file that says whose the page password is (page-account, beside the \
     settings file) is damaged or cannot be read. On the machine that runs Workroom, make it readable or put it back. If it \
     is lost, delete it: the password is then the one person's again";

/// Where it is kept for these settings: beside the settings file.
pub fn file_for(settings_file: Option<&Path>) -> Option<PathBuf> {
    settings_file
        .and_then(Path::parent)
        .map(|d| d.join("page-account"))
}

/// The id the file names, as read now. None when there is no file; an error, in words for the person, when there is one
/// that cannot be read or is damaged.
pub fn named(settings_file: Option<&Path>) -> Result<Option<String>, String> {
    let Some(file) = file_for(settings_file) else {
        return Ok(None);
    };
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(DAMAGED.into()),
    };
    match text.split_whitespace().collect::<Vec<_>>()[..] {
        [id, sum] if sum == hex(&fingerprint(id)) => Ok(Some(id.to_string())),
        _ => Err(DAMAGED.into()),
    }
}

/// Name `person` in the file, when there is none yet. One that is there stays as it is: an account never gets another id.
pub(crate) fn name(settings_file: Option<&Path>, person: &str) -> Result<(), String> {
    let Some(file) = file_for(settings_file) else {
        return Ok(());
    };
    if person.is_empty() || named(settings_file)?.is_some() {
        return Ok(());
    }
    basics::fsutil::write_atomic(
        &file,
        format!("{person} {}\n", hex(&fingerprint(person))).as_bytes(),
        basics::fsutil::WriteOpts::PRIVATE,
    )
    .map_err(|e| format!("cannot write {}: {e}", file.display()))
}
