//! What the page reads of all there is, and of a task, on a database connection of its own.
//!
//! Workroom's other work shares one connection, one user at a time. While another program holds the database's write
//! lock, or the disk stalls, a write on it waits up to 30 seconds, the next one after it again, and whoever only wants
//! to read waits behind them all: a page that was open showed nothing new, and one opened then showed nothing at all,
//! for as long as the stall lasted. In the database's write-ahead mode a reader waits for no writer, so these answers
//! are read here instead, and give what was last written.
//!
//! [`reading`] says for which calls: on this thread, inside it, `Engine::db` reads here. This connection cannot write.
//! A change made on the way, which is not the page's doing (a settings file changed by hand is seen by whoever reads
//! next), goes round it with [`writing`].
//!
//! A search of all conversations may read for seconds where the disk is slow. It would hold the page's reads up, taking
//! this connection again and again, so each search opens one of its own, in the same way: [`searching`].

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::panic::Location;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

thread_local! {
    static READING: Cell<bool> = const { Cell::new(false) };
    /// The lock this thread took last for a database call and still holds (true: the one for reading), and where from.
    static HELD: Cell<Option<(bool, &'static Location<'static>)>> = const { Cell::new(None) };
    /// The connection of the search this thread makes, while it makes one.
    static SEARCH: RefCell<Option<Rc<Connection>>> = const { RefCell::new(None) };
}
/// The refusals the log has, each once: whoever made the call may pass over its error, or try again without end.
pub(crate) static SAID: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// How every refusal begins.
pub(crate) const REFUSED: &str =
    "this is a fault of Workroom's own, not of anything you did or entered: a database call (at ";

/// A database call of this thread; gone, also when what runs in it panics, what was held before it is held again.
pub(crate) struct Inside(Option<(bool, &'static Location<'static>)>);

impl Inside {
    /// Begin the call made at `at`, before it takes its connection's lock. It is refused where this thread holds that
    /// lock, and would wait for itself for ever, and where it would take the one for everything while it holds the one
    /// for reading: a thread that takes them the other way round, as a record's entry may, could wait for it.
    pub fn begin(at: &'static Location<'static>) -> Result<Inside, String> {
        let (held, reading) = (HELD.get(), READING.get());
        if reading && SEARCH.with_borrow(Option::is_some) {
            return Ok(Inside(held)); // A search's own connection has no lock.
        }
        if let Some((_, outer)) = held.filter(|(last, _)| *last || !reading) {
            let why = format!(
                "{REFUSED}{at}) was made inside another one (at {outer}). The inner call was refused, and changed nothing"
            );
            let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
            if said.insert(why.clone()) {
                eprintln!("workroom: {why}");
            }
            drop(said);
            #[cfg(debug_assertions)]
            fails_the_run(&why);
            return Err(why);
        }
        HELD.set(Some((reading, at)));
        Ok(Inside(held))
    }
}

/// In a test build a refused call ends the run, on whatever thread it was made: its caller may go on with an empty answer,
/// and every test that looks at something else stays green. A unit test fails by itself on its own thread, which is
/// named for it; on any other, and in the Workroom that a flow or page test started, the program ends with the words.
/// A release build refuses the call, says so and goes on.
#[cfg(debug_assertions)]
fn fails_the_run(why: &str) {
    #[cfg(test)]
    {
        if tests::ON_PURPOSE.get() {
            return;
        }
        if std::thread::current()
            .name()
            .is_some_and(|n| n.contains("::"))
        {
            panic!("{why}");
        }
    }
    use std::io::Write;
    // Not `eprintln!`, which a test run keeps to itself until the test ends.
    let _ = writeln!(
        std::io::stderr(),
        "workroom: ended, as this is a test build: {why}"
    );
    std::process::abort();
}

impl Drop for Inside {
    fn drop(&mut self) {
        HELD.set(self.0);
    }
}

/// Set for as long as this is there, then as it was, also when what runs meanwhile panics.
struct Set(bool);

impl Set {
    fn to(on: bool) -> Set {
        Set(READING.replace(on))
    }
}

impl Drop for Set {
    fn drop(&mut self) {
        READING.set(self.0);
    }
}

/// Run `f`, whose calls of `Engine::db` on this thread only read, on the connection for reading.
pub(crate) fn reading<T>(f: impl FnOnce() -> T) -> T {
    let _set = Set::to(true);
    f()
}

/// Run `f`, which may write, on the connection for everything, also inside [`reading`].
pub(crate) fn writing<T>(f: impl FnOnce() -> T) -> T {
    let _set = Set::to(false);
    f()
}

/// The connection of a search, put back as it was when the search ends, also when it panics.
struct Lent(Option<Rc<Connection>>);

impl Drop for Lent {
    fn drop(&mut self) {
        SEARCH.set(self.0.take());
    }
}

