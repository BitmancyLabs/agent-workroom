//! A project's check in its own CI, when the person asks for it (`check_ci`): instead of running the check on this
//! machine, Workroom pushes the commit to be checked to a branch of the project's GitHub remote and reads how the
//! remote's checks ended. For a project whose CI is quicker than this machine (runners side by side), or that tests
//! what this machine cannot.
//!
//! - **Pushed as the person, never as the agent.** The commit pushed has the task commit's files and the person's own
//!   git identity (`git commit-tree`, as Finish's merge is theirs), on the remote's base (never the local one, whose
//!   commits not on the remote would go along), on the branch `workroom-check/tN`, made new for each check
//!   and deleted once it is read. One left there by a check that Workroom's end cut off is read on when it holds the
//!   same files on the same base (its runs went on), and deleted first when not. It is never written over: a
//!   person's push check may refuse that for any branch. The push runs in the project folder with the person's sign-in
//!   and their own git hooks: a pre-push check (a leak gate) still refuses what it refuses. Nothing asks a question.
//! - **Outside the sandbox.** In CI the agent's code runs with the network and with whatever the CI gives a push to
//!   the branch, which is why the setting's words say to give it no secret. A commit that changes `.github/` (the
//!   workflows that decide what a run is given) is never pushed: the check ends with an error that says so.
//! - **Read with gh**, from the repository the push went to (its owner and name read from the remote's address, so a
//!   fork's checks are read from the fork). The commit's check runs, waited for until every one has ended and every
//!   check suite with runs is complete (a job waiting on another has no run yet), for [`Engine::command_time`] at most; a failed
//!   one's log, when it is a GitHub Actions job, for the lines that say a failure, with a few
//!   around the first of them, and the end of the step that failed ([`log_words`]).
//! - **The same result as a local check.** It is kept, shown, recorded and sent back to the agent as any check is.
//!   What the agent's code cannot have caused (a cancelled run, one waiting for approval, a run the CI could not
//!   start, the wait running out) ends with an error, which goes to the person, not back to the agent. A short run
//!   that began only when a cancelled run and all else of the same run of the workflow was over, and then failed, is
//!   taken for the cancelled one's echo (many projects have one job that only reports whether all the others
//!   passed), and does not make the check a failed one ([`failed_apart`]).
//! - **Once more, when the project says so** (`check_ci_again`, off unless the person turns it on). A failed check
//!   whose lines name no file the commit changes is not the check's failure yet: when the commit's other checks have
//!   ended, GitHub is asked once to run what failed again, and the second time decides. A check that passes then says
//!   that it did, and what failed the first time. GitHub counts the times a workflow run has run, so a reading that
//!   begins after the ask (Workroom restarted meanwhile) waits for that run and asks no second time. A check that fails
//!   on the task's pull request has its second time by the same rule ([`Engine::ci_look`], asked by `pull_failed.rs`).
//! - **It can be stopped** as a local check can, by the person or by the step it runs in: the workflow runs of the
//!   commit are cancelled, and the branch goes. So the next check of the task does not wait for one nobody needs.
//!
//! The person's CI must run on pushes to `workroom-check/*` branches; when no check starts within [`CI_START`] and
//! GitHub has made no run of the commit either, the check could not run, and says so. A run that GitHub has made and
//! not begun (its machines are all taken, or an earlier run of the branch goes first) has no check yet: that is
//! waited for, [`Engine::command_time`] at most, the task says so, and [`Engine::command_time`] for the run itself counts from when its first
//! check is there. A wait in GitHub's line that runs out ends with an error, and GitHub is asked to cancel the run.
//! Two more ends are errors of their own, and cancel nothing: a run that ended without a check (cancelled before it
//! began), and a question about the commit's runs that GitHub does not answer [`GH_TRIES`] times in a row (a run
//! that waits then stays in GitHub's line). GitHub (github.com) only.

use super::check::{tail, CheckEnd};
use super::*;
use std::collections::BTreeSet;

/// The branch a task's commit is pushed to for its check, before the task's name (`workroom-check/t7`).
pub(super) const CI_BRANCH: &str = "workroom-check/";
/// How long a commit may have no check run before Workroom asks which runs GitHub has made of it: with none, the CI
/// does not run on the branch.
const CI_START: Duration = Duration::from_secs(4 * 60);
/// How long a push or one gh call may take.
const CI_CALL: Duration = Duration::from_secs(300);
/// How the words of a check whose CI never started begin.
const NO_START: &str = "no check of the project's CI started on the pushed commit";
/// How many times in a row gh may fail to answer before the check gives up (GitHub refuses a call now and then).
const GH_TRIES: u32 = 4;
/// The ends of a check run that the code it ran can have caused: sent back to the agent.
const FAILED: [&str; 2] = ["failure", "timed_out"];
/// The ends of a check run that are not a pass and that the code did not cause: the check ends with an error.
const NOT_RUN: [&str; 4] = ["cancelled", "action_required", "startup_failure", "stale"];
/// The one of them that a job of a workflow can end with, and so the one a job that reports on the others can echo.
const CANCELLED: &str = "cancelled";
/// The ends of a check run that say nothing was checked.
const NOTHING: [&str; 2] = ["skipped", "neutral"];
/// The longest a failed run lasts that can be the echo of one that did not run to its end ([`verdict`]): a job that
/// only reports on the others takes seconds, one that builds or tests takes longer.
const ECHO_SECS: i64 = 120;
/// The lines kept up to the end of a failed job's step, or of its log.
const LOG_LINES: usize = 25;
/// What stands above a job's lines that said a failure, and above its last lines.
const SAID: &str = "Lines that said something failed:";
const STEP_END: &str = "The last lines up to the end of the step that failed:";
const LOG_END: &str = "Its last lines:";
/// The lines kept before and after a line that said a failure, and the most bytes kept of each.
const LINES_BEFORE: usize = 8;
const LINES_AFTER: usize = 5;
const MAX_AROUND: usize = 200;
/// The most kept of what a failed check in CI said, and of each job after the first where all of it is longer.
const MAX_SAID: usize = 30 * 1024;
const LATER_JOB: usize = 1500;
/// The most of a failed job's log read: a long log's failures are often at its end.
const MAX_LOG: u64 = 32 << 20;
/// gh's answers about a commit's check runs and suites, a line each (its `--jq`).
const RUNS_JQ: &str = r#".check_runs[] | [.id, .name, .status, (.conclusion // ""), (.html_url // ""), ((.started_at // "") | (fromdateiso8601? // 0)), ((.completed_at // "") | (fromdateiso8601? // 0)), (.check_suite.id // 0)] | @tsv"#;
/// gh's answer about a commit's workflow runs, a line each: the run's number and how far it is. Only those of a branch
/// that Workroom pushed ([`CI_BRANCH`]).
const WORKFLOW_RUNS_JQ: &str = r#".workflow_runs[] | select((.head_branch // "") | startswith("workroom-check/")) | [.id, .status] | @tsv"#;
/// How many times Workroom looks for the workflow runs of a commit whose check was stopped, a few seconds apart: those
/// of a commit pushed a moment ago may not be there yet.
const STOP_LOOKS: u32 = 4;
const SUITES_JQ: &str = r#".check_suites[] | select(.latest_check_runs_count > 0) | .status"#;

