//! What of the settings folder is never in a backup, because whoever holds it could be the page or sign in as the
//! person: the local authority's folder (`https/`), the page's password, whose it is and its kept sign-ins, and what the settings
//! point to (the key of a certificate of the person's own, the agents' sign-in files and the accounts' login
//! folders), wherever in the folder they are. Beside these known places, a file that is a private key or a sign-in by
//! its name or by what it holds is one too: an old key kept beside the new one, a half-written file a stop left.

use std::path::{Path, PathBuf};

use agent::kinds::AgentKind;

use crate::settings::Settings;

/// What is never copied from one settings folder.
pub struct Secrets {
    /// The settings file, which is always copied: it holds no secret (`crates/settings`).
    file: PathBuf,
    /// Files and folders, by their real paths.
    places: Vec<PathBuf>,
}

/// The names beside the settings file that are never in a backup.
pub fn beside(file: &Path) -> Vec<PathBuf> {
    [
        crate::https::folder_for(Some(file)),
        crate::password::file_for(Some(file)),
        crate::password::sessions_file_for(Some(file)),
        signin::account::file_for(Some(file)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A path as the settings say it, `~/` being the person's home folder.
fn said(text: &str, user_home: Option<&Path>) -> PathBuf {
    match (text.strip_prefix("~/"), user_home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(text),
    }
}

/// The files and folders with a secret that the settings point to, and the sign-in files the agent programs use when
/// the settings name none (the settings folder may be the home folder itself).
fn pointed_to(settings: &Settings, user_home: Option<&Path>) -> Vec<PathBuf> {
    let mut texts: Vec<String> = ["https.key", "agent.login_file"]
        .iter()
        .filter_map(|key| settings.get(key).map(|(v, _)| v))
        .collect();
    // The file's value too: the environment may win now, and the file's still names a secret.
    texts.extend(settings.file_value("https.key"));
    texts.extend(settings.file_value("agent.login_file"));
    for dir in settings.project_dirs() {
        texts.extend(settings.project_value(&dir, "agent.login_file"));
    }
    let accounts = settings
        .account_ids()
        .into_iter()
        .filter_map(|id| settings.account_text(&id));
    let mut out = Vec::new();
    for account in accounts {
        if !account.login_dir.is_empty() {
            let dir = said(&account.login_dir, user_home);
            // The file by itself as well, for a login folder that holds the settings folder.
            out.extend(
                AgentKind::ALL
                    .iter()
                    .filter_map(|k| k.login_dir_file())
                    .map(|(_, f)| dir.join(f)),
            );
            out.push(dir);
        }
        texts.push(account.login_file);
    }
    out.extend(
        texts
            .iter()
            .map(|t| t.trim())
            .filter(|t| !t.is_empty() && *t != "none")
            .map(|t| said(t, user_home)),
    );
    if let Some(home) = user_home {
        out.extend(
            AgentKind::ALL
                .iter()
                .filter_map(|k| k.sign_in())
                .map(|f| home.join(f)),
        );
    }
    out
}

/// The real paths of a place: where it is, and where it leads when it is a link.
fn real(place: &Path) -> Vec<PathBuf> {
    let at = std::path::absolute(place).unwrap_or_else(|_| place.to_path_buf());
    let itself = at
        .parent()
        .zip(at.file_name())
        .and_then(|(dir, name)| Some(std::fs::canonicalize(dir).ok()?.join(name)));
    itself
        .into_iter()
        .chain(std::fs::canonicalize(&at).ok())
        .collect()
}

impl Secrets {
    /// Those of the settings file `file`, in a folder named by its real path. `settings` is what the file says, none
    /// when it cannot be read.
    pub fn of(file: &Path, settings: Option<&Settings>, user_home: Option<&Path>) -> Secrets {
        let dir = file.parent().unwrap_or(file);
        let mut places = beside(file);
        if let Some(s) = settings {
            places.extend(pointed_to(s, user_home));
        }
        Secrets {
            file: file.to_path_buf(),
            places: places
                .iter()
                .flat_map(|p| real(p))
                // A place that holds the whole settings folder (a link to it) would leave all of it out.
                .filter(|p| !dir.starts_with(p))
                .collect(),
        }
    }

    /// Is this file or folder one that is never copied, by where it is or by its name?
    pub fn is_at(&self, path: &Path, folder: bool) -> bool {
        if path == self.file {
            return false;
        }
        let here = |p: &Path| self.places.iter().any(|s| p.starts_with(s));
        if here(path) {
            return true;
        }
        if folder {
            return false;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if secret_name(&name) {
            return true;
        }
        // What `fsutil::write_atomic` was writing when a stop came: `.NAME.PID.new`.
        half_written(&name).is_some_and(|of| secret_name(of) || here(&path.with_file_name(of)))
    }

    /// Does this file hold a private key or the page's password? One that cannot be read holds none: it cannot be
    /// copied either.
    pub fn is_in(&self, path: &Path) -> bool {
        path != self.file && std::fs::read(path).is_ok_and(|bytes| holds_secret(&bytes))
    }
}

fn secret_name(name: &str) -> bool {
    let plain = name.trim_start_matches('.');
    crate::folders::secret_name(name)
        || crate::folders::secret_name(plain)
        || [
            "page-password",
            "page-account",
            "page-sessions",
            "auth.json",
        ]
        .contains(&plain)
}

fn half_written(name: &str) -> Option<&str> {
    let (of, pid) = name
        .strip_prefix('.')?
        .strip_suffix(".new")?
        .rsplit_once('.')?;
    (!pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit())).then_some(of)
}

/// A private key as PEM or PGP text writes it (a line that begins one), or a password's hash as `password.rs` keeps it.
fn holds_secret(bytes: &[u8]) -> bool {
    bytes.trim_ascii_start().starts_with(b"$argon2")
        || bytes.split(|b| matches!(b, b'\n' | b'\r')).any(|line| {
            let line = line.trim_ascii_start();
            line.starts_with(b"-----BEGIN ")
                && line[..line.len().min(80)]
                    .windows(11)
                    .any(|w| w == b"PRIVATE KEY")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_key_is_known_by_what_it_holds_and_words_about_one_are_not() {
        // The headers are joined here, so that no line of this file looks like a key to a check that reads it.
        let header = |of: &str| format!("{0}BEGIN {of}{0}", "-----");
        let key = header("PRIVATE KEY");
        for held in [
            format!("{key}\nx\n"),
            format!("a chain first\n  {}\r\nx\n", header("RSA PRIVATE KEY")),
            "$argon2id$v=19$x".to_string(),
        ] {
            assert!(holds_secret(held.as_bytes()), "{held}");
        }
        for words in [
            "never print a PRIVATE KEY".to_string(),
            format!("a key's file starts with {key}"),
            format!("{}\nx\n", header("CERTIFICATE")),
            String::new(),
        ] {
            assert!(!holds_secret(words.as_bytes()), "{words}");
        }
    }

    #[test]
    fn a_half_written_file_is_known_by_the_file_it_was_to_be() {
        assert_eq!(half_written(".pw.123.new"), Some("pw"));
        assert_eq!(half_written("pw.123.new"), None);
        assert_eq!(half_written(".notes.md.new"), None);
    }
}
