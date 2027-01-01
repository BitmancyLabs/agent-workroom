//! Area: Checks.
//!
//! Reading how the CI's checks of a pushed commit end ([`Engine::ci_read`]): one look after another until they decide.
//! What the looks remember is in [`SoFar`]; each thing a look can find is a function of [`Reading`] that says what comes
//! next ([`Next`]).

use super::again::{key_lacks, Again};
use super::clocks::{stand_of, Clocks};
use super::runs::{echoes_words, failed_apart, not_again, runs_made, runs_of, verdict};
use super::runs::{workflow_runs, Run, Stage, FAILED, RUNS_JQ, SUITES_JQ, WORKFLOW_RUNS_JQ};
use super::send::Way;
use super::words::{kept_of, line_over_words, log_words, minutes, ENDED_BARE, NOT_BEGUN, NO_START};
use super::*;

/// The most of a failed job's log read: a long log's failures are often at its end.
const MAX_LOG: u64 = 32 << 20;

/// What the reading of a commit's checks remembers between two looks.
struct SoFar {
    /// The check's output.
    said: String,
    /// How long the checks ran, and how long they only waited.
    clocks: Clocks,
    /// How long until the next look.
    wait: Duration,
    /// How many times in a row gh could not say how the checks stand.
    refused: u32,
    /// With `again`: the failed checks whose logs are in `said` already,
    read: Vec<i64>,
    /// and where those begin and end,
    logs: (usize, usize),
    /// whether one of them is not to run once more,
    not: bool,
    /// what was asked to,
    once: Option<Again>,
    /// and whether GitHub says that an earlier reading asked (Workroom restarted meanwhile).
    earlier: bool,
    /// A run that GitHub has made and not begun: whether that was said (once),
    noted: bool,
    /// whether it was said that what is left waits (once),
    line_told: bool,
    /// how often gh could not say which runs there are,
    runs_refused: u32,
    /// and whether the runs were found ended with no check at the look before.
    ended_bare: bool,
    /// The checks that still ran when one failed and could not be stopped: they may go on in the project's CI.
    goes_on: Vec<i64>,
}

/// What comes after a look whose runs do not decide the check.
enum Next {
    /// Look again, after the wait.
    Look,
    /// The check ends so.
    Ends(CheckEnd),
}

/// What a reading goes by, the same at each look.
struct Reading<'a> {
    engine: &'a Engine,
    way: &'a Way,
    /// The pushed commit.
    commit: &'a str,
    /// The files the commit changed and the project's number, where what failed is run once more.
    again: Option<(&'a [String], i64)>,
    on: &'a Telling<'a>,
    /// How long a commit may have no check, how long its checks may run, and how long they may wait for that.
    start: Duration,
    whole: Duration,
    line: Duration,
}

fn ended(state: &'static str, why: String, said: &str) -> CheckEnd {
    CheckEnd {
        state,
        exit_code: None,
        output: said.to_string(),
        why,
    }
}

