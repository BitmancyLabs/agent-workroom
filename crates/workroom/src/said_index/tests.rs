use std::cell::Cell;

use testdir::TestDir;

use super::*;
use crate::db;

/// In these tests an event's data is its text.
fn words(_: &str, data: &str) -> String {
    data.to_lowercase()
}

fn event(conn: &Connection, kind: &str, text: &str) -> i64 {
    db::insert(
        conn,
        "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (1, 1, 1, ?1, ?2)",
        [kind, text],
    )
    .unwrap()
}

/// The same as this Workroom writes one.
fn written(care: &Care, conn: &Connection, text: &str) -> i64 {
    write(care, conn, Some(&text.to_lowercase()), |c| {
        c.execute(
            "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (1, 1, 1, 'say', ?1)",
            [text],
        )?;
        Ok(c.last_insert_rowid())
    })
    .unwrap()
}

fn tended(care: &Care, conn: &Connection) -> usize {
    match tend(care, conn, &words, &|| true).unwrap() {
        Tended::Whole { added } => added,
        Tended::Stopped => panic!("nobody stopped it"),
    }
}

fn named(care: &Care, conn: &Connection, asked: &str) -> Option<Vec<i64>> {
    let mut all: Vec<i64> = care
        .named(conn, &["say"], &asked.to_lowercase())?
        .into_iter()
        .collect();
    all.sort_unstable();
    Some(all)
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Every three characters the index holds of anything, also of what was deleted.
fn held(conn: &Connection) -> Vec<String> {
    conn.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS temp.held USING fts5vocab('main', 'said_words', 'row')",
    )
    .unwrap();
    let mut st = conn.prepare("SELECT term FROM temp.held").unwrap();
    let all = st.query_map([], |r| r.get(0)).unwrap();
    all.collect::<Result<_, _>>().unwrap()
}

fn open(dir: &TestDir) -> Connection {
    db::open(&dir.join("a.db")).unwrap()
}

#[test]
fn it_names_what_may_hold_the_words_and_says_nothing_where_it_cannot_know() {
    let dir = TestDir::new("wr", "said-named");
    let (conn, care) = (open(&dir), Care::default());
    let old = event(&conn, "say", "An old NEEDLE");
    event(&conn, "tool_result", "a needle in what a tool printed");
    assert_eq!(named(&care, &conn, "needle"), None, "there is none yet");
    assert!(waits(&care, &conn).unwrap());
    assert_eq!(tended(&care, &conn), 1);
    assert!(!waits(&care, &conn).unwrap());
    let new = written(&care, &conn, "say \"needle\" twice");
    assert!(!waits(&care, &conn).unwrap());
    assert_eq!(named(&care, &conn, "needle"), Some(vec![old, new]));
    assert_eq!(named(&care, &conn, "\"NEEDLE\""), Some(vec![new]));
    assert_eq!(named(&care, &conn, "nowhere"), Some(vec![]));
    for unsure in ["", "ne", "nee\0dle"] {
        assert_eq!(named(&care, &conn, unsure), None, "{unsure:?}");
    }
    assert_eq!(care.named(&conn, &["say", "tool_result"], "needle"), None);
    // A long text is asked for by some of its parts only.
    let long: String = (0..400).map(|n| format!("{n} ")).collect();
    let whole_text = written(&care, &conn, &long);
    assert_eq!(named(&care, &conn, &long), Some(vec![whole_text]));
    assert!(question(&long).unwrap().matches(" AND ").count() < MOST_ASKED);
}

#[test]
fn what_another_program_writes_changes_or_deletes_is_noticed_and_brought_in() {
    let dir = TestDir::new("wr", "said-older");
    let (conn, care) = (open(&dir), Care::default());
    let (stays, goes, changes) = (
        event(&conn, "say", "the word stays"),
        event(&conn, "say", "quixotic word"),
        event(&conn, "say", "zebra word"),
    );
    tended(&care, &conn);
    let by_older = event(&conn, "say", "written by an older Workroom");
    assert!(waits(&care, &conn).unwrap(), "it is noticed");
    assert_eq!(
        named(&care, &conn, "older"),
        Some(vec![by_older]),
        "until it is brought in it counts as one that may hold any words"
    );
    conn.execute("DELETE FROM events WHERE id = ?1", [goes])
        .unwrap();
    conn.execute(
        "UPDATE events SET data = 'a walrus word' WHERE id = ?1",
        [changes],
    )
    .unwrap();
    assert!(named(&care, &conn, "walrus").unwrap().contains(&changes));
    assert_eq!(tended(&care, &conn), 2);
    assert!(!waits(&care, &conn).unwrap());
    assert_eq!(named(&care, &conn, "walrus"), Some(vec![changes]));
    assert_eq!(named(&care, &conn, "word"), Some(vec![stays, changes]));
    let held = held(&conn);
    assert!(held.contains(&"wal".to_string()) && held.contains(&"old".to_string()));
    for gone in ["qui", "xot", "zeb", "bra"] {
        assert!(!held.contains(&gone.to_string()), "{gone} is still there");
    }
    assert_eq!(look_through(&conn).unwrap(), None);
}

