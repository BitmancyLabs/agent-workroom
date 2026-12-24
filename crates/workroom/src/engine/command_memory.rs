//! How much memory and time a heavy command took the last times it ran, so that one known to be small waits for little.
//!
//! A heavy command (`check_line.rs`) starts beside another only when as much memory is free as one may take, since
//! nobody can say beforehand what it will. A project's setup is the same command each time, though, and is often over
//! in seconds with next to nothing. So the memory watch (`memory_watch.rs`) sees the most each held, and one whose last
//! runs were all small needs only half as much again as the most of them, on top of what is to stay free, and does not
//! count among the big ones when the person said how many go at once (`machine.commands`).
//!
//! What is not known to be small waits as if nothing had been seen: a first run, another command than before, one
//! that grew past what it was let in with, and any that may take more than [`SMALL`] or longer than [`SOON`]. A run
//! that did not go well says nothing of the next. When the person set the memory themselves
//! (`machine.command_memory`), their number holds for a small one too; it still takes no place of the big ones.
//!
//! A program of Workroom's own whose needs were measured (`look.py`, `own_words.rs`) is small from its first run on:
//! that run is given a [`Ceiling`], and is ended when it holds more. The same is then done once more as a big command
//! ([`Engine::run_in_place`]), and the next time it waits as one too, until a run of it was small.
//!
//! It is kept in memory: after a restart of Workroom each command runs once as an unknown one.

use super::turn_line::GB;
use super::*;

/// How many runs are remembered of each command.
const RUNS: usize = 5;
/// The least a command is taken to need: a look now and then at what it holds misses a short peak.
const LEAST: u64 = GB;
/// The most a command may need and still be small.
const SMALL: u64 = 2 * GB;
/// The longest a command may keep its place and still be small: with the work copied in and out, not only its own time.
const SOON: Duration = Duration::from_secs(120);

/// What is to stay free when the person set nothing (`machine.pause_below`), in bytes: a twentieth of the computer's
/// memory, at least 1 GB and at most 4 GB, and never more than a quarter of it. 0 where the memory cannot be read.
pub(super) fn own_floor(total: Option<u64>) -> u64 {
    total.map_or(0, |t| (t / 20).clamp(GB, 4 * GB).min(t / 4))
}

