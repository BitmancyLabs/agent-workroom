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
//! Where the project has what failed run once more (`check_ci.rs`, whose rule it is), GitHub is asked for that first, and
//! `again` in the row says so, with when (`asked`). Each look reads on from there: nothing is in its way until the second
//! time has ended. Then it goes as above, or it `passed`.
//!
//! Where jobs were only cancelled there, nothing is the agent's to mend: the row names them (`cancelled`), and each look
//! asks again how they stand, as somebody may have them run again.
//!
//! In GitHub's line it is another commit, which GitHub made. It is looked for once the line threw the work out a second
//! time (`pull_rules.rs`, [`Engine::line_failed`]), by the name of the run's branch ([`Engine::line_commit`]); from there
//! it goes the same way, with `line` in what is kept. That is asked about once for each time the work was sent there, not
//! once for each commit: the same commit may join the line again, and is tested there with a newer version then.
//!
//! Area: Finish.

use super::check_ci::{again_once, Again, CiStands, CiTime};
use super::pull_host::{Is, Pull, Repo};
use super::pull_stands::GOES_BACK;
use super::*;

/// How many looks may fail to read what failed before the person has it.
const TRIES: i64 = 3;
/// How long the other checks of the commit are waited for, from when it was sent, or joined GitHub's line again; and
/// what runs once more, from when that was asked for.
const OTHERS: i64 = 2 * 60 * 60;
/// What kept a look from the lines, where a job was only cancelled there: it is looked at again each time, as somebody
/// may have it run again.
const CANCELLED: &str = "no job of GitHub's own failed there, but this did not run to its end: ";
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

/// What GitHub was asked to run once more, by what is `kept`, while it is not known how that ended: also where the person
/// has it meanwhile (`left`), as it may end later.
fn runs_again(kept: &Value) -> Option<Again> {
    let ended = ["output", "passed"];
    let open = ended.iter().all(|key| kept[key].is_null());
    open.then(|| Again::from_kept(&kept["again"])).flatten()
}

/// How one reads while what failed there runs once more, whoever merges it: in few words, and why. None for any other.
pub(super) fn again_words(row: &Value) -> Option<(String, String)> {
    let waits = text(row, "way").is_empty() && row["there"] == row["sent"];
    let again = runs_again(&kept(row)).filter(|_| waits)?;
    Some((
        "What failed online runs once more there".into(),
        format!(
            "{}, and no line of what failed names a file this task changes. Nothing is to be done until the second time has ended",
            again.first_time()
        ),
    ))
}