#[test]
fn many_deleted_texts_leave_no_word_also_when_the_clearing_is_stopped_in_the_middle() {
    let dir = TestDir::new("wr", "said-deleted");
    let (conn, care) = (open(&dir), Care::default());
    // Words of made-up letters, so that there are many different ones.
    let text = |n: u32, from: u32| -> String {
        (0..60)
            .filter_map(|i| char::from_u32(from + (n * 7919 + i * i * 31) % 5000))
            .collect()
    };
    for n in 0..1500 {
        event(&conn, "say", &text(n, 0x4e00));
        event(&conn, "say", &text(n, 0xac00));
    }
    tended(&care, &conn);
    conn.execute("DELETE FROM events WHERE id % 2 = 0", [])
        .unwrap();
    let steps = Cell::new(0);
    while tend(&care, &conn, &words, &|| {
        steps.set(steps.get() + 1);
        steps.get() % 3 != 0
    })
    .unwrap()
        == Tended::Stopped
    {}
    assert!(steps.get() > 6, "it took {} steps only", steps.get());
    let deleted = |s: &String| s.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c));
    let held = held(&conn);
    assert!(!held.is_empty() && !held.iter().any(deleted));
    assert_eq!(look_through(&conn).unwrap(), None);
    let some = text(700, 0x4e00).chars().take(5).collect::<String>();
    assert!(!named(&care, &conn, &some).unwrap().is_empty());
}

#[test]
fn one_that_was_stopped_goes_on_where_it_was_and_answers_only_when_it_is_whole() {
    let dir = TestDir::new("wr", "said-stopped");
    let conn = open(&dir);
    let all: Vec<i64> = (0..BATCH * 3)
        .map(|n| event(&conn, "say", &format!("needle {n}")))
        .collect();
    let steps = Cell::new(0);
    // The first step makes it, the second adds a part.
    let stopped = tend(&Care::default(), &conn, &words, &|| {
        steps.set(steps.get() + 1);
        steps.get() < 2
    });
    assert_eq!(stopped, Ok(Tended::Stopped));
    assert_eq!(
        count(&conn, "SELECT count(*) FROM said_words_docsize"),
        BATCH as i64
    );
    // What happens meanwhile, on both sides of where it stands.
    let new = written(&Care::default(), &conn, "a needle written meanwhile");
    conn.execute("DELETE FROM events WHERE id = ?1", [all[0]])
        .unwrap();
    conn.execute("DELETE FROM events WHERE id = ?1", [all[all.len() - 1]])
        .unwrap();
    drop(conn);
    let (conn, care) = (open(&dir), Care::default());
    assert_eq!(named(&care, &conn, "needle"), None);
    assert_eq!(tended(&care, &conn), BATCH * 2 - 1);
    let mut now = all[1..all.len() - 1].to_vec();
    now.push(new);
    assert_eq!(named(&care, &conn, "needle"), Some(now));
    assert_eq!(look_through(&conn).unwrap(), None);
}

/// Ways to damage it, each in a database of its own: what is done, and whether SQLite can still open it.
const DAMAGES: &[&str] = &[
    "UPDATE said_words_data SET block = X'00010203' WHERE id > 100",
    "DELETE FROM said_words_data WHERE id > 100",
    "DELETE FROM said_words_data",
    "UPDATE said_words_data SET block = X'FFFFFFFFFFFFFFFF' WHERE id = 10",
    "DELETE FROM said_words_docsize WHERE id % 2 = 0",
    "DROP TABLE said_words_docsize",
    "DROP TABLE said_words_config",
    "DROP TABLE said_words_data",
    "DROP TABLE said_words",
    "DROP TABLE said_due",
    "DROP TABLE said_fill",
    "DROP TABLE said_fill; CREATE TABLE said_fill (x)",
    "UPDATE said_fill SET rules = rules + 1",
];

