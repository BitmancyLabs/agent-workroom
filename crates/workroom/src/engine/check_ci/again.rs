//! Area: Checks.
//!
//! Having the project's CI run once more what failed, and stopping what runs there: for a check here, and for the checks
//! of a pull request (`pull_failed.rs`, by way of `look.rs`).

use super::runs::{unfinished_runs, workflow_run, workflow_runs, Run, FAILED, WORKFLOW_RUNS_JQ};
use super::*;

/// How many times Workroom looks for the workflow runs of a commit whose check was stopped, a few seconds apart: those
/// of a commit pushed a moment ago may not be there yet.
const STOP_LOOKS: u32 = 4;

/// What the project's CI was asked to run once more: the workflow runs, and the check runs that had failed (which
/// are read no more) with their names.
pub(in crate::engine) struct Again {
    pub(super) runs: Vec<String>,
    pub(super) old: Vec<i64>,
    pub(super) failed: Vec<String>,
}

impl Again {
    /// As a row keeps it between two looks, and back.
    pub(in crate::engine) fn kept(&self) -> Value {
        json!({"runs": self.runs, "old": self.old, "failed": self.failed})
    }

    pub(in crate::engine) fn from_kept(kept: &Value) -> Option<Again> {
        let words = |key: &str| -> Option<Vec<String>> {
            let all = kept[key].as_array()?.iter();
            all.map(|w| w.as_str().map(str::to_string)).collect()
        };
        let old = kept["old"].as_array()?.iter().map(Value::as_i64);
        Some(Again {
            runs: words("runs")?,
            old: old.collect::<Option<_>>()?,
            failed: words("failed")?,
        })
    }

    /// Whether the second time is over: every run asked has ended at a later time than its first (`times`), and what had
    /// failed is among the commit's checks again.
    pub(super) fn over(&self, times: &[Option<(u32, bool)>], checks: &[Run]) -> bool {
        times
            .iter()
            .all(|t| t.is_some_and(|(n, over)| n > 1 && over))
            && self.failed.iter().all(|n| checks.iter().any(|r| &r.1 == n))
    }

    /// "1 check did not pass (flow)", for what failed the first time; without the names where they were taken out
    /// (`pull_follow::without_names`).
    pub(in crate::engine) fn first_time(&self) -> String {
        let checks = match self.failed.len() {
            1 => "1 check".to_string(),
            n => format!("{n} checks"),
        };
        if self.failed.iter().all(String::is_empty) {
            return format!("{checks} did not pass");
        }
        format!("{checks} did not pass ({})", self.failed.join(", "))
    }
}

/// What became of the checks that had not ended when one failed ([`Engine::ci_stop_rest`]): the names of those that
/// were stopped, the ids and names of those that were not, and how each ask to cancel ended that did not go through.
#[derive(Default)]
pub(super) struct Rest {
    stopped: Vec<String>,
    pub(super) goes_on: Vec<(i64, String)>,
    refused: Vec<String>,
}

impl Rest {
    /// The lines for the check's output; nothing when every check had ended. `why` the rest is not waited for, and what
    /// it did until then ("still ran").
    pub(super) fn words(&self, at: (&str, &str), (why, left): (&str, &str)) -> String {
        if self.stopped.is_empty() && self.goes_on.is_empty() {
            return String::new();
        }
        let mut said = format!("{why}, so Workroom did not wait for the rest");
        if !self.stopped.is_empty() {
            said.push_str(&format!(
                " and stopped what {left}: {}",
                self.stopped.join(", ")
            ));
        }
        said.push_str(".\n");
        if !self.goes_on.is_empty() {
            let names: Vec<&str> = self.goes_on.iter().map(|(_, n)| n.as_str()).collect();
            said.push_str(&format!(
                "Workroom could not stop {}. What was not stopped may go on in the project's CI, and Workroom does \
                 not read it.\n",
                names.join(", ")
            ));
            // Why not, where the ask said so: the permission in plain words, else the ask's own last line, without
            // the name of the command Workroom ran for it.
            let why = self
                .refused
                .iter()
                .find_map(|e| key_lacks(e, at))
                .or_else(|| {
                    let last = self
                        .refused
                        .first()?
                        .lines()
                        .rev()
                        .find(|l| !l.trim().is_empty())?;
                    let last = last.split_once("` ended with ").map_or(last, |(_, rest)| {
                        rest.split_once(": ").map_or("", |(_, said)| said)
                    });
                    let last = last.trim();
                    (!last.is_empty())
                        .then(|| format!("The ask to stop it ended so: {}", clip(last, 300)))
                });
            if let Some(why) = why {
                said.push_str(&format!("{why}\n"));
            }
        }
        said
    }
}

