use super::*;
use signin::{Account, Device};

/// A password no one wrote down, made when the test runs (as in `crates/signin/src/tests.rs`, which says why).
fn made_up() -> String {
    password::random_hex::<16>().unwrap() // leak-gate: allow password module call, no secret
}

/// The page's password in these tests.
fn page_password() -> &'static str {
    static CHOSEN: OnceLock<String> = OnceLock::new();
    CHOSEN.get_or_init(made_up)
}

/// Somebody's account with this password.
fn account_with(password: &str) -> Account {
    Account {
        person: "somebody".into(),
        hash: password::hash(password).unwrap(), // leak-gate: allow test password, no secret
    }
}

/// A sign-in without the server around it, to an account that is in no file: the password checked, and begun when it was
/// right; and does a request bring one that holds.
trait InOneStep {
    fn sign_in(&self, given: &str, to: &Account, from: &str, at: i64) -> Answer;
    fn signed_in(&self, req: &Request, to: &Account, at: i64) -> bool;
}

type Answer = Result<String, (u16, String)>;

impl InOneStep for Gate {
    fn sign_in(&self, given: &str, to: &Account, from: &str, at: i64) -> Answer {
        self.begin(self.check(given, to, from, at)?, Device::of(""), at)
    }
    fn signed_in(&self, req: &Request, to: &Account, at: i64) -> bool {
        cookie_of(req).is_some_and(|token| self.holds(token, to, at))
    }
}

#[test]
fn start_reads_its_options_and_says_what_is_wrong_with_them() {
    let read =
        |words: &[&str]| parse_args(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>());
    let a = read(&["--port", "0", "--home", "--host", "--host", "::1"]).unwrap();
    assert_eq!(
        (a.home.as_deref(), a.host.as_deref(), a.port),
        (Some("--host"), Some("::1"), Some(0))
    );
    let why = |words: &[&str]| read(words).err().unwrap();
    assert_eq!(why(&["--home"]), "--home needs a value");
    assert_eq!(why(&["--port"]), "--port needs a value");
    assert_eq!(why(&["--port", "x"]), "--port needs a number");
    assert_eq!(
        why(&["x"]),
        "unknown word x; usage: workroom start [--home DIR] [--host ADDRESS] [--port N]"
    );
}

#[test]
fn a_connection_is_owned_by_the_user_the_kernel_names_for_it() {
    // two clients of a Workroom on port 7480 (0x1D38): port 40000 (0x9C40) is uid 1000's, port 40001 is uid 1001's
    let table = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
         0: 0100007F:1D38 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 11 1 0 100 0 0 10 0\n\
         1: 0100007F:9C40 0100007F:1D38 01 00000000:00000000 00:00000000 00000000  1000        0 12 1 0 20 4 30 10 -1\n\
         2: 0100007F:9C41 0100007F:1D38 01 00000000:00000000 00:00000000 00000000  1001        0 13 1 0 20 4 30 10 -1\n";
    let lo = Ipv4Addr::LOCALHOST;
    if cfg!(target_endian = "little") {
        assert_eq!(owner_in(table, (lo, 40000), (lo, 7480)), Some(1000));
        assert_eq!(owner_in(table, (lo, 40001), (lo, 7480)), Some(1001));
    }
    assert_eq!(owner_in(table, (lo, 40002), (lo, 7480)), None);
    assert_eq!(owner_in(table, (lo, 40000), (lo, 7481)), None);
}

#[test]
fn every_change_answers_ok() {
    let view = json!({"settings": [], "said": "saved"});
    assert_eq!(carried_out("POST", view.clone())["ok"], json!(true));
    assert_eq!(
        carried_out("GET", view.clone()),
        view,
        "a read is answered as its handler gives it"
    );
    let check = json!({"ok": false, "checks": []});
    assert_eq!(
        carried_out("POST", check.clone()),
        check,
        "an answer's own ok is kept"
    );
    assert_eq!(carried_out("POST", json!([1, 2])), json!([1, 2]));
}

#[test]
fn a_setting_change_is_read_one_way_for_the_machine_and_a_project() {
    let set = json!({"key": "workflow", "value": "build"});
    assert_eq!(setting_change(&set).unwrap(), ("workflow", Some("build")));
    let unset = json!({"key": "org", "unset": true});
    assert_eq!(setting_change(&unset).unwrap(), ("org", None));
    for wrong in [
        json!({"key": "org"}),
        json!({"key": "org", "value": 3}),
        json!({"key": "org", "value": "x", "unset": true}),
    ] {
        assert_eq!(setting_change(&wrong).unwrap_err().status, 400, "{wrong}");
    }
}

#[test]
fn this_users_own_connection_is_let_in() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let _client = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    let (server_side, _) = listener.accept().unwrap();
    assert_eq!(peer_of(&server_side), Peer::Me);
}

fn req(method: &str, headers: &[(&str, &str)]) -> Request {
    Request {
        method: method.into(),
        path: "/api/state".into(),
        query: HashMap::new(),
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        body: Vec::new(),
        secure: false,
    }
}

#[test]
fn only_this_users_own_requests_to_this_machine_go_without_a_password() {
    assert!(own(
        Peer::Me,
        &req("GET", &[("host", "127.0.0.1:7480")]),
        7480
    ));
    assert!(own(
        Peer::Me,
        &req("GET", &[("host", "localhost:7480")]),
        7480
    ));
    for host in ["evil.example:7480", "127.0.0.1:7481", "127.0.0.1", ""] {
        let r = req("GET", &[("host", host)]);
        assert!(!own(Peer::Me, &r, 7480), "{host}");
        assert_eq!(
            without_password(Peer::Me, &r, 7480),
            "Workroom answers only requests addressed to 127.0.0.1"
        );
    }
    // a proxy on this machine, running as this user, does not lend it its connection
    for h in [
        "x-forwarded-for",
        "forwarded",
        "x-real-ip",
        "x-forwarded-host",
        "x-forwarded-proto",
        "x-forwarded-port",
        "x-forwarded-server",
        "x-forwarded-ssl",
        "via",
    ] {
        let r = req("GET", &[("host", "127.0.0.1:7480"), (h, "203.0.113.9")]);
        assert!(!own(Peer::Me, &r, 7480), "{h}");
        assert!(without_password(Peer::Me, &r, 7480).contains("workroom password set"));
    }
    let r = req("GET", &[("host", "127.0.0.1:7480")]);
    assert!(
        !own(Peer::Here, &r, 7480),
        "another account on this machine"
    );
    assert!(!own(Peer::Away, &r, 7480), "another machine");
    assert!(without_password(Peer::Here, &r, 7480).contains("another user"));
    assert!(without_password(Peer::Away, &r, 7480).contains("no page password"));
}

#[test]
fn a_change_is_taken_only_as_json_from_its_own_page() {
    let host = ("host", "127.0.0.1:7480");
    let json = ("content-type", "application/json");
    assert!(admit(&req("GET", &[host])).is_ok());
    assert!(admit(&req("POST", &[host, json])).is_ok());
    assert!(admit(&req(
        "POST",
        &[host, json, ("origin", "http://127.0.0.1:7480")]
    ))
    .is_ok());
    // Also with no body, as these have none; the refusal says what to send, to be copied.
    let (status, why) = admit(&req("POST", &[host])).unwrap_err();
    assert_eq!(status, 415);
    assert!(
        why.contains("-H 'content-type: application/json' -d '{}'"),
        "{why}"
    );
    assert_eq!(
        admit(&req("POST", &[host, ("content-type", "text/plain")]))
            .unwrap_err()
            .0,
        415
    );
    assert_eq!(
        admit(&req(
            "POST",
            &[host, json, ("origin", "http://evil.example")]
        ))
        .unwrap_err()
        .0,
        403
    );
    assert_eq!(
        admit(&req(
            "POST",
            &[host, json, ("sec-fetch-site", "cross-site")]
        ))
        .unwrap_err()
        .0,
        403
    );
    assert_eq!(admit(&req("DELETE", &[host, json])).unwrap_err().0, 405);
    // A read of the API from another site's page (an image pointed at it) is refused; the page's own reads and
    // a request that does not say where it comes from are not.
    for from in ["cross-site", "same-site"] {
        assert_eq!(
            admit(&req("GET", &[host, ("sec-fetch-site", from)]))
                .unwrap_err()
                .0,
            403
        );
    }
    for from in ["same-origin", "none"] {
        assert!(admit(&req("GET", &[host, ("sec-fetch-site", from)])).is_ok());
    }
    // behind a proxy, the page's own origin is the name the browser used
    let away = ("host", "workroom.example.org");
    assert!(admit(&req(
        "POST",
        &[away, json, ("origin", "https://workroom.example.org")]
    ))
    .is_ok());
    assert!(admit(&req(
        "POST",
        &[away, json, ("origin", "http://workroom.example.org")]
    ))
    .is_ok());
    assert_eq!(
        admit(&req(
            "POST",
            &[away, json, ("origin", "https://evil.example")]
        ))
        .unwrap_err()
        .0,
        403
    );
    assert_eq!(
        admit(&req("POST", &[json, ("origin", "http://")]))
            .unwrap_err()
            .0,
        403,
        "no host, no origin to match"
    );
}

#[test]
fn a_browser_signs_in_with_the_password_and_its_session_ends_when_the_password_changes() {
    let gate = Gate::new(None);
    let account = account_with(page_password());
    let t0 = 1_000_000;
    assert_eq!(
        gate.sign_in(&made_up(), &account, "192.0.2.1", t0)
            .unwrap_err()
            .0,
        401
    );
    let token = gate
        .sign_in(page_password(), &account, "192.0.2.1", t0)
        .unwrap();
    assert_eq!(token.len(), 64);
    let mut with = req(
        "GET",
        &[("cookie", &format!("theme=dark; {COOKIE}={token}"))],
    );
    assert!(gate.signed_in(&with, &account, t0));
    assert!(!gate.signed_in(&req("GET", &[]), &account, t0), "no cookie");
    with.headers
        .insert("cookie".into(), format!("{COOKIE}={}", "0".repeat(64)));
    assert!(!gate.signed_in(&with, &account, t0), "a made-up token");
    let with = Request::with_cookie(&token);
    let other = account_with(&made_up());
    assert!(
        !gate.signed_in(&with, &other, t0),
        "a changed password ends it"
    );
    assert!(
        !gate.signed_in(&with, &account, t0 + SESSION_SECS),
        "a session not used lasts a week"
    );
    gate.sign_out(&with);
    assert!(!gate.signed_in(&with, &account, t0), "signed out");
}

