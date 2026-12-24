//! The sign-ins by themselves, with no server: tokens in, answers out. What a browser sends and gets is tested where
//! the server is (`crates/workroom/src/api/tests.rs`, `tests/sign_in_rules.rs`, `tests/pages-sign-in.mjs`).

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::OnceLock;

use basics::random::random;
use ledger::hex::hex;
use testdir::TestDir;

use crate::account::file_for as account_file;
use crate::password::{
    acceptable, file_for, fingerprint, forget_sessions, hash, sessions_file_for,
};
use crate::*;

const DAY: i64 = 24 * 3600;
const T0: i64 = 1_000_000;
const HERE: &str = "192.0.2.1";

/// A password no one wrote down, made when the test runs: 32 letters and digits. None stands in this
/// crate's source, not even a test's, so what a scan of it for passwords finds is worth a look.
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

fn status<T>(answer: Result<T, (u16, String)>) -> u16 {
    answer.map_or_else(|(status, _)| status, |_| 200)
}

const ADA: &str = "01a2a1f4-ae5c-72f2-a6ba-e0a35bf11ee4";

/// Ada's account, with the page's password in these tests.
fn adas() -> Account {
    Account {
        person: ADA.into(),
        hash: hash(right()).unwrap(),
    }
}

fn chrome() -> Device {
    Device::of("Mozilla/5.0 (Windows NT 10.0) Chrome/140.0.0.0 Safari/537.36")
}

/// A sign-in as the server makes one: the password checked, and begun when it was right.
trait InOneStep {
    fn sign_in(&self, given: &str, to: &Account, from: &str, at: i64) -> Answer;
}

type Answer = Result<String, (u16, String)>;

impl InOneStep for SignIns {
    fn sign_in(&self, given: &str, to: &Account, from: &str, at: i64) -> Answer {
        self.begin(self.check(given, to, from, at)?, chrome(), at)
    }
}

#[test]
fn a_token_holds_until_it_ends_and_no_other_token_does() {
    let s = SignIns::new(None);
    let set = adas();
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
        !s.holds(&one, &adas(), T0),
        "a password set again, even the same one, ends it"
    );
    let bens = Account {
        person: "ben".into(),
        hash: set.hash.clone(),
    };
    assert!(!s.holds(&one, &bens, T0), "it is Ada's");
    s.sign_out(&one);
    assert!(!s.holds(&one, &set, T0));
    assert!(s.holds(&two, &set, T0), "the other browser stays signed in");
}