/// Run `f` as [`reading`] does, on a connection of its own to the database at `path`, closed when `f` is done: it waits
/// for no page and no other search, and none waits for it.
pub(crate) fn searching<T>(path: &Path, f: impl FnOnce() -> T) -> Result<T, String> {
    let own = Rc::new(open_to_read(path)?);
    let _lent = Lent(SEARCH.replace(Some(own)));
    Ok(reading(f))
}

/// A connection that cannot write, to a database that is there already.
pub(crate) fn open_to_read(path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(path, flags)
        .and_then(|c| {
            c.set_prepared_statement_cache_capacity(crate::db::STATEMENTS_KEPT);
            c.busy_timeout(Duration::from_secs(5)).map(|()| c)
        })
        .map_err(|e| format!("database: {e}"))
}

/// The connection for reading.
pub(crate) struct Reads(Mutex<Connection>);

impl Reads {
    /// Open it on a database that is there already.
    pub fn open(path: &Path) -> Result<Reads, String> {
        open_to_read(path).map(|c| Reads(Mutex::new(c)))
    }

    /// What `f` gives of the connection for reading, inside [`reading`], or of the search's own, inside [`searching`];
    /// else `f` back, for the one for everything.
    pub fn take<T, F>(&self, f: F) -> Result<Result<T, String>, F>
    where
        F: FnOnce(&Connection) -> Result<T, String>,
    {
        if !READING.get() {
            return Err(f);
        }
        if let Some(own) = SEARCH.with_borrow(Clone::clone) {
            return Ok(read(&own, f));
        }
        let conn = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(read(&conn, f))
    }
}

/// What `f` reads, as of one moment.
fn read<T>(
    conn: &Connection,
    f: impl FnOnce(&Connection) -> Result<T, String>,
) -> Result<T, String> {
    // All that one call reads is of one moment, as when nobody else had the connection: a change that lands between
    // two of its reads is not half in the answer. Dropped, it ends; there is nothing to keep.
    let got = match conn.unchecked_transaction() {
        Ok(moment) => f(&moment),
        Err(e) => Err(e.to_string()),
    };
    if let Err(e) = &got {
        // A mistake in the program, never the person's: the call belongs in `writing`, or outside `reading`.
        debug_assert!(
            !e.contains("readonly database") && !e.contains("Safety level"),
            "a write inside `reading`: {e}"
        );
    }
    got
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    thread_local! {
        /// This thread makes calls that are refused, to look at the refusal.
        pub(crate) static ON_PURPOSE: Cell<bool> = const { Cell::new(false) };
    }

    #[test]
    fn what_is_read_inside_reading_waits_for_no_writer() {
        let d = testdir::TestDir::new("page-reads", "stall");
        let path = d.join("workroom.db");
        let main = crate::db::open(&path).unwrap();
        main.execute_batch("CREATE TABLE t (n); INSERT INTO t VALUES (1)")
            .unwrap();
        let reads = Reads::open(&path).unwrap();
        let n = |c: &Connection| -> Result<i64, String> {
            c.query_row("SELECT n FROM t", [], |r| r.get(0))
                .map_err(|e| e.to_string())
        };
        assert!(
            reads.take(n).is_err(),
            "outside it, the call goes elsewhere"
        );
        main.execute_batch("BEGIN IMMEDIATE; UPDATE t SET n = 2")
            .unwrap();
        let began = std::time::Instant::now();
        assert_eq!(reading(|| reads.take(n)).ok(), Some(Ok(1)));
        assert!(began.elapsed() < Duration::from_secs(2));
        main.execute_batch("COMMIT").unwrap();
        assert_eq!(reading(|| reads.take(n)).ok(), Some(Ok(2)));
        reading(|| {
            assert!(writing(|| reads.take(n)).is_err());
            assert!(reads.take(n).is_ok(), "and it reads here again after");
        });
        assert!(reads.take(n).is_err());
    }

    #[test]
    fn a_search_reads_on_a_connection_of_its_own_that_cannot_write() {
        let d = testdir::TestDir::new("page-reads", "search");
        let path = d.join("workroom.db");
        let main = crate::db::open(&path).unwrap();
        main.execute_batch("CREATE TABLE t (n); INSERT INTO t VALUES (1)")
            .unwrap();
        let reads = Reads::open(&path).unwrap();
        // The page's connection is held throughout: a search that took it would never get past this.
        let page = reads.0.lock().unwrap();
        searching(&path, || {
            let one = |c: &Connection| {
                c.query_row("SELECT n FROM t", [], |r| r.get::<_, i64>(0))
                    .map_err(|e| e.to_string())
            };
            assert_eq!(reads.take(one).ok(), Some(Ok(1)));
            assert!(
                writing(|| reads.take(one)).is_err(),
                "a write goes round it"
            );
            let own = SEARCH.with_borrow(Clone::clone).unwrap();
            let write = own.execute_batch("UPDATE t SET n = 2").unwrap_err();
            assert!(write.to_string().contains("readonly"), "{write}");
        })
        .unwrap();
        drop(page);
        assert!(SEARCH.with_borrow(Option::is_none) && !READING.get());
    }
}