/// A restart (an update, a deploy) does not sign a browser out: the session is kept beside the password, as the
/// SHA-256 of its token and never the token, readable by its owner alone. Signing out, or a changed password, still
/// ends it after a restart.
#[test]
fn a_sign_in_outlives_a_restart_and_the_kept_file_holds_no_token() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("workroom-gate-keep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings_file = dir.join("config.toml");
    let account = account_with(page_password());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let token = Gate::new(Some(settings_file.clone()))
        .sign_in(page_password(), &account, "192.0.2.1", now)
        .unwrap();
    let kept = password::sessions_file_for(Some(&settings_file)).unwrap();
    let text = std::fs::read_to_string(&kept).unwrap();
    assert_eq!(text.lines().count(), 1);
    assert!(
        !text.contains(&token),
        "the token itself is never written down"
    );
    assert_eq!(
        std::fs::metadata(&kept).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let with = Request::with_cookie(&token);
    let restarted = Gate::new(Some(settings_file.clone()));
    assert!(
        restarted.signed_in(&with, &account, now),
        "still signed in after a restart"
    );
    let other = account_with(&made_up());
    assert!(
        !restarted.signed_in(&with, &other, now),
        "a changed password still ends it"
    );
    assert!(
        !restarted.signed_in(&with, &account, now + SESSION_SECS),
        "it still lasts a week"
    );

    restarted.sign_out(&with);
    assert!(
        !Gate::new(Some(settings_file.clone())).signed_in(&with, &account, now),
        "signing out is kept too"
    );

    // A line that does not read, or a session that has ended, is passed over.
    std::fs::write(
        &kept,
        format!("not a line\n{} 5 {}\n", "ab".repeat(32), "cd".repeat(32)),
    )
    .unwrap();
    assert!(!Gate::new(Some(settings_file)).signed_in(&with, &account, now));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_sign_in_ends_after_a_week_without_use_and_never_later_than_90_days() {
    let day = 24 * 3600;
    let gate = Gate::new(None);
    let account = account_with(page_password());
    let t0 = 1_000_000;
    let sign_in = || {
        let token = gate.sign_in(page_password(), &account, "192.0.2.1", t0);
        Request::with_cookie(&token.unwrap())
    };
    let (daily, once) = (sign_in(), sign_in());
    gate.used(&once, t0 + day);
    assert!(gate.signed_in(&once, &account, t0 + 8 * day - 1));
    assert!(
        !gate.signed_in(&once, &account, t0 + 8 * day),
        "a week after its last use"
    );
    gate.used(&once, t0 + 8 * day);
    assert!(
        !gate.signed_in(&once, &account, t0 + 8 * day),
        "one that ended is not brought back by a request"
    );
    for d in 1..90 {
        assert!(gate.signed_in(&daily, &account, t0 + d * day), "day {d}");
        gate.used(&daily, t0 + d * day);
    }
    assert!(gate.signed_in(&daily, &account, t0 + 90 * day - 1));
    assert!(
        !gate.signed_in(&daily, &account, t0 + 90 * day),
        "used every day, it still ends 90 days after signing in"
    );
}

/// The browser keeps the cookie 7 days at most, and gets it again at each use, but not once the sign-in has ended.
#[test]
fn the_cookie_lasts_a_week_and_is_sent_again_at_each_use() {
    let gate = Gate::new(None);
    let account = account_with(page_password());
    let t0 = 1_000_000;
    let token = gate
        .sign_in(page_password(), &account, "192.0.2.1", t0)
        .unwrap();
    let with = Request::with_cookie(&token);
    let again = gate.used(&with, t0 + 3600).unwrap();
    assert_eq!(again, session_cookie(&with, &token));
    assert!(again.contains(&format!("{COOKIE}={token};")), "{again}");
    assert!(again.contains("; Max-Age=604800"), "{again}");
    assert_eq!(gate.used(&with, t0 + 3600 + SESSION_SECS), None);
    assert_eq!(gate.used(&req("GET", &[]), t0), None);
}

/// What an open page asks by itself is no use by a person, however often it asks.
#[test]
fn only_loading_the_page_and_its_word_that_a_person_did_something_are_use() {
    let asks = |method: &str, path: &str| {
        let mut r = req(method, &[]);
        r.path = path.into();
        is_use(&r)
    };
    assert!(asks("GET", "/") && asks("GET", "/index.html") && asks("POST", "/api/used"));
    for path in [
        "/api/state",
        "/api/events",
        "/api/signin",
        "/api/used",
        "/ui.js",
    ] {
        assert!(!asks("GET", path), "{path}");
    }
    assert!(!asks("POST", "/api/tasks/1/config"));
}

/// Use moves a sign-in's end in the kept file too, but not at every request; and a file of the version before use
/// counted (three words a line) is read as it was meant.
#[test]
fn use_is_kept_now_and_then_and_older_kept_sessions_still_hold() {
    let dir = std::env::temp_dir().join(format!("workroom-gate-use-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings_file = dir.join("config.toml");
    let kept = password::sessions_file_for(Some(&settings_file)).unwrap();
    let account = account_with(page_password());
    let day = 24 * 3600;
    let t0 = now();
    // Signed in 5 days ago, as the older version wrote it.
    let token = "ab".repeat(32);
    let hex = ledger::hex::hex;
    let line = format!(
        "{} {} {}\n",
        hex(&password::fingerprint(&token)),
        t0 + 2 * day,
        hex(&password::fingerprint(&account.hash)) // leak-gate: allow test password, no secret
    );
    std::fs::write(&kept, &line).unwrap();
    let with = Request::with_cookie(&token);
    let gate = Gate::new(Some(settings_file.clone()));
    assert!(
        gate.signed_in(&with, &account, t0),
        "it holds after the update"
    );
    assert!(!gate.signed_in(&with, &account, t0 + 2 * day));

    gate.used(&with, t0);
    let written = std::fs::read_to_string(&kept).unwrap();
    assert_ne!(written, line, "use is kept");
    gate.used(&with, t0 + SESSION_KEEP_SECS - 1);
    assert_eq!(
        std::fs::read_to_string(&kept).unwrap(),
        written,
        "but not written at every use"
    );
    gate.used(&with, t0 + SESSION_KEEP_SECS);
    assert_ne!(std::fs::read_to_string(&kept).unwrap(), written);

    // After a restart: its new end, and still 90 days from the sign-in, which was 5 days ago.
    let gate = Gate::new(Some(settings_file));
    assert!(gate.signed_in(&with, &account, t0 + 7 * day));
    for d in 1..85 {
        gate.used(&with, t0 + d * day);
    }
    assert!(gate.signed_in(&with, &account, t0 + 85 * day - 1));
    assert!(!gate.signed_in(&with, &account, t0 + 85 * day));
    let _ = std::fs::remove_dir_all(dir);
}

/// A live stream in a thread of its own, as `handle` runs one: where its events are put in, and the browser's end.
fn a_stream(
    still: Option<Box<dyn Fn() -> Still + Send>>,
) -> (std::sync::mpsc::Sender<(i64, String)>, TcpStream) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let browser = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    browser
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let (server_side, _) = listener.accept().unwrap();
    let (put, live) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let still = still.as_ref().map(|f| f.as_ref() as &dyn Fn() -> Still);
        follow(&live, &mut Conn::plain(server_side), 0, still, &Some);
    });
    (put, browser)
}

/// One read; asked again where a stop of this process (a computer that slept) cut it short.
fn read_once(browser: &mut TcpStream, buf: &mut [u8]) -> std::io::Result<usize> {
    loop {
        match browser.read(buf) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            other => return other,
        }
    }
}

/// The next event the browser gets, or "" when the stream has ended.
fn next_event(browser: &mut TcpStream) -> String {
    let mut buf = [0u8; 256];
    let n = read_once(browser, &mut buf).expect("the stream says nothing");
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

/// A stream asks for its sign-in while it runs, not only when it opens: it ends, with no event after, whichever way
/// the sign-in ended. This user's own, which has none, goes on.
#[test]
fn a_live_stream_ends_with_its_sign_in_and_this_users_own_goes_on() {
    use std::sync::atomic::{AtomicI64, Ordering};
    for way in ["signed out", "password changed", "time ran out"] {
        let gate = Arc::new(Gate::new(None));
        let account = Arc::new(Mutex::new(account_with(page_password())));
        let clock = Arc::new(AtomicI64::new(1_000_000));
        let given = lock(&account).clone();
        let token = gate
            .sign_in(page_password(), &given, "192.0.2.1", 1_000_000)
            .unwrap();
        let (g, a, c, t) = (gate.clone(), account.clone(), clock.clone(), token.clone());
        let still = move || {
            let account = lock(&a).clone();
            let at = c.load(Ordering::SeqCst);
            match g.signed_in(&Request::with_cookie(&t), &account, at) {
                true => Still::Holds,
                false => Still::Ended,
            }
        };
        let (put, mut browser) = a_stream(Some(Box::new(still)));
        put.send((1, "first".into())).unwrap();
        assert!(next_event(&mut browser).contains("first"), "{way}");
        match way {
            "signed out" => gate.sign_out(&Request::with_cookie(&token)),
            "password changed" => *lock(&account) = account_with(&made_up()),
            _ => clock.store(1_000_000 + SESSION_SECS, Ordering::SeqCst),
        }
        // With an event at once, or with none at all.
        if way != "signed out" {
            let _ = put.send((2, "second".into()));
        }
        assert_eq!(next_event(&mut browser), "", "{way}");
    }
    let (put, mut browser) = a_stream(None);
    for text in ["first", "second"] {
        put.send((0, text.into())).unwrap();
        assert!(next_event(&mut browser).contains(text));
    }
}

#[test]
fn wrong_passwords_are_checked_only_so_often() {
    let gate = Gate::new(None);
    let account = account_with(page_password());
    let t0 = 1_000_000;
    for i in 0..TRIES_PER_MINUTE {
        assert_eq!(
            gate.sign_in(&made_up(), &account, "192.0.2.1", t0 + i as i64)
                .unwrap_err()
                .0,
            401
        );
    }
    assert_eq!(
        gate.sign_in(page_password(), &account, "192.0.2.1", t0 + 10)
            .unwrap_err()
            .0,
        429,
        "not even the right one is checked for now"
    );
    assert!(
        gate.sign_in(page_password(), &account, "192.0.2.1", t0 + 70)
            .is_ok(),
        "a minute later it is"
    );
}

#[test]
fn one_address_guessing_wrong_does_not_lock_out_another() {
    let gate = Gate::new(None);
    let account = account_with(page_password());
    let t0 = 1_000_000;
    for i in 0..TRIES_PER_MINUTE {
        let _ = gate.sign_in(&made_up(), &account, "192.0.2.66", t0 + i as i64);
    }
    assert_eq!(
        gate.sign_in(page_password(), &account, "192.0.2.66", t0 + 10)
            .unwrap_err()
            .0,
        429,
        "the guessing address waits"
    );
    assert!(
        gate.sign_in(page_password(), &account, "192.0.2.7", t0 + 10)
            .is_ok(),
        "another address signs in"
    );
    // Many addresses together still get no more than so many guesses an hour.
    let gate = Gate::new(None);
    // Of a setup code, which is counted with the passwords and checked in no time.
    gate.open_setup().unwrap();
    for i in 0..TRIES_PER_HOUR_ALL {
        let from = format!("guesser-{i}");
        let _ = gate.set_up("guess", page_password(), &from, t0, || Ok(()));
    }
    assert_eq!(
        gate.sign_in(page_password(), &account, "192.0.2.7", t0 + 1)
            .unwrap_err()
            .0,
        429
    );
    assert!(
        gate.sign_in(page_password(), &account, "192.0.2.7", t0 + 3601)
            .is_ok(),
        "an hour later they are forgotten"
    );
}

/// One IPv6 network has more addresses than anyone could guess from: its guesses are counted together, by its
/// /64, and another network's are not.
#[test]
fn wrong_passwords_from_one_ipv6_network_are_counted_together() {
    let gate = Gate::new(None);
    let account = account_with(page_password());
    let t0 = 1_000_000;
    for i in 0..TRIES_PER_MINUTE {
        let from = format!("2001:db8:1:2::{:x}", i + 1);
        assert_eq!(
            gate.sign_in(&made_up(), &account, &from, t0).unwrap_err().0,
            401
        );
    }
    assert_eq!(
        gate.sign_in(&made_up(), &account, "2001:db8:1:2:ffff::99", t0 + 1)
            .unwrap_err()
            .0,
        429,
        "a new address of the same network waits too"
    );
    assert!(gate
        .sign_in(page_password(), &account, "2001:db8:1:3::1", t0 + 1)
        .is_ok());
    // The same for the setup code.
    let gate = Gate::new(None);
    let code = gate.open_setup().unwrap();
    for i in 0..TRIES_PER_MINUTE {
        let from = format!("2001:db8:1:2::{:x}", i + 1);
        let _ = gate.set_up("guess", page_password(), &from, t0, || Ok(()));
    }
    assert_eq!(
        gate.set_up(
            &code,
            page_password(),
            "2001:db8:1:2::77",
            t0 + 1,
            || Ok(())
        )
        .unwrap_err()
        .0,
        429
    );
}

#[test]
fn a_browser_that_has_not_signed_in_may_send_only_a_small_body() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let send = |len: usize, cookie: &str| {
        let mut c = TcpStream::connect(at).unwrap();
        let head = format!(
            "POST /api/signin HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\nContent-Length: {len}\r\n\r\n"
        );
        c.write_all(head.as_bytes()).unwrap();
        c.shutdown(std::net::Shutdown::Write).unwrap();
        // Only the head: a request refused for its length is refused before its body is read.
        let mut s = Conn::plain(listener.accept().unwrap().0);
        let most = |_: &str, h: &HashMap<String, String>| {
            if cookie_in(h) == Some("good") {
                MAX_BODY
            } else {
                MAX_BODY_SIGNED_OUT
            }
        };
        read_request(&mut s, &most)
            .err()
            .map(|(status, why, _)| (status, why))
    };
    assert_eq!(
        send(MAX_BODY_SIGNED_OUT + 1, &format!("{COOKIE}=bad")),
        Some((413, "the request is too large: sign in first"))
    );
    let signed = send(MAX_BODY_SIGNED_OUT + 1, &format!("{COOKIE}=good"));
    assert_ne!(
        signed.map(|e| e.0),
        Some(413),
        "a signed-in browser may send more"
    );
}

/// Read `sent` as one request that arrives whole and is then ended.
fn read_sent(sent: &str) -> Result<Request, (u16, Option<String>)> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut c = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    c.write_all(sent.as_bytes()).unwrap();
    c.shutdown(std::net::Shutdown::Write).unwrap();
    let mut s = Conn::plain(listener.accept().unwrap().0);
    read_request(&mut s, &|_, _| MAX_BODY).map_err(|(status, _, hook)| (status, hook))
}

