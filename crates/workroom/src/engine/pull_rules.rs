//! Finished work that GitHub merges by itself once the rules of its repository are met, where the project says so
//! (`folders.finish_merge`, beside `finish_by` and off unless the person turns it on): the checks that have to pass, who
//! has to look at it, GitHub's own line for merging. Else somebody merges it there (`finish_pull.rs`).
//!
//! - **The person's Finish is the approval**, and it says who merges: what they were shown ([`goes`]) is held to the end. A
//!   changed setting counts from the next Finish on. No tool of an agent's and no step of a workflow comes here.
//! - **Only what they sent**: GitHub is asked to merge exactly that commit (`--match-head-commit`), never past a rule
//!   (`--admin` is nowhere). That holds for the moment it is asked: whoever may write to the repository can add a commit
//!   after it, and GitHub would merge that too. So each look asks for it, each minute, and GitHub is told not to merge
//!   what nobody read here ([`ADDED`]). Between two looks it can still go in; the project's command after Finish does not
//!   run by itself then (`pull_follow.rs`).
//! - **What they want is in the row** (`pull_requests.rules`, [`ON`]), and what GitHub was told is beside it (`armed`, the
//!   commit). The walk (`pull_follow.rs`) brings the two together, so a stop of Workroom in between, or a GitHub that
//!   cannot be reached, leaves nothing half said.
//! - **Writing to the task's agent holds it** ([`HELD`]): GitHub is told at once not to merge by itself, and that is read
//!   back. Merged in that moment all the same, it is as any that was merged while its task went on.
//! - **Turned off online**, or thrown out of GitHub's line: the person is told with GitHub's reason ([`OFF`]), and
//!   nothing is turned on again before they say so ([`Engine::pull_rules_again`]). But for one time: where GitHub itself
//!   took it out of its line, whose checks run on several changes together, it joins again by itself (`again`), the same
//!   commit by the same rules. Mostly the failure is another change's. A second time it joins once more where the project
//!   has what failed run once more and that names no file this work changes. Else, and a third time, what failed goes back
//!   to its agent where the run held this work alone (`pull_failed.rs`); else it is the person's.
//! - **Newer work online**: where a rule wants the branch up to date, GitHub brings it up to date, one pull request at a
//!   time. All at once, each merge would have the checks of all the others run again.
//!
//! Area: Finish.

use super::finish_pull::{said_no, There};
use super::pull_files::{self, Merges};
use super::pull_host::{Is, Pull, Repo};
use super::pull_stands::is_brought_up;
pub(super) use super::pull_stands::{BY_GITHUB, ON, PERSON, UNSEEN};
use super::*;

/// What `folders.finish_merge` says where GitHub merges by itself; empty where somebody does.
pub(super) const RULES: &str = "rules";
/// It was to, until the person wrote to the task's agent.
pub(super) const HELD: &str = "held";
/// The same, and GitHub could not be told so yet.
pub(super) const STILL: &str = "still";
/// It was to, and does not any more: `rules_why` has why.
pub(super) const OFF: &str = "off";
/// What is in the `way` of one that GitHub does not merge by itself any more.
pub(super) const OFF_WAY: &str = "off";
/// The same, for what others added there: that has to come into the task first.
const ADDED_WAY: &str = "added";
/// What stands behind the repository in where a Finish goes: a repository's name has no colon.
const BY_ITSELF: &str = ":rules";
/// How long GitHub may take to show what it was told, and to be ready to be told.
const A_WHILE: i64 = 60;
/// In `armed` while GitHub is being told: it may have taken it, whatever comes back.
const ASKED: &str = "asked";
/// Why one does not go in by itself any more: they wrote, or somebody else added to it.
pub(super) const WROTE: &str = "you wrote to its agent";
/// The same where its agent was given a check that failed there (`pull_failed.rs`).
pub(super) const MENDS: &str = "a check failed there";
const ADDED: &str = "somebody added to it online, and you have not read that here";
/// How long the checks of one that was brought up to date hold up the others.
const CHECKS: i64 = 2 * 60 * 60;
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

