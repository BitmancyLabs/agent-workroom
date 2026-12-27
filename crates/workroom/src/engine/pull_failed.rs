//! A check that failed online on exactly the commit that Workroom sent: whether the task's agent gets it, as it gets
//! one that failed at Finish.
//!
//! The walk (`pull_follow.rs`) finds it. Once all that was started there for the commit has ended, the failed jobs' own
//! lines are read ([`Engine::ci_look`], as for a check in the project's CI) and kept in the row
//! (`pull_requests.failed`), whose way is then [`GOES_BACK`]. From there the clock has the one rule for a check that
//! failed at Finish follow it (`Engine::online_failures_go` in `actions/project_check.rs`). What stands in the row
//! names the commit that was sent (`of`), so each is asked about once, and what is kept of an earlier one counts for
//! nothing. Where it is not the agent's, the row says why, and the person has it.
//!
//! Area: Finish.

use super::check_ci::CiStands;
use super::pull_host::{Pull, Repo};
use super::pull_stands::GOES_BACK;
use super::*;

/// How many looks may fail to read what failed before the person has it.
const TRIES: i64 = 3;
/// How long the other checks of the commit are waited for, from when it was sent.
const OTHERS: i64 = 2 * 60 * 60;

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

/// What the row keeps of it; null where nothing is known of the commit that was sent last.
pub(super) fn kept(row: &Value) -> Value {
    let failed: Value = serde_json::from_str(text(row, "failed")).unwrap_or_default();
    match failed["of"] == row["sent"] {
        true => failed,
        false => Value::Null,
    }
}

/// How one reads with a check that failed there: in few words, and why. None where nothing is known of it. `held` in
/// the row: its project is paused.
pub(super) fn words(row: &Value) -> Option<(String, String)> {
    let failed = kept(row);
    let names = text(&failed, "names");
    let then = "Write to its agent, then finish it again: that adds to the same pull request";
    let why = match (text(row, "way"), text(&failed, "left")) {
        (GOES_BACK, _) => {
            let when = match row["held"] == true {
                true => "once the project goes on",
                false => "next",
            };
            format!("What failed there: {names}. Its agent gets that {when}")
        }
        ("check", "") if failed["given"] == true => format!(
            "What failed there: {names}. Its conversation says who got that. What is mended goes along when you finish it \
             again. Where there was nothing to mend, look there yourself"
        ),
        ("check", "") if failed.is_object() => format!(
            "What failed there: {names}. Its agent was not given that, and its conversation says why. {then}"
        ),
        ("check", left) if !left.is_empty() => {
            format!("Look there at what failed. Its agent was not given it: {left}. {then}")
        }
        _ => return None,
    };
    Some(("A check failed online".into(), why))
}