/// How one reads with a check that failed there: in few words, and why. None where nothing is known of it. `held` in
/// the row: its project is paused.
pub(super) fn words(row: &Value) -> Option<(String, String)> {
    let failed = kept(row);
    let names = text(&failed, "names");
    let then = "Write to its agent, then finish it again: that adds to the same pull request";
    if let ("check", Some(which)) = (text(row, "way"), failed["cancelled"].as_str()) {
        return Some((
            "A check was cancelled online".into(),
            format!(
                "It did not run to its end: {which}. A time limit there, a newer run or a person does that, so it says \
                 nothing of the work, and its agent was not given it. Have it run again there: once it has passed, \
                 this is out of the way"
            ),
        ));
    }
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
        if p.is != Is::Closed && runs_again(&before).is_some() {
            // GitHub may merge it as soon as the second time has passed, or say for a moment that it failed still.
            let found = self.look_at_failed(project, repo, row, &before, false);
            if found.is_null() || runs_again(&found).is_some() || found["passed"] == true {
                // The person has it after two hours, though for GitHub nothing has failed while it runs.
                let theirs = p.is == Is::Open && found["left"].is_string();
                if ["", "check"].contains(&p.in_the_way) {
                    p.in_the_way = if theirs { "check" } else { "" };
                }
                return p;
            }
            before = found;
        }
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
        // One that passed the second time and fails by now is looked at anew.
        if before.is_object() && before["tries"].is_null() && before["passed"].is_null() {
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
    /// keep that in the row; or have it run once more first. Null where nothing can be said yet, it could not be kept, or
    /// the work was sent anew meanwhile: it is read again with the next look. `before`: what the look before kept.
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
        let task_id = row["task_id"].as_i64().unwrap_or(0);
        let second = runs_again(before);
        let cancelled = before["cancelled"].is_string();
        // Said once it is kept.
        let mut news = String::new();
        // What was asked for already is read in a paused project too: nothing begins with that.
        let found = if second.is_none() && self.project_held(project_id, 0).is_some() {
            // Looked at again once the project goes on.
            json!({"left": PAUSED, "tries": 0})
        } else {
            let dir = Path::new(project.folder());
            let first = !line && second.is_none() && again_once(project);
            let files = first.then(|| self.sent_files(project, row)).flatten();
            let time = match (&second, &files) {
                (Some(again), _) => CiTime::Second(again),
                (_, Some(files)) => CiTime::First(files, project_id),
                _ => CiTime::Only,
            };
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
                self.ci_look(at, (&repo.owner, &repo.name), &commit, time)
                    .map(Ok)
            });
            let since = match second {
                Some(_) => &before["asked"],
                None => &row[if line { "rules_at" } else { "since" }],
            };
            let waits = now() - since.as_i64().unwrap_or(0) < OTHERS;
            match look {
                Ok(Err(why)) => left(why),
                // Kept as it was, with no failed look before this one.
                Ok(Ok(CiStands::Runs)) if waits && second.is_some() => json!({}),
                // One that was cancelled runs again, however long ago the work was sent.
                Ok(Ok(CiStands::Runs)) if waits || cancelled => return Value::Null,
                Ok(Ok(CiStands::Runs)) if second.is_some() => {
                    left("what failed was run once more there, and that has not ended")
                }
                Ok(Ok(CiStands::Runs)) => left("other checks there have not ended"),
                Ok(Ok(CiStands::Cancelled(which))) => {
                    let mut found = left(&format!("{CANCELLED}{which}"));
                    if !line && second.is_none() {
                        found["cancelled"] = json!(which);
                        found["tries"] = json!(0);
                    }
                    found
                }
                Ok(Ok(CiStands::NoJob)) => left("GitHub has no lines of it that Workroom can read"),
                Ok(Ok(CiStands::Again(again))) => {
                    news = format!("Online, {}. No line of what failed names a file this task changes, so GitHub was asked to run it once more, as the project's settings say.", again.first_time());
                    json!({"again": again.kept(), "asked": now()})
                }
                Ok(Ok(CiStands::Passed)) => {
                    let first = second.as_ref().map(Again::first_time).unwrap_or_default();
                    news = format!(
                        "The checks online passed only the second time. The first time, {first}."
                    );
                    json!({ "passed": true })
                }
                Ok(Ok(CiStands::Failed(names, output, why_not))) => {
                    let place = if line {
                        "in GitHub's line for merging"
                    } else {
                        "online"
                    };
                    let mut said = format!("A check failed {place}: {names}.");
                    if second.is_some() {
                        said.push_str(" That was the second time.");
                    } else if !why_not.is_empty() {
                        said.push_str(&format!(" {why_not}"));
                    }
                    let note = json!({"text": said, "warn": true});
                    let after = self.emit(task_id, 0, "note", note);
                    json!({"names": names, "output": output, "command": self.passed_here(row), "after": after})
                }
                // What was known of it holds.
                Err(_) if cancelled => before.clone(),
                Err(_) if tries + 1 < TRIES => json!({ "tries": tries + 1 }),
                Err(_) => left("what failed there could not be read"),
            }
        };
        self.keep_failed(row, before, found, line, &news)
    }

    /// Keep in the row what a look found, and say `news` once it is kept. Null as in `look_at_failed`.
    fn keep_failed(
        &self,
        row: &Value,
        before: &Value,
        mut found: Value,
        line: bool,
        news: &str,
    ) -> Value {
        let task_id = row["task_id"].as_i64().unwrap_or(0);
        found["of"] = row["sent"].clone();
        if line {
            found["line"] = json!(true);
        }
        if runs_again(before).is_some() {
            found["again"] = before["again"].clone();
            found["asked"] = before["asked"].clone();
            // A look that could not read it takes it from nobody.
            if found["tries"].is_number() {
                found["left"] = before["left"].clone();
            }
        }
        // Sent again meanwhile, the same commit too, it is another time.
        let stays = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET failed = ?1 WHERE task_id = ?2 AND sent = ?3 AND since = ?4 AND state = 'open'",
                params![found.to_string(), task_id, text(row, "sent"), row["since"].as_i64()],
            )
        });
        if !stays.is_ok_and(|n| n > 0) {
            return Value::Null;
        }
        if !news.is_empty() {
            self.emit(task_id, 0, "note", json!({ "text": news }));
        }
        found
    }

    /// The files that the work which was sent changes in the branch it goes into; None where that is not known.
    fn sent_files(&self, project: &Value, row: &Value) -> Option<Vec<String>> {
        let dir = Path::new(project.folder());
        let up = worktree::upstream_of(dir, project.base_branch())
            .filter(|up| up.branch.strip_prefix("refs/heads/") == Some(text(row, "base")))?;
        let from = format!("{}...{}", up.tracking, text(row, "sent"));
        let args = ["diff", "--name-only", &from, "--"];
        let names = self.ci_run(dir, "git", &args, crate::ask::MAX_ANSWER);
        Some(names.ok()?.lines().map(str::to_string).collect())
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
