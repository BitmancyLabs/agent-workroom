//! Finished work that GitHub merges by itself once the rules of its repository are met, where the project says so
//! (`folders.finish_merge`, beside `finish_by` and off unless the person turns it on): the checks that have to pass, who
//! has to look at it, GitHub's own line for merging. Else somebody merges it there (`finish_pull.rs`).
//!
//! - **The person's Finish is the approval**, and it says who merges: what they were shown ([`goes`]) is held to the end. A
//!   changed setting counts from the next Finish on. No tool of an agent's and no step of a workflow comes here.
//! - **Only what they sent**: GitHub is asked to merge exactly that commit (`--match-head-commit`), never past a rule
//!   (`--admin` is nowhere). What somebody added online meanwhile, and nobody read here, is not asked to be merged.
//! - **What they want is in the row** (`pull_requests.rules`, [`ON`]), and what GitHub was told is beside it (`armed`, the
//!   commit). The walk (`pull_follow.rs`) brings the two together, so a stop of Workroom in between, or a GitHub that
//!   cannot be reached, leaves nothing half said.
//! - **Writing to the task's agent holds it** ([`HELD`]): GitHub is told at once not to merge by itself, and that is read
//!   back. Merged in that moment all the same, it is as any that was merged while its task went on.
//! - **Turned off online**, or thrown out of GitHub's line: the person is told with GitHub's reason ([`OFF`]), and
//!   nothing is turned on again before they say so ([`Engine::pull_rules_again`]).
//! - **Newer work online**: where a rule wants the branch up to date, GitHub brings it up to date, one pull request at a
//!   time. All at once, each merge would have the checks of all the others run again.
//!
//! Area: Finish.

use super::finish_pull::{by_itself, said_no, There};
use super::pull_host::{Is, Pull, Repo};
use super::pull_stands::is_brought_up;
pub(super) use super::pull_stands::ON;
use super::*;

/// What `folders.finish_merge` says where GitHub merges by itself; empty where somebody does.
pub(super) const RULES: &str = "rules";
/// It was to, until the person wrote to the task's agent.
pub(super) const HELD: &str = "held";
/// The same, and GitHub could not be told so yet.
const STILL: &str = "still";
/// It was to, and does not any more: `rules_why` has why.
pub(super) const OFF: &str = "off";
/// What is in the `way` of one that GitHub does not merge by itself any more.
pub(super) const OFF_WAY: &str = "off";
/// What stands behind the repository in where a Finish goes: a repository's name has no colon.
const BY_ITSELF: &str = ":rules";
/// How long GitHub may take to show what it was told, and to be ready to be told.
const A_WHILE: i64 = 60;
/// How long before it is asked a last time whether it has heard.
const A_MOMENT: Duration = Duration::from_secs(1);

fn int(row: &Value, key: &str) -> i64 {
    row[key].as_i64().unwrap_or(0)
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

/// Where a Finish goes and who merges it there, in one word: what the person was shown, and what the line keeps.
pub(super) fn goes(repo: &str, rules: bool) -> String {
    format!("{repo}{}", if rules { BY_ITSELF } else { "" })
}

/// The same taken apart: the repository, and whether GitHub merges by itself.
pub(super) fn goes_where(goes: &str) -> (&str, bool) {
    match goes.strip_suffix(BY_ITSELF) {
        Some(repo) => (repo, true),
        None => (goes, false),
    }
}

/// The way that an open one stands in, from its row and what GitHub says.
pub(super) fn way_of(row: &Value, p: &Pull) -> &'static str {
    let stopped = [OFF, HELD, STILL].contains(&text(row, "rules"));
    // Turned on there by somebody else since, it is merged by itself again.
    let theirs = text(row, "armed").is_empty() && p.by_itself;
    match (p.is, p.in_the_way) {
        (Is::Open, "") if stopped && !p.queued && !theirs => OFF_WAY,
        _ if p.queued => "queued",
        (_, way) => way,
    }
}

/// How one that GitHub was to merge by itself reads, where that is something of its own: in few words, and why.
pub(super) fn words(row: &Value) -> Option<(String, String)> {
    let why = text(row, "rules_why");
    let on = text(row, "rules") == ON;
    match text(row, "way") {
        OFF_WAY if text(row, "rules") != STILL => Some((
            "GitHub does not merge it by itself now".into(),
            format!(
                "The reason: {why}. Have GitHub merge it after all, or somebody merges it there. What its agent does since \
                 goes along when you finish it again"
            ),
        )),
        OFF_WAY => Some((
            "GitHub may still merge it by itself".into(),
            format!("It is not to any more ({why}), but could not be told so yet. Workroom tries it again by itself. To be sure at once, turn it off there"),
        )),
        "behind" if is_brought_up(row) => Some((
            "Waits online".into(),
            "Newer work went in there before it. GitHub brings it up to date when its turn comes, and then merges it once \
             its rules are met"
                .into(),
        )),
        "behind" if on => Some((
            "Newer work went in online before it".into(),
            format!(
                "GitHub could not bring it up to date by itself ({why}). Bring it up to date, then finish it again: that \
                 adds to the same pull request"
            ),
        )),
        "" if on => Some((
            "Waits online".into(),
            "GitHub merges it once its rules are met. The project here stays as it is until then".into(),
        )),
        _ => None,
    }
}

