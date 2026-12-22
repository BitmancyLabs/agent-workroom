//! The line an agent's own runs of a check stand in (`run_check`, `check_fix.rs`): one line for each task.
//!
//! A run may take minutes, and an agent program may send nothing else while a call of its is open: Claude Code runs a
//! call of a tool that is not marked as only reading alone, and holds back every call after it (measured with 2.1.354,
//! docs/architecture.md). So a run does not belong to the call that asked for it. It goes on by itself; the call comes
//! back after [`HELD`] at the latest, with the run's number, and `wait_for` gives the result.
//!
//! Two runs of one task use the same folders (`checks/aN`, `check-builds/aN`), so they go one after the other, in the
//! order they were asked for. Runs of different tasks have nothing to do with each other.
//!
//! All of it is kept in memory: a restart of Workroom ends the runs, and with them the line.

use super::*;
use std::collections::VecDeque;
use std::sync::Condvar;
use std::time::Instant;

/// How long a call stays open for something that may take longer, before it comes back without it: long enough for a
/// short command to give its result at once, short enough that what the agent asked for beside it hardly waits.
pub(super) const HELD: Duration = Duration::from_secs(3);
/// The most runs of one task that may wait behind the one that goes.
pub(super) const MOST_WAITING: usize = 4;
/// How many ended runs of a task keep their result for `wait_for`.
const KEPT: usize = 8;
/// How often a waiting call looks whether its program still waits.
const LOOK: Duration = Duration::from_millis(250);

/// How a run ended: what the agent is told, and the word for it (`passed`, `failed`, `error`, `dropped`; a
/// quick check's are `nothing`, `found`, `error` and `dropped`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct End {
    pub text: String,
    pub state: &'static str,
}

#[derive(Debug)]
enum Stage {
    Waiting,
    /// It goes since then; and since when it has the work copied, so that a change to it no longer reaches the run.
    Going {
        since: Instant,
        copied: Option<Instant>,
    },
    Ended(End),
}

#[derive(Debug)]
struct Run {
    n: i64,
    command: String,
    /// The project's quick check (`quick_check.rs`), not a check.
    quick: bool,
    stage: Stage,
}

#[derive(Debug, Default)]
struct Line {
    last: i64,
    runs: VecDeque<Run>,
}

/// What a look at a run finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Seen {
    Ended(End),
    /// It goes, for so many seconds.
    Going(u64),
    /// It waits for run `behind`, which goes for `secs` seconds; `between` more runs are to go first.
    Waiting {
        behind: i64,
        command: String,
        secs: u64,
        between: usize,
    },
    /// No such run is known.
    Unknown,
}

/// The lines of all tasks.
#[derive(Debug, Default)]
pub(super) struct Lines {
    lines: Mutex<HashMap<i64, Line>>,
    moved: Condvar,
}

impl Line {
    fn seen(&self, n: i64) -> Seen {
        let Some(at) = self.runs.iter().position(|r| r.n == n) else {
            return Seen::Unknown;
        };
        match &self.runs[at].stage {
            Stage::Ended(end) => Seen::Ended(end.clone()),
            Stage::Going { since, .. } => Seen::Going(since.elapsed().as_secs()),
            Stage::Waiting => {
                let ahead = self.runs.iter().take(at);
                let between = ahead
                    .clone()
                    .filter(|r| matches!(r.stage, Stage::Waiting))
                    .count();
                let mut ahead = ahead;
                ahead
                    .find_map(|r| match r.stage {
                        Stage::Going { since, .. } => Some(Seen::Waiting {
                            behind: r.n,
                            command: r.command.clone(),
                            secs: since.elapsed().as_secs(),
                            between,
                        }),
                        _ => None,
                    })
                    // The first of the line always goes (`next`), so there is one ahead of a run that waits.
                    .unwrap_or(Seen::Unknown)
            }
        }
    }

