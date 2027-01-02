//! Area: Checks.
//!
//! One look at the checks of a commit that a pull request has, for `pull_failed.rs`.

use super::again::Again;
use super::runs::{cancelled_words, failed_apart, not_again, runs_of, verdict, RUNS_JQ};
use super::runs::{workflow_run, workflow_runs, Run, FAILED};
use super::words::kept_of;
use super::*;

/// How the checks of a commit stand that is in a pull request ([`Engine::ci_look`]).
pub(in crate::engine) enum CiStands {
    /// Not all that was started for it has ended.
    Runs,
    /// These failed, by the names the person knows them by; the jobs' own lines; and, for the person, why GitHub was not
    /// asked to run them once more, where their lines did not say so.
    Failed(String, String, String),
    /// These failed, and GitHub was asked to run them once more.
    Again(Again),
    /// In GitHub's line for merging: these failed, and no line of them names a file the work changes; their lines; and any
    /// jobs of GitHub's own that were cancelled when time was up and nothing failed. Names and lines are empty where the
    /// line's time was up and no job had failed.
    Unnamed(String, String, Option<String>),
    /// All passed, the second time.
    Passed,
    /// All has ended, and nothing failed but for jobs that were cancelled there: which, for the person.
    Cancelled(String),
    /// All has ended, and no job of GitHub's own failed by itself: another service said so.
    NoJob,
}

/// Which time of a commit's checks [`Engine::ci_look`] reads.
#[derive(Clone, Copy)]
pub(in crate::engine) enum CiTime<'a> {
    /// The only one: nothing is run once more.
    Only,
    /// The first: what fails is run once more, unless its lines name one of these files, for the project of this number.
    First(&'a [String], i64),
    /// The second, of what this was asked for.
    Second(&'a Again),
    /// One in GitHub's line for merging, which is over there: nothing is run once more, and it is only asked whether what
    /// failed names one of these files, where they are known. `true`: the line's time was up, so what still runs is not
    /// waited for.
    Line(Option<&'a [String]>, bool),
}

impl Engine {
    /// How the checks stand of a commit that a pull request has, asked once. The jobs of GitHub's own Actions are
    /// judged and read as those of a check here, and run once more by the same rule, where `time` lets them; what another
    /// service says of the commit only has to have ended. An error: something could not be read.
    pub(in crate::engine) fn ci_look(
        &self,
        (dir, gh): (&Path, (&str, Option<&str>)),
        (owner, repo): (&str, &str),
        commit: &str,
        time: CiTime,
    ) -> Result<CiStands, String> {
        let ask = |what: String, jq: &str| {
            let path = format!("repos/{owner}/{repo}/{what}per_page=100");
            let args = ["api", "--paginate", &path, "--jq", jq];
            self.ci_run_with(dir, gh.0, &args, crate::ask::MAX_ANSWER, gh.1)
        };
        // Before the list, which may be behind them.
        let second = match time {
            CiTime::Second(a) => Some((a, self.ci_times((dir, gh), (owner, repo), &a.runs))),
            _ => None,
        };
        let mut runs = runs_of(&ask(format!("commits/{commit}/check-runs?"), RUNS_JQ)?)
            .ok_or("GitHub's answer about the checks could not be read")?;
        if let Some((a, times)) = &second {
            runs.retain(|r| !a.old.contains(&r.0));
            if !a.over(times, &runs) {
                return Ok(CiStands::Runs);
            }
        }
        // A run that waits for a machine, or for an earlier job, has no check yet.
        let made = ask(
            format!("actions/runs?head_sha={commit}&"),
            ".workflow_runs[] | .status",
        )?;
        let others = ask(format!("commits/{commit}/status?"), ".statuses[] | .state")?;
        let late = matches!(time, CiTime::Line(_, true));
        let goes_on = runs.iter().any(|r| !r.2.ended())
            || made.lines().any(|l| l.trim() != "completed")
            || others.lines().any(|l| l.trim() == "pending");
        if goes_on && !late {
            return Ok(CiStands::Runs);
        }
        let not_well = |l: &str| ["failure", "error"].contains(&l.trim());
        let elsewhere = others.lines().any(not_well);
        let jobs: Vec<Run> = runs
            .iter()
            .filter(|r| workflow_run(r).is_some())
            .cloned()
            .collect();
        let own = failed_apart(&jobs).0;
        if own.is_empty() {
            if second.is_some() && !elsewhere && verdict(&runs).0 == "passed" {
                return Ok(CiStands::Passed);
            }
            // Another service can say so in a check of its own too.
            let theirs = |r: &Run| workflow_run(r).is_none() && FAILED.contains(&r.3.as_str());
            let cancelled = cancelled_words(&runs, &jobs).filter(|_| !elsewhere);
            if late && !elsewhere && !runs.iter().any(theirs) {
                return Ok(CiStands::Unnamed(String::new(), String::new(), cancelled));
            }
            return Ok(cancelled.map_or(CiStands::NoJob, CiStands::Cancelled));
        }
        // Another service's failure would stay, and one of whose lines nothing is read may be the change's.
        let (files, project_id) = match time {
            CiTime::First(files, id) if !elsewhere && own.len() <= 6 => (Some(files), id),
            CiTime::Line(files, _) if !elsewhere && own.len() <= 6 => (files, 0),
            _ => (None, 0),
        };
        let names: Vec<&str> = own.iter().map(|r| r.1.as_str()).collect();
        let names = clip(&names.join(", "), 200);
        let mut again = files.is_some();
        let mut said = String::new();
        for (n, run) in own.iter().take(6).enumerate() {
            // Its name is what somebody called it, and no agent is told that.
            let mut run = (*run).clone();
            let name = std::mem::replace(&mut run.1, format!("failed job {}", n + 1));
            let (line, words) = self.ci_failed_words((dir, gh), (owner, repo), &run);
            let words = words.ok_or(format!("what {name} wrote could not be read"))?;
            again = again && files.is_some_and(|f| not_again(&name, Some(&words), f).is_none());
            said.push_str(&format!("{line}{words}\n"));
        }
        let said = kept_of(&redact(&said));
        let mut why_not = String::new();
        if again && matches!(time, CiTime::Line(..)) {
            return Ok(CiStands::Unnamed(names, said, None));
        }
        if again {
            let ids = workflow_runs(jobs.iter());
            let times = self.ci_times((dir, gh), (owner, repo), &ids);
            match self.ci_ask_again(project_id, (dir, gh), (owner, repo), &runs, &times) {
                Ok(a) => return Ok(CiStands::Again(a)),
                Err(e) => why_not = e.trim().into(),
            }
            // A refusal in several lines says in the last what the person can do.
            if let Some((_, last)) = why_not.rsplit_once('\n') {
                why_not = format!("Not run once more: GitHub did not take the ask. {last}");
            }
        }
        Ok(CiStands::Failed(names, said, why_not))
    }
}
