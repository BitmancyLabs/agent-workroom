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

mod backup_code;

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

/// A wrong guess, of a setup code: it is counted with the wrong passwords, and is checked in no time.
fn guess_a_code(s: &SignIns, from: &str, at: i64) {
    if !s.in_setup() {
        s.open_setup().unwrap();
    }
    assert_eq!(status(s.set_up("guess", right(), from, at, || Ok(()))), 403);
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
        guess_a_code(&s, &format!("guesser-{i}"), T0);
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
/// words there and in docs/remote.md too.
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

/// The setup code is guessed no faster than a password, here too: the same count in a minute, and all addresses
/// together in an hour.
#[test]
fn the_setup_code_is_guessed_no_faster_than_a_password() {
    let (_dir, file) = settings("setup-guesses");
    let s = SignIns::new(Some(file));
    s.belongs_to(ADA);
    let code = s.open_setup().unwrap();
    let ask =
        |from: &str, at: i64, code: &str| status(s.set_up(code, right(), from, at, || Ok(())));
    for _ in 0..TRIES_PER_MINUTE {
        assert_eq!(ask(HERE, T0, "guess"), 403);
    }
    assert_eq!(
        ask(HERE, T0 + 59, &code),
        429,
        "a right code is not looked at"
    );
    assert!(s.in_setup(), "and the code is still waiting");
    assert_eq!(
        ask("192.0.2.2", T0, "guess"),
        403,
        "another address is not stopped by these guesses, its code is looked at"
    );
    assert_eq!(ask(HERE, T0 + 60, &code), 200);

    let (_dir, file) = settings("setup-guesses-all");
    let s = SignIns::new(Some(file));
    s.belongs_to(ADA);
    let code = s.open_setup().unwrap();
    for i in 0..TRIES_PER_HOUR_ALL {
        guess_a_code(&s, &format!("guesser-{i}"), T0);
    }
    let ask = |at: i64, code: &str| status(s.set_up(code, right(), HERE, at, || Ok(())));
    assert_eq!(ask(T0 + 3599, &code), 429);
    assert_eq!(ask(T0 + 3600, &code), 200);
}

/// Use is written down for the next start only once it moved a sign-in's end by an hour: before that, a restart
/// keeps the end as it was, never later.
#[test]
fn use_is_kept_for_the_next_start_once_it_moved_the_end_by_an_hour() {
    let (dir, s, set) = on_the_disk("kept-on-use");
    let at = now();
    let token = s.sign_in(right(), &set, HERE, at).unwrap();
    let start_again = || {
        let s = SignIns::new(Some(dir.join("config.toml")));
        s.belongs_to(ADA);
        s
    };
    assert!(s.used(&token, at + 3599));
    let again = start_again();
    assert!(
        again.holds(&token, &set, at + 7 * DAY - 1),
        "it was there before"
    );
    assert!(
        !again.holds(&token, &set, at + 7 * DAY),
        "use was not written down, so the end stands where it was"
    );

    assert!(s.used(&token, at + 3600), "now it is written down");
    let again = start_again();
    assert!(again.holds(&token, &set, at + 7 * DAY + 3599));
    assert!(!again.holds(&token, &set, at + 7 * DAY + 3600));
}

/// In the last week before the 90 days are over the end stands still, and the last use is still kept for the next
/// start once it moved by an hour.
#[test]
fn in_the_last_week_the_end_stands_still_and_the_last_use_is_kept_after_an_hour() {
    let (dir, s, set) = on_the_disk("last-week");
    let at = now();
    let token = s.sign_in(right(), &set, HERE, at - 84 * DAY).unwrap();
    for day in (6..=84).step_by(6) {
        assert!(
            s.used(&token, at - 84 * DAY + day as i64 * DAY),
            "day {day}"
        );
    }
    let start_again = || {
        let s = SignIns::new(Some(dir.join("config.toml")));
        s.belongs_to(ADA);
        s
    };
    let only_used = |s: &SignIns| {
        let shown = s.shown(AT_HOME, at).unwrap();
        assert_eq!(shown.len(), 1);
        shown[0].used
    };
    assert!(s.used(&token, at + 3599));
    assert_eq!(only_used(&start_again()), at, "use was not written down");

    assert!(s.used(&token, at + 3600));
    let s = start_again();
    assert_eq!(only_used(&s), at + 3600);
    assert!(s.holds(&token, &set, at + 6 * DAY - 1));
    assert!(!s.holds(&token, &set, at + 6 * DAY), "90 days are over");
}

/// A sign-in that ends at this very second is over: one begun when another ends leaves the ended one out of the
/// file, and a line in the file that ends now is not read at a start a moment later.
#[test]
fn a_sign_in_that_ends_at_this_very_second_is_over() {
    let (dir, s, set) = on_the_disk("ends-at-the-second");
    let first = s.sign_in(right(), &set, HERE, T0).unwrap();
    let _last = s.sign_in(right(), &set, HERE, T0 + 7 * DAY).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("page-sessions"))
            .unwrap()
            .lines()
            .count(),
        1,
        "the one that ended at this second is gone"
    );
    assert!(!s.holds(&first, &set, T0 + 7 * DAY));

    let at = now();
    let (token, under) = (made_up(), hex(&fingerprint(&set.hash)));
    std::fs::write(
        dir.join("page-sessions"),
        format!("{} {at} {under} {at}\n", hex(&fingerprint(&token))),
    )
    .unwrap();
    let s = SignIns::new(Some(dir.join("config.toml")));
    s.belongs_to(ADA);
    assert!(
        !s.holds(&token, &set, at - 10),
        "it ends at this very second, so it is over"
    );
}

