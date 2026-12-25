//! Signing in to the page: the password and how it is stored (`password.rs`), whose it is (`account.rs`), the kept
//! sign-ins, the limit on wrong guesses and the first-time setup code (`sign_ins.rs`), what a person does with
//! their own (sees them, ends them, changes the password: `sign_ins/own.rs`), the backup code for a forgotten password
//! (`sign_ins/backup_code.rs`), and what kind of device a sign-in was made on (`device.rs`).
//!
//! It knows nothing of tasks, projects or the engine, nor of the web server's requests and answers. The server takes
//! what a browser sent out of the request (the token in its cookie, the password, the address it comes from), asks
//! [`SignIns`], and passes the answer on. A refusal is a status number of HTTP and the words for the person.
//!
//! What stays with the server (`crates/workroom/src/api/`): who needs no password at all (this user's own browser on
//! this machine), the cookie and its flags, which requests are use by a person, which requests are taken as the page's
//! own, what a browser that has not signed in may reach, whether a person was removed, and writing to the record.
//!
//! What it promises:
//! - The password is kept only as an Argon2id hash, and a sign-in only as the SHA-256 of its token, each in a file its
//!   owner alone may read.
//! - A changed or cleared password ends every sign-in at once. A sign-in also ends after a week without use, and 90
//!   days after it was made, however much it is used.
//! - No guess is checked past the limits, however many arrive together. The password of now, asked for at a change of it,
//!   is a guess like any other, and so is a backup code: the same limits, the same count.
//! - The password is changed only by who knows the one of now or has its backup code. Of two changes at once one wins, also
//!   when the other is made in the terminal. A new one that cannot be saved, or whose step cannot be written to the record,
//!   changes nothing, and the backup code still holds. Who has forgotten the password and has no code chooses a new one in
//!   the terminal.
//! - The backup code is made and deleted only by who knows the password. It is kept as a one-way hash, holds for that password
//!   and that person alone, and works once. Any new password ends it: one chosen through [`SignIns`] brings a new code to who
//!   had one, and one set in the terminal brings none. A wrong one is told nothing of whether there is one. A file that is
//!   damaged or cannot be read is no code.
//! - A person sees and ends their own sign-ins alone. In what they are shown, one is named by something that signs nobody in
//!   and is not what the file keeps.
//! - A password or an account whose file is there but damaged or unreadable lets nobody in, and says why.
//! - A sign-in is a person's: the account's ([`Account`]). There is one account, and no way to add another. An account
//!   keeps the id it has. Of a person this crate knows the id alone, as plain text.
//!
//! # Where it differs from Latchwise's rules
//!
//! The sign-in is checked against the rules of [Latchwise](https://github.com/Ait0u5hi/latchwise)
//! (`crates/workroom/tests/sign_in_rules.rs`). What differs from them, and is known; docs/remote.md has the same list. Those of
//! the server are named here too, so that all stand in one place:
//! - Wrong guesses are limited for each address they come from, with a total for all addresses beside it
//!   ([`TRIES_PER_MINUTE`], [`TRIES_PER_HOUR_ALL`]). The rules count them for the whole app (SI-7).
//! - A password is taken as it was typed. The rules bring it to one Unicode form first, NFKC (SI-5); a Workroom from
//!   before that would then refuse the same password.
//! - A signed-in person's request may carry 12 MB, because people attach files. The rules say 2 MB (SI-12; the server's).
//! - A POST with `Sec-Fetch-Site: none` is taken, and so is one from the page's own address over plain HTTP when the page
//!   is served over HTTPS. The rules refuse both (SI-12; the server's: `admit` in `crates/workroom/src/api/mod.rs`).
//! - A wrong password, setup code or backup code is not written to the record. The rules want failures there too (SI-22; the
//!   server's).
//! - There is one backup code at a time. The rules speak of several (SI-19); using one means choosing a new password, which
//!   replaces the code anyway.
//! - Left out for now: roles (SI-21), and deleting an account or exporting a person's data from the page (SI-23). A person
//!   marked as removed is let in no more, and their sign-ins end.

pub mod account;
mod device;
pub mod password;
mod sign_ins;

pub use account::Account;
pub use device::Device;
pub use sign_ins::{
    address_key, backup_code, Asks, Change, Changed, Right, Shown, SignIns, Step,
    SESSION_KEEP_SECS, SESSION_SECS, TRIES_PER_HOUR_ALL, TRIES_PER_MINUTE,
};

/// The names of all files this crate keeps, each beside the settings file. What must hide them (a backup, say) goes by this
/// list, and a test holds that there are no others.
pub const FILES: [&str; 4] = [
    "page-password",
    "page-account",
    "page-sessions",
    "page-backup-code",
];

#[cfg(test)]
mod tests;
