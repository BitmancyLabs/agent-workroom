//! The index of what was said (`crate::said_index`) in a copy of the database, and when one is put back.

use rusqlite::Connection;
use testdir::TestDir;

use super::{copies, put_back};
use crate::db;
use crate::said_index::{look_through, make, tend, waits, Care};

fn say(conn: &Connection, text: &str) {
    db::exec(
        conn,
        "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (1, 1, 1, 'say', ?1)",
        [text],
    )
    .unwrap();
}

fn tended(conn: &Connection) {
    tend(&Care::default(), conn, &|_, data| data.to_string(), &|| {
        true
    })
    .unwrap();
}

/// How many texts may hold the words; none where the index does not say it.
fn named(conn: &Connection, words: &str) -> Option<usize> {
    Care::default()
        .named(conn, &["say"], words)
        .map(|n| n.len())
}

/// A data folder with a database that said some words, and its index.
fn home(t: &TestDir) -> (std::path::PathBuf, Connection) {
    let home = t.path().join("home");
    crate::fsutil::private_dir(&home.join("record")).unwrap();
    let conn = db::open(&crate::paths::db_file(&home)).unwrap();
    drop(store::Store::open(&crate::paths::db_file(&home)).unwrap());
    for n in 0..200 {
        say(&conn, &format!("before the copy {n}"));
    }
    tended(&conn);
    (home, conn)
}

