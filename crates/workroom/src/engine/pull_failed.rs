//! A check that failed online on exactly the commit that Workroom sent, or in GitHub's line for merging on that commit put
//! on the project's own newest version and nothing else: whether the task's agent gets it, as it gets one that failed at
//! Finish.
//!
//! The walk (`pull_follow.rs`) finds it. Once all that was started there for the commit has ended, the failed jobs' own
//! lines are read ([`Engine::ci_look`], as for a check in the project's CI) and kept in the row
//! (`pull_requests.failed`), whose way is then [`GOES_BACK`]. From there the clock has the one rule for a check that
//! failed at Finish follow it (`Engine::online_failures_go` in `actions/project_check.rs`). What stands in the row
//! names the commit that was sent (`of`), so each is asked about once, and what is kept of an earlier one counts for
//! nothing. Where it is not the agent's, the row says why, and the person has it.
//!
//! In GitHub's line it is another commit, which GitHub made. It is looked for once the line threw the work out a second
//! time (`pull_rules.rs`, [`Engine::line_failed`]), by the name of the run's branch ([`Engine::line_commit`]); from there
//! it goes the same way, with `line` in what is kept.
//!
//! Area: Finish.

use super::check_ci::CiStands;
use super::pull_host::{Is, Pull, Repo};
use super::pull_stands::GOES_BACK;
use super::*;

