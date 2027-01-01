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
//!   check suite with runs is complete (a job waiting on another has no run yet); a failed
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
//! not begun (its machines are all taken, or other runs go first) has no check yet: that is waited for, and the task
//! says so. [`Engine::command_time`] is for the time the checks run. Waiting for a free machine, or for other runs to
//! go first, does not count, and is given up after [`CI_LINE`] in all (`check_ci/clocks.rs`). Either time that runs out
//! ends the check with an error, and GitHub is asked to cancel the runs of the jobs that are left (where no job is, all
//! of the commit's): beside such a job, another workflow's run that has no job yet may still begin, and is not read.
//! Two more ends are errors of their own, and cancel nothing: a run that ended without a check (cancelled before it
//! began), and a question about the commit's runs that GitHub does not answer [`GH_TRIES`] times in a row (a run
//! that waits then stays in GitHub's line). GitHub (github.com) only.
//!
//! Here are the steps of a check and what the rest of the engine calls; each step is in a file of `check_ci/`: sending
//! the commit (`send.rs`), reading how its checks end (`read.rs`), what a list of them says (`runs.rs`), having them run
//! once more and stopping them (`again.rs`), the words for all that (`words.rs`), and a pull request's checks (`look.rs`).

use super::check::CheckEnd;
use super::*;

mod again;
mod clocks;
mod look;
mod read;
mod runs;
mod send;
mod words;

pub(super) use again::Again;
pub(super) use look::{CiStands, CiTime};
use send::Way;
pub(super) use words::{first_job, took_words};
use words::{took, WAITS};

/// The branch a task's commit is pushed to for its check, before the task's name (`workroom-check/t7`).
pub(super) const CI_BRANCH: &str = "workroom-check/";
/// How long a commit may have no check run before Workroom asks which runs GitHub has made of it: with none, the CI
/// does not run on the branch.
const CI_START: Duration = Duration::from_secs(4 * 60);
/// How long a commit's checks may wait in all, with none of them running: a line says nothing about the check, but a CI
/// that never gets a machine must not hold a task for ever (GitHub itself gives up after 24 hours).
const CI_LINE: Duration = Duration::from_secs(6 * 60 * 60);
/// How long a push or one gh call may take.
const CI_CALL: Duration = Duration::from_secs(300);
/// How many times in a row gh may fail to answer before the check gives up (GitHub refuses a call now and then).
const GH_TRIES: u32 = 4;

/// What a check in the project's CI tells whoever runs it, as it learns it.
pub(super) enum CiTold {
    /// The commit is on the remote: pushed by this check (None), or left there by an earlier check, whose runs this
    /// one reads on. Then: when that check made the commit, in seconds since 1970 (0 where git does not say).
    ReadsOn(Option<i64>),
    /// When the CI's verdict was there, in seconds since 1970: the end of the last of the commit's runs where every
    /// one of them has ended, or of the last failed one where a failure decided while others still ran.
    RunsEnded(i64),
    /// Nothing of the commit has run for longer than the time for a start ([`CI_START`]): GitHub has not begun its
    /// workflow run (`check::CI_NOT_BEGUN`), or what is left waits there (`check::CI_WAITS`). Each told once.
    InLine(&'static str),
    /// What the check does from now on, until its run is found; "" once one of these is over.
    Stretch(&'static str),
    /// The stretch told last has lasted long enough to be shown ([`SHOWN_AFTER`]). Can be told more than once.
    Lasts,
}

/// Since when one of them goes; None once it is over.
type Since = std::cell::Cell<Option<std::time::Instant>>;
/// How long one of them lasts before the task shows it: most are over sooner, and would only flicker by.
const SHOWN_AFTER: Duration = Duration::from_secs(5);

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

/// What a check tells on its way, and what it notes of it.
struct Telling<'a> {
    /// Hears what the check learns ([`CiTold`]).
    told: &'a dyn Fn(CiTold),
    /// How long each stretch took: goes above the output however the check ends.
    notes: std::cell::RefCell<String>,
    /// Since when the commit's run is waited for; None once that is over, and where this check reads on.
    sent: Since,
}

impl Telling<'_> {
    /// One stretch of the check: what git said, and the check's note of it, which names one that ran out of time.
    fn during(
        &self,
        stretch: &'static str,
        work: &(dyn Fn() -> Result<String, String> + Sync),
    ) -> (Result<String, String>, String) {
        (self.told)(CiTold::Stretch(stretch));
        let began = std::time::Instant::now();
        let said = lasting(self.told, work);
        (self.told)(CiTold::Stretch(""));
        let mut note = took(began.elapsed(), stretch);
        if matches!(&said, Err(e) if e.starts_with(crate::ask::NO_ANSWER)) {
            note.insert_str(0, "given up after ");
        }
        self.notes
            .borrow_mut()
            .push_str(&format!("[Workroom] {note}.\n"));
        (said, note)
    }

    /// Ends the wait for the commit's run.
    fn waited(&self) {
        if let Some(since) = self.sent.take() {
            (self.told)(CiTold::Stretch(""));
            let note = format!("[Workroom] {}.\n", took(since.elapsed(), WAITS));
            self.notes.borrow_mut().push_str(&note);
        }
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

impl Engine {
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
        let on = Telling {
            told,
            notes: std::cell::RefCell::new(String::new()),
            sent: Since::new(None),
        };
        let mut end = self
            .check_noting(project, (head, key), stop, &on)
            .unwrap_or_else(|end| end);
        end.output.insert_str(0, &on.notes.borrow());
        end
    }

    /// [`Self::check_in_ci`], which puts the notes (how long each stretch took) above the output however it ends. An
    /// error is the end of a check that came to read nothing.
    fn check_noting(
        &self,
        project: &Value,
        task: (&str, &str),
        stop: &AtomicBool,
        on: &Telling,
    ) -> Result<CheckEnd, CheckEnd> {
        let way = Way::of(project, task.1)?;
        let commit = self.ci_commit(&way, task, on)?;
        let goes_on = self.ci_goes_on(&way, &commit, on);
        if stop.load(Ordering::SeqCst) {
            return Err(self.ci_stop_unsent(&way, goes_on.as_deref()));
        }
        if goes_on.is_none() {
            self.ci_send(&way, &commit, on)?;
        }
        let reads_on = goes_on.is_some();
        let commit = goes_on.unwrap_or(commit);
        on.sent.set((!reads_on).then(std::time::Instant::now));
        if !reads_on {
            (on.told)(CiTold::Stretch(WAITS));
        }
        let git = |args: &[&str]| self.ci_run(&way.dir, "git", args, crate::ask::MAX_ANSWER);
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
        (on.told)(CiTold::ReadsOn(reads_on.then(|| made(&commit))));
        // Left there by a check that Workroom's end cut off, as a rule; also by one whose branch could not be taken
        // away. Which it was is not known here.
        let by = if reads_on {
            " by an earlier check of the same files; this check reads on what the CI runs of them, and pushed nothing"
        } else {
            ""
        };
        let mut end = self.ci_read(
            &way,
            &commit,
            &format!("to {} on {} ({}){by}", way.branch, way.remote, way.url),
            changed
                .as_deref()
                .map(|files| (files, project["id"].as_i64().unwrap_or(0))),
            stop,
            on,
        );
        on.waited();
        self.ci_why_no_start(&way, &commit, &mut end);
        // Read: the branch goes, so a task's last commit is not left on the remote. Its checks keep their pages.
        let _ = self.ci_take_away(&way);
        Ok(end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
