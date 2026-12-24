//! Area: Upkeep.
//!
//! When the index of what was said (`said_index.rs`) is tended: built where it is not there, was made by other rules or
//! is damaged; and brought up to date with what was written without it. On a thread of its own, started from the clock
//! thread, never before the page has been open for a minute, so that a start is as fast as without it. It works in steps of
//! some milliseconds and rests as long as it worked, so that no write waits for it and an agent's turn hardly notices.
//!
//! Once after each start, and after a backup that a damaged database failed (`backups.rs`), it is also read through, which
//! writes nothing.

use std::time::Instant;

use crate::said_index::{look_through, tend, waits, Tended};

use super::*;

/// After it was built, or could not be, how long before the next look at whether there is anything to do.
const AGAIN_SECS: u64 = 60;

impl Engine {
    /// One look of the clock thread.
    pub(super) fn said_index_tick(self: &Arc<Self>, now: i64) {
        let care = &self.said_index;
        let opened = self.space.page_open.load(Ordering::Relaxed);
        if opened == 0
            || now - opened < minutes_waited(space::SETTLE_SECS) as i64
            || now < care.next.load(Ordering::Relaxed)
            || care.busy.load(Ordering::Relaxed)
            || self.backing_up.load(Ordering::Relaxed)
            || self.space.giving_back.load(Ordering::Relaxed)
        {
            return;
        }
        let looked = care.looked.load(Ordering::Relaxed);
        if looked && !self.db(|c| waits(care, c)).unwrap_or(false) {
            return;
        }
        care.busy.store(true, Ordering::Relaxed);
        let me = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("said-index".into())
            .spawn(move || {
                /// Whatever ends the work, a panic too, a later look can start it again.
                struct Ended<'a>(&'a AtomicBool);
                impl Drop for Ended<'_> {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::Relaxed);
                    }
                }
                let _ended = Ended(&me.said_index.busy);
                let done = me.tend_said_index();
                if let Err(e) = &done {
                    eprintln!("workroom: the index of what was said could not be brought up to date ({e}); it is tried again");
                }
                // Merging what was written lately is a matter of milliseconds, and may be due again soon.
                let wait = if done == Ok(0) { 0 } else { AGAIN_SECS };
                let next = crate::clock::now() + minutes_waited(wait) as i64;
                me.said_index.next.store(next, Ordering::Relaxed);
            });
        if started.is_err() {
            care.busy.store(false, Ordering::Relaxed);
        }
    }

    /// Read it through, the first time after a start, and do what is to be done, on a connection of its own. Gives how
    /// many texts were added.
    fn tend_said_index(&self) -> Result<usize, String> {
        let care = &self.said_index;
        let mut conn =
            Connection::open(crate::paths::db_file(&self.home)).map_err(|e| e.to_string())?;
        store::giving_way::wait_politely(&mut conn).map_err(|e| e.to_string())?;
        // A power cut may undo the last steps, each whole, and they are then made again; none waits for the disk.
        conn.execute_batch("PRAGMA synchronous = NORMAL")
            .map_err(|e| e.to_string())?;
        if !care.looked.load(Ordering::Relaxed) {
            if let Some(why) = look_through(&conn)? {
                care.is_wrong(&why);
            }
            care.looked.store(true, Ordering::Relaxed);
        }
        if !waits(care, &conn)? {
            return Ok(0);
        }
        let began = Instant::now();
        let worked = Cell::new(began);
        let go_on = || {
            crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SAID_INDEX_WAITS"));
            std::thread::sleep(worked.get().elapsed().min(Duration::from_secs(1)));
            // What is written while a copy is made would only gather in the write-ahead log.
            while self.backing_up.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(200));
            }
            worked.set(Instant::now());
            true
        };
        let done = tend(care, &conn, &said_words, &go_on)?;
        let Tended::Whole { added } = done else {
            return Ok(0);
        };
        if added > 0 {
            println!(
                "Workroom's index of what was said is up to date: {added} texts added in {:.1} s.",
                began.elapsed().as_secs_f64()
            );
        }
        Ok(added)
    }
}

/// What the index holds of an event as it stands in the database.
fn said_words(kind: &str, data: &str) -> String {
    event_words::to_index(kind, &serde_json::from_str(data).unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests;
