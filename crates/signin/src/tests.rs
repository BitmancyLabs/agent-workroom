//! The sign-ins by themselves, with no server: tokens in, answers out. What a browser sends and gets is tested where
//! the server is (`crates/workroom/src/api/tests.rs`, `tests/sign_in_rules.rs`, `tests/pages-sign-in.mjs`).

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use basics::random::random;
use ledger::hex::hex;
use testdir::TestDir;

use crate::password::{
    acceptable, file_for, fingerprint, forget_sessions, hash, sessions_file_for,
};
use crate::*;

const DAY: i64 = 24 * 3600;
const T0: i64 = 1_000_000;
const HERE: &str = "192.0.2.1";

/// A password no one wrote down, made when the test runs: 32 letters and digits. No password stands in the source, not
/// even a test's, so that a scan of it for passwords stays silent until there is a real one to find.
pub(crate) fn made_up() -> String {
    hex(&random::<16>().unwrap())
}

/// The page's password in these tests.
fn right() -> &'static str {
    static RIGHT: OnceLock<String> = OnceLock::new();
    RIGHT.get_or_init(made_up)
}

/// A settings file's place in a folder of the test's own, and the folder.
fn settings(name: &str) -> (TestDir, PathBuf) {
    let dir = TestDir::new("signin", name);
    let file = dir.join("config.toml");
    (dir, file)
}

fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.unwrap().as_secs() as i64
}

fn status(answer: Result<String, (u16, String)>) -> u16 {
    answer.map_or_else(|(status, _)| status, |_| 200)
}

#[test]
fn a_token_holds_until_it_ends_and_no_other_token_does() {
    let s = SignIns::new(None);
    let set = hash(right()).unwrap();
    assert_eq!(status(s.sign_in(&made_up(), &set, HERE, T0)), 401);
    let one = s.sign_in(right(), &set, HERE, T0).unwrap();
    let two = s.sign_in(right(), &set, HERE, T0).unwrap();
    assert_ne!(one, two, "a new token at each sign-in");
    assert!(s.holds(&one, &set, T0) && s.holds(&two, &set, T0));
    assert!(!s.holds("", &set, T0));
    assert!(!s.holds(&"0".repeat(64), &set, T0));
    assert!(
        !s.holds(&hex(&fingerprint(&one)), &set, T0),
        "what the file holds is no token"
    );
    assert!(
        !s.holds(&one, &hash(right()).unwrap(), T0),
        "a password set again, even the same one, ends it"
    );
    s.sign_out(&one);
    assert!(!s.holds(&one, &set, T0));
    assert!(s.holds(&two, &set, T0), "the other browser stays signed in");
}

#[test]
fn use_moves_the_end_but_never_past_90_days_and_brings_nothing_back() {
    let s = SignIns::new(None);
    let set = hash(right()).unwrap();
    let token = s.sign_in(right(), &set, HERE, T0).unwrap();
    for day in (6..90).step_by(6) {
        assert!(s.used(&token, T0 + day * DAY), "day {day}");
    }
    assert!(s.holds(&token, &set, T0 + 90 * DAY - 1));
    assert!(!s.holds(&token, &set, T0 + 90 * DAY));
    assert!(!s.used(&token, T0 + 90 * DAY), "ended");
    assert!(!s.used("made up", T0));
}

/// The files of a Workroom that ran before this crate was there must read the same after, and the other way round: the
/// names, the words of a line and their order, and who may read them.
#[test]
fn the_files_on_disk_are_as_they_always_were() {
    let (dir, settings) = settings("files");
    let at = now();
    let s = SignIns::new(Some(settings.clone()));
    let code = s.open_setup().unwrap();
    let token = s.set_up(&code, right(), HERE, at, || Ok(())).unwrap();
    let set = s.password_hash().unwrap();
    let kept = dir.join("page-sessions");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    assert_eq!(read("page-password"), format!("{set}\n"));
    let (key, under) = (hex(&fingerprint(&token)), hex(&fingerprint(&set)));
    assert_eq!(
        read("page-sessions"),
        format!("{key} {} {under} {at}\n", at + 7 * DAY)
    );
    let own = Some(settings.as_path());
    for file in [file_for(own), sessions_file_for(own)] {
        let about = std::fs::metadata(file.unwrap()).unwrap();
        assert_eq!(about.permissions().mode() & 0o777, 0o600);
    }
    // A sign-in kept before, and one in the older form with no time it was made, beside a line that does not read.
    let (new, old) = ("ab".repeat(32), "cd".repeat(32));
    let (new_key, old_key) = (hex(&fingerprint(&new)), hex(&fingerprint(&old)));
    let end = at + DAY;
    let lines = format!("{new_key} {end} {under} {at}\nnot a line\n{old_key} {end} {under}\n");
    std::fs::write(&kept, lines).unwrap();
    let s = SignIns::new(Some(settings.clone()));
    assert!(s.holds(&new, &set, at) && s.holds(&old, &set, at));
    assert!(!s.holds(&new, &set, end) && !s.holds(&old, &set, end));
    assert!(!s.holds(&token, &set, at), "no longer in the file");

    forget_sessions(Some(&settings));
    assert!(!kept.exists());
}

