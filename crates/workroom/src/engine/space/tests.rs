use super::*;

const MB: u64 = 1 << 20;

/// A database whose rows of `mb` megabytes were deleted, leaving `kept` more.
fn emptied(dir: &Path, mb: usize, kept: usize) -> PathBuf {
    let file = dir.join("workroom.db");
    let conn = db::open(&file).unwrap();
    let body = "z".repeat(MB as usize);
    for n in 0..mb + kept {
        db::exec(
            &conn,
            "INSERT INTO frames (ts, session_id, turn_id, dir, body) VALUES (?1, 1, 1, 'in', ?2)",
            params![n as i64, body],
        )
        .unwrap();
    }
    db::exec(&conn, "DELETE FROM frames WHERE ts < ?1", [mb as i64]).unwrap();
    repeats::set_stage(&conn, Stage::Cleared).unwrap();
    file
}

fn size(file: &Path) -> u64 {
    std::fs::metadata(file).unwrap().len()
}

#[test]
fn the_space_goes_back_to_the_disk() {
    let dir = testdir::TestDir::new("wr", "space-back");
    let file = emptied(&dir, 20, 2);
    assert!(size(&file) > 20 * MB);
    // Workroom's own connection stays open meanwhile.
    let conn = db::open(&file).unwrap();
    assert!(give_back(&file, 100 * MB).unwrap().is_none(), "too little");
    assert!(size(&file) > 20 * MB);
    let given = give_back(&file, MB).unwrap().unwrap();
    assert!(given.before > 20 * MB && given.after < 4 * MB, "{given:?}");
    assert!(size(&file) < 4 * MB);
    let left = db::one(&conn, "SELECT COUNT(*) AS n FROM frames", []).unwrap();
    assert_eq!(left.unwrap()["n"], 2);
    let whole = db::one(&conn, "PRAGMA integrity_check", []).unwrap();
    assert_eq!(whole.unwrap()["integrity_check"], "ok");
}

#[test]
fn it_does_not_begin_while_the_database_is_read() {
    let dir = testdir::TestDir::new("wr", "space-read");
    let file = emptied(&dir, 12, 0);
    for log_emptied_first in [true, false] {
        // A deploy's copy: another connection in one long read, also one that began when the log was empty.
        let copy = Connection::open(&file).unwrap();
        if log_emptied_first {
            checkpoint(&copy, "TRUNCATE").unwrap();
        } else {
            db::exec(&copy, "UPDATE upkeep SET ts = 0", []).unwrap();
        }
        copy.execute_batch("BEGIN; SELECT COUNT(*) FROM frames;")
            .unwrap();
        assert_eq!(give_back(&file, MB).unwrap_err(), NotNow::InUse);
        assert!(size(&file) > 12 * MB);
        copy.execute_batch("COMMIT").unwrap();
    }
    let writer = Connection::open(&file).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(give_back(&file, MB).unwrap_err(), NotNow::InUse);
    writer.execute_batch("COMMIT").unwrap();
    assert!(give_back(&file, MB).unwrap().is_some(), "later it goes");
    assert!(size(&file) < 2 * MB);
}

#[test]
fn it_needs_room_on_each_disk_it_writes_to() {
    let free = |disk: u64, mb: u64| (Some(disk), Some(mb * MB));
    assert_eq!(room(200 * MB, free(1, 500), free(1, 500)), Ok(()));
    assert!(matches!(
        room(200 * MB, free(1, 300), free(1, 300)),
        Err(NotNow::NoRoom(_))
    ));
    assert_eq!(room(200 * MB, free(1, 300), free(2, 300)), Ok(()));
    assert!(room(200 * MB, free(1, 300), free(2, 100)).is_err());
    assert!(room(200 * MB, free(1, 100), free(2, 300)).is_err());
}

#[test]
fn long_work_gives_way_to_a_write() {
    let dir = testdir::TestDir::new("wr", "space-way");
    let file = emptied(&dir, 1, 0);
    let (began, holds) = std::sync::mpsc::channel();
    let long = {
        let file = file.clone();
        std::thread::spawn(move || {
            let conn = Connection::open(&file).unwrap();
            conn.execute_batch("BEGIN IMMEDIATE").unwrap();
            began.send(()).unwrap();
            // Work without an end, unless someone stops it.
            let ended = giving_way(&conn, |c| {
                c.query_row(
                    "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n) SELECT MAX(x) FROM n",
                    [],
                    |r| r.get::<_, i64>(0),
                )
            });
            let _ = conn.execute_batch("ROLLBACK");
            failed(ended.unwrap_err())
        })
    };
    holds.recv().unwrap();
    let mut writer = Connection::open(&file).unwrap();
    wait_politely(&mut writer).unwrap();
    let asked = Instant::now();
    db::exec(&writer, "UPDATE upkeep SET ts = 5", []).unwrap();
    // Less than the 30 s after which a write gives up; most of it is the disk's.
    assert!(asked.elapsed() < Duration::from_secs(25));
    assert_eq!(long.join().unwrap(), NotNow::InUse);
}
