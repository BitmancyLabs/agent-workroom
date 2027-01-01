//! With a real database file, and a second connection that holds its write lock as another program would.

use super::*;
use crate::test_script::{name_in_source, sources};
use rusqlite::Connection;
use std::fs;
use testdir::TestDir;

/// Ten times what a step takes, not just enough for it: a program that another test starts holds this process's open files,
/// and with them the record's lock, until it runs its own code, and on a busy machine that is long.
const QUICK: Waits = Waits {
    ask: Duration::from_secs(2),
    each: Duration::from_secs(2),
    happened: Duration::from_millis(400),
    again: Duration::from_millis(20),
};

struct Place {
    dir: TestDir,
}

impl Place {
    fn new(name: &str) -> Place {
        let dir = TestDir::new("recorder", name);
        fs::create_dir_all(dir.join("record")).unwrap();
        Place { dir }
    }
    fn file(&self) -> PathBuf {
        self.dir.join("record/ledger.ndjson")
    }
    fn kept(&self) -> PathBuf {
        waiting::file_of(&self.file())
    }
    fn db(&self) -> PathBuf {
        self.dir.join("workroom.db")
    }
    fn store(&self) -> Store {
        Store::open(&self.db()).unwrap()
    }
    fn open(&self) -> Arc<Recorder> {
        Arc::new(Recorder::open(self.file(), self.store(), QUICK).unwrap())
    }
    /// The same, with no thread that tries again before a test does.
    fn open_still(&self) -> Arc<Recorder> {
        let waits = Waits {
            again: Duration::from_secs(3600),
            ..QUICK
        };
        Arc::new(Recorder::open(self.file(), self.store(), waits).unwrap())
    }
    /// Another program that holds the database's write lock until it is dropped.
    fn stall(&self) -> Connection {
        let c = Connection::open(self.db()).unwrap();
        c.execute_batch("BEGIN IMMEDIATE").unwrap();
        c
    }
    /// An entry that another program appends by itself.
    fn other_program(&self, action: &str) {
        let entry = NewEntry {
            org: "local",
            actor: "person",
            action,
            subject: "s",
            detail: Map::new(),
        };
        Record::new(self.file())
            .append(entry, &mut self.store())
            .unwrap();
    }
    fn entries(&self) -> Vec<Map> {
        let text = fs::read_to_string(self.file()).unwrap_or_default();
        ledger::chain::read_all(&text).unwrap()
    }
    fn actions(&self) -> Vec<String> {
        self.entries().iter().map(|e| words(e, "action")).collect()
    }
    fn waits(&self) -> Vec<String> {
        let found = waiting::read(&self.file()).unwrap().unwrap_or_default();
        found.steps.into_iter().map(|s| s.action).collect()
    }
    /// The record checks out, and nothing in it is there twice.
    fn whole(&self) {
        let anchors = self.store().anchors().unwrap();
        let r = ledger::report::verify(&self.file(), Some(&anchors)).unwrap();
        assert!(r.ok, "{:?}", r.problems);
    }
}

fn words(m: &Map, key: &str) -> String {
    m.get(key).and_then(Value::as_str).unwrap().to_string()
}

fn number(m: &Map, key: &str) -> u64 {
    match m.get(key) {
        Some(Value::Int(n)) => n.parse().unwrap(),
        other => panic!("{key}: {other:?}"),
    }
}

fn e(action: &str) -> Entry {
    Entry {
        actor: "person".into(),
        action: action.into(),
        subject: "task/1".into(),
        detail: Map::from([("n".into(), Value::Int("1".into()))]),
    }
}

