//! The line an agent's own runs of a check stand in (`run_check`, `check_fix.rs`): one line for each task.
//!
//! A run may take minutes, and an agent program may send nothing else while a call of its is open: Claude Code runs a
//! call of a tool that is not marked as only reading alone, and holds back every call after it (measured with 2.1.354,
//! docs/architecture.md). So a run does not belong to the call that asked for it. It goes on by itself; the call comes
//! back after [`HELD`] at the latest, with the run's number, and `wait_for` gives the result.
//!
//! Two runs of one task use the same folders (`checks/aN`, `check-builds/aN`), so they go one after the other, in the
//! order they were asked for. Runs of different tasks share only the machine:
//!
//! **Heavy commands wait for each other** ([`Lines::place`]). A run of `run_check` (a quick check too), a project's
//! check, its setup and the command that writes its made files, and a workflow's command each take a place on the
//! machine just before their sandbox starts, and give it back when they end. While another has one, the next starts only when the person's limits have room for it (`machine.commands`,
//! `machine.command_memory`); the rest wait, oldest first, and start by themselves. One alone always goes, so none
//! waits for ever for memory that other programs hold (make's `--load-average` lets one job go in the same way).
//! A command that is known to be small (`command_memory.rs`) needs only its own little, takes none of the big ones'
//! places and goes past those that wait, and does not count as another beside which a big one has to find room. Of
//! small ones as many go at once as of big ones.
//! The commands wait, not the agents: turns have a line of their own (`turn_line.rs`), kept in the database, as a turn
//! that waits has no thread yet and outlives a restart. A command that waits is a thread that waits here.
//!
//! All of it is kept in memory: a restart of Workroom ends the runs, and with them the line.
//!
//! **A task keeps its place across a restart that was asked for.** The order of the line is written down when the
//! restart is made (`kept_places.rs`), and the next start puts a mark for each command back, in that order, with no
//! command behind it ([`Lines::keep`]). The task's next command of the same kind (its agent's check, say) stands
//! where the mark stood: before every command that waits and came after the start, as it stood before them. Another
//! kind of command of the task does not take it: the setup of the sandbox a cut turn goes on in comes first, and
//! would use up the place the agent's check had waited for. A mark holds nobody back: with room on
//! the machine, whoever asks goes, since a machine that stands free for a command that may never come costs everyone.
//! A mark nobody took is forgotten after [`KEPT_FOR`]. A stop nobody asked for keeps nothing.
//!
//! **A command that a restart cut is known as that at the next one.** What ran when the restart was made is written
//! down with the order ([`Lines::cut_now`]), with how long it had run, and known again after the start
//! ([`Lines::cut_before`]). While it is known, a restart waits longer for the task's next command of that kind
//! ([`Waited::longer`], `restart.rs`): cut at every restart, a command longer than the wait would never end on an
//! install that is updated often. It is forgotten when a command of that kind of the task has run at least as long
//! as the cut one had and ended with no restart cutting it: a shorter one that ends says nothing of the long one
//! (an agent runs a quick check before it runs the long one again). It is forgotten too when a restart waited the
//! longest for it and cut it all the same ([`waited_at_most`]), so that no command makes every restart wait that
//! long, and after [`CUT_KNOWN_FOR`].

use super::command_memory::{Ceiling, Needs, Run as Took, Whose};
use super::*;
use std::collections::VecDeque;
use std::sync::Condvar;
use std::time::Instant;

/// For how long a project's ready-made build lets every command that comes after it go first. On a busy machine one
/// always comes, and until the build is there each new task builds that much more itself.
const LETS_OTHERS: Duration = Duration::from_secs(5 * 60);

/// How long a call stays open for something that may take longer, before it comes back without it: long enough for a
/// short command to give its result at once, short enough that what the agent asked for beside it hardly waits.
pub(super) const HELD: Duration = Duration::from_secs(3);

/// [`HELD`], or the milliseconds of `WORKROOM_TEST_HELD_MS` (`test_hooks.rs`), for the flow check.
fn held_for() -> Duration {
    crate::test_hooks::number(test_hook!("WORKROOM_TEST_HELD_MS"))
        .map_or(HELD, Duration::from_millis)
}

/// With a limit on free memory, how long after one start the next one waits, of a heavy command here and of a turn
/// (`turn_line.rs`): what has just started has not taken its memory yet, and a whole line would start on what is free
/// only until it has.
pub(super) const SETTLE: Duration = Duration::from_secs(15);

/// [`SETTLE`], or the milliseconds of `WORKROOM_TEST_SETTLE_MS` (`test_hooks.rs`), for the flow check.
pub(super) fn settle() -> Duration {
    crate::test_hooks::number(test_hook!("WORKROOM_TEST_SETTLE_MS"))
        .map_or(SETTLE, Duration::from_millis)
}

/// A command that needs less memory than this, a program of Workroom's own that was measured, starts also while a big
/// one that has just started has yet to take its memory.
const LITTLE: u64 = turn_line::GB;

/// The most runs of one task that may wait behind the one that goes.
pub(super) const MOST_WAITING: usize = 4;

/// The heavy line's three states ([`Lines::shut`]): open; a restart waits, and none starts; the restart is being made.
const OPEN: u8 = 0;
const WAITS: u8 = 1;
const GOES: u8 = 2;

/// Why a heavy command does not start while a restart waits.
pub(super) const SHUT_WORDS: &str =
    "Workroom is about to restart, and starts no command that takes long until it has";
/// How many ended runs of a task keep their result for `wait_for`.
const KEPT: usize = 8;
/// How often a waiting call looks whether its program still waits.
const LOOK: Duration = Duration::from_millis(250);
/// For how long after a start a place from before the restart is kept. A turn that was cut may itself stand in line
/// before it goes on, the setup of its new sandbox comes before its agent asks for anything, and on a full machine
/// that setup waits its turn too. A mark holds nobody back, so the time only bounds what is remembered.
pub(super) const KEPT_FOR: Duration = Duration::from_secs(30 * 60);
/// What a kept place is called while no command has taken it. Never shown: nothing that says who waits gives it.
const KEPT_PLACE: &str = "a place kept from before the restart";
/// A place in the line as it is kept across a restart: the task, when its command was asked for, and whose command
/// it is, as the line names it ("The agent's check").
pub(super) type Kept = (i64, i64, String);
/// A command that a restart cut, as the restart after it knows it: the task, whose command it is, as the line names
/// it ("The agent's check"), when it was cut, and for how many seconds it had run then.
pub(super) type Cut = (i64, String, i64, u64);
/// For how long a cut command is known when no command of that kind of its task runs as long again. Only what is
/// remembered: a restart waits longer for a command that runs, never for a line of this list.
pub(super) const CUT_KNOWN_FOR: i64 = 24 * 60 * 60;

/// The longest a command that a restart cut before may run before a restart stops waiting for it, counted from when the
/// command began: the time a check has when the person set none. Where they set more it stays an hour: nothing new starts
/// while a restart waits.
const CUT_WAITED_FOR: u64 = 60 * 60;

fn waited_at_most() -> Duration {
    Duration::from_secs(crate::clock::minutes_waited(CUT_WAITED_FOR))
}

/// How long a restart still waits, past its own time, for a command that has run for `ran`: for one of a kind a
/// restart cut before (`known`), until it has run for `most` in all, and not at all for any other.
fn waited_longer(most: Duration, ran: Duration, known: bool) -> Option<Duration> {
    most.checked_sub(ran)
        .filter(|left| known && !left.is_zero())
}

/// Whether `cut` is of this kind of command of the task.
fn cut_of(cut: &Cut, task: i64, what: &str) -> bool {
    (cut.0, cut.1.as_str()) == (task, what)
}

/// How a run ended: what the agent is told, and the word for it (`passed`, `failed`, `error`, `dropped`; a
/// quick check's are `nothing`, `found`, `error` and `dropped`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct End {
    pub text: String,
    /// The same with a short end of the output, for a run that passed and printed much (`check_fix::short_answer`): told
    /// unless the agent asks for the long one.
    pub short: Option<String>,
    pub state: &'static str,
}

#[derive(Debug)]
enum Stage {
    Waiting,
    /// It is the first of its task, and waits for a place on the machine.
    Room,
    /// It goes since then; whether it has its place on the machine: until then nothing of it was made; and since when
    /// it has the work copied, so that a change to it no longer reaches the run.
    Going {
        since: Instant,
        placed: bool,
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
    /// Set when it is to end now, and there from the moment it joins, so that no stop comes too early for it. A
    /// quick check is ended so with its turn ([`Lines::stop_quick`]), any run when a person stops the task's work
    /// ([`Lines::stop_every`]).
    stop: Arc<AtomicBool>,
    /// A step of the task's workflow waits for it, not its agent: the end of a turn and the stop of one pass over it.
    stays: bool,
    /// The turn whose agent asked for it with `run_check`; none for one that Workroom began itself (`quick_after.rs`).
    asked_in: Option<i64>,
    /// An answer to the agent of that turn has said that it ended.
    told: bool,
}

/// Who waits for a run: an agent in its turn, and which runs it had been told the end of when its wait began. The waits
/// of one step wake one after the other at the same end, so what the first of them tells must not count for the rest.
pub(super) struct Asker {
    turn: i64,
    told: Vec<i64>,
}

/// Other runs that a wait came back for, each with the word for how it ended.
pub(super) type Others = Vec<(i64, &'static str)>;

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
    /// It is the task's next, and waits for a place on the machine.
    Room,
    /// It waits for run `behind`, which goes for `secs` seconds, or waits for a place on the machine itself (none);
    /// `between` more runs are to go first.
    Waiting {
        behind: i64,
        command: String,
        secs: Option<u64>,
        between: usize,
    },
    /// No such run is known.
    Unknown,
}

/// The lines of all tasks, and the machine's heavy commands.
#[derive(Debug, Default)]
pub(super) struct Lines {
    lines: Mutex<HashMap<i64, Line>>,
    moved: Condvar,
    heavy: Mutex<Vec<Heavy>>,
    freed: Condvar,
    needs: Needs,
    /// No heavy command starts: Workroom waits to restart (`restart.rs`). One that asks for its place waits for it in
    /// its order, as it waits for room, and goes when the restart is called off.
    shut: std::sync::atomic::AtomicU8,
    /// The commands a restart cut that have not run to an end since ([`Lines::cut_before`]).
    cut: Mutex<Vec<Cut>>,
}

/// A heavy command that goes or waits, in the order they were asked for.
#[derive(Debug)]
struct Heavy {
    id: u64,
    task: i64,
    /// It lets every other go first (a project's ready-made build, `ready.rs`), also those asked for after it: until
    /// it has waited long enough.
    last: bool,
    /// Whose command it is, as the page names it: "The project's check".
    what: &'static str,
    asked: i64,
    went: Option<Instant>,
    /// The thread that asked, which runs the command.
    by: std::thread::ThreadId,
    /// What it needs, when it is known to be small.
    small: Option<u64>,
    /// The most memory it held, once that was looked at.
    most: Option<u64>,
    /// No command, only a mark: the place a command of its task had before the restart, kept until then for the next
    /// one of the kind named ([`Lines::keep`]). It neither goes nor waits, and nothing stands behind it: only the
    /// command that takes it does.
    kept: Option<(Instant, String)>,
}

impl Heavy {
    /// A kept place that nobody took in its time.
    fn lapsed(&self) -> bool {
        self.kept
            .as_ref()
            .is_some_and(|(until, _)| Instant::now() >= *until)
    }
}

/// What the machine has for heavy commands: the person's limits, 0 for none, and the memory that is free now, where
/// that can be read.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Has {
    pub most: u64,
    pub need: u64,
    pub free: Option<u64>,
    /// What is to stay free beside a small command, or none when the person set `need`: it holds for every command then.
    pub floor: Option<u64>,
}

