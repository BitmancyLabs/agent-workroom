//! Starting Workroom again from the page, so that saved settings are used without going to the terminal.
//!
//! A restart is the same program started again in the same process (`exec`), with the same command line and the same
//! environment: what a person would get from Ctrl+C and `workroom start` in the terminal it runs in. Work under way
//! does not hold it up: a turn it cuts goes on by itself once Workroom is up (`recover.rs`), and a check it cuts runs
//! again (`check.rs`). Idle sessions' sandboxes are ended first, as a stop would end them, and their work is already
//! on the task's branch; a running turn's is left to the next start, which brings its work back.

use super::*;

impl Engine {
    /// Write the restart to the record and end every idle sandbox, under the lock a turn starts under, which is then
    /// never let go: no turn starts between this and the new start. Gives the lock's guard to the caller, which
    /// replaces the process while holding it. A sandbox being made now is waited for, with the turn it is for.
    pub fn prepare_restart(&self, why: &str) -> R<MutexGuard<'_, starting::Making>> {
        let guard = self.starting.all();
        let running = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT DISTINCT session_id FROM turns WHERE state = 'running'",
                    [],
                )
            })
            .unwrap_or_default();
        self.rec(
            "person",
            "workroom.restart",
            "workroom",
            json!({"via": "page", "why": why, "running_turns": running.len()}),
        )
        .map_err(|e| {
            no(
                500,
                format!("Not restarted: the record could not be written ({e})"),
            )
        })?;
        let sessions: Vec<i64> = lock(&self.live).keys().copied().collect();
        let pending = self
            .db(|c| db::rows(c, "SELECT id, work_pending FROM sessions", []))
            .unwrap_or_default();
        for sid in sessions {
            // A turn that runs is cut by the new start, which brings back what it wrote and starts it again: ended
            // here, its end would be taken for the agent's own.
            if running
                .iter()
                .any(|r| r["session_id"].as_i64() == Some(sid))
            {
                continue;
            }
            let kept = pending
                .iter()
                .any(|s| s["id"].as_i64() == Some(sid) && s["work_pending"] != "");
            self.drop_live(sid, !kept);
        }
        Ok(guard)
    }
}