#[test]
fn use_moves_the_end_but_never_past_90_days_and_brings_nothing_back() {
    let s = SignIns::new(None);
    let set = adas();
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
    s.belongs_to(ADA);
    assert!(
        !dir.join("page-account").exists(),
        "no password, no account"
    );
    let code = s.open_setup().unwrap();
    let chosen = s.set_up(&code, right(), HERE, at, || Ok(())).unwrap();
    let token = s.begin(chosen, chrome(), at).unwrap();
    let set = s.account().unwrap().unwrap();
    assert_eq!(set.person, ADA);
    let kept = dir.join("page-sessions");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
    assert_eq!(read("page-password"), format!("{}\n", set.hash));
    assert_eq!(
        read("page-account"),
        format!("{ADA} {}\n", hex(&fingerprint(ADA)))
    );
    let (key, under) = (hex(&fingerprint(&token)), hex(&fingerprint(&set.hash)));
    assert_eq!(
        read("page-sessions"),
        format!(
            "{key} {} {under} {at} {ADA} {at} Chrome on Windows\n",
            at + 7 * DAY
        )
    );
    let own = Some(settings.as_path());
    for file in [file_for(own), sessions_file_for(own), account_file(own)] {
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
    // They count as the one person's, and are written down as theirs at their next use.
    s.belongs_to(ADA);
    assert!(s.holds(&new, &set, at) && s.used(&new, at) && s.used(&old, at));
    let lines = read("page-sessions");
    assert_eq!(lines.lines().count(), 2, "{lines}");
    for line in lines.lines() {
        assert!(line.ends_with(&format!(" {ADA} {at}")), "{line}");
    }

    forget_sessions(Some(&settings));
    assert!(!kept.exists());
    assert_eq!(read("page-account").split(' ').next(), Some(ADA));
}

/// How a Workroom from before accounts reads the two files it knows, copied from its source (`password.rs` and
/// `sign_ins.rs` before `account.rs` was there) and never to be changed: does this password open it, and does this token?
fn an_older_workroom_lets_in(dir: &std::path::Path, given: &str, token: &str) -> (bool, bool) {
    let text = std::fs::read_to_string(dir.join("page-password")).unwrap();
    let stored = text.trim().to_string();
    let lines = std::fs::read_to_string(dir.join("page-sessions")).unwrap_or_default();
    let holds = lines.lines().any(|line| {
        let mut words = line.split_whitespace();
        let mut read = || -> Option<bool> {
            let key = words.next()?;
            let expires: i64 = words.next()?.parse().ok()?;
            let under = words.next()?;
            if let Some(word) = words.next() {
                word.parse::<i64>().ok()?;
            }
            Some(
                key == hex(&fingerprint(token))
                    && expires > now()
                    && under == hex(&fingerprint(&stored)),
            )
        };
        read() == Some(true)
    });
    (crate::password::verify(given, &stored), holds)
}

#[test]
fn a_password_from_before_accounts_becomes_the_one_persons_and_an_older_workroom_still_opens() {
    let (dir, settings) = settings("before");
    let at = now();
    // As an older Workroom left them: a password of 12 characters, which was enough, and a browser signed in with it.
    let short = &right()[..12];
    let set = hash(short).unwrap();
    std::fs::write(dir.join("page-password"), format!("{set}\n")).unwrap();
    let before = made_up();
    let (key, under) = (hex(&fingerprint(&before)), hex(&fingerprint(&set)));
    let line = format!("{key} {} {under} {at}\n", at + 7 * DAY);
    std::fs::write(dir.join("page-sessions"), line).unwrap();

    let s = SignIns::new(Some(settings.clone()));
    s.belongs_to(ADA);
    let account = s.account().unwrap().unwrap();
    assert_eq!((account.person.as_str(), &account.hash), (ADA, &set));
    assert!(s.holds(&before, &account, at), "nobody is signed out");
    let token = s.sign_in(short, &account, HERE, at).unwrap();
    assert_eq!(status(s.sign_in(&made_up(), &account, HERE, at)), 401);

    // The older one again, with what this one wrote.
    for token in [&token, &before] {
        assert_eq!(an_older_workroom_lets_in(&dir, short, token), (true, true));
    }
    assert_eq!(
        an_older_workroom_lets_in(&dir, &made_up(), &made_up()),
        (false, false)
    );
    // It writes the lines it knows, with the words it knows, and this one goes on from there.
    let text = std::fs::read_to_string(dir.join("page-sessions")).unwrap();
    let four = |l: &str| l.split(' ').take(4).collect::<Vec<_>>().join(" ") + "\n";
    let text: String = text.lines().map(four).collect();
    std::fs::write(dir.join("page-sessions"), text).unwrap();
    let s = SignIns::new(Some(settings));
    s.belongs_to("somebody just made");
    let account = s.account().unwrap().unwrap();
    assert_eq!(account.person, ADA, "an account never gets another id");
    assert!(s.holds(&token, &account, at) && s.holds(&before, &account, at));
}

#[test]
fn with_a_file_missing_or_damaged_nobody_is_let_in_but_a_missing_account_is_the_one_persons() {
    let (dir, settings) = settings("damaged");
    let (password, whose) = (dir.join("page-password"), dir.join("page-account"));
    let at = now();
    let s = SignIns::new(Some(settings.clone()));
    s.belongs_to(ADA);
    let code = s.open_setup().unwrap();
    let ok = || Ok(());
    let chosen = s.set_up(&code, right(), HERE, at, ok).unwrap();
    s.begin(chosen, chrome(), at).unwrap();
    let (kept, named) = (
        std::fs::read(&password).unwrap(),
        std::fs::read(&whose).unwrap(),
    );

    // The account's file missing: the one person's, also at the next start, which writes it again.
    std::fs::remove_file(&whose).unwrap();
    assert_eq!(s.account().unwrap().unwrap().person, ADA);
    let next = SignIns::new(Some(settings.clone()));
    next.belongs_to(ADA);
    assert_eq!(std::fs::read(&whose).unwrap(), named);

    // The password's file missing: there is no account to sign in to, and whose it was stays known.
    std::fs::remove_file(&password).unwrap();
    assert!(s.account().unwrap().is_none());
    assert_eq!(s.person().unwrap(), ADA);
    std::fs::write(&password, &kept).unwrap();

    // Either one there but damaged, or not to be read (a folder in its place reads as no file does): nobody, with the
    // file named, and a setup code does not go around it.
    let code = s.open_setup().unwrap();
    for (file, whole, name) in [
        (&password, &kept, "page-password"),
        (&whose, &named, "page-account"),
    ] {
        for damaged in [
            &b""[..],
            b"\n",
            &whole[..whole.len() / 2],
            b"\xff\xfe",
            b"x y",
        ] {
            std::fs::write(file, damaged).unwrap();
            let why = s.account().err().unwrap();
            assert!(why.contains(name) && why.starts_with("nobody can sign in"));
            assert_eq!(status(s.set_up(&code, right(), HERE, at, ok)), 403);
            let next = SignIns::new(Some(settings.clone()));
            next.belongs_to("somebody just made");
            assert_eq!(std::fs::read(file).unwrap(), damaged, "it is left as it is");
        }
        std::fs::remove_file(file).unwrap();
        std::fs::create_dir(file).unwrap();
        assert!(s.account().is_err(), "{name}");
        std::fs::remove_dir(file).unwrap();
        std::fs::write(file, whole).unwrap();
        assert!(s.account().unwrap().is_some());
    }
}

#[test]
fn an_account_that_names_somebody_is_never_written_over() {
    let (dir, settings) = settings("named");
    let whose = dir.join("page-account");
    let own = Some(settings.as_path());
    crate::account::name(own, ADA).unwrap();
    let named = std::fs::read(&whose).unwrap();
    crate::account::name(own, "ben").unwrap();
    assert_eq!(std::fs::read(&whose).unwrap(), named, "Ada's stays Ada's");
    std::fs::write(&whose, "damaged").unwrap();
    assert!(crate::account::name(own, "ben").is_err());
    assert_eq!(std::fs::read(&whose).unwrap(), b"damaged");
}

/// Another data folder's Workroom, started with the same settings, wrote its own person down. What was signed in before
/// there were accounts is not made theirs, so that it goes on once the file is deleted.
#[test]
fn a_sign_in_from_before_is_not_given_to_somebody_elses_account() {
    let (dir, settings) = settings("anothers");
    let at = now();
    let set = hash(right()).unwrap();
    std::fs::write(dir.join("page-password"), &set).unwrap();
    let before = made_up();
    let (key, under) = (hex(&fingerprint(&before)), hex(&fingerprint(&set)));
    let line = format!("{key} {} {under} {at}\n", at + 7 * DAY);
    std::fs::write(dir.join("page-sessions"), line).unwrap();
    crate::account::name(Some(&settings), "ben").unwrap();
    let s = SignIns::new(Some(settings));
    s.belongs_to(ADA);
    assert_eq!(s.person().unwrap(), "ben", "the file is left as it is");
    std::fs::remove_file(dir.join("page-account")).unwrap();
    let account = s.account().unwrap().unwrap();
    assert_eq!(account.person, ADA);
    assert!(s.holds(&before, &account, at));
    // And the next sign-in writes down whose it is.
    s.sign_in(right(), &account, HERE, at).unwrap();
    let named = crate::account::named(Some(&dir.join("config.toml")));
    assert_eq!(named, Ok(Some(ADA.to_string())));
}

#[test]
fn a_person_who_was_removed_has_no_sign_in_left() {
    let (dir, settings) = settings("removed");
    let (s, set) = (SignIns::new(Some(settings.clone())), adas());
    let at = now();
    let token = s.sign_in(right(), &set, HERE, at).unwrap();
    s.end_all("ben");
    assert!(s.holds(&token, &set, at), "another's go on");
    s.end_all(ADA);
    assert!(!s.holds(&token, &set, at));
    let kept = std::fs::read_to_string(dir.join("page-sessions")).unwrap();
    assert_eq!(kept, "", "nor in the file");
}

#[test]
fn a_sign_in_says_when_it_was_last_used_also_in_its_last_week() {
    let (dir, settings) = settings("last-used");
    let (s, set) = (SignIns::new(Some(settings)), adas());
    let token = s.sign_in(right(), &set, HERE, T0).unwrap();
    for day in (6..90).step_by(6) {
        assert!(s.used(&token, T0 + day * DAY));
        let line = std::fs::read_to_string(dir.join("page-sessions")).unwrap();
        let words: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(
            (words[3], words[5]),
            (
                T0.to_string().as_str(),
                (T0 + day * DAY).to_string().as_str()
            )
        );
    }
}

#[test]
fn one_sign_in_too_many_ends_the_one_not_used_for_the_longest_time() {
    let (s, set) = (SignIns::new(None), adas());
    let begin = |at: i64| {
        let right = Right {
            person: ADA.into(),
            under: fingerprint(&set.hash),
        };
        s.begin(right, chrome(), at).unwrap()
    };
    let first = begin(T0);
    let second = begin(T0 + 1);
    for n in 2..crate::sign_ins::SESSIONS_MOST {
        begin(T0 + n as i64);
    }
    s.used(&first, T0 + 1000);
    assert!(s.holds(&second, &set, T0 + 1000));
    let last = begin(T0 + 1001);
    assert!(!s.holds(&second, &set, T0 + 1001));
    assert!(s.holds(&first, &set, T0 + 1001) && s.holds(&last, &set, T0 + 1001));
}

#[test]
fn one_address_has_so_many_tries_a_minute_and_an_hour_and_all_together_so_many() {
    let set = adas();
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
    let set = adas();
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
    s.belongs_to(ADA);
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
    assert_eq!(status(s.set_up(&code, &made_up()[..14], HERE, T0, ok)), 400);
    let full = || Err((500, "disk full".to_string()));
    assert_eq!(status(s.set_up(&code, right(), HERE, T0, full)), 500);
    assert!(s.account().unwrap().is_none(), "not recorded, so not kept");
    let chosen = s.set_up(&code, right(), HERE, T0, ok).unwrap();
    let token = s.begin(chosen, chrome(), T0).unwrap();
    assert!(s.holds(&token, &s.account().unwrap().unwrap(), T0));
    assert!(!s.in_setup());
    assert_eq!(status(s.set_up(&code, right(), HERE, T0, ok)), 409);
}

/// Where this crate keeps Latchwise's rules and where it is known to differ (see its top): whoever changes one changes the
/// words there and in the README too.
#[test]
fn the_rules_and_the_known_differences_are_as_the_crate_says() {
    let long = made_up();
    assert!(acceptable(&long[..14]).is_err());
    assert!(acceptable(&long[..15]).is_ok());
    // Characters are counted, not bytes, and none has to be of a certain kind (SI-5).
    assert!(acceptable(&"ü".repeat(14)).is_err());
    assert!(acceptable(&format!("{long} {long} Ü")).is_ok());
    // Taken as it was typed: the same letter written in two ways is two passwords.
    let set = hash(&format!("{long}\u{fc}")).unwrap();
    assert!(!crate::password::verify(&format!("{long}u\u{308}"), &set));
    assert_eq!((TRIES_PER_MINUTE, TRIES_PER_HOUR_ALL), (5, 300));
}

/// The README names the same differences, by the numbers of the rules.
#[test]
fn the_readme_and_the_crate_name_the_same_differences() {
    let rules = |text: &str| {
        let mut found: Vec<String> = text
            .split("SI-")
            .skip(1)
            .map(|t| t.chars().take_while(char::is_ascii_digit).collect())
            .collect();
        found.sort();
        found.dedup();
        found
    };
    let readme = include_str!("../../../README.md");
    let part = |text: &str, from: &str, to: &str| {
        let rest = text.split_once(from).expect(from).1;
        rest.split_once(to).expect(to).0.to_string()
    };
    let there = part(readme, "What differs from its rules", "**HTTPS, served");
    let here = part(include_str!("lib.rs"), "# Where it differs", "pub mod");
    assert_eq!(rules(&there), rules(&here));
    assert_eq!(rules(&here).len(), 7);
}
