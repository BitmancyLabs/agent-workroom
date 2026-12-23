//! Signing in to the page: the password and how it is stored (`password.rs`), the kept sign-ins, the limit on wrong
//! guesses and the first-time setup code (`sign_ins.rs`).
//!
//! It knows nothing of tasks, projects or the engine, nor of the web server's requests and answers. The server takes
//! what a browser sent out of the request (the token in its cookie, the password, the address it comes from), asks
//! [`SignIns`], and passes the answer on. A refusal is a status number of HTTP and the words for the person.
//!
//! What stays with the server (`crates/workroom/src/api/`): who needs no password at all (this user's own browser on
//! this machine), the cookie and its flags, which requests are use by a person, which requests are taken as the page's
//! own, what a browser that has not signed in may reach, and writing to the record.
//!
//! What it promises:
//! - The password is kept only as an Argon2id hash, and a sign-in only as the SHA-256 of its token, each in a file its
//!   owner alone may read.
//! - A changed or cleared password ends every sign-in at once. A sign-in also ends after a week without use, and 90
//!   days after it was made, however much it is used.
//! - No guess is checked past the limits, however many arrive together.
//!
//! What it does not do: tell one person from another. There is one password, and whoever has it is the person.
//!
//! # Where it differs from Latchwise's rules
//!
//! The sign-in is checked against the rules of [Latchwise](https://github.com/Ait0u5hi/latchwise)
//! (`crates/workroom/tests/sign_in_rules.rs`). Three things differ from what the rules say, and are known:
//! - A password has at least 12 characters ([`password::MIN_LEN`]). The rules say 15.
//! - Wrong guesses are limited for each address they come from, with a total for all addresses beside it
//!   ([`TRIES_PER_MINUTE`], [`TRIES_PER_HOUR_ALL`]). The rules count them for the whole app.
//! - A POST with `Sec-Fetch-Site: none` is taken. This one is the server's (`admit` in
//!   `crates/workroom/src/api/mod.rs`), named here so that all three stand in one place.

pub mod password;
mod sign_ins;

pub use sign_ins::{
    address_key, SignIns, SESSION_KEEP_SECS, SESSION_SECS, TRIES_PER_HOUR_ALL, TRIES_PER_MINUTE,
};

#[cfg(test)]
mod tests;