/// A line whose key is damaged is passed over, and the others are read: a short key, a long one, one not of ASCII,
/// and a right one.
#[test]
fn a_line_whose_key_is_damaged_is_passed_over_and_the_others_are_read() {
    let (dir, _s, set) = on_the_disk("damaged-keys");
    let at = now();
    let (end, under) = (at + DAY, hex(&fingerprint(&set.hash)));
    let tokens = [made_up(), made_up(), made_up(), made_up()];
    let keys: Vec<String> = tokens.iter().map(|t| hex(&fingerprint(t))).collect();
    let lines = [
        keys[0][..63].to_string(),
        format!("{}ab", keys[1]),
        format!("a{}b", "\u{e9}".repeat(31)),
        keys[3].clone(),
    ];
    let file: String = lines
        .iter()
        .map(|key| format!("{key} {end} {under} {at}\n"))
        .collect();
    std::fs::write(dir.join("page-sessions"), file).unwrap();
    let s = SignIns::new(Some(dir.join("config.toml")));
    s.belongs_to(ADA);
    for token in &tokens[..3] {
        assert!(!s.holds(token, &set, at), "its line does not read");
    }
    assert!(s.holds(&tokens[3], &set, at), "the right one is read");
}

/// docs/remote.md names the same differences, by the numbers of the rules.
#[test]
fn the_guide_and_the_crate_name_the_same_differences() {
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
    let guide = include_str!("../../../docs/remote.md");
    let part = |text: &str, from: &str, to: &str| {
        let rest = text.split_once(from).expect(from).1;
        rest.split_once(to).expect(to).0.to_string()
    };
    let there = part(guide, "What differs from its rules", "**HTTPS, served");
    let here = part(include_str!("lib.rs"), "# Where it differs", "pub mod");
    assert_eq!(rules(&there), rules(&here));
    assert_eq!(rules(&here).len(), 7);
}

/// Ada's Workroom with a password, on the disk: the sign-ins, and her account.
fn on_the_disk(name: &str) -> (TestDir, SignIns, Account) {
    let (dir, settings) = settings(name);
    crate::password::choose(Some(&settings), right()).unwrap();
    let s = SignIns::new(Some(settings));
    s.belongs_to(ADA);
    let account = s.account().unwrap().unwrap();
    (dir, s, account)
}

