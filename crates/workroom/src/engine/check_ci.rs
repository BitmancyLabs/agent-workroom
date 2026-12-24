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
//!   check suite with runs is complete (a job waiting on another has no run yet), for [`CI_WAIT`] at most; a failed
//!   one's log, when it is a GitHub Actions job, for the lines that say a failure and its last lines.
//! - **The same result as a local check.** It is kept, shown, recorded and sent back to the agent as any check is.
//!   What the agent's code cannot have caused (a cancelled run, one waiting for approval, a run the CI could not
//!   start, the wait running out) ends with an error, which goes to the person, not back to the agent. A short run
//!   that began only when a cancelled run and all else of the same run of the workflow was over, and then failed, is
//!   taken for the cancelled one's echo (many projects have one job that only reports whether all the others
//!   passed), and does not make the check a failed one ([`failed_apart`]).
//! - **It can be stopped** as a local check can, by the person or by the step it runs in: the workflow runs of the
//!   commit are cancelled, and the branch goes. So the next check of the task does not wait for one nobody needs.
//!
//! The person's CI must run on pushes to `workroom-check/*` branches; when no check starts within [`CI_START`], the
//! check could not run, and says so. GitHub (github.com) only.

use super::check::{tail, CheckEnd};
use super::*;

/// The branch a task's commit is pushed to for its check, before the task's name (`workroom-check/t7`).
pub(super) const CI_BRANCH: &str = "workroom-check/";
/// The longest Workroom waits for the remote's checks to end.
const CI_WAIT: Duration = Duration::from_secs(45 * 60);
/// How long a commit may have no check run before Workroom says the CI does not run on the branch.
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
/// The last lines kept of a failed job's log.
const LOG_LINES: usize = 25;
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

/// Does the project run its check in its CI?
pub(super) fn in_ci(project: &Value) -> bool {
    project["check_ci"].as_str() == Some("github")
}

