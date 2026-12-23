//! The disk under the sandboxes' scratch files (`fence::scratch`): each sandbox's `/tmp` and `/var/tmp` is a folder in
//! this run's `workroom-scratch-NUMBER/` of the data folder, new for each command and gone at its end.
//!
//! While a sandbox runs, the free space is looked at: every two seconds while far more is free than a disk can take in
//! that time, more often the less it is ([`wait_after`]), and at once when another sandbox starts or one that was held
//! still goes on. Workroom has two limits for its data folder already:
//!
//! - below `doctor::LOW_SPACE` (2 GB), an agent whose scratch files take a good part of it is named once in its
//!   conversation;
//! - below `health::FAIL_SPACE` (512 MB), where Workroom's own writes begin to fail, the sandbox with the most scratch
//!   files is ended and its files are cleared. Its turn, check, setup or command says why.
//!
//! What a sandbox writes elsewhere (its work copy, its login folder) is not measured here. A sandbox whose scratch
//! files take little is never ended: that would give nothing back.

use std::sync::{Condvar, OnceLock, Weak};
use std::time::Instant;

use super::big_copy::free_now;
use super::*;
use crate::copy_size::bytes_words;

/// The longest and the shortest time between two looks.
const LOOK_FAR: Duration = Duration::from_secs(2);
const LOOK_CLOSELY: Duration = Duration::from_millis(50);
/// What a fast disk takes in a second.
const DISK_TAKES: u64 = 8 << 30;
/// After a look with the disk full, when a sandbox was ended and its files are being cleared, and when none was worth
/// ending: each such look reads the size of every scratch folder again.
const LOOK_CLEARING: Duration = Duration::from_millis(250);
const LOOK_IN_VAIN: Duration = Duration::from_secs(1);
/// Sandboxes with less than this are not ended when the space runs out.
const WORTH_ENDING: u64 = 64 << 20;
/// Agents with less than this are not named when it is low.
const WORTH_SAYING: u64 = 256 << 20;
/// How long between two measurings for that word.
const SAY_EVERY: Duration = Duration::from_secs(5);
/// How long the space of a sandbox that was ended is waited for before another one is ended.
const CLEARED_IN: Duration = Duration::from_secs(20);
/// Entries looked at in one scratch folder.
const MOST_ENTRIES: u64 = 200_000;
/// What the last run left is tried again so often, this far apart: a program of it may still be on its way out.
const CLEAR_TRIES: u32 = 5;
const CLEAR_AGAIN: Duration = Duration::from_secs(2);

/// Whose agent a scratch folder is, to be told of the disk in its conversation, and how its sandbox is ended.
pub(super) struct Agent {
    pub task_id: i64,
    pub sid: i64,
    /// Ends the sandbox. True when no turn ran in it (its program was only kept ready, `warm.rs`), so that no turn
    /// will say why.
    pub end: Box<dyn Fn() -> bool + Send + Sync>,
}

/// One running sandbox's scratch folder, watched for as long as this is held.
pub(super) struct Watched {
    dir: PathBuf,
    /// None for a check, a setup or a command: `run_in_fence` asks [`Watched::ended`] while it waits, and ends it.
    agent: Option<Agent>,
    ended: OnceLock<(Instant, String)>,
    said_low: AtomicBool,
    /// Its programs are stopped between two turns (`warm.rs`), so they write nothing.
    still: AtomicBool,
    watch: Arc<Watching>,
}

impl Watched {
    /// What was found, in words that go on from "Workroom stopped it: ", when it was ended for want of space.
    pub fn ended(&self) -> Option<&str> {
        self.ended.get().map(|(_, words)| words.as_str())
    }

    /// Say that its programs were stopped, or are about to go on.
    pub fn held_still(&self, still: bool) {
        self.still.store(still, Ordering::SeqCst);
        if !still {
            lock(&self.watch.state).look_now = true;
            self.watch.changed.notify_all();
        }
    }
}

/// This run's folder for scratch folders, and the look at the disk under them.
#[derive(Default)]
pub(super) struct Watch {
    root: Mutex<Option<fence::scratch::Root>>,
    watching: Arc<Watching>,
}

/// What the thread that looks at the disk shares with the sandboxes that start and go on.
#[derive(Default)]
struct Watching {
    state: Mutex<Running>,
    changed: Condvar,
}

#[derive(Default)]
struct Running {
    /// The sandboxes that run now.
    all: Vec<Weak<Watched>>,
    /// Whether the thread does.
    thread: bool,
    /// The thread's wait is over: something changed.
    look_now: bool,
}

/// What a look at the disk found.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    /// Not full.
    Room,
    /// Full, and a sandbox was ended whose files are being cleared.
    Clearing,
    /// Full, and no sandbox has enough there to be worth ending.
    InVain,
}

