//! Area: Turns.
//!
//! A cut turn whose start from the line (`turn_line.rs`) is refused stays in the line and is tried again every
//! [`rest::RETRY_SECS`], up to [`rest::MOST_TRIES`] times, like one that waits in `resume_after_limit`. How often it was
//! refused, when it is tried next and the last reason live in `turn_line.extra` (`line_tries`, `line_at`, `line_why`),
//! which `composer::Extra::stored_in` ignores, so a turn that begins takes none of it along.

use super::*;

const SET: &str = "UPDATE turn_line SET extra = json_set(CASE WHEN json_valid(extra) AND json_type(extra) = 'object' THEN extra ELSE '{}' END, '$.line_tries', ?2, '$.line_at', ?3, '$.line_why', ?4) WHERE task_id = ?1";
const CLEAR: &str = "UPDATE turn_line SET extra = json_remove(extra, '$.line_tries', '$.line_at', '$.line_why') WHERE task_id = ?1 AND json_valid(extra) AND json_type(extra, '$.line_tries') IS NOT NULL";

pub(super) fn tries_again(row: &Value, behind: bool) -> bool {
    !behind && row["how"] == "turn" && turn_behind::goes_on(row) && !turn_behind::is_ask(row)
}

/// `(tries, at, why)` from `row`'s `extra`, when valid JSON with a positive count.
pub(super) fn read(row: &Value) -> Option<(i64, i64, String)> {
    let v: Value = serde_json::from_str(row["extra"].as_str()?).ok()?;
    let tries = v["line_tries"].as_i64().filter(|&n| n > 0)?;
    Some((
        tries,
        v["line_at"].as_i64()?,
        v["line_why"].as_str().unwrap_or("").into(),
    ))
}

pub(super) fn held(row: &Value, now: i64) -> Option<(String, i64)> {
    read(row).filter(|r| r.1 > now).map(|r| (r.2, r.1))
}

pub(super) fn clear_in(c: &Connection, task_id: i64) -> Result<bool, String> {
    Ok(db::exec(c, CLEAR, params![task_id])? > 0)
}

fn should_say(prev: Option<&(i64, i64, String)>, why: &str) -> bool {
    prev.is_none_or(|p| p.2 != why)
}

impl Engine {
    pub(super) fn line_again_clear(&self, task_id: i64) -> bool {
        self.db(|c| clear_in(c, task_id)).unwrap_or(false)
    }

