//! The guards of a request to the web (`web.rs`): each test fails when its guard is taken out.

use super::*;
use crate::keyed::read_head;
use std::sync::atomic::AtomicUsize;

const PUBLIC: &str = "8.8.4.4";

/// A web server on this machine that gives `answers` by path and keeps the heads it was sent.
struct Site {
    at: SocketAddr,
    asked: Arc<Mutex<Vec<String>>>,
}

fn site(answer: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static) -> Site {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let (kept, answer) = (kept.clone(), answer.clone());
            std::thread::spawn(move || {
                let mut from = BufReader::new(conn.try_clone().unwrap());
                let Some(head) = read_head(&mut from) else {
                    return;
                };
                let head = String::from_utf8(head).unwrap();
                let path = head.split(' ').nth(1).unwrap_or_default().to_string();
                lock(&kept).push(head);
                let _ = (&conn).write_all(&answer(&path));
            });
        }
    });
    Site { at, asked }
}

impl Site {
    fn asked(&self) -> Vec<String> {
        lock(&self.asked).clone()
    }
}

fn ok(body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

fn sent_on(to: &str) -> Vec<u8> {
    format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n").into_bytes()
}

/// TLS that trusts an authority nothing here is signed by, so that no test needs this machine's own.
fn other_tls() -> Arc<rustls::ClientConfig> {
    static MADE: std::sync::OnceLock<Arc<rustls::ClientConfig>> = std::sync::OnceLock::new();
    let make = || {
        let place = Place::new("web-other");
        tls_config(Some(&keyed::authority(&place.0, "other").roots_file))
            .unwrap()
            .0
    };
    MADE.get_or_init(make).clone()
}

/// A [`Web`] whose names are those of `names` (`NAME=ADDRESS`), every connection going to `site`.
fn web(site: &Site, names: &str) -> Web {
    let all: Vec<String> = names
        .split(',')
        .map(|n| format!("{n}={}", site.at))
        .collect();
    Web::new(Ok(other_tls())).with_stand_ins(StandIns::parse(&all.join(",")))
}

fn get(web: &Web, address: &str, reach: Reach, redirects: usize) -> Result<WebAnswer, String> {
    web.ask(&WebAsk {
        address: &WebAddress::parse(address)?,
        post: None,
        headers: &[],
        reach,
        redirects,
        time: WEB_TIME,
        enough: &|_| false,
        wanted: &|| true,
    })
}

/// The same with less time, for what happens when it runs out. `status_only` waits for no body.
fn hurried(web: &Web, address: &str, status_only: bool, ms: u64) -> Result<WebAnswer, String> {
    web.ask(&WebAsk {
        address: &WebAddress::parse(address)?,
        post: None,
        headers: &[],
        reach: Reach::Public,
        redirects: MAX_REDIRECTS,
        time: Duration::from_millis(ms),
        enough: &|_| status_only,
        wanted: &|| true,
    })
}

fn read(web: &Web, address: &str) -> Result<WebAnswer, String> {
    get(web, address, Reach::Public, MAX_REDIRECTS)
}

#[test]
fn an_address_is_read_once_into_what_is_asked_for() {
    for (text, said) in [
        ("https://Example.com", "https://example.com/"),
        ("http://example.com:80/a?b=c#d", "http://example.com/a?b=c"),
        ("https://example.com?q=1", "https://example.com/?q=1"),
        ("https://example.com./x", "https://example.com/x"),
        (
            "https://example.com/caf\u{e9} \"x\"",
            "https://example.com/caf%C3%A9%20%22x%22",
        ),
        ("http://[2606:4700::1]:80/", "http://[2606:4700::1]/"),
        ("http://127.1:8080/", "http://127.1:8080/"),
    ] {
        assert_eq!(WebAddress::parse(text).unwrap().to_string(), said);
    }
    for (bad, why) in [
        ("example.com", "whole address"),
        ("ftp://example.com/", "only http and https"),
        ("file:///etc/passwd", "only http and https"),
        ("https://me@example.com/", "name or password"),
        ("https://me:pw@example.com/", "name or password"),
        ("https://", "plain name"),
        ("https://exa\u{e4}mple.com/", "plain name"),
        ("https://a\\b.com/", "plain name"),
        ("https://example.com:0/", "port"),
        ("https://example.com:x/", "port"),
        ("https://[::1/", "no host"),
        ("https://example.com/a\r\nX: y", "one line"),
    ] {
        let said = WebAddress::parse(bad).unwrap_err();
        assert!(said.contains(why), "{bad}: {said}");
    }
}

#[test]
fn a_link_is_worked_out_from_its_page() {
    let page = WebAddress::parse("https://example.com/a/b?c").unwrap();
    for (link, to) in [
        ("x", "https://example.com/a/x"),
        ("../x?y", "https://example.com/x?y"),
        ("../../../x/.", "https://example.com/x/"),
        ("/x", "https://example.com/x"),
        ("?z", "https://example.com/a/b?z"),
        ("#z", "https://example.com/a/b?c"),
        ("//other.org/y", "https://other.org/y"),
        ("http://other.org", "http://other.org/"),
    ] {
        assert_eq!(page.join(link).unwrap().to_string(), to, "{link}");
    }
    for bad in ["javascript:alert(1)", "mailto:a@b.c", "file:///etc/passwd"] {
        assert!(page.join(bad).is_err(), "{bad}");
    }
}

#[test]
fn only_an_address_of_the_public_internet_is_public() {
    for ip in [
        "1.1.1.1",
        "8.8.8.8",
        "172.32.0.1",
        "100.128.0.1",
        "192.0.1.1",
        "2606:4700:4700::1111",
        "2a00:1450::1",
        // A public IPv4 address, inside IPv6.
        "::ffff:8.8.8.8",
        "64:ff9b::8.8.8.8",
        "2002:808:808::1",
    ] {
        assert!(is_public(ip.parse().unwrap()), "{ip}");
    }
    for ip in [
        // This machine, and "every address".
        "127.0.0.1",
        "127.9.9.9",
        "0.0.0.0",
        "0.1.2.3",
        "::1",
        "::",
        // Home and company networks.
        "10.0.0.1",       // public-text: allow
        "172.16.0.1",     // public-text: allow
        "172.31.255.255", // public-text: allow
        "192.168.1.1",    // public-text: allow
        "100.64.0.1",
        "100.127.255.255",
        "fc00::1",
        "fd12:3456::1",
        "fec0::1",
        // Link-local, and the clouds' metadata services.
        "169.254.169.254",
        "100.100.100.200",
        "fe80::1",
        "fd00:ec2::254",
        // Reserved, tests, documentation, many at once.
        "192.0.0.1",
        "192.0.2.1",
        "198.18.0.1",
        "198.51.100.1",
        "203.0.113.1",
        "192.88.99.1",
        "224.0.0.1",
        "240.0.0.1",
        "255.255.255.255",
        "ff02::1",
        "2001:db8::1",
        "3fff::1",
        "100::1",
        // IPv4 inside IPv6: mapped, compatible, NAT64 (its local block too), 6to4, Teredo.
        "::ffff:127.0.0.1",
        "::ffff:192.168.1.1", // public-text: allow
        "::127.0.0.1",
        "::10.0.0.1",           // public-text: allow
        "64:ff9b::192.168.1.1", // public-text: allow
        "64:ff9b::169.254.169.254",
        "64:ff9b:1::808:808",
        "2002:7f00:1::1",
        "2002:c0a8:101::1",
        "2001:0:4136:e378:8000:63bf:3fff:fdd2",
    ] {
        assert!(!is_public(ip.parse().unwrap()), "{ip}");
    }
}

#[test]
fn a_public_address_of_this_machine_or_of_its_own_network_is_not_reached() {
    let reach_allowed = |at: &str, mine, from: Option<&str>| {
        crate::web::may_reach(at.parse().unwrap(), mine, from.map(|f| f.parse().unwrap()))
    };
    assert!(reach_allowed("8.8.8.8", false, Some("100.64.0.5")));
    assert!(!reach_allowed("8.8.8.8", true, Some("8.8.8.8")));
    // The other machines of a home, which have public addresses on IPv6.
    let me = Some("2a02:1:2:3400::10");
    assert!(!reach_allowed("2a02:1:2:3400::20", false, me));
    assert!(!reach_allowed("2a02:1:2:34ff::20", false, me));
    assert!(reach_allowed("2a02:1:2:3500::20", false, me));
}

#[test]
fn a_page_is_read_and_the_request_says_nothing_of_the_person() {
    let far = site(|_| {
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nSet-Cookie: a=b\r\n\r\n3\r\nabc\r\n2 \r\nde\r\n0\r\n\r\n"
            .to_vec()
    });
    let web = web(&far, &format!("page.example={PUBLIC}"));
    let got = read(&web, "http://page.example/a?b#c").unwrap();
    assert_eq!((got.status, got.body.as_slice()), (200, &b"abcde"[..]));
    // Asked again after a cookie was set: the same bytes, the cookie not among them.
    read(&web, "http://page.example/a?b").unwrap();
    let said = "GET /a?b HTTP/1.1\r\nHost: page.example\r\nUser-Agent: Mozilla/5.0 (compatible; Workroom)\r\n\
                Accept-Encoding: identity\r\nConnection: close\r\n\r\n";
    assert_eq!(far.asked(), [said, said]);
}

#[test]
fn a_name_that_is_not_public_is_refused_and_nothing_is_sent() {
    let far = site(|_| ok("inner"));
    // One bad address among good ones is enough.
    let web = web(
        &far,
        &format!("home.example=100.64.0.10,mixed.example={PUBLIC},mixed.example=127.0.0.1,meta.example=169.254.169.254,six.example=::ffff:100.64.0.1"),
    );
    for address in [
        "http://home.example/",
        "http://mixed.example/",
        "http://meta.example/latest/meta-data/",
        "http://six.example/",
        "http://localhost/",
        "http://a.localhost/",
        "http://127.0.0.1/",
        "http://[::1]/",
        "http://100.64.0.1/",
        "http://169.254.169.254/latest/meta-data/",
        // The forms of 127.0.0.1 that only a look-up reads as one.
        "http://2130706433/",
        "http://0x7f.1/",
    ] {
        let why = read(&web, address).unwrap_err();
        assert!(why.starts_with("refused"), "{address}: {why}");
    }
    assert!(far.asked().is_empty(), "{:?}", far.asked());
}

#[test]
fn only_the_usual_ports_are_read() {
    let far = site(|_| ok("x"));
    let web = web(&far, &format!("page.example={PUBLIC}"));
    for address in [
        "http://page.example:22/",
        "http://page.example:8080/",
        "http://page.example:443/",
        "https://page.example:80/",
    ] {
        let why = read(&web, address).unwrap_err();
        assert!(why.starts_with("refused") && why.contains("port"), "{why}");
    }
    assert!(far.asked().is_empty());
}

#[test]
fn a_name_is_looked_up_once_and_the_address_looked_at_is_the_one_reached() {
    let (good, bad) = (site(|_| ok("public")), site(|_| ok("inner")));
    // The name is public the first time it is looked up, and this machine from then on.
    let looked = Arc::new(AtomicUsize::new(0));
    let (count, to) = (looked.clone(), good.at);
    let inner = bad.at;
    let web = Web::new(Ok(other_tls())).with_stand_ins(Some(StandIns {
        look_up: Arc::new(move |_| {
            let first = count.fetch_add(1, Ordering::SeqCst) == 0;
            Some(vec![if first { PUBLIC } else { "127.0.0.1" }
                .parse()
                .unwrap()])
        }),
        dial: Arc::new(move |ip| Some(if ip.is_loopback() { inner } else { to })),
    }));
    let got = read(&web, "http://turns.example/").unwrap();
    assert_eq!(got.body, b"public");
    assert_eq!(looked.load(Ordering::SeqCst), 1);
    assert!(read(&web, "http://turns.example/")
        .unwrap_err()
        .starts_with("refused"));
    assert!(bad.asked().is_empty());
}

#[test]
fn every_redirect_is_looked_at_like_the_first_address() {
    let far = site(|path| match path {
        "/ok" => sent_on("/there"),
        "/there" => ok("arrived"),
        "/name" => sent_on("http://www.page.example/"),
        "/address" => sent_on("http://127.0.0.1/"),
        "/port" => sent_on("http://page.example:8080/"),
        "/file" => sent_on("file:///etc/passwd"),
        "/login" => sent_on("http://a:b@page.example/"),
        _ => sent_on("/round"),
    });
    let web = web(
        &far,
        &format!("page.example={PUBLIC},www.page.example=100.64.0.10"),
    );
    let got = read(&web, "http://page.example/ok").unwrap();
    assert_eq!(got.body, b"arrived");
    assert_eq!(got.address.to_string(), "http://page.example/there");
    for path in ["name", "address", "port", "file", "login"] {
        let before = far.asked().len();
        let why = read(&web, &format!("http://page.example/{path}")).unwrap_err();
        assert!(why.starts_with("refused"), "{path}: {why}");
        assert_eq!(far.asked().len(), before + 1, "{path}: only the first");
    }
    let before = far.asked().len();
    let why = read(&web, "http://page.example/round").unwrap_err();
    assert!(why.contains("more than 5 times"), "{why}");
    assert_eq!(far.asked().len(), before + 1 + MAX_REDIRECTS);
}

#[test]
fn a_redirect_is_followed_only_within_the_site_that_was_asked_for() {
    let far = site(|path| match path {
        "/www" => sent_on("http://www.page.example/there"),
        "/there" => ok("arrived"),
        "/away" => sent_on("http://other.example/there?q=1"),
        "/below" => sent_on("http://sub.page.example/there"),
        // Within the site first, and away from there.
        _ => sent_on("http://www.page.example/away"),
    });
    let names = ["page", "www.page", "other", "sub.page"].map(|n| format!("{n}.example={PUBLIC}"));
    let web = web(&far, &names.join(","));
    let got = read(&web, "http://page.example/www").unwrap();
    assert_eq!((got.body.as_slice(), got.leads_to), (&b"arrived"[..], None));
    for (path, asked, to) in [
        ("away", 1, "http://other.example/there?q=1"),
        ("below", 1, "http://sub.page.example/there"),
        ("two", 2, "http://other.example/there?q=1"),
    ] {
        let before = far.asked().len();
        let got = read(&web, &format!("http://page.example/{path}")).unwrap();
        assert_eq!(got.leads_to.unwrap().to_string(), to);
        assert!(got.body.is_empty());
        assert_eq!(far.asked().len(), before + asked, "{path}: not followed");
    }

    let at = |a: &str| WebAddress::parse(a).unwrap();
    let page = at("https://page.example/");
    for (other, same) in [
        ("https://page.example/x", true),
        ("https://www.page.example/", true),
        ("http://page.example/", true),
        ("https://page.example.evil.example/", false),
        ("https://wwwpage.example/", false),
        ("https://www.www.page.example/", false),
        ("https://a.page.example/", false),
    ] {
        assert_eq!(page.same_site(&at(other)), same, "{other}");
        assert_eq!(at(other).same_site(&page), same, "{other}");
    }
}

#[test]
fn an_answer_too_long_is_cut_and_one_too_slow_is_given_up() {
    let far = site(|path| {
        if path == "/long" {
            let mut out = b"HTTP/1.1 200 OK\r\n\r\n".to_vec();
            out.resize(out.len() + MAX_ANSWER + 5000, b'x');
            out
        } else {
            std::thread::sleep(Duration::from_secs(5));
            ok("late")
        }
    });
    let names = format!("page.example={PUBLIC}");
    let got = read(&web(&far, &names), "http://page.example/long").unwrap();
    assert!(got.cut && got.body.len() == MAX_ANSWER);
    let started = std::time::Instant::now();
    let why = hurried(&web(&far, &names), "http://page.example/slow", false, 300).unwrap_err();
    assert!(why.contains("too long"), "{why}");
    assert!(started.elapsed() < Duration::from_secs(4));
}

#[test]
fn a_body_that_never_comes_is_not_waited_for_when_the_status_is_enough() {
    // The head says that a body follows, and the connection stays open without it.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for conn in listener.incoming().flatten() {
            let head = read_head(&mut BufReader::new(&conn)).unwrap_or_default();
            let status = if head.starts_with(b"GET /no ") {
                "429 Too Many Requests"
            } else {
                "202 Accepted"
            };
            let _ = write!(&conn, "HTTP/1.1 {status}\r\nContent-Length: 9\r\n\r\n");
            open.push(conn);
        }
    });
    let web = Web::new(Ok(other_tls()))
        .with_stand_ins(StandIns::parse(&format!("page.example={PUBLIC}={at}")));
    let status_only = hurried(&web, "http://page.example/", true, 10_000).unwrap();
    assert_eq!((status_only.status, status_only.cut), (202, false));
    let why = hurried(&web, "http://page.example/", false, 300).unwrap_err();
    assert!(why.contains("too long"), "{why}");
    // A refusal is one by its status: it is never taken for no answer.
    let refused = hurried(&web, "http://page.example/no", false, 3_000).unwrap();
    assert_eq!((refused.status, refused.cut), (429, true));
}