/// How long to wait after a look that found `free` bytes (none when they cannot be read): no longer than a fast disk
/// takes to come from there to the lower limit. With every sandbox held still, nothing in them writes.
fn wait_after(look: Look, free: Option<u64>, all_still: bool) -> Duration {
    if all_still {
        return LOOK_FAR;
    }
    match look {
        Look::Clearing => LOOK_CLEARING,
        Look::InVain => LOOK_IN_VAIN,
        Look::Room => free.map_or(LOOK_FAR, |free| {
            let room = free.saturating_sub(health::FAIL_SPACE);
            Duration::from_millis(room.saturating_mul(1000) / DISK_TAKES)
                .clamp(LOOK_CLOSELY, LOOK_FAR)
        }),
    }
}

/// Remove the scratch folder of `run`, whose program has ended, on a thread of its own: gigabytes take a moment, and
/// a turn's end does not wait for them. `watched` is held until then, so that no other sandbox is ended meanwhile for
/// space that is just coming free.
pub(super) fn clear_later(run: fence::session::Run, watched: Option<Arc<Watched>>) {
    let _ = std::thread::Builder::new()
        .name("scratch-clear".into())
        .spawn(move || {
            drop(run);
            drop(watched);
        });
}

/// The sandbox to end when the space has run out: the one with the most in its scratch folder (`sizes`), when that is
/// worth it.
fn most(sizes: &[u64]) -> Option<usize> {
    let (n, size) = sizes.iter().enumerate().max_by_key(|(_, size)| **size)?;
    (*size >= WORTH_ENDING).then_some(n)
}

impl Engine {
    /// Where each sandbox's scratch folder is made: a folder of this run's own, made for the first one, and again when
    /// somebody deleted it.
    pub(super) fn scratch_root(&self) -> Result<PathBuf, String> {
        let mut root = lock(&self.scratches.root);
        if let Some(there) = root.as_ref().filter(|r| r.is_there()) {
            return Ok(there.dir().to_path_buf());
        }
        let made = fence::scratch::Root::make(&self.home).map_err(|e| {
            format!(
                "the folder for scratch files could not be made in {}: {e}",
                self.home.display()
            )
        })?;
        let dir = made.dir().to_path_buf();
        *root = Some(made);
        Ok(dir)
    }

    /// At a start: what earlier runs left (a kill, a power cut) goes, on a thread, so the page does not wait for it.
    /// Only what Workroom made and no running Workroom uses is deleted (`fence::scratch::clear_left`).
    pub(super) fn clear_old_scratch(&self) {
        let home = self.home.clone();
        let _ = std::thread::Builder::new()
            .name("scratch-old".into())
            .spawn(move || {
                for more in (0..CLEAR_TRIES).rev() {
                    let left = match fence::scratch::clear_left(&home) {
                        Ok(left) => left,
                        Err(e) => {
                            eprintln!("workroom: old scratch files in {} could not be looked for: {e}", home.display());
                            return;
                        }
                    };
                    // One in use may be this run's own, or of a run that is just ending; one that is not known for
                    // Workroom's may be one that another run is making at this moment.
                    if left.in_use == 0 && left.failed.is_empty() && left.not_ours.is_empty() {
                        return;
                    }
                    if more > 0 {
                        std::thread::sleep(CLEAR_AGAIN);
                        continue;
                    }
                    for (dir, e) in &left.failed {
                        eprintln!(
                            "workroom: the old scratch files in {} could not be deleted ({e}); the next start tries again",
                            dir.display()
                        );
                    }
                    for dir in &left.not_ours {
                        eprintln!(
                            "workroom: {} has a name like the folders Workroom makes for scratch files, but nothing in \
                             it says that Workroom made it. It is left as it is; if you do not need it, delete it \
                             yourself",
                            dir.display()
                        );
                    }
                }
            });
    }

    /// Watch the disk for the sandbox of `run` until what this gives is dropped. None where it has no scratch folder.
    pub(super) fn watch_scratch(
        &self,
        run: &fence::session::Run,
        agent: Option<Agent>,
    ) -> Option<Arc<Watched>> {
        let watched = Arc::new(Watched {
            dir: run.scratch_dir()?,
            agent,
            ended: OnceLock::new(),
            said_low: AtomicBool::new(false),
            still: AtomicBool::new(false),
            watch: self.scratches.watching.clone(),
        });
        let mut state = lock(&self.scratches.watching.state);
        state.all.push(Arc::downgrade(&watched));
        state.look_now = true;
        self.scratches.watching.changed.notify_all();
        if !state.thread {
            if let Some(me) = self.me.get().cloned() {
                let watching = self.scratches.watching.clone();
                state.thread = std::thread::Builder::new()
                    .name("scratch-watch".into())
                    .spawn(move || look_until_none(&me, &watching))
                    .is_ok();
            }
        }
        Some(watched)
    }

