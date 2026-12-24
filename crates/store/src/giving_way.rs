//! Long work on the database that gives way to a write that waits for it.
//!
//! `VACUUM` holds SQLite's write lock from its first moment to its last. A connection that waits politely
//! ([`wait_politely`]) for that lock asks the long work of this process on the same file to stop once it has waited
//! [`PATIENCE`]: the work ends with "interrupted", SQLite puts everything back as it was, and the write goes on. Work
//! that has come to its last step (the finished copy is being written back) can no longer be stopped and is waited for.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::{Connection, InterruptHandle};

/// How long a connection waits for a busy database before it gives up. A write holds the database until the disk has it:
/// where something else had just filled the disk's queue with gigabytes, that took up to ten seconds, and several such
/// writes one after the other longer. Waiting is better then than refusing what a person asked for.
pub const WAIT: Duration = Duration::from_secs(30);
/// How long a write waits before it asks long work to stop.
const PATIENCE: Duration = Duration::from_millis(50);

/// The long work under way: the file it is on, and how to stop it.
static LONG_WORK: Mutex<Vec<(PathBuf, InterruptHandle)>> = Mutex::new(Vec::new());

fn long_work() -> MutexGuard<'static, Vec<(PathBuf, InterruptHandle)>> {
    LONG_WORK.lock().unwrap_or_else(PoisonError::into_inner)
}

fn file_of(conn: &Connection) -> PathBuf {
    let path = PathBuf::from(conn.path().unwrap_or(""));
    std::fs::canonicalize(&path).unwrap_or(path)
}

/// Wait for a busy database as `busy_timeout` does, for up to [`WAIT`], and ask long work on it to stop.
pub fn wait_politely(conn: &mut Connection) -> rusqlite::Result<()> {
    wait_politely_until(conn, Until::default())
}

/// When a connection gives up waiting, whatever [`WAIT`] says; None: after [`WAIT`]. Shared with whoever sets it.
pub type Until = Arc<Mutex<Option<Instant>>>;

/// [`wait_politely`], giving up at `until` when that is set.
pub fn wait_politely_until(conn: &mut Connection, until: Until) -> rusqlite::Result<()> {
    let file = file_of(conn);
    let mut began = Instant::now();
    conn.busy_handler(Some(move |tries: i32| {
        if tries == 0 {
            began = Instant::now();
        }
        let waited = began.elapsed();
        let give_up = *until.lock().unwrap_or_else(PoisonError::into_inner);
        if give_up.map_or(waited >= WAIT, |at| Instant::now() >= at) {
            return false;
        }
        if waited >= PATIENCE {
            for (_, work) in long_work().iter().filter(|(f, _)| *f == file) {
                work.interrupt();
            }
        }
        // The steps of SQLite's own `busy_timeout`.
        const STEPS: [u64; 12] = [1, 2, 5, 10, 15, 20, 25, 25, 25, 50, 50, 100];
        let step = STEPS[usize::try_from(tries).unwrap_or(0).min(STEPS.len() - 1)];
        std::thread::sleep(Duration::from_millis(step));
        true
    }))
}

/// Do `work` on `conn` as long work that a waiting write may stop.
pub fn giving_way<T>(conn: &Connection, work: impl FnOnce(&Connection) -> T) -> T {
    struct Listed(PathBuf);
    impl Drop for Listed {
        fn drop(&mut self) {
            long_work().retain(|(f, _)| *f != self.0);
        }
    }
    let listed = Listed(file_of(conn));
    long_work().push((listed.0.clone(), conn.get_interrupt_handle()));
    work(conn)
}
