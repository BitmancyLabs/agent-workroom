//! What the person's own model server answers when asked: for its account's `usage` in `GET /api/accounts`, for how
//! many agents it answers at once (`serving.rs`) and for whether its model reads pictures (`composer/offers.rs`).
//!
//! - [`server_answers`]: whether it answers `GET /v1/models` within three seconds, its status, and, from a list in its
//!   answer, the names of the models it offers and whether the account's model is one of them.
//! - [`server_props`]: what llama.cpp's `GET /props` says of the model it serves, read by [`share_of`] and
//!   [`server_vision`].
//! - [`key_usage`]: an account with a provider's key is not asked, and says why.
//!
//! An HTTPS server is not asked: this check speaks no TLS. Nothing is kept here between two questions.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Instant;

use agent::server::{ModelServer, Scheme, PLACEHOLDER_TOKEN};

use super::*;

/// How long a model server is given to answer.
const SERVER_TIME: Duration = Duration::from_secs(3);
/// The most of a model server's answer that is read, and the most model names kept from it.
const MAX_MODELS_ANSWER: usize = 256 << 10;
const MAX_MODELS_LISTED: usize = 50;

/// A key account's usage: not known, with why. A provider's key has no documented request that says what is left
/// of its budget without an administrator's key or a request that costs tokens, and Workroom sends neither: the key
/// leaves its file only for the requests of a task.
pub(super) fn key_usage(server: &ModelServer) -> Value {
    json!({
        "known": false,
        "why": format!(
            "a key's use is not asked: {} has no request that says what is left of a key's budget without spending \
             from it, and Workroom sends the key only with a task's own requests. Its use is on the provider's own \
             page",
            server.place()
        ),
    })
}

/// A connection to the person's model server, from this machine, outside any sandbox, made before `until`.
fn connect(server: &ModelServer, until: Instant) -> Option<TcpStream> {
    let left = || until.saturating_duration_since(Instant::now());
    (server.host.as_str(), server.port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut addrs| {
            addrs.find_map(|a| {
                let wait = left();
                (!wait.is_zero())
                    .then(|| TcpStream::connect_timeout(&a, wait).ok())
                    .flatten()
            })
        })
}

/// One `GET path` on a plain-HTTP connection to the server, with the placeholder for a token, read until `until`: the
/// answer's status and the whole of what was read (head and body). The body is read only when `body` says so of the
/// status, until the server ends it, it is whole, or [`MAX_MODELS_ANSWER`] is read. Err: why there is no answer.
fn get_on(
    mut conn: TcpStream,
    place: &str,
    path: &str,
    until: Instant,
    body: impl Fn(u16) -> bool,
) -> Result<(u16, Vec<u8>), String> {
    let left = || until.saturating_duration_since(Instant::now());
    let ask = format!(
        "GET {path} HTTP/1.1\r\nHost: {place}\r\nAuthorization: Bearer {PLACEHOLDER_TOKEN}\r\nAccept: \
         application/json\r\nConnection: close\r\n\r\n"
    );
    let _ = conn.set_write_timeout(Some(left().max(Duration::from_millis(1))));
    if conn.write_all(ask.as_bytes()).is_err() {
        return Err(format!("{place} closed the connection"));
    }
    let mut answer = Vec::new();
    let mut buf = [0u8; 256];
    let mut read = |answer: &mut Vec<u8>| -> bool {
        let wait = left();
        if wait.is_zero() || conn.set_read_timeout(Some(wait)).is_err() {
            return false;
        }
        match conn.read(&mut buf) {
            Ok(0) | Err(_) => false,
            Ok(n) => {
                answer.extend_from_slice(&buf[..n]);
                true
            }
        }
    };
    while !answer.contains(&b'\n') && answer.len() < 1024 && read(&mut answer) {}
    let Some(status) = status_of(&answer) else {
        return Err(format!(
            "{place} gave no HTTP answer within {} seconds",
            SERVER_TIME.as_secs()
        ));
    };
    if body(status) {
        while answer.len() < MAX_MODELS_ANSWER && !whole(&answer) && read(&mut answer) {}
    }
    Ok((status, answer))
}