    /// The first run that waits goes, when none does; and the oldest results are let go.
    fn next(&mut self) {
        if !self
            .runs
            .iter()
            .any(|r| matches!(r.stage, Stage::Going { .. }))
        {
            if let Some(r) = self
                .runs
                .iter_mut()
                .find(|r| matches!(r.stage, Stage::Waiting))
            {
                r.stage = Stage::Going {
                    since: Instant::now(),
                    copied: None,
                };
            }
        }
        let ended = |r: &Run| matches!(r.stage, Stage::Ended(_));
        while self.runs.iter().filter(|r| ended(r)).count() > KEPT {
            if let Some(at) = self.runs.iter().position(ended) {
                self.runs.remove(at);
            }
        }
    }
}

impl Lines {
    /// A run of `task` joins the end of its line, and goes at once when nothing is ahead of it. Its number, or none
    /// when [`MOST_WAITING`] wait already. `quick`: it is the project's quick check.
    pub(super) fn join_as(&self, task: i64, command: &str, quick: bool) -> Option<i64> {
        let mut lines = lock(&self.lines);
        let line = lines.entry(task).or_default();
        let waiting = |r: &&Run| matches!(r.stage, Stage::Waiting);
        if line.runs.iter().filter(waiting).count() >= MOST_WAITING {
            return None;
        }
        line.last += 1;
        line.runs.push_back(Run {
            n: line.last,
            command: command.to_string(),
            quick,
            stage: Stage::Waiting,
        });
        line.next();
        Some(line.last)
    }

    /// Is run `n` the project's quick check?
    pub(super) fn is_quick(&self, task: i64, n: i64) -> bool {
        lock(&self.lines)
            .get(&task)
            .is_some_and(|l| l.runs.iter().any(|r| r.n == n && r.quick))
    }

    /// Does a run of `task` go or wait right now?
    pub(super) fn busy(&self, task: i64) -> bool {
        lock(&self.lines)
            .get(&task)
            .is_some_and(|l| l.runs.iter().any(|r| !matches!(r.stage, Stage::Ended(_))))
    }

    pub(super) fn seen(&self, task: i64, n: i64) -> Seen {
        lock(&self.lines)
            .get(&task)
            .map_or(Seen::Unknown, |l| l.seen(n))
    }

    /// Wait until run `n` goes. False when it never will: it was dropped while it waited.
    pub(super) fn my_turn(&self, task: i64, n: i64) -> bool {
        let mut lines = lock(&self.lines);
        loop {
            match lines.get(&task).map_or(Seen::Unknown, |l| l.seen(n)) {
                Seen::Going(_) => return true,
                Seen::Waiting { .. } => {
                    lines = self.moved.wait(lines).unwrap_or_else(|e| e.into_inner());
                }
                Seen::Ended(_) | Seen::Unknown => return false,
            }
        }
    }

    /// The run has the work copied: from here on a change to the work does not reach it.
    pub(super) fn copied(&self, task: i64, n: i64) {
        if let Some(r) = lock(&self.lines)
            .get_mut(&task)
            .and_then(|l| l.runs.iter_mut().find(|r| r.n == n))
        {
            if let Stage::Going { copied, .. } = &mut r.stage {
                copied.get_or_insert_with(Instant::now);
            }
        }
        self.moved.notify_all();
    }

    /// The run ended; the next one goes. An end after the first changes nothing.
    pub(super) fn end(&self, task: i64, n: i64, end: End) {
        if let Some(l) = lock(&self.lines).get_mut(&task) {
            if let Some(r) = l.runs.iter_mut().find(|r| r.n == n) {
                if !matches!(r.stage, Stage::Ended(_)) {
                    r.stage = Stage::Ended(end);
                }
            }
            l.next();
        }
        self.moved.notify_all();
    }