    pub(super) fn line_again_why(&self, task_id: i64) -> Option<String> {
        let row = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT extra FROM turn_line WHERE task_id = ?1",
                    [task_id],
                )
            })
            .ok()??;
        read(&row).map(|r| r.2)
    }

    /// Record a refusal on a cut turn, or remove it after [`rest::MOST_TRIES`] tries (`Some(by_step)`).
    /// Returns `None` when it stays in line, waits for "Before you start" or a held task, or no longer matches `same`.
    pub(super) fn line_again_refused(
        &self,
        task_id: i64,
        sid: i64,
        why: &str,
        same: impl Fn(&Value) -> bool,
    ) -> Option<bool> {
        if why.contains(crate::consent::REFUSAL) {
            self.consent_look_again(why);
            return None;
        }
        if self.task_held(task_id).is_some() {
            return None;
        }
        let next = self.db(|c| {
            let tx = db::write_tx(c)?;
            let Some(row) = db::one(&tx, "SELECT * FROM turn_line WHERE task_id = ?1", [task_id])?
            else {
                return Ok(None);
            };
            if !same(&row) {
                return Ok(None);
            }
            let prev = read(&row);
            let tries = prev.as_ref().map_or(0, |p| p.0) + 1;
            let out = if tries >= rest::MOST_TRIES {
                let back = turn_behind::by_step(&row);
                if back {
                    actions::said_goes_back(&tx, task_id, &row)?;
                }
                let gone =
                    db::exec(&tx, "DELETE FROM turn_line WHERE task_id = ?1", [task_id])? > 0;
                gone.then_some((Some(back), false))
            } else {
                let at = crate::clock::clock() + rest::RETRY_SECS;
                db::exec(&tx, SET, params![task_id, tries, at, why])?;
                Some((None, should_say(prev.as_ref(), why)))
            };
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(out.map(|(gave_up, say)| (gave_up, say, tries)))
        });
        let (gave_up, say, tries) = next.ok().flatten()?;
        if say {
            let more = rest::MOST_TRIES - tries;
            let unit = if more == 1 { "time" } else { "times" };
            let text = format!(
                "After its wait in line, its turn in the line came, and it could not start: {}. Workroom tries again every {} minutes, {} {unit} more.",
                why.trim_end_matches('.'),
                rest::RETRY_SECS / 60,
                more
            );
            self.tell_failed(task_id, sid, &text);
        }
        if gave_up.is_some() {
            self.pass_over(task_id, None);
            self.does_not_go_on(task_id);
        } else {
            self.line_soon();
        }
        self.line_changed();
        gave_up
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_or_bad_extra_is_handled_and_count_survives_restart() {
        let dir = testdir::TestDir::new("workroom", "line-again");
        let path = dir.join("db.sqlite");
        let t;
        {
            let c = db::open(&path).unwrap();
            let p = project_folder::for_a_test(&c, "p", "/nonexistent/line-again").unwrap();
            t = db::insert(&c, "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)", [p]).unwrap();
            let s = db::insert(&c, "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, 'author', 'claude', 'idle', 1)", [t]).unwrap();
            for bad in ["", "not json", "[]"] {
                db::exec(&c, "DELETE FROM turn_line WHERE task_id = ?1", [t]).unwrap();
                db::exec(&c, "INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, prompt, preface, request, by, principal, extra, again, chain, hop, stopped) VALUES (?1, ?2, 1, 1, 'turn', 'a', 0, '', '', '', 'person', '', ?3, '', 0, 0, 1)", params![t, s, bad]).unwrap();
                let before = db::one(&c, "SELECT * FROM turn_line WHERE task_id = ?1", [t])
                    .unwrap()
                    .unwrap();
                assert!(
                    read(&before).is_none()
                        && held(&before, 100).is_none()
                        && !clear_in(&c, t).unwrap()
                );
                db::exec(&c, SET, params![t, 2, 700, "budget"]).unwrap();
                let after = db::one(&c, "SELECT * FROM turn_line WHERE task_id = ?1", [t])
                    .unwrap()
                    .unwrap();
                assert_eq!(held(&after, 699), Some(("budget".to_string(), 700)));
                assert!(held(&after, 700).is_none());
            }
            db::exec(&c, "UPDATE turn_line SET extra = ?2 WHERE task_id = ?1", params![t, json!({"goes_on": true, "line_tries": 3, "line_at": 1200, "line_why": "no file"}).to_string()]).unwrap();
        }
        let c = db::open(&path).unwrap();
        let after = db::one(&c, "SELECT * FROM turn_line WHERE task_id = ?1", [t])
            .unwrap()
            .unwrap();
        assert_eq!(read(&after), Some((3, 1200, "no file".into())));
        assert!(composer::Extra::stored_in(&after).goes_on && clear_in(&c, t).unwrap());
        let cleared = db::one(&c, "SELECT * FROM turn_line WHERE task_id = ?1", [t])
            .unwrap()
            .unwrap();
        assert!(
            read(&cleared).is_none()
                && composer::Extra::stored_in(&cleared).goes_on
                && !clear_in(&c, t).unwrap()
        );
    }

    #[test]
    fn only_cut_non_ask_turns_not_behind_retry() {
        let cut = json!({"how": "turn", "stopped": 1, "again": "", "extra": ""});
        assert!(tries_again(&cut, false) && !tries_again(&cut, true));
        for row in [
            json!({"how": "turn", "stopped": 0, "again": "", "extra": ""}),
            json!({"how": "message", "stopped": 1, "again": "", "extra": ""}),
            json!({"how": "wake", "stopped": 1, "again": "", "extra": ""}),
            json!({"how": "turn", "stopped": 0, "again": "limit", "extra": json!({"ask": "combine"}).to_string()}),
        ] {
            assert!(!tries_again(&row, false), "{row}");
        }
        assert!(tries_again(
            &json!({"how": "turn", "stopped": 0, "again": "limit", "extra": ""}),
            false
        ));
        let prev = (1, 600, "budget".into());
        assert!(
            should_say(None, "budget")
                && !should_say(Some(&prev), "budget")
                && should_say(Some(&prev), "no file")
        );
    }
}
