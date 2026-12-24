//! Reading a request and writing an answer: the head and body within their limits and times, the kept and gzipped
//! files of the page, and the page with its nonce.

use super::*;

pub(super) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(a), Some(b)) => {
                    out.push(a * 16 + b);
                    i += 3;
                }
                _ => {
                    out.push(b'%');
                    i += 1;
                }
            },
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The id of the hook a path names, when it names one: `/hooks/ID`.
pub(super) fn hook_of(path: &str) -> Option<&str> {
    path.strip_prefix("/hooks/")
}

/// A request that could not be read: the answer's status, why, and the hook it was for when it was for one.
type Unread = (u16, &'static str, Option<String>);

/// Read one request: the head up to the blank line, then as many body bytes as it declares. `most` says, from the
/// path and the head, how long a body it may have.
pub(super) fn read_request(
    stream: &mut Conn,
    most: &dyn Fn(&str, &HashMap<String, String>) -> usize,
) -> Result<Request, Unread> {
    let mut hook = None;
    read_request_for(stream, &mut hook, most).map_err(|(status, why)| (status, why, hook))
}

/// The answer to a POST that does not say how long its body is: what to send.
pub(super) const NO_LENGTH: &str =
    "a POST says how long its body is: send Content-Length (0 for no body), and no \
     Transfer-Encoding. With curl, add -d '{}' to a POST with no body";

/// `most` says, from the path and the head, how long a body this request may have ([`MAX_BODY`] at most).
/// `refused_hook` is set to the hook's id when a request to one is refused from its head for its body.
fn read_request_for(
    stream: &mut Conn,
    refused_hook: &mut Option<String>,
    most: &dyn Fn(&str, &HashMap<String, String>) -> usize,
) -> Result<Request, (u16, &'static str)> {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    // The head must come whole within HEAD_SECS of the connection, however slowly its bytes arrive: otherwise anyone
    // who reaches the port could hold every one of the MAX_OPEN connections with a byte now and then.
    let started = Instant::now();
    let head_end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if data.len() > MAX_HEAD {
            return Err((431, "the request head is too long"));
        }
        if !wait_at_most(stream, started, HEAD_SECS) {
            return Err((408, "the request took too long to arrive"));
        }
        match stream.read(&mut buf) {
            Err(e) if timed_out(&e) => return Err((408, "the request took too long to arrive")),
            Ok(0) | Err(_) => return Err((400, "the request ended early")),
            Ok(n) => data.extend_from_slice(&buf[..n]),
        }
    };
    let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    if method.is_empty() || !target.starts_with('/') {
        return Err((400, "not an HTTP request"));
    }
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    let path_of = target.split_once('?').map_or(target, |(path, _)| path);
    // Before anything else looks at it. A body sent in pieces is never read as empty, nor by a length named beside it:
    // the two could disagree on where the request ends.
    if method == "POST"
        && (headers.contains_key("transfer-encoding") || !headers.contains_key("content-length"))
    {
        *refused_hook = hook_of(path_of).map(str::to_string);
        return Err((411, NO_LENGTH));
    }
    let length: usize = match headers.get("content-length") {
        Some(text) => text
            .parse()
            .map_err(|_| (400, "content-length is not a number"))?,
        None => 0,
    };
    let limit = most(path_of, &headers).min(MAX_BODY);
    if let Some(id) = hook_of(path_of).filter(|_| length > limit) {
        *refused_hook = Some(id.to_string());
        // What it sends is read and dropped, up to what any request may hold and for BODY_SECS in all, so that the
        // sender reads the answer and not a connection that closed on it. Nothing of it is kept.
        let dropping = Instant::now();
        let mut left = length
            .min(MAX_BODY)
            .saturating_sub(data.len() - head_end - 4);
        while left > 0 && wait_at_most(stream, dropping, BODY_SECS) {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => left = left.saturating_sub(n),
            }
        }
        return Err((413, "the request is too large"));
    }
    if length > MAX_BODY {
        return Err((413, "the request is too large"));
    }
    if length > limit {
        return Err((413, "the request is too large: sign in first"));
    }
    let mut body = data[head_end + 4..].to_vec();
    // The body too, at a pace a slow phone keeps: some 16 KB a second, and never less than BODY_SECS.
    let body_secs = BODY_SECS + (length / (16 * 1024)) as u64;
    let body_started = Instant::now();
    while body.len() < length {
        if !wait_at_most(stream, body_started, body_secs) {
            return Err((408, "the request took too long to arrive"));
        }
        match stream.read(&mut buf) {
            Err(e) if timed_out(&e) => return Err((408, "the request took too long to arrive")),
            Ok(0) | Err(_) => return Err((400, "the request body ended early")),
            Ok(n) => body.extend_from_slice(&buf[..n]),
        }
    }
    body.truncate(length);
    let (path, query_text) = target.split_once('?').unwrap_or((target, ""));
    let query = query_text
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    Ok(Request {
        method: method.to_string(),
        path: path.to_string(),
        query,
        headers,
        body,
        secure: stream.secure(),
    })
}