fn ada(token: &str) -> Asks<'_> {
    Asks {
        person: ADA,
        token: Some(token),
    }
}

/// Ada, at the computer that runs Workroom.
const AT_HOME: Asks = Asks {
    person: ADA,
    token: None,
};

fn to<'a>(now: &'a str, new: &'a str) -> Change<'a> {
    Change {
        now,
        new,
        from: HERE,
        device: chrome(),
    }
}

fn ok_step(_: Step) -> Result<(), (u16, String)> {
    Ok(())
}

fn full<T>(_: T) -> Result<(), (u16, String)> {
    Err((500, "disk full".to_string()))
}

#[test]
fn a_person_sees_where_they_are_signed_in_and_nothing_to_sign_in_with() {
    let (dir, s, set) = on_the_disk("shown");
    let at = now();
    let phone = s.sign_in(right(), &set, HERE, at - 3 * DAY).unwrap();
    let mine = s.sign_in(right(), &set, HERE, at - DAY).unwrap();
    s.used(&phone, at);
    // One from before the device was kept, one that is over, one under another password, and somebody else's.
    let (old, under) = (made_up(), hex(&fingerprint(&set.hash)));
    let file = dir.join("page-sessions");
    let key = |token: &str| hex(&fingerprint(token));
    let mut lines = std::fs::read_to_string(&file).unwrap();
    let ends = at + DAY;
    lines += &format!("{} {ends} {under} {}\n", key(&old), at - 2 * DAY);
    lines += &format!("{} {} {under} {at}\n", key(&made_up()), at - 1);
    lines += &format!("{} {ends} {} {at}\n", key(&made_up()), key("other"));
    lines += &format!("{} {ends} {under} {at} ben {at}\n", key(&made_up()));
    std::fs::write(&file, &lines).unwrap();
    let s = SignIns::new(Some(dir.join("config.toml")));
    s.belongs_to(ADA);

    let shown = s.shown(ada(&mine), at).unwrap();
    let words = |x: &Shown| x.device.map_or("none".to_string(), |d| d.to_string());
    let seen: Vec<_> = shown.iter().map(|x| (words(x), x.made, x.this)).collect();
    assert_eq!(
        seen,
        [
            ("Chrome on Windows".to_string(), at - DAY, true),
            ("Chrome on Windows".to_string(), at - 3 * DAY, false),
            ("none".to_string(), at - 2 * DAY, false),
        ]
    );
    assert_eq!(shown[1].used, at);
    for x in &shown {
        // Neither the file's word for it, nor a part of one, nor a token.
        assert!(!lines.contains(&x.id) && !x.id.contains(&mine[..16]));
        assert!(!s.holds(&x.id, &set, at));
    }
    // The same names after another start, and none is hers at home.
    let at_home = s.shown(AT_HOME, at).unwrap();
    assert!(at_home.len() == 3 && at_home.iter().all(|x| !x.this));
    assert!(shown.iter().all(|x| at_home.iter().any(|y| x.id == y.id)));

    // Nobody else sees them, nor does a browser that is not signed in.
    let ben = Asks {
        person: "ben",
        token: None,
    };
    assert_eq!(status(s.shown(ben, at)), 403);
    assert_eq!(status(s.shown(ada("made up"), at)), 401);
    assert_eq!(status(s.shown(ada(""), at)), 401);
}

/// Of two sign-ins used at the same second, the one made later stands first in the list.
#[test]
fn of_two_sign_ins_used_at_one_second_the_later_one_stands_first() {
    let (_dir, s, set) = on_the_disk("shown-same-second");
    let at = now();
    let earlier = s.sign_in(right(), &set, HERE, at - 2 * DAY).unwrap();
    let later = s.sign_in(right(), &set, HERE, at - DAY).unwrap();
    assert!(s.used(&earlier, at) && s.used(&later, at));
    let shown = s.shown(AT_HOME, at).unwrap();
    let made: Vec<i64> = shown.iter().map(|x| x.made).collect();
    assert_eq!(made, [at - DAY, at - 2 * DAY]);
}