/// The sign-in that [`key_lacks`] speaks of.
const GHS_KEY: &str = "The key that gh uses on this computer";

/// Which permission gh's key lacks, in a sentence, when `said` (what gh printed as GitHub refused to start or stop a
/// run of `owner/repo`) shows a refusal for lack of it; None for any other refusal. GitHub also answers 403 past its
/// rate limit and for a run it cannot run again ("this workflow run ..."): no permission helps there.
pub(super) fn key_lacks(said: &str, (owner, repo): (&str, &str)) -> Option<String> {
    let lower = said.to_lowercase();
    let other = lower.contains("rate limit") || lower.contains("workflow run");
    (lower.contains("resource not accessible by") || (lower.contains("http 403") && !other)).then(|| {
        format!(
            "{GHS_KEY} may read the runs of {owner}/{repo} but may not start or stop them: \
             it needs the permission \"Actions: Read and write\" for {owner}/{repo}, set in the key's settings on GitHub."
        )
    })
}

impl Engine {
    /// Cancel one workflow run: what gh said when GitHub did not take it.
    pub(super) fn ci_cancel(
        &self,
        dir: &Path,
        (owner, repo): (&str, &str),
        id: &str,
    ) -> Result<String, String> {
        let path = format!("repos/{owner}/{repo}/actions/runs/{id}/cancel");
        let args = ["api", "-X", "POST", &path];
        self.ci_run(dir, "gh", &args, crate::ask::MAX_ANSWER)
    }

    /// Which time each of these workflow runs runs (1: the first) and whether it has ended; None where gh could not say.
    /// `gh`: the program that is asked, and the sign-in it uses in place of its own.
    pub(super) fn ci_times(
        &self,
        (dir, (gh, key)): (&Path, (&str, Option<&str>)),
        (owner, repo): (&str, &str),
        ids: &[String],
    ) -> Vec<Option<(u32, bool)>> {
        let time = |id: &String| {
            let path = format!("repos/{owner}/{repo}/actions/runs/{id}");
            let args = ["api", &path, "--jq", "[.run_attempt, .status] | @tsv"];
            let said = self.ci_run_with(dir, gh, &args, crate::ask::MAX_ANSWER, key);
            let said = said.ok()?;
            let (n, status) = said.trim().split_once('\t')?;
            Some((n.parse().ok()?, status == "completed"))
        };
        ids.iter().map(time).collect()
    }

    /// Ask GitHub to run once more what failed of a commit's checks, all of which have ended, and what waits on it.
    /// Why not, in a line for the check's output, when they were not all at their first time (`times`), a failed check
    /// is none of GitHub Actions or GitHub did not take the ask. How GitHub answered is kept for the project.
    pub(super) fn ci_ask_again(
        &self,
        project_id: i64,
        (dir, (gh, key)): (&Path, (&str, Option<&str>)),
        (owner, repo): (&str, &str),
        runs: &[Run],
        times: &[Option<(u32, bool)>],
    ) -> Result<Again, String> {
        // No third time, and none where GitHub cannot say which time this was.
        if !times.iter().all(|t| t.is_some_and(|(n, _)| n == 1)) {
            return Err(
                "Not run once more: it had been run once more already, or GitHub did not say whether it had.\n".into(),
            );
        }
        let failed: Vec<&Run> = runs
            .iter()
            .filter(|r| FAILED.contains(&r.3.as_str()))
            .collect();
        if let Some(other) = failed.iter().find(|r| workflow_run(r).is_none()) {
            return Err(format!(
                "Not run once more: {} is not a job of GitHub Actions, and only those can Workroom have run again.\n",
                other.1
            ));
        }
        let ids = workflow_runs(failed.iter().copied());
        for id in &ids {
            let path = format!("repos/{owner}/{repo}/actions/runs/{id}/rerun-failed-jobs");
            self.ci_run_with(
                dir,
                gh,
                &["api", "-X", "POST", &path],
                crate::ask::MAX_ANSWER,
                key,
            )
            .map_err(|e| {
                let mut lacks = key_lacks(&e, (owner, repo)).unwrap_or_default();
                if key.is_some() {
                    lacks = lacks.replacen(GHS_KEY, "The key that git uses for this repository", 1);
                }
                if !lacks.is_empty() {
                    self.ci_ask_went(project_id, key.is_some(), &lacks);
                    lacks.push('\n');
                }
                format!("Not run once more: GitHub did not take the ask. {e}\n{lacks}")
            })?;
        }
        self.ci_ask_went(project_id, key.is_some(), "");
        Ok(Again {
            runs: ids,
            old: failed.iter().map(|r| r.0).collect(),
            failed: failed.iter().map(|r| r.1.clone()).collect(),
        })
    }