/// Close a connection whose request was answered without its body being read. A connection closed with bytes unread is
/// reset, and its sender may then lose the answer: so the answer is ended first, and what still comes is read and
/// dropped, never as a request, until the sender closes, up to what any request may hold and for BODY_SECS in all.
pub(super) fn close_unread(stream: &mut Conn) {
    stream.end_writing();
    let started = Instant::now();
    let mut left = MAX_BODY;
    let mut buf = [0u8; 4096];
    while left > 0 && wait_at_most(stream, started, BODY_SECS) {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => left = left.saturating_sub(n),
        }
    }
}

/// How long a request's head may take to arrive, from the connection, and its body at least, from the head.
pub(super) const HEAD_SECS: u64 = 10;
pub(super) const BODY_SECS: u64 = 10;

/// Set the next read to wait no later than `secs` after `since`; false when that time has passed.
/// A read that waited out the time `wait_at_most` left it: the request is late, not broken.
fn timed_out(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
    )
}

fn wait_at_most(stream: &Conn, since: Instant, secs: u64) -> bool {
    let Some(left) = Duration::from_secs(secs).checked_sub(since.elapsed()) else {
        return false;
    };
    stream
        .set_read_timeout(Some(left.max(Duration::from_millis(1))))
        .is_ok()
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

/// The page may load only what this server gives it, and no other page may put it in a frame.
pub(super) const PAGE_RULES: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; \
                          base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub(super) fn respond(stream: &mut Conn, status: u16, content_type: &str, body: &[u8]) {
    respond_with(stream, status, content_type, body, "")
}

/// A response with more header lines, each ending in CRLF.
pub(super) fn respond_with(
    stream: &mut Conn,
    status: u16,
    content_type: &str,
    body: &[u8],
    more: &str,
) {
    let more = format!("Cache-Control: no-store\r\n{more}");
    respond_cached(stream, status, content_type, body, &more, PAGE_RULES)
}

/// The page's own files change only with a new build of Workroom. A browser keeps each one and asks each time
/// whether it changed (the ETag), so a page load on a phone does not fetch them again; one that takes gzip gets a copy
/// made once, about a quarter of the size.
struct Kept {
    tag: String,
    gz: Vec<u8>,
}

fn kept(body: &'static str) -> &'static Kept {
    static ALL: OnceLock<Mutex<HashMap<usize, &'static Kept>>> = OnceLock::new();
    let mut all = lock(ALL.get_or_init(Default::default));
    all.entry(body.as_ptr() as usize).or_insert_with(|| {
        use sha2::{Digest, Sha256};
        let sum = Sha256::digest(body.as_bytes());
        let tag = ledger::hex::hex(&sum[..12]);
        Box::leak(Box::new(Kept {
            tag,
            gz: gzip(body.as_bytes()),
        }))
    })
}

/// Does the browser take gzip? `gzip;q=0` says it does not.
fn takes_gzip(req: &Request) -> bool {
    req.headers.get("accept-encoding").is_some_and(|v| {
        v.split(',').any(|part| {
            let mut bits = part.split(';').map(str::trim);
            let gzip = bits.next().is_some_and(|n| n.eq_ignore_ascii_case("gzip"));
            let q = bits
                .find_map(|b| {
                    b.strip_prefix("q=")
                        .and_then(|q| q.trim().parse::<f32>().ok())
                })
                .unwrap_or(1.0);
            gzip && q > 0.0
        })
    })
}

/// What a request for one of the page's own files gets: the status, the extra header lines and the body.
pub(super) fn kept_reply(req: &Request, body: &'static str) -> (u16, String, &'static [u8]) {
    let k = kept(body);
    let gz = takes_gzip(req);
    let tag = if gz {
        format!("\"{}-gz\"", k.tag)
    } else {
        format!("\"{}\"", k.tag)
    };
    let same = req
        .headers
        .get("if-none-match")
        .is_some_and(|t| t.split(',').any(|t| t.trim() == tag));
    let mut more = format!("Cache-Control: no-cache\r\nETag: {tag}\r\nVary: Accept-Encoding\r\n");
    if gz {
        more.push_str("Content-Encoding: gzip\r\n");
    }
    let body: &'static [u8] = match (same, gz) {
        (true, _) => b"",
        (false, true) => &k.gz,
        (false, false) => body.as_bytes(),
    };
    (if same { 304 } else { 200 }, more, body)
}

pub(super) fn respond_kept(
    stream: &mut Conn,
    req: &Request,
    content_type: &str,
    body: &'static str,
) {
    let (status, more, body) = kept_reply(req, body);
    respond_cached(stream, status, content_type, body, &more, PAGE_RULES)
}

/// Like respond_with, but the caller says how long it may be kept and under which page rules.
fn respond_cached(
    stream: &mut Conn,
    status: u16,
    content_type: &str,
    body: &[u8],
    more: &str,
    rules: &str,
) {
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {rules}\r\n\
         {more}Connection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/// gzip (RFC 1952) around the deflate miniz_oxide makes: a fixed header, then the CRC-32 and the length.
fn gzip(data: &[u8]) -> Vec<u8> {
    gzip_at(data, 9)
}

/// gzip at a level from 1 (fastest) to 9 (smallest).
pub(super) fn gzip_at(data: &[u8], level: u8) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
    out.extend(miniz_oxide::deflate::compress_to_vec(data, level));
    out.extend(crc32(data).to_le_bytes());
    out.extend((data.len() as u32).to_le_bytes());
    out
}

pub(super) fn crc32(data: &[u8]) -> u32 {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
            *slot = c;
        }
        t
    });
    !data.iter().fold(!0u32, |c, &b| {
        table[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8)
    })
}

