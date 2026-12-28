// A damaged or unreadable database or record.

use rusqlite::Connection;
use serde_json::json;
use testdir::TestDir;

use super::*;

#[test]
fn a_copy_takes_the_place_of_a_damaged_database_and_what_cannot_be_known_is_strict() {
    let t = TestDir::new("wr-database", "damaged");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    let whole = bytes(&home);
    std::fs::write(&file, vec![7u8; whole.len()]).unwrap();
    assert_eq!(put_back::lost(&home, &copy), None);
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.is_some() && !done.anchors);
    assert_eq!(
        all(&home, "SELECT * FROM rules").len() + all(&home, "SELECT * FROM project_rules").len(),
        0
    );
    assert_eq!(
        all(&home, "SELECT DISTINCT mode FROM tasks"),
        [json!({"mode": "ask"})]
    );
    assert!(
        !verified(&home),
        "the entries since the copy are said to be unknown"
    );
    // The record names task 7, so its number is not given again.
    let conn = open(&home).unwrap();
    conn.execute("INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (1, 'n', 'p', 'draft', 1)", []).unwrap();
    assert_eq!(conn.last_insert_rowid(), 8);
    assert!(
        std::fs::read(copies::folder(&home).join(done.aside.unwrap())).unwrap()
            == vec![7u8; whole.len()]
    );
}

#[test]
fn a_database_damaged_in_the_records_part_alone_is_said_and_one_that_cannot_be_opened_is_left() {
    let t = TestDir::new("wr-database", "part-damaged");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    // Only the page of the record's hashes is overwritten: the rest of the database still reads.
    let page: i64 = raw(&home)
        .query_row(
            "SELECT rootpage FROM sqlite_master WHERE name = 'ledger_index'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mut whole = bytes(&home);
    let at = (page as usize - 1) * 4096;
    whole[at..at + 4096].fill(0xff);
    std::fs::write(&file, &whole).unwrap();
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.unwrap().contains("malformed") && !done.anchors);
    assert!(!verified(&home));
    // Something that is no file at all is not taken for a damaged database.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let e = put_back::put_back(&home, &copy, 1_800_000_200).unwrap_err();
    assert!(e.contains("could not be opened") && file.is_dir(), "{e}");
}

#[test]
fn a_readable_database_never_gives_up_its_anchors() {
    let t = TestDir::new("wr-database", "sr-fallback");
    let home = data(&t);
    let copy = went_on(&home);
    // Any failure while the copy is made ready stands in for a full disk at that moment: it is refused, and nothing of the
    // present database is given up.
    let c = Connection::open(copies::folder(&home).join(&copy.name)).unwrap();
    c.execute_batch(
        "CREATE TRIGGER full BEFORE INSERT ON meter BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
    )
    .unwrap();
    drop(c);
    let r = put_back::put_back(&home, &copy, 1_800_000_100);
    assert!(r.is_err(), "{r:?}");
    assert!(verified(&home) && files(&home) == [copy.name]);
}

#[test]
fn a_database_that_cannot_be_written_now_is_not_a_damaged_one() {
    use std::os::unix::fs::PermissionsExt;
    let t = TestDir::new("wr-database", "sr-readonly");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let r = put_back::put_back(&home, &copy, 1_800_000_100);
    assert!(r.map_or(true, |d| d.anchors));
}

#[test]
fn going_on_after_anchors_were_lost_hides_nothing() {
    let t = TestDir::new("wr-database", "sr-after");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    let whole = bytes(&home);
    std::fs::write(&file, vec![7u8; whole.len()]).unwrap();
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    for i in 0..3 {
        let r = append_as_person(&home, "workroom.start", "workroom", json!({"i": i}));
        r.unwrap();
        assert!(!verified(&home));
    }
    drop(open(&home).unwrap());
    assert!(!verified(&home));
}

#[test]
fn a_damaged_page_elsewhere_keeps_the_anchors() {
    let t = TestDir::new("wr-database", "sr-page");
    let home = data(&t);
    let copy = went_on(&home);
    let file = crate::paths::db_file(&home);
    let page: i64 = raw(&home)
        .query_row(
            "SELECT rootpage FROM sqlite_master WHERE name = 'rules'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mut whole = bytes(&home);
    let at = (page as usize - 1) * 4096;
    whole[at..at + 4096].fill(0xff);
    std::fs::write(&file, &whole).unwrap();
    let rec = crate::paths::record_file(&home);
    let text = std::fs::read_to_string(&rec).unwrap();
    std::fs::write(&rec, text.lines().next().unwrap().to_string() + "\n").unwrap();
    assert!(!verified(&home), "the cut is known before");
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    assert!(done.unread.is_some() && done.anchors);
    assert!(!verified(&home), "and after");
    assert_eq!(
        all(&home, "SELECT * FROM rules").len(),
        0,
        "what cannot be known is strict"
    );
    assert_eq!(
        log(&raw(&home)).unwrap()[0].3["record_checked_as_before"],
        json!(true)
    );
}