/// Whether GitHub was told something of it, or is to be.
pub(super) fn is_told(row: &Value) -> bool {
    !text(row, "rules").is_empty() || !text(row, "armed").is_empty()
}

/// The way that an open one stands in, from its row and what GitHub says.
pub(super) fn way_of(row: &Value, p: &Pull) -> &'static str {
    let stopped = [OFF, HELD, STILL].contains(&text(row, "rules"));
    // Turned on there by somebody else since, it is merged by itself again.
    let theirs = text(row, "armed").is_empty() && p.by_itself;
    match (p.is, p.in_the_way) {
        (Is::Open, "") if stopped && !p.queued && !theirs => {
            let added = text(row, "rules_why") == ADDED && p.head != text(row, "sent");
            match added && text(row, "rules") != STILL {
                true => ADDED_WAY,
                false => OFF_WAY,
            }
        }
        _ if p.queued => "queued",
        (Is::Open, "") if !text(row, "person_merges").is_empty() => {
            // For a moment GitHub may show no checks of what was sent, or those of the commit before it.
            let settled = now() - int(row, "since") >= A_WHILE;
            match p.passed && (settled || p.head == text(row, "sent")) || p.no_checks && settled {
                _ if p.by_itself => BY_GITHUB,
                true => PERSON,
                false if p.unseen && !p.no_checks => UNSEEN,
                false => "",
            }
        }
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
                "The reason: {why}. Have GitHub merge it after all, or somebody merges it there. What its agent has done since \
                 goes along when you finish it again"
            ),
        )),
        OFF_WAY => Some((
            "GitHub may still merge it by itself".into(),
            format!("It is not to any more ({why}), but could not be told so yet. Workroom tries it again by itself. To be sure at once, open the pull request and press Disable auto-merge there"),
        )),
        ADDED_WAY => Some((
            "Somebody added to it online".into(),
            "GitHub was to merge it by itself, and does not now, as you have not read here what was added. Bring it up to \
             date, which brings that into this task. Look at it, then finish it again. Or somebody merges it there"
                .into(),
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
        "" | "queued" if on && int(row, "again") > 0 => Some((
            "Waits online".into(),
            pull_failed::joins_words(row).unwrap_or_else(|| {
                "GitHub took it out of its line for merging, as it does when checks fail there or do not end in time. Often \
                 another change is at fault, so it went in line once more by itself"
                    .into()
            }) + ". The project here stays as it is until it is merged",
        )),
        "" if on => Some((
            "Waits online".into(),
            "GitHub merges it once its rules are met. The project here stays as it is until then".into(),
        )),
        _ => None,
    }
}