fn names_at(runs: &[Run], stage: Stage) -> Vec<&str> {
    let at = runs.iter().filter(|r| r.2 == stage);
    at.map(|r| r.1.as_str()).collect()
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
    /// How the CI's checks of the pushed `commit` ended, read from its repository with gh; `pushed` says where it went.
    /// With `again`, the files the commit changed and the project's number, a failure that names none of them does not
    /// end the check: once every check has ended, GitHub is asked to run what failed once more, and the second time
    /// decides. What failed the first time stays in the check's reason, and its lines in the output of a check that passed then.
    pub(super) fn ci_read(
        &self,
        way: &Way,
        commit: &str,
        pushed: &str,
        again: Option<(&[String], i64)>,
        stop: &AtomicBool,
        on: &Telling,
    ) -> CheckEnd {
        let mut so_far = SoFar::new(format!(
            "[Workroom] The check runs in the project's CI: the commit's files were pushed as {} {pushed}.\n",
            &commit[..commit.len().min(10)]
        ));
        // A test looks more often than every 3 to 20 seconds, and takes a shorter time for a start.
        let most = crate::test_hooks::number(test_hook!("WORKROOM_TEST_CI_LOOK_MS"))
            .map(Duration::from_millis);
        let start = crate::test_hooks::number(test_hook!("WORKROOM_TEST_CI_START_MS"))
            .map_or(CI_START, Duration::from_millis);
        let whole = crate::test_hooks::number(test_hook!("WORKROOM_TEST_CI_WAIT_MS"))
            .map_or_else(|| self.command_time(), Duration::from_millis);
        let line = time_of(test_hook!("WORKROOM_TEST_CI_LINE_MS"), CI_LINE);
        let reading = Reading {
            engine: self,
            way,
            commit,
            again,
            on,
            start,
            whole,
            line,
        };
        let runs = loop {
            let wait = so_far.wait;
            if stopped_within(stop, most.map_or(wait, |m: Duration| wait.min(m))) {
                return reading.stopped(so_far);
            }
            match reading.look(&mut so_far) {
                Ok(runs) => break runs,
                Err(Next::Look) => {}
                Err(Next::Ends(end)) => return end,
            }
        };
        reading.end(so_far, &runs)
    }

    /// A failed check's line for the check's output, and what its log says failed (None: the log could not be read).
    /// `gh`: the program that is asked, and the sign-in it uses in place of its own.
    pub(super) fn ci_failed_words(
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
}

impl SoFar {
    fn new(said: String) -> SoFar {
        SoFar {
            said,
            clocks: Clocks::new(std::time::Instant::now()),
            wait: Duration::from_secs(3),
            refused: 0,
            read: Vec::new(),
            logs: (0, 0),
            not: false,
            once: None,
            earlier: false,
            noted: false,
            line_told: false,
            runs_refused: 0,
            ended_bare: false,
            goes_on: Vec::new(),
        }
    }

    /// The check's reason, with what is said of a first time where this was the second.
    ///
    /// Said in the check's reason, so a test that fails now and then stays in sight. A reading that began after
    /// the ask (Workroom restarted meanwhile) knows from GitHub that a passed check was run once more, not which
    /// of its checks they were.
    fn second_time(&self, state: &str, why: String) -> String {
        let before = match &self.once {
            Some(a) => Some(format!(
                "{}, and the project's CI ran {} once more",
                a.first_time(),
                if a.failed.len() == 1 { "it" } else { "them" }
            )),
            None => self.earlier.then(|| {
                "some checks did not pass and were run once more (which they were is on the run's page)"
                    .to_string()
            }),
        };
        match (&before, state) {
            (Some(b), "passed") => format!("only the second time. The first time, {b}"),
            (Some(b), _) => format!("{why}. That was the second time: the first time, {b}"),
            (None, _) => why,
        }
    }
}

impl Reading<'_> {
    /// One look at the commit's checks: its runs when they decide the check, else what comes next.
    fn look(&self, so_far: &mut SoFar) -> Result<Vec<Run>, Next> {
        so_far.wait = (so_far.wait * 2).min(Duration::from_secs(20));
        let asked = self.asked();
        self.is_there(&asked);
        let (runs, suites) = self.answered(so_far, asked)?;
        let stand = stand_of(&runs);
        so_far.clocks.look(std::time::Instant::now(), stand);
        if runs.is_empty() && so_far.once.is_none() && so_far.clocks.waiting > self.start {
            return Err(self.no_check_yet(so_far));
        }
        // One run that failed decides the check: the agent hears now, not once the slowest job has ended too,
        // and what still runs of that commit is stopped.
        // A failure that only echoes a cancelled job decides nothing: the rest is waited for.
        let failed: Vec<Run> = failed_apart(&runs)
            .0
            .into_iter()
            .filter(|r| r.2.ended())
            .cloned()
            .collect();
        if self.decides(so_far, &failed) {
            self.stop_rest(so_far, &runs, ("A check failed", "still ran"));
            return Ok(runs);
        }
        // A job that waits on another has no run until that one ends, so every suite must be complete too.
        if stand.ended()
            && suites.lines().all(|s| s.trim() == "completed")
            && self.all_ended(so_far, &runs, &failed)?
        {
            return Ok(runs);
        }
        if so_far.clocks.over(stand, self.whole, self.line) {
            return Err(match stand {
                Stage::Runs => self.time_over(so_far, &runs),
                _ => self.line_over(so_far, &runs),
            });
        }
        // Said once, and not of a run that the task has said is not begun while that is so: no job was seen to run,
        // and none has ended (a short one does between two looks).
        let ran = !so_far.clocks.running.is_zero() || runs.iter().any(|r| r.2.ended());
        let known = so_far.line_told || (so_far.noted && !ran);
        if so_far.clocks.this_wait > self.start && !known {
            so_far.line_told = true;
            (self.on.told)(CiTold::InLine(check::CI_WAITS));
        }
        Err(Next::Look)
    }

    /// gh's answer about the commit's checks: `what` of them, by `jq`.
    fn gh(&self, what: &str, jq: &str) -> Result<String, String> {
        let (engine, dir, commit) = (self.engine, &*self.way.dir, self.commit);
        let (owner, repo) = self.way.at();
        let path = format!("repos/{owner}/{repo}/commits/{commit}/{what}?per_page=100");
        let args = ["api", "--paginate", &path, "--jq", jq];
        lasting(self.on.told, || {
            engine.ci_run(dir, "gh", &args, crate::ask::MAX_ANSWER)
        })
    }

    /// The commit's checks now, and how far its suites are.
    fn asked(&self) -> Result<(Vec<Run>, String), String> {
        self.gh("check-runs", RUNS_JQ).and_then(|lines| {
            let runs = runs_of(&lines).ok_or_else(|| {
                format!(
                    "gh's answer about the commit's checks could not be read: {}",
                    clip(&lines, 300)
                )
            })?;
            let suites = self.gh("check-suites", SUITES_JQ)?;
            Ok((runs, suites))
        })
    }

    /// Tells that the wait for the commit's run is over, once a check of it is there, or that it lasts.
    fn is_there(&self, asked: &Result<(Vec<Run>, String), String>) {
        if let Some(since) = self.on.sent.get() {
            if matches!(asked, Ok((runs, _)) if !runs.is_empty()) {
                self.on.waited();
            } else if since.elapsed()
                >= time_of(test_hook!("WORKROOM_TEST_CI_SHOWN_MS"), SHOWN_AFTER)
            {
                (self.on.told)(CiTold::Lasts);
            }
        }
    }

    /// What was answered, without what is read no more; where GitHub's answer could not be read, what comes next.
    fn answered(
        &self,
        so_far: &mut SoFar,
        asked: Result<(Vec<Run>, String), String>,
    ) -> Result<(Vec<Run>, String), Next> {
        let (owner, repo) = self.way.at();
        let (mut runs, suites) = match asked {
            Ok(got) => {
                so_far.refused = 0;
                got
            }
            Err(e) => {
                so_far.refused += 1;
                let (refused, said) = (so_far.refused, &so_far.said);
                if refused >= GH_TRIES {
                    return Err(Next::Ends(ended("error", format!("the commit's checks could not be read from {owner}/{repo} ({refused} tries)"), &format!("{said}{e}\n"))));
                }
                return Err(Next::Look);
            }
        };
        if let Some(a) = &so_far.once {
            // What failed the first time is read no more, should GitHub's list still hold it.
            runs.retain(|r| !a.old.contains(&r.0));
        }
        Ok((runs, suites))
    }

    /// No check yet. A workflow run that GitHub has made and not begun has none: its machines are all
    /// taken, or other runs go first. That is waited for, as a job without a machine is.
    fn no_check_yet(&self, so_far: &mut SoFar) -> Next {
        let (owner, repo) = self.way.at();
        let made = match self
            .engine
            .ci_runs_made(&self.way.dir, (owner, repo), self.commit)
        {
            Ok(made) => {
                so_far.runs_refused = 0;
                made
            }
            // Not known is not "none": asked again at the next look, a few times.
            Err(e) => {
                so_far.runs_refused += 1;
                let (runs_refused, said) = (so_far.runs_refused, &so_far.said);
                if runs_refused >= GH_TRIES {
                    return Next::Ends(ended("error", format!("the commit's runs could not be read from {owner}/{repo} ({runs_refused} tries)"), &format!("{said}{e}\n")));
                }
                return Next::Look;
            }
        };
        if made.is_empty() {
            return Next::Ends(ended(
                "error",
                format!(
                    "{NO_START} within {}: its CI must run on pushes to {CI_BRANCH}* branches",
                    minutes(self.start)
                ),
                &so_far.said,
            ));
        }
        let waiting: Vec<&str> = made
            .iter()
            .filter(|(_, ended)| !ended)
            .map(|(id, _)| id.as_str())
            .collect();
        if waiting.is_empty() {
            // Every run of the commit has ended and none left a check. One more look first: the list of
            // checks can be behind the run.
            if !so_far.ended_bare {
                so_far.ended_bare = true;
                return Next::Look;
            }
            return Next::Ends(ended("error", ENDED_BARE.into(), &so_far.said));
        }
        so_far.ended_bare = false;
        if !so_far.noted {
            so_far.noted = true;
            so_far.said.push_str(NOT_BEGUN);
            (self.on.told)(CiTold::InLine(check::CI_NOT_BEGUN));
            return Next::Look;
        }
        if so_far.clocks.waiting > self.line {
            return self.given_up(so_far, &waiting);
        }
        Next::Look
    }

    /// Given up: the run goes too, so that it holds no later check of the branch.
    fn given_up(&self, so_far: &SoFar, waiting: &[&str]) -> Next {
        let at = self.way.at();
        let refused: Vec<String> = waiting
            .iter()
            .filter_map(|id| self.engine.ci_cancel(&self.way.dir, at, id).err())
            .collect();
        let lacks = refused.iter().find_map(|e| key_lacks(e, at));
        Next::Ends(ended(
            "error",
            format!(
                "the project's CI had not begun the commit's run after {}: it waited there for a free machine, or behind other runs that go first. {}{}",
                minutes(self.line),
                if refused.is_empty() {
                    "Workroom stopped the run there"
                } else {
                    "Workroom could not stop the run there, so it may still begin; it is not read"
                },
                lacks.map_or(String::new(), |l| format!(". {}", l.trim_end_matches('.')))
            ),
            &so_far.said,
        ))
    }

    /// Whether what `failed` decides the check now.
    ///
    /// The first time, with `again`: a failure decides now when its lines name a file the commit changed, and
    /// when they could not be read (a check of another CI has no log here) or were not all read: then nothing
    /// says it is not the change's.
    fn decides(&self, so_far: &mut SoFar, failed: &[Run]) -> bool {
        let mut decides = !failed.is_empty();
        if let (Some((files, _)), None, true) = (self.again, &so_far.once, decides) {
            let new: Vec<&Run> = failed
                .iter()
                .filter(|r| !so_far.read.contains(&r.0))
                .take(6)
                .collect();
            for run in new {
                let gh = (&*self.way.dir, ("gh", None));
                let (line, words) = self.engine.ci_failed_words(gh, self.way.at(), run);
                if so_far.read.is_empty() {
                    so_far.logs.0 = so_far.said.len();
                }
                so_far.said.push_str(&line);
                so_far.said.push_str(
                    words
                        .as_deref()
                        .unwrap_or("(its log could not be read here; open its page)"),
                );
                so_far.said.push('\n');
                so_far.read.push(run.0);
                if let (false, Some(why)) = (so_far.not, not_again(&run.1, words.as_deref(), files))
                {
                    so_far.not = true;
                    so_far.said.push_str(&why);
                }
            }
            decides = so_far.not || failed.iter().any(|r| !so_far.read.contains(&r.0));
        }
        decides
    }

    /// It is decided, `why` says by what: what has not ended of the commit is stopped.
    fn stop_rest(&self, so_far: &mut SoFar, runs: &[Run], why: (&str, &str)) {
        let at = self.way.at();
        let rest = self.engine.ci_stop_rest(&self.way.dir, at, runs);
        so_far.said.push_str(&rest.words(at, why));
        so_far.goes_on = rest.goes_on.into_iter().map(|(id, _)| id).collect();
    }

    /// Everything in the list has ended: whether that is the last word. What failed is asked to run once more here.
    ///
    /// With `again` the list is not enough. GitHub takes the ask at once and begins a moment later, what
    /// passed the first time is in the list as ended from the start, and what waits on a job that runs
    /// once more has no run until that one ends. So each workflow run is asked which time it runs and
    /// whether it has ended.
    fn all_ended(&self, so_far: &mut SoFar, runs: &[Run], failed: &[Run]) -> Result<bool, Next> {
        let ids = match (&so_far.once, self.again) {
            (Some(a), _) => a.runs.clone(),
            (None, Some(_)) => workflow_runs(runs.iter()),
            (None, None) => Vec::new(),
        };
        let gh = (&*self.way.dir, ("gh", None));
        let times = self.engine.ci_times(gh, self.way.at(), &ids);
        if let Some(a) = &so_far.once {
            // Asked in this reading.
            return Ok(a.over(&times, runs));
        }
        if times.iter().any(|t| t.is_some_and(|(_, over)| !over)) {
            // Asked by an earlier reading, and not begun or not over: the list is not the last word yet.
            return Ok(false);
        }
        if failed.is_empty() {
            so_far.earlier = times.iter().any(|t| t.is_some_and(|(n, _)| n > 1));
            return Ok(true);
        }
        // No line of it names a changed file: once more, when this was the first time and GitHub takes
        // the ask.
        let project_id = self.again.map_or(0, |(_, id)| id);
        let asked = self
            .engine
            .ci_ask_again(project_id, gh, self.way.at(), runs, &times);
        match asked {
            Ok(a) => {
                so_far.logs.1 = so_far.said.len();
                let it = if a.failed.len() == 1 { "it" } else { "them" };
                so_far.said.push_str(&format!(
                    "{}. No line of {it} names a file this commit changes, so the project's CI was asked to run {it} once more, as the project's settings say.\n",
                    a.first_time(),
                ));
                so_far.once = Some(a);
                so_far.wait = Duration::from_secs(3);
                Err(Next::Look)
            }
            Err(why_not) => {
                so_far.said.push_str(&why_not);
                Ok(true)
            }
        }
    }

    /// The time for the checks to run is over, and one still runs.
    fn time_over(&self, so_far: &mut SoFar, runs: &[Run]) -> Next {
        let why = ("The check ran for as long as it may", "had not ended");
        self.stop_rest(so_far, runs, why);
        let why = format!(
            "the project's CI had not ended after {} of running ({} still running)",
            minutes(self.whole),
            names_at(runs, Stage::Runs).join(", ")
        );
        Next::Ends(ended("error", why, &so_far.said))
    }

    /// The time to wait for a machine is over, and nothing runs.
    fn line_over(&self, so_far: &mut SoFar, runs: &[Run]) -> Next {
        let left = names_at(runs, Stage::Waits);
        if left.is_empty() {
            // What is still to come has no check yet, so it is found by the commit's runs.
            let (dir, at) = (&self.way.dir, self.way.at());
            let stopped = self.engine.ci_stop_all(dir, at, self.commit);
            so_far.said.push_str(&stopped);
        } else {
            let why = ("No machine was free for too long", "still waited");
            self.stop_rest(so_far, runs, why);
        }
        let why = line_over_words(&left, self.line);
        Next::Ends(ended("error", why, &so_far.said))
    }

    /// The check was stopped while it read.
    fn stopped(&self, mut so_far: SoFar) -> CheckEnd {
        self.on.waited();
        let (dir, at) = (&self.way.dir, self.way.at());
        let stopped = self.engine.ci_stop_all(dir, at, self.commit);
        so_far.said.push_str(&stopped);
        // Whoever stopped it says why (`check::Stop`).
        ended("error", "it was stopped".into(), &so_far.said)
    }

    /// How the check ends, by the `runs` that decided it.
    fn end(&self, mut so_far: SoFar, runs: &[Run]) -> CheckEnd {
        so_far.said.push_str(&ran_words(runs, &so_far.goes_on));
        // For the time of a check that read on what an earlier one began: Workroom may have been away for longer
        // than the runs took, so the time it reads them at says nothing.
        let all_ended = runs.iter().all(|r| r.2.ended());
        let decided = |r: &&Run| all_ended || (r.2.ended() && FAILED.contains(&r.3.as_str()));
        if let Some(at) = runs.iter().filter(decided).map(|r| r.5 .1).max() {
            if at > 0 {
                (self.on.told)(CiTold::RunsEnded(at));
            }
        }
        let (state, why) = verdict(runs);
        let (own, echoes) = failed_apart(runs);
        if state != "failed" {
            // What was taken for a report of a cancelled check is shown, in case it failed for a reason of its own.
            so_far.said.push_str(&echoes_words(&echoes));
            return CheckEnd {
                state,
                exit_code: (state == "passed").then_some(0),
                why: so_far.second_time(state, why),
                output: so_far.said,
            };
        }
        // Only the logs of what failed by itself: a report of a cancelled check has nothing for the agent.
        // Failed the second time too: the first time's lines go, so that what failed is read from the second time's
        // alone, in the reason and wherever the output is read for it.
        if so_far.once.is_some() {
            let (from, to) = so_far.logs;
            so_far.said.replace_range(from..to, "");
        }
        // Those read while the others still ran are in `said` already.
        for run in own.iter().filter(|r| !so_far.read.contains(&r.0)).take(6) {
            let gh = (&*self.way.dir, ("gh", None));
            let (line, words) = self.engine.ci_failed_words(gh, self.way.at(), run);
            so_far.said.push_str(&line);
            so_far.said.push_str(
                words
                    .as_deref()
                    .unwrap_or("(its log could not be read here; open its page)"),
            );
            so_far.said.push('\n');
        }
        so_far.said.push_str(&echoes_words(&echoes));
        let why = format!(
            "{why}{}",
            check_fix::failures_words(
                &check_fix::failures(&so_far.said),
                crate::engine::verdict::TestWords::read(&so_far.said, true).spoken
            )
        );
        let why = so_far.second_time(state, why);
        ended("failed", why, &kept_of(&redact(&so_far.said)))
    }
}

/// The line that names the commit's checks and how each ended; `goes_on`: those that could not be stopped.
fn ran_words(runs: &[Run], goes_on: &[i64]) -> String {
    format!(
        "{} checks ran: {}\n",
        runs.len(),
        runs.iter()
            .map(|r| format!(
                "{} {}",
                r.1,
                if !r.2.ended() && goes_on.contains(&r.0) {
                    "not waited for"
                } else if !r.2.ended() {
                    "stopped"
                } else if r.3.is_empty() {
                    "ended"
                } else {
                    &r.3
                }
            ))
            .collect::<Vec<_>>()
            .join(", ")
    )
}
