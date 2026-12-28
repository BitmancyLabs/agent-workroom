//! Room on the disk of Workroom's data, made from what Workroom can make again itself.
//!
//! What the runs of a task's tests build is kept, so that the next run builds only what changed: gigabytes for each
//! task that is open, also for one that nobody has touched for weeks. When less of the disk is free than is to stay
//! free ([`Engine::disk_floor`]), what was built for the tasks that have been still the longest goes first, one task
//! after another, and only until there is enough. What a task nobody has worked on for some days keeps goes in any case
//! ([`Engine::builds_days`]).
//!
//! **What goes by itself** is a closed list ([`Engine::kept_for_tasks`]): folders in Workroom's own data folder that only
//! Workroom's own runs for a task write, and that the next run makes again when they are not there:
//!
//! - `check-builds/aN`: what the test runs of task N's agent built (`ready.rs`), with its list of files;
//! - `quick-checks/tN`: what the project's quick check keeps to be quicker the next time (`quick_check.rs`);
//! - `check-copies/tN` and `wN`: the copy of the commit that the check, or a workflow's command, runs on (`check.rs`);
//! - `checks/aN`, `checks/cN` and `commands/tN`: the sandbox's folder of a run, left when Workroom ended in its middle.
//!   At a start, when no run goes on, all of these and `setups/` go, also those of a task at work
//!   ([`Engine::clear_cut_runs`]). So do the copies made ahead of a first run, `check-builds/aN.aheadK` (`ahead.rs`): one
//!   may be half made, and the turn it was for is over.
//!
//! Nobody's work is in any of them: a task's own copy of the project (`worktrees/`), an agent's sandbox (`sessions/`), what
//! was moved out of a copy and promised for a day (`set-aside/`), backups and the ready-made builds of projects are not on
//! the list. The one thing taken out of a task's own copy is what `worktree::made_again` says a known tool makes again
//! with no network, and only in two cases:
//!
//! - in the copy of a finished task that stays for a file in it that is in no commit ([`Engine::clear_finished_copies`]).
//!   Such a folder is known by what is at its top, so a file that somebody put deep inside it goes with it: it is moved
//!   out and kept for a day, and the person can put it back;
//! - where the person pressed for it ([`Engine::clear_builds`]): it is deleted at once, as the words beside the button say.
//!
//! **Never while it is used.** A task that is working, being checked, acting in its workflow or waiting in a line keeps all
//! of it. That is looked at again under the gate the task's turns start through, and the folder is moved aside under the
//! lock that says whether a run uses it; its files are deleted after, with no lock held. Neither a folder that is a
//! link nor one in a folder that is a link is touched, and no link inside is followed.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;

use worktree::made_again::Tree;

use super::*;
use crate::clock::minutes_waited;
use crate::copy_size::bytes_words;
use crate::disk::free_now;

/// The room looked after when the person set none: a twentieth of the disk, at least and at most this many GB, and never
/// more than a quarter of the disk. It is room for the next few builds, not a share of the disk to keep empty: a laptop's
/// disk is often nine tenths full for good, and its owner would lose every kept build and be told of it each day.
const LEAST_GB: u64 = 5;
const MOST_GB: u64 = 20;
/// How long a task must have been still before what it keeps goes for want of room: a person who reads its work often
/// has one more word for it. The less is free the shorter it is, down to the short one at half of the room
/// ([`still_secs`]).
const STILL_SECS: u64 = 3600;
const STILL_SHORT_SECS: u64 = 600;
/// How long from one look to the next while there is too little room.
const AGAIN_SECS: u64 = 60;
/// The longest wait before the next look for a finished task that was passed over: what goes on there can last for days.
const PASSED_SECS: u64 = 60 * 60;
/// How long what was found of the tasks that hold the most is told before it is looked for again.
const HOLDERS_SECS: u64 = 1800;
const DAY: i64 = 24 * 3600;
/// The most tasks named to the person, all of the organization they are told in, and the least one must hold to be worth it.
const NAMED: usize = 5;
const WORTH_NAMING: u64 = 10 << 20;

/// What the looks keep between them.
#[derive(Default)]
pub(super) struct Room {
    seen: Mutex<Seen>,
    /// A look is under way: one at a time.
    looking: AtomicBool,
    /// What a thread counts and deletes already ([`Engine::clear_cut_runs`]): the daily look passes over it.
    pub(super) going: Mutex<BTreeSet<PathBuf>>,
}

