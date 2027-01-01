//! Area: Checks.
//!
//! Sending the commit to check: where it goes ([`Way`]), the commit that is made, what an earlier check left there, and
//! the push.

use super::check::tail;
use super::words::{push_refused_words, ASKS, CLEARS, GETS, MAX_SAID, NO_START, SENDS};
use super::*;

/// Where a check's commit goes.
pub(super) struct Way {
    /// The project's folder, in which git and gh run.
    pub(super) dir: PathBuf,
    /// The project's base branch.
    base: String,
    /// The remote, its address, and the repository's owner and name in that.
    pub(super) remote: String,
    pub(super) url: String,
    owner: String,
    repo: String,
    /// The branch the commit is pushed to, by its short name and whole.
    pub(super) branch: String,
    there: String,
}

/// A check that could not run.
fn error(why: String) -> CheckEnd {
    CheckEnd {
        state: "error",
        exit_code: None,
        output: String::new(),
        why,
    }
}

impl Way {
    /// Where the commit of task `key` goes; how the check ends where it can go nowhere.
    pub(super) fn of(project: &Value, key: &str) -> Result<Way, CheckEnd> {
        let dir = PathBuf::from(project.folder());
        if entry::find_program("gh").is_none() {
            return Err(error(
                "the check runs in the project's CI, which Workroom reads with gh, and gh is not on this machine's PATH"
                    .into(),
            ));
        }
        let base = project.base_branch().to_string();
        if !publish::plain(&base) {
            return Err(error(
                "the project's base branch has a name that cannot be pushed safely".into(),
            ));
        }
        let Some((remote, url)) = worktree::push_remote(&dir, &base) else {
            return Err(error(format!(
                "the check runs in the project's CI, and the project has no remote to push to: its {base} follows none, and it has no origin"
            )));
        };
        let Some((owner, repo)) = github_repo(&url) else {
            return Err(error(format!(
                "the check runs in the project's CI on GitHub, and the project's remote {remote} ({url}) is not a repository on github.com: nothing was pushed"
            )));
        };
        let branch = format!("{CI_BRANCH}{key}");
        let there = format!("refs/heads/{branch}");
        Ok(Way {
            dir,
            base,
            remote,
            url,
            owner,
            repo,
            branch,
            there,
        })
    }

    /// The repository's owner and name.
    pub(super) fn at(&self) -> (&str, &str) {
        (&self.owner, &self.repo)
    }
}

impl Engine {
    /// The commit to push: the task commit's files, by the person, on the commit it shares with the remote's base
    /// (as last fetched, and fetched now when it can be), never the local base: commits of the local base not on
    /// the remote (a Finish not yet pushed, the agent's turns merged in) would go along with the push, each a
    /// commit the person's pre-push check judges, and the person never meant to push. Only the files go.
    pub(super) fn ci_commit(
        &self,
        way: &Way,
        (head, key): (&str, &str),
        on: &Telling,
    ) -> Result<String, CheckEnd> {
        let git = |args: &[&str]| self.ci_run(&way.dir, "git", args, crate::ask::MAX_ANSWER);
        let (base, remote) = (&way.base, &way.remote);
        let (theirs, tracking) = match worktree::upstream_of(&way.dir, base) {
            Some(up) if up.remote == *remote => (up.branch, up.tracking),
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
        let newest = format!("+{theirs}:{tracking}");
        let _ = on.during(GETS, &|| git(&["fetch", "--quiet", remote, &newest]));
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
        match made {
            Ok((_, workflows)) if !workflows.is_empty() => {
                let files: Vec<&str> = workflows.lines().take(5).collect();
                Err(error(format!(
                    "the commit changes .github/ ({}), which decides what the project's CI runs and gives a run, so it was not pushed to CI: \
                     check it on this machine (turn off running the check in CI) or undo that change",
                    files.join(", ")
                )))
            }
            Ok((c, _)) => Ok(c),
            // What git said goes below the line, not in it.
            Err(e) => Err(CheckEnd {
                output: e,
                ..error("the commit to push for the check could not be made".into())
            }),
        }
    }

    /// The commit an earlier check left on the branch, where its runs are this check's too.
    /// A check that Workroom's end cut off (an update restarts it) left its branch there, and its runs went on. The
    /// same files on the same base: those runs are this check's, and are read. Anything else goes first.
    pub(super) fn ci_goes_on(&self, way: &Way, commit: &str, on: &Telling) -> Option<String> {
        let git = |args: &[&str]| self.ci_run(&way.dir, "git", args, crate::ask::MAX_ANSWER);
        let left = on
            .during(ASKS, &|| git(&["ls-remote", &way.remote, &way.there]))
            .0
            .ok()
            .and_then(|said| said.split_whitespace().next().map(str::to_string));
        let what = |c: &str| {
            git(&["rev-parse", "--verify", "--quiet", &format!("{c}^{{tree}}")])
                .and_then(|tree| Ok(tree + &git(&["rev-parse", &format!("{c}^@")])?))
                .ok()
        };
        let made = what(commit);
        let goes_on = left.clone().filter(|c| made.is_some() && what(c) == made);
        if left.is_some() && goes_on.is_none() {
            let _ = on.during(CLEARS, &|| self.ci_take_away(way));
        }
        goes_on
    }

    /// Takes the branch away from the remote.
    pub(super) fn ci_take_away(&self, way: &Way) -> Result<String, String> {
        let gone = format!(":{}", way.there);
        let args = ["push", "--quiet", &way.remote, &gone];
        self.ci_run(&way.dir, "git", &args, crate::ask::MAX_ANSWER)
    }

    /// The check was stopped before it pushed anything: the runs of an earlier check that it would have read on
    /// (`goes_on`) are stopped too, and their branch goes.
    pub(super) fn ci_stop_unsent(&self, way: &Way, goes_on: Option<&str>) -> CheckEnd {
        let Some(theirs) = goes_on else {
            return error("it was stopped before anything was pushed to the project's CI".into());
        };
        let output = self.ci_stop_all(&way.dir, way.at(), theirs);
        let _ = self.ci_take_away(way);
        CheckEnd {
            output,
            ..error("it was stopped".into())
        }
    }

    /// Sends the commit to its branch; how the check ends where the push was refused.
    pub(super) fn ci_send(&self, way: &Way, commit: &str, on: &Telling) -> Result<(), CheckEnd> {
        let (sent, note) = on.during(SENDS, &|| {
            self.ci_push(&way.dir, &way.remote, &format!("{commit}:{}", way.there))
                .map_or(Ok(String::new()), Err)
        });
        let Err(said) = sent else {
            return Ok(());
        };
        // One line for the person; all of what git and the hooks said below it.
        Err(CheckEnd {
            state: "error",
            exit_code: None,
            output: tail(&said, MAX_SAID),
            why: if said.starts_with(crate::ask::NO_ANSWER) {
                note
            } else {
                push_refused_words(&said, &way.remote)
            },
        })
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

    /// Says more of a check whose CI never started.
    /// GitHub runs the workflows of the pushed commit itself: a task branched before its base's CI ran on these
    /// branches has workflows that do not, and only bringing the base in (Update) changes that.
    pub(super) fn ci_why_no_start(&self, way: &Way, commit: &str, end: &mut CheckEnd) {
        let git = |args: &[&str]| self.ci_run(&way.dir, "git", args, crate::ask::MAX_ANSWER);
        if end.why.starts_with(NO_START) {
            let named = git(&[
                "grep",
                "-l",
                "-F",
                "workroom-check",
                commit,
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
    }
}