#[test]
fn a_person_ends_one_sign_in_or_all_others_and_only_their_own() {
    let (dir, s, set) = on_the_disk("ends");
    let at = now();
    let [mine, phone, tablet, lent] =
        [0, 1, 2, 3].map(|n| s.sign_in(right(), &set, HERE, at - n).unwrap());
    let holds = |token: &str| s.holds(token, &set, at);
    let id_of = |token: &str| {
        let all = s.shown(ada(token), at).unwrap();
        all.into_iter().find(|x| x.this).unwrap().id
    };
    let (phones, own) = (id_of(&phone), id_of(&mine));
    let end = |who: Asks, id: &str| {
        s.end_one(who, id, at, |device| {
            assert_eq!(device, Some(chrome()));
            Ok(())
        })
    };

    // Not written down: it goes on. Not by somebody else, by who is not signed in, or by what the file or a cookie holds.
    assert_eq!(status(s.end_one(ada(&mine), &phones, at, full)), 500);
    let ben = Asks {
        person: "ben",
        token: None,
    };
    assert_eq!(status(end(ben, &phones)), 403);
    assert_eq!(status(s.end_others(ben, at, |_| Ok(()))), 403);
    assert_eq!(status(end(ada("made up"), &phones)), 401);
    for no in ["", "nothing", &phone, &hex(&fingerprint(&phone))] {
        assert_eq!(status(end(ada(&mine), no)), 404);
    }
    assert_eq!(status(end(ada(&mine), &own)), 409, "that is Sign out");
    assert!(holds(&phone) && holds(&mine));

    assert_eq!(status(end(ada(&mine), &phones)), 200);
    assert!(!holds(&phone) && holds(&mine) && holds(&tablet));
    assert_eq!(status(end(ada(&mine), &phones)), 404, "it is over already");
    let file = dir.join("page-sessions");
    assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 3);

    assert_eq!(status(s.end_others(ada(&mine), at, full)), 500);
    assert!(holds(&tablet));
    let others = |who: Asks, many: usize| {
        s.end_others(who, at, |n| {
            assert_eq!(n, many);
            Ok(())
        })
    };
    assert_eq!(status(others(ada(&mine), 2)), 200);
    assert!(holds(&mine) && !holds(&tablet) && !holds(&lent));
    assert_eq!(status(others(ada(&mine), 0)), 404);
    // The one that is out ends nothing any more.
    assert_eq!(status(others(ada(&tablet), 0)), 401);
    assert!(holds(&mine));
    // At the computer itself there is none to keep.
    assert_eq!(status(others(AT_HOME, 1)), 200);
    assert!(!holds(&mine) && s.shown(AT_HOME, at).unwrap().is_empty());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "");
}

#[test]
fn a_sign_in_that_ended_but_stands_in_the_file_is_said() {
    let (dir, s, set) = on_the_disk("file-stays");
    let at = now();
    let mine = s.sign_in(right(), &set, HERE, at).unwrap();
    let phone = s.sign_in(right(), &set, HERE, at).unwrap();
    // A folder in its place cannot be written over.
    let file = dir.join("page-sessions");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let (code, why) = s.end_others(ada(&mine), at, |_| Ok(())).unwrap_err();
    assert!(code == 500 && why.contains("signed out, but"), "{why}");
    assert!(!s.holds(&phone, &set, at) && s.holds(&mine, &set, at));
}