    /// Keep how the project's last ask to run something once more went (`check_ci_refused`), for the sign-in that asked,
    /// gh's or `git`'s: refused, as it `lacks` a right, or taken (empty). The person is told of a sign-in's first refusal
    /// since it was taken. One that comes back after they turned the setting off is not kept.
    fn ci_ask_went(&self, project_id: i64, git: bool, lacks: &str) {
        let (at, who) = (now(), if git { "git" } else { "gh" });
        let sql = project_folder::set("check_ci_refused = ?1", 2);
        let was = "SELECT name, check_ci_again, check_ci_refused FROM project_rows WHERE id = ?1";
        // Read and written in one go: of two checks refused at once, one is the first.
        let kept = self.db(|c| {
            let Some(row) = db::one(c, was, params![project_id])? else {
                return Ok(None);
            };
            let said = row["check_ci_refused"].as_str().unwrap_or("");
            let mut all: serde_json::Map<String, Value> =
                serde_json::from_str(said).unwrap_or_default();
            let known = all.remove(who).is_some();
            if !lacks.is_empty() && row["check_ci_again"] == "once" {
                all.insert(who.into(), json!({"ts": at, "why": lacks}));
            } else if !lacks.is_empty() || !known {
                return Ok(None);
            }
            let said = match all.is_empty() {
                true => String::new(),
                false => Value::Object(all).to_string(),
            };
            db::exec(c, &sql, params![said, project_id])?;
            Ok(Some((known, row)))
        });
        let Ok(Some((known, row))) = kept else {
            return;
        };
        self.emit(0, 0, "state", json!({"project": project_id}));
        if !lacks.is_empty() && !known {
            let name = row["name"].as_str().unwrap_or("");
            let notice = notices::Notice {
                key: format!("{}{project_id}-{who}-{at}", placing::OF_PROJECT),
                kind: "failed",
                task_id: 0,
                room_id: 0,
                title: format!("{name}: GitHub refused to run what failed in CI once more"),
                body: lacks.to_string(),
            };
            self.tell_of_notice(self.put_notice(&notice, lacks), notice.kind);
        }
    }

    /// The check was stopped: cancel every workflow run of its commit that has not ended, those whose jobs have not all
    /// begun included, and say how that went. Checks of another CI, which gh cannot stop, go on unread.
    pub(super) fn ci_stop_all(
        &self,
        dir: &Path,
        (owner, repo): (&str, &str),
        commit: &str,
    ) -> String {
        let path = format!("repos/{owner}/{repo}/actions/runs?head_sha={commit}&per_page=100");
        let args = ["api", &path, "--jq", WORKFLOW_RUNS_JQ];
        let (mut answered, mut asked) = (false, false);
        let mut found: Vec<String> = Vec::new();
        let mut refused: Vec<String> = Vec::new();
        let mut lacks: Option<String> = None;
        for look in 0..STOP_LOOKS {
            if look > 0 {
                std::thread::sleep(Duration::from_secs(3));
            }
            let Ok(lines) = self.ci_run(dir, "gh", &args, crate::ask::MAX_ANSWER) else {
                continue;
            };
            answered = true;
            let runs: Vec<(&str, &str)> =
                lines.lines().filter_map(|l| l.split_once('\t')).collect();
            for (id, status) in &runs {
                let new = !found.iter().any(|f| f == id);
                if new && id.bytes().all(|b| b.is_ascii_digit()) {
                    found.push(id.to_string());
                    if *status == "completed" {
                        continue;
                    }
                    if let Err(e) = self.ci_cancel(dir, (owner, repo), id) {
                        refused.push(id.to_string());
                        lacks = lacks.or_else(|| key_lacks(&e, (owner, repo)));
                    }
                }
            }
            // The runs of one push do not all appear at once: one more look after the one that found some.
            if asked {
                break;
            }
            asked = !found.is_empty();
        }
        if !answered {
            "The check was stopped. Workroom could not ask GitHub for this commit's runs, so they may go on there. They are not read.\n".into()
        } else if found.is_empty() {
            "The check was stopped. Workroom found no run of this commit to stop in the project's CI: one that begins later goes on there and is not read.\n".into()
        } else if refused.is_empty() {
            "The check was stopped, and with it what still ran of this commit in the project's CI.\n".into()
        } else {
            format!(
                "The check was stopped. GitHub did not let Workroom stop {} of its runs, which go on there and are not read: {}.\n{}",
                refused.len(),
                refused.join(", "),
                lacks.map_or(String::new(), |l| l + "\n")
            )
        }
    }