/// Does the person's model server answer? One `GET /v1/models`, from this machine, outside any sandbox, with the
/// placeholder for a token; the whole of it is given [`SERVER_TIME`]. The status of the answer is read and, for an
/// answer of 2xx, the names of the models it lists (`models`, at most [`MAX_MODELS_LISTED`]) and whether the account's
/// model is one of them (`model_listed`); both are left out when the answer holds no list.
pub(super) fn server_answers(server: &ModelServer) -> Value {
    let place = server.place();
    let source = format!("GET {}/v1/models", server.base_url());
    let until = Instant::now() + SERVER_TIME;
    let conn = connect(server, until);
    if server.scheme == Scheme::Https {
        return json!({
            "known": false,
            "source": source,
            "connects": conn.is_some(),
            "why": "an HTTPS server is not asked: this check speaks no TLS. Only whether its port takes a \
                    connection is told",
        });
    }
    let no =
        |why: String| json!({"known": true, "source": source, "server_answers": false, "why": why});
    let Some(conn) = conn else {
        return no(format!(
            "{place} took no connection within {} seconds",
            SERVER_TIME.as_secs()
        ));
    };
    match get_on(conn, &place, "/v1/models", until, |s| {
        (200..300).contains(&s)
    }) {
        Ok((status, answer)) => {
            let mut v = json!({
                "known": true, "source": source, "server_answers": true, "status": status,
                "ok": (200..300).contains(&status),
            });
            if let Some(models) = models_in(&answer).filter(|_| (200..300).contains(&status)) {
                v["model_listed"] = json!(models.contains(&server.model));
                v["models"] = json!(models
                    .into_iter()
                    .take(MAX_MODELS_LISTED)
                    .collect::<Vec<_>>());
            }
            // How many agents it answers at once, and the room each gets, when it says (llama.cpp's does).
            if (200..300).contains(&status) {
                if let Some((at_once, room)) = server_props(server).as_ref().and_then(share_of) {
                    v["at_once"] = json!(at_once);
                    if let Some(room) = room {
                        v["room"] = json!(room);
                    }
                }
            }
            v
        }
        Err(why) => no(why),
    }
}

/// What a plain-HTTP model server of the person's own with no key says of the model it serves, as llama.cpp's server
/// answers it: `GET /props?model=MODEL&autoload=false`. A llama.cpp router reads the model from the query, and with
/// `autoload=false` it answers only of a model it has loaded, instead of loading one (many gigabytes) to answer a
/// question; a server of one model reads neither. None: not known (another kind of server, a key account, HTTPS, no
/// answer, not JSON).
pub(super) fn server_props(server: &ModelServer) -> Option<Value> {
    if server.scheme == Scheme::Https || server.key.is_some() || server.model.is_empty() {
        return None;
    }
    // The model's name goes in the query as it is when it holds only letters, digits and `-._:`; else none is named.
    let named = server
        .model
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-._:".contains(c));
    let path = if named {
        format!("/props?model={}&autoload=false", server.model)
    } else {
        "/props".to_string()
    };
    let until = Instant::now() + SERVER_TIME;
    let (status, answer) = get_on(
        connect(server, until)?,
        &server.place(),
        &path,
        until,
        |s| (200..300).contains(&s),
    )
    .ok()?;
    if !(200..300).contains(&status) {
        return None;
    }
    json_in(&answer).filter(Value::is_object)
}

/// Can the account's model read pictures? llama.cpp's `GET /props` says `modalities.vision` ([`server_props`]), which
/// is false when the model was loaded without its vision part (an mmproj file). Such a server answers a picture in a
/// message with an error, and the turn fails. None: not known; the account's program is then taken at its word.
pub(super) fn server_vision(server: &ModelServer) -> Option<bool> {
    server_props(server)?["modalities"]["vision"].as_bool()
}

