//! How much memory a refused request to a model server takes. In a program of its own: what is measured is the whole
//! process's, so no other test may run beside it.
use proxy::{Proxy, Server};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

const SIZE: usize = 8 * 1024 * 1024;

/// The most memory this process had at once so far, in bytes.
fn most() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmHWM:")).unwrap();
    let kb: usize = line.split_whitespace().nth(1).unwrap().parse().unwrap();
    kb * 1024
}

/// A list where the model's name belongs is refused without being built.
#[test]
fn a_refused_body_takes_less_than_three_times_its_size() {
    let dir = std::path::PathBuf::from(format!(
        "/var/tmp/workroom-proxy-most-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("relay.sock");
    let server = Server {
        host: "127.0.0.1".into(),
        port: 9,
        model: Some("qwen".into()),
        password: None,
    };
    let proxy = Proxy::start_local(&sock, vec![], Some(server), None, None).unwrap();
    let mut conn = UnixStream::connect(&sock).unwrap();
    let before = most();
    let (begin, piece, end) = (r#"{"model":["#, "1,".repeat(4096), "1]}");
    let pieces = SIZE / piece.len();
    let length = begin.len() + pieces * piece.len() + end.len();
    let head = format!("POST /v1/messages HTTP/1.1\r\nContent-Length: {length}\r\n\r\n{begin}");
    conn.write_all(head.as_bytes()).unwrap();
    for _ in 0..pieces {
        conn.write_all(piece.as_bytes()).unwrap();
    }
    conn.write_all(end.as_bytes()).unwrap();
    let mut said = String::new();
    conn.read_to_string(&mut said).unwrap();
    let took = most() - before;
    drop(proxy);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(said.starts_with("HTTP/1.1 403 "), "{said}");
    assert!(took < 3 * SIZE, "{took} bytes for a body of {length}");
}