#[test]
fn one_address_has_so_many_tries_a_minute_and_an_hour_and_all_together_so_many() {
    let set = hash(right()).unwrap();
    let s = SignIns::new(None);
    for _ in 0..TRIES_PER_MINUTE {
        assert_eq!(status(s.sign_in(&made_up(), &set, HERE, T0)), 401);
    }
    assert_eq!(status(s.sign_in(right(), &set, HERE, T0 + 59)), 429);
    assert_eq!(status(s.sign_in(right(), &set, "192.0.2.2", T0)), 200);
    assert_eq!(status(s.sign_in(right(), &set, HERE, T0 + 60)), 200);

    // 30 in an hour, never more than one in a minute.
    let s = SignIns::new(None);
    for i in 0..30 {
        assert_eq!(status(s.sign_in(&made_up(), &set, HERE, T0 + i * 60)), 401);
    }
    assert_eq!(status(s.sign_in(right(), &set, HERE, T0 + 30 * 60)), 429);
    assert_eq!(status(s.sign_in(right(), &set, HERE, T0 + 3600)), 200);

    // From everywhere together: also an address that never guessed wrong.
    let s = SignIns::new(None);
    for i in 0..TRIES_PER_HOUR_ALL {
        s.guessed_wrong(&format!("guesser-{i}"), T0);
    }
    assert_eq!(status(s.sign_in(right(), &set, HERE, T0 + 1)), 429);
}

#[test]
fn addresses_are_counted_by_the_network_they_come_from() {
    let key = |ip: &str| address_key(ip.parse().unwrap());
    assert_eq!(key("192.0.2.9"), "192.0.2.9");
    assert_eq!(key("::ffff:192.0.2.9"), "192.0.2.9");
    assert_eq!(key("2001:db8:1:2::1"), key("2001:db8:1:2:ffff::9"));
    assert_ne!(key("2001:db8:1:2::1"), key("2001:db8:1:3::1"));

    let s = SignIns::new(None);
    let set = hash(right()).unwrap();
    for i in 0..TRIES_PER_MINUTE {
        let from = format!("2001:db8:1:2::{i}");
        assert_eq!(status(s.sign_in(&made_up(), &set, &from, T0)), 401);
    }
    assert_eq!(
        status(s.sign_in(right(), &set, "2001:db8:1:2::77", T0)),
        429
    );
    assert_eq!(status(s.sign_in(right(), &set, "2001:db8:1:3::1", T0)), 200);
}

#[test]
fn the_setup_code_chooses_one_password_once() {
    let (_dir, settings) = settings("setup");
    let s = SignIns::new(Some(settings));
    let ok = || Ok(());
    assert!(!s.in_setup());
    assert_eq!(status(s.set_up("", right(), HERE, T0, ok)), 403);
    let first = s.open_setup().unwrap();
    let code = s.open_setup().unwrap();
    assert!(s.in_setup());
    assert_eq!(
        status(s.set_up(&first, right(), HERE, T0, ok)),
        403,
        "an earlier code gives way to the newer"
    );
    assert_eq!(status(s.set_up(&code, &made_up()[..11], HERE, T0, ok)), 400);
    let full = || Err("disk full".to_string());
    assert_eq!(status(s.set_up(&code, right(), HERE, T0, full)), 500);
    assert!(s.password_hash().is_none(), "not recorded, so not kept");
    let token = s.set_up(&code, right(), HERE, T0, ok).unwrap();
    assert!(s.holds(&token, &s.password_hash().unwrap(), T0));
    assert!(!s.in_setup());
    assert_eq!(status(s.set_up(&code, right(), HERE, T0, ok)), 409);
}

/// The two of the three known differences from Latchwise's rules that are this crate's (see its top): whoever changes
/// one changes the words there too.
#[test]
fn the_known_differences_are_as_the_crate_says() {
    assert!(acceptable(&"x".repeat(11)).is_err());
    assert!(acceptable(&"x".repeat(12)).is_ok());
    assert_eq!((TRIES_PER_MINUTE, TRIES_PER_HOUR_ALL), (5, 300));
}
