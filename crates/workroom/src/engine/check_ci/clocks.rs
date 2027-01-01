//! Area: Checks.
//!
//! The two clocks of a check in the project's CI: how long its jobs ran, and how long they only waited there.

use super::runs::{Run, Stage};
use std::time::{Duration, Instant};

/// Where a commit's checks stand at one look: one runs; else one waits, or there is none yet; else every one has ended.
pub(super) fn stand_of(runs: &[Run]) -> Stage {
    runs.iter().map(|r| r.2).max().unwrap_or(Stage::Waits)
}

pub(super) struct Clocks {
    /// The last look that could be read: the time since then is on no clock yet.
    counted: Instant,
    pub(super) running: Duration,
    /// All the time in which none ran, and how much of it is since one last did.
    pub(super) waiting: Duration,
    pub(super) this_wait: Duration,
}

impl Clocks {
    pub(super) fn new(counted: Instant) -> Clocks {
        let (running, waiting, this_wait) = Default::default();
        Clocks {
            counted,
            running,
            waiting,
            this_wait,
        }
    }

    /// A look that could be read: the time since the one before goes by what this one found.
    pub(super) fn look(&mut self, now: Instant, stand: Stage) {
        let time = now.saturating_duration_since(self.counted);
        self.counted = now;
        if stand == Stage::Runs {
            self.running += time;
            self.this_wait = Duration::ZERO;
        } else {
            self.waiting += time;
            self.this_wait += time;
        }
    }

    /// Whether the time is over for what the last look found: `whole` to run, `line` to wait.
    pub(super) fn over(&self, stand: Stage, whole: Duration, line: Duration) -> bool {
        match stand {
            Stage::Runs => self.running > whole,
            _ => self.waiting > line,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::runs::runs_of;
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    /// How checks with these statuses stand, a blank between two.
    fn stand(statuses: &str) -> Stage {
        let line = |s| format!("1\tpage\t{s}\t\t\t0\t0\t0\n");
        stand_of(&runs_of(&statuses.split_whitespace().map(line).collect::<String>()).unwrap())
    }

    #[test]
    fn a_look_is_sorted_by_the_statuses_github_gives() {
        assert_eq!(stand("queued"), Stage::Waits);
        assert_eq!(stand("in_progress"), Stage::Runs);
        assert_eq!(stand("completed"), Stage::Ended);
        assert_eq!(stand("waiting"), Stage::Waits);
        assert_eq!(stand("requested"), Stage::Waits);
        assert_eq!(stand("pending"), Stage::Waits);
        assert_eq!(stand("not_known_here"), Stage::Waits);
        assert_eq!(stand(""), Stage::Waits);
        assert_eq!(stand("completed queued in_progress"), Stage::Runs);
    }

    /// Whether a check is given up whose jobs may run for 100 minutes and wait for 360. `looks`: for how many minutes,
    /// with a look at each, its checks had these statuses.
    fn given_up(looks: &[(u32, &str)]) -> bool {
        let mut clocks = Clocks::new(Instant::now());
        looks.iter().any(|(long, statuses)| {
            (0..*long).any(|_| {
                clocks.look(clocks.counted + MINUTE, stand(statuses));
                clocks.over(stand(statuses), 100 * MINUTE, 360 * MINUTE)
            })
        })
    }

    #[test]
    fn a_wait_for_a_machine_takes_nothing_from_the_time_to_run() {
        let (runs, next) = ("completed in_progress", "completed queued");
        // All wait for twice the time to run, then run.
        assert!(!given_up(&[(200, "queued"), (80, runs), (1, "completed")]));
        // The next job waits that long once the first has ended; only the last one does, after most of the time.
        assert!(!given_up(&[(50, runs), (200, next), (10, runs)]));
        assert!(!given_up(&[(80, runs), (100, next), (1, runs)]));
        // A second try has a line of its own: nothing in the list, then its jobs there without a machine.
        assert!(!given_up(&[(50, runs), (100, ""), (100, next), (30, runs)]));
        // Each clock ends by itself, and a wait between does not set the other anew.
        assert!(given_up(&[(60, runs), (10, next), (41, runs)]));
        assert!(given_up(&[(200, next), (5, runs), (161, "completed")]));
    }

    #[test]
    fn a_look_without_an_answer_leaves_its_time_to_the_next() {
        let mut clocks = Clocks::new(Instant::now());
        clocks.look(clocks.counted + MINUTE, Stage::Waits);
        clocks.look(clocks.counted + 3 * MINUTE, Stage::Runs);
        assert_eq!((clocks.waiting, clocks.running), (MINUTE, 3 * MINUTE));
    }
}
