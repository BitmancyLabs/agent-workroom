//! What happens at a start after the last one ended while agents were working.
//!
//! A restart (an update, a crash, a restart from the page) ends the agents' programs: their input and output were
//! this process's. What each had written is brought back and committed, and the cut turn starts again by itself as
//! soon as Workroom is up, in the same conversation, with the request as it first was (`resume_after_limit` with
//! `why = 'restart'`, started by `resume_tick`). So an update never has to wait for agents to finish, and nobody has
//! to notice and send a follow-up. A turn that restarts cut [`MOST_CUTS_IN_A_ROW`] times in a row is not started
//! again by itself (something about it may be what stops Workroom): the person is told, as before.

use super::*;

/// How many turns of one conversation in a row a restart may cut before the last of them is left to the person.
pub const MOST_CUTS_IN_A_ROW: i64 = 3;

/// What the agent is told when the turn a restart of Workroom cut starts again.
pub fn restart_prompt(request: &str, read_only: bool, committed: bool) -> String {
    if super::rest::is_agent_command(request) {
        return request.trim().to_string();
    }
    let kept = if read_only {
        ""
    } else if committed {
        " What you had written so far was kept and committed."
    } else {
        " What you had written so far was kept."
    };
    format!("Workroom was restarted while you worked on your last turn, so that turn was cut off.{kept} Go on from where you were: look at what is already done before you do a step again. The request was:\n\n{request}")
}