#[test]
fn the_persons_own_address_is_reached_and_cannot_send_on() {
    let far = site(|path| {
        if path == "/on" {
            sent_on("http://127.0.0.1/")
        } else {
            ok("mine")
        }
    });
    let web = Web::new(Ok(other_tls()));
    let at = format!("http://{}", far.at);
    assert_eq!(get(&web, &at, Reach::Own, 0).unwrap().body, b"mine");
    assert_eq!(
        get(&web, &format!("{at}/on"), Reach::Own, 0)
            .unwrap()
            .status,
        302
    );
    // Nor can a caller ask for it to be followed.
    assert!(get(&web, &format!("{at}/on"), Reach::Own, 1).is_err());
    assert_eq!(far.asked().len(), 2);
    // The same address, not as the person's own.
    assert!(read(&web, &at).unwrap_err().starts_with("refused"));
}

#[test]
fn a_service_is_reached_on_the_persons_network_but_no_name_leads_to_this_machine() {
    let far = site(|path| {
        if path == "/on" {
            sent_on("http://127.0.0.1/")
        } else {
            ok("tools")
        }
    });
    let names = "lan.example=100.64.0.7,here.example=127.0.0.1,cloud.example=169.254.169.254";
    let web = web(&far, names);
    let ask = |at: &str, redirects| get(&web, at, Reach::Listed, redirects);
    assert_eq!(ask("http://lan.example:8443/", 0).unwrap().body, b"tools");
    // A redirect is an answer like another, and nobody can ask for it to be followed.
    assert_eq!(ask("http://lan.example/on", 0).unwrap().status, 302);
    assert!(ask("http://lan.example/on", 1).is_err());
    let asked = far.asked().len();
    for name in ["here.example", "cloud.example"] {
        let why = ask(&format!("http://{name}/"), 0).unwrap_err();
        assert!(why.starts_with("refused"), "{name}: {why}");
    }
    assert_eq!(far.asked().len(), asked);
    // This machine itself, when that is what was typed.
    assert_eq!(ask(&format!("http://{}/", far.at), 0).unwrap().status, 200);
}