/// Whether GitHub refused to bring one up to date, so that asking again changes nothing: not where it could not be asked,
/// asks for patience, the branch had moved on meanwhile, or it had the newest version already.
fn says_no(why: &str) -> bool {
    let small = why.to_lowercase();
    small.contains("(http 4")
        && !["http 429", "rate limit", "expected head", "no new commits"]
            .iter()
            .any(|w| small.contains(w))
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
        self.save_once(
            &format!("the merge rules of task {}'s pull request", int(row, "task_id")),
            |c| {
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
                .map(|_| ())
            },
        );
    }

    fn pull_armed(&self, row: &Value, armed: &str) {
        self.save_once(
            &format!(
                "whether task {}'s pull request merges by itself",
                int(row, "task_id")
            ),
            |c| {
                db::exec(
                    c,
                    "UPDATE pull_requests SET armed = ?1, rules_at = ?2 WHERE task_id = ?3 AND number = ?4",
                    params![armed, now(), int(row, "task_id"), int(row, "number")],
                )
                .map(|_| ())
            },
        );
    }

    /// GitHub does not merge it by itself any more, and nothing here tells it to again before the person does.
    pub(super) fn pull_off(&self, row: &Value, why: &str) {
        self.pull_armed(row, "");
        self.pull_rules_set(row, OFF, why);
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
        let its = || {
            self.pull_row(int(row, "task_id"))
                .unwrap_or_else(|| row.clone())
        };
        if p.is == Is::Open {
            if text(row, "rules") == ON {
                self.pull_arms(project, repo, row, &p);
            }
            if text(&its(), "rules") != ON {
                // Told so here, or by whoever held it since `p` was asked for.
                let told = self.pull_holds(project, repo, row) || !text(row, "armed").is_empty();
                if told && text(&its(), "armed").is_empty() {
                    (p.by_itself, p.queued) = (false, false);
                }
            }
        }
        (its(), p)
    }

    /// One that GitHub is not to merge any more: whether it was told so just now, and has said so.
    fn pull_holds(&self, project: &Value, repo: &Repo, row: &Value) -> bool {
        let telling = self.pulls.telling(int(row, "task_id"));
        let _one_at_a_time = lock(&telling);
        let Some(row) = self.pull_row(int(row, "task_id")) else {
            return false;
        };
        let (rules, why) = (text(&row, "rules"), text(&row, "rules_why"));
        if rules == ON || text(&row, "state") != "open" {
            return false;
        }
        let clear = text(&row, "armed").is_empty();
        if !clear
            && self
                .pull_disarmed(Path::new(project.folder()), repo, &row)
                .is_err()
        {
            if !rules.is_empty() {
                self.pull_rules_set(&row, STILL, why);
            }
            return false;
        }
        if rules == STILL {
            let now = if [WROTE, MENDS].contains(&why) {
                HELD
            } else {
                OFF
            };
            self.pull_rules_set(&row, now, why);
        }
        !clear
    }

    fn pull_arms(&self, project: &Value, repo: &Repo, row: &Value, p: &Pull) {
        let (dir, sent) = (Path::new(project.folder()), text(row, "sent"));
        let told = p.by_itself || p.queued;
        let lately = now() - int(row, "rules_at") < A_WHILE;
        let armed = text(row, "armed") == sent;
        // The first time, and the second where an earlier look kept that it does.
        let again = int(row, "again");
        let kept = again == 0 || again == 1 && pull_failed::joins_words(row).is_some();
        let joins = kept && p.thrown_out && p.in_the_way.is_empty();
        // By itself only while the project still has GitHub merge such work.
        let joins_again =
            armed && !told && !lately && joins && self.github_merges(int(row, "task_id"), project);
        if armed && !joins_again {
            if told {
                lock(&self.pulls.out).remove(&int(row, "task_id"));
            }
            if !told && !lately {
                // GitHub takes it out of its line a moment before it merges it, and the reason it gives may be of an
                // earlier time: the next look decides.
                let at = int(row, "rules_at");
                if lock(&self.pulls.out).insert(int(row, "task_id"), at) != Some(at) {
                    return;
                }
                let why = match p.stopped.as_str() {
                    _ if p.thrown_out && int(row, "again") > 0 => {
                        match self.line_failed(project, repo, row, p) {
                            Some(why) => why,
                            // Not known yet, or its agent gets that.
                            None => return,
                        }
                    }
                    _ if p.late => "its checks there did not end in time".into(),
                    _ if p.thrown_out => "checks failed while it waited its turn there".into(),
                    "" => {
                        "it was turned off there, or a check failed while it waited its turn there"
                            .into()
                    }
                    why => why.to_string(),
                };
                self.pull_off(row, &why);
            } else if told && self.pull_read_not(project, row, p) == Some(true) {
                // GitHub merges whatever is in the branch once its rules are met, also what came after it was told.
                self.pull_rules_set(row, STILL, ADDED);
            } else if p.in_the_way != "behind" && !text(row, "rules_why").is_empty() {
                self.pull_rules_set(row, ON, "");
            }
            return;
        }
        // Nothing begins by itself in a project that is paused, or while Workroom waits to restart.
        if self.finish_halts(int(project, "id")).is_some() || p.in_the_way == "clash" {
            return;
        }
        match self.pull_read_not(project, row, p) {
            Some(false) => {}
            // GitHub may show the commit before it for a moment.
            Some(true) if !lately => return self.pull_rules_set(row, OFF, ADDED),
            // What cannot be read now is looked at again with the next look.
            _ => return,
        }
        let telling = self.pulls.telling(int(row, "task_id"));
        let _one_at_a_time = lock(&telling);
        // Not where they have written to its agent or finished more in the meantime. And kept before GitHub is told: it may
        // take it, and the answer never come.
        let wanted = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET armed = ?1, again = again + ?6, rules_at = CASE ?6 WHEN 0 THEN rules_at ELSE ?7 END \
                 WHERE task_id = ?2 AND number = ?3 AND rules = ?4 AND sent = ?5 AND state = 'open'",
                params![ASKED, int(row, "task_id"), int(row, "number"), ON, sent, i64::from(joins_again), now()],
            )
        });
        if !wanted.is_ok_and(|n| n > 0) {
            return;
        }
        let first_late = (joins_again && again == 0).then_some(p.late);
        self.line_joins(int(row, "task_id"), first_late);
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
            }
            // It may not know yet itself whether the rules are met, or could not be reached: asked again with the next look.
            Err(_) if lately || joins_again => {}
            Err(why) => self.pull_rules_set(
                row,
                OFF,
                &format!("GitHub did not take it ({})", said_no(&why)),
            ),
        }
    }

    /// Whether what is there now has something of others that is not in what the person sent; nothing where that cannot be
    /// read now.
    fn pull_read_not(&self, project: &Value, row: &Value, p: &Pull) -> Option<bool> {
        let sent = text(row, "sent");
        let both = (sent.to_string(), p.head.clone());
        if p.head == sent || lock(&self.pulls.read).contains(&both) {
            return Some(false);
        }
        let mut there = row.clone();
        there["there"] = json!(p.head);
        let added = self.pull_added(&there, project)?;
        if !added {
            lock(&self.pulls.read).insert(both);
        }
        Some(added)
    }

    /// Tell GitHub not to merge it by itself, out of its own line too, and look that it says so. The caller holds
    /// [`finish_pull::Pulls::telling`].
    pub(super) fn pull_disarmed(&self, dir: &Path, repo: &Repo, row: &Value) -> Result<(), String> {
        let armed = text(row, "armed");
        if armed.is_empty() {
            return Ok(());
        }
        // Told a moment ago with no answer, it may take that yet.
        let mut again = armed == ASKED;
        for told in 0..4 {
            if told == 3 {
                std::thread::sleep(A_MOMENT);
            }
            let found = self.pulls_look(dir, repo, &[int(row, "number")], true)?;
            let p = found
                .get(&int(row, "number"))
                .ok_or("GitHub does not find it any more")?;
            if p.by_itself || p.queued {
                self.pull_merge_not(dir, repo, p)?;
                continue;
            }
            if std::mem::take(&mut again) {
                std::thread::sleep(A_MOMENT);
                continue;
            }
            self.pull_armed(row, "");
            // One merged a moment before is not held.
            if p.is == Is::Open {
                self.happened(
                    "workroom",
                    "task.pull_request_held",
                    &subject(int(row, "task_id")),
                    json!({"number": p.number, "repo": repo.words()}),
                );
            }
            return Ok(());
        }
        Err("GitHub still merges it by itself".into())
    }

    /// The task's agent works on it again (`why`: [`WROTE`] or [`MENDS`]): what was sent is not to go in by itself any
    /// more. GitHub is told so at once, also while Workroom waits to restart, as that begins nothing.
    pub(super) fn pull_hold(&self, task_id: i64, why: &'static str) {
        let held = self.db(|c| {
            db::exec(
                c,
                "UPDATE pull_requests SET rules = CASE armed WHEN '' THEN ?1 ELSE ?2 END, rules_why = ?3, rules_at = ?4, \
                   way = CASE WHEN way IN ('', 'queued') THEN ?5 ELSE way END \
                 WHERE task_id = ?6 AND rules = ?7 AND state = 'open'",
                params![HELD, STILL, why, now(), OFF_WAY, task_id, ON],
            )?;
            // On its way, it has no place of its own yet.
            db::exec(
                c,
                "UPDATE pull_requests SET rules = CASE armed WHEN '' THEN ?1 ELSE ?2 END, rules_why = ?3, rules_at = ?4 \
                 WHERE task_id = ?5 AND rules = ?6 AND state = 'sending'",
                params![HELD, STILL, why, now(), task_id, ON],
            )
        });
        let row = self
            .pull_row(task_id)
            .filter(|r| text(r, "rules_why") == why);
        let (Ok(_), Some(row)) = (held, row) else {
            return;
        };
        self.line_changed();
        let project_id = int(&row, "project_id");
        self.pull_look_now(project_id);
        let me = self.me.get().and_then(std::sync::Weak::upgrade);
        let Some(me) = me else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("pull-request-held".into())
            .spawn(move || {
                let project = me.row("projects", project_id).ok();
                let repo = |p: &Value| finish_pull::repo_of(&row, p);
                if let Some((repo, project)) = project.and_then(|p| Some((repo(&p)?, p))) {
                    if me.pull_holds(&project, &repo, &row) {
                        me.line_changed();
                    }
                }
            });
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
            // It would stop again at once: only what is in the task was read.
            if text(&row, "way") == ADDED_WAY {
                return Err(conflict(
                    "somebody added to it online, and you have not read that here. Bring it up to date, look at it, then \
                     finish it again",
                ));
            }
            let task = self.task(task_id)?;
            if pull_stands::stands(&row) == pull_stands::Stands::MovedOn
                || task.state != TaskState::Idle
            {
                return Err(conflict(
                    "this task went on since: finish it again, and what came since goes along",
                ));
            }
            match self.who_merges(task_id, &self.row("projects", task.project_id)?) {
                Merges::GitHub => {}
                Merges::Somebody(held) if held.is_empty() => {
                    return Err(conflict(
                        "in this project somebody merges finished work online now. Merge it there",
                    ));
                }
                Merges::Somebody(held) => {
                    return Err(conflict(format!(
                        "it changes {}, which a person merges in this project. Merge it there",
                        pull_files::some(&held)
                    )));
                }
            }
            // What failed in GitHub's line before this press is of an earlier time.
            let line = pull_stands::kept(&row)["line"] == true;
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE pull_requests SET rules = ?1, rules_why = '', way = '', rules_at = ?2, person_id = ?3, again = 0, \
                       failed = CASE WHEN ?5 THEN '' ELSE failed END WHERE task_id = ?4",
                    params![ON, now(), people::at_hand(), task_id, line],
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
    /// none while the checks of one that was brought up to date run, for two hours at most.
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
            let lately = now() - int(r, "rules_at") < CHECKS;
            if of(r).checks_run && of(r).head != text(r, "sent") && lately {
                seen.insert(text(r, "base"));
            }
        }
        for r in rows.iter().filter(on) {
            let p = of(r);
            let ready = is_brought_up(r) && !p.asks_review && !p.checks_run;
            if !ready || text(r, "armed") != text(r, "sent") || !seen.insert(text(r, "base")) {
                continue;
            }
            match self.pull_bring_up(Path::new(project.folder()), repo, &p) {
                Ok(()) => self.pull_armed(r, text(r, "sent")),
                // An answer, and it says no. Anything else is tried again with the next look.
                Err(why) if says_no(&why) => {
                    self.pull_rules_set(r, ON, &said_no(&why));
                    self.pull_says(int(r, "task_id"));
                    self.line_changed();
                }
                Err(_) => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "pull_rules_tests.rs"]
mod tests;
