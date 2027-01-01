//! A model server held to the account's one model.
use super::*;

/// A model server that keeps each request it was sent and answers it with "ok", holding the connection to its word:
/// it closes only when the request says `Connection: close`.
fn keeping_server() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let kept = kept.clone();
            std::thread::spawn(move || {
                let mut from = BufReader::new(conn);
                loop {
                    let (mut head, mut length) = (String::new(), 0);
                    loop {
                        let mut line = String::new();
                        if from.read_line(&mut line).unwrap_or(0) == 0 {
                            return;
                        }
                        if let Some(n) = line.strip_prefix("Content-Length: ") {
                            length = n.trim().parse().unwrap();
                        }
                        head.push_str(&line);
                        if line == "\r\n" {
                            break;
                        }
                    }
                    let mut body = vec![0; length];
                    from.read_exact(&mut body).unwrap();
                    let closes = head.contains("Connection: close\r\n");
                    kept.lock()
                        .unwrap()
                        .push(head + &String::from_utf8(body).unwrap());
                    let _ = from
                        .get_mut()
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
                    if closes {
                        return;
                    }
                }
            });
        }
    });
    (port, seen)
}

/// Everything that comes back for `request`, to the connection's end.
fn whole(sock: &Path, request: &str) -> String {
    let mut conn = UnixStream::connect(sock).unwrap();
    conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    conn.write_all(request.as_bytes()).unwrap();
    let mut said = String::new();
    conn.read_to_string(&mut said).unwrap();
    said
}