#[derive(Default)]
struct Seen {
    /// When the daily look was, and when the next one for want of room may be; 0 before the first.
    daily: i64,
    next: i64,
    /// A finished task's copy was passed over, as something of the task still went on: the daily look comes again after
    /// `wait` seconds, twice as long each time ([`PASSED_SECS`] at most).
    passed: bool,
    wait: u64,
    /// Which tasks held the most when there was still too little room, and when that was found.
    holders: Option<(i64, Vec<Holder>)>,
    /// When a new task of an organization was last told.
    told: HashMap<String, i64>,
}

/// An open task and what the person's press would clear there.
#[derive(Clone)]
struct Holder {
    task_id: i64,
    title: String,
    project_id: i64,
    bytes: u64,
}

/// Which of the engine's locks says whether a folder is in use.
#[derive(Clone, Copy, PartialEq, Eq)]
enum UsedBy {
    /// The agent's own test runs and quick checks (`check_line.rs`).
    Runs,
    /// The project's check (`checking`).
    Check,
    /// The task's workflow (`flowing`).
    Workflow,
}

/// A folder kept for a task's runs, and a file that says what is in it.
struct Kept {
    at: PathBuf,
    beside: Option<PathBuf>,
    by: UsedBy,
}

/// Why something goes, for the words and the record.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Why {
    Short,
    Old(i64),
    Ended,
}

impl Why {
    fn word(self) -> &'static str {
        match self {
            Why::Short => "short",
            Why::Old(_) => "old",
            Why::Ended => "ended",
        }
    }

    /// What the task's conversation says.
    fn told(self, bytes: u64) -> String {
        const THEN: &str =
            "The next run builds it again, so it takes longer. Nothing that you or an agent wrote was touched.";
        let size = bytes_words(bytes);
        match self {
            Why::Short => format!(
                "The disk was getting full, so Workroom removed what it had kept from this task's earlier test runs ({size}). {THEN}"
            ),
            Why::Old(days) => format!(
                "Nobody has worked on this task for {days} {}, so Workroom removed what it had kept from its earlier test runs ({size}). {THEN}",
                if days == 1 { "day" } else { "days" }
            ),
            Why::Ended => format!(
                "Workroom removed what earlier test runs of this task had left on the disk ({size}). Nothing that you or an agent wrote was touched."
            ),
        }
    }
}

/// A task as this looks at it. One that Workroom has no row for has ended.
struct Of {
    ended: bool,
    archived: bool,
    /// When something last happened in it.
    last: i64,
}

/// The room kept free when the person set none, from the size of the disk; none where that cannot be read.
fn own_floor(total: Option<u64>) -> u64 {
    const GB: u64 = 1 << 30;
    total.map_or(0, |t| {
        (t / 20).clamp(LEAST_GB * GB, MOST_GB * GB).min(t / 4)
    })
}

/// How long a task must have been still, with `free` bytes left of the `floor` that is to stay free.
fn still_secs(free: u64, floor: u64) -> u64 {
    let half = floor / 2;
    let above = u128::from(free.saturating_sub(half).min(half));
    let more = u128::from(STILL_SECS - STILL_SHORT_SECS) * above / u128::from(half.max(1));
    STILL_SHORT_SECS + more as u64
}

/// The number in a folder's name after its letter: 12 for `t12`.
fn number_in(name: &str, letter: char) -> Option<i64> {
    let digits = name.strip_prefix(letter)?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

/// How many bytes deleting the folder gives back: a file that has a name outside it too (a build shared with the
/// project's own copy, say) gives none. No link is followed.
fn frees(top: &Path) -> u64 {
    let (mut sum, mut shared) = (0, HashMap::<(u64, u64), u64>::new());
    let mut left = vec![top.to_path_buf()];
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                left.push(entry.path());
            } else if meta.nlink() < 2 {
                sum += meta.blocks() * 512;
            } else {
                let names = shared.entry((meta.dev(), meta.ino())).or_default();
                *names += 1;
                if *names == meta.nlink() {
                    sum += meta.blocks() * 512;
                }
            }
        }
    }
    sum
}

