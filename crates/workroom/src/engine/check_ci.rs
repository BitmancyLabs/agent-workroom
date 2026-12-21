//! A project's check in its own CI, when the person asks for it (`check_ci`): instead of running the check on this
//! machine, Workroom pushes the commit to be checked to a branch of the project's remote and reads how the remote's
//! checks ended. For a project whose CI is quicker than this machine (runners side by side), or that tests what this
//! machine cannot.
//!
//! - **Pushed as the person, never as the agent.** The commit pushed has the task commit's files and the person's own
//!   git identity (`git commit-tree`, as Finish's merge is theirs), on the branch `workroom-check/tN`, written over at
//!   each check. The push runs in the project folder with the person's sign-in and their own git hooks: a pre-push
//!   check (a leak gate) still refuses what it refuses. Nothing asks a question.
//! - **Read with gh.** The commit's check runs (`gh api repos/{owner}/{repo}/commits/SHA/check-runs`), waited for until
//!   every one has ended, for [`CI_WAIT`] at most; a failed one's log, when it is a GitHub Actions job, for the lines
//!   that say a failure and its last lines.
//! - **The same result as a local check.** It is kept, shown, recorded and sent back to the agent as any check is.
//!
//! The person's CI must run on pushes to `workroom-check/*` branches; when no check starts within [`CI_START`], the
//! check could not run, and says so. GitHub only.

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
/// The ends of a check run that are not a pass.
const NOT_PASSED: [&str; 5] = [
    "failure",
    "timed_out",
    "cancelled",
    "action_required",
    "startup_failure",
];
/// The last lines kept of a failed job's log.
const LOG_LINES: usize = 25;