/// Of two browsers that end each other at the same moment one stays, whichever is first: never none, never both.
#[test]
fn two_browsers_that_end_each_other_at_once_leave_one() {
    let (_dir, s, set) = on_the_disk("each-other");
    let at = now();
    for _ in 0..20 {
        let two = [0, 1].map(|_| {
            let right = Right {
                person: ADA.into(),
                under: fingerprint(&set.hash),
            };
            s.begin(right, chrome(), at).unwrap()
        });
        let start = std::sync::Barrier::new(2);
        let done = std::thread::scope(|on| {
            let each = two.each_ref().map(|token| {
                let (s, start) = (&s, &start);
                on.spawn(move || {
                    start.wait();
                    status(s.end_others(ada(token), at, |_| Ok(())))
                })
            });
            each.map(|t| t.join().unwrap())
        });
        let hold = two.each_ref().map(|token| s.holds(token, &set, at));
        assert!(done == [200, 401] || done == [401, 200], "{done:?}");
        assert_eq!(hold, done.map(|code| code == 200));
        s.sign_out(&two[0]);
        s.sign_out(&two[1]);
    }
}

#[test]
fn a_changed_password_signs_out_everybody_but_who_changed_it() {
    let (dir, s, set) = on_the_disk("change");
    let at = now();
    let mine = s.sign_in(right(), &set, HERE, at - DAY).unwrap();
    let phone = s.sign_in(right(), &set, HERE, at).unwrap();
    let new = made_up();
    let steps = std::cell::RefCell::new(Vec::new());
    let write = |step| {
        steps.borrow_mut().push(step);
        Ok(())
    };
    let next = s.change(ada(&mine), to(right(), &new), at, write).unwrap();
    assert!(
        next.code.is_none(),
        "there was none before, and none is pushed on anybody"
    );
    let next = next.token.expect("a new sign-in for this browser");
    assert_eq!(*steps.borrow(), [Step::Changed]);
    let changed = s.account().unwrap().unwrap();
    assert_eq!(changed.person, ADA);
    assert!(next != mine && s.holds(&next, &changed, at));
    assert!(!s.holds(&mine, &changed, at) && !s.holds(&phone, &changed, at));
    let file = std::fs::read_to_string(dir.join("page-sessions")).unwrap();
    assert_eq!(file.lines().count(), 1, "nothing is left of the others");
    assert_eq!(status(s.sign_in(right(), &changed, HERE, at)), 401);
    assert_eq!(status(s.sign_in(&new, &changed, HERE, at)), 200);
    // An older Workroom opens with it, and so does the next start.
    assert_eq!(an_older_workroom_lets_in(&dir, &new, &next), (true, true));
    let again = SignIns::new(Some(dir.join("config.toml")));
    again.belongs_to(ADA);
    assert!(again.holds(&next, &changed, at));

    // At the computer itself no sign-in is made, and all end.
    let newer = made_up();
    let none = s.change(AT_HOME, to(&new, &newer), at, ok_step).unwrap();
    assert!(none.token.is_none() && s.shown(AT_HOME, at).unwrap().is_empty());
    assert!(!s.holds(&next, &s.account().unwrap().unwrap(), at));
}

#[test]
fn a_change_that_is_refused_changes_nothing() {
    let (dir, s, set) = on_the_disk("change-refused");
    let at = now();
    let mine = s.sign_in(right(), &set, HERE, at).unwrap();
    let phone = s.sign_in(right(), &set, HERE, at).unwrap();
    let new = made_up();
    let file = dir.join("page-password");
    let before = std::fs::read(&file).unwrap();
    let as_it_was = || {
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert!(s.holds(&mine, &set, at) && s.holds(&phone, &set, at));
    };
    let never = |_| panic!("nothing to write down");
    let ask = |who: Asks, now: &str, new: &str| status(s.change(who, to(now, new), at, never));
    assert_eq!(ask(ada(&mine), right(), &new[..14]), 400);
    assert_eq!(ask(ada(&mine), right(), &new[..0]), 400);
    let two_lines = format!("{new}\n{new}");
    assert_eq!(ask(ada(&mine), right(), &two_lines), 400);
    assert_eq!(ask(ada("made up"), right(), &new), 401);
    let ben = Asks {
        person: "ben",
        token: None,
    };
    assert_eq!(ask(ben, right(), &new), 403);
    assert_eq!(ask(ada(&mine), &made_up(), &new), 401);
    assert_eq!(ask(AT_HOME, &made_up(), &new), 401);
    as_it_was();
    // The step cannot be written down.
    let asked = to(right(), &new);
    assert_eq!(status(s.change(ada(&mine), asked, at, full)), 500);
    as_it_was();
}