/// Is it a folder, and no link to one, in a folder that is no link either?
fn own_folder(at: &Path) -> bool {
    let folder = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    folder(at) && at.parent().is_some_and(folder)
}

/// Marks that a look is under way, and takes the mark away however that ends.
struct Looking(Arc<Engine>);

impl Drop for Looking {
    fn drop(&mut self) {
        self.0.disk_room.looking.store(false, Ordering::SeqCst);
    }
}

impl Engine {
    /// How many bytes of the disk are to stay free; 0 for none looked after.
    pub(super) fn disk_floor(&self) -> u64 {
        self.agents().machine_free_disk.map_or_else(
            || own_floor(crate::disk::disk_bytes(&self.home)),
            |gb| gb << 30,
        )
    }

    /// After how many days without anything in it a task's kept builds go; 0 for never.
    fn builds_days(&self) -> i64 {
        self.agents().machine_builds_days as i64
    }

    /// Is there less room than is to stay free? How much there is, and how much is to be.
    fn short_of_room(&self) -> Option<(u64, u64)> {
        self.short_with(free_now(&self.home)?)
    }

    fn short_with(&self, free: u64) -> Option<(u64, u64)> {
        let floor = self.disk_floor();
        (free < floor).then_some((free, floor))
    }

    /// At a start, before anything runs: the sandbox's folders of the runs that the end of Workroom cut off. Each holds a
    /// copy of the work with all that was built in it, and nothing reads it again: a run that is made again lays out its
    /// own. A task at work keeps what [`Engine::make_room`] would clear, and could keep these for days. Moved aside here,
    /// so that a new run finds the place free; deleted after, on a thread.
    pub(super) fn clear_cut_runs(self: &Arc<Self>) {
        let mut runs = Vec::new();
        for folder in ["checks", "commands", "setups", "check-builds"] {
            let dir = self.home.join(folder);
            for name in check::top_names(&dir) {
                let (at, name) = (dir.join(&name), name.to_string_lossy().into_owned());
                if folder == "check-builds" {
                    if !name.contains(ready::AHEAD) {
                        continue;
                    }
                    let _ = std::fs::remove_file(ready::list_of(&at));
                }
                if !own_folder(&at) {
                    continue;
                }
                if let Some(aside) = self.set_aside_to_delete(&at, &format!("cut-{name}")) {
                    runs.push((format!("{folder}/{name}"), aside));
                }
            }
        }
        if runs.is_empty() {
            return;
        }
        lock(&self.disk_room.going).extend(runs.iter().map(|(_, aside)| aside.clone()));
        let engine = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("cut-runs".into())
            .spawn(move || {
                let mut bytes = 0;
                for (_, aside) in &runs {
                    bytes += frees(aside);
                    tidy::delete_now(aside);
                    // What could not be deleted is the next daily look's.
                    lock(&engine.disk_room.going).remove(aside);
                }
                if bytes > 0 {
                    let runs: Vec<&String> = runs.iter().map(|(run, _)| run).collect();
                    engine.happened(
                        "workroom",
                        "builds.cleared",
                        "workroom",
                        json!({"bytes": bytes, "size": bytes_words(bytes), "why": "cut", "runs": runs}),
                    );
                }
            });
        if started.is_err() {
            lock(&self.disk_room.going).clear();
        }
    }

    /// Look whether what can be made again is to go: once a day and at the first look after a start, and every minute
    /// while the disk is short of room. The work is done on a thread of its own.
    pub(super) fn disk_room_tick(self: &Arc<Self>, now: i64) {
        let short = self.short_of_room().is_some();
        let daily = {
            let mut seen = lock(&self.disk_room.seen);
            let again = seen.passed && now - seen.daily >= minutes_waited(seen.wait) as i64;
            let daily = seen.daily == 0 || now - seen.daily >= DAY || again;
            if !(daily || short && now >= seen.next)
                || self.disk_room.looking.swap(true, Ordering::SeqCst)
            {
                return;
            }
            seen.next = now + minutes_waited(AGAIN_SECS) as i64;
            if daily {
                seen.wait = if again && seen.daily != 0 {
                    (seen.wait * 2).min(PASSED_SECS)
                } else {
                    AGAIN_SECS
                };
                seen.daily = now;
                seen.passed = false;
            }
            daily
        };
        let mark = Looking(Arc::clone(self));
        // One that cannot be started takes the mark with it: the next look tries again.
        let _ = std::thread::Builder::new()
            .name("disk-room".into())
            .spawn(move || mark.0.make_room(daily));
    }