fn indexed_tables(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE name LIKE 'said%'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn a_copy_put_back_has_its_own_words_and_none_that_were_said_since() {
    let t = TestDir::new("wr-database", "index-back");
    let (home, conn) = home(&t);
    let copy = copies::make(&conn, &home, db::VERSION, 1_800_000_000).unwrap();
    // Since then one was said and one deleted, which the copy still has.
    say(&conn, "since then a walrus");
    conn.execute("DELETE FROM events WHERE id = 1", []).unwrap();
    tended(&conn);
    drop(conn);
    let done = put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    // It goes back without its index, which is built again from what is there now.
    let conn = db::open(&crate::paths::db_file(&home)).unwrap();
    assert_eq!((indexed_tables(&conn), named(&conn, "copy")), (0, None));
    assert!(waits(&Care::default(), &conn).unwrap());
    tended(&conn);
    assert_eq!(named(&conn, "before the copy"), Some(200));
    assert_eq!(named(&conn, "walrus"), Some(0));
    assert_eq!(look_through(&conn).unwrap(), None);
    drop(conn);
    // And the database that was put aside can go back in turn.
    let aside = copies::list(&home)
        .into_iter()
        .find(|c| Some(&c.name) == done.aside.as_ref())
        .unwrap();
    put_back::put_back(&home, &aside, 1_800_000_200).unwrap();
    let conn = db::open(&crate::paths::db_file(&home)).unwrap();
    tended(&conn);
    assert_eq!(named(&conn, "before the copy"), Some(199));
    assert_eq!(named(&conn, "walrus"), Some(1));
}

#[test]
fn a_damaged_index_keeps_no_copy_from_being_made_or_put_back() {
    for (n, damage) in [
        "UPDATE said_words_data SET block = X'00010203' WHERE id > 100",
        "DELETE FROM said_words_data",
        "DROP TABLE said_words_config",
    ]
    .iter()
    .enumerate()
    {
        let t = TestDir::new("wr-database", &format!("index-damaged-{n}"));
        let (home, conn) = home(&t);
        conn.execute_batch(damage).unwrap();
        let copy = copies::make(&conn, &home, db::VERSION, 1_800_000_000)
            .unwrap_or_else(|e| panic!("{damage}: {e:?}"));
        drop(conn);
        put_back::put_back(&home, &copy, 1_800_000_100).unwrap_or_else(|e| panic!("{damage}: {e}"));
        let conn = db::open(&crate::paths::db_file(&home)).unwrap();
        tended(&conn);
        assert_eq!(named(&conn, "before the copy"), Some(200), "{damage}");
    }
}

/// Overwrite the first page of a table in the database's file.
fn break_page(home: &std::path::Path, conn: Connection, table: &str) {
    use std::os::unix::fs::FileExt;
    let number = |sql: &str| {
        conn.query_row(sql, [], |r| r.get::<_, u32>(0))
            .map(u64::from)
            .unwrap()
    };
    let page = number("PRAGMA page_size");
    let root = number(&format!(
        "SELECT rootpage FROM sqlite_master WHERE name = '{table}'"
    ));
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    drop(conn);
    std::fs::OpenOptions::new()
        .write(true)
        .open(crate::paths::db_file(home))
        .unwrap()
        .write_all_at(&vec![0xff; page as usize], (root - 1) * page)
        .unwrap();
}

/// SQLite's complaint about a broken page names no table, and pages that were given up with the index are "never used" for as
/// long as the file lives. Neither keeps the database that was put aside from going back in turn.
#[test]
fn a_database_put_aside_with_broken_pages_of_the_index_goes_back() {
    let mut refused = Vec::new();
    for table in [
        "said_words_data",
        "said_words_idx",
        "said_words_docsize",
        "said_words_config",
        "said_due",
        "said_fill",
    ] {
        for built_again in [true, false] {
            let case = format!("{table}, built again: {built_again}");
            let t = TestDir::new("wr-database", &format!("index-{table}-{built_again}"));
            let (home, conn) = home(&t);
            let file = crate::paths::db_file(&home);
            let copy = copies::make(&conn, &home, db::VERSION, 1_800_000_000).unwrap();
            say(&conn, "since then a walrus");
            tended(&conn);
            break_page(&home, conn, table);
            if built_again {
                let conn = db::open(&file).unwrap();
                let care = Care::default();
                care.is_wrong("a page of it is broken");
                tend(&care, &conn, &|_, data| data.to_string(), &|| true).unwrap();
                assert_eq!(named(&conn, "walrus"), Some(1), "{case}");
            }
            let done = put_back::put_back(&home, &copy, 1_800_000_100)
                .unwrap_or_else(|e| panic!("{case}: {e}"));
            let aside = copies::list(&home)
                .into_iter()
                .find(|c| Some(&c.name) == done.aside.as_ref())
                .unwrap();
            if let Err(e) = put_back::put_back(&home, &aside, 1_800_000_200) {
                refused.push(format!("{case}: {e}"));
                continue;
            }
            let conn = db::open(&file).unwrap();
            let whole: String = conn
                .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
                .unwrap();
            assert_eq!(whole, "ok", "{case}");
            tended(&conn);
            assert_eq!(named(&conn, "before the copy"), Some(200), "{case}");
            assert_eq!(named(&conn, "walrus"), Some(1), "{case}");
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

/// Whichever page of the index is broken: where that keeps the database from being copied, the look through finds it, so that
/// the index is built anew and the next copy is made.
#[test]
fn what_keeps_a_copy_from_being_made_is_found_by_the_look_through() {
    let t = TestDir::new("wr-database", "index-each-page");
    let (home, conn) = home(&t);
    // One that was deleted since, which the index still holds.
    conn.execute("DELETE FROM events WHERE id = 1", []).unwrap();
    let page: usize = conn
        .query_row("PRAGMA page_size", [], |r| r.get::<_, u32>(0))
        .unwrap() as usize;
    let pages: Vec<(String, u32)> = conn
        .prepare("SELECT name, pageno FROM dbstat WHERE name LIKE 'said%'")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    drop(conn);
    let sound = std::fs::read(crate::paths::db_file(&home)).unwrap();
    let mut kept = 0;
    for (table, number) in &pages {
        let mut bytes = sound.clone();
        let from = (*number as usize - 1) * page;
        bytes[from..from + page].fill(0xff);
        let file = t.path().join(format!("{number}.db"));
        std::fs::write(&file, bytes).unwrap();
        let conn = Connection::open(&file).unwrap();
        let into = t.path().join(format!("{number}-copy.db"));
        if conn
            .execute("VACUUM INTO ?1", [into.to_string_lossy()])
            .is_err()
        {
            kept += 1;
            let found = look_through(&conn).unwrap();
            assert!(found.is_some(), "page {number} of {table}");
        }
    }
    assert!(kept >= 6, "{kept} of {} pages", pages.len());
}

/// Only the index is no loss: a broken page of any other table is refused as before, with the index there or not.
#[test]
fn a_broken_page_beside_the_index_is_still_damage() {
    for with_index in [true, false] {
        let t = TestDir::new("wr-database", &format!("index-beside-{with_index}"));
        let (home, conn) = home(&t);
        if !with_index {
            crate::said_index::leave_out(&conn).unwrap();
        }
        break_page(&home, conn, "events");
        let said = copies::check(&crate::paths::db_file(&home)).unwrap_err();
        assert!(said.contains("damaged"), "{said}");
    }
}

/// A start with a sign-in of somebody this database does not know looks through the columns of every table for what is kept
/// with a person. SQLite must open the index to name its columns, and cannot when `said_words_config` is damaged.
#[test]
fn a_damaged_index_stops_no_start_with_a_sign_in_of_somebody_unknown() {
    for damage in [
        "DROP TABLE said_words_config",
        "DELETE FROM said_words_config",
        "a broken page",
    ] {
        let t = TestDir::new("wr-database", "index-stranger");
        let (home, conn) = home(&t);
        let file = crate::paths::db_file(&home);
        crate::people::own(&conn).unwrap();
        match damage {
            "a broken page" => break_page(&home, conn, "said_words_config"),
            sql => conn.execute_batch(sql).unwrap(),
        }
        // Nothing is kept with the person who was there, so the one of the sign-in takes their place.
        let runs = crate::people::at_start(&file, Some("ben"));
        assert_eq!(runs.as_deref(), Ok("ben"), "{damage}");
    }
}

/// Broken pages of the file, where SQLite cannot even read the index's tables: a start that must copy the database first
/// gets its copy all the same.
#[test]
fn broken_pages_of_the_index_keep_no_copy_from_being_made() {
    let t = TestDir::new("wr-database", "index-pages");
    let (home, conn) = home(&t);
    let file = crate::paths::db_file(&home);
    break_page(&home, conn, "said_words_data");
    let conn = db::open(&file).unwrap();
    assert!(look_through(&conn).unwrap().is_some());
    let copy = copies::make(&conn, &home, db::VERSION, 1_800_000_000).unwrap();
    tended(&conn);
    assert_eq!(named(&conn, "before the copy"), Some(200));
    drop(conn);
    put_back::put_back(&home, &copy, 1_800_000_100).unwrap();
    let conn = db::open(&file).unwrap();
    tended(&conn);
    assert_eq!(named(&conn, "before the copy"), Some(200));
}

/// An older Workroom that puts a copy back knows nothing of the index and leaves it in, but has the numbers of every table
/// given once only (`put_back::number_once`), those of the index too.
#[test]
fn an_index_that_an_older_workroom_put_back_goes_on() {
    let t = TestDir::new("wr-database", "index-older");
    let (home, conn) = home(&t);
    drop(conn);
    let file = crate::paths::db_file(&home);
    put_back::number_once(&file).unwrap();
    let conn = db::open(&file).unwrap();
    assert_eq!(look_through(&conn).unwrap(), None);
    say(&conn, "a walrus of the older one");
    conn.execute("DELETE FROM events WHERE id = 1", []).unwrap();
    tended(&conn);
    assert_eq!(named(&conn, "walrus"), Some(1));
    assert_eq!(named(&conn, "before the copy"), Some(199));
    assert_eq!(look_through(&conn).unwrap(), None);
    make(&conn).unwrap();
    tended(&conn);
    assert_eq!(named(&conn, "before the copy"), Some(199));
}