#[test]
fn a_new_password_that_cannot_be_saved_leaves_the_old_one() {
    let (dir, s, set) = on_the_disk("not-saved");
    let at = now();
    let mine = s.sign_in(right(), &set, HERE, at).unwrap();
    // The new file is written beside the old one first: a folder that is not empty is in its place.
    let place = dir.join(format!(".page-password.{}.new", std::process::id()));
    std::fs::create_dir_all(place.join("in the way")).unwrap();
    let new = made_up();
    let steps = std::cell::RefCell::new(Vec::new());
    let write = |step| {
        steps.borrow_mut().push(step);
        Ok(())
    };
    let (code, why) = s
        .change(ada(&mine), to(right(), &new), at, write)
        .unwrap_err();
    assert!(code == 500 && why.contains("as it was"), "{why}");
    assert!(!why.contains(&new) && !why.contains(right()));
    assert_eq!(*steps.borrow(), [Step::Changed, Step::NotSaved]);
    assert_eq!(s.account().unwrap().unwrap().hash, set.hash);
    assert!(s.holds(&mine, &set, at));
}

/// A password is changed also where a folder stands in the place of the backup code's file: there is no code, so none
/// is written, and the folder is not touched.
#[test]
fn a_password_changes_where_a_folder_stands_in_the_backup_code_s_place() {
    let (dir, s, set) = on_the_disk("changed-under-folder");
    let at = now();
    let folder = dir.join("page-backup-code");
    std::fs::create_dir(&folder).unwrap();
    let newer = made_up();
    let changed = s.change(AT_HOME, to(right(), &newer), at, ok_step).unwrap();
    assert!(
        changed.code.is_none(),
        "there was none, and none is pushed on anybody"
    );
    assert!(folder.is_dir(), "the folder is not touched");
    let now_set = s.account().unwrap().unwrap();
    assert_eq!(status(s.sign_in(right(), &now_set, HERE, at)), 401);
    assert_eq!(status(s.sign_in(&newer, &now_set, HERE, at)), 200);
    assert_ne!(now_set.hash, set.hash);
}