    /// A finished task's copy stays for a file in it (`tidied`): the next look moves the build files beside it out, without
    /// waiting for its day. Asked once the task is marked as finished, as a look takes nothing from one that is not.
    pub(super) fn disk_room_soon(&self, tidied: &tidy::Tidied) {
        if tidied.kept.is_some() {
            lock(&self.disk_room.seen).daily = 0;
        }
    }

    /// One look. What ended tasks and cut-off runs left goes first, then what has been kept too long, then, while there is
    /// too little room, what the stillest tasks keep.
    fn make_room(&self, daily: bool) {
        self.make_room_on(daily, &|| free_now(&self.home));
    }

    /// The same on a disk of which `free_bytes` says how much is free.
    fn make_room_on(&self, daily: bool, free_bytes: &dyn Fn() -> Option<u64>) {
        let first = free_bytes().and_then(|free| self.short_with(free));
        let kept = self.kept_for_tasks();
        let tasks = self.tasks_kept_for(&kept);
        let now = now();
        let days = self.builds_days();
        let mut freed = 0;
        let mut left: Vec<(&i64, &Of)> = Vec::new();
        for (id, of) in &tasks {
            let old = days > 0 && now - of.last >= days * DAY;
            if of.ended || of.archived {
                freed += self.clear_kept(*id, &kept[id], 0, Why::Ended);
            } else if daily && old {
                freed += self.clear_kept(*id, &kept[id], days * DAY, Why::Old(days));
            } else {
                left.push((id, of));
            }
        }
        if daily {
            self.clear_finished_copies();
        }
        let Some((free, floor)) = first else {
            lock(&self.disk_room.seen).holders = None;
            return;
        };
        // Other programs write meanwhile, so both count: what is free now, and what was and came free since.
        let enough =
            |freed: u64| free_bytes().is_some_and(|n| n.max(free.saturating_add(freed)) >= floor);
        let still = minutes_waited(still_secs(free, floor)) as i64;
        left.sort_by_key(|(_, of)| of.last);
        for (id, _) in left {
            if enough(freed) || self.starts_no_turns() {
                break;
            }
            freed += self.clear_kept(*id, &kept[id], still, Why::Short);
        }
        if enough(freed) {
            lock(&self.disk_room.seen).holders = None;
            return;
        }
        let known = lock(&self.disk_room.seen)
            .holders
            .as_ref()
            .is_some_and(|(at, _)| now - at < minutes_waited(HOLDERS_SECS) as i64);
        if !known {
            let holders = self.find_holders();
            lock(&self.disk_room.seen).holders = Some((now, holders));
        }
    }

    /// What is kept for each task's runs, by the task: the closed list this file begins with.
    fn kept_for_tasks(&self) -> BTreeMap<i64, Vec<Kept>> {
        let below = |folder: &str| {
            let dir = self.home.join(folder);
            check::top_names(&dir)
                .into_iter()
                .filter_map(|n| n.into_string().ok())
                .map(|n| (dir.join(&n), n))
                .filter(|(at, _)| own_folder(at))
                .collect::<Vec<_>>()
        };
        let mut found: BTreeMap<i64, Vec<Kept>> = BTreeMap::new();
        let mut add = |task: i64, at: PathBuf, beside: Option<PathBuf>, by: UsedBy| {
            found.entry(task).or_default().push(Kept { at, beside, by });
        };
        for (at, name) in below("check-builds") {
            // A copy of the ready-made build that was cut off in its middle, too, and one that no run came for.
            let part = name.strip_suffix(".part");
            let whole = part.unwrap_or(&name);
            let whole = whole.split_once(ready::AHEAD).map_or(whole, |(a, _)| a);
            if let Some(task) = number_in(whole, 'a') {
                let list = part.is_none().then(|| ready::list_of(&at));
                add(task, at, list, UsedBy::Runs);
            }
        }
        for (at, name) in below("quick-checks") {
            if let Some(task) = number_in(&name, 't') {
                add(task, at, None, UsedBy::Runs);
            }
        }
        for (at, name) in below("check-copies") {
            let index = Some(at.with_file_name(format!("{name}.index")));
            if let Some(task) = number_in(&name, 't') {
                add(task, at, index, UsedBy::Check);
            } else if let Some(task) = number_in(&name, 'w') {
                add(task, at, index, UsedBy::Workflow);
            }
        }
        for (at, name) in below("commands") {
            if let Some(task) = number_in(&name, 't') {
                add(task, at, None, UsedBy::Workflow);
            }
        }
        for (at, name) in below("checks") {
            if let Some(task) = number_in(&name, 'a') {
                add(task, at, None, UsedBy::Runs);
            } else if let Some(check) = number_in(&name, 'c') {
                // Read after the folder was seen, so a check that has just begun has its row.
                let row = self.db(|c| {
                    db::one(
                        c,
                        "SELECT task_id, state FROM checks WHERE id = ?1",
                        params![check],
                    )
                });
                match row {
                    Ok(Some(r)) if r["state"] != "running" => {
                        add(r["task_id"].as_i64().unwrap_or(0), at, None, UsedBy::Check);
                    }
                    Ok(None) => add(0, at, None, UsedBy::Check),
                    _ => {}
                }
            }
        }
        found
    }