/// Whose command it is: the project's, and which of its commands.
pub(super) type Whose = (i64, &'static str);

/// A command as it was the last times: its text, and of each run the most memory it held and how long it took.
#[derive(Debug, Default)]
struct Known {
    command: String,
    runs: Vec<Run>,
}

/// What a run took.
#[derive(Debug, Clone, Copy)]
pub(super) struct Run {
    pub most: u64,
    pub time: Duration,
}

/// The most memory a command may hold that was let in as a small one without having been seen. Where Workroom has
/// systemd's scopes the kernel holds it to that; everywhere the memory watch looks at what it holds.
#[derive(Debug)]
pub(super) struct Ceiling {
    bytes: u64,
    past: AtomicBool,
}

impl Ceiling {
    pub(super) fn new(bytes: u64) -> Ceiling {
        Ceiling {
            bytes,
            past: AtomicBool::new(false),
        }
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// It was seen to hold `most`: whether that is past it, now or before.
    pub(super) fn is_past(&self, most: u64) -> bool {
        if most > self.bytes {
            self.went_past();
        }
        self.past.load(Ordering::SeqCst)
    }

    pub(super) fn went_past(&self) {
        self.past.store(true, Ordering::SeqCst);
    }
}

#[derive(Debug, Default)]
pub(super) struct Needs(Mutex<HashMap<Whose, Known>>);

impl Needs {
    /// What the command needs, when its last runs were all small.
    pub(super) fn small(&self, whose: Whose, command: &str) -> Option<u64> {
        let all = lock(&self.0);
        let known = all.get(&whose).filter(|k| k.command == command)?;
        if known.runs.iter().any(|r| r.time > SOON) {
            return None;
        }
        let most = known.runs.iter().map(|r| r.most).max()?;
        Some((most + most / 2).max(LEAST)).filter(|need| *need <= SMALL)
    }

    /// The same for a program whose needs were measured: `most`, unless its last run held more. It is held to that, so
    /// one run that needed more, such as with a rule that was mended since, does not make the next ones wait; and a run
    /// may have taken long because it was paused.
    pub(super) fn within(&self, whose: Whose, command: &str, most: u64) -> Option<u64> {
        let all = lock(&self.0);
        let known = all.get(&whose).filter(|k| k.command == command);
        known
            .and_then(|k| k.runs.last())
            .is_none_or(|r| r.most <= most)
            .then_some(most)
    }

    /// A run of it is over: what it took, and whether it went well. `let_in`: what it was taken to need.
    pub(super) fn ran(
        &self,
        whose: Whose,
        command: &str,
        run: Run,
        well: bool,
        let_in: Option<u64>,
    ) {
        let mut all = lock(&self.0);
        let known = all.entry(whose).or_default();
        if known.command != command {
            *known = Known {
                command: command.to_string(),
                runs: Vec::new(),
            };
        }
        if let_in.is_some_and(|need| run.most > need) {
            known.runs.clear();
        } else if well {
            known.runs.push(run);
            let old = known.runs.len().saturating_sub(RUNS);
            known.runs.drain(..old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;
    const SETUP: Whose = (1, "The project's setup");

    fn took(most: u64, secs: u64) -> Run {
        Run {
            most,
            time: Duration::from_secs(secs),
        }
    }

    #[test]
    fn a_measured_program_is_small_until_it_was_seen_to_be_big() {
        let needs = Needs::default();
        let small = || needs.within(SETUP, "look", 512 * MB);
        assert_eq!(small(), Some(512 * MB), "nobody has seen it yet");
        needs.ran(SETUP, "look", took(20 * MB, 1), true, small());
        assert_eq!(small(), Some(512 * MB), "it is told its ceiling");
        needs.ran(SETUP, "look", took(600 * MB, 1), true, None);
        assert_eq!(small(), None);
        needs.ran(SETUP, "look", took(20 * MB, 1), true, None);
        assert_eq!(small(), Some(512 * MB), "its last run was small");
        needs.ran(SETUP, "look", took(20 * MB, 600), true, small());
        assert_eq!(small(), Some(512 * MB), "it may take its time");
        let ceiling = Ceiling::new(512 * MB);
        assert!(!ceiling.is_past(512 * MB));
        assert!(ceiling.is_past(513 * MB) && ceiling.is_past(0));
    }

    #[test]
    fn a_command_is_small_only_when_its_last_runs_were() {
        let needs = Needs::default();
        let ran = |most, well| needs.ran(SETUP, "npm ci", took(most, 5), well, None);
        assert_eq!(needs.small(SETUP, "npm ci"), None, "a first run");
        ran(300 * MB, false);
        assert_eq!(needs.small(SETUP, "npm ci"), None, "one that failed");
        ran(300 * MB, true);
        assert_eq!(needs.small(SETUP, "npm ci"), Some(GB), "never too little");
        ran(1000 * MB, true);
        ran(300 * MB, true);
        assert_eq!(
            needs.small(SETUP, "npm ci"),
            Some(1500 * MB),
            "the most of all"
        );
        // Another project's, another of its commands, and the same with other words.
        assert_eq!(needs.small((2, SETUP.1), "npm ci"), None);
        assert_eq!(needs.small((1, "The project's check"), "npm ci"), None);
        assert_eq!(needs.small(SETUP, "npm ci --all"), None);
        // Five small ones after it, and the big one is forgotten.
        for _ in 0..RUNS {
            ran(300 * MB, true);
        }
        assert_eq!(needs.small(SETUP, "npm ci"), Some(GB));
        ran(1400 * MB, true);
        assert_eq!(needs.small(SETUP, "npm ci"), None, "too big to be small");
        // One that takes little and long is not small.
        needs.ran(SETUP, "sleep", took(MB, 120), true, None);
        assert_eq!(needs.small(SETUP, "sleep"), Some(GB));
        needs.ran(SETUP, "sleep", took(MB, 121), true, None);
        assert_eq!(needs.small(SETUP, "sleep"), None);
    }

    #[test]
    fn one_that_grew_past_what_it_was_let_in_with_is_unknown_again() {
        let needs = Needs::default();
        for well in [true, false] {
            needs.ran(SETUP, "make", took(100 * MB, 5), true, None);
            let need = needs.small(SETUP, "make");
            assert_eq!(need, Some(GB));
            needs.ran(SETUP, "make", took(GB + MB, 5), well, need);
            assert_eq!(needs.small(SETUP, "make"), None);
        }
        // The command was changed: what it took before says nothing.
        needs.ran(SETUP, "make", took(100 * MB, 5), true, None);
        needs.ran(SETUP, "make all", took(200 * MB, 5), true, None);
        assert_eq!(needs.small(SETUP, "make"), None);
        assert_eq!(needs.small(SETUP, "make all"), Some(GB));
    }
}
