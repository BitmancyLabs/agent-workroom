//! The page's password: what is taken as one, and how it is stored.
//!
//! The password is kept as an Argon2id hash in `page-password`, beside the settings file and with the same reach: it
//! is outside every agent's sandbox. The file holds nothing else and only its owner may read it.

use std::path::{Path, PathBuf};

use argon2::password_hash::phc::PasswordHash; // leak-gate: allow argon2 type import
use argon2::password_hash::{PasswordHasher, PasswordVerifier}; // leak-gate: allow argon2 trait import
use argon2::Argon2;
use basics::random::random;
use sha2::{Digest, Sha256};

/// The shortest new password taken (Latchwise's SI-5). The page may face a network, where a short one is guessed. One
/// chosen when 12 were enough still signs in, until it is changed.
pub const MIN_LEN: usize = 15;

/// Where the password is kept for these settings: beside the settings file.
pub fn file_for(settings_file: Option<&Path>) -> Option<PathBuf> {
    settings_file
        .and_then(Path::parent)
        .map(|d| d.join("page-password"))
}

/// Where the page's sign-ins are kept for these settings: `page-sessions`, beside the password and with its reach,
/// so that a restart (an update, a deploy) does not sign every browser out ([`crate::SignIns`]). Each line is one
/// session: the SHA-256 of its token (never the token, so the file cannot be used to sign in), when it ends if it is not used
/// again, the fingerprint of the password hash it was made under, when it was made, whose it is (the person's id), when it
/// was last used, and what kind of device it was made on ([`crate::Device`]). Only its owner may read it.
/// Setting or clearing the password removes it. New words go at the end of a line: an older Workroom reads the ones it
/// knows and passes over the rest.
pub fn sessions_file_for(settings_file: Option<&Path>) -> Option<PathBuf> {
    settings_file
        .and_then(Path::parent)
        .map(|d| d.join("page-sessions"))
}

/// End every kept sign-in. They would not hold under a new password anyway; this leaves nothing of them behind.
pub fn forget_sessions(settings_file: Option<&Path>) {
    if let Some(f) = sessions_file_for(settings_file) {
        let _ = std::fs::remove_file(f);
    }
}

const DAMAGED: &str = "nobody can sign in: the file with the page password (page-password, beside the settings file) is \
     damaged or cannot be read. On the machine that runs Workroom, run `workroom password set`";