    fn tasks_kept_for(&self, kept: &BTreeMap<i64, Vec<Kept>>) -> BTreeMap<i64, Of> {
        kept.keys()
            .filter_map(|id| Some((*id, self.task_kept_for(*id)?)))
            .collect()
    }

    /// The task as this looks at it; nothing when it cannot be read, and then nothing of it goes.
    fn task_kept_for(&self, task_id: i64) -> Option<Of> {
        let row = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT t.state, t.archived_ts, MAX(t.created_ts, t.archived_ts, \
                       COALESCE((SELECT MAX(MAX(u.started_ts, u.ended_ts)) FROM turns u JOIN sessions s ON s.id = u.session_id \
                         WHERE s.task_id = t.id), 0), \
                       COALESCE((SELECT MAX(MAX(k.started_ts, k.ended_ts)) FROM checks k WHERE k.task_id = t.id), 0)) AS last \
                     FROM tasks t WHERE t.id = ?1",
                    params![task_id],
                )
            })
            .ok()?;
        Some(row.map_or(
            Of {
                ended: true,
                archived: false,
                last: 0,
            },
            |r| Of {
                ended: TaskState::is_closed(&r),
                archived: r["archived_ts"].as_i64().unwrap_or(0) > 0,
                last: r["last"].as_i64().unwrap_or(i64::MAX),
            },
        ))
    }

    /// Is nothing going on in the task, and nothing about to start by itself? The caller holds the gate its turns start
    /// through. A look that fails counts as something going on.
    fn nothing_goes_on(&self, task_id: i64) -> bool {
        let waits = self.db(|c| {
            db::one(
                c,
                "SELECT 1 AS n FROM resume_after_limit WHERE task_id = ?1 \
                 UNION SELECT 1 FROM tasks WHERE id = ?1 AND state = 'working'",
                params![task_id],
            )
        });
        // One after another: no two of these locks are held at once.
        let follows = lock(&self.following).contains_key(&task_id);
        let checked = lock(&self.checking).contains_key(&task_id) || self.quick_after_runs(task_id);
        let acts = lock(&self.flowing).contains(&task_id);
        matches!(self.running_session(task_id), Ok(None))
            && matches!(waits, Ok(None))
            && !(follows || checked || acts)
            && !self.in_line(task_id)
            && !self.bringing_back(task_id)
            && !self.check_line.busy(task_id)
    }

    /// Take away what is kept for a task's runs, if nothing goes on in it and nothing has for `still` seconds. Says how
    /// many bytes that gave back, and tells it in the record and in the task.
    fn clear_kept(&self, task_id: i64, kept: &[Kept], still: i64, why: Why) -> u64 {
        // Measured before the gate is taken: it is a walk through every file.
        let sizes: Vec<u64> = kept.iter().map(|k| frees(&k.at)).collect();
        let mut aside = Vec::new();
        let mut bytes = 0;
        {
            let _one_at_a_time = self.starting.of(task_id);
            // As it is now: a message may have come, or the task been opened again.
            let Some(of) = self.task_kept_for(task_id) else {
                return 0;
            };
            let may = match why {
                Why::Ended => of.ended || of.archived,
                Why::Short | Why::Old(_) => !of.ended && now() - of.last >= still,
            };
            if !may || !self.nothing_goes_on(task_id) {
                return 0;
            }
            for (k, size) in kept.iter().zip(sizes) {
                if let Some(at) = self.put_aside(task_id, k) {
                    aside.push(at);
                    bytes += size;
                }
            }
        }
        for at in aside {
            tidy::delete_now(&at);
        }
        if bytes > 0 {
            self.happened(
                "workroom",
                "builds.cleared",
                &subject(task_id),
                json!({"bytes": bytes, "size": bytes_words(bytes), "why": why.word()}),
            );
            if self.row("tasks", task_id).is_ok() {
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": why.told(bytes), "builds_cleared": bytes}),
                );
            }
        }
        bytes
    }

    /// Move one kept folder aside, under the lock that says whether a run uses it. Where it is now, or nothing when it is
    /// in use, is not there, or is a link.
    fn put_aside(&self, task_id: i64, kept: &Kept) -> Option<PathBuf> {
        let mv = || {
            if !own_folder(&kept.at) {
                return None;
            }
            let aside = self.set_aside_to_delete(&kept.at, &format!("t{task_id}-kept"))?;
            if let Some(list) = &kept.beside {
                let _ = std::fs::remove_file(list);
            }
            Some(aside)
        };
        match kept.by {
            UsedBy::Runs => self.check_line.unless_busy(task_id, mv).flatten(),
            UsedBy::Check => {
                let checking = lock(&self.checking);
                (!checking.contains_key(&task_id)).then(mv).flatten()
            }
            UsedBy::Workflow => {
                let flowing = lock(&self.flowing);
                (!flowing.contains(&task_id)).then(mv).flatten()
            }
        }
    }

    /// The copies of finished tasks that stay for a file that is in no commit (`tidy_merged`): that file stays where it is,
    /// and the build files beside it go. The task says where the folder is.
    fn clear_finished_copies(&self) {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT id, worktree FROM seen_tasks WHERE state IN ('merged', 'done') AND worktree != '' ORDER BY id",
                    [],
                )
            })
            .unwrap_or_default();
        for r in rows {
            let (Some(task_id), Some(wt)) = (r["id"].as_i64(), r["worktree"].as_str()) else {
                continue;
            };
            // Only one in Workroom's own folder, and no link.
            let wt = Path::new(wt);
            if wt.parent() != Some(&self.home.join("worktrees")) || !own_folder(wt) {
                continue;
            }
            let held = self.starting.of(task_id);
            let finished = self
                .row("tasks", task_id)
                .is_ok_and(|t| t["state"] == TaskState::Merged || t["state"] == TaskState::Done);
            if !finished || worktree::merge_head(wt).is_some() {
                continue;
            }
            // What the person put back stays.
            let wanted = self.db(|c| {
                db::one(
                    c,
                    "SELECT 1 AS n FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%\"put_back\"%' LIMIT 1",
                    params![task_id],
                )
            });
            if !matches!(wanted, Ok(None)) {
                continue;
            }
            if !self.nothing_goes_on(task_id) {
                lock(&self.disk_room.seen).passed = true;
                continue;
            }
            let mut start = self.starting.start(task_id, held);
            let moved: Vec<(String, String, u64)> = start.apart(|| {
                self.made_again_in(task_id, wt)
                    .into_iter()
                    .filter_map(|rel| {
                        let size = frees(&wt.join(&rel));
                        let id = self.keep_a_day(task_id, wt, &rel, true).ok()?;
                        Some((id, rel, size))
                    })
                    .collect()
            });
            drop(start);
            if moved.is_empty() {
                continue;
            }
            let bytes: u64 = moved.iter().map(|m| m.2).sum();
            let size = bytes_words(bytes);
            let paths: Vec<&String> = moved.iter().map(|m| &m.1).collect();
            self.happened(
                "workroom",
                "work.cleared",
                &subject(task_id),
                json!({"paths": paths, "bytes": bytes, "kept": paths}),
            );
            let items: Vec<Value> = moved
                .iter()
                .map(|(id, rel, size)| {
                    json!({"id": id, "path": rel, "shown": format!("{rel}/"), "size": bytes_words(*size)})
                })
                .collect();
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!(
                    "This task is finished, and its copy of your project stays because of files in it that were never saved with \
                     the work. Workroom moved only the build files out of it ({size}). They are kept for one day and can be put \
                     back; after that they are deleted. The copy is in {}.",
                    wt.display()
                ), "cleared": paths, "set_aside": items}),
            );
        }
    }

    /// Delete from a task's own copy what a known tool makes again with no network (`worktree::made_again`), and nothing
    /// else. Which folders went, and how many bytes that gave back.
    fn clear_made_again(&self, task_id: i64, wt: &Path) -> (Vec<String>, u64) {
        let (mut paths, mut bytes) = (Vec::new(), 0);
        for rel in self.made_again_in(task_id, wt) {
            let size = frees(&wt.join(&rel));
            if big_copy::delete(wt, &rel).is_ok() {
                bytes += size;
                paths.push(rel);
            }
        }
        (paths, bytes)
    }

    /// The caches and whole build folders in a task's copy, as `big_copy.rs` finds them; a cache inside a build folder that
    /// goes too is not named twice.
    fn made_again_in(&self, task_id: i64, wt: &Path) -> BTreeSet<String> {
        let Ok(task) = self.row("tasks", task_id) else {
            return BTreeSet::new();
        };
        let kept = self.kept_out_by_workroom(&task);
        let tree = Tree {
            worktree: wt,
            copy: None,
        };
        let folders = tree.build_folders(&kept).unwrap_or_default();
        let caches = tree.caches(&kept).unwrap_or_default();
        let inside = |c: &String| folders.iter().any(|f| Path::new(c).starts_with(f));
        let caches: Vec<String> = caches.into_iter().filter(|c| !inside(c)).collect();
        folders.into_iter().chain(caches).collect()
    }

    /// The open tasks at rest that hold much of what the person's press would clear, the biggest first, of every
    /// organization: which of them a task is told of is found as it is told ([`Engine::say_short`]).
    fn find_holders(&self) -> Vec<Holder> {
        let kept = self.kept_for_tasks();
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT id, title, project_id, worktree FROM seen_tasks WHERE state IN ('new', 'idle', 'merged', 'done') ORDER BY id",
                    [],
                )
            })
            .unwrap_or_default();
        let mut found: Vec<Holder> = rows
            .iter()
            .filter_map(|r| {
                let task_id = r["id"].as_i64()?;
                if !self.nothing_goes_on(task_id) {
                    return None;
                }
                let wt = PathBuf::from(r["worktree"].as_str().unwrap_or(""));
                let of_runs = kept.get(&task_id).into_iter().flatten();
                let mut bytes: u64 = of_runs.map(|k| frees(&k.at)).sum();
                if own_folder(&wt) {
                    let made = self.made_again_in(task_id, &wt);
                    bytes += made.iter().map(|rel| frees(&wt.join(rel))).sum::<u64>();
                }
                (bytes >= WORTH_NAMING).then(|| Holder {
                    task_id,
                    title: r["title"].as_str().unwrap_or("").to_string(),
                    project_id: r["project_id"].as_i64().unwrap_or(0),
                    bytes,
                })
            })
            .collect();
        found.sort_by_key(|h| std::cmp::Reverse(h.bytes));
        found
    }

    /// Before a new task's first turn: when there is too little room still, after Workroom cleared what it may by itself,
    /// its conversation says how much is free and which tasks of its organization hold the most, each with a button. Once
    /// a day in each organization, or at every start when less than half of the room is free. Where only the tasks of other
    /// organizations hold something, nothing is said before that: nothing here would help. The task starts all the same.
    pub(super) fn say_short_of_room(&self, task_id: i64, sid: i64) {
        let Some((free, floor)) = self.short_of_room() else {
            return;
        };
        // Where each task is now: a project that went to another organization took its tasks along.
        match self.placed() {
            Ok(at) => self.say_short(task_id, sid, (free, floor), |id| at.of_task(id)),
            Err(e) => eprintln!(
                "workroom: task {task_id} is not told that the disk is short of room: {}",
                e.text
            ),
        }
    }

    /// The same, with `free` bytes left of the `floor` that is to stay free, and `at`: the organization a task is in now.
    fn say_short<'a>(
        &self,
        task_id: i64,
        sid: i64,
        (free, floor): (u64, u64),
        at: impl Fn(i64) -> Option<&'a str>,
    ) {
        let Some(org) = at(task_id) else {
            return;
        };
        let (holders, elsewhere) = {
            let mut seen = lock(&self.disk_room.seen);
            let Some((_, holders)) = seen.holders.clone() else {
                return;
            };
            let any = !holders.is_empty();
            let mut here: Vec<Holder> = holders
                .into_iter()
                .filter(|h| at(h.task_id) == Some(org))
                .collect();
            here.truncate(NAMED);
            let elsewhere = any && here.is_empty();
            let told = seen.told.get(org).copied().unwrap_or(0);
            if free >= floor / 2 && (elsewhere || now() - told < DAY) {
                return;
            }
            // Told only that another organization holds something, this one is still told once it holds something itself.
            if !elsewhere {
                seen.told.insert(org.to_string(), now());
            }
            (here, elsewhere)
        };
        // The project of a task that is named is said where it is another one than this task's.
        let own = self.task(task_id).map_or(0, |t| t.project_id);
        let project = |id: i64| match self.project(id) {
            Ok(p) if id != own && !p.is_chats() => p.name,
            _ => String::new(),
        };
        let what = if elsewhere {
            "No task at rest in this organization holds much that Workroom could make again; tasks of another organization \
             on this computer do. Switch to it and finish or discard tasks you are done with there, or make room elsewhere on \
             this computer."
        } else if holders.is_empty() {
            "Workroom has nothing left there that it could make again. Finish or discard tasks you are done with, or make \
             room elsewhere on this computer."
        } else {
            "These tasks hold the most files that were only built from your work. A button deletes a task's build folders \
             with all that is in them. The next run in that task makes them again, and takes longer."
        };
        self.emit(
            task_id,
            sid,
            "note",
            json!({
                "text": format!(
                    "The disk is nearly full: {} are free, and Workroom tries to keep {} free. When it is full, no agent can \
                     work. {what}",
                    bytes_words(free),
                    bytes_words(floor)
                ),
                "disk_short": holders
                    .iter()
                    .map(|h| {
                        json!({"task": h.task_id, "title": h.title, "project": project(h.project_id),
                            "size": bytes_words(h.bytes)})
                    })
                    .collect::<Vec<_>>(),
            }),
        );
    }

    /// `POST /api/tasks/ID/clear-builds`: at the person's press, all that a run in the task makes again goes: what is kept
    /// for its test runs, and the build folders in its own copy of the project.
    pub fn clear_builds(&self, task_id: i64) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let kept = self.kept_for_tasks().remove(&task_id).unwrap_or_default();
        let sizes: Vec<u64> = kept.iter().map(|k| frees(&k.at)).collect();
        let held = self.starting.of(task_id);
        if !self.nothing_goes_on(task_id) {
            return Err(no(
                409,
                "this task is at work or waits in line: its build files are needed. Try again when it is at rest",
            ));
        }
        let mut start = self.starting.start(task_id, held);
        let (paths, bytes) = start.apart(|| {
            let mut bytes = 0;
            for (k, size) in kept.iter().zip(sizes) {
                if let Some(at) = self.put_aside(task_id, k) {
                    tidy::delete_now(&at);
                    bytes += size;
                }
            }
            let wt = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
            if !own_folder(&wt) || worktree::merge_head(&wt).is_some() {
                return (Vec::new(), bytes);
            }
            // A sandbox kept ready holds a copy of them, which would come back with the next turn's work.
            self.drop_task_lives(task_id);
            let (paths, more) = self.clear_made_again(task_id, &wt);
            (paths, bytes + more)
        });
        drop(start);
        let size = bytes_words(bytes);
        if bytes > 0 {
            self.happened(
                "person",
                "builds.cleared",
                &subject(task_id),
                json!({"bytes": bytes, "size": size, "why": "asked", "paths": paths}),
            );
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!(
                    "You removed this task's build files ({size}). The next run makes them again, so it takes longer."
                ), "builds_cleared": bytes}),
            );
        }
        // Who holds the most is another question now.
        if let Some((_, holders)) = &mut lock(&self.disk_room.seen).holders {
            holders.retain(|h| h.task_id != task_id);
        }
        Ok(json!({"ok": true, "bytes": bytes, "size": size}))
    }
}

#[cfg(test)]
mod tests;