/// Whoever holds a sign-in guesses no more often here than at the sign-in, and the tries of both are one count.
#[test]
fn the_password_of_now_is_guessed_no_more_often_than_at_the_sign_in() {
    let (_dir, s, set) = on_the_disk("change-guesses");
    let at = now();
    let mine = s.sign_in(right(), &set, HERE, at).unwrap();
    let new = made_up();
    let guess = |at: i64| s.change(ada(&mine), to(&made_up(), &new), at, ok_step);
    for _ in 0..3 {
        assert_eq!(status(guess(at)), 401);
    }
    assert_eq!(status(s.sign_in(&made_up(), &set, HERE, at)), 401);
    assert_eq!(status(guess(at)), 401);
    // Five: the right one is not even looked at, here or there.
    let right_one = |at: i64| s.change(ada(&mine), to(right(), &new), at, ok_step);
    assert_eq!(status(right_one(at + 1)), 429);
    assert_eq!(status(s.sign_in(right(), &set, HERE, at + 1)), 429);
    assert_eq!(status(right_one(at + 60)), 200);

    // Many at once are no way around it.
    let (_dir, s, set) = on_the_disk("change-at-once");
    let mine = s.sign_in(right(), &set, HERE, at).unwrap();
    let codes: Vec<u16> = std::thread::scope(|on| {
        let all: Vec<_> = (0..12)
            .map(|_| on.spawn(|| status(s.change(ada(&mine), to(&made_up(), &new), at, ok_step))))
            .collect();
        all.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let checked = codes.iter().filter(|c| **c == 401).count();
    assert_eq!(checked, TRIES_PER_MINUTE, "{codes:?}");
    assert!(codes.iter().all(|c| [401, 429].contains(c)));
}

/// Two changes are both let through their check of the password of now, and only then does the first one go on.
#[test]
fn of_two_changes_at_once_one_wins_and_the_other_is_told() {
    let (_dir, s, set) = on_the_disk("two-changes");
    let at = now();
    let tokens = [0, 1].map(|_| s.sign_in(right(), &set, HERE, at).unwrap());
    let new = [made_up(), made_up()];
    let written = std::sync::atomic::AtomicUsize::new(0);
    // Held here, neither goes past its check: the test takes the turn that both wait for.
    let turn = s.hold_changes();
    let answers = std::thread::scope(|on| {
        let each = [0, 1].map(|i| {
            let (s, tokens, new, written) = (&s, &tokens, &new, &written);
            on.spawn(move || {
                s.change(ada(&tokens[i]), to(right(), &new[i]), at, |_| {
                    written.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Ok(())
                })
            })
        });
        s.until_checked(2);
        drop(turn);
        each.map(|t| t.join().unwrap())
    });
    let won = answers.iter().position(Result::is_ok).expect("one wins");
    let (code, why) = answers[1 - won].as_ref().unwrap_err();
    assert!(*code == 409 && why.contains("changed meanwhile"), "{why}");
    assert_eq!(written.into_inner(), 1, "only one is written down");
    let token = answers[won].as_ref().unwrap().token.as_ref().unwrap();
    let set = s.account().unwrap().unwrap();
    assert!(crate::password::verify(&new[won], &set.hash));
    assert!(s.holds(token, &set, at));
}

/// The same with the terminal, which is another program: a change there goes before the page's, or after it, never between
/// its last look and its end.
#[test]
fn a_change_in_the_terminal_meanwhile_is_not_written_over() {
    let (dir, s, set) = on_the_disk("terminal");
    let at = now();
    let mine = s.sign_in(right(), &set, HERE, at).unwrap();
    let settings = dir.join("config.toml");
    let (new, theirs) = (made_up(), made_up());
    let terminal = crate::password::alone(Some(&settings)).expect("a lock on the folder");
    let answer = std::thread::scope(|on| {
        let page = on.spawn(|| s.change(ada(&mine), to(right(), &new), at, ok_step));
        s.until_checked(1);
        crate::password::choose(Some(&settings), &theirs).unwrap();
        drop(terminal);
        page.join().unwrap()
    });
    assert_eq!(status(answer), 409);
    let set = s.account().unwrap().unwrap();
    assert!(crate::password::verify(&theirs, &set.hash));

    // Cleared meanwhile: it stays cleared.
    let mine = s.sign_in(&theirs, &set, HERE, at).unwrap();
    let terminal = crate::password::alone(Some(&settings)).unwrap();
    let answer = std::thread::scope(|on| {
        let page = on.spawn(|| s.change(ada(&mine), to(&theirs, &new), at, ok_step));
        s.until_checked(2);
        std::fs::remove_file(dir.join("page-password")).unwrap();
        drop(terminal);
        page.join().unwrap()
    });
    assert_eq!(status(answer), 409);
    assert!(s.account().unwrap().is_none());
}

/// A sign-in that is ended while its change of the password is being checked changes nothing any more.
#[test]
fn who_is_signed_out_meanwhile_does_not_change_the_password() {
    let (_dir, s, set) = on_the_disk("out-meanwhile");
    let at = now();
    let thief = s.sign_in(right(), &set, HERE, at).unwrap();
    let new = made_up();
    let turn = s.hold_changes();
    let answer = std::thread::scope(|on| {
        let change = on.spawn(|| s.change(ada(&thief), to(right(), &new), at, ok_step));
        s.until_checked(1);
        s.sign_out(&thief);
        drop(turn);
        change.join().unwrap()
    });
    assert_eq!(status(answer), 401);
    assert_eq!(s.account().unwrap().unwrap().hash, set.hash);
}