/// A POST with no length, or one that names a transfer encoding, is refused before anything else is looked at: also
/// beside a length, beside one that is no number, and beside one that is too large.
#[test]
fn a_post_that_does_not_say_its_length_is_refused() {
    let chunks = "2\r\n{}\r\n0\r\n\r\n";
    for head in [
        "",
        "Transfer-Encoding: chunked\r\n",
        "transfer-encoding : gzip, chunked\r\n",
        "Transfer-Encoding:\r\nContent-Length: 2\r\n",
        "Content-Length: 2\r\nTransfer-Encoding: chunked\r\n",
        "Transfer-Encoding: chunked\r\nContent-Length: 0\r\n",
        "Transfer-Encoding: chunked\r\nContent-Length: many\r\n",
        "Transfer-Encoding: chunked\r\nContent-Length: 99999999999\r\n",
    ] {
        for (path, hook) in [
            ("/api/signin", None),
            ("/hooks/inbox?x=1", Some("inbox".to_string())),
        ] {
            let got = read_sent(&format!(
                "POST {path} HTTP/1.1\r\nHost: x\r\n{head}\r\n{chunks}"
            ));
            assert_eq!(got.err(), Some((411, hook)), "{path} {head:?}");
        }
    }
    for (length, body) in [(0, ""), (2, "{}")] {
        let got = read_sent(&format!(
            "POST /api/restart HTTP/1.1\r\nHost: x\r\nContent-Length: {length}\r\n\r\n{body}"
        ));
        assert_eq!(got.ok().map(|r| r.body), Some(body.as_bytes().to_vec()));
    }
    assert!(
        read_sent("GET /api/state HTTP/1.1\r\nHost: x\r\n\r\n").is_ok(),
        "a GET needs no length"
    );
}

/// A sender that is still sending when it is refused reads the whole answer, and one that never closes is let go.
#[test]
fn what_comes_after_a_refusal_is_dropped_and_not_waited_for_long() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let sender = |more: usize, stays: bool| {
        std::thread::spawn(move || {
            let mut c = TcpStream::connect(at).unwrap();
            for _ in 0..more {
                c.write_all(&[b'x'; 64 * 1024]).unwrap();
            }
            let mut said = String::new();
            c.read_to_string(&mut said).unwrap();
            if stays {
                std::thread::sleep(Duration::from_secs(BODY_SECS + 5));
            }
            said
        })
    };
    for (more, stays) in [(64, false), (0, true)] {
        let client = sender(more, stays);
        let mut s = Conn::plain(listener.accept().unwrap().0);
        let started = Instant::now();
        respond_json(&mut s, 411, &json!({"error": NO_LENGTH}));
        close_unread(&mut s);
        assert!(started.elapsed() < Duration::from_secs(BODY_SECS + 4));
        drop(s);
        let said = client.join().unwrap();
        assert!(
            said.starts_with("HTTP/1.1 411 Length Required\r\n") && said.ends_with('}'),
            "{said}"
        );
    }
}

#[test]
fn max_body_fits_all_allowed_attachments() {
    const {
        assert!(MAX_BODY >= crate::engine::MAX_ATTACHMENTS_B64 + 128 * 1024);
        assert!(MAX_BODY_SIGNED_OUT == 16 * 1024);
    }
}

/// The large body is this user's own request's alone, by the same rule that lets it in without a password
/// ([`own`]): not this user's program passing on another's (a proxy), nor one addressed to another name.
#[test]
fn only_a_request_that_is_this_users_own_may_send_a_large_body() {
    let gate = Gate::new(None);
    let headers = |h: &[(&str, &str)]| req("POST", h).headers;
    let here = ("host", "127.0.0.1:7480");
    assert_eq!(
        body_limit(&gate, Peer::Me, &headers(&[here]), 7480, 0),
        MAX_BODY
    );
    for (peer, h) in [
        (
            Peer::Me,
            headers(&[here, ("x-forwarded-for", "203.0.113.9")]),
        ),
        (Peer::Me, headers(&[here, ("forwarded", "for=203.0.113.9")])),
        (Peer::Me, headers(&[("host", "rebound.example:7480")])),
        (Peer::Me, headers(&[])),
        (Peer::Here, headers(&[here])),
        (Peer::Away, headers(&[here])),
    ] {
        assert_eq!(
            body_limit(&gate, peer, &h, 7480, 0),
            MAX_BODY_SIGNED_OUT,
            "{peer:?} {h:?}"
        );
    }
}

#[test]
fn only_so_many_connections_are_served_at_once() {
    let open = Arc::new(Slots::default());
    let slots: Vec<Slot> = (0..MAX_OPEN).map(|_| open.take(None).unwrap()).collect();
    assert!(open.take(None).is_none(), "one more is closed");
    drop(slots);
    assert_eq!(open.open(), 0);
    assert!(open.take(None).is_some(), "and taken again once they end");
}

/// One address that holds its connections open (a byte now and then, as slowly as the deadlines let it) gets
/// only its share; other addresses together leave room that only this user's own connections may take.
#[test]
fn one_address_cannot_hold_every_connection_and_this_user_always_gets_one() {
    let open = Arc::new(Slots::default());
    let slow = address_key("192.0.2.66".parse().unwrap());
    let held: Vec<Slot> = std::iter::from_fn(|| open.take(Some(&slow)))
        .take(MAX_OPEN)
        .collect();
    assert_eq!(
        held.len(),
        MAX_OPEN_PER_ADDRESS,
        "one address gets its share"
    );
    assert!(
        open.take(Some("192.0.2.7")).is_some(),
        "another address still gets in"
    );
    assert!(open.take(None).is_some(), "and this user");
    // The addresses of one IPv6 network count as one.
    let a = address_key("2001:db8:1:2::1".parse().unwrap());
    let b = address_key("2001:db8:1:2:ffff::9".parse().unwrap());
    assert_eq!(a, b);
    assert_ne!(a, address_key("2001:db8:1:3::1".parse().unwrap()));
    assert_eq!(
        address_key("::ffff:192.0.2.9".parse().unwrap()),
        "192.0.2.9"
    );
    // Many addresses together fill all but the room kept for this user.
    let open = Arc::new(Slots::default());
    let mut others = Vec::new();
    for i in 0.. {
        let from = format!("198.51.100.{i}");
        match open.take(Some(&from)) {
            Some(slot) => others.push(slot),
            None => break,
        }
    }
    assert_eq!(others.len(), MAX_OPEN - KEPT_FOR_ME);
    let mine: Vec<Slot> = std::iter::from_fn(|| open.take(None))
        .take(MAX_OPEN)
        .collect();
    assert_eq!(
        mine.len(),
        KEPT_FOR_ME,
        "this user's own connections get the room kept"
    );
    assert!(open.take(None).is_none() && open.take(Some("203.0.113.1")).is_none());
    drop(others);
    drop(mine);
    assert_eq!(open.open(), 0);
}