impl Has {
    /// How much must be free for a command that needs `small`, or is not known to be small.
    fn must(&self, small: Option<u64>) -> u64 {
        match self.floor.zip(small) {
            Some((floor, small)) => (floor + small).min(self.need),
            None => self.need,
        }
    }

    /// What a command that has just started will take.
    fn takes(&self, small: Option<u64>) -> u64 {
        self.floor
            .and(small)
            .map_or(self.need, |s| s.min(self.need))
    }
}

/// A heavy command that goes: since how long, and what it needs when it is known to be small.
#[derive(Debug, Clone, Copy)]
struct Goes {
    since: Duration,
    small: Option<u64>,
}

/// What there is too little of for one more heavy command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Short {
    Places,
    Memory,
    /// Enough memory is free, but one that has just started has not taken its own yet.
    Settling,
}

/// A heavy command that a restart waits for ([`Lines::tasks`]): it has its place and runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Waited {
    pub what: &'static str,
    pub runs: bool,
    /// A restart cut a command of the task before, and one of that kind runs, this one or another of the task: for
    /// how long from now a restart still waits for it, whatever its own time ([`waited_longer`]). None when there
    /// is none, and once it has run for the longest a check may.
    pub longer: Option<Duration>,
    /// It is this command, the one that is named, that a restart cut before and waits longer for.
    pub known: bool,
}

/// A heavy command that waits, as it is shown: `ahead` wait before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Waits {
    pub task: i64,
    pub what: &'static str,
    pub asked: i64,
    pub ahead: usize,
    pub short: Option<Short>,
    /// How much memory must be free for it, and whether it is known to be small.
    pub must: u64,
    pub small: bool,
}

/// What keeps a heavy command, which needs `small` when it is known to be small, from starting beside those that go.
/// What a command needs shows in the free memory only after a while, so each one that has just started counts as still
/// needing its part: two never start on the same free memory. One that needs less than [`LITTLE`] itself does not wait
/// for a big one to have taken its own: it makes no difference to that.
fn short(has: &Has, going: &[Goes], small: Option<u64>) -> Option<Short> {
    // As many big ones as the person said, and as many small ones beside them.
    let same = going
        .iter()
        .filter(|g| g.small.is_some() == small.is_some());
    if has.most > 0 && same.count() as u64 >= has.most {
        return Some(Short::Places);
    }
    // One alone goes whatever is free. Small ones do not keep a big one waiting: while they come one after another it
    // would never be alone.
    let alone = |g: &Goes| small.is_none() && has.floor.and(g.small).is_some();
    if going.iter().all(alone) {
        return None;
    }
    let free = has.free.filter(|_| has.need > 0)?;
    let settle = settle();
    let little = has.floor.and(small).is_some_and(|s| s < LITTLE);
    let new: u64 = going
        .iter()
        .filter(|g| g.since < settle)
        .filter(|g| g.small.is_some() || !little)
        .map(|g| has.takes(g.small))
        .fold(0, u64::saturating_add);
    let must = has.must(small);
    if free < must {
        Some(Short::Memory)
    } else if free < must.saturating_add(new) {
        Some(Short::Settling)
    } else {
        None
    }
}

fn going(heavy: &[Heavy]) -> Vec<Goes> {
    heavy
        .iter()
        .filter_map(|h| {
            h.went.map(|w| Goes {
                since: w.elapsed(),
                small: h.small,
            })
        })
        .collect()
}

/// Whether one that needs `small` may go past one before it that needs `before`, when there is no room for that: a small
/// one past a big one and the other way round, and of two small ones the one that needs less.
fn passes(small: Option<u64>, before: Option<u64>) -> bool {
    match (small, before) {
        (Some(small), Some(before)) => small < before,
        _ => small.is_some() != before.is_some(),
    }
}

/// Whether the command at `at` may go now: the first that waits when there is room for it; and while there is none for
/// those before it, the first there is room for that [`passes`] them.
fn may_go(has: &Has, heavy: &[Heavy], at: usize) -> bool {
    let (goes, small) = (going(heavy), heavy[at].small);
    short(has, &goes, small).is_none()
        && heavy[..at]
            .iter()
            .filter(|h| h.went.is_none() && h.kept.is_none())
            .all(|h| passes(small, h.small) && short(has, &goes, h.small).is_some())
}

/// A heavy command's place on the machine, or in the line for one. Dropping it gives it back, however its command ended.
pub(super) struct Place<'a> {
    lines: &'a Lines,
    id: u64,
    /// The program of Workroom's own it is for ([`Lines::place_within`]).
    own: Option<Own>,
}

/// Whose program of Workroom's own it is, its command, and what it is held to when it was let in as a small one.
struct Own {
    whose: Whose,
    command: String,
    ceiling: Option<Ceiling>,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        // (Whether a restart is being made is read with the line held, as it is set: [`Lines::shut_for_all`].)
        let (ended, made) = {
            let mut heavy = lock(&self.lines.heavy);
            let at = heavy.iter().position(|h| h.id == self.id);
            (at.map(|at| heavy.remove(at)), self.lines.holds_all())
        };
        self.lines.freed.notify_all();
        // A command that is over while no restart is being made ended without one. When it ran at least as long as
        // the one of its kind that a restart cut, the next restart need not wait longer for the task's next: a
        // shorter one says nothing of that one. One that ends while the restart is made is cut.
        let ran = ended
            .as_ref()
            .and_then(|h| h.went)
            .filter(|_| !made)
            .map(|went| went.elapsed());
        if let Some((h, ran)) = ended.zip(ran) {
            lock(&self.lines.cut)
                .retain(|c| !cut_of(c, h.task, h.what) || ran < Duration::from_secs(c.3));
        }
    }
}

impl Place<'_> {
    /// Its command, `command` of `whose`, is over: what it took is remembered for the next time. One whose memory was
    /// never looked at (it could not be started) says nothing.
    pub(super) fn ran(&self, whose: Whose, command: &str, well: bool) {
        let heavy = lock(&self.lines.heavy);
        let Some((took, small)) = heavy.iter().find(|h| h.id == self.id).and_then(|h| {
            let (most, time) = (h.most?, h.went?.elapsed());
            Some((Took { most, time }, h.small))
        }) else {
            return;
        };
        drop(heavy);
        self.lines.needs.ran(whose, command, took, well, small);
    }

    /// What its command is held to, when it is a program of Workroom's own that was let in as a small one.
    fn ceiling(&self) -> Option<&Ceiling> {
        self.own.as_ref()?.ceiling.as_ref()
    }

    /// The run of the program of Workroom's own is over. Whether it went past its ceiling: then what came of it says
    /// nothing, and it counts as a big one from now on.
    fn went_past(&self) -> bool {
        let Some(own) = &self.own else {
            return false;
        };
        match &own.ceiling {
            Some(c) if c.is_past(0) => {
                // The kernel may have ended it between two looks at what it holds.
                let took = Took {
                    most: c.bytes() + 1,
                    time: Duration::ZERO,
                };
                let needs = &self.lines.needs;
                needs.ran(own.whose, &own.command, took, true, None);
                true
            }
            _ => {
                self.ran(own.whose, &own.command, true);
                false
            }
        }
    }
}

impl Line {
    fn tell(&mut self, turn: i64, told: &[i64]) {
        for r in &mut self.runs {
            r.told |= r.asked_in == Some(turn) && told.contains(&r.n);
        }
    }

    fn seen(&self, n: i64) -> Seen {
        let Some(at) = self.runs.iter().position(|r| r.n == n) else {
            return Seen::Unknown;
        };
        match &self.runs[at].stage {
            Stage::Ended(end) => Seen::Ended(end.clone()),
            Stage::Going { since, .. } => Seen::Going(since.elapsed().as_secs()),
            Stage::Room => Seen::Room,
            Stage::Waiting => {
                let ahead = self.runs.iter().take(at);
                let between = ahead
                    .clone()
                    .filter(|r| matches!(r.stage, Stage::Waiting))
                    .count();
                let mut ahead = ahead;
                ahead
                    .find_map(|r| {
                        let secs = match r.stage {
                            Stage::Going { since, .. } => Some(since.elapsed().as_secs()),
                            Stage::Room => None,
                            _ => return None,
                        };
                        Some(Seen::Waiting {
                            behind: r.n,
                            command: r.command.clone(),
                            secs,
                            between,
                        })
                    })
                    // The first of the line always goes (`next`), so there is one ahead of a run that waits.
                    .unwrap_or(Seen::Unknown)
            }
        }
    }

    /// The runs beside `n` that this agent asked for in this turn, that ended without having passed, and that it had not
    /// been told of when its wait began. Asked by the two words of a good end, so that a new word wakes.
    fn ended_untold(&self, asker: &Asker, n: i64) -> Others {
        let of_it = |r: &&Run| r.asked_in == Some(asker.turn) && r.n != n;
        let runs = self.runs.iter().filter(of_it);
        runs.filter(|r| !asker.told.contains(&r.n))
            .filter_map(|r| match &r.stage {
                Stage::Ended(end) if !matches!(end.state, "passed" | "nothing") => {
                    Some((r.n, end.state))
                }
                _ => None,
            })
            .collect()
    }

