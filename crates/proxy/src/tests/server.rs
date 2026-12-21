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