/// Many sign-ins that arrive together are counted before any is checked: no more are checked than the limit, and
/// a right one is not counted against its address.
#[test]
fn sign_ins_that_arrive_together_are_checked_no_more_than_the_limit() {
    let gate = Arc::new(Gate::new(None));
    let account = account_with(page_password());
    let t0 = 1_000_000;
    let answers: Vec<u16> = (0..20)
        .map(|_| {
            let (gate, account) = (gate.clone(), account.clone());
            std::thread::spawn(move || {
                gate.sign_in(&made_up(), &account, "192.0.2.5", t0)
                    .unwrap_err()
                    .0
            })
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|t| t.join().unwrap())
        .collect();
    assert_eq!(
        answers.iter().filter(|a| **a == 401).count(),
        TRIES_PER_MINUTE
    );
    assert_eq!(
        answers.iter().filter(|a| **a == 429).count(),
        20 - TRIES_PER_MINUTE
    );
    let other = Gate::new(None);
    for i in 0..TRIES_PER_MINUTE + 2 {
        assert!(other
            .sign_in(page_password(), &account, "192.0.2.6", t0 + i as i64)
            .is_ok());
    }
}

/// A request whose head comes a byte now and then is let go after HEAD_SECS, not held for as long as it trickles.
#[test]
fn a_request_that_comes_too_slowly_is_let_go() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = std::thread::spawn(move || {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        for _ in 0..(HEAD_SECS + 5) {
            if c.write_all(b"G").is_err() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    let mut stream = Conn::plain(listener.accept().unwrap().0);
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let started = Instant::now();
    let got = read_request(&mut stream, &|_, _| MAX_BODY);
    assert_eq!(got.err().map(|e| e.0), Some(408));
    assert!(started.elapsed() < Duration::from_secs(HEAD_SECS + 4));
    drop(stream);
    client.join().unwrap();
}

/// The same over TLS: with a whole handshake behind it, a record that comes a byte now and then; and a handshake that
/// comes so.
#[test]
fn a_request_that_comes_too_slowly_over_tls_is_let_go() {
    let (_dir, config, client) = tls_ends("slow-tls");
    let late = |shaken: bool| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let client = client.clone();
        let browser = std::thread::spawn(move || {
            let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
            let mut tls = rustls::ClientConnection::new(client, name).unwrap();
            if shaken {
                while tls.is_handshaking() {
                    tls.complete_io(&mut tcp).unwrap();
                }
                tls.writer().write_all(b"GET / HTTP/1.1\r\n").unwrap();
            }
            let mut slow = Vec::new();
            tls.write_tls(&mut slow).unwrap();
            for byte in slow.iter().take(HEAD_SECS as usize + 5) {
                if tcp.write_all(&[*byte]).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        let started = Instant::now();
        let mut s = Conn::open(
            listener.accept().unwrap().0,
            Some(&config),
            Duration::from_secs(30),
        );
        let got = read_request(&mut s, &|_, _| MAX_BODY);
        assert_eq!(got.err().map(|e| e.0), Some(408), "{shaken}");
        respond_json(&mut s, 408, &json!({"error": "late"}));
        drop(s);
        assert!(started.elapsed() < Duration::from_secs(HEAD_SECS + 4));
        browser.join().unwrap();
    };
    std::thread::scope(|all| {
        all.spawn(|| late(true));
        all.spawn(|| late(false));
    });
}

/// A connection that sends nothing is late too, not broken: its read waits out the time left and ends in 408.
#[test]
fn a_request_that_never_comes_is_late_not_broken() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = std::thread::spawn(move || {
        let c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        std::thread::sleep(Duration::from_secs(HEAD_SECS + 3));
        drop(c);
    });
    let mut stream = Conn::plain(listener.accept().unwrap().0);
    let got = read_request(&mut stream, &|_, _| MAX_BODY);
    assert_eq!(got.err().map(|e| e.0), Some(408));
    drop(stream);
    client.join().unwrap();
}

/// A read interrupted again and again is late at its first limit. (flow_paused_request.py stops a real Workroom.)
#[test]
fn a_read_interrupted_again_and_again_keeps_its_first_limit() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let tcp = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (started, wait) = (Instant::now(), Duration::from_millis(200));
    tcp.set_read_timeout(Some(wait)).unwrap();
    let got = conn::uninterrupted(&tcp, Some(wait), || -> std::io::Result<()> {
        assert!(started.elapsed() < Duration::from_secs(20), "no end");
        std::thread::sleep(Duration::from_millis(5));
        Err(std::io::ErrorKind::Interrupted.into())
    });
    assert_eq!(got.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
    assert!(started.elapsed() >= wait && tcp.read_timeout().unwrap() < Some(wait));
}

/// A body too large for a hook is read and dropped so that its sender reads the answer, but only for BODY_SECS
/// in all: a sender that trickles it is not waited for.
#[test]
fn a_body_too_large_for_a_hook_that_comes_slowly_is_let_go() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let client = std::thread::spawn(move || {
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let _ = c.write_all(b"POST /hooks/any HTTP/1.1\r\nContent-Length: 1000000\r\n\r\n");
        for _ in 0..(BODY_SECS + 5) {
            if c.write_all(b"x").is_err() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    let mut stream = Conn::plain(listener.accept().unwrap().0);
    let started = Instant::now();
    let got = read_request(&mut stream, &|_, _| MAX_BODY_SIGNED_OUT);
    assert_eq!(
        got.err().map(|e| (e.0, e.2)),
        Some((413, Some("any".into())))
    );
    assert!(
        started.elapsed() < Duration::from_secs(BODY_SECS + 4),
        "{:?}",
        started.elapsed()
    );
    drop(stream);
    client.join().unwrap();
}

#[test]
fn the_setup_link_chooses_the_first_password_once() {
    let dir = testdir::TestDir::new("workroom", "api-setup-link");
    let cfg = dir.join("not-there-yet/config.toml");
    let gate = Gate::new(Some(cfg.clone()));
    let t0 = 1_000_000;
    let ok = || Ok(());
    assert!(!gate.in_setup());
    assert_eq!(
        gate.set_up("anything", page_password(), "192.0.2.1", t0, ok)
            .unwrap_err()
            .0,
        403,
        "no setup link was printed"
    );
    let code = gate.open_setup().unwrap();
    assert_eq!(code.len(), 32);
    assert!(gate.in_setup());
    assert_eq!(
        gate.set_up(
            "0123456789abcdef0123456789abcdef",
            page_password(),
            "192.0.2.1",
            t0,
            ok
        )
        .unwrap_err()
        .0,
        403,
        "a made-up code"
    );
    assert_eq!(
        gate.set_up(&code, &made_up()[..14], "192.0.2.1", t0, ok)
            .unwrap_err()
            .0,
        400
    );
    let refused = gate.set_up(&code, page_password(), "192.0.2.1", t0, || {
        Err((500, "disk full".into()))
    });
    assert_eq!(refused.unwrap_err().0, 500);
    assert!(
        gate.account().unwrap().is_none(),
        "a choice the record does not hold is not kept"
    );
    let chosen = gate
        .set_up(&code, page_password(), "192.0.2.1", t0, ok)
        .unwrap();
    let token = gate.begin(chosen, Device::of(""), t0).unwrap();
    let account = gate.account().unwrap().expect("the password is kept");
    assert!(password::verify(page_password(), &account.hash)); // leak-gate: allow test password, no secret
    assert!(
        gate.signed_in(&Request::with_cookie(&token), &account, t0),
        "and the browser that chose it is signed in"
    );
    assert!(!gate.in_setup(), "the code is used up");
    assert_eq!(
        gate.set_up(&code, &made_up(), "192.0.2.1", t0, ok)
            .unwrap_err()
            .0,
        409
    );
}

/// One request as `handle` takes it from `peer`: the whole answer, head and body.
fn ask(on: &(Arc<Engine>, Arc<Gate>), peer: Peer, line: &str, head: &str, body: &str) -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let host = match peer {
        Peer::Me => format!("127.0.0.1:{port}"),
        _ => "workroom.example.test".to_string(),
    };
    let sent = format!(
        "{line} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{head}\r\n{body}",
        body.len()
    );
    c.write_all(sent.as_bytes()).unwrap();
    let tcp = listener.accept().unwrap().0;
    let (engine, gate) = on.clone();
    let served = std::thread::spawn(move || handle(engine, gate, tcp, peer, port, None));
    let mut answer = String::new();
    c.read_to_string(&mut answer).unwrap();
    drop(c);
    served.join().unwrap();
    answer
}

/// The people the record names for this action, oldest first; "nobody" where it names none.
fn who_did(engine: &Engine, action: &str) -> Vec<String> {
    let all = engine
        .record_entries(None, Some(action), usize::MAX)
        .unwrap();
    let mut all: Vec<_> = all["entries"].as_array().unwrap().iter().collect();
    all.sort_by_key(|e| e["seq"].as_i64());
    all.iter()
        .map(|e| e["detail"][crate::people::FIELD].as_str())
        .map(|id| id.unwrap_or("nobody").to_string())
        .collect()
}

/// The account here is Ben's, and Ada runs the computer: so what comes with a sign-in is told from what comes without.
#[test]
fn a_request_is_the_persons_who_signed_in_and_nobodys_until_then() {
    let dir = testdir::TestDir::new("wr", "api-person");
    let engine = crate::engine::tests::engine_in(&dir, "");
    let db = rusqlite::Connection::open(crate::paths::db_file(&engine.home)).unwrap();
    let ada = engine.own_person.clone();
    let ben = crate::people::make(&db, None, false).unwrap();
    let settings_file = dir.join("page").join("config.toml");
    let gate = Arc::new(Gate::new(Some(settings_file.clone())));
    gate.belongs_to(&ben);
    let on = (engine.clone(), gate.clone());
    let secret = |given: &str| json!({ "password": given }).to_string(); // leak-gate: allow form field name, no secret

    // Choosing the first password: nobody's with a wrong code, Ben's once it worked.
    let code = gate.open_setup().unwrap();
    let choose = |code: &str| {
        let body = json!({"code": code, "password": page_password()}).to_string(); // leak-gate: allow test password, no secret
        ask(&on, Peer::Away, "POST /api/setup", "", &body)
    };
    assert!(choose("guess").starts_with("HTTP/1.1 403"));
    assert_eq!(who_did(&engine, "page.password_chosen"), [""; 0]);
    assert!(choose(&code).starts_with("HTTP/1.1 200"));
    assert_eq!(who_did(&engine, "page.password_chosen"), [ben.as_str()]);

    // Signing in, the same; and what the browser says of itself is kept in our words alone.
    let sign_in = |given: &str| {
        let head = "User-Agent: Mozilla/5.0 (X11; Linux) <mine> Firefox/140.0\r\n";
        ask(&on, Peer::Away, "POST /api/signin", head, &secret(given))
    };
    assert!(sign_in(&made_up()).starts_with("HTTP/1.1 401"));
    assert_eq!(who_did(&engine, "page.sign_in"), [""; 0]);
    let answer = sign_in(page_password());
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert_eq!(who_did(&engine, "page.sign_in"), [ben.as_str()]);
    let kept = password::sessions_file_for(Some(&settings_file)).unwrap(); // leak-gate: allow password module call, no secret
    let lines = std::fs::read_to_string(&kept).unwrap();
    assert!(lines.contains("Firefox on Linux\n") && !lines.contains("mine"));

    let token = answer.split_once(&format!("{COOKIE}=")).unwrap().1;
    let token = token.split_once(';').unwrap().0;
    let with = Request::with_cookie(token);
    let without = Request::empty();
    let who = |req: &Request, by_sign_in: bool| person_of(&engine, &gate, req, by_sign_in).unwrap();
    assert_eq!(
        (who(&with, true), who(&without, true)),
        (ben.clone(), String::new())
    );
    assert_eq!(
        (who(&with, false), who(&without, false)),
        (ada.clone(), ada.clone()),
        "a browser on this computer is Ada's"
    );
    let cookie = format!("Cookie: {COOKIE}={token}\r\n");
    let state = |peer: Peer| ask(&on, peer, "GET /api/signin", &cookie, "");
    assert!(state(Peer::Away).contains("\"signed_in\":true"));

    // Another sign-in, that is signed out: Ben's too.
    let other = sign_in(page_password());
    let other = other.split_once(&format!("{COOKIE}=")).unwrap().1;
    let other = format!("Cookie: {COOKIE}={}\r\n", other.split_once(';').unwrap().0);
    ask(&on, Peer::Away, "POST /api/signout", &other, "{}");
    assert_eq!(who_did(&engine, "page.sign_out"), [ben.as_str()]);

    // Removed: the sign-in has ended, also in the file, and the right password lets nobody in.
    let removed = |ts: i64| {
        db.execute(
            "UPDATE people SET removed_ts = ?1 WHERE id = ?2",
            (ts, &ben),
        )
        .unwrap()
    };
    removed(5);
    assert!(state(Peer::Away).contains("password_set"));
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "");
    let answer = sign_in(page_password());
    assert!(answer.starts_with("HTTP/1.1 403") && answer.contains("was removed"));
    assert_eq!(who_did(&engine, "page.sign_in").len(), 2);
    assert!(state(Peer::Me).contains("\"signed_in\":true"));
    removed(0);
    assert!(!state(Peer::Away).contains("signed_in"), "it stays ended");
}

/// An engine with a page password that is its own person's, a browser signed in with it (its cookie line), and a
/// connection to the database beside the engine's.
fn signed_in_here(
    dir: &std::path::Path,
) -> ((Arc<Engine>, Arc<Gate>), String, rusqlite::Connection) {
    let engine = crate::engine::tests::engine_in(dir, "");
    let settings_file = dir.join("page").join("config.toml");
    password::choose(Some(&settings_file), page_password()).unwrap(); // leak-gate: allow password module call, no secret
    let gate = Arc::new(Gate::new(Some(settings_file)));
    gate.belongs_to(&engine.own_person);
    let account = gate.account().unwrap().unwrap();
    let token = gate
        .sign_in(page_password(), &account, "192.0.2.1", now())
        .unwrap();
    let db = rusqlite::Connection::open(crate::paths::db_file(&engine.home)).unwrap();
    db.busy_timeout(Duration::from_secs(10)).unwrap();
    let cookie = format!("Cookie: {COOKIE}={token}\r\n");
    ((engine, gate), cookie, db)
}

/// What a JSON answer says.
fn said(answer: &str) -> Value {
    serde_json::from_str(answer.split_once("\r\n\r\n").unwrap().1).unwrap()
}

/// The cookie line that a browser sends from this answer on, when it sets one.
fn cookie_set(answer: &str) -> Option<String> {
    let token = answer.split_once(&format!("{COOKIE}="))?.1;
    let token = token.split_once(';')?.0;
    Some(format!("Cookie: {COOKIE}={token}\r\n"))
}

/// The person's own sign-ins and their password, asked as the page asks: seen, one ended, all others ended, and changed.
#[test]
fn a_person_sees_and_ends_their_sign_ins_and_changes_the_password() {
    let dir = testdir::TestDir::new("wr", "api-own-sign-ins");
    let (on, mine, _db) = signed_in_here(&dir);
    let engine = on.0.clone();
    let own = engine.own_person.clone();
    let sign_in = |given: &str| {
        let head = "User-Agent: Mozilla/5.0 (X11; Linux) <mine> Firefox/140.0\r\n";
        let body = json!({"password": given}).to_string(); // leak-gate: allow form field name, no secret
        ask(&on, Peer::Away, "POST /api/signin", head, &body)
    };
    let away = |path: &str, cookie: &str, body: Value| {
        let line = format!("POST {path}");
        ask(&on, Peer::Away, &line, cookie, &body.to_string())
    };
    let phone = cookie_set(&sign_in(page_password())).unwrap();
    let tablet = cookie_set(&sign_in(page_password())).unwrap();
    let holds =
        |cookie: &str| ask(&on, Peer::Away, "GET /api/state", cookie, "").contains(" 200 OK");
    let list = |cookie: &str| said(&away("/api/sign-ins", cookie, json!({})));
    let id_of = |cookie: &str| {
        let all = list(cookie)["sign_ins"].as_array().unwrap().clone();
        let this = all.iter().find(|s| s["this"] == true).unwrap();
        this["id"].as_str().unwrap().to_string()
    };
    let code = |answer: &str| answer[9..12].parse::<u16>().unwrap();

    // Refused without a sign-in, and to another site's page, as every request is.
    let new = made_up();
    let paths = [
        ("/api/sign-ins", json!({})),
        ("/api/sign-ins/end", json!({"id": id_of(&phone)})),
        ("/api/sign-ins/end-others", json!({})),
        ("/api/password", json!({"now": page_password(), "new": new})), // leak-gate: allow test password, no secret
    ];
    for (path, body) in &paths {
        assert_eq!(code(&away(path, "", body.clone())), 401, "{path}");
        let made = format!("Cookie: {COOKIE}={}\r\n", made_up());
        assert_eq!(code(&away(path, &made, body.clone())), 401, "{path}");
        for other in [
            "Origin: https://evil.example\r\n",
            "Sec-Fetch-Site: cross-site\r\n",
        ] {
            let head = format!("{mine}{other}");
            assert_eq!(code(&away(path, &head, body.clone())), 403, "{path}");
        }
        // Only as a POST.
        let get = ask(&on, Peer::Away, &format!("GET {path}"), &mine, "");
        assert_eq!(code(&get), 404, "{path}: {get}");
    }
    assert!(holds(&mine) && holds(&phone) && holds(&tablet));

    // One ended, by its name in the list; its page is told that it is signed out.
    let all = list(&mine);
    assert_eq!(all["password"], true);
    assert_eq!(all["sign_ins"].as_array().unwrap().len(), 3);
    assert_eq!(all["sign_ins"][0]["this"], true);
    assert_eq!(all["sign_ins"][1]["device"], "Firefox on Linux");
    let end = |id: &str| away("/api/sign-ins/end", &mine, json!({ "id": id }));
    let phones = id_of(&phone);
    assert_eq!(code(&end(&phones)), 200);
    assert!(!holds(&phone) && holds(&tablet) && holds(&mine));
    let gone = end(&phones);
    assert!(code(&gone) == 404 && gone.contains("ended already"));
    assert_eq!(code(&end(&id_of(&mine))), 409);

    assert_eq!(
        code(&away("/api/sign-ins/end-others", &mine, json!({}))),
        200
    );
    assert!(!holds(&tablet) && holds(&mine));
    assert_eq!(
        code(&away("/api/sign-ins/end-others", &mine, json!({}))),
        404
    );

    // The password: refused with a wrong one of now, with one that could not be sent at the sign-in, and with a bad body.
    let change = |cookie: &str, now: &str, new: &str| {
        away("/api/password", cookie, json!({"now": now, "new": new}))
    };
    let phone = cookie_set(&sign_in(page_password())).unwrap();
    assert_eq!(code(&change(&mine, &made_up(), &new)), 401);
    assert_eq!(code(&change(&mine, page_password(), &new[..14])), 400);
    let long = new.repeat(1000);
    let refused = change(&mine, page_password(), &long);
    assert!(code(&refused) == 400 && refused.contains("too long"));
    for bad in [
        json!({}),
        json!({"now": page_password()}),
        json!({"person_id": own}),
    ] {
        assert_eq!(code(&away("/api/password", &mine, bad)), 400);
    }
    assert!(holds(&mine) && holds(&phone));
    assert_eq!(who_did(&engine, "page.password_changed"), [""; 0]);

    // Changed: this browser goes on with another sign-in, the old one and the phone's are over.
    let answer = change(&mine, page_password(), &new);
    assert!(code(&answer) == 200 && said(&answer)["signed_in"] == true);
    assert!(answer.contains("HttpOnly; SameSite=Strict"));
    let next = cookie_set(&answer).expect("a new cookie");
    assert!(next != mine && holds(&next) && !holds(&mine) && !holds(&phone));
    assert_eq!(code(&sign_in(page_password())), 401);
    let phone = sign_in(&new);
    assert_eq!(code(&phone), 200);

    // On this computer: the same list with no browser of its own in it, and the password of now is asked too.
    let here = |path: &str, body: Value| {
        ask(
            &on,
            Peer::Me,
            &format!("POST {path}"),
            "",
            &body.to_string(),
        )
    };
    let all = said(&here("/api/sign-ins", json!({})))["sign_ins"].clone();
    let all = all.as_array().unwrap();
    assert!(all.len() == 2 && all.iter().all(|s| s["this"] == false));
    let newer = made_up();
    let wrong = json!({"now": page_password(), "new": newer});
    assert_eq!(code(&here("/api/password", wrong)), 401);
    let answer = here("/api/password", json!({"now": new, "new": newer}));
    assert!(code(&answer) == 200 && said(&answer)["signed_in"] == false);
    assert_eq!(cookie_set(&answer), None);
    assert!(!holds(&next));

    // The record says who, and what on, and holds nothing to sign in with: nor does any answer.
    for (action, times) in [
        ("page.password_changed", 2),
        ("page.sign_in_ended", 1),
        ("page.other_sign_ins_ended", 1),
    ] {
        assert_eq!(who_did(&engine, action), vec![own.clone(); times]);
    }
    let written = engine
        .record_entries(None, None, usize::MAX)
        .unwrap()
        .to_string();
    assert!(written.contains("Firefox on Linux"));
    let token = |cookie: &str| cookie.trim_end().rsplit_once('=').unwrap().1.to_string();
    let shown = all.iter().map(|s| s.to_string()).collect::<String>();
    for cookie in [&mine, &next] {
        let token = token(cookie);
        let kept = ledger::hex::hex(&password::fingerprint(&token)); // leak-gate: allow password module call, no secret
        for secret in [&token, &kept, &new, &newer, page_password()] {
            assert!(!written.contains(secret) && !shown.contains(secret));
        }
    }
}

/// The password of now is one more place to guess at, with the tries of the sign-in. The right one is not looked at then.
#[test]
fn a_stolen_sign_in_guesses_the_password_no_more_often_than_a_stranger() {
    let dir = testdir::TestDir::new("wr", "api-own-guess");
    let (on, mine, _db) = signed_in_here(&dir);
    let change = |now: &str| {
        let body = json!({"now": now, "new": made_up()}).to_string();
        let answer = ask(&on, Peer::Away, "POST /api/password", &mine, &body);
        answer[9..12].to_string()
    };
    for _ in 0..TRIES_PER_MINUTE {
        assert_eq!(change(&made_up()), "401");
    }
    assert_eq!(change(page_password()), "429");
    let body = json!({"password": page_password()}).to_string(); // leak-gate: allow test password, no secret
    let answer = ask(&on, Peer::Away, "POST /api/signin", "", &body);
    assert!(answer.starts_with("HTTP/1.1 429"), "{answer}");
}

/// The page's password is Ben's, and Ada runs the computer: his sign-ins are not hers to see or end, nor his password hers
/// to change, though she knew it.
#[test]
fn somebody_elses_sign_ins_are_neither_shown_nor_ended() {
    let dir = testdir::TestDir::new("wr", "api-own-others");
    let engine = crate::engine::tests::engine_in(&dir, "");
    let db = rusqlite::Connection::open(crate::paths::db_file(&engine.home)).unwrap();
    let ben = crate::people::make(&db, None, false).unwrap();
    let settings_file = dir.join("page").join("config.toml");
    password::choose(Some(&settings_file), page_password()).unwrap(); // leak-gate: allow password module call, no secret
    let gate = Arc::new(Gate::new(Some(settings_file)));
    gate.belongs_to(&ben);
    let account = gate.account().unwrap().unwrap();
    let token = gate
        .sign_in(page_password(), &account, "192.0.2.1", now())
        .unwrap();
    let cookie = format!("Cookie: {COOKIE}={token}\r\n");
    let on = (engine, gate.clone());
    let bens = said(&ask(&on, Peer::Away, "POST /api/sign-ins", &cookie, "{}"));
    let id = &bens["sign_ins"][0]["id"];
    assert!(id.is_string(), "{bens}");

    let hers = |path: &str, body: Value| {
        // His cookie in her browser is nothing to go by: on this computer she is who runs it.
        ask(
            &on,
            Peer::Me,
            &format!("POST {path}"),
            &cookie,
            &body.to_string(),
        )
    };
    let shown = said(&hers("/api/sign-ins", json!({})));
    assert!(shown["sign_ins"] == json!([]) && shown["why"].is_string());
    for (path, body) in [
        ("/api/sign-ins/end", json!({"id": id})),
        ("/api/sign-ins/end-others", json!({})),
        (
            "/api/password",
            json!({"now": page_password(), "new": made_up()}),
        ), // leak-gate: allow test password, no secret
    ] {
        let answer = hers(path, body);
        assert!(answer.starts_with("HTTP/1.1 403"), "{path}: {answer}");
    }
    assert!(gate.holds(&token, &account, now()));
}

/// With no password there is nothing to sign in with, to end or to change.
#[test]
fn with_no_password_there_is_nothing_to_end_or_change() {
    let dir = testdir::TestDir::new("wr", "api-own-none");
    let engine = crate::engine::tests::engine_in(&dir, "");
    let gate = Arc::new(Gate::new(Some(dir.join("page").join("config.toml"))));
    gate.belongs_to(&engine.own_person);
    let on = (engine, gate);
    let here = |path: &str, body: Value| {
        ask(
            &on,
            Peer::Me,
            &format!("POST {path}"),
            "",
            &body.to_string(),
        )
    };
    let shown = said(&here("/api/sign-ins", json!({})));
    assert_eq!(shown, json!({"password": false, "sign_ins": []}));
    let new = json!({"now": "", "new": made_up()});
    assert!(here("/api/password", new).starts_with("HTTP/1.1 409"));
    assert!(!dir.join("page").join("page-password").exists());
}

/// A POST from another computer, with these head lines.
fn away(on: &(Arc<Engine>, Arc<Gate>), path: &str, head: &str, body: Value) -> String {
    ask(
        on,
        Peer::Away,
        &format!("POST {path}"),
        head,
        &body.to_string(),
    )
}

fn code_of(answer: &str) -> u16 {
    answer[9..12].parse().unwrap()
}

/// Not without a sign-in, nor for another site's page, nor with the sign-in alone; on this computer too.
#[test]
fn a_backup_code_is_made_and_deleted_only_with_the_password() {
    let dir = testdir::TestDir::new("wr", "api-code-who");
    let (on, mine, _db) = signed_in_here(&dir);
    let right = json!({"now": page_password()});
    for path in ["/api/backup-code/make", "/api/backup-code/delete"] {
        assert_eq!(code_of(&away(&on, path, "", right.clone())), 401);
        let evil = format!("{mine}Origin: https://evil.example\r\n");
        assert_eq!(code_of(&away(&on, path, &evil, right.clone())), 403);
        assert_eq!(code_of(&away(&on, path, &mine, json!({}))), 401);
        let (line, wrong) = (format!("POST {path}"), json!({"now": made_up()}));
        let here = ask(&on, Peer::Me, &line, "", &wrong.to_string());
        assert_eq!(code_of(&here), 401, "{path}");
        assert_eq!(
            code_of(&ask(&on, Peer::Away, &format!("GET {path}"), &mine, "")),
            404
        );
    }
    let shown = said(&away(&on, "/api/sign-ins", &mine, json!({})));
    assert!(shown["backup_code"].is_null() && shown["changed_with_code"].is_null());
}

/// The backup code asked for as the page asks: made with the password of now, used by a browser that is not signed in, a new
/// one with every new password, and deleted. No answer has it but the one that hands it out, and the record has none.
#[test]
fn a_backup_code_is_made_used_and_deleted() {
    let dir = testdir::TestDir::new("wr", "api-code");
    let (on, mine, _db) = signed_in_here(&dir);
    let engine = on.0.clone();
    let own = engine.own_person.clone();
    let (make, delete, uses) = (
        "/api/backup-code/make",
        "/api/backup-code/delete",
        "/api/signin/backup-code",
    );
    let list = |cookie: &str| said(&away(&on, "/api/sign-ins", cookie, json!({})));
    let holds =
        |cookie: &str| ask(&on, Peer::Away, "GET /api/state", cookie, "").contains(" 200 OK");
    let right = json!({"now": page_password()});
    let code_in = |answer: &str| said(answer)["code"].as_str().unwrap().to_string();

    // Whoever is not signed in is told the same with a code as without.
    let guess = || {
        let body = json!({"code": made_up(), "new": made_up()});
        away(&on, uses, "", body)
    };
    let without = guess();
    let answer = away(&on, make, &mine, right.clone());
    assert!(
        code_of(&answer) == 200 && answer.contains("Cache-Control: no-store"),
        "{answer}"
    );
    let first = code_in(&answer);
    assert_eq!(guess(), without);
    assert!(code_of(&without) == 401 && cookie_set(&without).is_none());
    let state = ask(&on, Peer::Away, "GET /api/signin", "", "");
    assert_eq!(said(&state), json!({"password_set": true}));
    assert!(list(&mine)["backup_code"].is_i64());

    // Used, in small letters and without its dashes, from a page of its own address only.
    let new = made_up();
    let body = json!({"code": first.to_lowercase().replace('-', " "), "new": new});
    let evil = "Origin: https://evil.example\r\n";
    assert_eq!(code_of(&away(&on, uses, evil, body.clone())), 403);
    let head = "User-Agent: Mozilla/5.0 (X11; Linux) <mine> Firefox/140.0\r\n";
    let answer = away(&on, uses, head, body);
    assert_eq!(code_of(&answer), 200, "{answer}");
    assert!(answer.contains("HttpOnly; SameSite=Strict") && answer.contains("no-store"));
    let second = code_in(&answer);
    let phone = cookie_set(&answer).unwrap();
    assert!(holds(&phone) && !holds(&mine) && second != first);
    let sign_in = |given: &str| {
        let body = json!({"password": given}); // leak-gate: allow form field name, no secret
        code_of(&away(&on, "/api/signin", "", body))
    };
    assert_eq!((sign_in(page_password()), sign_in(&new)), (401, 200));
    let old = json!({"code": first, "new": made_up()});
    assert_eq!(code_of(&away(&on, uses, "", old)), 401);
    let shown = list(&phone);
    assert!(shown["changed_with_code"].is_i64() && shown["backup_code"].is_i64());

    // A new password on the page brings a new code too, which is deleted again.
    let newer = made_up();
    let body = json!({"now": new, "new": newer});
    let answer = away(&on, "/api/password", &phone, body);
    let third = code_in(&answer);
    let phone = cookie_set(&answer).unwrap();
    let used = away(&on, delete, &phone, json!({"now": newer}));
    assert_eq!(said(&used), json!({"ok": true}));
    let shown = list(&phone);
    assert!(shown["backup_code"].is_null() && shown["changed_with_code"].is_i64());
    let gone = away(&on, delete, &phone, json!({"now": newer}));
    assert_eq!(code_of(&gone), 404);
    let answer = away(
        &on,
        "/api/password",
        &phone,
        json!({"now": newer, "new": made_up()}),
    );
    assert!(
        said(&answer)["code"].is_null(),
        "who has none is given none"
    );

    for action in [
        "page.backup_code_made",
        "page.password_by_code",
        "page.backup_code_deleted",
    ] {
        assert_eq!(who_did(&engine, action), vec![own.clone()], "{action}");
    }
    let written = engine
        .record_entries(None, None, usize::MAX)
        .unwrap()
        .to_string();
    assert!(written.contains("Firefox on Linux") && !written.contains("<mine>"));
    let kept = std::fs::read_to_string(dir.join("page").join("page-password")).unwrap();
    for code in [&first, &second, &third] {
        for secret in [code.to_string(), code.replace('-', "")] {
            assert!(!written.contains(&secret) && !shown.to_string().contains(&secret));
            assert!(!kept.contains(&secret));
        }
    }
}

/// Wrong codes and wrong passwords of one address are one count.
#[test]
fn a_backup_code_is_guessed_no_more_often_than_the_password() {
    let dir = testdir::TestDir::new("wr", "api-code-guess");
    let (on, _mine, _db) = signed_in_here(&dir);
    let made = on.1.make_backup_code(
        signin::Asks {
            person: &on.0.own_person,
            token: None,
        },
        page_password(),
        "192.0.2.1",
        now(),
        |_| Ok(()),
    );
    let guess = |code: &str| {
        let body = json!({"code": code, "new": made_up()});
        code_of(&away(&on, "/api/signin/backup-code", "", body))
    };
    let sign_in = |given: &str| {
        let body = json!({"password": given}); // leak-gate: allow form field name, no secret
        code_of(&away(&on, "/api/signin", "", body))
    };
    for n in 0..TRIES_PER_MINUTE {
        let wrong = made_up();
        let code = if n % 2 == 0 {
            guess(&wrong)
        } else {
            sign_in(&wrong)
        };
        assert_eq!(code, 401);
    }
    assert_eq!(
        (guess(&made.unwrap()), sign_in(page_password())),
        (429, 429)
    );
}

/// What was written down and then not saved, or not written at all, changed nothing: the code still opens, and the page does
/// not say that the password was changed with one.
#[test]
fn a_backup_code_that_changed_nothing_still_holds() {
    let dir = testdir::TestDir::new("wr", "api-code-record");
    let (on, mine, _db) = signed_in_here(&dir);
    let right = json!({"now": page_password()});
    let made = away(&on, "/api/backup-code/make", &mine, right.clone());
    let code = said(&made)["code"].as_str().unwrap().to_string();
    let used = || {
        let body = json!({"code": code, "new": made_up()});
        away(&on, "/api/signin/backup-code", "", body)
    };
    let list = || said(&away(&on, "/api/sign-ins", &mine, json!({})));
    let before = list();

    let file = on.0.home.join("record").join("ledger.ndjson");
    let aside = file.with_extension("aside");
    std::fs::rename(&file, &aside).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert_eq!(code_of(&used()), 500);
    for path in ["/api/backup-code/make", "/api/backup-code/delete"] {
        let answer = away(&on, path, &mine, right.clone());
        assert!(code_of(&answer) == 500 && !answer.contains("\"code\""));
    }
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&aside, &file).unwrap();

    // The new password cannot be written: a folder that is not empty is where it is written first.
    let name = format!(".page-password.{}.new", std::process::id());
    let place = dir.join("page").join(name);
    std::fs::create_dir_all(place.join("in the way")).unwrap();
    let answer = used();
    assert!(code_of(&answer) == 500 && answer.contains("as it was"));
    std::fs::remove_dir_all(&place).unwrap();
    assert_eq!(who_did(&on.0, "page.password_not_saved").len(), 1);
    assert_eq!(list(), before);
    assert_eq!(code_of(&used()), 200);
}

/// With no password there is nothing to make a code for, and a code opens nothing.
#[test]
fn with_no_password_there_is_no_backup_code() {
    let dir = testdir::TestDir::new("wr", "api-code-none");
    let engine = crate::engine::tests::engine_in(&dir, "");
    let gate = Arc::new(Gate::new(Some(dir.join("page").join("config.toml"))));
    gate.belongs_to(&engine.own_person);
    let on = (engine, gate);
    let body = json!({"now": made_up()}).to_string();
    let made = ask(&on, Peer::Me, "POST /api/backup-code/make", "", &body);
    assert_eq!(code_of(&made), 409);
    on.1.open_setup().unwrap();
    let body = json!({"code": made_up(), "new": made_up()});
    let used = away(&on, "/api/signin/backup-code", "", body);
    assert_eq!(code_of(&used), 401);
    assert!(!dir.join("page").join("page-password").exists());
}

/// While the record cannot take the step, nothing ends and the password stays.
#[test]
fn what_cannot_be_written_to_the_record_ends_and_changes_nothing() {
    let dir = testdir::TestDir::new("wr", "api-own-record");
    let (on, mine, _db) = signed_in_here(&dir);
    let account = on.1.account().unwrap().unwrap();
    let other = on.1.sign_in(page_password(), &account, "192.0.2.1", now());
    let other = other.unwrap();
    // The record's file, for this moment, is one nobody can write to: a folder.
    let file = on.0.home.join("record").join("ledger.ndjson");
    let aside = file.with_extension("aside");
    std::fs::rename(&file, &aside).unwrap();
    std::fs::create_dir(&file).unwrap();
    for (path, body) in [
        ("/api/sign-ins/end-others", json!({})),
        (
            "/api/password",
            json!({"now": page_password(), "new": made_up()}),
        ), // leak-gate: allow test password, no secret
    ] {
        let line = format!("POST {path}");
        let answer = ask(&on, Peer::Away, &line, &mine, &body.to_string());
        assert!(
            answer.starts_with("HTTP/1.1 500") && answer.contains("nothing was changed"),
            "{path}: {answer}"
        );
    }
    assert_eq!(on.1.account().unwrap().unwrap().hash, account.hash);
    assert!(on.1.holds(&other, &account, now()));
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&aside, &file).unwrap();
}

/// A read that fails for a moment says nothing of the person: the request is told to try again, never that the sign-in
/// ended, and the sign-in is there when it can be read again.
#[test]
fn a_request_whose_person_cannot_be_read_just_now_is_told_to_try_again() {
    let dir = testdir::TestDir::new("wr", "api-cannot-tell");
    let (on, cookie, db) = signed_in_here(&dir);
    let read = |fails: bool| {
        let (from, to) = match fails {
            true => ("people", "aside"),
            false => ("aside", "people"),
        };
        db.execute_batch(&format!("ALTER TABLE {from} RENAME TO {to}"))
            .unwrap();
    };
    read(true);
    for path in ["/", "/api/state", "/api/signin", "/api/events"] {
        let answer = ask(&on, Peer::Away, &format!("GET {path}"), &cookie, "");
        assert!(answer.starts_with("HTTP/1.1 503"), "{path}: {answer}");
        assert!(answer.contains("try again") && answer.contains("Retry-After: "));
        assert!(!answer.contains("Set-Cookie") && !answer.contains("password_set"));
    }
    // Nor is anybody let in with the right password, and a browser with no sign-in still gets the page to sign in on.
    let body = json!({"password": page_password()}).to_string(); // leak-gate: allow test password, no secret
    let answer = ask(&on, Peer::Away, "POST /api/signin", "", &body);
    assert!(answer.starts_with("HTTP/1.1 503") && answer.contains("try again"));
    assert_eq!(who_did(&on.0, "page.sign_in"), [""; 0]);
    let answer = ask(&on, Peer::Away, "GET /api/signin", "", "");
    assert!(answer.contains("\"password_set\":true"), "{answer}");
    assert!(ask(&on, Peer::Me, "GET /api/signin", "", "").starts_with("HTTP/1.1 200"));
    read(false);
    let answer = ask(&on, Peer::Away, "GET /api/signin", &cookie, "");
    assert!(answer.contains("\"signed_in\":true"), "{answer}");
}

/// The live updates themselves, as `handle` opens them for a signed-in browser: they wait while it cannot be told whether
/// the person may see them, miss nothing, and end when the person is removed.
#[test]
fn the_live_updates_wait_while_it_cannot_be_told_and_end_for_a_removed_person() {
    let dir = testdir::TestDir::new("wr", "api-live-person");
    let (on, cookie, db) = signed_in_here(&dir);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut browser = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let head = format!("GET /api/events HTTP/1.1\r\nHost: workroom.example.test\r\n{cookie}\r\n");
    browser.write_all(head.as_bytes()).unwrap();
    let tcp = listener.accept().unwrap().0;
    let (engine, gate) = on.clone();
    let served = std::thread::spawn(move || handle(engine, gate, tcp, Peer::Away, 1, None));
    let mut got = String::new();
    let mut read_until = |word: &str| {
        browser
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        while !got.contains(word) {
            let more = next_event(&mut browser);
            assert!(!more.is_empty(), "it ended before {word}: {got}");
            got.push_str(&more);
        }
        std::mem::take(&mut got)
    };
    let say = |text: &str| on.0.emit(0, 0, "note", json!({"text": text}));
    say("the first");
    let opened = read_until("the first");
    assert!(opened.starts_with("HTTP/1.1 200"), "{opened}");

    db.execute_batch("ALTER TABLE people RENAME TO aside")
        .unwrap();
    say("the second");
    // Nothing is sent, for longer than the stream goes without asking, and it does not end.
    browser
        .set_read_timeout(Some(Duration::from_millis(1500)))
        .unwrap();
    let nothing = read_once(&mut browser, &mut [0u8; 256]).unwrap_err().kind();
    assert!(matches!(
        nothing,
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    ));
    db.execute_batch("ALTER TABLE aside RENAME TO people")
        .unwrap();
    browser
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut got = String::new();
    // To the end of that event: nothing of it is left for what is read next.
    while !(got.contains("the second") && got.ends_with("\n\n")) {
        let more = next_event(&mut browser);
        assert!(!more.is_empty(), "it ended: {got}");
        got.push_str(&more);
    }

    db.execute("UPDATE people SET removed_ts = 5", []).unwrap();
    say("not for them");
    // Nothing but the end: a stream that went on would say this, or a keep-alive, first.
    let rest = next_event(&mut browser);
    assert_eq!(rest, "", "it goes on for a removed person");
    served.join().unwrap();
}

/// The account's file names somebody of another data folder: nobody signs in here, the words say what to do, and once the
/// file is deleted the password is the person's here, with no start between.
#[test]
fn an_account_of_another_data_folders_person_lets_nobody_in_until_its_file_is_deleted() {
    let dir = testdir::TestDir::new("wr", "api-strange");
    let ((engine, gate), cookie, _db) = signed_in_here(&dir);
    let whose = dir.join("page").join("page-account");
    let elsewhere = signin::SignIns::new(Some(dir.join("page").join("config.toml")));
    std::fs::remove_file(&whose).unwrap();
    elsewhere.belongs_to("ben");
    let named = std::fs::read(&whose).unwrap();
    let on = (engine.clone(), gate.clone());
    let sign_in = || {
        let body = json!({"password": page_password()}).to_string(); // leak-gate: allow test password, no secret
        ask(&on, Peer::Away, "POST /api/signin", "", &body)
    };
    for (peer, path) in [
        (Peer::Away, "/"),
        (Peer::Away, "/api/state"),
        (Peer::Away, "/api/signin"),
        (Peer::Here, "/"),
    ] {
        let answer = ask(&on, peer, &format!("GET {path}"), &cookie, "");
        assert!(
            answer.starts_with("HTTP/1.1 403") && answer.contains(crate::people::STRANGE),
            "{path}: {answer}"
        );
    }
    assert!(sign_in().starts_with("HTTP/1.1 403"));
    // Nor when the file was changed while the password was being checked, nor a browser signed in at the other folder's
    // Workroom, whose sign-in is not this one's to end.
    let changed = let_in(&engine, "ben", "page.sign_in", json!({})).unwrap_err();
    assert_eq!(changed, (403, crate::people::STRANGE.to_string()));
    let bens = gate.account().unwrap().unwrap();
    let token = gate.sign_in(page_password(), &bens, "192.0.2.1", now());
    let with = Request::with_cookie(&token.unwrap());
    assert_eq!(person_of(&engine, &gate, &with, true).unwrap(), "");
    assert!(gate.signed_in(&with, &bens, now()));
    // Nor with a setup link, where the password is gone.
    let password_file = dir.join("page").join("page-password");
    let kept = std::fs::read(&password_file).unwrap();
    std::fs::remove_file(&password_file).unwrap();
    let code = gate.open_setup().unwrap();
    let body = json!({"code": code, "password": page_password()}).to_string(); // leak-gate: allow test password, no secret
    let answer = ask(&on, Peer::Away, "POST /api/setup", "", &body);
    assert!(answer.starts_with("HTTP/1.1 403") && !password_file.exists());
    std::fs::write(&password_file, kept).unwrap();

    assert!(ask(&on, Peer::Me, "GET /api/signin", "", "").starts_with("HTTP/1.1 200"));
    assert_eq!(std::fs::read(&whose).unwrap(), named, "no file is changed");
    assert_eq!(who_did(&engine, "page.sign_in"), [""; 0]);

    std::fs::remove_file(&whose).unwrap();
    let answer = ask(&on, Peer::Away, "GET /api/signin", &cookie, "");
    assert!(answer.contains("\"signed_in\":true"), "{answer}");
    assert!(sign_in().starts_with("HTTP/1.1 200"));
    let own = engine.own_person.as_str();
    assert_eq!(who_did(&engine, "page.sign_in"), [own]);
    assert_eq!(gate.person().unwrap(), own);
    assert!(std::fs::read_to_string(&whose).unwrap().starts_with(own));
}

/// Nobody is let in from elsewhere while a file is damaged, and the page says why; this computer's own browser goes on.
#[test]
fn a_damaged_file_lets_nobody_in_and_the_page_says_why() {
    let dir = testdir::TestDir::new("wr", "api-damaged");
    let engine = crate::engine::tests::engine_in(&dir, "");
    let settings_file = dir.join("page").join("config.toml");
    password::choose(Some(&settings_file), page_password()).unwrap(); // leak-gate: allow password module call, no secret
    let gate = Arc::new(Gate::new(Some(settings_file.clone())));
    gate.belongs_to(&engine.own_person);
    let account = gate.account().unwrap().unwrap();
    let token = gate
        .sign_in(page_password(), &account, "192.0.2.1", now())
        .unwrap();
    let cookie = format!("Cookie: {COOKIE}={token}\r\n");
    let on = (engine.clone(), gate.clone());
    let signed_in =
        || ask(&on, Peer::Away, "GET /api/signin", &cookie, "").contains("\"signed_in\":true");
    for name in ["page-password", "page-account"] {
        assert!(signed_in());
        let file = settings_file.with_file_name(name);
        let whole = std::fs::read(&file).unwrap();
        std::fs::write(&file, "x").unwrap();
        for (peer, path) in [
            (Peer::Away, "/"),
            (Peer::Away, "/api/state"),
            (Peer::Away, "/api/signin"),
            (Peer::Here, "/"),
        ] {
            let answer = ask(&on, peer, &format!("GET {path}"), &cookie, "");
            assert!(
                answer.starts_with("HTTP/1.1 403") && answer.contains(name),
                "{path}: {answer}"
            );
        }
        let body = json!({"password": page_password()}).to_string(); // leak-gate: allow test password, no secret
        let answer = ask(&on, Peer::Away, "POST /api/signin", "", &body);
        assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
        assert!(ask(&on, Peer::Me, "GET /api/signin", "", "").starts_with("HTTP/1.1 200"));
        std::fs::write(&file, whole).unwrap();
    }
    assert!(signed_in(), "whole again, it goes on");
    std::fs::remove_file(settings_file.with_file_name("page-password")).unwrap();
    let answer = ask(&on, Peer::Away, "GET /", &cookie, "");
    assert!(answer.starts_with("HTTP/1.1 403") && answer.contains("has no page password"));
}

#[test]
fn wrong_setup_codes_are_checked_only_so_often() {
    let gate = Gate::new(None);
    let code = gate.open_setup().unwrap();
    let t0 = 1_000_000;
    for i in 0..TRIES_PER_MINUTE {
        assert_eq!(
            gate.set_up("guess", page_password(), "192.0.2.1", t0 + i as i64, || Ok(
                ()
            ))
            .unwrap_err()
            .0,
            403
        );
    }
    assert_eq!(
        gate.set_up(&code, page_password(), "192.0.2.1", t0 + 10, || Ok(()))
            .unwrap_err()
            .0,
        429
    );
}

#[test]
fn the_setup_link_names_an_address_others_can_reach() {
    let given: IpAddr = "192.0.2.20".parse().unwrap();
    assert_eq!(outward(given), Some(given));
    if let Some(ip) = outward(IpAddr::V4(Ipv4Addr::UNSPECIFIED)) {
        assert!(!ip.is_loopback() && !ip.is_unspecified(), "{ip}");
    }
}

#[test]
fn a_session_cookie_is_kept_from_scripts_and_other_sites() {
    let c = session_cookie(&req("POST", &[]), "abc");
    assert!(
        c.starts_with(
            "Set-Cookie: workroom_session=abc; Path=/; HttpOnly; SameSite=Strict; Max-Age="
        ),
        "{c}"
    );
    assert!(!c.contains("Secure"));
    let c = session_cookie(&req("POST", &[("x-forwarded-proto", "https")]), "abc");
    assert!(c.contains("; Secure"), "{c}");
    assert!(session_cookie(&req("POST", &[]), "").contains("Max-Age=0"));
}

#[test]
fn the_page_gets_a_fresh_nonce_that_only_style_elements_may_use() {
    let (page, rules) = page_with_nonce("abc123");
    assert!(page.contains(r#"<meta name="csp-nonce" content="abc123">"#));
    assert!(!page.contains("__CSP_NONCE__"));
    // And which page it is, for a tab left open across an update.
    let build = format!(r#"<meta name="page-build" content="{}">"#, page_build());
    assert!(page.contains(&build) && page_build().len() == 16, "{build}");
    assert!(rules.contains("style-src-elem 'self' 'nonce-abc123';"));
    assert!(
        rules.contains("style-src 'self';"),
        "inline style attributes stay refused"
    );
    assert!(
        rules.contains("script-src 'self';"),
        "scripts never take the nonce"
    );
    assert!(!rules.contains("unsafe"));
}

#[test]
fn a_long_api_answer_goes_gzipped_to_a_browser_that_takes_it_and_a_short_one_as_it_is() {
    let r = |h: &[(&str, &str)]| req("GET", h);
    let gz = [("accept-encoding", "gzip, deflate, br")];
    // A task's view: its conversation runs long, and repeats itself.
    let long = json!({"events": (0..400).map(|i| json!({"id": i, "kind": "tool_result", "data": {"text": "Command exited with code 0."}})).collect::<Vec<_>>()});
    let plain = long.to_string();
    let (body, more) = json_reply(&r(&gz), &long);
    assert!(more.contains("Content-Encoding: gzip") && more.contains("Vary: Accept-Encoding"));
    assert!(
        body.len() < plain.len() / 5,
        "{} of {}",
        body.len(),
        plain.len()
    );
    let raw = miniz_oxide::inflate::decompress_to_vec(&body[10..body.len() - 8]).unwrap();
    assert_eq!(raw, plain.as_bytes());
    assert_eq!(
        body[body.len() - 8..body.len() - 4],
        crc32(plain.as_bytes()).to_le_bytes()
    );
    // Not to a client that does not say it takes gzip, nor one that says q=0.
    for h in [&[][..], &[("accept-encoding", "gzip;q=0")][..]] {
        let (body, more) = json_reply(&r(h), &long);
        assert!(!more.contains("gzip"));
        assert_eq!(body, plain.as_bytes());
    }
    // A short answer goes as it is: gzip would cost more than it saves.
    let (body, more) = json_reply(&r(&gz), &json!({"ok": true}));
    assert!(!more.contains("gzip"));
    assert_eq!(body, br#"{"ok":true}"#);
}

#[path = "../page_files.rs"]
mod page_files;

/// Is the real page in this program? A debug build without Node.js has a page that says it is not built. Where all
/// checks run (CI), it has to be the real one.
fn page_is_built() -> bool {
    let built = include!(concat!(env!("OUT_DIR"), "/page_built.rs"));
    assert!(
        built || std::env::var_os("CI").is_none(),
        "the page is not built: scripts/build_page.sh comes before the tests"
    );
    built
}

#[test]
fn a_built_page_that_is_missing_or_older_than_its_source_is_told_from_a_fresh_one() {
    use page_files::{look, Page, BUILT, SOURCE};
    use sha2::{Digest, Sha256};
    let dir = testdir::TestDir::new("workroom-page-files", "look");
    let top = dir.path();
    let put = |name: &str, text: &str| {
        let file = top.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    let line = |name: &str| {
        let sum = Sha256::digest(std::fs::read(top.join(name)).unwrap());
        format!("{}  {name}\n", ledger::hex::hex(&sum))
    };
    put("web-app/src/main.tsx", "one");
    put("web-app/package-lock.json", "{}");
    put("web-app/node_modules/p/index.js", "a package");
    put("web/design/theme.css", "blue");
    assert_eq!(look(top), Ok(Page::Missing("ui.js")));
    for file in BUILT {
        put(&format!("web/{file}"), "built");
    }
    assert_eq!(look(top), Ok(Page::Missing(SOURCE)));
    let source = [
        "web-app/package-lock.json",
        "web-app/src/main.tsx",
        "web/design/theme.css",
    ];
    let built = BUILT.map(|f| line(&format!("web/{f}"))).concat();
    put("web/ui-source.txt", &(source.map(line).concat() + &built));
    assert_eq!(look(top), Ok(Page::Fresh));
    // A package is no source of ours, and the server's other files are not the page's.
    put("web-app/node_modules/p/index.js", "another");
    put("web/signin.js", "other");
    assert_eq!(look(top), Ok(Page::Fresh));
    let older = |file: &str| Ok(Page::Older(file.to_string()));
    put("web-app/src/main.tsx", "two");
    assert_eq!(look(top), older("web-app/src/main.tsx"));
    put("web-app/src/main.tsx", "one");
    put("web-app/src/new.ts", "new");
    assert_eq!(look(top), older("web-app/src/new.ts"));
    std::fs::remove_file(top.join("web-app/src/new.ts")).unwrap();
    // Cut off while it was written, as on a full disk.
    put("web/ui.js", "bui");
    assert_eq!(look(top), older("web/ui.js"));
    put("web/ui.js", "built");
    std::fs::remove_file(top.join("web/design/theme.css")).unwrap();
    assert_eq!(look(top), older("web/design/theme.css"));
}

#[test]
fn the_pages_and_the_graph_a_visit_does_not_start_with_are_files_of_their_own_fetched_by_name() {
    if !page_is_built() {
        return;
    }
    assert_eq!(
        asset("/ui-graph.js"),
        Some(("text/javascript; charset=utf-8", UI_GRAPH_JS))
    );
    assert_eq!(
        asset("/ui-pages.js"),
        Some(("text/javascript; charset=utf-8", UI_PAGES_JS))
    );
    // Each is asked for beside the file that shows it, and takes what it shares from ui.js.
    assert!(UI_JS.contains("import(`./ui-pages.js`)"));
    assert!(UI_PAGES_JS.contains("import(`./ui-graph.js`)"));
    assert!(UI_PAGES_JS.contains("from\"./ui.js\""));
    assert!(UI_PAGES_JS.contains("Add account") && !UI_JS.contains("Add account"));
    assert!(UI_GRAPH_JS.contains("from\"./ui.js\""));
    assert!(UI_GRAPH_JS.contains("ReactFlow") || UI_GRAPH_JS.contains("react-flow"));
    assert!(!UI_JS.contains("react-flow__renderer"));
}

#[test]
fn the_pages_files_are_kept_and_sent_gzipped_to_a_browser_that_takes_it() {
    if !page_is_built() {
        return;
    }
    let r = |h: &[(&str, &str)]| req("GET", h);
    let (status, more, body) = kept_reply(&r(&[]), UI_JS);
    assert_eq!((status, body), (200, UI_JS.as_bytes()));
    assert!(!more.contains("gzip") && more.contains("Vary: Accept-Encoding"));
    let (status, more, gz) = kept_reply(&r(&[("accept-encoding", "gzip, deflate, br")]), UI_JS);
    assert_eq!(status, 200);
    assert!(more.contains("Content-Encoding: gzip"));
    assert!(
        gz.len() < UI_JS.len() / 2,
        "{} of {}",
        gz.len(),
        UI_JS.len()
    );
    assert_eq!(gz[..3], [0x1f, 0x8b, 8]);
    let raw = miniz_oxide::inflate::decompress_to_vec(&gz[10..gz.len() - 8]).unwrap();
    assert_eq!(raw, UI_JS.as_bytes());
    let tail = &gz[gz.len() - 8..];
    assert_eq!(tail[..4], crc32(UI_JS.as_bytes()).to_le_bytes());
    assert_eq!(tail[4..], (UI_JS.len() as u32).to_le_bytes());
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    // the gzip copy and the plain copy each answer only to their own tag
    let tag = more
        .lines()
        .find_map(|l| l.strip_prefix("ETag: "))
        .unwrap()
        .to_string();
    let (status, _, body) = kept_reply(
        &r(&[("accept-encoding", "gzip"), ("if-none-match", &tag)]),
        UI_JS,
    );
    assert_eq!((status, body.len()), (304, 0));
    let (status, _, _) = kept_reply(&r(&[("if-none-match", &tag)]), UI_JS);
    assert_eq!(status, 200);
    let (_, more, _) = kept_reply(&r(&[("accept-encoding", "gzip;q=0, identity")]), UI_JS);
    assert!(!more.contains("Content-Encoding"));
}

/// Waits until the browser of `s` is seen to have gone. That takes no time; a minute is the end only of a wait that
/// would never have one.
fn wait_until_gone(s: &Conn) {
    let end = Instant::now() + Duration::from_secs(60);
    while !s.gone() {
        assert!(
            Instant::now() < end,
            "the browser closed a minute ago, and the connection does not say so"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// What a request that may take minutes asks while it goes on: is its browser still there?
#[test]
fn a_connection_says_when_its_browser_has_gone() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let s = Conn::plain(listener.accept().unwrap().0);
    assert!(!s.gone(), "it waits for its answer");
    drop(client);
    wait_until_gone(&s);
}

/// A server's TLS with an authority of its own, and a browser's that trusts it.
#[allow(deprecated)]
fn tls_ends(
    name: &str,
) -> (
    testdir::TestDir,
    Arc<rustls::ServerConfig>,
    Arc<rustls::ClientConfig>,
) {
    let dir = testdir::TestDir::new("wr-api", name);
    let file = dir.join("settings.toml");
    std::fs::write(&file, "[https]\nserve = \"on\"\n").unwrap();
    let settings = crate::settings::Settings::load_from(Some(file)).unwrap();
    let served = crate::https::load(&settings, Ipv4Addr::LOCALHOST.into())
        .unwrap()
        .unwrap();
    let crate::https::Source::Local { authority, .. } = &served.source else {
        panic!("expected the local authority");
    };
    let mut roots = rustls::RootCertStore::empty();
    roots.add(authority.clone().into()).unwrap();
    let client = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    (dir, served.config.clone(), Arc::new(client))
}

/// The same over TLS, where the browser says that it closes in a record of TLS.
#[test]
fn a_connection_over_tls_says_when_its_browser_has_gone() {
    let (_dir, config, client) = tls_ends("gone-tls");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let (close, closes) = std::sync::mpsc::channel::<()>();
    // Connected here, so that taking the connection below never waits for a browser that failed before it.
    let mut tcp = TcpStream::connect(at).unwrap();
    tcp.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let browser = std::thread::spawn(move || {
        let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
        let mut tls = rustls::ClientConnection::new(client, name).unwrap();
        let mut stream = rustls::Stream::new(&mut tls, &mut tcp);
        stream.write_all(b"asked").unwrap();
        closes.recv().unwrap();
        stream.conn.send_close_notify();
        stream.conn.write_tls(stream.sock).unwrap();
        // The connection itself stays open until the server has seen the word.
        closes.recv().unwrap();
    });
    let mut s = Conn::open(
        listener.accept().unwrap().0,
        Some(&config),
        Duration::from_secs(60),
    );
    assert!(s.secure());
    s.read_exact(&mut [0u8; 5]).unwrap();
    assert!(!s.gone(), "it waits for its answer");
    close.send(()).unwrap();
    wait_until_gone(&s);
    close.send(()).unwrap();
    browser.join().unwrap();
}

#[test]
fn a_query_value_is_decoded() {
    assert_eq!(percent_decode("a%20b+c%2F"), "a b c/");
    assert_eq!(percent_decode("100%"), "100%");
    assert_eq!(percent_decode("%zz"), "%zz");
}

/// Every request of the API, as `routes.rs` lists them: its method, and its path with a number for each part that varies.
fn every_request() -> Vec<(String, Vec<String>)> {
    let text = include_str!("routes.rs");
    let shape = |line: &str| {
        let (method, rest) = line.trim().strip_prefix("(\"")?.split_once("\", [")?;
        let (parts, _) = rest.split_once("])")?;
        let parts = parts
            .split(", ")
            .map(|p| p.strip_prefix('"').map_or("7", |p| p.trim_end_matches('"')));
        Some((method.to_string(), parts.map(str::to_string).collect()))
    };
    let found: Vec<_> = text.lines().filter_map(shape).collect();
    // One written over several lines would be missed.
    assert_eq!(found.len(), text.matches("[\"api\"").count());
    found
}

/// A request that nobody said the place of could answer with another organization's things, and nothing would tell.
#[test]
fn every_request_says_what_it_is_about() {
    let all = every_request();
    assert!(all.len() > 150, "only {} requests were found", all.len());
    let none = HashMap::new();
    let silent: Vec<String> = all
        .iter()
        .filter(|(method, parts)| {
            let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
            place::about(method, &parts, &none, &json!({})).is_none()
        })
        .map(|(method, parts)| format!("{method} /{}", parts.join("/")))
        .collect();
    assert!(
        silent.is_empty(),
        "say in api/place.rs what these are about: {silent:?}"
    );
}

#[test]
fn a_request_is_about_what_its_path_its_query_and_its_body_name() {
    use crate::engine::Thing::{Budget, Folder, Notice, Org, Project, ProjectIn, Room, Task};
    use place::About::{Computer, List, Things};
    let about = |method: &str, path: &str, query: &[(&str, &str)], body: Value| {
        let query = query
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let parts: Vec<&str> = path.split('/').collect();
        place::about(method, &parts, &query, &body)
    };
    let none = || json!({});
    assert_eq!(
        about("GET", "api/tasks/4/diff", &[], none()),
        Some(Things(vec![Task(4)]))
    );
    // A link has two ends, and a task made from a chat has two places: each is asked for.
    assert_eq!(
        about(
            "POST",
            "api/tasks/4/links",
            &[],
            json!({"task": 5, "as": "blocks"})
        ),
        Some(Things(vec![Task(4), Task(5)]))
    );
    assert_eq!(
        about(
            "POST",
            "api/tasks",
            &[],
            json!({"project_id": 2, "from_chat": 9})
        ),
        Some(Things(vec![Project(2), Task(9)]))
    );
    assert_eq!(
        about(
            "POST",
            "api/projects/2/folder-files",
            &[],
            json!({"room": 3})
        ),
        Some(Things(vec![Project(2), Room(3)]))
    );
    assert_eq!(about("GET", "api/tasks", &[], none()), Some(List));
    assert_eq!(
        about("GET", "api/tasks", &[("project", "2")], none()),
        Some(Things(vec![Project(2)]))
    );
    assert_eq!(
        about("GET", "api/record", &[("task", "4")], none()),
        Some(Things(vec![Task(4)]))
    );
    assert_eq!(
        about(
            "POST",
            "api/tasks/4/prompt",
            &[],
            json!({"text": "Go on", "attachments": [{"name": "a.md", "text": "a"}, {"task": 5}]})
        ),
        Some(Things(vec![Task(4), Task(5)]))
    );
    // What is made without a word of where goes to the built-in one.
    assert_eq!(
        about("POST", "api/chats", &[], none()),
        Some(Things(vec![Org("default".into())]))
    );
    assert_eq!(
        about("POST", "api/chats", &[], json!({"org": "press"})),
        Some(Things(vec![Org("press".into())]))
    );
    // An organization is the computer's to change and to remove; what is in it is its own.
    assert_eq!(
        about("POST", "api/orgs/press/remove", &[], none()),
        Some(Computer)
    );
    assert_eq!(
        about("GET", "api/orgs/press/agents", &[], none()),
        Some(Things(vec![Org("press".into())]))
    );
    // What a request does beside the thing in its path: the notices it marks, the folder it shares, whom a budget counts.
    assert_eq!(
        about("POST", "api/notices/read", &[], json!({"ids": [7, 8]})),
        Some(Things(vec![Notice(7), Notice(8)]))
    );
    assert_eq!(
        about("POST", "api/notices/read", &[], json!({"all": true})),
        Some(List)
    );
    assert_eq!(
        about(
            "POST",
            "api/shares/6/allow",
            &[],
            json!({"folder": "/srv/press"})
        ),
        Some(Things(vec![
            crate::engine::Thing::Share(6),
            Folder("/srv/press".into())
        ]))
    );
    assert_eq!(
        about(
            "POST",
            "api/budgets",
            &[],
            json!({"scope": "workflow:press/letters"})
        ),
        Some(Things(vec![Org("press".into())]))
    );
    for (scope, thing) in [
        ("workspace:press/weekly", Org("press".into())),
        ("project:/srv/press", ProjectIn("/srv/press".into())),
        // As the engine reads it: with spaces around it, and a slash at the end.
        (" workspace:press/weekly", Org("press".into())),
        (" project:/srv/press/ ", ProjectIn("/srv/press".into())),
    ] {
        let body = json!({"scope": scope});
        assert_eq!(
            about("POST", "api/budgets", &[], body.clone()),
            Some(Things(vec![thing.clone()]))
        );
        assert_eq!(
            about("POST", "api/budgets/month", &[], body),
            Some(Things(vec![Budget("month".into()), thing]))
        );
    }
    assert_eq!(
        about("POST", "api/budgets", &[], json!({"scope": "item"})),
        Some(Computer)
    );
    assert_eq!(
        about("POST", "api/budgets/month/remove", &[], none()),
        Some(Things(vec![Budget("month".into())]))
    );
    assert_eq!(about("GET", "api/nothing-like-it", &[], none()), None);
}

/// What the Agents page reads waits for no write: an answer held up between the agents' files and their pauses would come
/// after a change of a file and not show it.
#[test]
fn the_agents_and_their_pauses_are_answered_during_a_write() {
    const NAME: &str = "api::tests::the_agents_and_their_pauses_are_answered_during_a_write";
    const INNER: &str = "WORKROOM_TEST_AGENTS_DURING_A_WRITE";
    if std::env::var_os(INNER).is_none() {
        // In a process of its own: where the agents' files are comes from the environment.
        let dir = testdir::TestDir::new("wr", "api-agents-write");
        let ran = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture"])
            .env(INNER, "1")
            .env("WORKROOM_CONFIG", dir.join("settings.toml"))
            .env("HOME", dir.join("me"))
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stdout);
        let errors = String::from_utf8_lossy(&ran.stderr);
        assert!(
            ran.status.success() && said.contains("1 passed"),
            "{said}\n{errors}"
        );
        assert!(
            !errors.contains("readonly") && !errors.contains("is not kept"),
            "{errors}"
        );
        return;
    }
    let file = settings::file_path().unwrap();
    let dir = file.parent().unwrap();
    let agents = dir.join("agents");
    std::fs::create_dir(&agents).unwrap();
    let put = |id: &str, name: &str| {
        let text = format!("---\nname: {name}\nkind: claude\n---\nLook twice.\n");
        std::fs::write(agents.join(format!("{id}.md")), text).unwrap();
    };
    put("careful", "Careful");
    put("gone", "Gone");
    let e = crate::engine::tests::engine_in(dir, "");
    fn ask(e: &Arc<Engine>, method: &str, path: &str) -> Value {
        let mut req = Request::empty();
        req.method = method.into();
        req.path = format!("/api/orgs/default/agents{path}");
        carry_out(e, &req, &|| false).map_err(|no| no.text).unwrap()
    }
    ask(&e, "POST", "/gone/pause");
    std::fs::remove_file(agents.join("gone.md")).unwrap();

    // The write goes on until both answers are there. The limit only ends the test where they wait for it.
    let while_writing = |pause: &'static str| {
        crate::engine::tests::during_a_write(&e, || {
            let (tell, told) = std::sync::mpsc::channel();
            let e = e.clone();
            std::thread::spawn(move || {
                for path in ["", pause] {
                    let _ = tell.send(ask(&e, "GET", path));
                }
            });
            let answer = |what: &str| {
                told.recv_timeout(Duration::from_secs(60))
                    .unwrap_or_else(|_| panic!("{what} waited for the write"))
            };
            (answer("the agents"), answer("the pause"))
        })
    };
    let (all, gone) = while_writing("/gone/pause");
    assert_eq!(all["agents"][0]["name"], "Careful");
    assert_eq!(all["agents"][0]["pause"], Value::Null);
    assert_eq!(all["paused_gone"][0]["name"], "Gone");
    assert_eq!(gone["paused"], json!(true));

    // The file of a paused agent, changed by hand since: what is noted of that is written, and the answers are right.
    ask(&e, "POST", "/careful/pause");
    put("careful", "More careful");
    let all = ask(&e, "GET", "");
    assert_eq!(all["agents"][0]["name"], "More careful");
    assert_eq!(all["agents"][0]["pause"]["paused"], json!(true));
    put("careful", "Most careful");
    let pause = ask(&e, "GET", "/careful/pause");
    assert_eq!(
        (&pause["name"], &pause["paused"]),
        (&json!("Most careful"), &json!(true))
    );
    // Noted once, that file makes nobody wait either.
    let (all, pause) = while_writing("/careful/pause");
    assert_eq!(all["agents"][0]["name"], "Most careful");
    assert_eq!(pause["paused"], json!(true));
}
