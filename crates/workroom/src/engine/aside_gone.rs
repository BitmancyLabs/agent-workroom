//! Area: Finish.
//!
//! Discarding a side question (`aside.rs`), by itself or with its task: what runs of it is stopped, and its sandbox, its
//! copy of the task's conversation and its words are removed. What the record says of it stays, as does what it cost.
//!
//! The worktree and the branch in its row are its task's, and are never touched here.

use super::*;

/// How long a side question that is stopped may take to end.
const ENDS_WITHIN: Duration = Duration::from_secs(20);

impl Engine {
    /// The side questions of a task that were not discarded, oldest first.
    pub(super) fn side_rows(&self, task_id: i64) -> R<Vec<Value>> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM tasks WHERE side_of = ?1 AND state != 'discarded' ORDER BY id",
                params![task_id],
            )
        })
    }

    /// The task is discarded: its side questions go with it. One that does not end in time is said.
    pub(super) fn drop_sides(&self, task_id: i64) {
        for side in self.side_rows(task_id).unwrap_or_default() {
            let id = side["id"].as_i64().unwrap_or(0);
            if let Err(e) = self.drop_side(id) {
                eprintln!(
                    "workroom: side question {id} could not be discarded: {}",
                    e.text
                );
            }
        }
    }

    /// Stop a side question, and remove all of it but its row, which its turns and the record name.
    pub(super) fn drop_side(&self, side: i64) -> R<()> {
        let until = std::time::Instant::now() + ENDS_WITHIN;
        while self.side_runs(side)? {
            let _ = self.stop_running(side);
            if std::time::Instant::now() > until {
                return Err(no(
                    409,
                    "the side question is still being stopped: discard it again in a moment",
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // No start of it is under way, and none begins: a discarded one takes no turn.
        let _one_at_a_time = self.starting.of(side);
        if self.side_runs(side)? {
            return Err(no(409, "it was asked something again: stop it first"));
        }
        self.db(|c| {
            let tx = db::write_tx(c)?;
            for gone in [
                "UPDATE tasks SET state = 'discarded', note = '', title = '', prompt = '' WHERE id = ?1",
                "UPDATE turns SET prompt = '', outcome = '' WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1)",
                "DELETE FROM frames WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1)",
                "DELETE FROM events WHERE task_id = ?1",
            ] {
                db::exec(&tx, gone, params![side])?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))
        })?;
        self.drop_task_lives(side);
        for s in self.db(|c| {
            db::rows(
                c,
                "SELECT id FROM sessions WHERE task_id = ?1",
                params![side],
            )
        })? {
            self.drop_login(s["id"].as_i64().unwrap_or(0));
        }
        Ok(())
    }

    /// Whether a turn of it runs, starts, or has ended a moment ago and is not through.
    fn side_runs(&self, side: i64) -> R<bool> {
        Ok(self.running_session(side)?.is_some()
            || self.starting.under_way().iter().any(|(t, _)| *t == side)
            || lock(&self.following).contains_key(&side))
    }

    /// Remove a session's settings folder, its conversations with it. The agent may have written there: no link is
    /// followed.
    pub(super) fn drop_login(&self, sid: i64) {
        let dir = self.home.join("login").join(format!("s{sid}"));
        if let Ok(top) = fence::sys::open_dir_readable(&dir) {
            let _ = fence::remove::empty_dir(&top);
            let _ = std::fs::remove_dir(&dir);
        }
    }
}