#[test]
fn whatever_is_damaged_events_are_written_and_it_is_built_again() {
    for (n, damage) in DAMAGES.iter().enumerate() {
        let dir = TestDir::new("wr", &format!("said-damaged-{n}"));
        let conn = open(&dir);
        let mut all: Vec<i64> = (0..300)
            .map(|n| event(&conn, "say", &format!("needle number {n}")))
            .collect();
        tended(&Care::default(), &conn);
        conn.execute_batch(damage).unwrap();
        drop(conn);
        // Opened as a start does: with nothing to change, and so with no copy made first.
        let conn = db::open_with(
            &dir.join("a.db"),
            |_, _| -> Result<(), _> { panic!("{damage}: a copy is made for it") },
            |()| serde_json::json!({}),
        )
        .unwrap();
        let care = Care::default();
        let id = written(&care, &conn, "a needle after it");
        all.push(id);
        assert_eq!(
            count(&conn, "SELECT count(*) FROM events"),
            301,
            "{damage}: the event is written once"
        );
        // The look after a start finds it.
        if let Some(why) = look_through(&conn).unwrap() {
            care.is_wrong(&why);
        }
        assert!(waits(&care, &conn).unwrap(), "{damage}: not noticed");
        assert!(
            named(&care, &conn, "needle").is_none_or(|n| n == all),
            "{damage}: some are missing"
        );
        assert_eq!(tended(&care, &conn), 301, "{damage}");
        assert_eq!(named(&care, &conn, "needle"), Some(all), "{damage}");
        assert_eq!(look_through(&conn).unwrap(), None, "{damage}");
        let whole: String = conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        assert_eq!(whole, "ok", "{damage}");
    }
}

/// Damage that no error shows is found by the look after a start alone; every other also by the first search.
#[test]
fn a_search_that_meets_damage_says_nothing_from_then_on() {
    let dir = TestDir::new("wr", "said-met");
    let (conn, care) = (open(&dir), Care::default());
    for n in 0..300 {
        event(&conn, "say", &format!("needle number {n}"));
    }
    tended(&care, &conn);
    conn.execute_batch(DAMAGES[1]).unwrap();
    assert_eq!(named(&care, &conn, "needle"), None);
    assert!(waits(&care, &conn).unwrap());
    assert_eq!(tended(&care, &conn), 300);
    assert_eq!(named(&care, &conn, "needle").unwrap().len(), 300);
}

#[test]
fn an_event_that_the_database_refuses_leaves_the_index_as_it_is() {
    let dir = TestDir::new("wr", "said-refused");
    let (conn, care) = (open(&dir), Care::default());
    event(&conn, "say", "needle");
    tended(&care, &conn);
    let refused = write(&care, &conn, Some("needle"), |c| {
        c.execute("INSERT INTO events (ts) VALUES (NULL)", [])?;
        Ok(1)
    });
    assert!(refused.is_err());
    assert_eq!(
        count(
            &conn,
            "SELECT count(*) FROM sqlite_master WHERE type = 'trigger' AND name LIKE 'said%'"
        ),
        3
    );
    assert_eq!(named(&care, &conn, "needle").unwrap().len(), 1);
}

/// Each event adds a part; a write merges them only where nobody else did, and never fails for their number.
#[test]
fn the_parts_that_writes_add_are_merged_by_the_upkeep() {
    let dir = TestDir::new("wr", "said-parts");
    let (conn, care) = (open(&dir), Care::default());
    tended(&care, &conn);
    let parts = |conn: &Connection| count(conn, "SELECT count(DISTINCT segid) FROM said_words_idx");
    for n in 0..PARTS {
        assert!(!waits(&care, &conn).unwrap());
        written(&care, &conn, &format!("needle {n}"));
    }
    assert_eq!(parts(&conn), PARTS as i64);
    assert!(waits(&care, &conn).unwrap());
    assert_eq!(tended(&care, &conn), 0);
    assert!(!waits(&care, &conn).unwrap());
    assert!(parts(&conn) < 4, "{} parts are left", parts(&conn));
    // Nobody tends it.
    for n in 0..5000 {
        written(&care, &conn, &format!("needle {n}"));
    }
    assert!(parts(&conn) < 128, "{} parts", parts(&conn));
    assert_eq!(named(&care, &conn, "needle").unwrap().len(), 5000 + PARTS);
}