impl Engine {
    /// Turns that were running when the last Workroom ended: end what is left of them, bring back what the agent had
    /// written (not for a turn that only read the work), and mark them. The session stays; the next prompt resumes the agent's conversation.
    pub(super) fn recover(&self) {
        let running = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT t.id AS turn, t.unit, t.session_id, t.read_only, s.task_id, s.role FROM turns t JOIN sessions s ON s.id = t.session_id WHERE t.state = 'running'",
                    [],
                )
            })
            .unwrap_or_default();
        for r in running {
            let (turn, sid, task_id) = (
                r["turn"].as_i64().unwrap_or(0),
                r["session_id"].as_i64().unwrap_or(0),
                r["task_id"].as_i64().unwrap_or(0),
            );
            let unit = r["unit"].as_str().unwrap_or("");
            let mut unit_stopped = false;
            if !unit.is_empty() {
                kill_unit(unit);
                unit_stopped = Command::new(fence::session::SYSTEMCTL)
                    .args(["--user", "stop", unit])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success());
                forget_unit(unit);
            }
            // A turn of a review that an earlier version ran in a sandbox of its own: it wrote nothing to bring
            // back, and its session is closed.
            let author = r["role"] == "author";
            // A turn that only read the work (`access: read`) promised that nothing of it reaches the worktree or
            // the branch: its work copy is emptied, and nothing is copied out or committed, as at its end.
            let read_only = r["read_only"].as_i64().unwrap_or(0) != 0;
            let mut commit = String::new();
            if author && read_only {
                let dir = self.home.join("sessions").join(format!("s{sid}"));
                if let Ok(top) = fence::sys::open_dir_readable(&dir) {
                    let _ = fence::remove::empty_dir(&top);
                }
            } else if author {
                commit = self.recover_work(sid, task_id).unwrap_or_default();
            }
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE turns SET state = 'interrupted', outcome = 'Workroom was stopped while this turn ran', commit_sha = ?1, ended_ts = ?2 WHERE id = ?3",
                    params![commit, now(), turn],
                )?;
                db::exec(
                    c,
                    "UPDATE sessions SET state = ?1 WHERE id = ?2",
                    params![if author { "idle" } else { "ended" }, sid],
                )?;
                db::exec(
                    c,
                    "UPDATE permissions SET state = 'cancelled', answered_ts = ?1 WHERE turn_id = ?2 AND state = 'pending'",
                    params![now(), turn],
                )
            });
            // The cut turn starts again by itself, unless restarts cut this conversation too often in a row, or it
            // is a team chat's (its room says what follows, `rooms.rs`).
            let again = author
                && self.again_after_restart(turn, sid, task_id, read_only, !commit.is_empty());
            let text = if author && again {
                if read_only {
                    "Workroom was restarted while this turn ran. The turn only read the work, so nothing of it was brought back; the agent goes on with it by itself as soon as Workroom is up."
                } else {
                    "Workroom was restarted while this turn ran. What the agent had written was brought back, and the agent goes on with the turn by itself as soon as Workroom is up."
                }
            } else if author && self.cut_in_a_row(sid) >= MOST_CUTS_IN_A_ROW {
                "Workroom was stopped while this turn ran, the third turn in a row that a stop cut, so Workroom does not start it again by itself. What the agent had written was brought back. Send a follow-up to go on."
            } else if author && read_only {
                "Workroom was stopped while this turn ran. The agent's processes are gone; the turn only read the work, so nothing of it was brought back or committed. Send a follow-up to resume the conversation."
            } else if author {
                "Workroom was stopped while this turn ran. The agent's processes are gone; what it had written was brought back. Send a follow-up to resume the conversation."
            } else {
                "Workroom was stopped while a review of an earlier version ran. This version runs no review of its own: a second agent that reads a change is a step of a workflow you write."
            };
            self.emit(task_id, sid, "note", json!({"text": text}));
            self.note(
                task_id,
                "workroom",
                "workroom.recover",
                json!({"session": sid, "turn": turn, "unit": unit, "unit_was_running": unit_stopped, "recovered_commit": commit,
                    "read_only": read_only, "starts_again": again}),
            );
            self.set_task(
                task_id,
                TaskState::Idle,
                if again {
                    "interrupted by a restart of Workroom; the agent goes on by itself"
                } else {
                    "interrupted by a restart of Workroom"
                },
            );
            // The bell tells of a turn that waits for a follow-up: nobody stopped it, and the item does not wait as
            // one whose turn ended. One that goes on by itself needs nobody. A team chat's agent tells nothing of
            // its own (its room does).
            if author && !again {
                self.notice_interrupted(task_id, turn, read_only);
            }
        }
        // Their rows of the meter: nothing was reported, and they say so.
        let _ = self.db(|c| crate::budgets::meter_recover(c, now()));
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE sessions SET state = 'idle' WHERE state = 'running' AND role = 'author'",
                [],
            )
        });
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE sessions SET state = 'ended' WHERE state = 'running'",
                [],
            )
        });
    }

    /// How many of the conversation's last turns in a row a stop of Workroom cut.
    fn cut_in_a_row(&self, sid: i64) -> i64 {
        self.db(|c| {
            db::rows(
                c,
                "SELECT state FROM turns WHERE session_id = ?1 ORDER BY id DESC LIMIT ?2",
                params![sid, MOST_CUTS_IN_A_ROW],
            )
        })
        .unwrap_or_default()
        .iter()
        .take_while(|t| t["state"] == "interrupted")
        .count() as i64
    }

    /// Write the start again of a turn a restart cut, at once, with what it asked first, for whoever started it and
    /// along its chain of messages. Not for a team chat's agent (its room decides who speaks), nor for a
    /// conversation restarts cut [`MOST_CUTS_IN_A_ROW`] times in a row. Says whether it was written.
    fn again_after_restart(
        &self,
        turn_id: i64,
        sid: i64,
        task_id: i64,
        read_only: bool,
        committed: bool,
    ) -> bool {
        let in_room = self.task(task_id).map_or(true, |t| !t.room.is_empty());
        if in_room || self.cut_in_a_row(sid) >= MOST_CUTS_IN_A_ROW {
            return false;
        }
        let Ok(Some(t)) = self.db(|c| {
            db::one(
                c,
                "SELECT prompt, request, by, principal FROM turns WHERE id = ?1",
                params![turn_id],
            )
        }) else {
            return false;
        };
        let text = |k: &str| t[k].as_str().unwrap_or("").to_string();
        // A turn from before these were kept: its prompt is the request, and Workroom starts it again.
        let request = Some(text("request"))
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| text("prompt"));
        let by = Some(text("by"))
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| "workroom".to_string());
        let (chain, hop) = self.chain_of(turn_id);
        let at = now();
        self.db(|c| {
            db::exec(
                c,
                "INSERT OR REPLACE INTO resume_after_limit (session_id, task_id, at, since, prompt, request, by, principal, chain, hop, tries, cut_turn, why) \
                 VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, 'restart')",
                params![sid, task_id, at, restart_prompt(&request, read_only, committed), request, by, text("principal"),
                    chain, hop, turn_id],
            )
        })
        .is_ok()
    }

    /// What an interrupted author turn left in its work copy comes back through the fence's own copy-out command,
    /// by the list written at hand-in, and is committed. Returns the commit, if there was anything.
    pub(super) fn recover_work(&self, sid: i64, task_id: i64) -> Option<String> {
        let task = self.task(task_id).ok()?;
        let worktree = PathBuf::from(Some(task.worktree).filter(|w| !w.is_empty())?);
        let dir = self.home.join("sessions").join(format!("s{sid}"));
        let (work, list) = (dir.join("work"), dir.join("hand-in.list"));
        if !work.is_dir() || !list.is_file() || !worktree.is_dir() {
            return None;
        }
        let gone = wall::drop_placeholders(&work, &worktree);
        self.say_placeholders(task_id, sid, gone);
        let done = Command::new(&self.cfg.fence_bin)
            .arg("copy-out")
            .arg("--from")
            .arg(&work)
            .arg("--to")
            .arg(&worktree)
            .arg("--list")
            .arg(&list)
            .stdin(Stdio::null())
            .output()
            .ok()?;
        if !done.status.success() {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("What the interrupted turn wrote could not be brought back: {}", clip(String::from_utf8_lossy(&done.stderr).trim(), 600)), "error": true}),
            );
            return None;
        }
        let merging = worktree::merge_head(&worktree);
        let commit = match self.commit_rest(
            task_id,
            sid,
            &worktree,
            "recovered after a stop mid-turn",
        ) {
            Ok(commit) => commit,
            Err(e) => {
                self.emit(task_id, sid, "note", json!({"text": format!("What the interrupted turn wrote is in the worktree and was not committed: {}", clip(&e, 600)), "error": true}));
                None
            }
        };
        if let (Some(base_tip), Some(_)) = (merging, &commit) {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET base_sha = ?1 WHERE id = ?2",
                    params![base_tip, task_id],
                )
            });
        }
        if let Ok(head) = worktree::head(&worktree) {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                    params![head, task_id],
                )
            });
        }
        commit
    }
}
