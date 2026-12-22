use std::cell::Cell;

use super::*;

fn piece(kind: &str, text: &str) -> String {
    json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "c", "update":
        {"sessionUpdate": kind, "content": {"type": "text", "text": text}}}})
    .to_string()
}

fn load(id: i64) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": "session/load", "params": {"sessionId": "c"}})
        .to_string()
}

fn answer(id: i64) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": {"modes": null}}).to_string()
}

fn prompt(text: &str) -> String {
    json!({"jsonrpc": "2.0", "id": 4, "method": "session/prompt", "params": {"sessionId": "c",
        "prompt": [{"type": "text", "text": text}]}})
    .to_string()
}

fn database() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(db::SCHEMA).unwrap();
    conn
}

fn put(conn: &Connection, turn: i64, dir: &str, body: &str) -> i64 {
    db::insert(
        conn,
        "INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (1, 1, ?1, ?2, ?3)",
        params![turn, dir, body],
    )
    .unwrap()
}

fn left(conn: &Connection) -> Vec<i64> {
    let mut st = conn.prepare("SELECT id FROM frames ORDER BY id").unwrap();
    let ids = st.query_map([], |r| r.get(0)).unwrap();
    ids.map(Result::unwrap).collect()
}

#[test]
fn only_pieces_of_the_conversation_are_repeats() {
    for kind in PIECES {
        assert!(sent_again(
            &serde_json::from_str(&piece(kind, "x")).unwrap()
        ));
        assert!(Head::of(&piece(kind, "x")).repeats(&piece(kind, "x")));
    }
    for other in [
        piece("available_commands_update", "x"),
        piece("current_mode_update", "x"),
        answer(2),
        load(2),
        json!({"jsonrpc": "2.0", "id": 2, "error": {"code": 1, "message": "session/update"}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission", "params": {"toolCall": {}}}).to_string(),
        json!({"jsonrpc": "2.0", "method": "session/update", "params": ["tool_call"]}).to_string(),
        json!({"jsonrpc": "2.0", "method": "other", "params": {"update": {"sessionUpdate": "tool_call"}}}).to_string(),
        json!("session/update").to_string(),
    ] {
        assert!(!sent_again(&serde_json::from_str(&other).unwrap()), "{other}");
        assert!(!Head::of(&other).repeats(&other), "{other}");
    }
    let broken = "a line that is no JSON: session/update tool_call";
    assert!(!Head::of(broken).repeats(broken));
}

#[test]
fn a_piece_kept_cut_short_is_still_known() {
    let cut = clip(&piece("tool_call_update", &"y".repeat(5000)), 3000);
    assert!(serde_json::from_str::<Value>(&cut).is_err());
    // The keys as serde_json writes them put the kind after the text: not known, so it would be kept.
    assert!(!Head::of(&cut).repeats(&cut));
    // As agents write them, the kind comes first.
    let agents = format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"c","update":{{"sessionUpdate":"tool_call_update","content":"{}"}}}}}}"#,
        "y".repeat(5000)
    );
    let cut = clip(&agents, 3000);
    assert!(Head::of(&cut).repeats(&cut));
    let torn = &agents[..3000];
    assert!(
        !Head::of(torn).repeats(torn),
        "cut by something else than Workroom"
    );
}

#[test]
fn the_repeats_between_a_load_and_its_answer_go_and_nothing_else() {
    let conn = database();
    let mut keep = Vec::new();
    // The turn it was said in.
    keep.push(put(&conn, 1, "out", &prompt("tell me of session/load")));
    keep.push(put(&conn, 1, "in", &piece("agent_message_chunk", "said")));
    // An answered load, with another turn's lines in between.
    keep.push(put(&conn, 2, "out", &load(2)));
    put(&conn, 2, "in", &piece("user_message_chunk", "again"));
    keep.push(put(&conn, 3, "in", &piece("agent_message_chunk", "new")));
    keep.push(put(
        &conn,
        2,
        "in",
        &piece("available_commands_update", "x"),
    ));
    keep.push(put(
        &conn,
        2,
        "in",
        r#"{"jsonrpc":"2.0","id":2,"method":"session/request_permission","params":{}}"#,
    ));
    keep.push(put(
        &conn,
        2,
        "out",
        r#"{"jsonrpc":"2.0","id":2,"result":{}}"#,
    ));
    keep.push(put(&conn, 2, "in", "no JSON: session/update"));
    let again = piece("tool_call", "again");
    put(&conn, 2, "in", &again);
    keep.push(put(&conn, 2, "in", &answer(2)));
    keep.push(put(&conn, 2, "out", &prompt("go on")));
    keep.push(put(&conn, 2, "in", &piece("agent_message_chunk", "new")));
    // An error is an answer too.
    keep.push(put(&conn, 4, "out", &load(2)));
    put(&conn, 4, "in", &again);
    keep.push(put(
        &conn,
        4,
        "in",
        r#"{"jsonrpc":"2.0","id":2,"error":{"code":-1,"message":"no"}}"#,
    ));
    assert_eq!(clear(&conn, &|| true), Ok(true));
    assert_eq!(left(&conn), keep);
    let all = cleared(&conn).unwrap();
    let bytes = piece("user_message_chunk", "again").len() + 2 * again.len();
    assert_eq!((all.lines, all.bytes), (3, bytes as i64));
}

#[test]
fn a_load_without_an_answer_clears_nothing() {
    let conn = database();
    let new = piece("agent_message_chunk", "new");
    let keep = [
        // The program ended while it loaded.
        (1, "out", load(2)),
        (1, "in", new.clone()),
        // The next turn's answer of the same id is not this one's.
        (2, "in", answer(2)),
        // The turn went on without one: what came then is new, whatever is answered later.
        (3, "out", load(2)),
        (3, "out", prompt("x")),
        (3, "in", new.clone()),
        (3, "in", answer(2)),
        // Words, not a request.
        (4, "out", prompt(&load(2))),
        (4, "in", new),
        (4, "in", answer(4)),
    ]
    .map(|(turn, dir, body)| put(&conn, turn, dir, &body));
    assert_eq!(clear(&conn, &|| true), Ok(true));
    assert_eq!(left(&conn), keep);
    assert_eq!(cleared(&conn).unwrap().lines, 0);
}

#[test]
fn a_clearing_that_was_stopped_goes_on_and_counts_on() {
    let conn = database();
    let first = put(&conn, 1, "out", &load(2));
    let lines = 3 * BATCH_LINES + 7;
    for _ in 0..lines {
        put(&conn, 1, "in", &piece("agent_message_chunk", "x"));
    }
    let last = put(&conn, 1, "in", &answer(2));
    // Stopped after some batch was deleted.
    let deleted = Cell::new(false);
    let stop_then = || {
        let now = cleared(&conn).unwrap().lines > 0;
        !deleted.replace(now) && !now
    };
    assert_eq!(clear(&conn, &stop_then), Ok(false));
    let part = cleared(&conn).unwrap();
    assert_eq!(
        (part.stage, part.lines),
        (Stage::Clearing, BATCH_LINES as i64)
    );
    assert_eq!(left(&conn).len(), lines + 2 - BATCH_LINES);
    assert_eq!(clear(&conn, &|| true), Ok(true));
    assert_eq!(left(&conn), [first, last]);
    assert_eq!(cleared(&conn).unwrap().lines, lines as i64);
    set_stage(&conn, Stage::Cleared).unwrap();
    let all = cleared(&conn).unwrap();
    assert_eq!((all.stage, all.lines), (Stage::Cleared, lines as i64));
}