    /// One look at the disk, with `free` bytes free.
    fn look_at_scratch(
        &self,
        free: Option<u64>,
        all: &[Arc<Watched>],
        said: &mut Option<Instant>,
    ) -> Look {
        // Free space that cannot be read is not taken for none: nothing is ended on a guess.
        let Some(free) = free.filter(|n| *n < crate::doctor::LOW_SPACE) else {
            return Look::Room;
        };
        let full = free < health::FAIL_SPACE;
        let clearing = all
            .iter()
            .filter_map(|w| w.ended.get())
            .any(|(at, _)| at.elapsed() < CLEARED_IN);
        if full && clearing {
            return Look::Clearing;
        }
        if !full && said.is_some_and(|at| at.elapsed() < SAY_EVERY) {
            return Look::Room;
        }
        *said = Some(Instant::now());
        let running: Vec<&Arc<Watched>> = all.iter().filter(|w| w.ended().is_none()).collect();
        let sizes: Vec<u64> = running
            .iter()
            .map(|w| fence::scratch::bytes_in(&w.dir, MOST_ENTRIES))
            .collect();
        if full {
            let Some(n) = most(&sizes) else {
                return Look::InVain;
            };
            let words = format!(
                "the computer's disk was almost full ({} free), and its scratch files in /tmp and /var/tmp took {} of \
                 it. They are cleared",
                bytes_words(free),
                bytes_words(sizes[n])
            );
            let _ = running[n].ended.set((Instant::now(), words.clone()));
            if let Some(agent) = &running[n].agent {
                if (agent.end)() {
                    self.tell_failed(
                        agent.task_id,
                        agent.sid,
                        &format!(
                            "Workroom ended the agent program that was kept ready for your next message: {words}. The \
                             task's work is kept, and your next message starts the program again. Free some space on \
                             the disk."
                        ),
                    );
                }
            }
            return Look::Clearing;
        }
        for (watched, size) in running.iter().zip(&sizes) {
            let Some(agent) = watched.agent.as_ref().filter(|_| *size >= WORTH_SAYING) else {
                continue;
            };
            if !watched.said_low.swap(true, Ordering::SeqCst) {
                self.tell_failed(
                    agent.task_id,
                    agent.sid,
                    &format!(
                        "The computer's disk is getting full: {} free, and this agent's scratch files in /tmp and \
                         /var/tmp take {}. They go when it ends. Below {} free, Workroom stops the agent or command \
                         with the most scratch files. Free some space on the disk.",
                        bytes_words(free),
                        bytes_words(*size),
                        bytes_words(health::FAIL_SPACE)
                    ),
                );
            }
        }
        Look::Room
    }
}

/// The watching thread: it ends when no sandbox runs any more, and the next one starts another.
fn look_until_none(me: &Weak<Engine>, watching: &Watching) {
    let mut said = None;
    loop {
        let Some(engine) = me.upgrade() else { return };
        let all: Vec<Arc<Watched>> = {
            let mut state = lock(&watching.state);
            state.look_now = false;
            let all: Vec<_> = state.all.iter().filter_map(Weak::upgrade).collect();
            state.all.retain(|w| w.strong_count() > 0);
            if all.is_empty() {
                state.thread = false;
                return;
            }
            all
        };
        let free = free_now(&engine.home);
        let look = engine.look_at_scratch(free, &all, &mut said);
        let all_still = all.iter().all(|w| w.still.load(Ordering::SeqCst));
        // Neither the engine nor a sandbox's folder is kept from ending by the wait.
        drop((all, engine));
        let _ = watching.changed.wait_timeout_while(
            lock(&watching.state),
            wait_after(look, free, all_still),
            |state| !state.look_now,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_with_the_most_is_ended_and_none_that_would_give_little_back() {
        assert_eq!(most(&[]), None);
        assert_eq!(most(&[0, WORTH_ENDING - 1]), None);
        assert_eq!(most(&[WORTH_ENDING, 3 * WORTH_ENDING, 5]), Some(1));
    }

    #[test]
    fn the_disk_is_looked_at_closely_only_near_the_limits() {
        let room = |free: u64| wait_after(Look::Room, Some(free), false);
        assert_eq!(room(100 << 30), LOOK_FAR);
        assert_eq!(room(20 << 30), LOOK_FAR);
        assert!(room(crate::doctor::LOW_SPACE) < Duration::from_millis(250));
        assert_eq!(room(health::FAIL_SPACE + 1), LOOK_CLOSELY);
        // Whatever is free, a fast disk does not get past the lower limit before the next look (but for the shortest).
        for free in (1..200).map(|n| health::FAIL_SPACE + n * (512 << 20)) {
            let taken = (room(free).as_secs_f64() * DISK_TAKES as f64) as u64;
            assert!(taken <= free - health::FAIL_SPACE, "{free}");
        }
        // Full: longer after a look that found nothing to end, which had to measure everything.
        let full = Some(health::FAIL_SPACE / 2);
        assert_eq!(wait_after(Look::InVain, full, false), LOOK_IN_VAIN);
        assert_eq!(wait_after(Look::Clearing, full, false), LOOK_CLEARING);
        // Nothing writes in sandboxes that are held still, and nothing is known where the space cannot be read.
        assert_eq!(
            wait_after(Look::Room, Some(health::FAIL_SPACE + 1), true),
            LOOK_FAR
        );
        assert_eq!(wait_after(Look::Room, None, false), LOOK_FAR);
    }
}