fn soon(what: &str, f: impl Fn() -> bool) {
    let began = Instant::now();
    while !f() {
        assert!(began.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_step_that_happened_while_the_database_was_locked_goes_in_by_itself_and_says_when() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new("kept");
    let r = p.open();
    r.happened(e("one"));
    assert_eq!(p.actions(), ["one"]);
    let held = p.stall();
    let before = now_ts();
    r.happened(e("two"));
    assert_eq!(
        (p.actions(), p.waits()),
        (vec!["one".into()], vec!["two".into()])
    );
    let mode = fs::metadata(p.kept()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let w = r.waiting();
    assert_eq!((w.steps, w.only_in_memory.as_str()), (1, ""));
    assert!(w.why.contains("locked"), "{}", w.why);
    // Long enough for the times to differ, and for several tries.
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(p.actions(), ["one"]);
    drop(held);
    soon("the step goes in with no other step coming", || {
        r.waiting().steps == 0
    });
    assert_eq!(p.actions(), ["one", "two"]);
    assert!(!p.kept().exists());
    let entries = p.entries();
    let two = &entries[1];
    let Some(Value::Object(detail)) = two.get("detail") else {
        panic!("no detail")
    };
    let Some(Value::Object(late)) = detail.get("late") else {
        panic!("not said to be late: {detail:?}")
    };
    let happened = number(late, "happened");
    assert!(happened >= before && happened < number(two, "ts"));
    assert_eq!(detail.get("n"), Some(&Value::Int("1".into())));
    let Some(Value::Object(first)) = entries[0].get("detail") else {
        panic!("no detail")
    };
    assert!(!first.contains_key("late"));
    p.whole();
}

#[test]
fn steps_go_in_in_the_order_they_happened_and_before_a_newer_one() {
    let p = Place::new("order");
    let waits = Waits {
        happened: Duration::from_secs(3),
        again: Duration::from_secs(3600),
        ..QUICK
    };
    let r = Arc::new(Recorder::open(p.file(), p.store(), waits).unwrap());
    let held = p.stall();
    let began = Instant::now();
    for a in ["one", "two", "three"] {
        r.happened(e(a));
    }
    // Only the first waits for the database.
    assert!(began.elapsed() < waits.happened * 2);
    assert_eq!(p.waits(), ["one", "two", "three"]);
    drop(held);
    // The database answers again: a newer step that happened still goes behind them, and one that is asked first
    // writes them all before its own.
    r.happened(e("four"));
    assert_eq!(p.waits(), ["one", "two", "three", "four"]);
    assert_eq!(r.ask(e("five")), Ok(5));
    assert_eq!(p.actions(), ["one", "two", "three", "four", "five"]);
    assert!(!p.kept().exists());
    assert_eq!(r.waiting(), Waiting::default());
    p.whole();
}

#[test]
fn a_step_that_is_asked_first_is_refused_while_the_record_cannot_be_written() {
    let p = Place::new("asked");
    let r = p.open_still();
    let held = p.stall();
    assert!(r.ask(e("asked")).unwrap_err().contains("locked"));
    r.happened(e("happened"));
    let why = r.ask(e("asked")).unwrap_err();
    assert!(
        why.starts_with("steps that happened before this one wait"),
        "{why}"
    );
    assert_eq!(p.waits(), ["happened"]);
    drop(held);
    r.ask(e("later")).unwrap();
    assert_eq!(
        p.actions(),
        ["happened", "later"],
        "the refused one is nowhere"
    );
    p.whole();
}

#[test]
fn a_step_that_is_asked_first_waits_for_the_database_and_lets_who_reads_the_record_go_between() {
    let p = Place::new("asked-waits");
    let waits = Waits {
        ask: Duration::from_secs(120),
        each: Duration::from_millis(200),
        ..QUICK
    };
    let rec = Arc::new(Recorder::open(p.file(), p.store(), waits).unwrap());
    rec.ask(e("first")).unwrap();
    let stall = p.stall();
    let asks = {
        let rec = Arc::clone(&rec);
        std::thread::spawn(move || rec.ask(e("second")))
    };
    // Until it is at it: it has the record's lock.
    soon("the step to hold the record", || {
        let lock = fs::File::open(p.dir.join("record/ledger.ndjson.lock")).unwrap();
        lock.try_lock_shared().is_err()
    });
    // The database is held for as long as this waits: the lock is had only if the step lets go of it.
    let read = ledger::record::read_lock(&p.file());
    assert!(read.is_some() && !asks.is_finished());
    drop(read);
    drop(stall);
    asks.join().unwrap().unwrap();
    assert_eq!(p.actions(), ["first", "second"]);
    p.whole();
}

#[test]
fn a_step_whose_append_failed_at_its_last_stage_goes_in_once() {
    // The line is written, then the anchor copy refuses its hash: the line is taken back. The second time round the
    // intent cannot be ended either and stays behind.
    for intent_stays in [false, true] {
        let p = Place::new(&format!("last-stage-{intent_stays}"));
        let r = p.open_still();
        r.happened(e("one"));
        let other = Connection::open(p.db()).unwrap();
        other
            .execute_batch(
                "CREATE TRIGGER no_put BEFORE INSERT ON ledger_index BEGIN SELECT RAISE(FAIL, 'database is locked'); END;",
            )
            .unwrap();
        if intent_stays {
            other
                .execute_batch(
                    "CREATE TRIGGER no_end BEFORE DELETE ON ledger_intent BEGIN SELECT RAISE(FAIL, 'database is locked'); END;",
                )
                .unwrap();
        }
        r.happened(e("two"));
        assert_eq!(
            (p.actions(), p.waits()),
            (vec!["one".into()], vec!["two".into()])
        );
        assert!(
            r.waiting().why.contains("anchor copy"),
            "{}",
            r.waiting().why
        );
        assert!(!r.try_again());
        assert_eq!(p.actions(), ["one"]);
        other
            .execute_batch("DROP TRIGGER no_put; DROP TRIGGER IF EXISTS no_end;")
            .unwrap();
        assert!(r.try_again());
        assert_eq!(p.actions(), ["one", "two"]);
        p.whole();
    }
}

/// How far the writing of a waiting step had come when Workroom was killed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Killed {
    BeforeItsIntent,
    AfterItsIntent,
    InItsLine,
    AfterItsLine,
    AfterItsAnchor,
}

#[test]
fn a_kill_after_any_stage_leaves_each_step_in_the_record_exactly_once() {
    use Killed::*;
    for stage in [
        BeforeItsIntent,
        AfterItsIntent,
        InItsLine,
        AfterItsLine,
        AfterItsAnchor,
    ] {
        // `between`: another program writes an entry of its own after the kill and before Workroom starts again.
        for between in [false, true] {
            let p = Place::new(&format!("kill-{stage:?}-{between}"));
            {
                let r = p.open_still();
                r.happened(e("before"));
                let held = p.stall();
                r.happened(e("one"));
                r.happened(e("two"));
                drop(held);
                let kept = fs::read(p.kept()).unwrap();
                let record_was = fs::read(p.file()).unwrap();
                if stage != BeforeItsIntent {
                    // Write the first of them, then put everything back to where the kill came.
                    lock(&r.late).steps.pop_back();
                    assert!(r.try_again());
                    let text = fs::read_to_string(p.file()).unwrap();
                    let line = text.lines().last().unwrap().to_string();
                    if stage != AfterItsAnchor {
                        let Value::Object(m) = ledger::json::parse(&line).unwrap() else {
                            panic!("not an entry")
                        };
                        let c = Connection::open(p.db()).unwrap();
                        c.execute("DELETE FROM ledger_index WHERE seq = 2", [])
                            .unwrap();
                        c.execute(
                            "INSERT INTO ledger_intent (one, seq, hash, line) VALUES (1, 2, ?1, ?2)",
                            (words(&m, "hash"), &line),
                        )
                        .unwrap();
                    }
                    let mut there = record_was;
                    match stage {
                        AfterItsIntent => {}
                        InItsLine => there.extend_from_slice(&line.as_bytes()[..line.len() / 2]),
                        _ => there.extend_from_slice(format!("{line}\n").as_bytes()),
                    }
                    fs::write(p.file(), there).unwrap();
                }
                fs::write(p.kept(), kept).unwrap();
            }
            if between {
                p.other_program("other");
            }
            let r = p.open_still();
            assert_eq!(r.waiting().steps, 2);
            r.ask(e("start")).unwrap();
            let mut went_in = p.actions();
            went_in.retain(|a| a != "record.repair" && a != "other");
            assert_eq!(
                went_in,
                ["before", "one", "two", "start"],
                "{stage:?} {between}"
            );
            assert_eq!(
                p.actions().iter().filter(|a| *a == "other").count(),
                usize::from(between)
            );
            assert!(!p.kept().exists());
            p.whole();
        }
    }
}

#[test]
fn a_step_whose_first_append_could_not_be_taken_back_is_known_by_its_hash() {
    // Its line stayed in the record with its intent, as after a cut that failed: the next append finishes it, so the
    // step is there already.
    let p = Place::new("by-hash");
    let r = p.open_still();
    r.happened(e("one"));
    let text = fs::read_to_string(p.file()).unwrap();
    let Value::Object(m) = ledger::json::parse(text.trim()).unwrap() else {
        panic!("not an entry")
    };
    let late = lock(&r.late);
    r.keep(
        late,
        e("one").step(1, Some(words(&m, "hash"))),
        true,
        Some("x".into()),
    );
    let late = lock(&r.late);
    r.keep(late, e("two").step(1, Some("0".repeat(64))), true, None);
    r.ask(e("three")).unwrap();
    assert_eq!(p.actions(), ["one", "two", "three"]);
    p.whole();
}

#[test]
fn a_damaged_file_is_set_aside_and_said_and_its_whole_steps_go_in() {
    let p = Place::new("damaged");
    {
        let r = p.open_still();
        let _held = p.stall();
        for a in ["one", "two", "three"] {
            r.happened(e(a));
        }
    }
    let hurt = fs::read_to_string(p.kept())
        .unwrap()
        .replace("\"action\":\"two\"", "\"action\":\"other\"");
    fs::write(p.kept(), &hurt).unwrap();
    let r = p.open_still();
    r.ask(e("start")).unwrap();
    assert_eq!(
        p.actions(),
        ["one", "three", "record.waiting_damaged", "start"]
    );
    let entries = p.entries();
    let Some(Value::Object(detail)) = entries[2].get("detail") else {
        panic!("no detail")
    };
    assert_eq!((number(detail, "lines"), number(detail, "whole")), (1, 2));
    let kept_in = p.dir.join("record").join(words(detail, "kept_in"));
    assert_eq!(fs::read_to_string(kept_in).unwrap(), hurt);
    p.whole();
}

#[test]
fn a_disk_that_takes_nothing_keeps_the_steps_in_memory_and_says_so_until_it_is_over() {
    let p = Place::new("full");
    let r = p.open_still();
    // A folder in the place of the file that is written first stands in for a disk that takes nothing.
    let full = waiting::new_file_of(&p.file());
    fs::create_dir_all(full.join("x")).unwrap();
    let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let held = p.stall();
    r.happened(e("one"));
    r.happened(e("two"));
    let w = r.waiting();
    assert_eq!(w.steps, 2);
    assert!(w.only_in_memory.contains("cannot write"), "{w:?}");
    assert!(!r.try_again());
    // There is room again, but the database is still locked: they are on the disk now.
    fs::remove_dir_all(&full).unwrap();
    assert!(!r.try_again());
    assert_eq!(r.waiting().only_in_memory, "");
    assert_eq!(p.waits(), ["one", "two"]);
    drop(held);
    assert!(r.try_again());
    assert_eq!(p.actions(), ["one", "two"]);
    // The thread tells the page when it begins and when it is over.
    let r = p.open();
    let count = Arc::clone(&told);
    r.when_changed(move || {
        count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    let held = p.stall();
    r.happened(e("three"));
    let times = |n: usize| told.load(std::sync::atomic::Ordering::Relaxed) == n;
    soon("told that a step waits", || times(1));
    drop(held);
    soon("told that none does", || times(2));
    assert_eq!(p.actions(), ["one", "two", "three"]);
    p.whole();
}

#[test]
fn no_step_that_happened_is_written_with_the_way_in_that_may_lose_it() {
    // `rec` gives an error when the step is not in the record. A caller that throws that away, or only prints it, has a
    // step that happened: it is lost then, and belongs to `happened`.
    let mut wrong = Vec::new();
    let mut folders = sources();
    while let Some(folder) = folders.pop() {
        for f in fs::read_dir(folder).unwrap() {
            let path = f.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let name = name_in_source(&path);
            // `space.rs` says how much space it gave back to the disk: nothing anybody did.
            if name.contains("tests") || name == "engine/space.rs" {
                continue;
            }
            let text = fs::read_to_string(&path).unwrap();
            for (at, _) in text.match_indices(".rec(") {
                let before = text[..at].trim_end();
                let line = &before[before.rfind(['\n', ';', '{', '}']).map_or(0, |i| i + 1)..];
                if line.trim_start().starts_with("let _ =") {
                    wrong.push(format!("{name}: {}", line.trim()));
                }
            }
            if name != "record.rs" && text.contains("NOT RECORDED") {
                wrong.push(format!("{name}: prints NOT RECORDED"));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());
}

#[test]
fn many_threads_during_a_stall_lose_nothing_and_write_nothing_twice() {
    let p = Place::new("threads");
    let r = p.open();
    let held = p.stall();
    std::thread::scope(|s| {
        for t in 0..8 {
            let r = &r;
            s.spawn(move || {
                for n in 0..20 {
                    r.happened(e(&format!("t{t}.{n}")));
                    if n == 10 {
                        std::thread::sleep(Duration::from_millis(30));
                    }
                }
            });
        }
        soon("steps wait", || r.waiting().steps >= 8);
        drop(held);
    });
    soon("all are in", || {
        r.waiting().steps == 0 && p.actions().len() >= 160
    });
    let actions = p.actions();
    assert_eq!(actions.len(), 160);
    for t in 0..8 {
        let of: Vec<&String> = actions
            .iter()
            .filter(|a| a.starts_with(&format!("t{t}.")))
            .collect();
        let want: Vec<String> = (0..20).map(|n| format!("t{t}.{n}")).collect();
        assert_eq!(of, want.iter().collect::<Vec<_>>());
    }
    p.whole();
}

#[test]
fn a_step_whose_torn_line_could_not_be_taken_back_goes_in_after_the_repair() {
    let p = Place::new("torn-by-hash");
    let r = p.open_still();
    r.happened(e("one"));
    let was = fs::read(p.file()).unwrap();
    r.happened(e("two"));
    let text = fs::read_to_string(p.file()).unwrap();
    let line = text.lines().last().unwrap().to_string();
    let Value::Object(m) = ledger::json::parse(&line).unwrap() else {
        panic!()
    };
    // Only half of its line reached the file, and the cut failed too.
    let c = Connection::open(p.db()).unwrap();
    c.execute("DELETE FROM ledger_index WHERE seq = 2", [])
        .unwrap();
    c.execute(
        "INSERT INTO ledger_intent (one, seq, hash, line) VALUES (1, 2, ?1, ?2)",
        (words(&m, "hash"), &line),
    )
    .unwrap();
    let mut there = was;
    there.extend_from_slice(&line.as_bytes()[..line.len() / 2]);
    fs::write(p.file(), there).unwrap();
    r.keep(
        lock(&r.late),
        e("two").step(1, Some(words(&m, "hash"))),
        true,
        Some("x".into()),
    );
    r.ask(e("three")).unwrap();
    assert_eq!(p.actions(), ["one", "record.repair", "two", "three"]);
    p.whole();
}