/// What a check in the project's CI tells whoever runs it, as it learns it.
pub(super) enum CiTold {
    /// The commit is on the remote: pushed by this check (None), or left there by an earlier check, whose runs this
    /// one reads on. Then: when that check made the commit, in seconds since 1970 (0 where git does not say).
    ReadsOn(Option<i64>),
    /// When the CI's verdict was there, in seconds since 1970: the end of the last of the commit's runs where every
    /// one of them has ended, or of the last failed one where a failure decided while others still ran.
    RunsEnded(i64),
    /// GitHub has made the commit's workflow run and has not begun it: it waits there for a free machine, or behind
    /// an earlier run of the same branch. Told once, when the time for a start ([`CI_START`]) is over.
    NotBegun,
    /// What the check does from now on, until its run is found; "" once one of these is over.
    Stretch(&'static str),
    /// The stretch told last has lasted long enough to be shown ([`SHOWN_AFTER`]). Can be told more than once.
    Lasts,
}

/// How the checks of a commit stand that is in a pull request ([`Engine::ci_look`]).
pub(super) enum CiStands {
    /// Not all that was started for it has ended.
    Runs,
    /// These failed, by the names the person knows them by; the jobs' own lines; and, for the person, why GitHub was not
    /// asked to run them once more, where their lines did not say so.
    Failed(String, String, String),
    /// These failed, and GitHub was asked to run them once more.
    Again(Again),
    /// All passed, the second time.
    Passed,
    /// All has ended, and nothing failed but for jobs that were cancelled there: which, for the person.
    Cancelled(String),
    /// All has ended, and no job of GitHub's own failed by itself: another service said so.
    NoJob,
}

/// Which time of a commit's checks [`Engine::ci_look`] reads.
#[derive(Clone, Copy)]
pub(super) enum CiTime<'a> {
    /// The only one: nothing is run once more.
    Only,
    /// The first: what fails is run once more, unless its lines name one of these files, for the project of this number.
    First(&'a [String], i64),
    /// The second, of what this was asked for.
    Second(&'a Again),
}

/// What a check does until its run is found, as a person reads it.
const GETS: &str = "getting the newest of the project's copy online";
const ASKS: &str = "asking the project's copy online what is there";
const CLEARS: &str = "taking away what an earlier check left online";
const SENDS: &str = "sending the work online (your push hooks run first)";
const WAITS: &str = "the work is sent; waiting for a run to begin";
/// Since when one of them goes; None once it is over.
type Since = std::cell::Cell<Option<std::time::Instant>>;
/// How long one of them lasts before the task shows it: most are over sooner, and would only flicker by.
const SHOWN_AFTER: Duration = Duration::from_secs(5);

/// A stretch and how long it took, for the check's notes.
fn took(time: Duration, stretch: &str) -> String {
    format!("{} s: {stretch}", time.as_secs())
}

/// `usual`, or the shorter time that a test says.
fn time_of(said: Option<String>, usual: Duration) -> Duration {
    crate::test_hooks::number(said).map_or(usual, Duration::from_millis)
}

/// Does `work`, and tells when it has lasted long enough to be shown: from this thread, and never once it is over.
fn lasting<T: Send>(told: &dyn Fn(CiTold), work: impl FnOnce() -> T + Send) -> T {
    let shown = time_of(test_hook!("WORKROOM_TEST_CI_SHOWN_MS"), SHOWN_AFTER);
    std::thread::scope(|s| {
        let (over, ended) = std::sync::mpsc::channel();
        s.spawn(move || over.send(work()));
        ended.recv_timeout(shown).unwrap_or_else(|_| {
            told(CiTold::Lasts);
            ended.recv().expect("the work ends with an answer")
        })
    })
}

/// Why a check could not run when every run of its commit ended and none left a check.
const ENDED_BARE: &str = "the project's CI ended the commit's run without a check: the run was cancelled before it began (a newer run of the same branch can do that, or a person), or it could not start";

/// What a check's output says when GitHub has made the commit's run and has not begun it.
const NOT_BEGUN: &str = "[Workroom] GitHub has this commit's run and has not begun it: it waits there for a free machine, or behind an earlier run of the same branch. Workroom waits with it.\n";

/// The workflow runs in gh's lines ([`WORKFLOW_RUNS_JQ`]: a number and how far the run is): each one's number, and
/// whether it has ended.
fn runs_made(lines: &str) -> Vec<(String, bool)> {
    lines
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .filter(|(id, _)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
        .map(|(id, status)| (id.to_string(), status == "completed"))
        .collect()
}

/// A wait in whole minutes, as words.
fn minutes(wait: Duration) -> String {
    match wait.as_secs() / 60 {
        1 => "1 minute".into(),
        n => format!("{n} minutes"),
    }
}

/// Does the project run its check in its CI?
pub(super) fn in_ci(project: &Value) -> bool {
    project["check_ci"].as_str() == Some("github")
}

/// Does the project have its CI run what failed once more, before the check counts as failed? Off unless it says so.
pub(super) fn again_once(project: &Value) -> bool {
    in_ci(project) && project["check_ci_again"].as_str() == Some("once")
}

/// A GitHub repository's owner and name from a remote's address (`https://github.com/o/r.git`, or an ssh one, scp-like
/// or `ssh://`); None for any other host, or a name gh could take for something else.
pub(super) fn github_repo(url: &str) -> Option<(String, String)> {
    let (host, owner, repo) = hosted_repo(url)?;
    let host = host.split(':').next()?;
    host.eq_ignore_ascii_case("github.com")
        .then_some((owner, repo))
}

/// The host (with a port that is written), owner and name in a remote's address, whoever hosts it.
pub(super) fn hosted_repo(url: &str) -> Option<(String, String, String)> {
    let (host, path) = if let Some(i) = url.find("://") {
        let rest = &url[i + 3..];
        let end = rest.find('/')?;
        // Git ends the host at the first of these too: what stands behind it, an `@github.com` say, is no host to it.
        if rest[..end].contains(['?', '#', '\\']) {
            return None;
        }
        (rest[..end].rsplit('@').next()?, &rest[end + 1..])
    } else {
        let (who, path) = url.split_once(':')?;
        (who.rsplit('@').next()?, path)
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, repo) = path.split_once('/')?;
    let fine = |n: &str| {
        !n.is_empty()
            && !n.starts_with(['-', '.'])
            && n.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    };
    (fine(owner) && fine(repo)).then(|| (host.to_string(), owner.to_string(), repo.to_string()))
}

/// Why the push of the commit to check did not go, in one plain line: GitHub's own refusal of access, or the person's
/// own pre-push check, in plain words; else git's last line. What was said in full is the check's output (Details).
pub(super) fn push_refused_words(said: &str, remote: &str) -> String {
    if let Some(plain) = super::push_refused::explain(said, "run the check again") {
        // A reason is a clause: whoever shows it ends the sentence.
        return format!(
            "the work could not be sent to {remote} for the check: {}",
            plain.trim_end_matches('.')
        );
    }
    if let Some(plain) = super::push_refused::hook_words(said) {
        return plain;
    }
    let last = said
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .rev()
        .find(|l| {
            !l.starts_with("error: failed to push")
                && !l.starts_with("To ")
                && !l.starts_with("hint:")
        })
        .map(|l| clip(l, 160))
        .unwrap_or_default();
    format!("the work could not be sent to {remote} for the check ({last}). What git said is under Details")
}

/// A line of a GitHub Actions log without the time at its start (`2026-12-21T00:20:21.0252745Z `).
fn without_time(line: &str) -> &str {
    match line.split_once(' ') {
        Some((t, rest)) if t.len() >= 20 && t.ends_with('Z') && t.as_bytes()[4] == b'-' => rest,
        _ => line,
    }
}

/// What a failed job's log says: its lines that said a failure, the first of them with a few lines around (at most half
/// as many lines more), then the last lines up to the end of the step that failed, not the clean-up after it. A log
/// that does not say where a failed step ended gives its own last lines.
pub(super) fn log_words(log: &str) -> String {
    let lines: Vec<&str> = log.lines().map(without_time).collect();
    let said: Vec<usize> = (0..lines.len())
        .filter(|&i| check_fix::says_failure(lines[i]))
        .take(check_fix::MAX_SEEN)
        .collect();
    let step_end = lines
        .iter()
        .rposition(|l| l.starts_with("##[error]Process completed with exit code "));
    let (heading, end) = match step_end {
        Some(i) => (STEP_END, i + 1),
        None => (LOG_END, lines.len()),
    };
    let from = end.saturating_sub(LOG_LINES);
    let most = said.len() + (said.len() + end - from) / 2;
    let mut shown: BTreeSet<usize> = said.iter().copied().collect();
    for &at in &said {
        let before = at.saturating_sub(LINES_BEFORE)..at;
        for i in before.rev().chain(at + 1..=at + LINES_AFTER) {
            if i < from && shown.len() < most {
                shown.insert(i);
            }
        }
    }
    let mut out = String::new();
    if !shown.is_empty() {
        out.push_str(SAID);
        out.push('\n');
    }
    for i in shown {
        if said.contains(&i) {
            out.push_str(lines[i]);
        } else {
            // Secrets are hidden first: one that the cut went through would not be known as one.
            out.push_str(&clip(&redact(lines[i]), MAX_AROUND));
        }
        out.push('\n');
    }
    out.push_str(&format!("{heading}\n{}", lines[from..end].join("\n")));
    out
}

/// Whether a line of a check's output stands above what one of its failed jobs said.
fn is_job(line: &str) -> bool {
    let ends = FAILED.map(|end| format!(": {end} http"));
    line.starts_with("== ") && ends.iter().any(|end| line.contains(end))
}

/// Whether a line stands above lines of a job's log.
fn is_log(line: &str) -> bool {
    [SAID, STEP_END, LOG_END].contains(&line)
}

/// What is kept of a check's output that holds failed jobs' logs. Too long, it loses the middle of the later jobs' words,
/// from the last one on, and only then of the first one's: that is what an agent is sent ([`first_job`]).
fn kept_of(output: &str) -> String {
    let mut parts = vec![String::new()];
    for line in output.split_inclusive('\n') {
        if is_job(line) {
            parts.push(String::new());
        }
        parts.last_mut().expect("never empty").push_str(line);
    }
    let first = parts
        .iter()
        .position(|part| part.lines().any(is_log))
        .unwrap_or(0);
    let mut over = output.len().saturating_sub(MAX_SAID);
    for (n, part) in parts.iter_mut().enumerate().skip(first).rev() {
        let least = if n > first { LATER_JOB } else { MAX_SAID / 2 };
        if over > 0 && part.len() > least {
            let was = part.len();
            // Some room for the words that stand where the middle was.
            *part = clip_ends(part, least.max(was.saturating_sub(over + 100)));
            over = over.saturating_sub(was.saturating_sub(part.len()));
        }
    }
    tail(&parts.concat(), MAX_SAID)
}

/// What an agent is sent of a check's output that holds failed jobs' logs: the first one's words alone, so that those
/// of the others cannot push its error out. None where it holds no log.
pub(super) fn first_job(output: &str) -> Option<String> {
    let lines: Vec<&str> = output.trim_end().lines().collect();
    let words = lines.iter().position(|l| is_log(l))?;
    let end = lines[words..]
        .iter()
        .position(|l| is_job(l))
        .map_or(lines.len(), |n| words + n);
    // From the job's own heading, the line above.
    let mut told = lines[words.saturating_sub(1)..end].join("\n");
    if end < lines.len() {
        told.push_str("\n(What the other failed jobs said is left out here.)");
    }
    Some(told)
}

/// One check of a commit: its id, name, whether it ended, how, its page, and when it began, when it ended and which
/// suite (one run of one workflow) it belongs to (0: not known).
type Run = (i64, String, bool, String, String, (i64, i64, i64));

/// The checks of a commit, from gh's lines ([`RUNS_JQ`]), in the order they ended; None when a line is not one. GitHub
/// gives the newest first: often a job that waits for the others and only says that one of them failed.
fn runs_of(lines: &str) -> Option<Vec<Run>> {
    let mut runs: Vec<Run> = lines
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let [id, name, status, conclusion, page, began, ended, suite] = f[..] else {
                return None;
            };
            Some((
                id.parse().ok()?,
                name.replace("\\t", " ").replace("\\n", " "),
                status == "completed",
                conclusion.to_string(),
                page.to_string(),
                (
                    began.parse().ok()?,
                    ended.parse().ok()?,
                    suite.parse().ok()?,
                ),
            ))
        })
        .collect::<Option<_>>()?;
    // One that goes on, or does not say when it ended, comes last.
    runs.sort_by_key(|r| match r.5 .1 {
        0 => i64::MAX,
        ended => ended,
    });
    Some(runs)
}

/// The failed runs of a commit, apart: those that failed by themselves, and the echoes. A job that only reports
/// whether all the others passed fails when one of them was cancelled. It belongs to the same suite (one run of one
/// workflow), began only when the cancelled one and everything else of the suite that ran was over, and took no time.
/// Such a failure is taken to say nothing of the commit's code: taken, because a job that really tests and fails that
/// fast as the last of its suite looks the same, so the person is shown it.
fn failed_apart(runs: &[Run]) -> (Vec<&Run>, Vec<&Run>) {
    let failed = |r: &Run| FAILED.contains(&r.3.as_str());
    let echo = |r: &&Run| {
        let (began, ended, suite) = r.5;
        let short = began > 0 && ended >= began && ended - began <= ECHO_SECS;
        // What else of its suite ran: a skipped one did not, and another failed one may be a report like it.
        let mut others = runs
            .iter()
            .filter(|o| o.5 .2 == suite && !failed(o) && !NOTHING.contains(&o.3.as_str()));
        let cancelled = others.clone().any(|o| o.3 == CANCELLED);
        let over = others.all(|o| o.2 && o.5 .1 > 0 && o.5 .1 <= began);
        short && suite > 0 && cancelled && over
    };
    let (echoes, own): (Vec<&Run>, Vec<&Run>) = runs.iter().filter(|r| failed(r)).partition(echo);
    (own, echoes)
}

/// How long a run took, in words a reader takes in at once: seconds under two minutes, else minutes.
pub(super) fn took_words(seconds: i64) -> String {
    if seconds < 120 {
        format!("{seconds} s")
    } else {
        format!("{} minutes", (seconds + 30) / 60)
    }
}

/// The jobs that were cancelled, each with how long it had run, for the person; None where none was, or where something
/// else than `jobs`, those of GitHub's own, failed.
fn cancelled_words(runs: &[Run], jobs: &[Run]) -> Option<String> {
    let of_others = |r: &Run| workflow_run(r).is_none() && FAILED.contains(&r.3.as_str());
    let words: Vec<String> = jobs
        .iter()
        .filter(|r| r.3 == CANCELLED)
        .map(|(_, name, .., (began, ended, _))| match ended - began {
            ran if *began > 0 && ran > 0 => {
                format!("{name}, cancelled after {}", took_words(ran))
            }
            _ => format!("{name}, cancelled"),
        })
        .collect();
    (!words.is_empty() && !runs.iter().any(of_others)).then(|| clip(&words.join("; "), 200))
}

/// How a commit's checks ended, once every one has: the state of the check and why.
fn verdict(runs: &[Run]) -> (&'static str, String) {
    let names = |rs: &[&Run]| {
        rs.iter()
            .map(|r| format!("{} {}", r.1, r.3))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let not_run: Vec<&Run> = runs
        .iter()
        .filter(|r| NOT_RUN.contains(&r.3.as_str()))
        .collect();
    let (own, echoes) = failed_apart(runs);
    let failed: Vec<&Run> = runs
        .iter()
        .filter(|r| FAILED.contains(&r.3.as_str()))
        .collect();
    if !own.is_empty() {
        let only: Vec<&str> = failed.iter().map(|r| r.1.as_str()).collect();
        return (
            "failed",
            format!(
                "in the project's CI, {} of {} checks did not pass ({})",
                failed.len(),
                runs.len(),
                only.join(", ")
            ),
        );
    }
    if !not_run.is_empty() {
        let ends = if echoes.is_empty() {
            ": not something the commit's code did, so nothing was sent to the agent".to_string()
        } else {
            format!(
                ", and {} failed once the others were over ({}), which Workroom takes to be only a report of that: nothing was sent to the agent",
                echoes.len(),
                echoes
                    .iter()
                    .map(|r| r.1.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        return (
            "error",
            format!(
                "in the project's CI, {} of {} checks did not run to an end ({}){ends}",
                not_run.len(),
                runs.len(),
                names(&not_run)
            ),
        );
    }
    if runs.iter().all(|r| NOTHING.contains(&r.3.as_str())) {
        return (
            "error",
            format!(
                "in the project's CI, every one of its {} checks was skipped: nothing was checked",
                runs.len()
            ),
        );
    }
    ("passed", String::new())
}

/// What the check's output says of each run that was taken for the report of a cancelled one ([`failed_apart`]), so
/// that the person can look, in case it failed for a reason of its own.
fn echoes_words(echoes: &[&Run]) -> String {
    echoes
        .iter()
        .map(|(_, name, _, _, page, (began, ended, _))| {
            format!(
                "\n== {name}: ended {} s after it began, once a check of the same run had been cancelled and the others were over. Workroom took that for a report of the cancelled check and did not read its log. If you think it has a reason of its own, look here: {page}\n",
                ended - began
            )
        })
        .collect()
}

/// The GitHub Actions workflow run of a check run, by the run's number in its page (`.../actions/runs/N/job/M`): a
/// run of another CI has no such page.
fn workflow_run(run: &Run) -> Option<&str> {
    let id = run.4.split_once("/actions/runs/")?.1.split('/').next()?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// The workflow runs of these check runs, each once.
fn workflow_runs<'a>(runs: impl Iterator<Item = &'a Run>) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in runs.filter_map(workflow_run) {
        if !ids.iter().any(|i| i == id) {
            ids.push(id.to_string());
        }
    }
    ids
}

/// The workflow runs of check runs that have not ended: a run of another CI is left as it is.
fn unfinished_runs(runs: &[Run]) -> Vec<String> {
    workflow_runs(runs.iter().filter(|r| !r.2))
}

/// Whether a file's name without its ending is a made-up name (`check_ci`, `pages-task`, `TaskView`, `HTTPServer`,
/// `step22`) and not a word a sentence may hold for other reasons (`record`, `Record`, `README`).
fn made_up(stem: &str) -> bool {
    let mixed =
        stem.chars().skip(1).any(char::is_uppercase) && stem.chars().any(char::is_lowercase);
    mixed
        || stem
            .chars()
            .any(|c| c == '_' || c == '-' || c.is_ascii_digit())
}

/// The first of the `files` a commit changed that the words of a failed job name: by its whole name (`flow_x.py`), or
/// by its name without the ending when that has six letters or more, and never as a part of a longer name. A name
/// without its ending that is an ordinary word counts only where it is joined to another name, as in a path
/// (`engine::restart::tests`, `app.restart`, `restart.test.ts`, `src/restart`): "every step in the record says
/// which person" does not name `docs/record.md`. This is how Workroom tells a failure the change may have caused
/// from one it cannot have: a guess from names, so one that names no changed file can still be the change's.
fn names_changed<'a>(words: &str, files: &'a [String]) -> Option<&'a str> {
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    // Joined to a name before it or after it: by `::`, by a `/` before it (`./restart`, `x/restart`), or by a `.` or a
    // `/` with a name right beyond it (a full stop at a sentence's end joins nothing).
    let joined = |before: &str, after: &str| {
        let named = |c: Option<char>| c.is_some_and(part);
        before.ends_with("::")
            || after.starts_with("::")
            || before.ends_with('/')
            || named(before.strip_suffix('.').and_then(|r| r.chars().next_back()))
            || ['.', '/']
                .iter()
                .any(|&j| named(after.strip_prefix(j).and_then(|r| r.chars().next())))
    };
    let stands = |name: &str, in_a_path: bool| {
        words.match_indices(name).any(|(at, _)| {
            let (before, after) = (&words[..at], &words[at + name.len()..]);
            !before.chars().next_back().is_some_and(part)
                && !after.chars().next().is_some_and(part)
                && (!in_a_path || joined(before, after))
        })
    };
    files.iter().map(String::as_str).find(|f| {
        let name = f.rsplit('/').next().unwrap_or(f);
        let stem = name.split('.').next().unwrap_or(name);
        (!name.is_empty() && stands(name, false))
            || (stem.chars().count() >= 6 && stem != name && stands(stem, !made_up(stem)))
    })
}

/// Why a failed job is not run once more, by what it wrote (None: that could not be read), in a line for the check's
/// output; None where nothing says that the change of these `files` caused it.
fn not_again(name: &str, words: Option<&str>, files: &[String]) -> Option<String> {
    let Some(words) = words else {
        return Some(format!(
            "Not run once more: Workroom could not read what failed in {name}.\n"
        ));
    };
    names_changed(words, files).map(|file| {
        format!("Not run once more: the lines of {name} name {file}, which this commit changes.\n")
    })
}

/// What the project's CI was asked to run once more: the workflow runs, and the check runs that had failed (which
/// are read no more) with their names.
pub(super) struct Again {
    runs: Vec<String>,
    old: Vec<i64>,
    failed: Vec<String>,
}

impl Again {
    /// As a row keeps it between two looks, and back.
    pub(super) fn kept(&self) -> Value {
        json!({"runs": self.runs, "old": self.old, "failed": self.failed})
    }

    pub(super) fn from_kept(kept: &Value) -> Option<Again> {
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
    fn over(&self, times: &[Option<(u32, bool)>], checks: &[Run]) -> bool {
        times
            .iter()
            .all(|t| t.is_some_and(|(n, over)| n > 1 && over))
            && self.failed.iter().all(|n| checks.iter().any(|r| &r.1 == n))
    }

    /// "1 check did not pass (flow)", for what failed the first time.
    pub(super) fn first_time(&self) -> String {
        format!(
            "{} did not pass ({})",
            match self.failed.len() {
                1 => "1 check".to_string(),
                n => format!("{n} checks"),
            },
            self.failed.join(", ")
        )
    }
}

/// What became of the checks that had not ended when one failed ([`Engine::ci_stop_rest`]): the names of those that
/// were stopped, the ids and names of those that were not, and how each ask to cancel ended that did not go through.
#[derive(Default)]
struct Rest {
    stopped: Vec<String>,
    goes_on: Vec<(i64, String)>,
    refused: Vec<String>,
}

impl Rest {
    /// The lines for the check's output; nothing when every check had ended.
    fn words(&self, at: (&str, &str)) -> String {
        if self.stopped.is_empty() && self.goes_on.is_empty() {
            return String::new();
        }
        let mut said = String::from("A check failed, so Workroom did not wait for the rest");
        if !self.stopped.is_empty() {
            said.push_str(&format!(
                " and stopped what still ran: {}",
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
fn key_lacks(said: &str, (owner, repo): (&str, &str)) -> Option<String> {
    let lower = said.to_lowercase();
    let other = lower.contains("rate limit") || lower.contains("workflow run");
    (lower.contains("resource not accessible by") || (lower.contains("http 403") && !other)).then(|| {
        format!(
            "{GHS_KEY} may read the runs of {owner}/{repo} but may not start or stop them: \
             it needs the permission \"Actions: Read and write\" for {owner}/{repo}, set in the key's settings on GitHub."
        )
    })
}

/// Waits as long as `wait`, or until the check is to stop: whether it is.
fn stopped_within(stop: &AtomicBool, wait: Duration) -> bool {
    let until = std::time::Instant::now() + wait;
    loop {
        let left = until.saturating_duration_since(std::time::Instant::now());
        if stop.load(Ordering::SeqCst) || left.is_zero() {
            return stop.load(Ordering::SeqCst);
        }
        std::thread::sleep(left.min(Duration::from_millis(200)));
    }
}

impl Engine {
    /// Cancel one workflow run: what gh said when GitHub did not take it.
    fn ci_cancel(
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
    fn ci_times(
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
    fn ci_ask_again(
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

    /// A failed check's line for the check's output, and what its log says failed (None: the log could not be read).
    /// `gh`: the program that is asked, and the sign-in it uses in place of its own.
    fn ci_failed_words(
        &self,
        (dir, (gh, key)): (&Path, (&str, Option<&str>)),
        (owner, repo): (&str, &str),
        (id, name, _, conclusion, page, _): &Run,
    ) -> (String, Option<String>) {
        let path = format!("repos/{owner}/{repo}/actions/jobs/{id}/logs");
        let log = self.ci_run_with(dir, gh, &["api", &path], MAX_LOG, key);
        (
            format!("\n== {name}: {conclusion} {page}\n"),
            log.ok().map(|log| log_words(&log)),
        )
    }

    /// How the checks stand of a commit that a pull request has, asked once. The jobs of GitHub's own Actions are
    /// judged and read as those of a check here, and run once more by the same rule, where `time` lets them; what another
    /// service says of the commit only has to have ended. An error: something could not be read.
    pub(super) fn ci_look(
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
        if runs.iter().any(|r| !r.2)
            || made.lines().any(|l| l.trim() != "completed")
            || others.lines().any(|l| l.trim() == "pending")
        {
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
            let cancelled = cancelled_words(&runs, &jobs).filter(|_| !elsewhere);
            return Ok(cancelled.map_or(CiStands::NoJob, CiStands::Cancelled));
        }
        // Another service's failure would stay, and one of whose lines nothing is read may be the change's.
        let (files, project_id) = match time {
            CiTime::First(files, id) if !elsewhere && own.len() <= 6 => (Some(files), id),
            _ => (None, 0),
        };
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
        let mut why_not = String::new();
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
        let names: Vec<&str> = own.iter().map(|r| r.1.as_str()).collect();
        Ok(CiStands::Failed(
            clip(&names.join(", "), 200),
            kept_of(&redact(&said)),
            why_not,
        ))
    }

    /// The check was stopped: cancel every workflow run of its commit that has not ended, those whose jobs have not all
    /// begun included, and say how that went. Checks of another CI, which gh cannot stop, go on unread.
    fn ci_stop_all(&self, dir: &Path, (owner, repo): (&str, &str), commit: &str) -> String {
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

    /// The workflow runs that GitHub has made of `commit`: each one's number, and whether it has ended (one that is
    /// queued, waits for a machine or goes has not). Why not, where GitHub could not be asked.
    fn ci_runs_made(
        &self,
        dir: &Path,
        (owner, repo): (&str, &str),
        commit: &str,
    ) -> Result<Vec<(String, bool)>, String> {
        let path = format!("repos/{owner}/{repo}/actions/runs?head_sha={commit}&per_page=100");
        let args = ["api", &path, "--jq", WORKFLOW_RUNS_JQ];
        let lines = self.ci_run(dir, "gh", &args, crate::ask::MAX_ANSWER)?;
        Ok(runs_made(&lines))
    }

    /// Stop the workflow runs of the commit that still run, once one of its checks failed: the CI's minutes and
    /// runners go to the next check. Says which of the checks that had not ended were stopped, and which were not:
    /// one whose run GitHub did not let it cancel (the key may not allow it; what gh said is kept), and one of
    /// another CI, which it has no way to stop. Those may go on, and their end is not read.
    fn ci_stop_rest(&self, dir: &Path, (owner, repo): (&str, &str), runs: &[Run]) -> Rest {
        let mut rest = Rest::default();
        let mut taken: Vec<String> = Vec::new();
        for id in unfinished_runs(runs) {
            match self.ci_cancel(dir, (owner, repo), &id) {
                Ok(_) => taken.push(id),
                Err(e) => rest.refused.push(e),
            }
        }
        for run in runs.iter().filter(|r| !r.2) {
            if workflow_run(run).is_some_and(|id| taken.iter().any(|t| t == id)) {
                rest.stopped.push(run.1.clone());
            } else {
                rest.goes_on.push((run.0, run.1.clone()));
            }
        }
        rest
    }

    /// One command of git or gh in the project folder, as the person, asking nothing: its output (up to `max`
    /// bytes), or why not.
    pub(super) fn ci_run(
        &self,
        dir: &Path,
        program: &str,
        args: &[&str],
        max: u64,
    ) -> Result<String, String> {
        self.ci_run_with(dir, program, args, max, None)
    }

    /// [`Engine::ci_run`], where `key` is the sign-in that `gh` uses in place of its own: this one command is given it, and
    /// nothing it says has it.
    pub(super) fn ci_run_with(
        &self,
        dir: &Path,
        program: &str,
        args: &[&str],
        max: u64,
        key: Option<&str>,
    ) -> Result<String, String> {
        let mut env = vec![
            ("GIT_TERMINAL_PROMPT", "0".to_string()),
            ("GCM_INTERACTIVE", "never".to_string()),
            (
                "GIT_SSH_COMMAND",
                "ssh -o BatchMode=yes -o ConnectTimeout=10".to_string(),
            ),
            ("GH_PROMPT_DISABLED", "1".to_string()),
            ("GH_NO_UPDATE_NOTIFIER", "1".to_string()),
            ("GH_HOST", "github.com".to_string()),
        ];
        env.extend(key.map(|k| ("GH_TOKEN", k.to_string())));
        let limit = time_of(test_hook!("WORKROOM_TEST_CI_CALL_MS"), CI_CALL);
        let mut out = crate::ask::ask_up_to(Path::new(program), args, limit, &env, Some(dir), max)?;
        for said in [&mut out.stdout, &mut out.stderr] {
            if let Some(key) = key.filter(|k| said.contains(k)) {
                *said = said.replace(key, "[a key was here]");
            }
        }
        if out.status.success() {
            Ok(out.stdout)
        } else {
            Err(format!(
                "`{program} {}` ended with {}: {}",
                args.first().copied().unwrap_or(""),
                out.status
                    .code()
                    .map_or("a signal".into(), |c| c.to_string()),
                clip_ends(
                    &redact(format!("{}{}", out.stdout, out.stderr).trim()),
                    1500
                )
            ))
        }
    }

    /// The check of `head` (task `key`, such as `t7`) in the project's CI, until it ends or is to `stop`. See the
    /// module's words. `told` hears what the check learns on its way ([`CiTold`]).
    pub(super) fn check_in_ci(
        &self,
        project: &Value,
        head: &str,
        key: &str,
        stop: &AtomicBool,
        told: &dyn Fn(CiTold),
    ) -> CheckEnd {
        let notes = std::cell::RefCell::new(String::new());
        let mut end = self.check_noting(project, head, key, stop, told, &notes);
        end.output.insert_str(0, &notes.borrow());
        end
    }

    /// [`Self::check_in_ci`], which puts `notes` (how long each stretch took) above the output however it ends.
    fn check_noting(
        &self,
        project: &Value,
        head: &str,
        key: &str,
        stop: &AtomicBool,
        told: &dyn Fn(CiTold),
        notes: &std::cell::RefCell<String>,
    ) -> CheckEnd {
        let error = |why: String| CheckEnd {
            state: "error",
            exit_code: None,
            output: String::new(),
            why,
        };
        let dir = PathBuf::from(project.folder());
        if entry::find_program("gh").is_none() {
            return error(
                "the check runs in the project's CI, which Workroom reads with gh, and gh is not on this machine's PATH"
                    .into(),
            );
        }
        let base = project.base_branch().to_string();
        if !publish::plain(&base) {
            return error(
                "the project's base branch has a name that cannot be pushed safely".into(),
            );
        }
        let Some((remote, url)) = worktree::push_remote(&dir, &base) else {
            return error(format!(
                "the check runs in the project's CI, and the project has no remote to push to: its {base} follows none, and it has no origin"
            ));
        };
        let Some((owner, repo)) = github_repo(&url) else {
            return error(format!(
                "the check runs in the project's CI on GitHub, and the project's remote {remote} ({url}) is not a repository on github.com: nothing was pushed"
            ));
        };
        let git = |args: &[&str]| self.ci_run(&dir, "git", args, crate::ask::MAX_ANSWER);
        let branch = format!("{CI_BRANCH}{key}");
        // The commit to push: the task commit's files, by the person, on the commit it shares with the remote's base
        // (as last fetched, and fetched now when it can be), never the local base: commits of the local base not on
        // the remote (a Finish not yet pushed, the agent's turns merged in) would go along with the push, each a
        // commit the person's pre-push check judges, and the person never meant to push. Only the files go.
        let (theirs, tracking) = match worktree::upstream_of(&dir, &base) {
            Some(up) if up.remote == remote => (up.branch, up.tracking),
            _ => (
                format!("refs/heads/{base}"),
                format!("refs/remotes/{remote}/{base}"),
            ),
        };
        let theirs = if theirs.starts_with("refs/") {
            theirs
        } else {
            format!("refs/heads/{theirs}")
        };
        // One stretch of the check: what git said, and the check's note of it, which names one that ran out of time.
        let during = |stretch: &'static str, work: &(dyn Fn() -> Result<String, String> + Sync)| {
            told(CiTold::Stretch(stretch));
            let began = std::time::Instant::now();
            let said = lasting(told, work);
            told(CiTold::Stretch(""));
            let mut note = took(began.elapsed(), stretch);
            if matches!(&said, Err(e) if e.starts_with(crate::ask::NO_ANSWER)) {
                note.insert_str(0, "given up after ");
            }
            notes
                .borrow_mut()
                .push_str(&format!("[Workroom] {note}.\n"));
            (said, note)
        };
        let newest = format!("+{theirs}:{tracking}");
        let _ = during(GETS, &|| git(&["fetch", "--quiet", &remote, &newest]));
        let made = (|| -> Result<(String, String), String> {
            let tree = git(&["rev-parse", &format!("{head}^{{tree}}")])?;
            git(&["rev-parse", "--verify", "--quiet", &format!("{tracking}^{{commit}}")]).map_err(|_| {
                format!("{remote} has no {base} that Workroom knows of (no {tracking}): fetch it once in the project folder")
            })?;
            let parent = git(&["merge-base", &tracking, head])
                .map_err(|_| format!("the task's work shares no commit with {remote}'s {base}"))?;
            let workflows = git(&["diff", "--name-only", parent.trim(), head, "--", ".github"])?;
            let message = format!(
                "Workroom check of task {key} at {}",
                &head[..head.len().min(10)]
            );
            let commit = git(&[
                "commit-tree",
                tree.trim(),
                "-p",
                parent.trim(),
                "-m",
                &message,
            ])?;
            Ok((commit.trim().to_string(), workflows.trim().to_string()))
        })();
        let commit = match made {
            Ok((_, workflows)) if !workflows.is_empty() => {
                let files: Vec<&str> = workflows.lines().take(5).collect();
                return error(format!(
                    "the commit changes .github/ ({}), which decides what the project's CI runs and gives a run, so it was not pushed to CI: \
                     check it on this machine (turn off running the check in CI) or undo that change",
                    files.join(", ")
                ));
            }
            Ok((c, _)) => c,
            // What git said goes below the line, not in it.
            Err(e) => {
                return CheckEnd {
                    output: e,
                    ..error("the commit to push for the check could not be made".into())
                }
            }
        };
        // A check that Workroom's end cut off (an update restarts it) left its branch there, and its runs went on. The
        // same files on the same base: those runs are this check's, and are read. Anything else goes first.
        let there = format!("refs/heads/{branch}");
        let left = during(ASKS, &|| git(&["ls-remote", &remote, &there]))
            .0
            .ok()
            .and_then(|said| said.split_whitespace().next().map(str::to_string));
        let what = |c: &str| {
            git(&["rev-parse", "--verify", "--quiet", &format!("{c}^{{tree}}")])
                .and_then(|tree| Ok(tree + &git(&["rev-parse", &format!("{c}^@")])?))
                .ok()
        };
        let made = what(&commit);
        let goes_on = left.clone().filter(|c| made.is_some() && what(c) == made);
        if left.is_some() && goes_on.is_none() {
            let _ = during(CLEARS, &|| {
                git(&["push", "--quiet", &remote, &format!(":{there}")])
            });
        }
        if stop.load(Ordering::SeqCst) {
            let Some(theirs) = &goes_on else {
                return error(
                    "it was stopped before anything was pushed to the project's CI".into(),
                );
            };
            let output = self.ci_stop_all(&dir, (&owner, &repo), theirs);
            let _ = git(&["push", "--quiet", &remote, &format!(":{there}")]);
            return CheckEnd {
                output,
                ..error("it was stopped".into())
            };
        }
        let refused = match &goes_on {
            Some(_) => None,
            None => {
                let (sent, note) = during(SENDS, &|| {
                    self.ci_push(&dir, &remote, &format!("{commit}:{there}"))
                        .map_or(Ok(String::new()), Err)
                });
                sent.err().map(|said| (said, note))
            }
        };
        let reads_on = goes_on.is_some();
        let commit = goes_on.unwrap_or(commit);
        if let Some((said, note)) = refused {
            // One line for the person; all of what git and the hooks said below it.
            return CheckEnd {
                state: "error",
                exit_code: None,
                output: tail(&said, MAX_SAID),
                why: if said.starts_with(crate::ask::NO_ANSWER) {
                    note
                } else {
                    push_refused_words(&said, &remote)
                },
            };
        }
        // Since when the commit's run is waited for; None once that is over, and where this check reads on.
        let sent = Since::new((!reads_on).then(std::time::Instant::now));
        if !reads_on {
            told(CiTold::Stretch(WAITS));
        }
        let waited = || {
            if let Some(since) = sent.take() {
                told(CiTold::Stretch(""));
                let note = format!("[Workroom] {}.\n", took(since.elapsed(), WAITS));
                notes.borrow_mut().push_str(&note);
            }
        };
        // What the commit changes, for a project that has its CI run a failure once more ([`again_once`]). Not
        // known: nothing is run once more.
        let changed: Option<Vec<String>> = again_once(project)
            .then(|| git(&["diff", "--name-only", &format!("{commit}^"), &commit]).ok())
            .flatten()
            .map(|names| names.lines().map(str::to_string).collect());
        let made = |c: &str| {
            let at = git(&["show", "-s", "--format=%ct", c]).ok();
            at.and_then(|t| t.trim().parse().ok()).unwrap_or(0)
        };
        told(CiTold::ReadsOn(reads_on.then(|| made(&commit))));
        // Left there by a check that Workroom's end cut off, as a rule; also by one whose branch could not be taken
        // away. Which it was is not known here.
        let by = if reads_on {
            " by an earlier check of the same files; this check reads on what the CI runs of them, and pushed nothing"
        } else {
            ""
        };
        let mut end = self.ci_read(
            &dir,
            (&owner, &repo),
            &commit,
            &format!("to {branch} on {remote} ({url}){by}"),
            changed
                .as_deref()
                .map(|files| (files, project["id"].as_i64().unwrap_or(0))),
            (stop, told, &sent, &waited),
        );
        waited();
        // GitHub runs the workflows of the pushed commit itself: a task branched before its base's CI ran on these
        // branches has workflows that do not, and only bringing the base in (Update) changes that.
        if end.why.starts_with(NO_START) {
            let named = git(&[
                "grep",
                "-l",
                "-F",
                "workroom-check",
                &commit,
                "--",
                ".github/workflows",
            ]);
            if !named.is_ok_and(|n| !n.trim().is_empty()) {
                end.why.push_str(
                    ". GitHub runs the workflows of the pushed commit, and this commit's .github/workflows do not name \
                     workroom-check: when the base branch's do, bring the base into the task (Update) and check again",
                );
            }
        }
        // Read: the branch goes, so a task's last commit is not left on the remote. Its checks keep their pages.
        let _ = git(&["push", "--quiet", &remote, &format!(":{there}")]);
        end
    }

    /// Pushes `refspec` as the person, asking nothing: what git and the person's hooks said when it was refused.
    fn ci_push(&self, dir: &Path, remote: &str, refspec: &str) -> Option<String> {
        let pushed = crate::ask::ask(
            Path::new("git"),
            &["push", "--quiet", remote, refspec],
            time_of(test_hook!("WORKROOM_TEST_CI_CALL_MS"), CI_CALL),
            &[
                ("GIT_TERMINAL_PROMPT", "0".to_string()),
                ("GCM_INTERACTIVE", "never".to_string()),
                (
                    "GIT_SSH_COMMAND",
                    "ssh -o BatchMode=yes -o ConnectTimeout=10".to_string(),
                ),
            ],
            Some(dir),
        );
        match pushed {
            Ok(out) if out.status.success() => None,
            Ok(out) => Some(redact(format!("{}{}", out.stdout, out.stderr).trim()).into_owned()),
            Err(e) => Some(e),
        }
    }

    /// How the CI's checks of the pushed `commit` ended, read from `owner/repo` with gh; `pushed` says where it went.
    /// With `again`, the files the commit changed and the project's number, a failure that names none of them does not
    /// end the check: once every check has ended, GitHub is asked to run what failed once more, and the second time
    /// decides. What failed the first time stays in the check's reason, and its lines in the output of a check that passed then. `sent`:
    /// when this check sent the commit, while its run is not found yet; `waited` ends that wait.
    fn ci_read(
        &self,
        dir: &Path,
        (owner, repo): (&str, &str),
        commit: &str,
        pushed: &str,
        again: Option<(&[String], i64)>,
        (stop, told, sent, waited): (&AtomicBool, &dyn Fn(CiTold), &Since, &dyn Fn()),
    ) -> CheckEnd {
        let mut said = format!(
            "[Workroom] The check runs in the project's CI: the commit's files were pushed as {} {pushed}.\n",
            &commit[..commit.len().min(10)]
        );
        let ended = |state: &'static str, why: String, said: &str| CheckEnd {
            state,
            exit_code: None,
            output: said.to_string(),
            why,
        };
        let gh = |what: &str, jq: &str| {
            let path = format!("repos/{owner}/{repo}/commits/{commit}/{what}?per_page=100");
            let args = ["api", "--paginate", &path, "--jq", jq];
            lasting(told, || {
                self.ci_run(dir, "gh", &args, crate::ask::MAX_ANSWER)
            })
        };
        let mut started = std::time::Instant::now();
        let mut wait = Duration::from_secs(3);
        let mut refused = 0;
        // With `again`: the failed checks whose logs are in `said` already and where those begin and end,
        // whether one of them is not to run once more, what was asked to, and whether GitHub says that an earlier
        // reading asked (Workroom restarted meanwhile).
        let mut read: Vec<i64> = Vec::new();
        let mut logs = (0, 0);
        let mut not = false;
        let mut once: Option<Again> = None;
        let mut earlier = false;
        // A test looks more often than every 3 to 20 seconds, and takes a shorter time for a start.
        let most = crate::test_hooks::number(test_hook!("WORKROOM_TEST_CI_LOOK_MS"))
            .map(Duration::from_millis);
        let start = crate::test_hooks::number(test_hook!("WORKROOM_TEST_CI_START_MS"))
            .map_or(CI_START, Duration::from_millis);
        let whole = crate::test_hooks::number(test_hook!("WORKROOM_TEST_CI_WAIT_MS"))
            .map_or_else(|| self.command_time(), Duration::from_millis);
        // A run that GitHub has made and not begun: whether that was said (once), whether the reading waits for one
        // now, whether the clock was set anew when it began (once), how often gh could not say which runs there
        // are, and whether the runs were found ended with no check at the look before.
        let (mut noted, mut in_line, mut reset) = (false, false, false);
        let mut runs_refused = 0;
        let mut ended_bare = false;
        // The checks that still ran when one failed and could not be stopped: they may go on in the project's CI.
        let mut goes_on: Vec<i64> = Vec::new();
        let runs = loop {
            if stopped_within(stop, most.map_or(wait, |m: Duration| wait.min(m))) {
                waited();
                said.push_str(&self.ci_stop_all(dir, (owner, repo), commit));
                // Whoever stopped it says why (`check::Stop`).
                return ended("error", "it was stopped".into(), &said);
            }
            wait = (wait * 2).min(Duration::from_secs(20));
            let asked = gh("check-runs", RUNS_JQ).and_then(|lines| {
                let runs = runs_of(&lines).ok_or_else(|| {
                    format!(
                        "gh's answer about the commit's checks could not be read: {}",
                        clip(&lines, 300)
                    )
                })?;
                let suites = gh("check-suites", SUITES_JQ)?;
                Ok((runs, suites))
            });
            if let Some(since) = sent.get() {
                if matches!(&asked, Ok((runs, _)) if !runs.is_empty()) {
                    waited();
                } else if since.elapsed()
                    >= time_of(test_hook!("WORKROOM_TEST_CI_SHOWN_MS"), SHOWN_AFTER)
                {
                    told(CiTold::Lasts);
                }
            }
            let (runs, suites) = match asked {
                Ok(got) => {
                    refused = 0;
                    got
                }
                Err(e) => {
                    refused += 1;
                    if refused >= GH_TRIES {
                        return ended("error", format!("the commit's checks could not be read from {owner}/{repo} ({refused} tries)"), &format!("{said}{e}\n"));
                    }
                    continue;
                }
            };
            let mut runs = runs;
            if let Some(a) = &once {
                // What failed the first time is read no more, should GitHub's list still hold it.
                runs.retain(|r| !a.old.contains(&r.0));
            }
            if runs.is_empty() && once.is_none() && started.elapsed() > start {
                // No check yet. A workflow run that GitHub has made and not begun has none: its machines are all
                // taken, or an earlier run of the branch goes first. That is waited for, as a run that goes is.
                let made = match self.ci_runs_made(dir, (owner, repo), commit) {
                    Ok(made) => {
                        runs_refused = 0;
                        made
                    }
                    // Not known is not "none": asked again at the next look, a few times.
                    Err(e) => {
                        runs_refused += 1;
                        if runs_refused >= GH_TRIES {
                            return ended("error", format!("the commit's runs could not be read from {owner}/{repo} ({runs_refused} tries)"), &format!("{said}{e}\n"));
                        }
                        continue;
                    }
                };
                if made.is_empty() {
                    return ended(
                        "error",
                        format!(
                            "{NO_START} within {}: its CI must run on pushes to {CI_BRANCH}* branches",
                            minutes(start)
                        ),
                        &said,
                    );
                }
                let waiting: Vec<&str> = made
                    .iter()
                    .filter(|(_, ended)| !ended)
                    .map(|(id, _)| id.as_str())
                    .collect();
                if waiting.is_empty() {
                    // Every run of the commit has ended and none left a check. One more look first: the list of
                    // checks can be behind the run.
                    if !ended_bare {
                        ended_bare = true;
                        continue;
                    }
                    return ended("error", ENDED_BARE.into(), &said);
                }
                ended_bare = false;
                in_line = true;
                if !noted {
                    noted = true;
                    said.push_str(NOT_BEGUN);
                    told(CiTold::NotBegun);
                    continue;
                }
                if started.elapsed() > whole {
                    // Given up: the run goes too, so that it holds no later check of the branch.
                    let refused: Vec<String> = waiting
                        .iter()
                        .filter_map(|id| self.ci_cancel(dir, (owner, repo), id).err())
                        .collect();
                    let lacks = refused.iter().find_map(|e| key_lacks(e, (owner, repo)));
                    return ended(
                        "error",
                        format!(
                            "the project's CI had not begun the commit's run after {}: it waited there for a free machine, or behind an earlier run of the same branch. {}{}",
                            minutes(whole),
                            if refused.is_empty() {
                                "Workroom stopped the run there"
                            } else {
                                "Workroom could not stop the run there, so it may still begin; it is not read"
                            },
                            lacks.map_or(String::new(), |l| format!(". {}", l.trim_end_matches('.')))
                        ),
                        &said,
                    );
                }
                continue;
            }
            if in_line && !runs.is_empty() {
                // Begun at last. The time it stood in GitHub's line is not the run's: its own time counts from here,
                // the first time (a list that is empty again later gives no new time).
                in_line = false;
                if !reset {
                    reset = true;
                    started = std::time::Instant::now();
                }
            }
            // One run that failed decides the check: the agent hears now, not once the slowest job has ended too,
            // and what still runs of that commit is stopped.
            // A failure that only echoes a cancelled job decides nothing: the rest is waited for.
            let failed: Vec<Run> = failed_apart(&runs)
                .0
                .into_iter()
                .filter(|r| r.2)
                .cloned()
                .collect();
            // The first time, with `again`: a failure decides now when its lines name a file the commit changed, and
            // when they could not be read (a check of another CI has no log here) or were not all read: then nothing
            // says it is not the change's.
            let mut decides = !failed.is_empty();
            if let (Some((files, _)), None, true) = (again, &once, decides) {
                let new: Vec<&Run> = failed
                    .iter()
                    .filter(|r| !read.contains(&r.0))
                    .take(6)
                    .collect();
                for run in new {
                    let (line, words) =
                        self.ci_failed_words((dir, ("gh", None)), (owner, repo), run);
                    if read.is_empty() {
                        logs.0 = said.len();
                    }
                    said.push_str(&line);
                    said.push_str(
                        words
                            .as_deref()
                            .unwrap_or("(its log could not be read here; open its page)"),
                    );
                    said.push('\n');
                    read.push(run.0);
                    if let (false, Some(why)) = (not, not_again(&run.1, words.as_deref(), files)) {
                        not = true;
                        said.push_str(&why);
                    }
                }
                decides = not || failed.iter().any(|r| !read.contains(&r.0));
            }
            if decides {
                let rest = self.ci_stop_rest(dir, (owner, repo), &runs);
                said.push_str(&rest.words((owner, repo)));
                goes_on = rest.goes_on.into_iter().map(|(id, _)| id).collect();
                break runs;
            }
            // A job that waits on another has no run until that one ends, so every suite must be complete too.
            if !runs.is_empty()
                && runs.iter().all(|r| r.2)
                && suites.lines().all(|s| s.trim() == "completed")
            {
                // With `again` the list is not enough. GitHub takes the ask at once and begins a moment later, what
                // passed the first time is in the list as ended from the start, and what waits on a job that runs
                // once more has no run until that one ends. So each workflow run is asked which time it runs and
                // whether it has ended.
                let ids = match (&once, again) {
                    (Some(a), _) => a.runs.clone(),
                    (None, Some(_)) => workflow_runs(runs.iter()),
                    (None, None) => Vec::new(),
                };
                let gh = (dir, ("gh", None));
                let times = self.ci_times(gh, (owner, repo), &ids);
                if let Some(a) = &once {
                    // Asked in this reading.
                    if a.over(&times, &runs) {
                        break runs;
                    }
                } else if times.iter().any(|t| t.is_some_and(|(_, over)| !over)) {
                    // Asked by an earlier reading, and not begun or not over: the list is not the last word yet.
                } else if failed.is_empty() {
                    earlier = times.iter().any(|t| t.is_some_and(|(n, _)| n > 1));
                    break runs;
                } else {
                    // No line of it names a changed file: once more, when this was the first time and GitHub takes
                    // the ask.
                    let project_id = again.map_or(0, |(_, id)| id);
                    match self.ci_ask_again(project_id, gh, (owner, repo), &runs, &times) {
                        Ok(a) => {
                            logs.1 = said.len();
                            let it = if a.failed.len() == 1 { "it" } else { "them" };
                            said.push_str(&format!(
                                "{}. No line of {it} names a file this commit changes, so the project's CI was asked to run {it} once more, as the project's settings say.\n",
                                a.first_time(),
                            ));
                            once = Some(a);
                            wait = Duration::from_secs(3);
                            continue;
                        }
                        Err(why_not) => {
                            said.push_str(&why_not);
                            break runs;
                        }
                    }
                }
            }
            if started.elapsed() > whole {
                let left: Vec<&str> = runs.iter().filter(|r| !r.2).map(|r| r.1.as_str()).collect();
                return ended(
                    "error",
                    format!(
                        "the project's CI had not ended after {} ({}still running)",
                        minutes(whole),
                        if left.is_empty() {
                            String::new()
                        } else {
                            format!("{} ", left.join(", "))
                        }
                    ),
                    &said,
                );
            }
        };
        said.push_str(&format!(
            "{} checks ran: {}\n",
            runs.len(),
            runs.iter()
                .map(|r| format!(
                    "{} {}",
                    r.1,
                    if !r.2 && goes_on.contains(&r.0) {
                        "not waited for"
                    } else if !r.2 {
                        "stopped"
                    } else if r.3.is_empty() {
                        "ended"
                    } else {
                        &r.3
                    }
                ))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        // For the time of a check that read on what an earlier one began: Workroom may have been away for longer
        // than the runs took, so the time it reads them at says nothing.
        let all_ended = runs.iter().all(|r| r.2);
        let decided = |r: &&Run| all_ended || (r.2 && FAILED.contains(&r.3.as_str()));
        if let Some(at) = runs.iter().filter(decided).map(|r| r.5 .1).max() {
            if at > 0 {
                told(CiTold::RunsEnded(at));
            }
        }
        let (state, why) = verdict(&runs);
        let (own, echoes) = failed_apart(&runs);
        // Said in the check's reason, so a test that fails now and then stays in sight. A reading that began after
        // the ask (Workroom restarted meanwhile) knows from GitHub that a passed check was run once more, not which
        // of its checks they were.
        let before = match &once {
            Some(a) => Some(format!(
                "{}, and the project's CI ran {} once more",
                a.first_time(),
                if a.failed.len() == 1 { "it" } else { "them" }
            )),
            None => earlier.then(|| {
                "some checks did not pass and were run once more (which they were is on the run's page)"
                    .to_string()
            }),
        };
        let second_time = |why: String| match (&before, state) {
            (Some(b), "passed") => format!("only the second time. The first time, {b}"),
            (Some(b), _) => format!("{why}. That was the second time: the first time, {b}"),
            (None, _) => why,
        };
        if state != "failed" {
            // What was taken for a report of a cancelled check is shown, in case it failed for a reason of its own.
            said.push_str(&echoes_words(&echoes));
            return CheckEnd {
                state,
                exit_code: (state == "passed").then_some(0),
                output: said,
                why: second_time(why),
            };
        }
        // Only the logs of what failed by itself: a report of a cancelled check has nothing for the agent.
        // Failed the second time too: the first time's lines go, so that what failed is read from the second time's
        // alone, in the reason and wherever the output is read for it.
        if once.is_some() {
            said.replace_range(logs.0..logs.1, "");
        }
        // Those read while the others still ran are in `said` already.
        for run in own.iter().filter(|r| !read.contains(&r.0)).take(6) {
            let (line, words) = self.ci_failed_words((dir, ("gh", None)), (owner, repo), run);
            said.push_str(&line);
            said.push_str(
                words
                    .as_deref()
                    .unwrap_or("(its log could not be read here; open its page)"),
            );
            said.push('\n');
        }
        said.push_str(&echoes_words(&echoes));
        let why = second_time(format!(
            "{why}{}",
            check_fix::failures_words(
                &check_fix::failures(&said),
                super::verdict::TestWords::read(&said, true).spoken
            )
        ));
        ended("failed", why, &kept_of(&redact(&said)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretch_before_the_run_is_said_in_plain_words_with_its_time() {
        for stretch in [GETS, ASKS, CLEARS, SENDS, WAITS] {
            for never in ["CI", "remote", "tests", "\n"] {
                assert!(!stretch.contains(never), "{never:?} in {stretch}");
            }
        }
        assert_eq!(
            took(Duration::from_millis(300_020), SENDS),
            "300 s: sending the work online (your push hooks run first)"
        );
    }

    #[test]
    fn a_run_that_github_has_not_begun_is_one_that_has_not_ended() {
        // gh's lines: a run's number and how far it is. Whatever is not "completed" is still to come.
        let lines = "51\tcompleted\n52\tpending\n53\tqueued\n54\tin_progress\n\tqueued\nnot a line\nx9\tqueued\n";
        let made: Vec<(String, bool)> = [("51", true), ("52", false), ("53", false), ("54", false)]
            .map(|(id, ended)| (id.to_string(), ended))
            .into();
        assert_eq!(runs_made(lines), made);
        assert_eq!(runs_made("51\tcompleted\n"), made[..1]);
        assert!(runs_made("").is_empty());
        assert_eq!(minutes(CI_START), "4 minutes");
        assert_eq!(minutes(Duration::from_secs(60)), "1 minute");
    }

    #[test]
    fn a_jobs_log_is_read_for_what_failed_without_its_times() {
        let log = "2026-12-21T00:20:21.0252745Z ok     the menu opens\n\
                   2026-12-21T00:20:22.0000000Z FAILED the dialog closes [timed out]\n\
                   2026-12-21T00:20:23.0000000Z ##[error]Process completed with exit code 1.\n";
        let words = log_words(log);
        assert!(words.starts_with(
            "Lines that said something failed:\nFAILED the dialog closes [timed out]\n"
        ));
        assert!(words.ends_with("##[error]Process completed with exit code 1."));
        assert!(!words.contains("2026-12-21T"));
        assert_eq!(
            check_fix::failures(&words).tests,
            ["the dialog closes [timed out]"]
        );
        assert_eq!(without_time("a plain line"), "a plain line");
    }

    /// A log as GitHub Actions writes it: each line with its time.
    fn actions_log(lines: &[String]) -> String {
        lines
            .iter()
            .map(|l| format!("2026-12-21T00:20:21.0252745Z {l}\n"))
            .collect()
    }

    fn numbered(what: &str, n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("{what} {i}")).collect()
    }

    /// The words of a job whose step said `failure`, then `closing` lines more, and ended; then came the clean-up,
    /// more lines than are kept of a log's end.
    fn failed_job(failure: &str, closing: usize) -> String {
        let mut lines = numbered("compiling part", 60);
        lines.extend(failure.lines().map(str::to_string));
        lines.extend(numbered("closing part", closing));
        lines.extend([EXIT.into(), "Post job cleanup.".into()]);
        lines.extend(numbered("[command]/usr/bin/git config --unset-all", 30));
        lines.push("Cleaning up orphan processes".into());
        log_words(&actions_log(&lines))
    }

    const TRACEBACK: &str = "Traceback (most recent call last):\n  File \"/runner/_work/widget/widget/build.py\", line 41, in <module>\n    main()\n  File \"/runner/_work/widget/widget/build.py\", line 30, in main\n    total = add(1, None)\n  File \"/runner/_work/widget/widget/calc.py\", line 7, in add\n    return a + b\nTypeError: unsupported operand type(s) for +: 'int' and 'NoneType'";
    const EXIT: &str = "##[error]Process completed with exit code 1.";

    #[test]
    fn a_failed_steps_own_lines_are_handed_over_not_the_clean_up_after_it() {
        let words = failed_job(&format!("{}\n{TRACEBACK}", "x".repeat(5000)), 40);
        assert!(
            words.contains(&format!("x… (4800 more bytes not shown)\n{TRACEBACK}\n")),
            "the traceback is whole, and a long line says truly what is left out of it:\n{words}"
        );
        assert!(words.starts_with(SAID) && !words.contains("/usr/bin/git"));
        assert!(words.ends_with(&format!("closing part 40\n{EXIT}")));
        let sent = check_fix::fix_prompt("make test", ("it failed", false), &words, 1, 2);
        assert!(sent.contains(TRACEBACK), "{sent}");
        // Of many failures every line is there, and the lines around add at most half (two headings aside).
        let many = failed_job(&format!("{TRACEBACK}\n").repeat(60), 40);
        let said = many.matches("TypeError: ").count();
        assert_eq!(said, check_fix::MAX_SEEN);
        assert!(many.lines().count() <= (said + LOG_LINES) * 3 / 2 + 2);
    }

    /// Two jobs failed, each within the last lines of its step: the agent is sent the first failure whole.
    #[test]
    fn a_second_failed_job_does_not_push_out_the_error_of_the_first() {
        let test = "ERROR: test_add (tests.test_calc.CalcTest.test_add)\n----------------------------------------------------------------------\nTraceback (most recent call last):\n  File \"/runner/_work/widget/widget/tests/test_calc.py\", line 9, in test_add\n    self.check(1, 2)\n  File \"/runner/_work/widget/widget/tests/test_calc.py\", line 5, in check\n    self.assertEqual(add(a, b), 4)\nAssertionError: 3 != 4";
        let first = failed_job(test, 5);
        let second = first.replace("test_add", "test_page");
        let sent = check_fix::told_end(&format!(
            "[Workroom] pushed\n\n== unit: failure https://ci.example/1\n{first}\n\n== page: failure https://ci.example/2\n{second}\n"
        ));
        assert!(
            sent.contains(test) && sent.contains(&format!("closing part 5\n{EXIT}\n")),
            "{sent}"
        );
        assert!(
            !sent.contains("test_page") && sent.contains("other failed jobs"),
            "{sent}"
        );
    }

    #[test]
    fn of_long_failed_jobs_the_first_ones_words_are_kept() {
        let job = |name: &str, lines: usize| {
            let said = format!("FAILED {name} {}\n", "x".repeat(600)).repeat(lines);
            let words = failed_job(&format!("FAILED {name} at line 654\n{said}"), 5);
            format!("\n== {name}: failure https://ci.example/{name}\n{words}\n")
        };
        for lines in [30, 39] {
            let all = ["unit", "flow", "page"].map(|name| job(name, lines));
            let output = format!("[Workroom] pushed\n{}The end.\n", all.concat());
            let kept = kept_of(&output);
            assert!(kept.len() <= MAX_SAID && kept.starts_with("[Workroom] pushed\n"));
            assert!(kept.ends_with("The end.\n"));
            for name in ["unit", "flow", "page"] {
                assert!(kept.contains(&format!("FAILED {name} at line 654\n")));
            }
            let sent = first_job(&kept).unwrap();
            assert!(sent.starts_with("== unit: failure") && sent.contains(EXIT));
            assert!(!sent.contains("FAILED flow") && !sent.contains("FAILED page"));
        }
        let short = format!("{}{}", job("unit", 1), job("flow", 1));
        assert_eq!(kept_of(&short), short);
    }

    #[test]
    fn a_log_with_no_end_of_a_failed_step_gives_its_last_lines() {
        let lines = numbered("compiling part", 60);
        let last = lines[35..].join("\n");
        assert_eq!(
            log_words(&actions_log(&lines)),
            format!("Its last lines:\n{last}")
        );
    }

    #[test]
    fn a_failed_check_stops_the_workflow_runs_that_still_run_and_nothing_else() {
        let run = |id: i64, done: bool, end: &str, page: &str| {
            (
                id,
                format!("job{id}"),
                done,
                end.to_string(),
                page.to_string(),
                (0, 0, 0),
            )
        };
        let runs = vec![
            run(
                1,
                true,
                "failure",
                "https://github.com/a/b/actions/runs/77/job/1",
            ),
            run(2, false, "", "https://github.com/a/b/actions/runs/77/job/2"),
            run(3, false, "", "https://github.com/a/b/actions/runs/78/job/3"),
            run(4, false, "", "https://github.com/a/b/actions/runs/77/job/4"),
            run(5, false, "", "https://ci.example/5"),
            run(
                6,
                false,
                "",
                "https://github.com/a/b/actions/runs/7x9/job/6",
            ),
        ];
        assert_eq!(unfinished_runs(&runs), vec!["77", "78"]);
        let (state, why) = verdict(&runs);
        assert_eq!(state, "failed");
        assert!(why.contains("1 of 6 checks did not pass (job1)"), "{why}");
    }

    #[test]
    fn the_checks_of_a_commit_are_read_from_ghs_lines() {
        let lines = "5\tpage (1 of 3)\tcompleted\tfailure\thttps://x/5\t1798000000\t1798000060\t9\n6\tflow\tin_progress\t\t\t1798000000\t0\t9\n";
        let runs = runs_of(lines).unwrap();
        assert_eq!(
            runs[0],
            (
                5,
                "page (1 of 3)".into(),
                true,
                "failure".into(),
                "https://x/5".into(),
                (1_798_000_000, 1_798_000_060, 9)
            )
        );
        assert!(!runs[1].2 && runs[1].3.is_empty());
        assert_eq!(runs_of("").unwrap(), vec![]);
        // The one that only sums up is named first by GitHub, and ended last.
        let lines = "9\tchecks\tcompleted\tfailure\t\t40\t43\t5\n8\tpage\tin_progress\t\t\t11\t0\t5\n\
                     7\tflow\tcompleted\tsuccess\t\t10\t39\t5\n6\tunit tests\tcompleted\tfailure\t\t10\t30\t5\n";
        let runs = runs_of(lines).unwrap();
        let names: Vec<&str> = runs.iter().map(|r| r.1.as_str()).collect();
        assert_eq!(names, ["unit tests", "flow", "checks", "page"]);
        assert!(runs_of("not a line of runs").is_none());
        assert!(runs_of("x\ta\tcompleted\tsuccess\t\t0\t0\t0").is_none());
        assert!(runs_of("7\ta\tcompleted\tsuccess\t\tsoon\t0\t0").is_none());
        assert!(runs_of("7\ta\tcompleted\tsuccess\t\t0\t0").is_none());
        assert!(runs_of("7\ta\tcompleted\tsuccess\t").is_none());
        assert!(in_ci(&json!({"check_ci": "github"})) && !in_ci(&json!({})));
    }

    #[test]
    fn only_what_the_code_can_have_caused_goes_back_as_a_failure() {
        let of = |name: &str, end: &str, times: (i64, i64), suite: i64| {
            (
                1,
                name.to_string(),
                true,
                end.to_string(),
                String::new(),
                (times.0, times.1, suite),
            )
        };
        let at = |name: &str, end: &str, times: (i64, i64)| of(name, end, times, 7);
        let run = |name: &str, end: &str| at(name, end, (0, 0));
        let (state, why) = verdict(&[
            run("lint", "success"),
            run("page", "failure"),
            run("flow", "cancelled"),
        ]);
        assert_eq!(state, "failed");
        assert!(why.contains("1 of 3 checks did not pass (page)"), "{why}");
        for end in NOT_RUN {
            let (state, why) = verdict(&[run("lint", "success"), run("page", end)]);
            assert_eq!(state, "error", "{end}");
            assert!(
                why.contains(&format!("page {end}"))
                    && why.contains("nothing was sent to the agent"),
                "{why}"
            );
        }
        assert_eq!(
            verdict(&[run("a", "skipped"), run("b", "neutral")]).0,
            "error"
        );
        assert_eq!(
            verdict(&[run("a", "skipped"), run("b", "success")]),
            ("passed", String::new())
        );
        assert_eq!(verdict(&[run("a", "timed_out")]).0, "failed");

        // A job that only reports on the others began when the cancelled one was over, and failed within seconds:
        // nothing of the commit's code failed.
        let cancelled = at("unit tests", "cancelled", (100, 1300));
        let passed = at("page", "success", (100, 700));
        let (state, why) = verdict(&[
            cancelled.clone(),
            passed.clone(),
            at("checks", "failure", (1303, 1306)),
        ]);
        assert_eq!(state, "error", "{why}");
        assert!(
            why.contains("1 of 3 checks did not run to an end (unit tests cancelled), and 1 failed once the others were over (checks), which Workroom takes to be only a report of that: nothing was sent to the agent"),
            "{why}"
        );
        let jobs = [cancelled.clone(), run("page", "cancelled"), passed.clone()];
        assert_eq!(
            cancelled_words(&jobs, &jobs).as_deref(),
            Some("unit tests, cancelled after 20 minutes; page, cancelled")
        );
        assert_eq!(cancelled_words(&jobs[2..], &jobs[2..]), None);
        // The borders: it began in the second the other ended, and it took exactly the longest an echo takes.
        for echo in [(1300, 1300), (1300, 1300 + ECHO_SECS)] {
            let (state, _) = verdict(&[cancelled.clone(), at("checks", "failure", echo)]);
            assert_eq!(state, "error", "{echo:?}");
        }
        // One that failed while the other still ran, one that took long after it, and one whose times are not
        // known are failures of their own.
        for own in [
            (900, 905),
            (1303, 1303 + ECHO_SECS + 1),
            (0, 0),
            (1303, 0),
            (1299, 1301),
        ] {
            let (state, why) = verdict(&[cancelled.clone(), at("lint", "failure", own)]);
            assert_eq!(state, "failed", "{own:?}");
            assert!(why.contains("1 of 2 checks did not pass (lint)"), "{why}");
        }
        // So are one of another workflow's run, one whose run is not known, one after a check that only waits for
        // an approval (no job of a workflow ends so), and one that has not ended though it says it failed.
        let quick = (1303, 1306);
        for runs in [
            [cancelled.clone(), of("lint", "failure", quick, 8)],
            [
                of("unit tests", "cancelled", (100, 1300), 0),
                of("lint", "failure", quick, 0),
            ],
            [
                at("deploy", "action_required", (100, 1300)),
                at("lint", "failure", quick),
            ],
        ] {
            assert_eq!(verdict(&runs).0, "failed", "{runs:?}");
        }
        // Nor is there an echo of a cancelled check whose end is not known, or while another check of the same run
        // of the workflow had not ended when it began; one that was skipped, or that failed too, does not count.
        let late = at("page", "success", (100, 1305));
        for (runs, state) in [
            (
                vec![
                    at("unit tests", "cancelled", (100, 0)),
                    at("checks", "failure", quick),
                ],
                "failed",
            ),
            (
                vec![cancelled.clone(), late, at("checks", "failure", quick)],
                "failed",
            ),
            (
                vec![
                    cancelled.clone(),
                    at("phone", "skipped", (1304, 1304)),
                    at("checks", "failure", quick),
                ],
                "error",
            ),
            (
                vec![
                    cancelled.clone(),
                    at("all", "failure", (1303, 1308)),
                    at("checks", "failure", quick),
                ],
                "error",
            ),
        ] {
            assert_eq!(verdict(&runs).0, state, "{runs:?}");
        }
        let said =
            echoes_words(&failed_apart(&[cancelled.clone(), at("checks", "failure", quick)]).1);
        assert!(
            said.contains("== checks: ended 3 s after it began") && said.contains("look here"),
            "{said}"
        );
        let mut open = at("lint", "failure", (0, 0));
        open.2 = false;
        assert_eq!(
            verdict(&[open, at("page", "success", (100, 700))]).0,
            "failed"
        );
        // An echo ends no wait for what still runs elsewhere (another workflow, another CI): only a failure of its
        // own does. While a check of its own run of the workflow still runs, a failure is no echo.
        let mut going = of("phone", "", (100, 0), 8);
        going.2 = false;
        let mut beside = at("phone", "", (100, 0));
        beside.2 = false;
        assert_eq!(
            failed_apart(&[
                cancelled.clone(),
                at("checks", "failure", (1303, 1306)),
                beside
            ])
            .0
            .len(),
            1
        );
        let echo = at("checks", "failure", (1303, 1306));
        assert!(
            failed_apart(&[cancelled.clone(), echo.clone(), going.clone()])
                .0
                .is_empty()
        );
        let with_own = [
            cancelled.clone(),
            echo,
            at("lint", "failure", (100, 400)),
            going,
        ];
        let own: Vec<&str> = failed_apart(&with_own)
            .0
            .iter()
            .map(|r| r.1.as_str())
            .collect();
        assert_eq!(own, ["lint"]);
        // With a failure of its own beside it, an echo is named with it.
        let (state, why) = verdict(&[
            cancelled,
            at("lint", "failure", (100, 400)),
            at("checks", "failure", (1303, 1306)),
        ]);
        assert!(
            state == "failed" && why.contains("2 of 3 checks did not pass (lint, checks)"),
            "{why}"
        );
    }

    #[test]
    fn a_failure_is_the_changes_when_its_lines_name_a_changed_file() {
        let files: Vec<String> = [
            "crates/workroom/src/engine/check_ci.rs",
            "tests/flow_net.py",
            "web/page.mjs",
            "docs/a.md",
        ]
        .map(String::from)
        .to_vec();
        let named = |words: &str| names_changed(words, &files);
        // By its whole name, with or without the folders before it.
        assert_eq!(
            named("  File \"/work/tests/flow_net.py\", line 12, in fetch"),
            Some("tests/flow_net.py")
        );
        assert_eq!(named("at page.mjs:83:5"), Some("web/page.mjs"));
        // By its name without the ending, when that is long enough to say something.
        assert_eq!(
            named("test engine::check_ci::tests::a_log ... FAILED"),
            Some("crates/workroom/src/engine/check_ci.rs")
        );
        assert_eq!(named("the page did not open, see a and b"), None);
        // Never as a part of a longer name.
        assert_eq!(
            named("FAILED tests/flow_net2.py and quick_check_ci.rs"),
            None
        );
        assert_eq!(
            named("engine::check_ci_again::tests and my-flow_net-x"),
            None
        );
        assert_eq!(
            named("FAILED tests/test_other.py::test_fetch - timed out"),
            None
        );
        assert_eq!(names_changed("anything", &[]), None);
    }

    #[test]
    fn an_ordinary_word_in_a_line_does_not_name_the_file_called_so() {
        let files: Vec<String> = [
            "docs/record.md",
            "docs/agents.md",
            "crates/workroom/src/engine/restart.rs",
            "web/src/task/TaskView.tsx",
        ]
        .map(String::from)
        .to_vec();
        let named = |words: &str| names_changed(words, &files);
        // Seen on a real check: lines of tests that passed, which hold the word and not the file.
        assert_eq!(
            named("ok   every step of a person in h-check-ci's record says which person"),
            None
        );
        assert_eq!(named("ok   the agents of a project are listed"), None);
        assert_eq!(
            named("the restart waited for the check, then it failed"),
            None
        );
        // The file by its whole name, and the word in a path of code, still name it.
        assert_eq!(named("see docs/record.md, line 40"), Some("docs/record.md"));
        assert_eq!(
            named("test engine::restart::tests::it_waits ... FAILED"),
            Some("crates/workroom/src/engine/restart.rs")
        );
        assert_eq!(
            named("thread 'record::tests::a' panicked"),
            Some("docs/record.md")
        );
        // A made-up name is no ordinary word: it names its file wherever it stands.
        assert_eq!(
            named("Error: TaskView did not render"),
            Some("web/src/task/TaskView.tsx")
        );
        // Joined to another name, as paths are written in other languages' output too.
        for line in [
            "FAIL src/restart.test.ts",
            "ModuleNotFoundError: No module named 'app.restart'",
            "FAIL: test_waits (tests.restart.Waits)",
            "FAIL example.com/x/restart 0.01s",
            "Cannot find module './restart'",
        ] {
            assert_eq!(
                named(line),
                Some("crates/workroom/src/engine/restart.rs"),
                "{line}"
            );
        }
        // A full stop at a sentence's end joins nothing, nor does one with a blank after it.
        assert_eq!(named("it waited for the restart."), None);
        assert_eq!(named("after the restart. Then it failed"), None);
        for (stem, is) in [
            ("check_ci", true),
            ("pages-task", true),
            ("TaskView", true),
            ("HTTPServer", true),
            ("step22", true),
            ("record", false),
            ("Record", false),
            ("README", false),
        ] {
            assert_eq!(made_up(stem), is, "{stem}");
        }
    }

    #[test]
    fn only_a_job_of_github_actions_has_a_workflow_run() {
        let run = |id: i64, ended: bool, page: &str| -> Run {
            (
                id,
                "job".into(),
                ended,
                String::new(),
                page.into(),
                (0, 0, 0),
            )
        };
        let runs = [
            run(
                1,
                true,
                "https://github.com/acme/widget/actions/runs/77/job/1",
            ),
            run(
                2,
                false,
                "https://github.com/acme/widget/actions/runs/77/job/2",
            ),
            run(
                3,
                false,
                "https://github.com/acme/widget/actions/runs/78/job/3",
            ),
            run(4, false, "https://ci.example/4"),
            run(
                5,
                false,
                "https://github.com/acme/widget/actions/runs/x/job/5",
            ),
        ];
        assert_eq!(workflow_run(&runs[0]), Some("77"));
        assert_eq!(workflow_run(&runs[3]), None);
        assert_eq!(workflow_run(&runs[4]), None);
        assert_eq!(workflow_runs(runs.iter()), ["77", "78"]);
        assert_eq!(unfinished_runs(&runs), ["77", "78"]);
        assert_eq!(unfinished_runs(&runs[..1]), Vec::<String>::new());
    }

    #[test]
    fn running_once_more_is_off_unless_the_project_says_so_and_checks_in_ci() {
        assert!(!again_once(&json!({"check_ci": "github"})));
        assert!(!again_once(
            &json!({"check_ci": "github", "check_ci_again": ""})
        ));
        assert!(!again_once(
            &json!({"check_ci": "", "check_ci_again": "once"})
        ));
        assert!(again_once(
            &json!({"check_ci": "github", "check_ci_again": "once"})
        ));
    }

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
        let run = (1, "page".into(), true, "failure".into(), page, (0, 0, 0));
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
        let at = ("acme", "widget");
        let all = Rest {
            stopped: vec!["page".into(), "flow".into()],
            ..Rest::default()
        };
        assert_eq!(
            all.words(at),
            "A check failed, so Workroom did not wait for the rest and stopped what still ran: page, flow.\n"
        );
        assert_eq!(Rest::default().words(at), "");
        let other_ci = Rest {
            goes_on: vec![(7, "deploy preview".into())],
            ..Rest::default()
        };
        assert_eq!(
            other_ci.words(at),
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
        let words = mixed.words(at);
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
            silent.words(at).ends_with("Workroom does not read it.\n"),
            "{}",
            silent.words(at)
        );
        let words = late.words(at);
        assert!(
            words.ends_with("\nThe ask to stop it ended so: gh: Cannot cancel a workflow run that is completed. (HTTP 409)\n")
                && !words.contains("Actions: Read and write"),
            "{words}"
        );
    }

    /// A reason ends without a full stop: where it is put in a sentence, that sentence's own follows it.
    #[test]
    fn a_refused_push_ends_without_a_full_stop_of_its_own() {
        let denied = "remote: Permission to acme/widget.git denied to someone.\n\
                      fatal: unable to access 'https://github.com/acme/widget/': The requested URL returned error: 403\n";
        let words = push_refused_words(denied, "origin");
        assert!(
            words.starts_with("the work could not be sent to origin for the check: ")
                && words.ends_with("then run the check again"),
            "{words}"
        );
    }

    #[test]
    fn a_refused_push_is_said_in_one_line() {
        let hook = "check-public-text: clean\nleak-gate: REFUSE\npre-push: refused; fix the findings above (nothing was pushed)\nerror: failed to push some refs to 'https://github.com/acme/widget'\n";
        let words = push_refused_words(hook, "origin");
        assert_eq!(
            words,
            "your push check on this computer stopped it and nothing was sent: what would be sent seems to hold a secret or a private detail. Its words are under Details"
        );
        let net = "fatal: unable to access 'https://github.com/acme/widget/': Could not resolve host: github.com\n";
        assert_eq!(
            push_refused_words(net, "origin"),
            "the work could not be sent to origin for the check (fatal: unable to access 'https://github.com/acme/widget/': Could not resolve host: github.com). What git said is under Details"
        );
        assert!(!words.contains('\n'));
    }

    /// The refusal that once filled a task's head: the person's push check listing every commit's address. Its line is
    /// one plain sentence; every word of it is in the output, none in the line.
    #[test]
    fn a_push_check_that_lists_every_commit_is_one_short_line() {
        let mut said =
            String::from("push-check: refused, nothing was pushed (acme/widget is public).\n");
        for i in 0..40 {
            said.push_str(&format!("  commit {i:012x} author: [identity] an address that is not on your list (not shown)\n"));
        }
        said.push_str("Change the commits (git commit --amend, git rebase) and push again.\nerror: failed to push some refs to 'https://github.com/acme/widget'\n");
        let words = push_refused_words(&said, "origin");
        assert!(
            words.len() <= 200
                && !words.contains('\n')
                && !words.contains("commit 0")
                && !words.contains('`'),
            "{words}"
        );
        assert!(words.contains("an email address on the commits"), "{words}");
    }

    #[test]
    fn the_repository_is_read_from_the_remotes_address_on_github_only() {
        let both = |o: &str, r: &str| Some((o.to_string(), r.to_string()));
        assert_eq!(
            github_repo("https://github.com/acme/widget.git"),
            both("acme", "widget")
        );
        assert_eq!(
            github_repo("https://github.com/acme/widget/"),
            both("acme", "widget")
        );
        assert_eq!(
            github_repo("https://someone@github.com/acme/widget"),
            both("acme", "widget")
        );
        assert_eq!(
            github_repo("git@github.com:acme/widget.git"),
            both("acme", "widget")
        );
        assert_eq!(
            github_repo("ssh://git@github.com/acme/w.x-y_z"),
            both("acme", "w.x-y_z")
        );
        assert_eq!(
            github_repo("ssh://git@GitHub.com:22/acme/widget.git"),
            both("acme", "widget")
        );
        for not in [
            "https://gitlab.com/acme/widget.git",
            "https://github.com.evil.example/acme/widget",
            "git@example.com:acme/widget.git",
            "/srv/git/widget.git",
            "https://github.com/acme",
            "https://github.com/acme/widget/extra",
            "https://github.com/-x/widget",
            "https://github.com/acme/wid get",
        ] {
            assert_eq!(github_repo(not), None, "{not}");
        }
    }
}