/// Does the project run its check in its CI?
pub(super) fn in_ci(project: &Value) -> bool {
    project["check_ci"].as_str() == Some("github")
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

/// One check of a commit: its id, name, whether it ended, how, and its page.
type Run = (i64, String, bool, String, String);

/// The checks of a commit as gh gave them.
fn runs_of(json: &str) -> Option<Vec<Run>> {
    let v: Value = serde_json::from_str(json).ok()?;
    Some(
        v["check_runs"]
            .as_array()?
            .iter()
            .map(|r| {
                (
                    r["id"].as_i64().unwrap_or(0),
                    r["name"].as_str().unwrap_or("").to_string(),
                    r["status"].as_str() == Some("completed"),
                    r["conclusion"].as_str().unwrap_or("").to_string(),
                    r["html_url"].as_str().unwrap_or("").to_string(),
                )
            })
            .collect(),
    )
}

impl Engine {
    /// One command of git or gh in the project folder, as the person, asking nothing: its output, or why not.
    fn ci_run(&self, dir: &Path, program: &str, args: &[&str]) -> Result<String, String> {
        let env = [
            ("GIT_TERMINAL_PROMPT", "0".to_string()),
            ("GCM_INTERACTIVE", "never".to_string()),
            ("GH_PROMPT_DISABLED", "1".to_string()),
            ("GH_NO_UPDATE_NOTIFIER", "1".to_string()),
        ];
        let out = crate::ask::ask(Path::new(program), args, CI_CALL, &env, Some(dir))?;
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

    /// The check of `head` (task `key`, such as `t7`) in the project's CI. See the module's words.
    pub(super) fn check_in_ci(&self, project: &Value, head: &str, key: &str) -> CheckEnd {
        let error = |why: String| CheckEnd {
            state: "error",
            exit_code: None,
            output: String::new(),
            why,
        };
        let dir = PathBuf::from(project["path"].as_str().unwrap_or(""));
        if entry::find_program("gh").is_none() {
            return error(
                "the check runs in the project's CI, which Workroom reads with gh, and gh is not on this machine's PATH"
                    .into(),
            );
        }
        let base = project["base_branch"].as_str().unwrap_or("").to_string();
        let Some((remote, url)) = worktree::push_remote(&dir, &base) else {
            return error(format!(
                "the check runs in the project's CI, and the project has no remote to push to: its {base} follows none, and it has no origin"
            ));
        };
        let branch = format!("{CI_BRANCH}{key}");
        // The commit to push: the task commit's files, by the person, on the commit it shares with the base.
        let made = (|| -> Result<String, String> {
            let tree = self.ci_run(&dir, "git", &["rev-parse", &format!("{head}^{{tree}}")])?;
            let parent = self.ci_run(&dir, "git", &["merge-base", &base, head])?;
            let message = format!(
                "Workroom check of task {key} at {}",
                &head[..head.len().min(10)]
            );
            self.ci_run(
                &dir,
                "git",
                &[
                    "commit-tree",
                    tree.trim(),
                    "-p",
                    parent.trim(),
                    "-m",
                    &message,
                ],
            )
        })();
        let commit = match made {
            Ok(c) => c.trim().to_string(),
            Err(e) => {
                return error(format!(
                    "the commit to push for the check could not be made: {e}"
                ))
            }
        };
        let refspec = format!("{commit}:refs/heads/{branch}");
        if let Err(e) = self.ci_run(
            &dir,
            "git",
            &["push", "--force", "--quiet", &remote, &refspec],
        ) {
            return error(format!(
                "the push to {remote} ({url}) for the check was refused or failed: {e}"
            ));
        }
        let mut said = format!(
            "[Workroom] The check runs in the project's CI: the commit's files were pushed as {} to {branch} on {remote} ({url}).\n",
            &commit[..commit.len().min(10)]
        );
        let path = format!("repos/{{owner}}/{{repo}}/commits/{commit}/check-runs?per_page=100");
        let started = std::time::Instant::now();
        let mut wait = Duration::from_secs(3);
        let runs = loop {
            std::thread::sleep(wait);
            wait = (wait * 2).min(Duration::from_secs(20));
            let runs = match self
                .ci_run(&dir, "gh", &["api", &path])
                .map(|j| runs_of(&j))
            {
                Ok(Some(r)) => r,
                Ok(None) => {
                    return error("gh's answer about the commit's checks could not be read".into())
                }
                // GitHub refuses a connection now and then: asked again at the next turn of the loop.
                Err(_) if started.elapsed() < CI_WAIT => continue,
                Err(e) => return error(format!("the commit's checks could not be read: {e}")),
            };
            if runs.is_empty() && started.elapsed() > CI_START {
                return error(format!(
                    "no check of the project's CI started on {branch} within {} minutes: its CI must run on pushes to {CI_BRANCH}* branches",
                    CI_START.as_secs() / 60
                ));
            }
            if !runs.is_empty() && runs.iter().all(|r| r.2) {
                break runs;
            }
            if started.elapsed() > CI_WAIT {
                let left: Vec<&str> = runs.iter().filter(|r| !r.2).map(|r| r.1.as_str()).collect();
                return CheckEnd {
                    state: "failed",
                    exit_code: None,
                    output: said,
                    why: format!(
                        "the project's CI had not ended after {} minutes ({} still running)",
                        CI_WAIT.as_secs() / 60,
                        left.join(", ")
                    ),
                };
            }
        };
        let failed: Vec<&Run> = runs
            .iter()
            .filter(|r| NOT_PASSED.contains(&r.3.as_str()))
            .collect();
        said.push_str(&format!(
            "{} checks ran: {}\n",
            runs.len(),
            runs.iter()
                .map(|r| format!("{} {}", r.1, if r.3.is_empty() { "ended" } else { &r.3 }))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        for (id, name, _, conclusion, page) in failed.iter().take(6) {
            said.push_str(&format!("\n== {name}: {conclusion} {page}\n"));
            let log = self.ci_run(
                &dir,
                "gh",
                &[
                    "api",
                    &format!("repos/{{owner}}/{{repo}}/actions/jobs/{id}/logs"),
                ],
            );
            match log {
                Ok(log) => said.push_str(&log_words(&log)),
                Err(_) => said.push_str("(its log could not be read here; open its page)"),
            }
            said.push('\n');
        }
        if failed.is_empty() {
            return CheckEnd {
                state: "passed",
                exit_code: Some(0),
                output: said,
                why: String::new(),
            };
        }
        let names: Vec<&str> = failed.iter().map(|r| r.1.as_str()).collect();
        let why = format!(
            "in the project's CI, {} of {} checks did not pass ({}){}",
            failed.len(),
            runs.len(),
            names.join(", "),
            check_fix::failures_words(&check_fix::failures(&said))
        );
        CheckEnd {
            state: "failed",
            exit_code: None,
            output: tail(&said, 30 * 1024),
            why,
        }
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
    fn the_checks_of_a_commit_are_read_from_ghs_answer() {
        let j = r#"{"total_count":2,"check_runs":[{"id":5,"name":"page (1 of 3)","status":"completed","conclusion":"failure","html_url":"https://x/5"},{"id":6,"name":"flow","status":"in_progress","conclusion":null}]}"#;
        let runs = runs_of(j).unwrap();
        assert_eq!(
            runs[0],
            (
                5,
                "page (1 of 3)".into(),
                true,
                "failure".into(),
                "https://x/5".into()
            )
        );
        assert!(!runs[1].2 && runs[1].3.is_empty());
        assert!(runs_of("not json").is_none());
        assert!(in_ci(&json!({"check_ci": "github"})) && !in_ci(&json!({})));
    }
}