/// A GitHub repository's owner and name from a remote's address (`https://github.com/o/r.git`, or an ssh one, scp-like
/// or `ssh://`); None for any other host, or a name gh could take for something else.
pub(super) fn github_repo(url: &str) -> Option<(String, String)> {
    let path = if let Some(i) = url.find("://") {
        let rest = &url[i + 3..];
        let end = rest.find('/')?;
        let host = rest[..end].rsplit('@').next()?;
        let host = host.split(':').next()?;
        if !host.eq_ignore_ascii_case("github.com") {
            return None;
        }
        &rest[end + 1..]
    } else {
        let (who, path) = url.split_once(':')?;
        if !who.rsplit('@').next()?.eq_ignore_ascii_case("github.com") {
            return None;
        }
        path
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
    (fine(owner) && fine(repo)).then(|| (owner.to_string(), repo.to_string()))
}

/// Why the push of the commit to check did not go, in one plain line: GitHub's own refusal of access, or the person's
/// own pre-push check, in plain words; else git's last line. What was said in full is the check's output (Details).
pub(super) fn push_refused_words(said: &str, remote: &str) -> String {
    if let Some(plain) = super::push_refused::explain(said, "run the check again") {
        return format!("the work could not be sent to {remote} for the check: {plain}");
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

/// What a failed job's log says: its lines that said a failure, then its last lines.
pub(super) fn log_words(log: &str) -> String {
    let lines: Vec<&str> = log.lines().map(without_time).collect();
    let said: Vec<&str> = lines
        .iter()
        .copied()
        .filter(|l| check_fix::says_failure(l))
        .take(check_fix::MAX_SEEN)
        .collect();
    let from = lines.len().saturating_sub(LOG_LINES);
    let mut out = String::new();
    if !said.is_empty() {
        out.push_str("Lines that said something failed:\n");
        out.push_str(&said.join("\n"));
        out.push('\n');
    }
    out.push_str("Its last lines:\n");
    out.push_str(&lines[from..].join("\n"));
    out
}

/// One check of a commit: its id, name, whether it ended, how, its page, and when it began, when it ended and which
/// suite (one run of one workflow) it belongs to (0: not known).
type Run = (i64, String, bool, String, String, (i64, i64, i64));

/// The checks of a commit, from gh's lines ([`RUNS_JQ`]); None when a line is not one.
fn runs_of(lines: &str) -> Option<Vec<Run>> {
    lines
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
        .collect()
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

/// The GitHub Actions workflow runs of check runs that have not ended, by the run's number in their pages
/// (`.../actions/runs/N/job/M`), each once: a run of another CI has no such page and is left as it is.
fn unfinished_runs(runs: &[Run]) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for r in runs.iter().filter(|r| !r.2) {
        let id =
            r.4.split_once("/actions/runs/")
                .map(|(_, rest)| rest.split('/').next().unwrap_or(""))
                .unwrap_or("");
        if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) && !ids.iter().any(|i| i == id)
        {
            ids.push(id.to_string());
        }
    }
    ids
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
    /// Cancel one workflow run: whether GitHub took it.
    fn ci_cancel(&self, dir: &Path, (owner, repo): (&str, &str), id: &str) -> bool {
        let path = format!("repos/{owner}/{repo}/actions/runs/{id}/cancel");
        let args = ["api", "-X", "POST", &path];
        self.ci_run(dir, "gh", &args, crate::ask::MAX_ANSWER)
            .is_ok()
    }

    /// The check was stopped: cancel every workflow run of its commit that has not ended, those whose jobs have not all
    /// begun included, and say how that went. Checks of another CI, which gh cannot stop, go on unread.
    fn ci_stop_all(&self, dir: &Path, (owner, repo): (&str, &str), commit: &str) -> String {
        let path = format!("repos/{owner}/{repo}/actions/runs?head_sha={commit}&per_page=100");
        let args = ["api", &path, "--jq", WORKFLOW_RUNS_JQ];
        let (mut answered, mut asked) = (false, false);
        let mut found: Vec<String> = Vec::new();
        let mut refused: Vec<String> = Vec::new();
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
                    if *status != "completed" && !self.ci_cancel(dir, (owner, repo), id) {
                        refused.push(id.to_string());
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
                "The check was stopped. GitHub did not let Workroom stop {} of its runs, which go on there and are not read: {}.\n",
                refused.len(),
                refused.join(", ")
            )
        }
    }

    /// Stop the workflow runs of the commit that still run, once one of its checks failed: the CI's minutes and
    /// runners go to the next check. Says the names of the checks that were still running; a run that cannot be
    /// stopped (the sign-in may not allow it) runs on, and its end is not read.
    fn ci_stop_rest(&self, dir: &Path, (owner, repo): (&str, &str), runs: &[Run]) -> Vec<String> {
        for id in unfinished_runs(runs) {
            self.ci_cancel(dir, (owner, repo), &id);
        }
        runs.iter().filter(|r| !r.2).map(|r| r.1.clone()).collect()
    }

    /// One command of git or gh in the project folder, as the person, asking nothing: its output (up to `max`
    /// bytes), or why not.
    fn ci_run(&self, dir: &Path, program: &str, args: &[&str], max: u64) -> Result<String, String> {
        let env = [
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
        let out = crate::ask::ask_up_to(Path::new(program), args, CI_CALL, &env, Some(dir), max)?;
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
    /// module's words.
    pub(super) fn check_in_ci(
        &self,
        project: &Value,
        head: &str,
        key: &str,
        stop: &AtomicBool,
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
        let _ = git(&[
            "fetch",
            "--quiet",
            &remote,
            &format!("+{theirs}:{tracking}"),
        ]);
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
        let left = git(&["ls-remote", &remote, &there])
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
            let _ = git(&["push", "--quiet", &remote, &format!(":{there}")]);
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
            None => self.ci_push(&dir, &remote, &format!("{commit}:{there}")),
        };
        let commit = goes_on.unwrap_or(commit);
        if let Some(said) = refused {
            // One line for the person; all of what git and the hooks said below it.
            return CheckEnd {
                state: "error",
                exit_code: None,
                output: tail(&said, 30 * 1024),
                why: push_refused_words(&said, &remote),
            };
        }
        let mut end = self.ci_read(
            &dir,
            (&owner, &repo),
            &commit,
            &format!("to {branch} on {remote} ({url})"),
            stop,
        );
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
            CI_CALL,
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
    fn ci_read(
        &self,
        dir: &Path,
        (owner, repo): (&str, &str),
        commit: &str,
        pushed: &str,
        stop: &AtomicBool,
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
            self.ci_run(
                dir,
                "gh",
                &["api", "--paginate", &path, "--jq", jq],
                crate::ask::MAX_ANSWER,
            )
        };
        let started = std::time::Instant::now();
        let mut wait = Duration::from_secs(3);
        let mut refused = 0;
        let runs = loop {
            if stopped_within(stop, wait) {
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
            if runs.is_empty() && started.elapsed() > CI_START {
                return ended(
                    "error",
                    format!(
                        "{NO_START} within {} minutes: its CI must run on pushes to {CI_BRANCH}* branches",
                        CI_START.as_secs() / 60
                    ),
                    &said,
                );
            }
            // One run that failed decides the check: the agent hears now, not once the slowest job has ended too,
            // and what still runs of that commit is stopped.
            // A failure that only echoes a cancelled job decides nothing: the rest is waited for.
            if failed_apart(&runs).0.iter().any(|r| r.2) {
                let stopped = self.ci_stop_rest(dir, (owner, repo), &runs);
                if !stopped.is_empty() {
                    said.push_str(&format!(
                        "A check failed, so Workroom did not wait for the rest and stopped what still ran: {}.\n",
                        stopped.join(", ")
                    ));
                }
                break runs;
            }
            // A job that waits on another has no run until that one ends, so every suite must be complete too.
            if !runs.is_empty()
                && runs.iter().all(|r| r.2)
                && suites.lines().all(|s| s.trim() == "completed")
            {
                break runs;
            }
            if started.elapsed() > CI_WAIT {
                let left: Vec<&str> = runs.iter().filter(|r| !r.2).map(|r| r.1.as_str()).collect();
                return ended(
                    "error",
                    format!(
                        "the project's CI had not ended after {} minutes ({}still running)",
                        CI_WAIT.as_secs() / 60,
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
                    if !r.2 {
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
        let (state, why) = verdict(&runs);
        let (own, echoes) = failed_apart(&runs);
        if state != "failed" {
            // What was taken for a report of a cancelled check is shown, in case it failed for a reason of its own.
            said.push_str(&echoes_words(&echoes));
            return CheckEnd {
                state,
                exit_code: (state == "passed").then_some(0),
                output: said,
                why,
            };
        }
        // Only the logs of what failed by itself: a report of a cancelled check has nothing for the agent.
        for (id, name, _, conclusion, page, _) in own.iter().take(6) {
            said.push_str(&format!("\n== {name}: {conclusion} {page}\n"));
            let log = self.ci_run(
                dir,
                "gh",
                &[
                    "api",
                    &format!("repos/{owner}/{repo}/actions/jobs/{id}/logs"),
                ],
                MAX_LOG,
            );
            match log {
                Ok(log) => said.push_str(&log_words(&log)),
                Err(_) => said.push_str("(its log could not be read here; open its page)"),
            }
            said.push('\n');
        }
        said.push_str(&echoes_words(&echoes));
        let why = format!(
            "{why}{}",
            check_fix::failures_words(
                &check_fix::failures(&said),
                super::verdict::TestWords::read(&said, true).spoken
            )
        );
        ended("failed", why, &tail(&said, 30 * 1024))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