/// The most requests a server can be said to answer at once, and the most tokens of room it can be said to give each:
/// a larger number in an answer is not a count of anything, and is read as no answer.
const MAX_AT_ONCE: u64 = 4096;
const MAX_ROOM: u64 = 100_000_000;

/// How many requests a model server answers at once, and how many tokens of room it gives each, from what its
/// `GET /props` said: llama.cpp's `total_slots` (its `--parallel`) and its slots' `n_ctx`
/// (`default_generation_settings`). A server with one slot answers one request and keeps the next waiting until it
/// ends. None when the answer does not say how many.
pub(in crate::engine) fn share_of(props: &Value) -> Option<(u32, Option<u32>)> {
    let at_once = props["total_slots"]
        .as_u64()
        .filter(|n| (1..=MAX_AT_ONCE).contains(n))?;
    let room = props["default_generation_settings"]["n_ctx"]
        .as_u64()
        .filter(|n| (1..=MAX_ROOM).contains(n));
    Some((at_once as u32, room.map(|n| n as u32)))
}

/// An HTTP answer's head and body, when the head has ended.
fn split_answer(answer: &[u8]) -> Option<(String, &[u8])> {
    let at = answer.windows(4).position(|w| w == b"\r\n\r\n")?;
    Some((
        String::from_utf8_lossy(&answer[..at]).to_lowercase(),
        &answer[at + 4..],
    ))
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim() == name)
        .map(|(_, v)| v.trim())
}

/// Whether an answer is all there: its body as long as its `Content-Length`, or a chunked body's last chunk read.
fn whole(answer: &[u8]) -> bool {
    let Some((head, body)) = split_answer(answer) else {
        return false;
    };
    if let Some(n) = header(&head, "content-length").and_then(|n| n.parse::<usize>().ok()) {
        return body.len() >= n;
    }
    header(&head, "transfer-encoding").is_some_and(|t| t.contains("chunked"))
        && body.windows(5).any(|w| w == b"0\r\n\r\n")
}

/// The body of an answer whose body comes in chunks, put together; what cannot be read ends it.
fn unchunk(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = body.windows(2).position(|w| w == b"\r\n") {
        let size = String::from_utf8_lossy(&body[..eol]);
        let Ok(n) = usize::from_str_radix(size.split(';').next().unwrap_or("").trim(), 16) else {
            break;
        };
        let start = eol + 2;
        // The size is the server's word: one past what this answer holds ends it, however large.
        let Some(end) = start
            .checked_add(n)
            .filter(|&end| n > 0 && end <= body.len())
        else {
            break;
        };
        out.extend_from_slice(&body[start..end]);
        body = body.get(end + 2..).unwrap_or(&[]);
    }
    out
}

/// The JSON an answer's body holds, put together when it came in chunks.
fn json_in(answer: &[u8]) -> Option<Value> {
    let (head, body) = split_answer(answer)?;
    if header(&head, "transfer-encoding").is_some_and(|t| t.contains("chunked")) {
        serde_json::from_slice(&unchunk(body)).ok()
    } else {
        serde_json::from_slice(body).ok()
    }
}

/// The names of the models a `/v1/models` answer lists: the OpenAI shape's `data[].id` (what llama.cpp, vLLM and
/// Ollama answer), else a `models[]` list's `id`, `model` or `name`. None when the answer holds no such list.
fn models_in(answer: &[u8]) -> Option<Vec<String>> {
    let v = json_in(answer)?;
    let named = |list: &Value, keys: &[&str]| -> Option<Vec<String>> {
        let list = list.as_array()?;
        Some(
            list.iter()
                .filter_map(|m| keys.iter().find_map(|k| m[*k].as_str()))
                .map(str::to_string)
                .collect(),
        )
    };
    named(&v["data"], &["id"]).or_else(|| named(&v["models"], &["id", "model", "name"]))
}