    /// The first run that waits goes, when none does; and the oldest results are let go.
    fn next(&mut self) {
        if !self
            .runs
            .iter()
            .any(|r| matches!(r.stage, Stage::Going { .. } | Stage::Room))
        {
            if let Some(r) = self
                .runs
                .iter_mut()
                .find(|r| matches!(r.stage, Stage::Waiting))
            {
                r.stage = Stage::Going {
                    since: Instant::now(),
                    placed: false,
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
            stop: Arc::new(AtomicBool::new(false)),
            stays: false,
            asked_in: None,
            told: false,
        });
        line.next();
        let n = line.last;
        drop(lines);
        self.moved.notify_all();
        Some(n)
    }

    /// Run `n` goes on when a turn of the task ends or is stopped. [`Self::drop_run`] still ends it.
    pub(super) fn stays(&self, task: i64, n: i64) {
        if let Some(l) = lock(&self.lines).get_mut(&task) {
            for r in l.runs.iter_mut().filter(|r| r.n == n) {
                r.stays = true;
            }
        }
    }

    /// The agent asked for run `n` in its turn `turn`.
    pub(super) fn asked_in(&self, task: i64, n: i64, turn: i64) {
        if let Some(l) = lock(&self.lines).get_mut(&task) {
            for r in l.runs.iter_mut().filter(|r| r.n == n) {
                r.asked_in = Some(turn);
            }
        }
    }

    /// A wait of the agent of `turn` begins: what it has been told by now.
    pub(super) fn asker(&self, task: i64, turn: i64) -> Asker {
        let told = lock(&self.lines).get(&task).map_or_else(Vec::new, |l| {
            l.runs.iter().filter(|r| r.told).map(|r| r.n).collect()
        });
        Asker { turn, told }
    }

    /// Has `task` had a run since Workroom started?
    pub(super) fn known(&self, task: i64) -> bool {
        lock(&self.lines).contains_key(&task)
    }

    /// The number the newest run of `task` got, 0 when it had none since Workroom started.
    pub(super) fn last(&self, task: i64) -> i64 {
        lock(&self.lines).get(&task).map_or(0, |l| l.last)
    }

    /// The next run of `task` gets a number above `last`: the numbers go on where they were before a restart.
    pub(super) fn go_on_after(&self, task: i64, last: i64) {
        let mut lines = lock(&self.lines);
        let line = lines.entry(task).or_default();
        line.last = line.last.max(last);
    }

    /// What says that run `n` is to end now. A run that is not known is not to go on.
    pub(super) fn stop_of(&self, task: i64, n: i64) -> Arc<AtomicBool> {
        lock(&self.lines)
            .get(&task)
            .and_then(|l| l.runs.iter().find(|r| r.n == n))
            .map_or_else(|| Arc::new(AtomicBool::new(true)), |r| r.stop.clone())
    }

    /// End the quick check of `task` that goes, if one does, however short a time ago it began.
    pub(super) fn stop_quick(&self, task: i64) {
        self.stop_going(task, |r| r.quick);
    }

    /// End the run of `task` that goes, whichever it is.
    pub(super) fn stop_every(&self, task: i64) {
        self.stop_going(task, |_| true);
    }

    /// Also one that waits for its place: one that went past its ceiling ([`Engine::run_in_place`]) may have come to wait
    /// again since those that wait were dropped.
    fn stop_going(&self, task: i64, which: impl Fn(&Run) -> bool) {
        if let Some(l) = lock(&self.lines).get(&task) {
            for r in &l.runs {
                if which(r) && !r.stays && matches!(r.stage, Stage::Going { .. } | Stage::Room) {
                    r.stop.store(true, Ordering::SeqCst);
                }
            }
        }
    }

    /// Run `n` is not needed any more: it is ended when it goes, and not made when it still waits. True when it was not
    /// begun, and now never is.
    pub(super) fn drop_run(&self, task: i64, n: i64) -> bool {
        let mut never = false;
        if let Some(l) = lock(&self.lines).get_mut(&task) {
            if let Some(r) = l.runs.iter_mut().find(|r| r.n == n) {
                r.stop.store(true, Ordering::SeqCst);
                never = matches!(
                    r.stage,
                    Stage::Waiting | Stage::Room | Stage::Going { placed: false, .. }
                );
                if never {
                    r.stage = Stage::Ended(End {
                        text: format!("Run {n} was not made: it is not needed any more."),
                        short: None,
                        state: "dropped",
                    });
                }
            }
            l.next();
        }
        self.moved.notify_all();
        self.freed.notify_all();
        never
    }

    /// Is run `n` the project's quick check?
    pub(super) fn is_quick(&self, task: i64, n: i64) -> bool {
        lock(&self.lines)
            .get(&task)
            .is_some_and(|l| l.runs.iter().any(|r| r.n == n && r.quick))
    }

    /// Does a run of `task` go or wait right now?
    pub(super) fn busy(&self, task: i64) -> bool {
        self.unless_busy(task, || ()).is_none()
    }

    /// Do `work` while no run of the task goes or waits, and none can join meanwhile; nothing when one does. It is short:
    /// every task's runs wait for it, and it takes no lock.
    pub(super) fn unless_busy<T>(&self, task: i64, work: impl FnOnce() -> T) -> Option<T> {
        let lines = lock(&self.lines);
        let busy = lines
            .get(&task)
            .is_some_and(|l| l.runs.iter().any(|r| !matches!(r.stage, Stage::Ended(_))));
        (!busy).then(work)
    }

    pub(super) fn seen(&self, task: i64, n: i64) -> Seen {
        lock(&self.lines)
            .get(&task)
            .map_or(Seen::Unknown, |l| l.seen(n))
    }

    /// Does run `n` wait behind another that is wanted still? Behind one that was told to end it waits a moment only.
    pub(super) fn stands_behind(&self, task: i64, n: i64) -> bool {
        lock(&self.lines).get(&task).is_some_and(|l| {
            matches!(l.seen(n), Seen::Waiting { .. })
                && l.runs
                    .iter()
                    .take_while(|r| r.n != n)
                    .any(|r| !matches!(r.stage, Stage::Ended(_)) && !r.stop.load(Ordering::SeqCst))
        })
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
                Seen::Room | Seen::Ended(_) | Seen::Unknown => return false,
            }
        }
    }

    /// Run `n`, whose turn in its task's line has come, waits for a place on the machine (`waits`), or has it and
    /// begins. False when it was dropped meanwhile.
    pub(super) fn room(&self, task: i64, n: i64, waits: bool) -> bool {
        let mut there = false;
        if let Some(r) = lock(&self.lines)
            .get_mut(&task)
            .and_then(|l| l.runs.iter_mut().find(|r| r.n == n))
        {
            there = !matches!(r.stage, Stage::Ended(_));
            if there {
                r.stage = if waits {
                    Stage::Room
                } else {
                    Stage::Going {
                        since: Instant::now(),
                        placed: true,
                        copied: None,
                    }
                };
            }
        }
        self.moved.notify_all();
        there
    }

    /// A place on the machine for a heavy command of `task`, waited for in line: kept until what this gives is dropped.
    /// None when `gone` says that the command is not to be run any more. `waits` is called once, when it has to wait.
    pub(super) fn place(
        &self,
        task: i64,
        what: &'static str,
        has: &dyn Fn() -> Has,
        gone: &dyn Fn() -> bool,
        waits: &dyn Fn(),
    ) -> Option<Place<'_>> {
        self.place_in(task, what, (None, None), has, gone, waits)
    }

    /// The same for a command that lets every other go first: it stands behind all that wait, whenever they came. After
    /// `lets` it keeps its place in the line, as any other.
    pub(super) fn last_place(
        &self,
        what: &'static str,
        lets: Duration,
        has: &dyn Fn() -> Has,
        gone: &dyn Fn() -> bool,
    ) -> Option<Place<'_>> {
        self.place_in(0, what, (Some(lets), None), has, gone, &|| {})
    }

    /// The same as [`Lines::place`] for `command` of `project`, which waits for little when its last runs were small.
    /// [`Place::ran`] is to be told how it went.
    pub(super) fn place_of(
        &self,
        task: i64,
        (project, what): Whose,
        command: &str,
        has: &dyn Fn() -> Has,
        gone: &dyn Fn() -> bool,
        waits: &dyn Fn(),
    ) -> Option<Place<'_>> {
        let small = self.needs.small((project, what), command);
        self.place_in(task, what, (None, small), has, gone, waits)
    }

    /// The same for a program of Workroom's own that was measured to need no more than `most` bytes: it is taken for
    /// small from its first run on, and [`Engine::run_in_place`] holds it to that.
    pub(super) fn place_within(
        &self,
        task: i64,
        (project, what): Whose,
        (command, most): (&str, u64),
        has: &dyn Fn() -> Has,
        gone: &dyn Fn() -> bool,
        waits: &dyn Fn(),
    ) -> Option<Place<'_>> {
        let small = self.needs.within((project, what), command, most);
        let mut place = self.place_in(task, what, (None, small), has, gone, waits)?;
        place.own = Some(Own {
            whose: (project, what),
            command: command.to_string(),
            ceiling: small.map(Ceiling::new),
        });
        Some(place)
    }

    fn place_in(
        &self,
        task: i64,
        what: &'static str,
        (lets, small): (Option<Duration>, Option<u64>),
        has: &dyn Fn() -> Has,
        gone: &dyn Fn() -> bool,
        waits: &dyn Fn(),
    ) -> Option<Place<'_>> {
        let (came, last) = (Instant::now(), lets.is_some());
        let place = {
            let mut heavy = lock(&self.heavy);
            heavy.retain(|h| !h.lapsed());
            let id = heavy.iter().map(|h| h.id).max().unwrap_or(0) + 1;
            let mut one = Heavy {
                id,
                task,
                last,
                what,
                asked: now(),
                went: None,
                by: std::thread::current().id(),
                small,
                most: None,
                kept: None,
            };
            // The place a command of this kind of its task had before the restart is its place now, with the time it
            // has waited since then.
            let kind = |h: &Heavy| h.kept.as_ref().is_some_and(|(_, kind)| kind == what);
            let mine = |h: &Heavy| task != 0 && h.task == task && kind(h);
            if let Some(at) = heavy.iter().position(mine) {
                one.asked = heavy[at].asked;
                heavy[at] = one;
            } else {
                // The list is the order they go in.
                let behind = heavy
                    .iter()
                    .position(|h| !last && h.last && h.went.is_none());
                let at = behind.unwrap_or(heavy.len());
                heavy.insert(at, one);
            }
            Place {
                lines: self,
                id,
                own: None,
            }
        };
        let mut told = false;
        loop {
            if gone() {
                return None;
            }
            let mut heavy = lock(&self.heavy);
            heavy.retain(|h| !h.lapsed());
            if lets.is_some_and(|l| came.elapsed() >= l) {
                if let Some(h) = heavy.iter_mut().find(|h| h.id == place.id) {
                    h.last = false;
                }
            }
            // What is free is read while no other can start, and only for one that may be next. While a restart waits,
            // none goes.
            let shut = self.is_shut();
            let may = |h: &Heavy| !shut && h.went.is_none() && h.kept.is_none();
            let first = heavy.iter().position(may);
            let me = heavy.iter().position(|h| h.id == place.id);
            if let Some(at) =
                me.filter(|at| may(&heavy[*at]) && (small.is_some() || first == Some(*at)))
            {
                if may_go(&has(), &heavy, at) {
                    heavy[at].went = Some(Instant::now());
                    drop(heavy);
                    self.freed.notify_all();
                    return Some(place);
                }
            }
            if !told {
                drop(heavy);
                told = true;
                waits();
                continue;
            }
            drop(self.freed.wait_timeout(heavy, LOOK));
        }
    }

    /// No heavy command starts from now on (`shut`), or they start again: those that wait look at once.
    pub(super) fn shut(&self, shut: bool) {
        if shut {
            // An ask that comes while the restart is being made leaves it at that.
            let _ = self
                .shut
                .compare_exchange(OPEN, WAITS, Ordering::SeqCst, Ordering::SeqCst);
        } else {
            self.shut.store(OPEN, Ordering::SeqCst);
        }
        self.freed.notify_all();
    }

    /// The restart that waited is being made: what ends from now on, until [`Lines::shut`] opens the line again, was cut.
    pub(super) fn shut_for_all(&self) {
        // With the line held, as whoever gives a place back has it ([`Place`]'s drop).
        let _heavy = lock(&self.heavy);
        self.shut.store(GOES, Ordering::SeqCst);
    }

    /// Whether no heavy command starts now ([`Lines::shut`]).
    pub(super) fn is_shut(&self) -> bool {
        self.shut.load(Ordering::SeqCst) != OPEN
    }

    /// Whether a restart is being made ([`Lines::shut_for_all`]).
    pub(super) fn holds_all(&self) -> bool {
        self.shut.load(Ordering::SeqCst) == GOES
    }

    /// The tasks with a heavy command: those whose command a restart waits for, each with what is known of it, and
    /// those whose command only stands in line. A task with both is in the first.
    /// A command of no task (a project's ready-made build, which gives up by itself) is in neither, and neither is a
    /// place kept from before a restart, which no command has taken.
    pub(super) fn tasks(&self) -> (HashMap<i64, Waited>, HashSet<i64>) {
        let (cut, at) = (lock(&self.cut).clone(), now());
        let most = waited_at_most();
        let longer = |h: &Heavy| {
            let ran = h.went?.elapsed();
            let known = |c: &Cut| cut_of(c, h.task, h.what) && at - c.2 <= CUT_KNOWN_FOR;
            waited_longer(most, ran, cut.iter().any(known))
        };
        let heavy = lock(&self.heavy);
        let heavy: Vec<&Heavy> = heavy.iter().filter(|h| h.kept.is_none()).collect();
        let mut goes: HashMap<i64, Waited> = HashMap::new();
        for h in heavy.iter().filter(|h| h.task != 0 && h.went.is_some()) {
            let one = Waited {
                what: h.what,
                runs: h.went.is_some(),
                longer: longer(h),
                known: longer(h).is_some(),
            };
            // Of two commands of a task the one a restart waits longer for is said.
            let known = goes.entry(h.task).or_insert(one);
            if one.longer > known.longer {
                *known = one;
            }
        }
        let waits = heavy
            .iter()
            .filter(|h| h.task != 0 && h.went.is_none() && !goes.contains_key(&h.task))
            .map(|h| h.task)
            .collect();
        (goes, waits)
    }

    /// The commands a restart cut that have not run to an end since, as the start after it read them
    /// ([`Lines::cut_now`]): a restart waits longer for the task's next command of such a kind ([`Lines::tasks`]).
    pub(super) fn cut_before(&self, cut: Vec<Cut>) {
        *lock(&self.cut) = cut;
    }

    /// What a restart made at `now` cuts, for the start after it: each command that has its place and runs, with how
    /// long it has run (or how long the one cut before it had, when that is more), and what was cut before and is
    /// still known, each kind of command of a task once. Not one of no task, and nothing known for longer than [`CUT_KNOWN_FOR`]. A command that was
    /// cut before and has now run for the longest a restart waits for one ([`waited_at_most`]) is cut all the same,
    /// and is not known any more: it had its longer wait, and no command gets it at every restart.
    pub(super) fn cut_now(&self, now: i64) -> Vec<Cut> {
        self.cut_at(now, waited_at_most())
    }

    /// [`Lines::cut_now`], with the longest a restart waits for a command that was cut before.
    fn cut_at(&self, now: i64, most: Duration) -> Vec<Cut> {
        let known = lock(&self.cut).clone();
        let fresh = |c: &&Cut| now - c.2 <= CUT_KNOWN_FOR;
        let before = |task: i64, what: &str| {
            let of = |c: &&Cut| cut_of(c, task, what);
            known.iter().filter(fresh).find(of)
        };
        let mut cut = vec![];
        let mut over: HashSet<(i64, String)> = HashSet::new();
        for h in lock(&self.heavy)
            .iter()
            .filter(|h| h.task != 0 && h.kept.is_none())
        {
            let Some(ran) = h.went.map(|went| went.elapsed()) else {
                continue;
            };
            match before(h.task, h.what) {
                Some(_) if ran >= most => {
                    over.insert((h.task, h.what.to_string()));
                }
                was => {
                    let ran = ran.as_secs().max(was.map_or(0, |c| c.3));
                    cut.push((h.task, h.what.to_string(), now, ran));
                }
            }
        }
        cut.extend(known.into_iter().filter(|c| now - c.2 <= CUT_KNOWN_FOR));
        let mut seen = HashSet::new();
        cut.retain(|c| !over.contains(&(c.0, c.1.clone())) && seen.insert((c.0, c.1.clone())));
        cut
    }

    /// The order of the line now, for the next start ([`Lines::keep`]): each kind of command of a task once (task,
    /// when it was asked for, whose command it is), those that go and those that wait alike, and a place still kept
    /// from the restart before.
    pub(super) fn order(&self) -> Vec<Kept> {
        let mut seen = HashSet::new();
        lock(&self.heavy)
            .iter()
            .filter(|h| h.task != 0 && !h.lapsed())
            .map(|h| {
                let kind = h.kept.as_ref().map_or(h.what, |(_, kind)| kind.as_str());
                (h.task, h.asked, kind.to_string())
            })
            .filter(|(task, _, kind)| seen.insert((*task, kind.clone())))
            .collect()
    }

    /// The places commands had in the line before a restart (`places`, in their order), marked in front of whatever
    /// asks from now on, each for `time`. The next command of that kind of its task stands where its mark stood
    /// ([`Lines::place`]); a mark holds nobody back, and one that nobody took is forgotten. None is marked twice, and
    /// none for a kind of command of the task that stands in the line already.
    pub(super) fn keep(&self, places: &[Kept], time: Duration) {
        let until = Instant::now() + time;
        let mut heavy = lock(&self.heavy);
        let first = heavy.iter().map(|h| h.id).max().unwrap_or(0) + 1;
        let mut here: HashSet<(i64, String)> = heavy
            .iter()
            .map(|h| {
                let kind = h.kept.as_ref().map_or(h.what, |(_, kind)| kind.as_str());
                (h.task, kind.to_string())
            })
            .collect();
        let kept: Vec<Heavy> = places
            .iter()
            .filter(|(task, _, kind)| *task != 0 && here.insert((*task, kind.clone())))
            .zip(first..)
            .map(|((task, asked, kind), id)| Heavy {
                id,
                task: *task,
                last: false,
                what: KEPT_PLACE,
                asked: *asked,
                went: None,
                by: std::thread::current().id(),
                small: None,
                most: None,
                kept: Some((until, kind.clone())),
            })
            .collect();
        heavy.splice(0..0, kept);
        drop(heavy);
        self.freed.notify_all();
    }

    /// The heavy command that has its place through this thread: its task, and whose command it is.
    pub(super) fn here(&self) -> Option<(i64, &'static str)> {
        let me = std::thread::current().id();
        lock(&self.heavy)
            .iter()
            .find(|h| h.by == me && h.went.is_some())
            .map(|h| (h.task, h.what))
    }

    /// The command that has its place through this thread held `most` bytes at one time.
    pub(super) fn held_memory(&self, most: u64) {
        let me = std::thread::current().id();
        let mut heavy = lock(&self.heavy);
        if let Some(h) = heavy.iter_mut().find(|h| h.by == me && h.went.is_some()) {
            h.most = h.most.max(Some(most));
        }
    }

    /// The heavy commands that wait, oldest first. A place kept from before a restart is none of them.
    pub(super) fn waiting(&self, has: &dyn Fn() -> Has) -> Vec<Waits> {
        let heavy = lock(&self.heavy);
        if heavy.iter().all(|h| h.went.is_some() || h.kept.is_some()) {
            return Vec::new();
        }
        let (has, goes) = (has(), going(&heavy));
        let waits: Vec<&Heavy> = heavy
            .iter()
            .filter(|h| h.went.is_none() && h.kept.is_none())
            .collect();
        waits
            .iter()
            .enumerate()
            .map(|(at, h)| {
                let short = short(&has, &goes, h.small);
                // A small one goes past the big ones, but not where all wait for the memory the person set.
                let goes_past =
                    h.small.is_some() && (has.floor.is_some() || short == Some(Short::Places));
                let before = waits[..at].iter();
                Waits {
                    task: h.task,
                    what: h.what,
                    asked: h.asked,
                    ahead: before
                        .filter(|b| !goes_past || !passes(h.small, b.small))
                        .count(),
                    short,
                    must: has.must(h.small),
                    small: h.small.is_some(),
                }
            })
            .collect()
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

    /// Is run `n`, which goes, still to read the work, or not through with it? What is changed now may reach it then. It
    /// goes from the moment the run before it ends, and waits for its place and copies the work only after that.
    pub(super) fn has_yet_to_read(&self, task: i64, n: i64) -> bool {
        let yet = |r: &Run| matches!(r.stage, Stage::Room | Stage::Going { copied: None, .. });
        lock(&self.lines)
            .get(&task)
            .is_some_and(|l| l.runs.iter().any(|r| r.n == n && yet(r)))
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

    /// The agent's turn ended or was stopped: the runs that still wait, for another or for a place on the machine, are
    /// not made, since the work they were asked for is handed over. So is one whose turn has come and that has not
    /// asked for its place yet. The one that has its place is left to end. Gives the dropped runs, each with its command.
    pub(super) fn drop_waiting(&self, task: i64) -> Vec<(i64, String)> {
        let mut dropped = Vec::new();
        if let Some(l) = lock(&self.lines).get_mut(&task) {
            for r in l.runs.iter_mut().filter(|r| !r.stays) {
                if matches!(
                    r.stage,
                    Stage::Waiting | Stage::Room | Stage::Going { placed: false, .. }
                ) {
                    r.stage = Stage::Ended(End {
                        text: format!("Run {} (`{}`) was not made: your turn ended before it was its turn. Ask for it again if you still need it.", r.n, r.command),
                        short: None,
                        state: "dropped",
                    });
                    dropped.push((r.n, r.command.clone()));
                }
            }
            l.next();
        }
        self.moved.notify_all();
        // One of them may stand in the machine's line too: it looks at once, and leaves it.
        self.freed.notify_all();
        dropped
    }

    /// The call that asked for run `n` stays open until the run ended, or until it is [`HELD`] past the copying of
    /// the work, but not at all while the run waits for another. Where it ended, its agent is told so with this answer.
    pub(super) fn held(&self, task: i64, n: i64) -> Seen {
        let mut lines = lock(&self.lines);
        loop {
            let Some(line) = lines.get_mut(&task) else {
                return Seen::Unknown;
            };
            let seen = line.seen(n);
            let copied = line
                .runs
                .iter_mut()
                .find(|r| r.n == n)
                .and_then(|r| match r.stage {
                    Stage::Going { copied, .. } => copied,
                    Stage::Ended(_) => {
                        r.told = true;
                        None
                    }
                    _ => None,
                });
            let left = match (&seen, copied) {
                (Seen::Going(_), None) => LOOK,
                (Seen::Going(_), Some(at)) => held_for().saturating_sub(at.elapsed()),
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

    /// Wait up to `most` until `done` says the run's state, or its task's line, is what is wanted, or until `gone` says
    /// nobody waits.
    fn wait_until(
        &self,
        task: i64,
        n: i64,
        most: Duration,
        gone: &dyn Fn() -> bool,
        mut done: impl FnMut(&Seen, Option<&mut Line>) -> bool,
    ) -> Seen {
        let until = Instant::now() + most;
        let mut lines = lock(&self.lines);
        loop {
            let seen = lines.get(&task).map_or(Seen::Unknown, |l| l.seen(n));
            let left = until.saturating_duration_since(Instant::now());
            if done(&seen, lines.get_mut(&task)) || left.is_zero() || gone() {
                return seen;
            }
            lines = self
                .moved
                .wait_timeout(lines, left.min(LOOK))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Wait up to `most` for run `n` to appear in `task`'s line, or until `gone` says that nobody waits for the answer.
    pub(super) fn wait_for_start(
        &self,
        task: i64,
        n: i64,
        most: Duration,
        gone: &dyn Fn() -> bool,
    ) -> Seen {
        self.wait_until(task, n, most, gone, |s, _| *s != Seen::Unknown)
    }

    /// Wait up to `most` for run `n` to end, or for another that `asker` has to be told of ([`Line::ended_untold`]), or
    /// until `gone` says that nobody waits for the answer. Gives how run `n` stands, and those others; what it gives
    /// counts as told, unless nobody waits for it any more.
    pub(super) fn wait(
        &self,
        (task, n): (i64, i64),
        asker: &Asker,
        most: Duration,
        gone: &dyn Fn() -> bool,
    ) -> (Seen, Others) {
        let mut others = Others::new();
        let seen = self.wait_until(task, n, most, gone, |seen, line| {
            let Some(line) = line.filter(|_| *seen != Seen::Unknown) else {
                return true;
            };
            let mut told = vec![n];
            if !matches!(seen, Seen::Ended(_)) {
                others = line.ended_untold(asker, n);
                told = others.iter().map(|o| o.0).collect();
            }
            if !told.is_empty() && !gone() {
                line.tell(asker.turn, &told);
            }
            !told.is_empty()
        });
        (seen, others)
    }
}

/// The GB that must be free for one more heavy command when the person set none, in bytes: a quarter of the machine's
/// memory, and no more than 8 GB. None where the machine's memory cannot be read.
fn own_need(total: Option<u64>) -> u64 {
    total.map_or(0, |t| (t / 4).min(8 * turn_line::GB))
}

fn gb(bytes: u64) -> String {
    let n = bytes as f64 / turn_line::GB as f64;
    format!("{n:.1} GB").replace(".0 GB", " GB")
}

/// What a heavy command waits for, in words.
fn short_words(short: Option<Short>, has: &Has, must: u64, small: bool) -> String {
    let one = if must < has.need {
        "this one, which takes little"
    } else {
        "one more"
    };
    let must = format!(
        "another heavy command is running, and {} of memory must be free for {one}",
        gb(must)
    );
    match short {
        None => "there is room, and it is starting".into(),
        Some(Short::Places) => format!(
            "this machine runs {} {} command{} at once",
            has.most,
            if small { "small" } else { "heavy" },
            if has.most == 1 { "" } else { "s" }
        ),
        Some(Short::Memory) => format!("{must}: {} is free now", gb(has.free.unwrap_or(0))),
        Some(Short::Settling) => {
            format!("{must}, beside what one that has just started will take")
        }
    }
}

impl Engine {
    fn has_room(&self) -> Has {
        let agents = self.agents();
        let (total, free) = crate::memory::all_and_free();
        Has {
            most: agents.machine_commands,
            need: agents
                .machine_command_memory
                .map_or_else(|| own_need(total), |n| n * turn_line::GB),
            free,
            floor: match agents.machine_command_memory {
                Some(_) => None,
                // Where nothing is paused, what would be the floor stays free all the same.
                None => Some(agents.machine_pause_below.filter(|n| *n > 0).map_or_else(
                    || command_memory::own_floor(total),
                    |n| n.saturating_mul(turn_line::GB),
                )),
            },
        }
    }

    /// A place on the machine for a heavy command of the task ([`Lines::place`]), waited for before its own time
    /// begins. The open pages hear when it has to wait, and when its wait is over.
    pub(super) fn heavy_place(
        &self,
        task_id: i64,
        what: &'static str,
        gone: &dyn Fn() -> bool,
        waits: &dyn Fn(),
    ) -> Option<Place<'_>> {
        self.told_of_the_wait(|told| {
            let waits = || {
                waits();
                told();
            };
            self.check_line
                .place(task_id, what, &|| self.has_room(), gone, &waits)
        })
    }

    /// The same for `command` of a project, which waits for little when it is known to be small ([`Lines::place_of`]).
    pub(super) fn heavy_place_of(
        &self,
        task_id: i64,
        whose: Whose,
        command: &str,
        gone: &dyn Fn() -> bool,
    ) -> Option<Place<'_>> {
        self.told_of_the_wait(|told| {
            self.check_line
                .place_of(task_id, whose, command, &|| self.has_room(), gone, told)
        })
    }

    /// The same for `command`, a program of Workroom's own that needs no more than `most` bytes ([`Lines::place_within`]).
    /// It is run with [`Engine::run_in_place`].
    pub(super) fn heavy_place_within(
        &self,
        task_id: i64,
        whose: Whose,
        own: (&str, u64),
        gone: &dyn Fn() -> bool,
        waits: &dyn Fn(),
    ) -> Option<Place<'_>> {
        self.told_of_the_wait(|told| {
            let waits = || {
                waits();
                told();
            };
            self.check_line
                .place_within(task_id, whose, own, &|| self.has_room(), gone, &waits)
        })
    }

    /// Run a command of the task in its `place`, which is given back after. A program of Workroom's own that was let in
    /// as a small one is given the ceiling it is held to. When it goes past that, what came of it is dropped and it
    /// runs once more as a big command, with the limits any other has; nobody is told of a fault. `waits` is called when
    /// it has to wait for that. None when `gone` says meanwhile that it is not to be run any more.
    pub(super) fn run_in_place<T>(
        &self,
        task_id: i64,
        place: Place<'_>,
        gone: &dyn Fn() -> bool,
        waits: &dyn Fn(),
        mut run: impl FnMut(Option<&Ceiling>) -> T,
    ) -> Option<T> {
        let what = place.own.as_ref().map(|o| (o.whose, o.command.clone()));
        let came = run(place.ceiling());
        let Some((whose, command)) = what.filter(|_| place.went_past()) else {
            return Some(came);
        };
        drop((came, place));
        let place = self.heavy_place(task_id, whose.1, gone, waits)?;
        let came = run(None);
        place.ran(whose, &command, true);
        Some(came)
    }

    /// The open pages hear when what `place` asks for has to wait (it calls what it is given), and when that is over.
    fn told_of_the_wait<'a>(
        &self,
        place: impl FnOnce(&dyn Fn()) -> Option<Place<'a>>,
    ) -> Option<Place<'a>> {
        let waited = std::cell::Cell::new(false);
        let place = place(&|| {
            waited.set(true);
            self.line_changed();
        });
        if waited.get() {
            self.line_changed();
        }
        place
    }

    /// A place for a project's ready-made build (`ready.rs`), which lets every other command go first for a while.
    pub(super) fn last_heavy_place(
        &self,
        what: &'static str,
        gone: &dyn Fn() -> bool,
    ) -> Option<Place<'_>> {
        self.check_line
            .last_place(what, LETS_OTHERS, &|| self.has_room(), gone)
    }

    /// Every task with a heavy command that waits for the machine: which, its place and what it waits for, in words.
    pub(super) fn heavy_view(&self) -> HashMap<i64, Value> {
        let mut view = HashMap::new();
        let waiting = self.check_line.waiting(&|| self.has_room());
        if waiting.is_empty() {
            return view;
        }
        let has = self.has_room();
        let shut = self.check_line.is_shut();
        for w in waiting {
            view.entry(w.task).or_insert_with(|| {
                if shut {
                    return json!({"words": format!("{} does not start now: Workroom is about to restart. If the restart is called off, it starts by itself", w.what),
                        "what": w.what, "ahead": w.ahead, "why": SHUT_WORDS, "since": w.asked});
                }
                json!({"words": format!("{} waits for room: {}", w.what, task_facts::place_words(w.ahead)),
                    "what": w.what, "ahead": w.ahead, "why": short_words(w.short, &has, w.must, w.small), "since": w.asked})
            });
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    const GB: u64 = turn_line::GB;

    #[test]
    fn a_call_for_a_long_run_comes_back_after_3_seconds() {
        assert_eq!(held_for(), Duration::from_secs(3));
    }

    /// 8 GB for a command nothing is known of, and 3 GB that are to stay free beside a small one.
    fn has(most: u64, free: u64) -> Has {
        Has {
            most,
            need: 8 * GB,
            free: Some(free * GB),
            floor: Some(3 * GB),
        }
    }

    fn goes(secs: u64, small: Option<u64>) -> Goes {
        Goes {
            since: Duration::from_secs(secs),
            small,
        }
    }

    #[test]
    fn a_heavy_command_starts_beside_another_only_when_there_is_room_for_it() {
        let (old, new) = (goes(60, None), goes(1, None));
        let short = |has: &Has, going: &[Goes]| short(has, going, None);
        // One alone goes whatever is free, so none waits for ever.
        assert_eq!(short(&has(1, 0), &[]), None);
        assert_eq!(short(&has(1, 60), &[old]), Some(Short::Places));
        assert_eq!(short(&has(2, 60), &[old]), None);
        assert_eq!(short(&has(0, 7), &[old]), Some(Short::Memory));
        assert_eq!(short(&has(0, 8), &[old]), None);
        // The 8 GB that let one start are not there for the next until it has had the time to take them.
        assert_eq!(short(&has(0, 15), &[new]), Some(Short::Settling));
        assert_eq!(short(&has(0, 16), &[old, new]), None);
        assert_eq!(short(&has(0, 23), &[new, new]), Some(Short::Settling));
        // With much free, small ones do not wait; nor by a limit that is off, or memory that cannot be read.
        assert_eq!(short(&has(0, 60), &[new, new, new]), None);
        let off = Has {
            need: 0,
            ..has(0, 0)
        };
        assert_eq!(short(&off, &[new, new]), None);
        let unread = Has {
            free: None,
            ..has(0, 0)
        };
        assert_eq!(short(&unread, &[new]), None);
    }

    #[test]
    fn a_command_known_to_be_small_needs_only_its_own_beside_what_stays_free() {
        let small = Some(GB);
        let (old, new, little) = (goes(60, None), goes(1, None), goes(1, small));
        assert_eq!(short(&has(0, 4), &[old], small), None);
        assert_eq!(short(&has(0, 3), &[old], small), Some(Short::Memory));
        // What starts together counts, each with its own: three small ones beside a big one need 3 + 3 GB.
        let two = [old, little, little];
        assert_eq!(short(&has(0, 5), &two, small), Some(Short::Settling));
        assert_eq!(short(&has(0, 6), &two, small), None);
        assert_eq!(short(&has(0, 11), &[new], small), Some(Short::Settling));
        // One that needs very little waits for no big one to settle, but for its own memory and beside small ones.
        let very_little = Some(GB / 2);
        assert_eq!(short(&has(0, 4), &[new], very_little), None);
        assert_eq!(short(&has(0, 3), &[new], very_little), Some(Short::Memory));
        let started = goes(1, very_little);
        assert_eq!(
            short(&has(0, 4), &[started, started], very_little),
            Some(Short::Settling)
        );
        let theirs = Has {
            floor: None,
            ..has(0, 9)
        };
        assert_eq!(short(&theirs, &[new], very_little), Some(Short::Settling));
        assert_eq!(short(&has(0, 12), &[new], small), None);
        assert_eq!(
            short(&has(0, 8), &[old, little], None),
            Some(Short::Settling)
        );
        // Never more than one nothing is known of.
        let much = Has {
            floor: Some(100 * GB),
            ..has(0, 8)
        };
        assert_eq!(short(&much, &[old], small), None);
        // A big one is alone beside small ones, or they could keep it waiting for ever; a small one is not.
        assert_eq!(short(&has(0, 0), &[little, little], None), None);
        assert_eq!(short(&has(0, 0), &[little], small), Some(Short::Memory));
        // As many small ones as big ones, each beside the other; and memory the person set holds for both.
        assert_eq!(short(&has(1, 60), &[little], small), Some(Short::Places));
        assert_eq!(short(&has(2, 60), &[little, new], small), None);
        assert_eq!(short(&has(1, 60), &[old], small), None);
        assert_eq!(short(&has(1, 60), &[little], None), None);
        assert_eq!(
            short(&has(1, 60), &[little, old], None),
            Some(Short::Places)
        );
        let theirs = Has {
            floor: None,
            ..has(0, 7)
        };
        assert_eq!(short(&theirs, &[old], small), Some(Short::Memory));
        assert_eq!(short(&theirs, &[little], None), Some(Short::Memory));
        assert_eq!(theirs.must(small), 8 * GB);
    }

    #[test]
    fn a_small_command_goes_past_big_ones_that_wait_for_memory_and_says_what_it_waits_for() {
        let heavy = |id, went: bool, small| Heavy {
            id,
            task: id as i64,
            last: false,
            what: "It",
            asked: 0,
            went: went.then(|| Instant::now() - Duration::from_secs(60)),
            by: std::thread::current().id(),
            small,
            most: None,
            kept: None,
        };
        let small = Some(GB);
        let lines = Lines::default();
        lock(&lines.heavy).extend([
            heavy(1, true, None),
            heavy(2, false, None),
            heavy(3, false, small),
            heavy(4, false, small),
        ]);
        let may = |has: Has| {
            (1..4)
                .map(|at| may_go(&has, &lock(&lines.heavy), at))
                .collect::<Vec<_>>()
        };
        assert_eq!(may(has(0, 3)), [false; 3]);
        assert_eq!(may(has(0, 5)), [false, true, false], "one after another");
        assert_eq!(
            may(has(0, 8)),
            [true, false, false],
            "nobody goes past one there is room for"
        );
        let beside = "it takes no place of the big ones";
        assert_eq!(may(has(1, 60)), [false, true, false], "{beside}");
        assert_eq!(may(has(2, 5)), [false, true, false]);
        let theirs = Has {
            floor: None,
            ..has(0, 5)
        };
        assert_eq!(may(theirs), [false; 3]);
        // Beside a small one that goes: a big one, but no more small ones than big ones may.
        lock(&lines.heavy).push(heavy(5, true, small));
        assert_eq!(may(has(1, 60)), [false; 3]);
        assert_eq!(may(has(2, 60)), [true, false, false]);
        lock(&lines.heavy).pop();
        // A big one there is room for does not wait behind small ones that have no place.
        let behind = [
            heavy(1, true, small),
            heavy(2, false, small),
            heavy(3, false, None),
            heavy(4, false, None),
        ];
        let big = [1, 2, 3].map(|at| may_go(&has(1, 60), &behind, at));
        assert_eq!(big, [false, true, false]);
        // One that needs very little goes past a small one there is no room for, and behind none that there is.
        let less = [
            heavy(1, true, None),
            heavy(2, false, small),
            heavy(3, false, Some(GB / 2)),
        ];
        let little = |free| {
            let mut has = has(0, 0);
            has.free = Some(free);
            [1, 2].map(|at| may_go(&has, &less, at))
        };
        assert_eq!(little(3 * GB + GB / 2), [false, true]);
        assert_eq!(little(4 * GB), [true, false]);
        let seen = |has: Has| {
            lines
                .waiting(&|| has)
                .iter()
                .map(|w| (w.ahead, w.must / GB))
                .collect::<Vec<_>>()
        };
        assert_eq!(seen(has(0, 3)), [(0, 8), (0, 4), (1, 4)]);
        assert_eq!(seen(has(1, 60)), [(0, 8), (0, 4), (1, 4)]);
        assert_eq!(seen(theirs), [(0, 8), (1, 8), (2, 8)]);
        assert_eq!(short_words(Some(Short::Memory), &has(0, 3), 4 * GB, true),
            "another heavy command is running, and 4 GB of memory must be free for this one, which takes little: 3 GB is free now");
    }

    #[test]
    fn what_a_command_took_is_remembered_with_its_place() {
        let lines = Lines::default();
        let setup: Whose = (7, "The project's setup");
        let room = || has(0, 60);
        let never = || false;
        // One nobody looked at is not a small one.
        for _ in 0..2 {
            let place = lines.place_of(1, setup, "npm ci", &room, &never, &|| {});
            assert_eq!(lock(&lines.heavy)[0].small, None);
            place.unwrap().ran(setup, "npm ci", true);
        }
        let run = |most: u64, well: bool| {
            let place = lines.place_of(1, setup, "npm ci", &room, &never, &|| {});
            let known = lock(&lines.heavy)[0].small;
            lines.held_memory(most);
            lines.held_memory(most / 2);
            place.unwrap().ran(setup, "npm ci", well);
            known
        };
        assert_eq!(run(GB / 4, true), None);
        assert_eq!(run(GB / 4, true), Some(GB));
        assert_eq!(run(5 * GB, false), Some(GB), "it grew");
        assert_eq!(run(GB / 4, true), None);
        assert_eq!(run(GB / 4, true), Some(GB));
    }

    #[test]
    fn a_measured_program_is_held_to_its_ceiling_until_it_went_past_it() {
        let lines = Lines::default();
        let look: Whose = (7, "The look at your files");
        let room = || has(0, 60);
        let never = || false;
        let place = || {
            lines
                .place_within(1, look, ("look", GB / 2), &room, &never, &|| {})
                .unwrap()
        };
        let small = || lock(&lines.heavy)[0].small;
        let first = place();
        assert_eq!(small(), Some(GB / 2), "small from its first run on");
        lines.held_memory(GB / 4);
        assert!(!first.ceiling().unwrap().is_past(GB / 4) && !first.went_past());
        drop(first);
        let second = place();
        assert!(second.ceiling().unwrap().is_past(GB) && second.went_past());
        drop(second);
        let third = place();
        assert!(small().is_none() && third.ceiling().is_none() && !third.went_past());
    }

    #[test]
    fn with_nothing_set_the_machine_says_how_much_must_be_free() {
        assert_eq!(own_need(Some(8 * GB)), 2 * GB);
        assert_eq!(own_need(Some(16 * GB)), 4 * GB);
        assert_eq!(own_need(Some(64 * GB)), 8 * GB);
        assert_eq!(own_need(None), 0);
        let has = Has {
            free: Some(5 * GB + GB / 2),
            ..has(1, 0)
        };
        assert_eq!(short_words(Some(Short::Memory), &has, has.need, false),
            "another heavy command is running, and 8 GB of memory must be free for one more: 5.5 GB is free now");
        assert_eq!(
            short_words(Some(Short::Places), &has, has.need, false),
            "this machine runs 1 heavy command at once"
        );
        assert_eq!(
            short_words(Some(Short::Places), &Has { most: 2, ..has }, 4 * GB, true),
            "this machine runs 2 small commands at once"
        );
    }

    #[test]
    fn of_many_heavy_commands_that_race_one_starts_on_the_same_free_memory() {
        let lines = Lines::default();
        // Room for one more beside one, as long as the last to start has not taken its memory.
        let has = || has(0, 12);
        let done = AtomicBool::new(false);
        let went = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for t in 0..8 {
                let (lines, done, went, has) = (&lines, &done, &went, &has);
                s.spawn(move || {
                    let gone = || done.load(Ordering::SeqCst);
                    let place = lines.place(t, "The project's check", has, &gone, &|| {});
                    if place.is_some() {
                        went.fetch_add(1, Ordering::SeqCst);
                        while !gone() {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                    }
                });
            }
            std::thread::sleep(Duration::from_millis(900));
            let seen = (went.load(Ordering::SeqCst), lines.waiting(&has).len());
            // Before it is judged: the threads wait for it, also when it is wrong.
            done.store(true, Ordering::SeqCst);
            assert_eq!(seen, (1, 7));
        });
        assert_eq!(went.load(Ordering::SeqCst), 1);
        assert!(lock(&lines.heavy).is_empty(), "nothing is left in the line");
    }

    /// A place as a restart keeps it: of the agent's check of a task.
    fn kept(task: i64, asked: i64) -> Kept {
        (task, asked, "The agent's check".to_string())
    }

    #[test]
    fn a_command_a_restart_cut_is_known_until_one_as_long_ends_without_a_restart() {
        let lines = Lines::default();
        let room = || Has {
            most: 12,
            ..Has::default()
        };
        let never = || false;
        let (check, setup) = ("The agent's check", "The project's setup");
        let cut = |task: i64, what: &str, at: i64, ran: u64| (task, what.to_string(), at, ran);
        let at = now();
        // The restart that led here cut 7's check and 3's, which had run a moment, and 4's after 20 minutes. It knew
        // of 9's from the one before it, and of 6's from two days ago.
        let known = vec![
            cut(7, check, at, 0),
            cut(3, check, at, 0),
            cut(4, check, at, 1200),
            cut(9, check, at - 100, 0),
            cut(6, check, at - 2 * CUT_KNOWN_FOR, 0),
        ];
        lines.cut_before(known);
        let longer = |task: i64| lines.tasks().0.get(&task).and_then(|w| w.longer);
        // Nothing runs: nothing is waited for longer.
        assert_eq!(lines.tasks(), (HashMap::new(), HashSet::new()));
        // 7's setup is another kind of command; its check, and 3's and 4's, are waited for longer, for no longer than
        // a check may run. 5's check was not cut, and what is known of 6's is too old.
        let setup_7 = lines.place(7, setup, &room, &never, &|| {}).unwrap();
        assert_eq!(longer(7), None);
        let check_7 = lines.place(7, check, &room, &never, &|| {}).unwrap();
        let check_3 = lines.place(3, check, &room, &never, &|| {}).unwrap();
        let check_4 = lines.place(4, check, &room, &never, &|| {}).unwrap();
        let check_5 = lines.place(5, check, &room, &never, &|| {}).unwrap();
        let check_6 = lines.place(6, check, &room, &never, &|| {}).unwrap();
        let most = waited_at_most();
        assert!(longer(7).is_some_and(|left| left <= most && left + Duration::from_secs(5) > most));
        assert!(longer(3).is_some() && longer(4).is_some());
        assert_eq!((longer(5), longer(6)), (None, None));
        assert_eq!(lines.tasks().0[&7].what, check);
        assert!(lines.tasks().0[&7].known && !lines.tasks().0[&5].known);
        // Of a task's two commands the one a restart cut before is named, since the restart waits longer for that.
        let known = lock(&lines.cut).clone();
        lines.cut_before(vec![cut(2, check, at, 0)]);
        let flow_2 = lines
            .place(2, "The workflow's command", &room, &never, &|| {})
            .unwrap();
        let check_2 = lines.place(2, check, &room, &never, &|| {}).unwrap();
        let two = lines.tasks().0[&2];
        assert_eq!((two.what, two.known), (check, true));
        assert!(two.longer.is_some());
        drop((flow_2, check_2));
        lines.cut_before(known);
        // A restart made now cuts what runs, each kind of a task once, and still knows what it knew, with the longer
        // of the two times a command of the kind had run: nothing that is too old.
        // (How long each had run is counted in whole seconds, and a moment is none or one.)
        let seen = |cut: Vec<Cut>| {
            let mut cut: Vec<Cut> = cut
                .into_iter()
                .map(|c| (c.0, c.1, c.2, c.3 / 600))
                .collect();
            cut.sort();
            cut
        };
        let now = seen(lines.cut_now(at + 5));
        let all = [
            cut(3, check, at + 5, 0),
            cut(4, check, at + 5, 2),
            cut(5, check, at + 5, 0),
            cut(6, check, at + 5, 0),
            cut(7, check, at + 5, 0),
            cut(7, setup, at + 5, 0),
            cut(9, check, at - 100, 0),
        ];
        assert_eq!(now, all);
        // A command that was cut before and has run for the longest a restart waits is cut all the same, and is
        // known no more: here that longest is no time at all. What was not known before is written as ever.
        let over = seen(lines.cut_at(at + 5, Duration::ZERO));
        let rest = [
            cut(5, check, at + 5, 0),
            cut(6, check, at + 5, 0),
            cut(7, setup, at + 5, 0),
            cut(9, check, at - 100, 0),
        ];
        assert_eq!(over, rest);
        // 7's check ends, as long as the one that was cut: the next one of 7 is waited for no longer. Its setup ended
        // too, which was not known. 4's check ends after a moment, and the one that was cut had run 20 minutes: that
        // says nothing of the long one, so 4's next check is still waited for.
        drop((check_7, setup_7, check_4));
        let check_7 = lines.place(7, check, &room, &never, &|| {}).unwrap();
        let check_4 = lines.place(4, check, &room, &never, &|| {}).unwrap();
        assert_eq!(longer(7), None);
        assert!(longer(3).is_some() && longer(4).is_some());
        // The restart is being made: what ends from here on is cut by it, and stays known.
        lines.shut(true);
        lines.shut_for_all();
        drop(check_3);
        lines.shut(false);
        let check_3 = lines.place(3, check, &room, &never, &|| {}).unwrap();
        assert!(longer(3).is_some());
        // A command that stood in line and never ran says nothing of the one that was cut.
        lines.cut_before(vec![cut(8, check, at, 0)]);
        let full = || Has {
            most: 1,
            ..Has::default()
        };
        let gone = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let none = lines.place(8, check, &full, &|| gone.load(Ordering::SeqCst), &|| {});
                assert!(none.is_none());
            });
            let clock = Instant::now();
            while lines.tasks().1.is_empty() {
                assert!(clock.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(5));
            }
            gone.store(true, Ordering::SeqCst);
            lines.freed.notify_all();
        });
        assert_eq!(lines.cut_now(at).iter().filter(|c| c.0 == 8).count(), 1);
        drop((check_7, check_3, check_4, check_5, check_6));
    }

    #[test]
    fn a_restart_waits_longer_only_for_a_known_command_and_only_until_it_ran_the_longest() {
        let secs = Duration::from_secs;
        let most = secs(45 * 60);
        // A command of a kind that was cut before is waited for until it has run for the longest in all.
        assert_eq!(waited_longer(most, secs(0), true), Some(most));
        assert_eq!(
            waited_longer(most, secs(20 * 60), true),
            Some(secs(25 * 60))
        );
        assert_eq!(waited_longer(most, secs(45 * 60 - 1), true), Some(secs(1)));
        // Once it has run that long, no longer: a command that never ends holds no restart back for ever.
        assert_eq!(waited_longer(most, most, true), None);
        assert_eq!(waited_longer(most, secs(3 * 60 * 60), true), None);
        // One that was not cut before is never waited for past the restart's time.
        assert_eq!(waited_longer(most, secs(0), false), None);
        assert_eq!(waited_longer(most, secs(20 * 60), false), None);
    }

    #[test]
    fn after_a_restart_a_command_stands_where_it_stood_and_its_mark_holds_nobody_back() {
        let lines = Lines::default();
        let one = || Has {
            most: 1,
            ..Has::default()
        };
        let never = || false;
        // Before the restart 7 stood before 3, and 3 before 8. A command of no task keeps no place.
        let before = [kept(7, 100), kept(3, 140), kept(0, 150), kept(8, 160)];
        lines.keep(&before, Duration::from_secs(600));
        assert_eq!(lines.order(), [kept(7, 100), kept(3, 140), kept(8, 160)]);
        // No command waits yet: there is none to show, and none a restart would wait for or count as standing in line.
        assert!(lines.waiting(&one).is_empty());
        assert_eq!(lines.tasks(), (HashMap::new(), HashSet::new()));
        // One that did not stand there comes first after the start. The machine is free, so it goes: nobody waits
        // for a command that has not come.
        let new = lines
            .place(5, "The agent's check", &one, &never, &|| {
                panic!("a mark holds nobody back")
            })
            .unwrap();
        let order = Mutex::new(Vec::new());
        let seen = || -> Vec<(i64, &'static str, usize, i64)> {
            let waits = lines.waiting(&one);
            waits
                .iter()
                .map(|w| (w.task, w.what, w.ahead, w.asked))
                .collect()
        };
        let until = |n: usize| {
            let clock = Instant::now();
            while lines.waiting(&one).len() != n {
                assert!(clock.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let tasks = || seen().iter().map(|w| (w.0, w.1)).collect::<Vec<_>>();
        let (check, setup) = ("The agent's check", "The project's setup");
        std::thread::scope(|s| {
            let ask = |task: i64, what: &'static str| {
                let (lines, order, one, never) = (&lines, &order, &one, &never);
                s.spawn(move || {
                    let _place = lines.place(task, what, one, never, &|| {});
                    lock(order).push((task, what));
                });
            };
            // Another that did not stand there waits, as the first has the machine's one place.
            ask(6, check);
            until(1);
            // The sandbox of 8's turn is set up before its agent asks for anything. The setup is another kind of
            // command: it stands at the end like any new one, and leaves the check's place alone.
            ask(8, setup);
            until(2);
            assert_eq!(tasks(), [(6, check), (8, setup)]);
            // 8, 3 and 7 ask for their checks again in the opposite order: each stands where it stood, with the
            // time it has waited since before the restart, and before those that came after the start.
            ask(8, check);
            until(3);
            assert_eq!(seen()[0], (8, check, 0, 160));
            ask(3, check);
            until(4);
            ask(7, check);
            until(5);
            let now = [(7, check), (3, check), (8, check), (6, check), (8, setup)];
            assert_eq!(tasks(), now);
            assert_eq!(seen()[0], (7, check, 0, 100));
            // A second restart now would keep that order, with the one that goes.
            let again: Vec<(i64, String)> = lines
                .order()
                .into_iter()
                .map(|(task, _, kind)| (task, kind))
                .collect();
            let whole = [
                (7, check),
                (3, check),
                (8, check),
                (5, check),
                (6, check),
                (8, setup),
            ];
            assert_eq!(again, whole.map(|(task, kind)| (task, kind.to_string())));
            drop(new);
        });
        assert_eq!(
            *lock(&order),
            [(7, check), (3, check), (8, check), (6, check), (8, setup)]
        );
        assert!(lock(&lines.heavy).is_empty());
    }

    #[test]
    fn a_mark_that_nobody_takes_is_forgotten() {
        let lines = Lines::default();
        let one = || Has {
            most: 1,
            ..Has::default()
        };
        let never = || false;
        // A place is kept once, also where it is named twice.
        lines.keep(&[kept(9, 100), kept(9, 120)], Duration::from_secs(600));
        lines.keep(&[kept(9, 100)], Duration::from_secs(600));
        assert_eq!(lines.order(), [kept(9, 100)]);
        // One whose time is over is no place any more: not written down again, and gone at the next look at the line.
        let lines = Lines::default();
        lines.keep(&[kept(9, 100)], Duration::ZERO);
        assert!(lines.order().is_empty());
        let place = lines.place(5, "The agent's check", &one, &never, &|| {});
        assert_eq!(lock(&lines.heavy).len(), 1);
        // And none is kept for a command whose like stands in the line already.
        lines.keep(&[kept(5, 1), kept(9, 100)], Duration::from_secs(600));
        let again: Vec<i64> = lines.order().iter().map(|k| k.0).collect();
        assert_eq!(again, [9, 5]);
        drop(place);
    }

    #[test]
    fn heavy_commands_go_in_their_order_and_one_given_up_leaves_the_line() {
        let lines = Lines::default();
        let one = || Has {
            most: 1,
            ..Has::default()
        };
        let never = || false;
        let first = lines
            .place(1, "The project's check", &one, &never, &|| {
                panic!("one alone does not wait")
            })
            .unwrap();
        let stop = AtomicBool::new(false);
        let order = Mutex::new(Vec::new());
        let until = |n: usize| {
            let clock = Instant::now();
            while lines.waiting(&one).len() != n {
                assert!(clock.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        std::thread::scope(|s| {
            let stopped = s.spawn(|| {
                let gone = || stop.load(Ordering::SeqCst);
                lines
                    .place(2, "The project's setup", &one, &gone, &|| {})
                    .is_none()
            });
            until(1);
            for (t, n) in [(3, 2), (4, 3)] {
                let (lines, order, one, never) = (&lines, &order, &one, &never);
                s.spawn(move || {
                    let _place = lines.place(t, "The workflow's command", one, never, &|| {});
                    lock(order).push(t);
                });
                until(n);
            }
            let seen = lines.waiting(&one);
            let places: Vec<_> = seen.iter().map(|w| (w.task, w.ahead, w.short)).collect();
            let full = Some(Short::Places);
            assert_eq!(places, [(2, 0, full), (3, 1, full), (4, 2, full)]);
            stop.store(true, Ordering::SeqCst);
            assert!(stopped.join().unwrap());
            until(2);
            drop(first);
        });
        assert_eq!(*lock(&order), [3, 4]);
        // One that fails gives its place back too.
        let failed = std::thread::scope(|s| {
            s.spawn(|| {
                let _place = lines.place(5, "The project's check", &one, &never, &|| {});
                panic!("on purpose");
            })
            .join()
        });
        assert!(failed.is_err() && lock(&lines.heavy).is_empty());
    }

    #[test]
    fn a_ready_made_build_lets_those_that_came_after_it_go_first() {
        assert_eq!(order_with(LETS_OTHERS), [3, 4, 0]);
    }

    #[test]
    fn a_ready_made_build_that_has_waited_long_enough_keeps_its_place() {
        assert_eq!(order_with(Duration::ZERO), [0, 3, 4]);
    }

    /// The order in which a ready-made build (0) and the commands of tasks 3 and 4, which come after it, get their place.
    fn order_with(lets: Duration) -> Vec<i64> {
        let lines = Lines::default();
        let one = || Has {
            most: 1,
            ..Has::default()
        };
        let never = || false;
        let first = lines.place(1, "The project's check", &one, &never, &|| {});
        let order = Mutex::new(Vec::new());
        let until = |n: usize| {
            let clock = Instant::now();
            while lines.waiting(&one).len() != n {
                assert!(clock.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        std::thread::scope(|s| {
            s.spawn(|| {
                let _place = lines.last_place("The project's ready-made build", lets, &one, &never);
                lock(&order).push(0);
            });
            until(1);
            for (t, n) in [(3, 2), (4, 3)] {
                let (lines, order, one, never) = (&lines, &order, &one, &never);
                s.spawn(move || {
                    let _place = lines.place(t, "The project's setup", one, never, &|| {});
                    lock(order).push(t);
                });
                until(n);
            }
            drop(first);
        });
        order.into_inner().unwrap()
    }

    #[test]
    fn a_run_that_waits_for_the_machine_holds_no_call_and_ends_with_the_turn() {
        let lines = Lines::default();
        let (a, b) = (lines.join(1, "a").unwrap(), lines.join(1, "b").unwrap());
        assert!(lines.room(1, a, true));
        let clock = Instant::now();
        assert_eq!(lines.held(1, a), Seen::Room);
        assert!(clock.elapsed() < Duration::from_secs(1));
        assert!(matches!(
            lines.seen(1, b),
            Seen::Waiting {
                behind: 1,
                secs: None,
                ..
            }
        ));
        assert!(lines.busy(1));
        assert!(lines.room(1, a, false));
        assert!(matches!(lines.seen(1, a), Seen::Going(0)));
        lines.end(1, a, passed("a"));
        assert!(lines.my_turn(1, b) && lines.room(1, b, true));
        assert_eq!(lines.drop_waiting(1), vec![(b, "b".to_string())]);
        assert!(!lines.room(1, b, false), "a dropped run is never made");
    }

    /// A run is said to go from the moment its turn in the task's line has come, a little before it asks for a place
    /// on the machine. A stop just then must not leave it to wait there, and to begin long after.
    #[test]
    fn a_stop_drops_a_run_that_has_not_asked_for_its_place_yet() {
        for quick in [false, true] {
            let lines = Lines::default();
            let a = lines.join_as(1, "a", quick).unwrap();
            assert!(lines.my_turn(1, a));
            assert_eq!(lines.drop_waiting(1), vec![(a, "a".to_string())]);
            assert!(!lines.room(1, a, true) && !lines.room(1, a, false));
            assert!(matches!(lines.seen(1, a), Seen::Ended(_)));
        }
    }

    #[test]
    fn a_stop_reaches_a_quick_check_from_its_first_moment_and_no_other_run() {
        let lines = Lines::default();
        let quick = lines.join_as(1, "quick", true).unwrap();
        assert!(lines.room(1, quick, false));
        let check = lines.join(2, "make").unwrap();
        assert!(lines.room(2, check, false));
        // Before anything of the quick check has asked what ends it.
        lines.stop_quick(1);
        lines.stop_quick(2);
        assert!(lines.stop_of(1, quick).load(Ordering::SeqCst));
        assert!(!lines.stop_of(2, check).load(Ordering::SeqCst));
        // A person's stop ends any run that goes.
        lines.stop_every(2);
        assert!(lines.stop_of(2, check).load(Ordering::SeqCst));
        // The task's next one is not stopped with it.
        lines.end(1, quick, passed("quick"));
        let next = lines.join_as(1, "quick", true).unwrap();
        assert!(!lines.stop_of(1, next).load(Ordering::SeqCst));
    }

    impl Lines {
        fn join(&self, task: i64, command: &str) -> Option<i64> {
            self.join_as(task, command, false)
        }
    }

    #[test]
    fn a_run_that_is_not_needed_any_more_leaves_the_others_as_they_are() {
        let lines = Lines::default();
        let (goes, waits, next) = (
            lines.join_as(1, "sh words.sh", true).unwrap(),
            lines.join_as(1, "sh words.sh", true).unwrap(),
            lines.join(1, "make").unwrap(),
        );
        assert!(lines.room(1, goes, false));
        assert!(lines.drop_run(1, waits), "it was never begun");
        assert!(!lines.stop_of(1, goes).load(Ordering::SeqCst));
        assert!(!lines.drop_run(1, goes), "it goes, and is told to end");
        assert!(lines.stop_of(1, goes).load(Ordering::SeqCst));
        assert!(matches!(lines.seen(1, goes), Seen::Going(_)));
        lines.end(1, goes, passed("goes"));
        assert!(matches!(lines.seen(1, next), Seen::Going(_)));
    }

    #[test]
    fn a_quick_check_stands_in_the_same_line_and_is_known_as_one() {
        let lines = Lines::default();
        let check = lines.join(1, "make").unwrap();
        assert!(lines.room(1, check, false));
        let quick = lines.join_as(1, "sh words.sh", true).unwrap();
        assert!(matches!(lines.seen(1, quick), Seen::Waiting { .. }));
        assert!(lines.stands_behind(1, quick) && !lines.stands_behind(1, check));
        lines.stop_every(1);
        assert!(
            !lines.stands_behind(1, quick),
            "the one before it is told to end"
        );
        assert_eq!(
            lines.drop_waiting(1),
            vec![(quick, "sh words.sh".to_string())]
        );
        assert!(lines.is_quick(1, quick) && !lines.is_quick(1, check));
    }

    fn passed(text: &str) -> End {
        End {
            text: text.into(),
            short: None,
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
        assert!(lines.room(1, a, false));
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
        let of = |turn| lines.asker(1, turn);
        let short = Duration::from_millis(50);
        assert!(matches!(
            lines.wait((1, a), &of(1), short, &|| false).0,
            Seen::Going(_)
        ));
        let long = Duration::from_secs(60);
        let clock = Instant::now();
        assert!(matches!(
            lines.wait((1, a), &of(1), long, &|| true).0,
            Seen::Going(_)
        ));
        std::thread::scope(|s| {
            let waits = s.spawn(|| lines.wait((1, a), &of(1), long, &|| false).0);
            lines.end(1, a, passed("a"));
            assert_eq!(waits.join().unwrap(), Seen::Ended(passed("a")));
        });
        assert!(clock.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_wait_for_start_wakes_on_join_or_caller_leaving() {
        let lines = Lines::default();
        let long = Duration::from_secs(60);
        let short = Duration::from_millis(30);
        assert_eq!(lines.wait_for_start(1, 1, short, &|| false), Seen::Unknown);
        assert_eq!(lines.wait_for_start(1, 1, long, &|| true), Seen::Unknown);
        std::thread::scope(|s| {
            let waits = s.spawn(|| lines.wait_for_start(1, 1, long, &|| false));
            std::thread::sleep(Duration::from_millis(15));
            assert_eq!(lines.join_as(1, "make", false), Some(1));
            assert!(matches!(waits.join().unwrap(), Seen::Going(_)));
        });
    }

    /// Task 1's turn 5 asks for a run.
    fn ask(lines: &Lines) -> i64 {
        let n = lines.join(1, "make").unwrap();
        lines.asked_in(1, n, 5);
        n
    }

    fn ended(state: &'static str) -> End {
        let text = state.into();
        End {
            text,
            short: None,
            state,
        }
    }

    const LONG: Duration = Duration::from_secs(60);
    /// For a wait that has nothing to come back for: it looks once, and its time is up.
    const ONE_LOOK: Duration = Duration::ZERO;

    /// A wait of turn 5 for run `n`, and how often it has looked and gone back to sleep: `gone` is asked last before each
    /// sleep, with the lock held that an end needs.
    fn sleeps(lines: &Lines, n: i64, looks: &AtomicUsize) -> (Seen, Others) {
        lines.wait((1, n), &lines.asker(1, 5), LONG, &|| {
            looks.fetch_add(1, Ordering::SeqCst);
            false
        })
    }

    /// Until that wait has looked once more, or is over.
    fn looked<T>(looks: &AtomicUsize, wait: &std::thread::ScopedJoinHandle<T>) {
        let before = looks.load(Ordering::SeqCst);
        while looks.load(Ordering::SeqCst) == before && !wait.is_finished() {
            std::thread::yield_now();
        }
    }

    #[test]
    fn waits_of_one_step_all_come_back_when_a_run_ends_without_passing() {
        // "new" stands for a word that nobody has thought of yet.
        for state in ["failed", "found", "unsure", "error", "dropped", "new"] {
            let lines = Lines::default();
            let (short, long, last) = (ask(&lines), ask(&lines), ask(&lines));
            let looks: [AtomicUsize; 3] = Default::default();
            std::thread::scope(|s| {
                let waits = [short, long, last].map(|n| {
                    let (lines, looks) = (&lines, &looks[n as usize - 1]);
                    let wait = s.spawn(move || sleeps(lines, n, looks));
                    while looks.load(Ordering::SeqCst) == 0 {
                        std::thread::yield_now();
                    }
                    wait
                });
                lines.end(1, short, ended(state));
                let [of_short, of_long, of_last] = waits.map(|w| w.join().unwrap());
                assert_eq!(of_short, (Seen::Ended(ended(state)), vec![]));
                assert!(matches!(of_long.0, Seen::Going(_)), "{of_long:?}");
                assert!(matches!(of_last.0, Seen::Waiting { .. }), "{of_last:?}");
                assert_eq!(of_long.1, vec![(short, state)]);
                assert_eq!(of_last.1, vec![(short, state)]);
            });
        }
    }

    #[test]
    fn runs_that_ended_untold_before_a_wait_bring_it_back_once() {
        let lines = Lines::default();
        let (a, b, c) = (ask(&lines), ask(&lines), ask(&lines));
        lines.end(1, a, ended("failed"));
        lines.end(1, b, ended("unsure"));
        // An answer that nobody waits for tells nobody.
        lines.wait((1, c), &lines.asker(1, 5), LONG, &|| true);
        // Two waits that began before either was answered.
        let (one, two) = (lines.asker(1, 5), lines.asker(1, 5));
        for asker in [one, two] {
            let (seen, others) = lines.wait((1, c), &asker, LONG, &|| false);
            assert!(matches!(seen, Seen::Going(_)));
            assert_eq!(others, vec![(a, "failed"), (b, "unsure")]);
        }
        // The next one sleeps until its own run ends.
        let looks = AtomicUsize::new(0);
        std::thread::scope(|s| {
            let wait = s.spawn(|| sleeps(&lines, c, &looks));
            looked(&looks, &wait);
            assert!(!wait.is_finished());
            lines.end(1, c, passed("c"));
            assert_eq!(wait.join().unwrap(), (Seen::Ended(passed("c")), vec![]));
        });
    }

    #[test]
    fn a_run_told_by_its_own_wait_or_by_run_check_brings_no_wait_back() {
        let lines = Lines::default();
        let (a, b, c) = (ask(&lines), ask(&lines), ask(&lines));
        lines.end(1, a, ended("failed"));
        lines.end(1, b, ended("failed"));
        lines.wait((1, a), &lines.asker(1, 5), LONG, &|| false);
        // The call of `run_check` that asked for it.
        assert_eq!(lines.held(1, b), Seen::Ended(ended("failed")));
        let (_, others) = lines.wait((1, c), &lines.asker(1, 5), ONE_LOOK, &|| false);
        assert_eq!(others, vec![]);
    }

    #[test]
    fn a_run_that_passed_or_found_nothing_brings_no_wait_back() {
        for state in ["passed", "nothing"] {
            let lines = Lines::default();
            let (before, during, bad, n) = (ask(&lines), ask(&lines), ask(&lines), ask(&lines));
            lines.end(1, before, ended(state));
            let looks = AtomicUsize::new(0);
            std::thread::scope(|s| {
                let wait = s.spawn(|| sleeps(&lines, n, &looks));
                looked(&looks, &wait);
                lines.end(1, during, ended(state));
                looked(&looks, &wait);
                assert!(!wait.is_finished(), "{state}");
                // Nor is it named when a third one brings the wait back.
                lines.end(1, bad, ended("failed"));
                assert_eq!(wait.join().unwrap().1, vec![(bad, "failed")]);
            });
        }
    }

    #[test]
    fn a_run_of_another_task_brings_no_wait_back() {
        let lines = Lines::default();
        let n = ask(&lines);
        // The same turn's number, so that only the task tells them apart.
        let other = lines.join(2, "make").unwrap();
        let second = lines.join(2, "make").unwrap();
        for r in [other, second] {
            lines.asked_in(2, r, 5);
            lines.end(2, r, ended("failed"));
        }
        let (_, others) = lines.wait((1, n), &lines.asker(1, 5), ONE_LOOK, &|| false);
        assert_eq!(others, vec![]);
    }

    #[test]
    fn a_run_of_an_earlier_turn_brings_no_wait_back() {
        let lines = Lines::default();
        let (earlier, n) = (lines.join(1, "make").unwrap(), ask(&lines));
        lines.asked_in(1, earlier, 4);
        lines.end(1, earlier, ended("failed"));
        let wait = |n, most| lines.wait((1, n), &lines.asker(1, 5), most, &|| false);
        assert_eq!(wait(n, ONE_LOOK).1, vec![]);
        // Asked for by its number, its result is there.
        assert_eq!(wait(earlier, LONG).0, Seen::Ended(ended("failed")));
    }
}