impl Engine {
    /// How one stands with what is known of a check that failed there. Until it is known whether its agent gets that,
    /// nothing is said to be in its way.
    pub(super) fn pull_failed(&self, project: &Value, repo: &Repo, row: &Value, p: &Pull) -> Pull {
        let mut p = p.clone();
        // With somebody's commit on top it is not the work that was sent.
        if p.in_the_way != "check" || p.head != text(row, "sent") || row["at"] != row["seen"] {
            return p;
        }
        let before = kept(row);
        if before.is_object() && before["tries"].is_null() {
            if !before["output"].is_null() && before["given"].is_null() {
                p.in_the_way = GOES_BACK;
            }
            return p;
        }
        let tries = before["tries"].as_i64().unwrap_or(0);
        let left = |why: &str| json!({ "left": why });
        let project_id = row["project_id"].as_i64().unwrap_or(0);
        let mut found = if self.project_held(project_id, 0).is_some() {
            // Looked at again once the project goes on.
            json!({"left": "nothing begins by itself while the project is paused", "tries": 0})
        } else {
            let dir = Path::new(project.folder());
            let look = self.pull_sign_in(dir, repo).and_then(|key| {
                let gh = self.pulls.gh();
                self.ci_look(
                    (dir, (&gh, key.as_deref())),
                    (&repo.owner, &repo.name),
                    &p.head,
                )
            });
            match look {
                Ok(CiStands::Runs) if now() - row["since"].as_i64().unwrap_or(0) < OTHERS => {
                    p.in_the_way = "";
                    return p;
                }
                Ok(CiStands::Runs) => left("other checks there have not ended"),
                Ok(CiStands::NoJob) => left("GitHub has no lines of it that Workroom can read"),
                Ok(CiStands::Failed(names, output)) => {
                    let said = format!("A check failed online: {names}.");
                    let note = json!({"text": said, "warn": true});
                    let after = self.emit(row["task_id"].as_i64().unwrap_or(0), 0, "note", note);
                    json!({"names": names, "output": output, "command": self.passed_here(row), "after": after})
                }
                Err(_) if tries + 1 < TRIES => json!({ "tries": tries + 1 }),
                Err(_) => left("what failed there could not be read"),
            }
        };
        found["of"] = row["sent"].clone();
        p.in_the_way = match (&found["output"], &found["left"]) {
            (Value::String(_), _) => GOES_BACK,
            (_, Value::String(_)) => "check",
            _ => "",
        };
        let stays = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET failed = ?1 WHERE task_id = ?2 AND sent = ?3 AND state = 'open'",
                params![found.to_string(), row["task_id"].as_i64(), text(row, "sent")],
            )
        });
        // Not kept, it is read again with the next look.
        if stays.is_err() {
            p.in_the_way = "";
        }
        p
    }

    /// The project's check, where that passed here on the very work that was sent; else empty.
    fn passed_here(&self, row: &Value) -> String {
        let last = self.db(|c| {
            db::one(
                c,
                "SELECT command, state FROM checks WHERE task_id = ?1 AND head = ?2 ORDER BY id DESC LIMIT 1",
                params![row["task_id"].as_i64(), text(row, "seen")],
            )
        });
        let last = last.ok().flatten().filter(|c| c["state"] == "passed");
        last.map_or(String::new(), |c| text(&c, "command").to_string())
    }

    /// What failed online in a task's work, as a row of `checks` has it, with `online`, the pull request's number. None
    /// once that was seen to, or the work is another one.
    pub(super) fn online_failure(&self, task_id: i64) -> Option<Value> {
        let row = self.pull_row(task_id)?;
        let failed = kept(&row);
        let stands = text(&row, "state") == "open" && row["at"] == row["seen"];
        (stands && failed["output"].is_string() && failed["given"].is_null()).then(|| {
            json!({"id": 0, "by": "workroom", "state": "failed", "why": "a check failed online", "head": row["seen"], "online": row["number"],
                "command": failed["command"], "output": failed["output"], "after": failed["after"], (people::FIELD): people::of(&row)})
        })
    }

    /// Its workflow has it, and waits for room to follow it: GitHub is not to merge it meanwhile, and is told so once.
    pub(super) fn online_failure_held(&self, task_id: i64) {
        if self
            .pull_row(task_id)
            .is_some_and(|r| text(&r, "rules") == pull_stands::ON)
        {
            self.pull_hold(task_id, pull_rules::MENDS);
        }
    }

    /// It was seen to: its agent has it (`given`), and GitHub is not to merge what that mends; or the person has it.
    pub(super) fn online_failure_over(&self, task_id: i64, given: bool) {
        if given {
            self.pull_hold(task_id, pull_rules::MENDS);
        }
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET failed = json_set(failed, '$.given', json(?1)), \
                   way = CASE way WHEN ?2 THEN 'check' ELSE way END WHERE task_id = ?3 AND json_valid(failed)",
                params![given.to_string(), GOES_BACK, task_id],
            )
        });
        self.pull_says(task_id);
        self.line_changed();
    }
}

#[cfg(test)]
#[path = "pull_failed_tests.rs"]
mod tests;
