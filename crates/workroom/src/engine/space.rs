//! The one-time clearing of the lines agents had sent again (`repeats.rs`), and the space it frees given back.
//!
//! SQLite keeps the pages of deleted rows in its file for later use; only `VACUUM`, which writes the database anew,
//! gives them back to the disk. Both parts run on threads of their own, started from the clock thread:
//!
//! - never before the page has been open for [`SETTLE_SECS`] and the work of cut turns is back, so a start is as fast
//!   as before;
//! - the clearing deletes in small batches and rests as long as it works;
//! - `VACUUM` waits for a quiet moment: no turn, check, command or backup runs, and nothing was said in any
//!   conversation for [`QUIET_SECS`]. It does not begin while another program reads the database (a backup or a deploy
//!   that copies it), nor without room on the disk. Pages still read while it runs; a write that comes meanwhile stops
//!   it (`store::giving_way`), and it is tried again later. Only its last step, the finished copy written back, cannot
//!   be stopped: a write then waits for it, about a second for 200 to 300 MB. No backup starts while it runs.
//!
//! How far it is, is kept in the table `upkeep`, so a stop at any moment is gone on from at the next start. `VACUUM` is
//! one transaction: stopped in the middle, the database is as it was before.

use std::os::unix::fs::MetadataExt;
use std::time::Instant;

use store::giving_way::{giving_way, wait_politely};

use super::repeats::{self, Stage};
use super::*;

/// How long the page is open before any of this begins.
pub(super) const SETTLE_SECS: u64 = 60;
/// How long nothing was said in any conversation when the moment is a quiet one.
const QUIET_SECS: u64 = 60;
/// After a try that another program's reading or a write ended, or an error, how long before the next.
const SOON_SECS: u64 = 60;
/// After a try there was no room for.
const NO_ROOM_SECS: u64 = 3600;
/// Less free space than this in the file is left to SQLite, which uses it for new rows.
const WORTH_IT: u64 = 8 << 20;
/// The longest piece of clearing between two rests.
const WORK: Duration = Duration::from_millis(20);

/// The space work, as the engine holds it.
#[derive(Default)]
pub(super) struct Space {
    /// When the page opened; 0 before.
    pub(super) page_open: AtomicI64,
    /// The clearing or `VACUUM` runs now.
    busy: AtomicBool,
    /// `VACUUM` runs now: no backup starts.
    pub(super) giving_back: AtomicBool,
    /// Not looked at again before this time.
    next: AtomicI64,
}

/// What a `VACUUM` gave back.
#[derive(Debug)]
pub(super) struct Given {
    pub before: u64,
    pub after: u64,
}

/// Why it did not run, or did not get to its end. The database is as it was.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum NotNow {
    /// Another connection reads the database (a copy is made of it, say) or writes to it.
    InUse,
    NoRoom(String),
    Failed(String),
}

fn failed(e: rusqlite::Error) -> NotNow {
    match e.sqlite_error_code() {
        Some(
            rusqlite::ErrorCode::DatabaseBusy
            | rusqlite::ErrorCode::DatabaseLocked
            | rusqlite::ErrorCode::OperationInterrupted,
        ) => NotNow::InUse,
        _ => NotNow::Failed(e.to_string()),
    }
}

/// Move what the write-ahead log holds into the database, `how` SQLite does it. False when a reader or a writer kept
/// it from doing so whole.
fn checkpoint(conn: &Connection, how: &str) -> Result<bool, NotNow> {
    conn.query_row(&format!("PRAGMA wal_checkpoint({how})"), [], |r| {
        Ok(r.get::<_, i64>(0)? == 0 && r.get::<_, i64>(1)? == r.get::<_, i64>(2)?)
    })
    .map_err(failed)
}

/// The same, and the log emptied. That needs the write lock, so it is done only once `PASSIVE`, which takes no lock
/// that a reader or a writer waits for, has moved everything: what is left to do under the lock is next to nothing.
fn empty_log(conn: &Connection) -> Result<bool, NotNow> {
    Ok(checkpoint(conn, "PASSIVE")? && checkpoint(conn, "TRUNCATE")?)
}

/// The pages the database has and those of them that are free, in bytes.
fn sizes(conn: &Connection) -> Result<(u64, u64), NotNow> {
    let one = |name: &str| {
        conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get::<_, i64>(0))
            .map(|n| u64::try_from(n).unwrap_or(0))
            .map_err(failed)
    };
    let page = one("page_size")?;
    Ok((one("page_count")? * page, one("freelist_count")? * page))
}