#[test]
fn an_answer_nobody_waits_for_any_more_is_given_up_long_before_its_time() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    let web = Web::new(Ok(other_tls()));
    let started = std::time::Instant::now();
    let why = web
        .ask(&WebAsk {
            address: &WebAddress::parse(&format!("http://{at}/")).unwrap(),
            post: None,
            headers: &[],
            reach: Reach::Listed,
            redirects: 0,
            time: Duration::from_secs(60),
            enough: &|_| false,
            wanted: &|| false,
        })
        .unwrap_err();
    assert!(why.contains("nobody waits"), "{why}");
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn a_server_whose_certificate_no_authority_signed_is_not_read() {
    let place = Place::new("web-tls");
    let signed = keyed::authority(&place.0, "page.example");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            // One server for both schemes: a TLS connection starts with the byte 0x16, a plain one with a letter.
            let mut first = [0];
            if conn.peek(&mut first).is_ok_and(|n| n == 1) && first != [0x16] {
                let _ = read_head(&mut BufReader::new(&conn));
                let _ = (&conn).write_all(&sent_on("https://page.example/"));
                continue;
            }
            let tls = rustls::ServerConnection::new(signed.server.clone()).unwrap();
            let mut far = BufReader::new(rustls::StreamOwned::new(tls, conn));
            let Some(head) = read_head(&mut far) else {
                continue;
            };
            let answer = if head.starts_with(b"GET /down ") {
                sent_on("http://page.example/")
            } else {
                ok("signed")
            };
            let _ = far.get_mut().write_all(&answer);
        }
    });
    let web =
        |tls| Web::new(tls).with_stand_ins(StandIns::parse(&format!("page.example={PUBLIC}={at}")));
    let why = read(&web(Ok(other_tls())), "https://page.example/").unwrap_err();
    assert!(why.contains("certificate"), "{why}");
    let (trusted, _) = tls_config(Some(&signed.roots_file)).unwrap();
    let web = web(Ok(trusted));
    let got = read(&web, "https://page.example/").unwrap();
    assert_eq!(got.body, b"signed");
    // From http to https on the same host is followed, and the certificate there is checked as ever.
    let got = read(&web, "http://page.example/").unwrap();
    assert_eq!(
        (got.body.as_slice(), &got.leads_to),
        (&b"signed"[..], &None)
    );
    assert_eq!(got.address.to_string(), "https://page.example/");
    // From https to http is a step out of what was asked for, on the same host too.
    let got = read(&web, "https://page.example/down").unwrap();
    assert_eq!(got.leads_to.unwrap().to_string(), "http://page.example/");
}

#[test]
fn without_certificate_authorities_only_https_is_refused() {
    let far = site(|_| ok("plain"));
    let none = Web::new(Err("no authorities here".into())).with_stand_ins(StandIns::parse(
        &format!("page.example={PUBLIC}={}", far.at),
    ));
    assert_eq!(read(&none, "http://page.example/").unwrap().body, b"plain");
    let why = read(&none, "https://page.example/").unwrap_err();
    assert_eq!(why, "no authorities here");
}