/// The status of an HTTP answer, from its first line.
fn status_of(head: &[u8]) -> Option<u16> {
    let text = String::from_utf8_lossy(head);
    let mut words = text.lines().next()?.split(' ');
    if !words.next()?.starts_with("HTTP/1.") {
        return None;
    }
    words
        .next()?
        .parse::<u16>()
        .ok()
        .filter(|s| (100..600).contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn a_chunk_size_past_what_the_answer_holds_ends_the_body_without_a_panic() {
        // A size so large that adding it to the start overflows: the server's word, not this program's arithmetic.
        assert_eq!(unchunk(b"ffffffffffffffff\r\nabc\r\n0\r\n\r\n"), b"");
        assert_eq!(unchunk(b"2\r\nab\r\nffffffffffffffff\r\nabc\r\n"), b"ab");
        assert_eq!(
            unchunk(b"5\r\nab\r\n"),
            b"",
            "a chunk cut short is not taken"
        );
        assert_eq!(unchunk(b"2\r\nab\r\n1\r\nc\r\n0\r\n\r\n"), b"abc");
    }

    fn serve(answer: Option<&'static str>) -> ModelServer {
        let far = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for conn in far.incoming().flatten() {
                let mut conn = conn;
                let mut buf = [0u8; 1024];
                let _ = conn.read(&mut buf);
                match answer {
                    Some(text) => {
                        let _ = conn.write_all(text.as_bytes());
                    }
                    // Hold the connection and say nothing.
                    None => std::thread::sleep(Duration::from_secs(5)),
                }
            }
        });
        ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap()
    }

    fn serve_model(answer: &'static str, model: &str) -> ModelServer {
        let mut s = serve(Some(answer));
        s.model = model.to_string();
        s
    }

    #[test]
    fn a_model_servers_list_says_whether_it_offers_the_accounts_model() {
        // As llama.cpp's server answers (the shape of its answer, written for this test).
        let llama = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 105\r\n\r\n\
            {\"models\":[{\"name\":\"qwen3-coder\",\"model\":\"qwen3-coder\"}],\"object\":\"list\",\"data\":[{\"id\":\"qwen3-coder\"}]}";
        let here = server_answers(&serve_model(llama, "qwen3-coder"));
        assert_eq!(
            (&here["model_listed"], &here["models"]),
            (&json!(true), &json!(["qwen3-coder"])),
            "{here}"
        );
        let typo = server_answers(&serve_model(llama, "qwen-4"));
        assert_eq!(
            (&typo["ok"], &typo["model_listed"], &typo["models"]),
            (&json!(true), &json!(false), &json!(["qwen3-coder"])),
            "{typo}"
        );
        // In chunks, as a server that does not say the length sends it.
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
            10\r\n{\"data\":[{\"id\":\"\r\n\
            10\r\na\"},{\"id\":\"b\"}]}\r\n0\r\n\r\n";
        let two = server_answers(&serve_model(chunked, "b"));
        assert_eq!(
            (&two["model_listed"], &two["models"]),
            (&json!(true), &json!(["a", "b"])),
            "{two}"
        );
        // No list in the answer: nothing is said of the model.
        let bare = server_answers(&serve_model(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
            "m",
        ));
        assert!(
            bare.get("model_listed").is_none() && bare.get("models").is_none(),
            "{bare}"
        );
    }

    /// llama.cpp's server says whether the model it loaded reads pictures (`modalities.vision` of `GET /props`); any
    /// other answer, or none, says nothing.
    #[test]
    fn a_model_server_says_whether_its_model_reads_pictures() {
        let props = |vision: &str| -> &'static str {
            let body = format!(
                "{{\"model_alias\":\"m\",\"modalities\":{{\"vision\":{vision},\"audio\":false}}}}"
            );
            Box::leak(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_boxed_str())
        };
        assert_eq!(server_vision(&serve(Some(props("false")))), Some(false));
        assert_eq!(server_vision(&serve(Some(props("true")))), Some(true));
        // In chunks, too.
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
            12\r\n{\"modalities\":{\"vi\r\n\
            d\r\nsion\":false}}\r\n0\r\n\r\n";
        assert_eq!(server_vision(&serve(Some(chunked))), Some(false));
        assert_eq!(
            server_vision(&serve(Some(
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"
            ))),
            None
        );
        assert_eq!(
            server_vision(&serve(Some(
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}"
            ))),
            None
        );
        assert_eq!(server_vision(&serve(None)), None);
        // A key account's provider is never asked.
        let mut keyed = serve(Some(props("false")));
        keyed.key = Some(agent::server::KeyHeader {
            header: "x-api-key".into(),
            api: None,
        });
        assert_eq!(server_vision(&keyed), None);
    }

    /// llama.cpp's server says how many requests it answers at once (`total_slots`, its `--parallel`) and the room
    /// each gets (`default_generation_settings.n_ctx`); Accounts shows both. Another answer says nothing.
    #[test]
    fn a_model_server_says_how_many_agents_it_answers_at_once() {
        assert_eq!(
            share_of(&json!({"total_slots": 1, "default_generation_settings": {"n_ctx": 131072}})),
            Some((1, Some(131_072)))
        );
        assert_eq!(share_of(&json!({"total_slots": 4})), Some((4, None)));
        for not in [
            json!({}),
            json!({"total_slots": 0}),
            json!({"total_slots": -1}),
            json!({"total_slots": "4"}),
            json!({"total_slots": 1_000_000}),
        ] {
            assert_eq!(share_of(&not), None, "{not}");
        }
        // Too large a room is no room.
        assert_eq!(
            share_of(
                &json!({"total_slots": 2, "default_generation_settings": {"n_ctx": 1_000_000_000_u64}})
            ),
            Some((2, None))
        );
        // Asked with the list of models: one answer that holds both, as the test server gives every request.
        let body = r#"{"data":[{"id":"m"}],"total_slots":4,"default_generation_settings":{"n_ctx":32768}}"#;
        let answer: &'static str = Box::leak(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_boxed_str(),
        );
        let v = server_answers(&serve_model(answer, "m"));
        assert_eq!(
            (&v["at_once"], &v["room"]),
            (&json!(4), &json!(32768)),
            "{v}"
        );
        // A server that says nothing of it: nothing is said.
        let bare = server_answers(&serve_model(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
            "m",
        ));
        assert!(
            bare.get("at_once").is_none() && bare.get("room").is_none(),
            "{bare}"
        );
    }

    #[test]
    fn a_model_server_answers_or_does_not_within_three_seconds() {
        let up = server_answers(&serve(Some(
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
        )));
        assert_eq!(
            (
                &up["known"],
                &up["server_answers"],
                &up["status"],
                &up["ok"]
            ),
            (&json!(true), &json!(true), &json!(200), &json!(true)),
            "{up}"
        );
        assert!(up["source"].as_str().unwrap().ends_with("/v1/models"));
        // A server that wants a key still answers.
        let locked = server_answers(&serve(Some("HTTP/1.1 401 Unauthorized\r\n\r\n")));
        assert_eq!(
            (&locked["server_answers"], &locked["status"], &locked["ok"]),
            (&json!(true), &json!(401), &json!(false))
        );
        let noise = server_answers(&serve(Some("SSH-2.0-something\r\n")));
        assert_eq!(noise["server_answers"], json!(false), "{noise}");

        let started = Instant::now();
        let silent = server_answers(&serve(None));
        assert_eq!(silent["server_answers"], json!(false), "{silent}");
        assert!(
            started.elapsed() < Duration::from_millis(4500),
            "it waits three seconds, not more"
        );

        let gone = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = gone.local_addr().unwrap().port();
        drop(gone);
        let down =
            server_answers(&ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap());
        assert_eq!(
            (&down["known"], &down["server_answers"]),
            (&json!(true), &json!(false))
        );

        let tls =
            server_answers(&ModelServer::parse(&format!("https://127.0.0.1:{port}"), "m").unwrap());
        assert_eq!(
            (&tls["known"], &tls["connects"]),
            (&json!(false), &json!(false)),
            "{tls}"
        );
    }
}