/// Where SQLite puts the copy `VACUUM` makes: the first of its places that is a folder it can write to.
fn temporary_folder() -> PathBuf {
    ["SQLITE_TMPDIR", "TMPDIR"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain(["/var/tmp", "/usr/tmp", "/tmp"].map(PathBuf::from))
        .find(|p| p.is_dir() && rustix::fs::access(p, rustix::fs::Access::WRITE_OK).is_ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// A folder's disk, and the bytes free on it.
type Disk = (Option<u64>, Option<u64>);

fn disk(dir: &Path) -> Disk {
    (
        std::fs::metadata(dir).ok().map(|m| m.dev()),
        crate::disk::free_bytes(dir),
    )
}

/// `VACUUM` writes what the database holds twice: into a temporary file, then into the write-ahead log beside it.
fn room(live: u64, home: Disk, temporary: Disk) -> Result<(), NotNow> {
    let fits = |needed, free| crate::backup::room_for(needed, free).map_err(NotNow::NoRoom);
    if home.0 == temporary.0 {
        return fits(live * 2, home.1);
    }
    fits(live, home.1)?;
    fits(live, temporary.1)
}

/// Write the database at `file` anew without its free pages. `None` when there is too little to give back.
pub(super) fn give_back(file: &Path, worth_it: u64) -> Result<Option<Given>, NotNow> {
    let conn = Connection::open(file).map_err(failed)?;
    // It never waits for a lock: a waiting checkpoint would keep others from writing.
    conn.busy_timeout(Duration::ZERO).map_err(failed)?;
    // A power cut can then undo the VACUUM, not harm the database; and its log goes to the disk after the write lock is
    // given up, in the checkpoint below.
    conn.execute_batch("PRAGMA synchronous = NORMAL; PRAGMA wal_autocheckpoint = 0;")
        .map_err(failed)?;
    let (before, free) = sizes(&conn)?;
    if free < worth_it {
        return Ok(None);
    }
    // Whether anyone reads the database, in this program or another: with a new page in the log, emptying the log
    // needs every reader gone, also one that began when the log was empty.
    if !checkpoint(&conn, "PASSIVE")? {
        return Err(NotNow::InUse);
    }
    conn.execute("UPDATE upkeep SET ts = ts + 1 WHERE name = 'repeats'", [])
        .map_err(failed)?;
    if !checkpoint(&conn, "TRUNCATE")? {
        return Err(NotNow::InUse);
    }
    let home = file.parent().unwrap_or(Path::new("."));
    room(before - free, disk(home), disk(&temporary_folder()))?;
    giving_way(&conn, |c| c.execute_batch("VACUUM")).map_err(failed)?;
    let (after, _) = sizes(&conn)?;
    // The new pages go from the log into the file, which is cut to its new size, with everyone free to read and write;
    // then the log is emptied. A reader that keeps it from that is waited for a while; SQLite does it later otherwise.
    for _ in 0..50 {
        if empty_log(&conn).unwrap_or(false) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(Some(Given { before, after }))
}

impl Engine {
    /// The page takes connections from now on (`api::serve`). Without it nothing here ever begins.
    /// From now on, too, a stop is written down before it happens (`stopping.rs`): tests, which open an engine and no
    /// page, keep their signals.
    /// The agents are asked what they offer only now: one that can't be asked is said on the terminal, and the first
    /// thing a start says there is where its page is.
    pub fn page_opened(self: &Arc<Self>) {
        stopping::listen(self);
        self.probe_agents();
        self.space.page_open.store(now(), Ordering::Relaxed);
    }

    /// One look of the clock thread: start what is due, on a thread of its own.
    pub(super) fn space_tick(self: &Arc<Self>, now: i64) {
        let space = &self.space;
        let opened = space.page_open.load(Ordering::Relaxed);
        if opened == 0
            || now - opened < minutes_waited(SETTLE_SECS) as i64
            || now < space.next.load(Ordering::Relaxed)
            || space.busy.load(Ordering::Relaxed)
            || self.backing_up.load(Ordering::Relaxed)
            || self.bringing_back_count() > 0
        {
            return;
        }
        let Ok(at) = self.db(repeats::cleared) else {
            return;
        };
        let giving_back = match at.stage {
            Stage::Done => {
                space.next.store(i64::MAX, Ordering::Relaxed);
                return;
            }
            Stage::Clearing => false,
            Stage::Cleared if self.quiet(now) => true,
            Stage::Cleared => return,
        };
        // Set here, on the thread that also starts backups, so the two never begin at once.
        space.busy.store(true, Ordering::Relaxed);
        space.giving_back.store(giving_back, Ordering::Relaxed);
        let me = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("space".into())
            .spawn(move || {
                /// Whatever ends the work, a panic too, the next look can start it again and backups go on.
                struct Ended<'a>(&'a Space);
                impl Drop for Ended<'_> {
                    fn drop(&mut self) {
                        self.0.giving_back.store(false, Ordering::Relaxed);
                        self.0.busy.store(false, Ordering::Relaxed);
                    }
                }
                let _ended = Ended(&me.space);
                let wait = if giving_back {
                    me.give_space_back()
                } else {
                    me.clear_repeats()
                };
                let next = crate::clock::now() + minutes_waited(wait) as i64;
                me.space.next.store(next, Ordering::Relaxed);
            });
        if started.is_err() {
            space.giving_back.store(false, Ordering::Relaxed);
            space.busy.store(false, Ordering::Relaxed);
        }
    }

    /// Nothing runs that would write, and nothing was said for a while.
    fn quiet(&self, now: i64) -> bool {
        let nothing_runs = lock(&self.checking).is_empty()
            && lock(&self.quick_after).is_empty()
            && lock(&self.commands).is_empty()
            && lock(&self.flowing).is_empty();
        nothing_runs
            && self
                .db(|c| {
                    db::one(
                        c,
                        "SELECT 1 FROM turns WHERE state = 'running' \
                         UNION ALL SELECT 1 FROM (SELECT ts FROM events ORDER BY id DESC LIMIT 1) WHERE ts > ?1 LIMIT 1",
                        [now - minutes_waited(QUIET_SECS) as i64],
                    )
                })
                .is_ok_and(|busy| busy.is_none())
    }

    /// Clear the repeats, on a connection of its own so that the page's is free, and say in the record how much it
    /// was. Gives the seconds until the next look.
    fn clear_repeats(&self) -> u64 {
        let worked = std::cell::Cell::new(Instant::now());
        let go_on = || {
            let took = worked.get().elapsed();
            if took >= WORK {
                std::thread::sleep(took.min(Duration::from_secs(1)));
            }
            // What is deleted while a copy is made would only gather in the write-ahead log.
            while self.backing_up.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(200));
            }
            if took >= WORK {
                worked.set(Instant::now());
            }
            true
        };
        let done = (|| {
            let mut conn =
                Connection::open(crate::paths::db_file(&self.home)).map_err(|e| e.to_string())?;
            wait_politely(&mut conn).map_err(|e| e.to_string())?;
            // A power cut may undo the last deletes, which are then made again; no delete waits for the disk.
            conn.execute_batch("PRAGMA synchronous = NORMAL")
                .map_err(|e| e.to_string())?;
            repeats::clear(&conn, &go_on)?;
            let all = repeats::cleared(&conn)?;
            if all.lines == 0 {
                return repeats::set_stage(&conn, Stage::Done);
            }
            // The entry first: a stop between the two says it twice rather than never.
            self.rec(
                "workroom",
                "workroom.clear_repeats",
                "workroom",
                json!({"lines": all.lines, "bytes": all.bytes, "megabytes": all.bytes / 1_000_000}),
            )?;
            repeats::set_stage(&conn, Stage::Cleared)
        })();
        match done {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("workroom: the lines agents had sent again could not all be cleared ({e}); it is tried again");
                SOON_SECS
            }
        }
    }

    /// Give the space back, and say in the record how much it was. Gives the seconds until the next look.
    fn give_space_back(&self) -> u64 {
        let began = Instant::now();
        match give_back(&crate::paths::db_file(&self.home), WORTH_IT) {
            Ok(given) => {
                self.save_may_lose("that free space was given back (looked at again)", |c| {
                    repeats::set_stage(c, Stage::Done)
                });
                if let Some(g) = given {
                    let freed = g.before.saturating_sub(g.after);
                    let _ = self.rec(
                        "workroom",
                        "workroom.give_space_back",
                        "workroom",
                        json!({"before": g.before, "after": g.after, "megabytes": freed / 1_000_000,
                            "milliseconds": began.elapsed().as_millis() as u64}),
                    );
                }
                0
            }
            Err(NotNow::InUse) => SOON_SECS,
            Err(NotNow::NoRoom(why)) => {
                eprintln!("workroom: the database's free space is not given back yet: {why}; it is tried again in an hour");
                NO_ROOM_SECS
            }
            Err(NotNow::Failed(why)) => {
                eprintln!("workroom: the database's free space could not be given back ({why}); it is tried again in an hour");
                NO_ROOM_SECS
            }
        }
    }
}

#[cfg(test)]
mod tests;
