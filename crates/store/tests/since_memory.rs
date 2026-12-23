//! A record check takes the memory of what it works out, not of the record: the file is read piece by piece, and a
//! check that goes on from the last one holds only the anchors of the entries added since. A record grows for as long
//! as Workroom is used and is checked whenever somebody looks, so what one check takes must not grow with it. Alone in
//! this file: it counts every byte this program's own code asks for (what SQLite takes for itself is not counted).

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use ledger::json::{Map, Value};
use ledger::report::verify_since;
use ledger::{NewEntry, Record};
use store::Store;

/// The system's allocator, counting what is held now and the most that was held at once.
struct Counting;

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is handed to the system's allocator unchanged; the counters beside it own no memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            MOST.fetch_max(
                HELD.fetch_add(layout.size(), Relaxed) + layout.size(),
                Relaxed,
            );
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        System.dealloc(p, layout);
        HELD.fetch_sub(layout.size(), Relaxed);
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// What `f` gives, and the most memory held at once while it ran, over what was held when it began.
fn most_held<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = HELD.load(Relaxed);
    MOST.store(before, Relaxed);
    let gave = f();
    (gave, MOST.load(Relaxed).saturating_sub(before))
}

/// A record of `entries` entries and its anchor copy, written in one go: the lines are the ones Workroom writes one by
/// one (the chain's own code makes them), without a wait for the disk after each.
fn written(file: &std::path::Path, db: &std::path::Path, entries: usize, text: &str) {
    let events = (1..=entries)
        .map(|seq| {
            let mut detail = Map::new();
            detail.insert("text".into(), Value::Str(text.into()));
            let mut e = Map::new();
            e.insert("seq".into(), Value::Int(seq.to_string()));
            e.insert("ts".into(), Value::Int("1".into()));
            for key in ["org", "actor", "action", "subject"] {
                e.insert(key.into(), Value::Str("x".into()));
            }
            e.insert("detail".into(), Value::Object(detail));
            Value::Object(e)
        })
        .collect();
    let chained = ledger::chain::rehash(events).unwrap();
    drop(Store::open(db).unwrap());
    let mut conn = rusqlite::Connection::open(db).unwrap();
    let rows = conn.transaction().unwrap();
    let mut lines = String::new();
    for (n, e) in chained.iter().enumerate() {
        lines += &ledger::chain::line(e).unwrap();
        lines.push('\n');
        let Some(Value::Str(hash)) = e.get("hash") else {
            panic!("an entry without its hash");
        };
        rows.execute(
            "INSERT INTO ledger_index (seq, hash) VALUES (?1, ?2)",
            rusqlite::params![n as i64 + 1, hash],
        )
        .unwrap();
    }
    rows.commit().unwrap();
    fs::write(file, lines).unwrap();
}

#[test]
fn a_check_holds_what_it_works_out_and_not_the_record() {
    let dir = std::env::temp_dir().join(format!("store-since-memory-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("record")).unwrap();
    let (file, db) = (
        dir.join("record").join("ledger.ndjson"),
        dir.join("workroom.db"),
    );
    // Many entries, so that their anchors alone are far more than a check that goes on may hold, in a file of some
    // megabytes.
    written(&file, &db, 12_000, &"x".repeat(300));
    let size = fs::metadata(&file).unwrap().len() as usize;
    assert!(size > 4_000_000, "the record is {size} bytes");
    let store = Store::open_read_only(&db).unwrap();

    let (first, held) = most_held(|| verify_since(&file, Some(&store), None).unwrap());
    assert!(
        first.report.ok && first.whole && first.report.entries == 12_000,
        "{:?}",
        first.report.problems.first()
    );
    assert!(
        held < size / 2,
        "a check of every entry reads the file piece by piece: it held {held} bytes for a record of {size}"
    );
    let checked = first.checked.unwrap();

    // Three more, as Workroom writes them.
    {
        let mut s = Store::open(&db).unwrap();
        for _ in 0..3 {
            let e = NewEntry {
                org: "local",
                actor: "test",
                action: "said",
                subject: "s",
                detail: Map::new(),
            };
            Record::new(&file).append(e, &mut s).unwrap();
        }
    }
    let (next, held) = most_held(|| verify_since(&file, Some(&store), Some(&checked)).unwrap());
    assert!(
        next.report.ok && !next.whole && next.report.entries == 12_003,
        "{:?}",
        next.report.problems.first()
    );
    assert!(
        held < 400_000,
        "a check that goes on from the last one holds the new entries and their anchors alone: it held {held} bytes \
         for a record of {size} with 12,003 anchors"
    );
    let _ = fs::remove_dir_all(&dir);
}