impl Engine {
    /// What GitHub says of merging by itself in the project's repository: whether it `can`, else `why` not, and what it
    /// waits for in the branch (`checks`, `review`, `queue`), as far as the person's sign-in may see that.
    pub(super) fn pull_rules_there(&self, there: &There) -> R<Value> {
        let rules = self.pull_repo_rules(&there.dir, &there.repo, there.base());
        let rules = rules.map_err(|e| {
            no(
                409,
                format!(
                    "GitHub could not be asked about {} ({}). Try again later.",
                    there.repo.words(),
                    said_no(&e)
                ),
            )
        })?;
        let why = if rules.by_itself {
            String::new()
        } else {
            format!(
                "GitHub does not merge by itself in {0}: that is off there. Whoever runs the repository turns on \
                 \u{201c}Allow auto-merge\u{201d} in its settings on GitHub.",
                there.repo.words()
            )
        };
        Ok(
            json!({"can": rules.by_itself, "why": why, "waits_for": rules.waits_for,
            "url": format!("https://github.com/{}/settings", there.repo.words())}),
        )
    }

    fn pull_rules_set(&self, row: &Value, rules: &str, why: &str) {
        let why = clip(why.trim(), 300).trim_end_matches('.').to_string();
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET rules = ?1, rules_why = ?2 WHERE task_id = ?3 AND number = ?4 AND rules = ?5",
                params![
                    rules,
                    why,
                    int(row, "task_id"),
                    int(row, "number"),
                    text(row, "rules")
                ],
            )
        });
    }

    fn pull_armed(&self, row: &Value, armed: &str) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET armed = ?1, rules_at = ?2 WHERE task_id = ?3 AND number = ?4",
                params![armed, now(), int(row, "task_id"), int(row, "number")],
            )
        });
    }

    /// Have what GitHub was told about an open one be what the person wants. The row after that, and how it stands there.
    pub(super) fn pull_rule(
        &self,
        project: &Value,
        repo: &Repo,
        row: &Value,
        p: &Pull,
    ) -> (Value, Pull) {
        let mut p = p.clone();
        if p.is == Is::Open {
            if text(row, "rules") == ON {
                self.pull_arms(project, repo, row, &p);
            } else if self.pull_holds(project, repo, row) {
                (p.by_itself, p.queued) = (false, false);
            }
        }
        let now = self.pull_row(int(row, "task_id"));
        (now.unwrap_or_else(|| row.clone()), p)
    }

    /// One that GitHub is not to merge any more: whether it was told so just now, and has said so.
    fn pull_holds(&self, project: &Value, repo: &Repo, row: &Value) -> bool {
        if text(row, "armed").is_empty() {
            return false;
        }
        match self.pull_disarmed(Path::new(project.folder()), repo, row) {
            Ok(()) => {
                if text(row, "rules") == STILL {
                    self.pull_rules_set(row, HELD, text(row, "rules_why"));
                }
                true
            }
            Err(_) => {
                self.pull_rules_set(row, STILL, text(row, "rules_why"));
                false
            }
        }
    }

    fn pull_arms(&self, project: &Value, repo: &Repo, row: &Value, p: &Pull) {
        let (dir, sent) = (Path::new(project.folder()), text(row, "sent"));
        let told = p.by_itself || p.queued;
        let lately = now() - int(row, "rules_at") < A_WHILE;
        if text(row, "armed") == sent {
            if !told && !lately {
                let why = match p.stopped.as_str() {
                    "" => "it was turned off there, or did not pass in GitHub's own line",
                    why => why,
                };
                self.pull_armed(row, "");
                self.pull_rules_set(row, OFF, why);
            }
            return;
        }
        // Nothing begins by itself in a project that is paused, or while Workroom waits to restart.
        if self.finish_halts(int(project, "id")).is_some() || p.in_the_way == "clash" {
            return;
        }
        if p.head != sent && self.pull_read_not(project, row, p) {
            // GitHub may show the commit before it for a moment.
            if !lately {
                self.pull_rules_set(
                    row,
                    OFF,
                    "somebody added to it online, and you have not read that here",
                );
            }
            return;
        }
        // They may have written to its agent in the meantime.
        let wanted = || {
            self.pull_row(int(row, "task_id"))
                .is_some_and(|r| text(&r, "rules") == ON && text(&r, "sent") == sent)
        };
        if !wanted() {
            return;
        }
        let done = match told {
            true => Ok(()),
            false => self.pull_merge_by_itself(dir, repo, p),
        };
        match done {
            Ok(()) => {
                self.pull_armed(row, sent);
                self.happened(
                    "workroom",
                    "task.pull_request_rules",
                    &subject(int(row, "task_id")),
                    json!({"number": p.number, "repo": repo.words(), "commit": p.head}),
                );
                if !wanted() {
                    if let Some(now) = self.pull_row(int(row, "task_id")) {
                        self.pull_holds(project, repo, &now);
                    }
                }
            }
            // It may not know yet itself whether the rules are met.
            Err(_) if lately => {}
            Err(why) => self.pull_rules_set(
                row,
                OFF,
                &format!("GitHub did not take it ({})", said_no(&why)),
            ),
        }
    }

    /// Whether what is there now has something of others that is not in what the person sent.
    fn pull_read_not(&self, project: &Value, row: &Value, p: &Pull) -> bool {
        let mut there = row.clone();
        there["there"] = json!(p.head);
        self.pull_added(&there, project)
    }

    /// Tell GitHub not to merge it by itself, out of its own line too, and look that it says so.
    pub(super) fn pull_disarmed(&self, dir: &Path, repo: &Repo, row: &Value) -> Result<(), String> {
        if text(row, "armed").is_empty() {
            return Ok(());
        }
        for told in 0..3 {
            if told == 2 {
                std::thread::sleep(A_MOMENT);
            }
            let found = self.pulls_look(dir, repo, &[int(row, "number")], true)?;
            let p = found
                .get(&int(row, "number"))
                .ok_or("GitHub does not find it any more")?;
            if !p.by_itself && !p.queued {
                self.pull_armed(row, "");
                self.happened(
                    "workroom",
                    "task.pull_request_held",
                    &subject(int(row, "task_id")),
                    json!({"number": p.number, "repo": repo.words()}),
                );
                return Ok(());
            }
            self.pull_merge_not(dir, p)?;
        }
        Err("GitHub still merges it by itself".into())
    }

    /// The person wrote to the task's agent: what they sent is not to go in by itself any more.
    pub(super) fn pull_hold(&self, task_id: i64) {
        let held = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET rules = ?1, rules_why = 'you wrote to its agent' \
                 WHERE task_id = ?2 AND rules = ?3 AND state IN ('sending', 'open')",
                params![HELD, task_id, ON],
            )
        });
        if !held.is_ok_and(|n| n > 0) {
            return;
        }
        if let Some(row) = self.pull_row(task_id) {
            self.pull_look_now(int(&row, "project_id"));
            self.pulls_soon();
        }
        self.line_changed();
    }

    /// `POST /api/tasks/ID/finish-line/online-rules`: the person has GitHub merge by itself again what they sent.
    pub fn pull_rules_again(&self, task_id: i64) -> R<Value> {
        {
            let _one_at_a_time = self.starting.of(task_id);
            let row = self.pull_row(task_id).filter(|r| {
                text(r, "state") == "open" && [OFF, HELD, STILL].contains(&text(r, "rules"))
            });
            let row = row.ok_or_else(|| {
                conflict("this task has no pull request that GitHub stopped merging by itself")
            })?;
            let task = self.task(task_id)?;
            if pull_stands::stands(&row) == pull_stands::Stands::MovedOn
                || task.state != TaskState::Idle
            {
                return Err(conflict(
                    "this task went on since: finish it again, and what came since goes along",
                ));
            }
            if !by_itself(&self.row("projects", task.project_id)?) {
                return Err(conflict(
                    "in this project somebody merges finished work online now. Merge it there",
                ));
            }
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE pull_requests SET rules = ?1, rules_why = '', way = '', rules_at = ?2, person_id = ?3 WHERE task_id = ?4",
                    params![ON, now(), people::at_hand(), task_id],
                )
            })?;
            self.happened(
                "person",
                "task.pull_request_again",
                &subject(task_id),
                json!({"number": row["number"], "repo": row["repo"]}),
            );
            self.pull_look_now(task.project_id);
        }
        self.pulls_soon();
        self.line_changed();
        self.task_view(task_id)
    }

    /// Have GitHub bring one that is behind up to date: of each branch online the first that waits for nothing else, and
    /// none while the checks of one that was brought up to date run.
    pub(super) fn pulls_bring_up(
        &self,
        project: &Value,
        repo: &Repo,
        rows: &[Value],
        found: &HashMap<i64, Pull>,
    ) {
        if self.finish_halts(int(project, "id")).is_some() {
            return;
        }
        let mut seen: HashSet<&str> = HashSet::new();
        let of = |r: &Value| found.get(&int(r, "number")).cloned().unwrap_or_default();
        let on = |r: &&Value| text(r, "state") == "open" && text(r, "rules") == ON;
        for r in rows.iter().filter(on) {
            if of(r).checks_run && of(r).head != text(r, "sent") {
                seen.insert(text(r, "base"));
            }
        }
        for r in rows.iter().filter(on) {
            let p = of(r);
            let ready = is_brought_up(r) && !p.asks_review && !p.checks_run;
            if !ready || text(r, "armed") != text(r, "sent") || !seen.insert(text(r, "base")) {
                continue;
            }
            if let Err(why) = self.pull_bring_up(Path::new(project.folder()), repo, &p) {
                self.pull_rules_set(r, ON, &said_no(&why));
                self.pull_says(int(r, "task_id"));
                self.line_changed();
            }
        }
    }
}

#[cfg(test)]
#[path = "pull_rules_tests.rs"]
mod tests;