/// The stored hash, as read now. None when there is no password (no file); an error, in words for the person, when there
/// is a file that cannot be read or holds no hash as [`hash`] makes one.
pub fn stored(settings_file: Option<&Path>) -> Result<Option<String>, String> {
    let Some(file) = file_for(settings_file) else {
        return Ok(None);
    };
    match std::fs::read_to_string(file) {
        Ok(text) if whole(text.trim()) => Ok(Some(text.trim().to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(DAMAGED.into()),
    }
}

/// Is this a whole Argon2id hash, no weaker than OWASP's minimum (Latchwise's SI-6)? One below it matches nothing.
fn whole(text: &str) -> bool {
    let Ok(h) = PasswordHash::new(text) else {
        return false;
    };
    let at_least = |name: &str, least: u32| h.params.get_decimal(name).is_some_and(|n| n >= least);
    h.algorithm.as_str() == "argon2id"
        && at_least("m", 19_456)
        && at_least("t", 2)
        && at_least("p", 1)
        && h.salt.is_some_and(|s| s.len() >= 16)
        && h.hash.is_some_and(|out| out.len() >= 32)
}

/// A short fingerprint of a stored hash. A session remembers the one it was made under, so a changed or cleared
/// password ends every session at once.
pub fn fingerprint(hash: &str) -> [u8; 32] {
    Sha256::digest(hash.as_bytes()).into()
}

/// Hash a password for keeping: Argon2id with its recommended settings and a fresh salt.
pub fn hash(password: &str) -> Result<String, String> {
    let salt = random::<16>()?;
    Argon2::default()
        .hash_password_with_salt(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| format!("cannot hash the password: {e}"))
}

/// Does this password match the stored hash? A hash that cannot be read matches nothing.
pub fn verify(password: &str, stored: &str) -> bool {
    Argon2::default()
        .verify_password(password.as_bytes(), stored)
        .is_ok()
}

/// Is this password long enough, and one line?
pub fn acceptable(password: &str) -> Result<(), String> {
    if password.chars().count() < MIN_LEN {
        return Err(format!(
            "a page password needs at least {MIN_LEN} characters"
        ));
    }
    if password.chars().any(char::is_control) {
        return Err("a page password is one line of printable characters".into());
    }
    Ok(())
}

/// Held while the password is taken out or put in place, so that a change on the page and one in the terminal, which is
/// another program, go one after the other: a lock on the folder it is kept in. Let go when it is dropped. None where
/// there is no such folder yet, or its disk knows no locks: then nothing holds them apart, as before there was this.
#[must_use]
pub fn alone(settings_file: Option<&Path>) -> Option<std::fs::File> {
    let folder = std::fs::File::open(settings_file?.parent()?).ok()?;
    folder.lock().ok()?;
    Some(folder)
}

/// Check, hash and keep a new password for these settings, in place of any other. Returns the stored hash.
pub fn choose(settings_file: Option<&Path>, password: &str) -> Result<String, String> {
    acceptable(password)?;
    let path =
        file_for(settings_file).ok_or("no place for the password: set HOME or WORKROOM_CONFIG")?;
    let hashed = hash(password)?;
    save(&path, &hashed)?;
    Ok(hashed)
}

/// Write the hash in one step, readable by its owner alone.
pub(crate) fn save(path: &Path, hash: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    }
    basics::fsutil::write_atomic(
        path,
        format!("{hash}\n").as_bytes(),
        basics::fsutil::WriteOpts::PRIVATE,
    )
    .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::made_up;

    #[test]
    fn a_hash_matches_its_own_password_and_no_other() {
        let mut right = made_up();
        right.push('y'); // a letter is always in it, so its capitals are another password
        let near = format!("{}x", &right[..32]);
        let h = hash(&right).unwrap();
        assert!(h.starts_with("$argon2id$"), "{h}");
        assert!(verify(&right, &h));
        assert!(!verify(&near, &h));
        assert!(!verify(&right.to_uppercase(), &h));
        assert!(!verify(&right, "not a hash"));
        // a fresh salt each time
        assert_ne!(h, hash(&right).unwrap());
    }

    #[test]
    fn a_short_or_multi_line_password_is_refused() {
        let long = made_up();
        assert!(acceptable(&long[..MIN_LEN - 1]).is_err());
        assert!(acceptable(&long[..MIN_LEN]).is_ok());
        assert!(acceptable(&[&long[..MIN_LEN], &long].join("\n")).is_err());
    }

    #[test]
    fn the_password_is_kept_beside_the_settings_file_and_read_by_its_owner_alone() {
        let dir = std::env::temp_dir().join(format!("workroom-password-{}", std::process::id()));
        let cfg = dir.join("config.toml");
        assert_eq!(stored(Some(&cfg)), Ok(None));
        let path = file_for(Some(&cfg)).unwrap();
        assert_eq!(path, dir.join("page-password"));
        let chosen = made_up();
        save(&path, &hash(&chosen).unwrap()).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let kept = stored(Some(&cfg)).unwrap().unwrap();
        assert!(verify(&chosen, &kept));
        // Empty, cut short, not text, or weaker than what is made here in any one part: there, but nothing to sign in with.
        let part = |n: usize| kept.split('$').nth(n).unwrap();
        let (salt, out) = (part(4), part(5));
        let weaker = [
            ("$argon2id$", "$argon2i$"),
            ("m=19456", "m=19455"),
            ("t=2", "t=1"),
            ("p=1", "p=0"),
            (salt, &salt[..20]), // 15 bytes of its 16
            (out, &out[..40]),   // 30 bytes of its 32
        ]
        .map(|(is, less)| {
            let weaker = kept.replacen(is, less, 1);
            assert_ne!(weaker, kept, "{less}");
            assert!(PasswordHash::new(&weaker).is_ok(), "{less}: it reads"); // leak-gate: allow argon2 type, no secret
            weaker
        });
        let damaged = ["\n", &kept[..kept.len() - 9], "$argon2id$"];
        for damaged in damaged.into_iter().chain(weaker.iter().map(String::as_str)) {
            std::fs::write(&path, damaged).unwrap();
            let why = stored(Some(&cfg)).expect_err(damaged);
            assert!(why.contains("page-password"));
        }
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(stored(Some(&cfg)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(stored(Some(&cfg)), Ok(None), "no file, no password");
    }

    #[test]
    fn a_password_that_was_long_enough_before_still_matches() {
        let short = &made_up()[..12];
        assert!(acceptable(short).is_err());
        assert!(verify(short, &hash(short).unwrap()));
    }
}