    /// Stop the workflow runs of the commit that still run, once one of its checks failed: the CI's minutes and
    /// runners go to the next check. Says which of the checks that had not ended were stopped, and which were not:
    /// one whose run GitHub did not let it cancel (the key may not allow it; what gh said is kept), and one of
    /// another CI, which it has no way to stop. Those may go on, and their end is not read.
    pub(super) fn ci_stop_rest(
        &self,
        dir: &Path,
        (owner, repo): (&str, &str),
        runs: &[Run],
    ) -> Rest {
        let mut rest = Rest::default();
        let mut taken: Vec<String> = Vec::new();
        for id in unfinished_runs(runs) {
            match self.ci_cancel(dir, (owner, repo), &id) {
                Ok(_) => taken.push(id),
                Err(e) => rest.refused.push(e),
            }
        }
        for run in runs.iter().filter(|r| !r.2.ended()) {
            if workflow_run(run).is_some_and(|id| taken.iter().any(|t| t == id)) {
                rest.stopped.push(run.1.clone());
            } else {
                rest.goes_on.push((run.0, run.1.clone()));
            }
        }
        rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_that_may_not_start_or_stop_a_run_is_told_which_permission_it_lacks() {
        let at = ("acme", "widget");
        for said in [
            "`gh api` ended with 1: gh: Resource not accessible by personal access token (HTTP 403)",
            "`gh api` ended with 1: gh: Must have admin rights to Repository. (HTTP 403)",
        ] {
            let words = key_lacks(said, at).expect("a permission is lacking");
            assert!(
                words.contains("\"Actions: Read and write\" for acme/widget"),
                "{words}"
            );
            assert!(!words.contains('\n'), "{words}");
        }
        for said in [
            "`gh api` ended with 1: gh: Server Error (HTTP 502)",
            "`gh api` ended with 1: gh: Cannot cancel a workflow run that is completed. (HTTP 409)",
            "`gh api` ended with 1: gh: API rate limit exceeded for user ID 1. (HTTP 403)",
            "`gh api` ended with 1: gh: Unable to retry this workflow run because it was created over a month ago (HTTP 403)",
        ] {
            assert_eq!(key_lacks(said, at), None, "{said}");
        }
    }

    /// The project keeps that GitHub refused to run something once more for a right a key lacks, and only that, until
    /// GitHub takes an ask with that key or the person turns the setting off; they are told once for each key until it
    /// has worked again.
    #[test]
    fn a_refusal_for_a_right_the_key_lacks_is_kept_until_an_ask_is_taken() {
        let p = finish_line::tests::place("ci-again-refused", false);
        p.set(
            &project_folder::set("check_ci = 'github', check_ci_again = 'once'", 1),
            p.project,
        );
        let gh = p.dir.join("gh");
        std::os::unix::fs::symlink("/bin/sh", &gh).unwrap();
        // `gh api ...` runs the file `api` of the folder it is called in.
        let page = "https://github.com/acme/widget/actions/runs/77/job/1".to_string();
        let ended = super::super::runs::Stage::Ended;
        let run = (1, "page".into(), ended, "failure".into(), page, (0, 0, 0));
        // What the project keeps; null for nothing.
        let refused = || -> Value {
            let row = p.e.row("projects", p.project).unwrap();
            serde_json::from_str(row["check_ci_refused"].as_str().unwrap()).unwrap_or_default()
        };
        let ask = |answer: &str, key: Option<&str>| {
            std::fs::write(p.dir.join("api"), answer).unwrap();
            let gh = (&*p.dir, (gh.to_str().unwrap(), key));
            let (runs, times) = ([run.clone()], [Some((1, true))]);
            let asked =
                p.e.ci_ask_again(p.project, gh, ("acme", "widget"), &runs, &times);
            (asked.is_ok(), refused(), p.notices("project-"))
        };
        let lacks = "echo 'gh: Resource not accessible by integration (HTTP 403)' >&2; exit 1";
        for other in [
            "echo 'gh: API rate limit exceeded (HTTP 403)' >&2; exit 1",
            "echo 'error connecting to api.github.com' >&2; exit 1",
        ] {
            assert_eq!(ask(other, None), (false, Value::Null, 0));
        }
        let (taken, kept, told) = ask(lacks, None);
        let said = &kept["gh"];
        assert!(!taken && now() - said["ts"].as_i64().unwrap() < 60);
        assert!(said["why"].as_str().unwrap().starts_with(GHS_KEY));
        assert_eq!(told, 1);
        let notice = p.e.notices_view(None).unwrap()["notices"][0].clone();
        assert_eq!(notice["open"], format!("project/{}", p.project));
        assert_eq!(notice["body"], said["why"]);
        // Another failure leaves the words, and so does an ask that is taken with git's key; no second notice.
        assert_eq!(ask("exit 1", None), (false, kept.clone(), 1));
        assert_eq!(ask("", Some("k")), (true, kept, 1));
        assert_eq!(ask(lacks, None).2, 1);
        // Git's key has words and a notice of its own, and stays when an ask with gh's is taken.
        let (_, kept, told) = ask(lacks, Some("k"));
        let gits = kept["git"].clone();
        let why = gits["why"].as_str().unwrap();
        assert!(why.starts_with("The key that git uses") && kept["gh"]["why"].is_string());
        assert_eq!(told, 2);
        assert_eq!(ask("", None), (true, json!({"git": gits}), 2));
        // It worked in between: told anew (a notice's key has the second in it, so the earlier ones get others).
        p.set("UPDATE notices SET key = key || '-old' WHERE id > ?1", 0);
        assert_eq!(ask(lacks, None).2, 3);
        let turn = |on: bool| {
            let project = p.e.row("projects", p.project).unwrap();
            let extras = Engine::check_extras(&json!({"ci_again": on})).unwrap();
            p.e.set_check_extras(&project, extras).unwrap();
            refused()
        };
        let known = json!({"gh": {}, "git": {}});
        assert_eq!(turn(false), known);
        // One that comes back now is not kept, and turned on again it is told no second time: it never worked.
        assert_eq!(ask(lacks, None), (false, known, 3));
        turn(true);
        ask(lacks, None);
        let (_, kept, told) = ask(lacks, Some("k"));
        assert!(kept["gh"]["why"].is_string() && kept["git"]["why"].is_string());
        assert_eq!(told, 3);
        assert_eq!(ask("", Some("k")).1["git"], Value::Null);
        assert_eq!(ask("", None), (true, Value::Null, 3));
    }

    /// "Stopped" is said only of a check whose run took the cancel: one that GitHub refused, and one of another CI,
    /// may go on, and the output says so, with the permission the key lacks or else GitHub's own last line.
    #[test]
    fn the_rest_is_called_stopped_only_where_it_was() {
        let (at, failed) = (("acme", "widget"), ("A check failed", "still ran"));
        let all = Rest {
            stopped: vec!["page".into(), "flow".into()],
            ..Rest::default()
        };
        assert_eq!(
            all.words(at, failed),
            "A check failed, so Workroom did not wait for the rest and stopped what still ran: page, flow.\n"
        );
        assert_eq!(Rest::default().words(at, failed), "");
        let other_ci = Rest {
            goes_on: vec![(7, "deploy preview".into())],
            ..Rest::default()
        };
        assert_eq!(
            other_ci.words(at, failed),
            "A check failed, so Workroom did not wait for the rest.\nWorkroom could not stop deploy preview. What was \
             not stopped may go on in the project's CI, and Workroom does not read it.\n"
        );
        let mixed = Rest {
            stopped: vec!["flow".into()],
            goes_on: vec![(8, "page".into())],
            refused: vec![
                "`gh api` ended with 1: gh: Resource not accessible by personal access token (HTTP 403)".into(),
            ],
        };
        let words = mixed.words(at, failed);
        assert!(
            words.starts_with("A check failed, so Workroom did not wait for the rest and stopped what still ran: flow.\nWorkroom could not stop page. What was not stopped may go on ")
                && words.ends_with("set in the key's settings on GitHub.\n")
                && words.matches("Actions: Read and write").count() == 1,
            "{words}"
        );
        let late = Rest {
            goes_on: vec![(8, "page".into())],
            refused: vec!["`gh api` ended with 1: gh: Cannot cancel a workflow run that is completed. (HTTP 409)\n".into()],
            ..Rest::default()
        };
        let silent = Rest {
            goes_on: vec![(8, "page".into())],
            refused: vec!["`gh api` ended with 1: ".into()],
            ..Rest::default()
        };
        assert!(
            silent.words(at, failed).ends_with("does not read it.\n"),
            "{}",
            silent.words(at, failed)
        );
        let words = late.words(at, failed);
        assert!(
            words.ends_with("\nThe ask to stop it ended so: gh: Cannot cancel a workflow run that is completed. (HTTP 409)\n")
                && !words.contains("Actions: Read and write"),
            "{words}"
        );
    }
}