/// Which page this program serves: a short sum of the files the page is made of. The page carries the one it was
/// loaded with and `GET /api/state` says the one served now, so a tab left open across an update can say that it still
/// shows the page from before (`web-app/src/shell/Updated.tsx`). The same files give the same sum: a restart that
/// changed nothing on the page asks nobody to load it again.
pub(super) fn page_build() -> &'static str {
    static BUILD: OnceLock<String> = OnceLock::new();
    BUILD.get_or_init(|| {
        use sha2::{Digest, Sha256};
        let mut all = Sha256::new();
        for (name, built) in [
            ("index.html", INDEX_HTML),
            ("ui.js", UI_JS),
            ("ui-pages.js", UI_PAGES_JS),
            ("ui-graph.js", UI_GRAPH_JS),
            ("ui.css", UI_CSS),
        ] {
            all.update(page_text(name, built).as_bytes());
            all.update([0]);
        }
        ledger::hex::hex(&all.finalize()[..8])
    })
}

/// The page itself, with a fresh number used once (a nonce) for this response. The page's components may add
/// `<style>` elements (a menu's scroll lock, for one); only elements carrying this response's nonce are applied.
/// Inline `style="…"` attributes stay refused.
pub(super) fn page_with_nonce(nonce: &str) -> (String, String) {
    let rules = PAGE_RULES.replacen(
        "style-src 'self';",
        &format!("style-src 'self'; style-src-elem 'self' 'nonce-{nonce}';"),
        1,
    );
    let page = page_text("index.html", INDEX_HTML)
        .replace("__CSP_NONCE__", nonce)
        .replace("__PAGE_BUILD__", page_build());
    (page, rules)
}

pub(super) fn respond_page(stream: &mut Conn, more: &str) {
    let Ok(nonce) = password::random_hex::<16>() else {
        return respond(
            stream,
            500,
            "text/plain; charset=utf-8",
            b"no random bytes for the page\n",
        );
    };
    let (page, rules) = page_with_nonce(&nonce);
    respond_cached(
        stream,
        200,
        "text/html; charset=utf-8",
        page.as_bytes(),
        &format!("Cache-Control: no-store\r\n{more}"),
        &rules,
    )
}

/// An answer of the API to the page: gzipped when the browser takes it and the answer is long enough to gain from it
/// (a task's view, with its conversation, runs to megabytes; gzipped it is about a fifth, which on Wi-Fi or a phone is
/// most of the wait). Made at a fast level: it is made for each answer, not once as the page's own files are.
/// The page's cookie is `SameSite=Strict`, so no other site's page can have the browser fetch an answer with it and
/// watch its size (BREACH).
pub(super) fn respond_json_to(stream: &mut Conn, req: &Request, status: u16, body: &Value) {
    let (bytes, more) = json_reply(req, body);
    respond_with(
        stream,
        status,
        "application/json; charset=utf-8",
        &bytes,
        more,
    );
}

/// The body of an API answer and its extra header lines: gzipped when [`respond_json_to`] says so.
pub(super) fn json_reply(req: &Request, body: &Value) -> (Vec<u8>, &'static str) {
    let text = body.to_string();
    if text.len() < GZIP_FROM || !takes_gzip(req) {
        return (text.into_bytes(), "Vary: Accept-Encoding\r\n");
    }
    (
        gzip_at(text.as_bytes(), 3),
        "Content-Encoding: gzip\r\nVary: Accept-Encoding\r\n",
    )
}

/// Below this many bytes an answer goes as it is: gzip would save less than its own cost.
pub(super) const GZIP_FROM: usize = 1400;

pub(super) fn respond_json(stream: &mut Conn, status: u16, body: &Value) {
    respond(
        stream,
        status,
        "application/json; charset=utf-8",
        body.to_string().as_bytes(),
    );
}