fn post(path: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: x\r\nX-Own: kept\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

fn held(sock: &Path, port: u16, model: &str) -> Proxy {
    let server = Server {
        host: "127.0.0.1".into(),
        port,
        model: Some(model.into()),
        password: None,
    };
    Proxy::start_local(sock, vec![], Some(server), None, None).unwrap()
}

#[test]
fn a_request_for_the_accounts_model_passes_and_one_for_another_never_arrives() {
    let (port, seen) = keeping_server();
    let place = Place::new("one-model");
    let sock = place.0.join("relay.sock");
    let proxy = held(&sock, port, "qwen");
    let passes = [
        post("/v1/chat/completions", r#"{"model":"qwen","messages":[]}"#),
        post("/v1/messages?beta=true", r#"{"model":"qwen"}"#),
        post("/api/chat", r#"{"Model":"qwen"}"#),
        // No model named: the server answers with what it has.
        post("/tokenize", r#"{"content":"the model: other"}"#),
        "GET /v1/models HTTP/1.1\r\n\r\n".to_string(),
        "GET /props?model=qwen HTTP/1.1\r\n\r\n".to_string(),
    ];
    for request in &passes {
        let said = whole(&sock, request);
        assert!(said.ends_with("ok"), "{request}: {said}");
    }
    let refused = [
        post("/v1/chat/completions", r#"{"model":"other","messages":[]}"#),
        // A name said twice, or in the JSON's own spelling: every one of them counts.
        post("/v1/messages", r#"{"model":"other","model":"qwen"}"#),
        post("/v1/messages", r#"{"model":"qwen","model":"other"}"#),
        post("/v1/messages", r#"{"mo\u0064el":"other"}"#),
        post("/v1/messages", r#"{"model":["qwen"]}"#),
        post("/api/show", r#"{"name":"other"}"#),
        // In any letter case, as some servers read them.
        post("/api/chat", r#"{"model":"qwen","MODEL":"other"}"#),
        post("/api/show", r#"{"Name":"other"}"#),
        "GET /props?Model=other HTTP/1.1\r\n\r\n".to_string(),
        post("/v1/messages", r#"{"model":null}"#),
        post("/v1/messages", r#"{"model":{"model":"qwen"}}"#),
        post("/v1/messages", r#"{"model":"qwen"} {"model":"other"}"#),
        post("/v1/messages", "model=other"),
        "GET /props?model=other HTTP/1.1\r\n\r\n".to_string(),
        "GET /props?a=1&mod%65l=oth%65r HTTP/1.1\r\n\r\n".to_string(),
        // The server's models are managed by no request, whatever model it names.
        post("/models/load", r#"{"model":"qwen"}"#),
        post("/models/%75nload", r#"{"model":"qwen"}"#),
        post("/api/pull", r#"{"model":"qwen"}"#),
        post("/v1/load_lora_adapter", "{}"),
        "DELETE /api/delete HTTP/1.1\r\n\r\n".to_string(),
    ];
    for request in &refused {
        let said = whole(&sock, request);
        assert!(
            said.starts_with("HTTP/1.1 403 Forbidden\r\n"),
            "{request}: {said}"
        );
    }
    assert!(whole(&sock, &refused[0]).contains("runs on the model qwen"));
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), passes.len(), "{seen:?}");
    assert!(
        seen[0].contains("X-Own: kept\r\n")
            && seen[0].contains("Host: x\r\n")
            && seen[0].ends_with(r#"{"model":"qwen","messages":[]}"#),
        "{}",
        seen[0]
    );
    assert_eq!(
        proxy.summary()[&format!("127.0.0.1:{port}")],
        (passes.len() as u64, refused.len() as u64 + 1)
    );
}

#[test]
fn a_chunked_body_is_read_too_and_a_second_request_does_not_go_by_unread() {
    let (port, seen) = keeping_server();
    let place = Place::new("one-model-chunked");
    let sock = place.0.join("relay.sock");
    let _proxy = held(&sock, port, "qwen[1m]");
    let head = "POST /v1/messages HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
    let said = whole(
        &sock,
        &format!("{head}8\r\n{{\"model\"\r\n8\r\n:\"qwen\"}}\r\n0\r\n\r\n"),
    );
    assert!(said.ends_with("ok"), "{said}");
    let said = whole(
        &sock,
        &format!("{head}8\r\n{{\"model\"\r\n9\r\n:\"other\"}}\r\n0\r\n\r\n"),
    );
    assert!(said.starts_with("HTTP/1.1 403"), "{said}");
    // Two requests at once: the second, for another model, reaches no server.
    let two =
        post("/v1/messages", r#"{"model":"qwen"}"#) + &post("/v1/messages", r#"{"model":"other"}"#);
    let mut conn = UnixStream::connect(&sock).unwrap();
    conn.write_all(two.as_bytes()).unwrap();
    let _ = conn.read_to_string(&mut String::new());
    let seen = seen.lock().unwrap();
    assert!(
        seen.len() == 2 && !seen.iter().any(|r| r.contains("other")),
        "{seen:?}"
    );
}

#[test]
fn a_program_that_lets_go_of_the_answer_ends_it_at_the_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let place = Place::new("one-model-gone");
    let sock = place.0.join("relay.sock");
    let _proxy = held(&sock, port, "qwen");
    let mut conn = UnixStream::connect(&sock).unwrap();
    conn.write_all(post("/v1/messages", r#"{"model":"qwen"}"#).as_bytes())
        .unwrap();
    let (mut far, _) = listener.accept().unwrap();
    far.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut request = [0u8; 1024];
    assert!(far.read(&mut request).unwrap() > 0);
    drop(conn);
    // The end of what the program sends, which a model server reads as nobody waiting.
    while far.read(&mut request).unwrap() > 0 {}
}

/// The way to a server at `host` with the password that `value` gives, in plain HTTP.
fn with_password(
    sock: &Path,
    host: &str,
    port: u16,
    model: Option<&str>,
    value: KeyValue,
) -> Proxy {
    let server = Server {
        host: host.into(),
        port,
        model: model.map(str::to_string),
        password: Some(Password {
            value,
            tls: None,
            unencrypted: false,
        }),
    };
    Proxy::start_local(sock, vec![], Some(server), None, None).unwrap()
}

#[test]
fn the_password_is_written_outside_the_fence_in_place_of_what_the_program_sent() {
    let (port, seen) = keeping_server();
    let place = Place::new("password");
    let kept = Arc::new(Mutex::new(Ok("Bearer the-first-one".to_string())));
    let value: KeyValue = {
        let kept = kept.clone();
        Arc::new(move || kept.lock().unwrap().clone())
    };
    // A model named or not: with a password every request is read.
    let socks: Vec<_> = [Some("qwen"), None]
        .into_iter()
        .enumerate()
        .map(|(i, model)| {
            let sock = place.0.join(format!("{i}.sock"));
            let proxy = with_password(&sock, "localhost", port, model, value.clone());
            (sock, proxy)
        })
        .collect();
    let body = r#"{"model":"qwen"}"#;
    let request = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nAuthorization: Bearer of-the-program\r\n\
         X-Api-Key: of-the-program\r\nProxy-Authorization: of-the-program\r\nX-Own: kept\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    for (sock, _) in &socks {
        assert!(whole(sock, &request).ends_with("ok"));
        let one = seen.lock().unwrap().pop().unwrap();
        assert!(
            one.contains("\r\nAuthorization: Bearer the-first-one\r\n")
                && one.contains(&format!("\r\nHost: localhost:{port}\r\n"))
                && one.contains("X-Own: kept\r\n")
                && one.ends_with(body)
                && !one.contains("of-the-program")
                && one.matches("Host:").count() == 1,
            "{one}"
        );
    }
    // Another model is refused as without a password, and the server hears nothing of it.
    let (sock, _) = &socks[0];
    let other = whole(sock, &post("/v1/chat/completions", r#"{"model":"other"}"#));
    assert!(other.starts_with("HTTP/1.1 403 Forbidden\r\n"), "{other}");
    assert!(seen.lock().unwrap().is_empty());
    // A changed one is used from the next request on.
    *kept.lock().unwrap() = Ok("Bearer the-second-one".into());
    assert!(whole(sock, &request).ends_with("ok"));
    let one = seen.lock().unwrap().pop().unwrap();
    assert!(one.contains("Bearer the-second-one\r\n"), "{one}");
    // None, and one that would end the header's line: nothing is sent, and the program is not told why.
    for bad in [
        Err("the file /data/keys/mine.json".to_string()),
        Ok("Bearer x\r\nX-More: y".to_string()),
    ] {
        *kept.lock().unwrap() = bad;
        let said = whole(sock, &request);
        assert!(
            said.starts_with("HTTP/1.1 502 Bad Gateway\r\n")
                && said.contains("no usable password")
                && !said.contains("/data/keys")
                && !said.contains("X-More"),
            "{said}"
        );
    }
    assert!(seen.lock().unwrap().is_empty());
}

/// Plain HTTP can be read on the way: to an address that is not this computer's loopback the password is never sent,
/// also when a name that says "this computer" has such an address.
#[test]
fn in_plain_http_the_password_goes_to_the_loopback_alone() {
    // This machine's own address on its network, where it has one: nothing is sent to find it.
    let own = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| s.connect("192.0.2.1:9").and_then(|()| s.local_addr()))
        .map(|a| a.ip());
    let Some(own) = own.ok().filter(|ip| !ip.is_loopback()) else {
        return;
    };
    let listener = TcpListener::bind((own, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let place = Place::new("password-loopback");
    let sock = place.0.join("relay.sock");
    let value: KeyValue = Arc::new(|| Ok("Bearer never-sent".into()));
    let _proxy = with_password(&sock, &own.to_string(), port, Some("qwen"), value);
    let said = whole(&sock, &post("/v1/messages", r#"{"model":"qwen"}"#));
    assert!(
        said.starts_with("HTTP/1.1 403 Forbidden\r\n") && said.contains("this computer alone"),
        "{said}"
    );
    // The connection was made to learn its address, and ended with nothing on it.
    let mut read = Vec::new();
    let (mut conn, _) = listener.accept().unwrap();
    let _ = conn.read_to_end(&mut read);
    assert!(read.is_empty(), "{}", String::from_utf8_lossy(&read));
}

#[test]
fn over_tls_the_password_goes_only_to_a_server_whose_certificate_holds() {
    use super::keyed::{authority, tls_stand_in};
    let place = Place::new("password-tls");
    let ours = authority(&place.0, "127.0.0.1");
    let theirs = authority(&place.0, "localhost");
    let request = post("/v1/messages", r#"{"model":"qwen"}"#);
    for (name, trusted, holds) in [
        ("ours", &ours.roots_file, true),
        ("theirs", &theirs.roots_file, false),
    ] {
        let (go, wait) = std::sync::mpsc::channel();
        go.send(()).unwrap();
        let (port, seen) = tls_stand_in(ours.server.clone(), wait);
        let (tls, _) = tls_config(Some(trusted)).unwrap();
        let server = Server {
            host: "127.0.0.1".into(),
            port,
            model: Some("qwen".into()),
            password: Some(Password {
                value: Arc::new(|| Ok("Bearer over-tls".into())),
                tls: Some(tls),
                unencrypted: false,
            }),
        };
        let sock = place.0.join(format!("{name}.sock"));
        let _proxy = Proxy::start_local(&sock, vec![], Some(server), None, None).unwrap();
        // The stand-in keeps its side open: its answer is read to its last event.
        let mut conn = UnixStream::connect(&sock).unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        conn.write_all(request.as_bytes()).unwrap();
        let (mut said, mut buf) = (String::new(), [0u8; 4096]);
        while !said.contains("event two") {
            match conn.read(&mut buf) {
                Ok(n) if n > 0 => said.push_str(&String::from_utf8_lossy(&buf[..n])),
                _ => break,
            }
        }
        if holds {
            assert!(
                said.contains("event one") && said.contains("event two"),
                "{said}"
            );
            let head = seen.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(
                head.contains("Authorization: Bearer over-tls\r\n"),
                "{head}"
            );
        } else {
            assert!(
                said.starts_with("HTTP/1.1 502 Bad Gateway\r\n")
                    && said.contains("no trusted TLS connection"),
                "{said}"
            );
            assert!(seen.try_recv().is_err(), "nothing was sent");
        }
    }
}

/// With the person's yes a password goes unencrypted to a private network, and still to no address of the internet.
#[test]
fn a_yes_to_send_a_password_unencrypted_is_for_private_networks_alone() {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
    let v4 = |a, b, c, d| IpAddr::V4(Ipv4Addr::new(a, b, c, d));
    let v6 = |first| IpAddr::V6(Ipv6Addr::new(first, 0, 0, 0, 0, 0, 0, 1));
    let mapped = |ip: Ipv4Addr| IpAddr::V6(ip.to_ipv6_mapped());
    for here in [v4(127, 0, 0, 1), IpAddr::V6(Ipv6Addr::LOCALHOST)] {
        assert!(plain_may_reach(here, false) && plain_may_reach(here, true));
    }
    for private in [
        v4(10, 1, 2, 3),
        v4(172, 16, 0, 1),
        v4(172, 31, 255, 1),
        v4(192, 168, 1, 53),
        v4(100, 64, 0, 1),
        v4(100, 127, 0, 1),
        v6(0xfd12),
        mapped(Ipv4Addr::new(10, 1, 2, 3)),
    ] {
        assert!(plain_may_reach(private, true), "{private}");
        assert!(!plain_may_reach(private, false), "{private}");
    }
    for other in [
        v4(192, 0, 2, 7),
        v4(8, 8, 8, 8),
        v4(172, 32, 0, 1),
        v4(100, 63, 0, 1),
        v4(100, 128, 0, 1),
        v4(169, 254, 169, 254),
        v4(0, 0, 0, 0),
        v6(0x2001),
        v6(0xfe80),
        mapped(Ipv4Addr::new(8, 8, 8, 8)),
    ] {
        assert!(!plain_may_reach(other, true), "{other}");
    }
}

/// What the long requests of a session hold is bounded: one that finds no room waits, and passes once there is some. A
/// short one waits for nobody.
#[test]
fn a_long_request_waits_for_room_and_a_short_one_does_not() {
    let (port, seen) = keeping_server();
    let place = Place::new("room");
    let sock = place.0.join("relay.sock");
    let _proxy = held(&sock, port, "qwen");
    let long = |name: &str| {
        let text = "a".repeat(40 * 1024 * 1024);
        post(
            "/v1/messages",
            &format!(r#"{{"model":"qwen","{name}":"{text}"}}"#),
        )
    };
    let first = long("first");
    let mut slow = UnixStream::connect(&sock).unwrap();
    let (begun, rest) = first.as_bytes().split_at(2 * 1024 * 1024);
    slow.write_all(begun).unwrap();
    std::thread::scope(|all| {
        let (done, ended) = std::sync::mpsc::channel();
        let sock = &sock;
        all.spawn(move || {
            let mut conn = UnixStream::connect(sock).unwrap();
            conn.write_all(long("second").as_bytes()).unwrap();
            let mut said = String::new();
            conn.read_to_string(&mut said).unwrap();
            done.send(said).unwrap();
        });
        assert!(ended.recv_timeout(Duration::from_secs(3)).is_err());
        assert!(whole(sock, &post("/v1/messages", r#"{"model":"qwen"}"#)).ends_with("ok"));
        slow.write_all(rest).unwrap();
        let mut said = String::new();
        slow.read_to_string(&mut said).unwrap();
        assert!(said.ends_with("ok"), "{said}");
        let said = ended.recv_timeout(Duration::from_secs(60)).unwrap();
        assert!(said.ends_with("ok"), "{said}");
    });
    let seen = seen.lock().unwrap();
    let order: Vec<bool> = seen.iter().map(|r| r.len() > 1024 * 1024).collect();
    assert_eq!(order, [false, true, true]);
}

/// A server that takes no more of a long request: one in chunks keeps only the room it needs once it is read, and one
/// whose program has gone keeps none.
#[test]
fn a_request_that_a_server_does_not_read_keeps_no_more_room_than_it_needs() {
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let place = Place::new("silent");
    let sock = place.0.join("relay.sock");
    let _proxy = held(&sock, silent.local_addr().unwrap().port(), "qwen");
    let text = |mb: usize| "a".repeat(mb * 1024 * 1024);
    let other = |mb| {
        post(
            "/v1/messages",
            &format!(r#"{{"model":"other","x":"{}"}}"#, text(mb)),
        )
    };
    let body = format!(r#"{{"model":"qwen","x":"{}"}}"#, text(20));
    let chunked = format!(
        "POST /v1/messages HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
        body.len()
    );
    let mut stays = UnixStream::connect(&sock).unwrap();
    stays.write_all(chunked.as_bytes()).unwrap();
    assert!(whole(&sock, &other(2)).starts_with("HTTP/1.1 403 "));
    let mut goes = UnixStream::connect(&sock).unwrap();
    goes.write_all(post("/v1/messages", &body).as_bytes())
        .unwrap();
    drop((stays, goes));
    assert!(whole(&sock, &other(60)).starts_with("HTTP/1.1 403 "));
}