/// How many looks may fail to read what failed before the person has it.
const TRIES: i64 = 3;
/// How long the other checks of the commit are waited for, from when it was sent, or joined GitHub's line again.
const OTHERS: i64 = 2 * 60 * 60;
/// Why nothing was read yet: looked at again once the project goes on.
const PAUSED: &str = "nothing begins by itself while the project is paused";
/// gh's answer about the runs in GitHub's line for merging, a line each: the branch, its commit, and when it was made.
const LINE_RUNS: &str = r#".workflow_runs[] | [(.head_branch // ""), .head_sha, ((.created_at // "") | (fromdateiso8601? // 0))] | @tsv"#;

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
        if p.head != text(row, "sent") || row["at"] != row["seen"] {
            return p;
        }
        let mut before = kept(row);
        let goes = before["output"].is_string() && before["given"].is_null();
        if p.in_the_way != "check" {
            // What failed in GitHub's line, where it is out of that and nothing else is in its way.
            let out = p.is == Is::Open && p.in_the_way.is_empty() && !p.queued && !p.by_itself;
            if out && before["line"] == true {
                p.in_the_way = match goes {
                    true => GOES_BACK,
                    false if before["left"] == PAUSED => "check",
                    false => "",
                };
            }
            return p;
        }
        // What could not be read of GitHub's line says nothing of a check that fails on the commit itself.
        if before["line"] == true && before["output"].is_null() {
            before = Value::Null;
        }
        if before.is_object() && before["tries"].is_null() {
            if goes {
                p.in_the_way = GOES_BACK;
            }
            return p;
        }
        let found = self.look_at_failed(project, repo, row, &before, false);
        p.in_the_way = match (&found["output"], &found["left"]) {
            (Value::String(_), _) => GOES_BACK,
            (_, Value::String(_)) => "check",
            _ => "",
        };
        p
    }

    /// One that GitHub threw out of its line for merging again: why it is the person's now. None where that is not known
    /// yet, or its agent gets what failed there, or the project is paused.
    pub(super) fn line_failed(
        &self,
        project: &Value,
        repo: &Repo,
        row: &Value,
        p: &Pull,
    ) -> Option<String> {
        let again = "it joined GitHub's line for merging once more by itself, and is not in it any more, as when checks fail there again";
        // It clashes by now, its own check failed, or there is other work in it than was sent.
        let other = p.head != text(row, "sent") || row["at"] != row["seen"];
        if other || !p.in_the_way.is_empty() {
            return Some(again.into());
        }
        let mut found = kept(row);
        if found["line"] != true {
            found = Value::Null;
        }
        if found.is_null() || !found["tries"].is_null() {
            found = self.look_at_failed(project, repo, row, &found, true);
        }
        match found["left"].as_str() {
            Some(left) if left != PAUSED => Some(format!(
                "{again}. Its agent was not given what failed there: {left}"
            )),
            _ => None,
        }
    }

    /// Read what failed on the commit that was sent, or, with `line`, in the last run that GitHub's line had of it, and
    /// keep that in the row. Null where nothing can be said yet, or it could not be kept: it is read again with the next
    /// look. `before`: what the look before kept.
    fn look_at_failed(
        &self,
        project: &Value,
        repo: &Repo,
        row: &Value,
        before: &Value,
        line: bool,
    ) -> Value {
        let tries = before["tries"].as_i64().unwrap_or(0);
        let left = |why: &str| json!({ "left": why });
        let project_id = row["project_id"].as_i64().unwrap_or(0);
        let mut found = if self.project_held(project_id, 0).is_some() {
            // Looked at again once the project goes on.
            json!({"left": PAUSED, "tries": 0})
        } else {
            let dir = Path::new(project.folder());
            let commit = match line {
                true => self.line_commit(project, repo, row),
                false => Ok(Ok(text(row, "sent").to_string())),
            };
            let look = commit.and_then(|commit| {
                let commit = match commit {
                    Ok(commit) => commit,
                    Err(why) => return Ok(Err(why)),
                };
                let (key, gh) = (self.pull_sign_in(dir, repo)?, self.pulls.gh());
                let at = (dir, (gh.as_str(), key.as_deref()));
                self.ci_look(at, (&repo.owner, &repo.name), &commit).map(Ok)
            });
            let since = row[if line { "rules_at" } else { "since" }].as_i64();
            match look {
                Ok(Err(why)) => left(why),
                Ok(Ok(CiStands::Runs)) if now() - since.unwrap_or(0) < OTHERS => {
                    return Value::Null
                }
                Ok(Ok(CiStands::Runs)) => left("other checks there have not ended"),
                Ok(Ok(CiStands::NoJob)) => left("GitHub has no lines of it that Workroom can read"),
                Ok(Ok(CiStands::Failed(names, output))) => {
                    let place = if line {
                        "in GitHub's line for merging"
                    } else {
                        "online"
                    };
                    let said = format!("A check failed {place}: {names}.");
                    let note = json!({"text": said, "warn": true});
                    let after = self.emit(row["task_id"].as_i64().unwrap_or(0), 0, "note", note);
                    json!({"names": names, "output": output, "command": self.passed_here(row), "after": after})
                }
                Err(_) if tries + 1 < TRIES => json!({ "tries": tries + 1 }),
                Err(_) => left("what failed there could not be read"),
            }
        };
        found["of"] = row["sent"].clone();
        if line {
            found["line"] = json!(true);
        }
        let stays = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET failed = ?1 WHERE task_id = ?2 AND sent = ?3 AND state = 'open'",
                params![found.to_string(), row["task_id"].as_i64(), text(row, "sent")],
            )
        });
        stays.map_or(Value::Null, |_| found)
    }

    /// The commit that GitHub's line tested this work as last, where nothing but the project's own newest version was in
    /// it; else why its lines are not for this task's agent. GitHub names the branch of such a run by the pull request
    /// and by the commit that it was put on, which its documentation does not promise: a name that reads otherwise says
    /// nothing. An error: it could not be asked.
    fn line_commit(
        &self,
        project: &Value,
        repo: &Repo,
        row: &Value,
    ) -> Result<Result<String, &'static str>, String> {
        let dir = Path::new(project.folder());
        let path = format!(
            "repos/{}/actions/runs?event=merge_group&per_page=100",
            repo.words()
        );
        let said = self.pull_ask(dir, repo, &[&path, "--jq", LINE_RUNS])?;
        let its = format!(
            "gh-readonly-queue/{}/pr-{}-",
            text(row, "base"),
            row["number"]
        );
        // Not one of the time before it joined again; GitHub may have begun it just before its answer came.
        let int = |key: &str| row[key].as_i64().unwrap_or(0);
        let from = int("since").max(int("rules_at") - 60);
        let last = said
            .lines()
            .filter_map(|l| {
                let mut parts = l.split('\t');
                let on = parts.next()?.strip_prefix(&its)?;
                let commit = parts.next()?;
                Some((parts.next()?.parse::<i64>().ok()?, on, commit))
            })
            .filter(|(began, ..)| *began >= from)
            .max_by_key(|(began, ..)| *began);
        let up = worktree::upstream_of(dir, project.base_branch())
            .filter(|up| up.branch.strip_prefix("refs/heads/") == Some(text(row, "base")));
        let hex = |on: &str| on.len() >= 40 && on.bytes().all(|b| b.is_ascii_hexdigit());
        let (Some((_, on, commit)), Some(up)) = (last.filter(|l| hex(l.1)), up) else {
            return Ok(Err("Workroom can't tell for sure what was tested there"));
        };
        worktree::fetch_upstream(dir, &up, finish_pull::FETCH)?;
        Ok(match worktree::has_commit(dir, &up.tracking, on) {
            true => Ok(commit.to_string()),
            false => {
                Err("others' work was tested together with it, so what failed may be of theirs")
            }
        })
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
            json!({"id": 0, "by": "workroom", "state": "failed", "why": "a check failed online", "head": row["seen"], "online": row["number"], "line": failed["line"],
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
        // What failed in GitHub's line is in the way of nothing there: the person may have it join that again.
        let row = self.pull_row(task_id).unwrap_or_default();
        let failed = kept(&row);
        let line = failed["line"] == true;
        if line && !given && text(&row, "rules") != pull_rules::STILL {
            let why = format!(
                "checks failed again in its line for merging ({}). Its agent was not given that, and its conversation says why",
                text(&failed, "names")
            );
            self.pull_off(&row, &why);
        }
        let way = if line { pull_rules::OFF_WAY } else { "check" };
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET failed = json_set(failed, '$.given', json(?1)), \
                   way = CASE way WHEN ?2 THEN ?4 ELSE way END WHERE task_id = ?3 AND json_valid(failed)",
                params![given.to_string(), GOES_BACK, task_id, way],
            )
        });
        self.pull_says(task_id);
        self.line_changed();
    }
}

#[cfg(test)]
#[path = "pull_failed_tests.rs"]
mod tests;
