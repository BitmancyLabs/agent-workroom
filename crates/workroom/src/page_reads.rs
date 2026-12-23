//! What the page reads of all there is, and of a task, on a database connection of its own.
//!
//! Workroom's other work shares one connection, one user at a time. While another program holds the database's write
//! lock, or the disk stalls, a write on it waits up to 5 seconds, the next one after it again, and whoever only wants
//! to read waits behind them all: a page that was open showed nothing new, and one opened then showed nothing at all,
//! for as long as the stall lasted. In the database's write-ahead mode a reader waits for no writer, so these answers
//! are read here instead, and give what was last written.
//!
//! [`reading`] says for which calls: on this thread, inside it, `Engine::db` reads here. This connection cannot write.
//! A change made on the way, which is not the page's doing (a settings file changed by hand is seen by whoever reads
//! next), goes round it with [`writing`].

use std::cell::Cell;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

thread_local! {
    static READING: Cell<bool> = const { Cell::new(false) };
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

/// The connection for reading.
pub(crate) struct Reads(Mutex<Connection>);

impl Reads {
    /// Open it on a database that is there already.
    pub fn open(path: &Path) -> Result<Reads, String> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        Connection::open_with_flags(path, flags)
            .and_then(|c| c.busy_timeout(Duration::from_secs(5)).map(|()| c))
            .map(|c| Reads(Mutex::new(c)))
            .map_err(|e| format!("database: {e}"))
    }

    /// What `f` gives of the connection for reading, inside [`reading`]; else `f` back, for the one for everything.
    pub fn take<T, F>(&self, f: F) -> Result<Result<T, String>, F>
    where
        F: FnOnce(&Connection) -> Result<T, String>,
    {
        if !READING.get() {
            return Err(f);
        }
        let conn = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // All that one call reads is of one moment, as when nobody else had the connection: a change that lands between
        // two of its reads is not half in the answer. Dropped, it ends; there is nothing to keep.
        let got = match conn.unchecked_transaction() {
            Ok(moment) => f(&moment),
            Err(e) => Err(e.to_string()),
        };
        if let Err(e) = &got {
            // A mistake in the program, never the person's: the call belongs in `writing`, or outside `reading`.
            debug_assert!(
                !e.contains("readonly database"),
                "a write inside `reading`: {e}"
            );
        }
        Ok(got)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
