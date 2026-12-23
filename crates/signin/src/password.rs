//! The page's password: what is taken as one, and how it is stored.
//!
//! The password is kept as an Argon2id hash in `page-password`, beside the settings file and with the same reach: it
//! is outside every agent's sandbox. The file holds nothing else and only its owner may read it.

use std::path::{Path, PathBuf};

use argon2::password_hash::{PasswordHasher, PasswordVerifier}; // leak-gate: allow argon2 trait import
use argon2::Argon2;
use basics::random::random;
use sha2::{Digest, Sha256};

/// The shortest password taken. The page may face a network, where a short one is guessed.
pub const MIN_LEN: usize = 12;

/// Where the password is kept for these settings: beside the settings file.
pub fn file_for(settings_file: Option<&Path>) -> Option<PathBuf> {
    settings_file
        .and_then(Path::parent)
        .map(|d| d.join("page-password"))
}

/// Where the page's sign-ins are kept for these settings: `page-sessions`, beside the password and with its reach,
/// so that a restart (an update, a deploy) does not sign every browser out ([`crate::SignIns`]). Each line is one
/// session: the SHA-256 of its token (never the token, so the file cannot be used to sign in), when it ends if it is not used
/// again, the fingerprint of the password hash it was made under, and when it was made. Only its owner may read it.
/// Setting or clearing the password removes it.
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

/// The stored hash, as read now. None when there is no password (no file, or an empty one).
pub fn stored(settings_file: Option<&Path>) -> Option<String> {
    let text = std::fs::read_to_string(file_for(settings_file)?).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Is a password set for these settings?
pub fn is_set(settings_file: Option<&Path>) -> bool {
    stored(settings_file).is_some()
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
fn save(path: &Path, hash: &str) -> Result<(), String> {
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
        assert!(!is_set(Some(&cfg)));
        let path = file_for(Some(&cfg)).unwrap();
        assert_eq!(path, dir.join("page-password"));
        let chosen = made_up();
        save(&path, &hash(&chosen).unwrap()).unwrap();
        assert!(is_set(Some(&cfg)));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(verify(&chosen, &stored(Some(&cfg)).unwrap()));
        std::fs::write(&path, "\n").unwrap();
        assert!(!is_set(Some(&cfg)), "an empty file is no password");
        let _ = std::fs::remove_dir_all(dir);
    }
}