    /// The agent's turn ended: the runs that still wait are not made, since the work they were asked for is handed
    /// over. The one that goes is left to end. Gives the dropped runs, each with its command.
    pub(super) fn drop_waiting(&self, task: i64) -> Vec<(i64, String)> {
        let mut dropped = Vec::new();
        if let Some(l) = lock(&self.lines).get_mut(&task) {
            for r in &mut l.runs {
                if matches!(r.stage, Stage::Waiting) {
                    r.stage = Stage::Ended(End {
                        text: format!("Run {} (`{}`) was not made: your turn ended before it was its turn. Ask for it again if you still need it.", r.n, r.command),
                        state: "dropped",
                    });
                    dropped.push((r.n, r.command.clone()));
                }
            }
            l.next();
        }
        self.moved.notify_all();
        dropped
    }

    /// The call that asked for run `n` stays open until the run ended, or until it is [`HELD`] past the copying of
    /// the work, but not at all while the run waits for another.
    pub(super) fn held(&self, task: i64, n: i64) -> Seen {
        let mut lines = lock(&self.lines);
        loop {
            let Some(line) = lines.get(&task) else {
                return Seen::Unknown;
            };
            let seen = line.seen(n);
            let copied = line
                .runs
                .iter()
                .find(|r| r.n == n)
                .and_then(|r| match r.stage {
                    Stage::Going { copied, .. } => copied,
                    _ => None,
                });
            let left = match (&seen, copied) {
                (Seen::Going(_), None) => LOOK,
                (Seen::Going(_), Some(at)) => HELD.saturating_sub(at.elapsed()),
                _ => return seen,
            };
            if left.is_zero() {
                return seen;
            }
            lines = self
                .moved
                .wait_timeout(lines, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Wait up to `most` for run `n` to end, or until `gone` says that nobody waits for the answer.
    pub(super) fn wait(&self, task: i64, n: i64, most: Duration, gone: &dyn Fn() -> bool) -> Seen {
        let until = Instant::now() + most;
        let mut lines = lock(&self.lines);
        loop {
            let seen = lines.get(&task).map_or(Seen::Unknown, |l| l.seen(n));
            let left = until.saturating_duration_since(Instant::now());
            if matches!(seen, Seen::Ended(_) | Seen::Unknown) || left.is_zero() || gone() {
                return seen;
            }
            lines = self
                .moved
                .wait_timeout(lines, left.min(LOOK))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Lines {
        fn join(&self, task: i64, command: &str) -> Option<i64> {
            self.join_as(task, command, false)
        }
    }

    #[test]
    fn a_quick_check_stands_in_the_same_line_and_is_known_as_one() {
        let lines = Lines::default();
        let check = lines.join(1, "make").unwrap();
        let quick = lines.join_as(1, "sh words.sh", true).unwrap();
        assert!(matches!(lines.seen(1, quick), Seen::Waiting { .. }));
        assert_eq!(
            lines.drop_waiting(1),
            vec![(quick, "sh words.sh".to_string())]
        );
        assert!(lines.is_quick(1, quick) && !lines.is_quick(1, check));
    }

    fn passed(text: &str) -> End {
        End {
            text: text.into(),
            state: "passed",
        }
    }

    #[test]
    fn runs_of_one_task_go_one_after_the_other_and_other_tasks_do_not_wait() {
        let lines = Lines::default();
        let (a, b, c) = (
            lines.join(1, "sleep 9").unwrap(),
            lines.join(1, "echo b").unwrap(),
            lines.join(1, "echo c").unwrap(),
        );
        assert_eq!((a, b, c), (1, 2, 3));
        assert!(matches!(lines.seen(1, a), Seen::Going(_)));
        let behind = |n, between| match lines.seen(1, n) {
            Seen::Waiting {
                behind,
                command,
                between: m,
                ..
            } => (behind, command.as_str(), m) == (a, "sleep 9", between),
            _ => false,
        };
        assert!(behind(b, 0) && behind(c, 1));
        let other = lines.join(2, "true").unwrap();
        assert!(matches!(lines.seen(2, other), Seen::Going(_)));
        lines.end(1, a, passed("a"));
        assert!(matches!(lines.seen(1, b), Seen::Going(_)));
        assert!(matches!(lines.seen(1, c), Seen::Waiting { behind: 2, .. }));
        // Each result stays with the run it belongs to, whatever order they are asked for in.
        lines.end(1, b, passed("b"));
        lines.end(1, c, passed("c"));
        assert_eq!(lines.seen(1, c), Seen::Ended(passed("c")));
        assert_eq!(lines.seen(1, a), Seen::Ended(passed("a")));
        assert_eq!(lines.seen(1, 99), Seen::Unknown);
        assert!(!lines.busy(1) && lines.busy(2));
    }

    #[test]
    fn a_call_comes_back_while_its_run_goes_on_and_at_once_while_it_waits() {
        let lines = Lines::default();
        let slow = lines.join(1, "slow").unwrap();
        let second = lines.join(1, "second").unwrap();
        let clock = Instant::now();
        assert!(matches!(lines.held(1, second), Seen::Waiting { .. }));
        assert!(clock.elapsed() < Duration::from_secs(1));
        // Not before the work is copied: the agent changes it as soon as the call is back.
        std::thread::scope(|s| {
            let held = s.spawn(|| lines.held(1, slow));
            std::thread::sleep(Duration::from_millis(400));
            assert!(!held.is_finished());
            lines.copied(1, slow);
            assert!(matches!(held.join().unwrap(), Seen::Going(_)));
        });
        assert!(clock.elapsed() >= HELD);
        assert!(lines.busy(1), "the run goes on without its call");
        // A short one gives its result to the call that asked for it.
        lines.end(1, slow, passed("slow"));
        lines.end(1, second, passed("second"));
        assert_eq!(lines.held(1, second), Seen::Ended(passed("second")));
    }

    #[test]
    fn the_end_of_a_turn_drops_what_waits_and_leaves_what_goes() {
        let lines = Lines::default();
        let (a, b) = (lines.join(1, "a").unwrap(), lines.join(1, "b").unwrap());
        std::thread::scope(|s| {
            let turn = s.spawn(|| lines.my_turn(1, b));
            assert_eq!(lines.drop_waiting(1), vec![(b, "b".to_string())]);
            assert!(!turn.join().unwrap(), "a dropped run is never made");
        });
        assert!(matches!(lines.seen(1, a), Seen::Going(_)));
        assert!(matches!(
            lines.seen(1, b),
            Seen::Ended(End {
                state: "dropped",
                ..
            })
        ));
        lines.end(1, a, passed("a"));
        assert!(matches!(
            lines.seen(1, b),
            Seen::Ended(End {
                state: "dropped",
                ..
            })
        ));
    }

    #[test]
    fn a_line_has_an_end_and_keeps_its_last_results() {
        let lines = Lines::default();
        for _ in 0..=MOST_WAITING {
            assert!(lines.join(1, "x").is_some());
        }
        assert_eq!(lines.join(1, "x"), None);
        for n in 1..=40 {
            lines.end(1, n, passed("x"));
            lines.join(1, "x");
        }
        assert_eq!(lines.seen(1, 1), Seen::Unknown);
        assert_eq!(lines.seen(1, 40), Seen::Ended(passed("x")));
    }

    #[test]
    fn a_wait_ends_with_the_run_its_time_or_its_caller() {
        let lines = Lines::default();
        let a = lines.join(1, "a").unwrap();
        let short = Duration::from_millis(50);
        assert!(matches!(lines.wait(1, a, short, &|| false), Seen::Going(_)));
        let long = Duration::from_secs(60);
        let clock = Instant::now();
        assert!(matches!(lines.wait(1, a, long, &|| true), Seen::Going(_)));
        std::thread::scope(|s| {
            let waits = s.spawn(|| lines.wait(1, a, long, &|| false));
            lines.end(1, a, passed("a"));
            assert_eq!(waits.join().unwrap(), Seen::Ended(passed("a")));
        });
        assert!(clock.elapsed() < Duration::from_secs(10));
    }
}
