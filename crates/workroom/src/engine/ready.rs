//! A project's ready-made build: what the project's own build command makes from the newest commit of its base branch,
//! kept so that a new task's first test run (`run_check`, the quick check) starts from it and builds only what the task
//! changed, instead of everything from nothing.
//!
//! Workroom knows nothing of what is built. The person gives one command (`projects.ready_build`); what it leaves in
//! folders at the top of the work that the project's ignore rules leave out is the build, as it is for an agent's run
//! ([`super::check`], `built_out`). With no command nothing here does anything.
//!
//! **Where it comes from.** Only from here: the files of a commit of the base branch, in the check's sandbox, by the
//! person's command. It is never taken from a folder that an agent's run wrote into, or one task could hand its build to
//! the next. It may start from the ready-made build before it, which came from here too.
//!
//! **Who gets it.** A task's first run gets a copy, files of its own (with cloned blocks where the file system can), so
//! nothing a task writes reaches the kept build or another task. The sandbox is not shown the kept one. The project's
//! check never uses any of it.
//!
//! **Where the rest is.** This file makes a build, hands it out and throws it away. What a build's files were is in
//! `ready/files.rs`, whether it still fits and what times a run's files get in `ready/settle.rs`, and what one run is given
//! and leaves in `ready/kept.rs`.
//!
//! **When.** When the base branch has moved (or the command has), one at a time for all projects, at the lowest priority
//! and in the line of heavy commands behind every other (`check_line.rs`), until it has waited for some minutes, and not
//! while this project's command after Finish runs (for 30 minutes at most). A new one takes the place of the one before
//! once it is whole; one that failed or was cut off changes nothing. In `check-builds`: `sP` for project P, `sP.new`
//! while it is made, `aN` for task N's copy. A task keeps at most one, as it did before, and it goes with the task.
//!
//! **An older one fits, a newer one often does not.** A task can always start from the build of the commit it began from,
//! or of one before it, unless a file went between them. But nearly every change adds a file, and a build made after that
//! saw one that the task does not have. So before a build is replaced, each task at work that could use it and not the
//! next is given it ([`Engine::left_behind`]). What Cargo built is of use all the same (`cargos.rs`).
//!
//! **Before it is needed.** Copying takes as long as much of what it saves, and an agent reads before it runs anything. So
//! where a task is likely to make a run, its copy is made while its agent works, at the lowest priority (`ahead.rs`,
//! [`Engine::copy_ahead`]), as `aN.aheadK` with its list beside it once it is whole. The task's first run takes it over, and
//! only then, with the files as they are, is it asked whether it can be used. A turn that ends without a run leaves none.

mod files;
mod kept;
mod settle;

use std::collections::HashSet as Set;
use std::os::unix::fs::MetadataExt;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Weak;
use std::time::Instant;

use super::ahead::{self, Copier, Copying, Start};
use super::cargos;
use super::check::tail;
use super::*;
pub(super) use files::list_of;
use files::{hash_of, link_hash, Files, ANOTHER, REWRITTEN};
pub(super) use kept::Kept;
use kept::{built_itself, Fit};
use settle::is_makefile;

/// The longest a build made ahead may take where a check has no end (`machine.command_minutes` is 0): nobody watches one,
/// and the builds of the other projects wait for it.
const WITH_NO_END: Duration = Duration::from_secs(6 * 60 * 60);
/// The longest command taken, as a check's.
const MAX_COMMAND: usize = 2000;
/// How much of the end of a failed build's output is kept to show.
const SAID: usize = 4000;
/// How long a running command after Finish may hold its project's ready-made build back, in seconds, counted from when
/// that run began (`started` in its `about.json`). After that the build is made beside it, so a command that hangs or
/// runs for hours cannot keep the build back for good.
const AFTER_FINISH_HOLDS: i64 = 30 * 60;
/// A build that starts from the one before leaves what nothing uses any more. Once it takes this many times what the
/// last one made from nothing took, the next is made from nothing.
const GROWN: f64 = 1.5;
/// For how long after a turn has ended its task still counts as at work, in seconds ([`Engine::left_behind`]).
const STILL_AT_WORK: i64 = 3600;
/// How long a run waits for its copy before that is said, and the call that asked for it comes back.
const SAID_AFTER: Duration = Duration::from_secs(2);
/// How many of a task's turns may end without a test run and still have the next one's copy made ahead.
const TURNS_WITHOUT: i64 = 2;
/// How many of a project's last tasks say whether its agents run tests, how few of them say nothing yet, and which part
/// of them must have made a run: one in so many.
const TASKS_ASKED: i64 = 10;
const TOO_FEW: usize = 3;
const ONE_IN: usize = 3;
/// In the name of a copy that is made before a task's first run, after the task's own folder and before a number.
pub(super) const AHEAD: &str = ".ahead";
/// In `sP`: the build itself, beside [`ABOUT`]. Its list of files is beside it too ([`list_of`]).
const BUILD: &str = "build";
/// In `sP`: what is in the build, with a hash of each file ([`ahead::contents`]).
const CONTENTS: &str = "contents";
/// In `sP`, written last: what it was made from and how big it is.
const ABOUT: &str = "about.json";
/// In [`ABOUT`]: it was made in place of a damaged one of the same commit. In a project's `ready_said`: that commit, until
/// the one in its place is made.
const IN_PLACE: &str = "in_place_of_damaged";
const DAMAGED: &str = "damaged";
/// Why no copy is made, or goes on, where the disk is short.
pub(super) const NO_ROOM: &str = "the disk has too little room for it";
/// Why none is made for a run with no sandbox: no place is the same in two of those, so the build is of no use there.
const OPEN: &str = "when this run was asked for it was to have no sandbox";
/// How long after a build failed that was to take a damaged one's place it is made again from the same commit, in seconds.
/// Until then the project has none, unlike after any other that failed, where the one before stays. It may fail each
/// time, so each pause is twice the one before, up to [`AGAIN_AT_MOST`].
const AGAIN_AFTER: i64 = 3600;
const AGAIN_AT_MOST: i64 = 24 * 3600;
/// In a project's `ready_said`, of such a one that failed: the pause until the next, in seconds. The page reads it.
const AGAIN_IN: &str = "again_in";

/// Where a copy that is to become `keep` is made: beside it.
fn part_of(keep: &Path) -> PathBuf {
    let mut name = keep.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    keep.with_file_name(name)
}

/// The bytes a folder takes, a file with several names once.
fn bytes_of(top: &Path) -> u64 {
    let (mut sum, mut once, mut left) = (0, Set::new(), vec![top.to_path_buf()]);
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                left.push(entry.path());
            } else if meta.nlink() < 2 || once.insert((meta.dev(), meta.ino())) {
                sum += meta.blocks() * 512;
            }
        }
    }
    sum
}

/// Copy the kept build in `from` to `to`, which is not there, as it was made: times, links and files of several names. The
/// files are new ones: a write to one side is not seen on the other. What a copy that fails leaves is removed.
fn copy_whole(from: &Path, to: &Path) -> Result<(), String> {
    let copied = fence::sys::open_dir_readable(from)
        .map_err(|e| e.to_string())
        .and_then(|top| Copier::new(top, to, contents_of(from)?))
        .and_then(|mut copier| copier.whole());
    if copied.is_err() {
        check::remove_tree(to);
    }
    copied
}

/// What is to be in the kept build `build` (`sP/build`), as it was noted beside it when it was made. None for one from
/// before Workroom noted that; an error where the note is gone or cannot be read, and then the build is not to be used.
fn contents_of(build: &Path) -> Result<Option<ahead::Contents>, String> {
    let kept = build.parent().unwrap_or(build);
    if about(kept).is_some_and(|a| a["noted"] != json!(true)) {
        return Ok(None);
    }
    std::fs::read(kept.join(CONTENTS))
        .ok()
        .and_then(|text| ahead::read_contents(&text))
        .map(Some)
        .ok_or_else(|| "the note of what is in it cannot be read".into())
}

/// The command of a project that makes its ready-made build, when it has one and its agents run anything that would use
/// it: they have no `run_check` in a project with neither a check nor a quick one.
pub(super) fn command_of(project: &Value) -> Option<&str> {
    let word = |key: &str| project[key].as_str().unwrap_or("").trim();
    let c = word("ready_build");
    let used = !word("check_command").is_empty() || !word("quick_check").is_empty();
    (!c.is_empty() && used).then_some(c)
}

/// What the person set that decides what the command makes: another of these, and it is made anew.
fn made_by(project: &Value) -> String {
    let word = |key: &str| project[key].as_str().unwrap_or("").trim().to_string();
    [
        word("ready_build"),
        word("check_prepare"),
        word("check_needs"),
    ]
    .join("\n")
}

/// The pause after one that failed in a damaged one's place, by what was said before it: the first, or twice the last
/// that the same command (`made_by`) had.
fn pause_after(before: &Value, made_by: &str) -> i64 {
    let last = before[AGAIN_IN]
        .as_i64()
        .filter(|_| before["made_by"].as_str() == Some(made_by));
    let first = || crate::test_hooks::number(test_hook!("WORKROOM_TEST_READY_AGAIN_SECS"));
    last.map_or_else(
        || first().unwrap_or(AGAIN_AFTER),
        |s| s.saturating_mul(2).min(AGAIN_AT_MOST),
    )
}

/// The command at the lowest priority the machine has. On its own first line, so that the numbers of the lines a shell
/// names stay the command's.
fn at_low_priority(command: &str) -> String {
    format!(
        "renice -n 19 -p $$ >/dev/null 2>&1 || :; ionice -c 3 -p $$ >/dev/null 2>&1 || :; {command}"
    )
}

/// What stands here for [`verdict::MAY_FAIL`]: every part of this command has always counted.
const MAY_FAIL: &str = ". If this part may fail, say so in the command with `|| true` after it";

/// Marks that a ready-made build is being made, and takes the mark away however that ends.
struct Making(Arc<Engine>);

impl Drop for Making {
    fn drop(&mut self) {
        self.0.making_ready.store(false, Ordering::SeqCst);
    }
}

impl Engine {
    /// The command a request sets, checked before anything is changed; none when it says nothing of it.
    pub(super) fn ready_build_sent(body: &Value) -> R<Option<String>> {
        match &body["ready"] {
            Value::Null => Ok(None),
            Value::String(t) if t.trim().len() <= MAX_COMMAND && !t.contains('\0') => {
                Ok(Some(t.trim().to_string()))
            }
            _ => Err(no(
                400,
                format!("a build made ready is one shell command of at most {MAX_COMMAND} bytes"),
            )),
        }
    }

    /// Set or clear a project's build command, when that changes it. The next look (`ready_tick`) does the rest.
    pub(super) fn set_ready_build(&self, project: &Value, command: &str) -> R<()> {
        if project["ready_build"].as_str().unwrap_or("") == command {
            return Ok(());
        }
        let id = project["id"].as_i64().unwrap_or(0);
        self.save_project_setting(
            id,
            &project_folder::set("ready_build = ?1, ready_said = ''", 2),
            params![command, id],
            "project.ready_build",
            json!({"project": id, "command": command}),
        )
        .map(|_| ())
    }

    fn builds(&self) -> PathBuf {
        self.home.join("check-builds")
    }

    /// The folder of a project's ready-made build.
    fn ready_dir(&self, project_id: i64) -> PathBuf {
        self.builds().join(format!("s{project_id}"))
    }

    /// The build a task's runs keep. Its first run is to start from a copy of the project's ready-made build, where there
    /// is one and the disk has room for it. `no_copy`: why it has none, as [`Engine::copy_for_run`] said.
    pub(super) fn kept_for_runs(
        &self,
        task_id: i64,
        project: &Value,
        no_copy: Option<&str>,
    ) -> Kept {
        let keep = self.builds().join(format!("a{task_id}"));
        let mut ready = None;
        // An empty one is left of a first run that was cut off before it had its copy.
        let _ = std::fs::remove_dir(&keep);
        let first = std::fs::symlink_metadata(&keep).is_err();
        let (mut ahead, mut why) = (None, None);
        if first {
            match self.ahead_for_run(task_id) {
                Ok(copy) => {
                    ready = Some(copy.folder.clone());
                    ahead = Some(copy);
                }
                Err(e) => {
                    ready = self.ready_for(task_id, project);
                    why = Some(no_copy.unwrap_or(e).to_string());
                }
            }
        }
        // The first second of the first turn still counts as before it: the work was often laid out in that second, and no
        // agent changes a file, builds, and puts it back in one.
        let began: i64 = self
            .db(|c| {
                c.query_row(
                    "SELECT COALESCE(MIN(t.started_ts), 0) FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE s.task_id = ?1",
                    [task_id],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())
            })
            .unwrap_or(0);
        let mut kept = Kept::at(keep, Some((began + 1, 0)));
        kept.task = Some(task_id);
        kept.tell = self.me.get().cloned();
        kept.first = first;
        if first {
            // A list that is there without a build is left from a removal that was cut off, or belongs to one that is being
            // given right now: `settle_kept` looks, once nothing is given any more.
            kept.files = Some(match ready {
                Some(_) => Files::default(),
                None => Files::unknown(None),
            });
            kept.ready = ready;
            kept.ahead = ahead;
            kept.no_copy = why;
        }
        kept
    }

    /// The ready-made build that a task's first run starts from.
    fn ready_for(&self, task_id: i64, project: &Value) -> Option<PathBuf> {
        command_of(project)?;
        let ready = self.ready_dir(project["id"].as_i64()?);
        let bytes = about(&ready)?["bytes"].as_u64().unwrap_or(0);
        if crate::disk::disk_short(&self.home, bytes) {
            self.tell(
                task_id,
                0,
                &format!(
                    "The disk has too little room for a copy of the project's ready-made build ({}), so this test run \
                     does not start from it and builds what it needs itself.",
                    crate::copy_size::bytes_words(bytes)
                ),
            );
            return None;
        }
        Some(ready.join(BUILD))
    }

    /// Before a run: give the files of `work`, copied from `copy`, their times, and for
    /// a task's first run copy the ready-made build, once it is sure that it can be used. That may take a while: the call
    /// that asked for the run stays open until the work is copied, so this comes after that. What cannot be used is not
    /// there, and the run builds from nothing.
    pub(super) fn settle_kept(&self, kept: &mut Kept, work: &Path, copy: &Path, repo: &Path) {
        let mut first = kept.ready.take();
        // The task's own copy, which is there since before this run had its place ([`Engine::copy_for_run`]).
        let own = kept.ahead.take();
        // From here on the task is given none: its folder is there. One that is being given right now is waited for. With a
        // copy of its own a task has no part in that.
        drop((kept.first && own.is_none()).then(|| lock(&self.ready)));
        if kept.first {
            // The task may have been given one since this run was asked for ([`Engine::give_ready`]). A run that was not to
            // start from one has its work at another place, so it cannot use it.
            let given = Some(!check::top_names(&kept.folder).is_empty() && kept.same_place())
                .filter(|there| *there)
                .and_then(|_| Kept::at(kept.folder.clone(), kept.touched).files)
                .filter(|files| !files.apart);
            if given.is_some() {
                first = None;
                kept.files = given;
            } else {
                kept.empty();
                let _ = std::fs::remove_file(list_of(&kept.folder));
            }
        }
        if let Some(build) = &first {
            kept.files = Some(files_for_a_copy(build).unwrap_or_default());
        }
        let from = first.clone().unwrap_or_else(|| kept.folder.clone());
        let ignored = if kept.of_a_commit() {
            // A commit's files are all its own.
            Ok(Vec::new())
        } else if kept.all_ignored(&from, |name| worktree::ignores_in(repo, work, name)) {
            worktree::ignored_in(repo, work)
        } else {
            Err("the task keeps what was built among its own files".into())
        };
        let was_ready = kept.files.as_ref().is_some_and(|f| f.ready);
        let fit = kept.settle((work, copy), &from, ignored);
        let keep_only_cargos =
            |kept: &Kept, stays| cargos::keep_only(&kept.folder, fence::bwrap::SANDBOX_WORK, stays);
        let said = match (first, fit) {
            (None, Fit::Whole) => return,
            // It goes on from what is there, as Cargo does in any folder: nothing that the person has to know.
            (None, Fit::OnlyCargos(_, stays)) => {
                if keep_only_cargos(kept, stays).is_err() {
                    kept.start_anew();
                }
                return;
            }
            (Some(build), fit @ (Fit::Whole | Fit::OnlyCargos(..))) => {
                let mut only = String::new();
                // This run has a place on the machine: nothing is copied any more, which could take minutes.
                let mut copied = match &own {
                    Some(_) => Self::move_build(&build, &kept.folder),
                    None => Err(clip(kept.no_copy.as_deref().unwrap_or("none was made"), 300)),
                };
                if let Fit::OnlyCargos(why, stays) = &fit {
                    only = format!(" Only what Cargo built in it is used: {}.", clip(why, 300));
                    copied = copied.and_then(|()| keep_only_cargos(kept, *stays));
                }
                match copied {
                    Ok(()) => {
                        kept.write_begun();
                        let how = own.as_ref().map_or(String::new(), |copy| {
                            let waited = copy.waited_secs();
                            match copy.early {
                                true if waited < 0.5 => "copied while the agent worked".to_string(),
                                true => format!(
                                    "copied while the agent worked; this run waited {waited:.0} s for the rest"
                                ),
                                false => format!("copied in {waited:.0} s"),
                            }
                        });
                        format!(
                            "This task's test runs start from a copy of the project's ready-made build ({}, {how}).{only}",
                            crate::copy_size::bytes_words(bytes_of(&kept.folder)),
                        )
                    }
                    Err(why) => {
                        kept.start_anew();
                        format!(
                            "The project's ready-made build could not be copied ({why}), so this test run does not \
                             start from it and builds what it needs itself."
                        )
                    }
                }
            }
            // Not always the task's first run: one after which nothing was kept is followed by another that asks. Nor does
            // it always build everything: the agent may have built some of it in its own copy.
            (Some(_), Fit::Not(why)) => format!(
                "The project's ready-made build does not fit this task, so this test run does not start from it and \
                 builds what it needs itself: {}.",
                clip(&why, 300)
            ),
            (None, Fit::Not(why)) if was_ready => format!(
                "The build kept for this task's test runs does not fit its files as they are now, so this test run does \
                 not start from it and builds what it needs again: {}.",
                clip(&why, 300)
            ),
            (None, Fit::Not(_)) => return,
        };
        if let Some(task_id) = kept.task {
            // What is left of the copy: all of it where it could not be used.
            if let Some(copy) = &own {
                self.drop_this(task_id, copy);
            }
            self.tell(task_id, 0, &said);
        }
    }

    /// A task's agent begins to work: where the task has made no test run yet and is likely to make one, its copy of the
    /// ready-made build is made meanwhile, at the lowest priority. `floor`: how many bytes of the disk Workroom wants to keep free.
    /// The caller sees to it that the turn's end comes after this ([`Engine::drop_unused_ahead`]).
    pub(super) fn copy_ahead(&self, ctx: &TurnCtx, floor: u64) {
        let (task_id, turn_id, head) = (ctx.task_id, ctx.turn_id, ctx.head.clone());
        let project = self.checked_project(task_id);
        let keeps = !ctx.access.keeps_nothing();
        let Some(project) = project.filter(|p| keeps && command_of(p).is_some()) else {
            return;
        };
        let Some(engine) = self.me.get().and_then(Weak::upgrade) else {
            return;
        };
        let Some(copy) = self.new_copy(task_id, true) else {
            return;
        };
        let (then, own) = (Arc::clone(&engine), Arc::clone(&copy));
        copy.go(
            move |copy| engine.begin_ahead(copy, (task_id, turn_id), &project, &head, floor),
            move |whole| {
                if !whole {
                    then.no_copy_of_it(task_id, &own);
                }
            },
        );
    }

    /// The copy `copy` of a task did not become whole: what is there of it goes, and where the ready-made build is to
    /// blame, that does too. Never another copy, which a run may have begun meanwhile.
    fn no_copy_of_it(&self, task_id: i64, copy: &Arc<Copying>) {
        self.forget_damaged(task_id, copy);
        self.drop_this(task_id, copy);
    }

    /// A copy for the task, not begun yet; none when it has one, or keeps a build of its own runs. None ahead (`early`)
    /// either while a run of the task goes or waits, which can outlast its turn: what the task keeps is in that run's
    /// sandbox then, and its folder here is empty. Asked before the folder is looked at: a run has put it back once it is over.
    fn new_copy(&self, task_id: i64, early: bool) -> Option<Arc<Copying>> {
        let mut ahead = lock(&self.ahead);
        if (early && self.check_line.busy(task_id))
            || ahead.contains_key(&task_id)
            || self.keeps_a_build(task_id)
        {
            return None;
        }
        // Never a name that was used: what is left of one before may still be on its way out.
        static NUMBERS: AtomicI64 = AtomicI64::new(1);
        let n = NUMBERS.fetch_add(1, Ordering::SeqCst);
        let folder = self.builds().join(format!("a{task_id}{AHEAD}{n}"));
        let list = list_of(&folder);
        let copy = Arc::new(Copying::new(folder, list, early));
        ahead.insert(task_id, Arc::clone(&copy));
        Some(copy)
    }

    /// Whether a task gets a copy ahead, and what of. Asked on the copy's own thread. An error says why not: nobody is told,
    /// since its first run looks again, and says what is to be said.
    fn begin_ahead(
        &self,
        copy: &Copying,
        (task_id, turn_id): (i64, i64),
        project: &Value,
        head: &str,
        floor: u64,
    ) -> Result<Start, String> {
        // Asked here, on a thread that acts for nobody, as the run asks it.
        if self.with_no_sandbox(task_id, "workroom").is_some() {
            return Err(OPEN.into());
        }
        let project_id = project["id"].as_i64().unwrap_or(0);
        if !self.likely_to_run(project_id, task_id, turn_id)? {
            return Err("this task is not likely to run a test".into());
        }
        let least = free_beside_ahead(floor);
        let repo = Path::new(project.folder());
        self.open_ready(copy, project_id, least, |build, commit, _| {
            // Its run would refuse it, unless the task gets another version of the project before.
            goes_on_to(repo, commit, head, cargos::any_in(build))
        })
    }

    /// The project's ready-made build, opened to be copied to `copy`, where `fits` says that this may be of use, by the
    /// build, its commit and the list of its files, and where `least` bytes of the disk stay free beside it and beside what
    /// the other copies under way still write. Once a run waits for it, it goes on down to [`crate::disk::LOW_SPACE`].
    fn open_ready(
        &self,
        copy: &Copying,
        project_id: i64,
        least: u64,
        fits: impl FnOnce(&Path, &str, &Files) -> bool,
    ) -> Result<Start, String> {
        // Only until the build is open: it may be replaced while it is copied.
        let _held = lock(&self.ready);
        let ready = self.ready_dir(project_id);
        let about = about(&ready).ok_or("there is no ready-made build")?;
        let build = ready.join(BUILD);
        let list = files_for_a_copy(&build).ok_or("its list of files cannot be read")?;
        if !fits(&build, about["commit"].as_str().unwrap_or(""), &list) {
            return Err("it does not fit the task".into());
        }
        let bytes = about["bytes"].as_u64().unwrap_or(0);
        // Under `ready`, so of two that ask at once the second counts the first.
        let under_way = lock(&self.ahead)
            .values()
            .fold(0u64, |sum, c| sum.saturating_add(c.still_to_write()));
        let free = crate::disk::free_now(&self.home).unwrap_or(0);
        if free < least.saturating_add(bytes).saturating_add(under_way) {
            return Err(NO_ROOM.into());
        }
        copy.takes(bytes);
        let from = fence::sys::open_dir_readable(&build).map_err(|e| e.to_string())?;
        copy.reads_from(&from).map_err(|e| e.to_string())?;
        let contents = contents_of(&build).inspect_err(|_| copy.say_damaged())?;
        let home = self.home.clone();
        Ok(Start {
            copier: Copier::new(from, &copy.folder, contents)?,
            list: list.text(),
            bytes,
            room: Box::new(move |a_run_waits| {
                let least = if a_run_waits {
                    crate::disk::LOW_SPACE
                } else {
                    least
                };
                crate::disk::free_now(&home).is_some_and(|free| free >= least)
            }),
        })
    }

    /// May a run of the task that builds something begin with a copy of the ready-made build ([`Engine::copy_for_run`])?
    pub(super) fn may_want_copy(&self, task_id: i64, project: &Value) -> bool {
        command_of(project).is_some() && !self.keeps_a_build(task_id)
    }

    /// A task's run that may build something is about to ask for its place on the machine. Where it is the first, its copy
    /// of the ready-made build is made before that, or the rest of it, at ordinary priority: a copy holds no place that
    /// another command could have. `says` is called when that takes longer than a moment. It ends too when the agent's turn
    /// does, as `gone` says then. Whether the copy fits is said for sure only once the run has its files
    /// ([`Engine::settle_kept`]); what surely does not is not copied. The copy that is there for the run, for the caller to
    /// drop once the run is over ([`Engine::drop_this`]), or why there is none ([`Engine::kept_for_runs`] takes it).
    pub(super) fn copy_for_run(
        &self,
        task_id: i64,
        project: &Value,
        (repo, work): (&Path, &Path),
        gone: &dyn Fn() -> bool,
        says: &(dyn Fn() + Sync),
    ) -> Result<Option<Arc<Copying>>, String> {
        // Left of a run that was cut off, or that used the agent's own build.
        let _ = std::fs::remove_dir(self.builds().join(format!("a{task_id}")));
        if command_of(project).is_none() || !self.no_run_yet(task_id) {
            return Ok(None);
        }
        if self.with_no_sandbox(task_id, "workroom").is_some() {
            return Err(OPEN.into());
        }
        let build = self.ready_dir(project["id"].as_i64().unwrap_or(0));
        let kept = check::top_names(&build.join(BUILD));
        if built_itself(&kept, work, |n| worktree::ignores_in(repo, work, n)) {
            return Ok(lock(&self.ahead).get(&task_id).cloned());
        }
        // Counted from here: also whether there is to be a copy may take long to say, while others are made.
        let (over, waits) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|threads| {
            let tells = move || {
                if waits.recv_timeout(SAID_AFTER) == Err(RecvTimeoutError::Timeout) {
                    says();
                }
            };
            let told = std::thread::Builder::new().spawn_scoped(threads, tells);
            if told.is_err() {
                says();
            }
            let went = self.wait_for_copy(task_id, project, work, gone);
            drop(over);
            went.map(Some)
        })
    }

    /// The copy a run is to have, whole: the one that was begun ahead, or else a new one.
    fn wait_for_copy(
        &self,
        task_id: i64,
        project: &Value,
        work: &Path,
        gone: &dyn Fn() -> bool,
    ) -> Result<Arc<Copying>, String> {
        let clock = Instant::now();
        let before = lock(&self.ahead).get(&task_id).cloned();
        let before = before.filter(|copy| {
            copy.want();
            let there = copy.is_there();
            if !there {
                // None was made ahead, for a reason that may not hold for a run.
                self.no_copy_of_it(task_id, copy);
            }
            there
        });
        let copy = match before {
            Some(copy) => copy,
            None => {
                let copy = self.new_copy(task_id, false).ok_or("the task has one")?;
                copy.want();
                // One that was stopped, or whose turn is over, needs none. Asked once the new copy can be found: what ends
                // a run says so first and drops the task's copy after it.
                if gone() {
                    self.drop_this(task_id, &copy);
                    return Err("it was not needed any more".into());
                }
                copy.begin(|copy| {
                    self.open_ready(
                        copy,
                        project["id"].as_i64().unwrap_or(0),
                        crate::disk::LOW_SPACE,
                        |build, _, list| may_fit(list, work, cargos::any_in(build)),
                    )
                });
                copy
            }
        };
        copy.hurry();
        let went = copy.wait();
        copy.waited(clock.elapsed());
        if went.is_err() {
            self.no_copy_of_it(task_id, &copy);
        }
        went.map(|()| copy)
    }

    /// Is a run of this task waiting for its copy of the ready-made build right now, or for the word whether it gets one?
    pub(super) fn waits_for_copy(&self, task_id: i64) -> bool {
        lock(&self.ahead)
            .get(&task_id)
            .is_some_and(|copy| copy.is_waited_for())
    }

    /// What was to be copied is not what was made: the project's ready-made build is not used any more, and the next look
    /// makes one from nothing, but only one ([`Engine::give_up_ready`]). The task whose copy found it is told.
    fn forget_damaged(&self, task_id: i64, copy: &Copying) {
        let Err(why) = copy.wait() else {
            return;
        };
        let project = self
            .row("tasks", task_id)
            .and_then(|t| self.row("projects", t["project_id"].as_i64().unwrap_or(0)));
        let (true, Ok(project)) = (copy.is_damaged(), project) else {
            return;
        };
        let project_id = project["id"].as_i64().unwrap_or(0);
        let Some(again) = self.give_up_ready(project_id, &why, |build| copy.is_of(build)) else {
            return;
        };
        let why = clip(&why, 300);
        let words = if again {
            format!(
                "The project's ready-made build is damaged ({why}), so nothing of it is used. It was made in place of \
                 another damaged one, so Workroom makes no third from the same version of the project: the next is made \
                 when the project's base branch moves, or its build command changes. Until then a task's first test run \
                 builds everything itself. The disk may have a fault, or something may change files in Workroom's folder."
            )
        } else {
            format!(
                "The project's ready-made build is damaged ({why}), so nothing of it is used. Workroom makes a new one \
                 from nothing. Until that is there, a task's first test run builds everything itself."
            )
        };
        self.tell(task_id, 0, &words);
    }

    /// The kept build is damaged, when it is the one that `is_it` says: it is of no use from now on, and nothing goes on
    /// from it. One is made in its place, but none after that from the same commit by the same command: something other
    /// than chance is wrong then, and it would be made without end. `Some(true)` for such a second one; none when the build
    /// was given up already, or replaced.
    fn give_up_ready(
        &self,
        project_id: i64,
        why: &str,
        is_it: impl FnOnce(&Path) -> bool,
    ) -> Option<bool> {
        let ready = self.ready_dir(project_id);
        let about = {
            let _held = lock(&self.ready);
            let about = about(&ready).filter(|_| is_it(&ready.join(BUILD)))?;
            let _ = std::fs::remove_file(ready.join(ABOUT));
            about
        };
        let again = about[IN_PLACE] == json!(true);
        let why = clip(why, 300);
        let (why, said) = if again {
            let why = format!(
                "the one that was kept is damaged ({why}), and so was the one before it from the same version of the \
                 project, so no third is made from that"
            );
            // The next look takes what has its commit and its command for tried.
            let said = json!({"state": "failed", "why": why, "ts": now(), "commit": about["commit"],
                "made_by": about["made_by"]});
            (why, said)
        } else {
            // With no commit in it the next look makes one, and after one that failed that is from nothing.
            let why = format!("the one that was kept is damaged: {why}");
            let said =
                json!({"state": "failed", "why": why, "ts": now(), DAMAGED: about["commit"]});
            (why, said)
        };
        let _ = self.db(|c| {
            db::exec(
                c,
                &project_folder::set("ready_said = ?1", 2),
                params![said.to_string(), project_id],
            )
        });
        self.happened(
            "workroom",
            "project.ready_made",
            &format!("project/{project_id}"),
            json!({"project": project_id, "state": "damaged", "why": why}),
        );
        self.emit(0, 0, "state", json!({"project": project_id}));
        Some(again)
    }

    /// Is a run of tests to be expected of this task? Not once two of its turns that could change the work ended without
    /// one; and not where the last tasks of its project say that hardly any makes one. A project with too few of those to
    /// say anything gets the copy: somebody has given it a command for it, and a check.
    fn likely_to_run(&self, project_id: i64, task_id: i64, turn_id: i64) -> Result<bool, String> {
        let number = |sql: &str, with: &[&dyn rusqlite::ToSql]| {
            self.db(|c| {
                c.query_row(sql, with, |r| r.get::<_, i64>(0))
                    .map_err(|e| e.to_string())
            })
            .map_err(|e| e.text)
        };
        let without = number(
            "SELECT COUNT(*) FROM turns t JOIN sessions s ON s.id = t.session_id \
             WHERE s.task_id = ?1 AND t.id != ?2 AND t.state = 'done' AND t.read_only = 0",
            &[&task_id, &turn_id],
        )?;
        if without >= TURNS_WITHOUT {
            return Ok(false);
        }
        // Newest first, those with a turn that ended well and could change the work. Only the note that a run goes counts: it
        // alone says whether the command only reads, and one that waits may never go.
        let last = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT EXISTS (SELECT 1 FROM events e WHERE e.kind = 'note' AND e.task_id = k.id \
                       AND (e.data LIKE '%\"check_try\":\"running\"%' OR e.data LIKE '%\"check_quick\":\"running\"%') \
                       AND e.data NOT LIKE '%\"reads\":true%') AS ran \
                     FROM seen_tasks k WHERE k.project_id = ?1 AND k.id != ?2 AND EXISTS (SELECT 1 FROM turns t \
                       JOIN sessions s ON s.id = t.session_id \
                       WHERE s.task_id = k.id AND t.state = 'done' AND t.read_only = 0) \
                     ORDER BY k.id DESC LIMIT ?3",
                    params![project_id, task_id, TASKS_ASKED],
                )
            })
            .map_err(|e| e.text)?;
        let ran = last.iter().filter(|t| t["ran"] == json!(1)).count();
        Ok(last.len() < TOO_FEW || ran * ONE_IN >= last.len())
    }

    /// The whole copy that is there for a task's first run, or why there is none.
    fn ahead_for_run(&self, task_id: i64) -> Result<Arc<Copying>, &'static str> {
        const NOT_BEGUN: &str =
            "when this run was asked for the task had folders of its own in its place";
        let copy = lock(&self.ahead).get(&task_id).cloned();
        let copy = copy.ok_or(NOT_BEGUN)?;
        let whole = copy.is_whole();
        if whole && list_of(&copy.folder).exists() {
            return Ok(copy);
        }
        self.drop_this(task_id, &copy);
        // `disk_room.rs` clears a task's folders without a word to this.
        Err(if whole {
            "it was cleared away for want of room on the disk"
        } else {
            NOT_BEGUN
        })
    }

    /// The turn has ended: a copy that no run came for goes. One that a run waits for right now is that run's.
    pub(super) fn drop_unused_ahead(&self, task_id: i64) {
        let Some(copy) = lock(&self.ahead).get(&task_id).cloned() else {
            return;
        };
        if !(copy.is_taken() && self.check_line.busy(task_id)) {
            self.drop_this(task_id, &copy);
        }
    }

    /// Whatever is there of a task's copy made ahead goes, also in the middle of the copying.
    pub(super) fn drop_ahead(&self, task_id: i64) {
        let copy = lock(&self.ahead).remove(&task_id);
        if let Some(copy) = copy {
            self.clear_ahead(task_id, copy);
        }
    }

    /// The copy `copy` of the task goes, and never another that has taken its place.
    pub(super) fn drop_this(&self, task_id: i64, copy: &Arc<Copying>) {
        {
            let mut ahead = lock(&self.ahead);
            if !ahead.get(&task_id).is_some_and(|c| Arc::ptr_eq(c, copy)) {
                return;
            }
            ahead.remove(&task_id);
        }
        self.clear_ahead(task_id, Arc::clone(copy));
    }

    /// Stop a copy that is no task's any more. Its files go after, so that nobody waits for them, nor for the piece that is
    /// being copied.
    fn clear_ahead(&self, task_id: i64, copy: Arc<Copying>) {
        copy.stop();
        let me = self.me.get().and_then(Weak::upgrade);
        let gone = move |engine: &Engine| {
            copy.is_over();
            engine.remove_kept(&copy.folder, &format!("t{task_id}-ahead"));
            let _ = std::fs::remove_file(list_of(&copy.folder));
        };
        if let Some(engine) = me {
            std::thread::spawn(move || gone(&engine));
        }
    }

    /// Does a copy that is being made still read the build in `kept` (`sP`, or `sP.old`)?
    fn is_read(&self, kept: &Path) -> bool {
        let build = kept.join(BUILD);
        lock(&self.ahead).values().any(|copy| copy.reads(&build))
    }

    /// Copy a kept build and its list to `to`, where nothing is until all of it is there. The new folder's files are
    /// compared by their content the first time: the times of two folders' files say nothing about each other.
    fn copy_build(from: &Path, to: &Path) -> Result<(), String> {
        let files = files_for_a_copy(from).ok_or("its list of files cannot be read")?;
        let part = part_of(to);
        check::remove_tree(&part);
        copy_whole(from, &part)?;
        Self::put_build(&part, &files, to)
    }

    /// The same, but the build is taken from where it is.
    fn move_build(from: &Path, to: &Path) -> Result<(), String> {
        let files = files_for_a_copy(from).ok_or("its list of files cannot be read")?;
        Self::put_build(from, &files, to)
    }

    fn put_build(part: &Path, files: &Files, to: &Path) -> Result<(), String> {
        crate::fsutil::write_atomic(
            &list_of(to),
            files.text().as_bytes(),
            crate::fsutil::WriteOpts::PRIVATE,
        )
        .and_then(|_| std::fs::rename(part, to))
        .map_err(|e| {
            check::remove_tree(part);
            let _ = std::fs::remove_file(list_of(to));
            e.to_string()
        })
    }

    /// Remove the build a task's runs kept, with its task's other copies.
    pub(super) fn drop_run_builds(&self, task_id: i64) {
        let keep = self.builds().join(format!("a{task_id}"));
        self.remove_kept(&keep, &format!("t{task_id}-check-build"));
        let _ = std::fs::remove_file(list_of(&keep));
        check::remove_tree(&part_of(&keep));
        self.drop_ahead(task_id);
    }

    /// Look whether a project's base branch has moved since its ready-made build, and make the next one on a thread of
    /// its own. One at a time, for all projects. `holds` asks whether a project's command after Finish keeps its build
    /// back; it is passed in from `clock.rs` so Checks does not call up into Finish.
    pub(super) fn ready_tick(self: &Arc<Self>, holds: fn(&Engine, i64) -> bool) {
        if self.making_ready.swap(true, Ordering::SeqCst) {
            return;
        }
        let mark = Making(Arc::clone(self));
        let (unwanted, due) = (self.ready_unwanted(), self.ready_due(holds));
        if unwanted.is_empty() && due.is_empty() {
            return;
        }
        // On a thread of its own, the removing too: it waits for a copy that is being made. One that cannot be started
        // takes the mark with it: the next look tries again.
        let _ = std::thread::Builder::new()
            .name("ready-build".into())
            .spawn(move || {
                for name in unwanted {
                    mark.0.drop_ready(&name);
                }
                for project_id in due {
                    mark.0.make_ready(project_id, holds);
                }
            });
    }

    /// Does a running command after Finish of `project_id` hold its ready-made build back right now?
    /// Only this project's runs count (task and group), for at most [`AFTER_FINISH_HOLDS`] seconds from `started`;
    /// a future start (clock set back), a run without `about.json`, or one already ended (`status`/`result`, or
    /// dropped by `after_finish_runs` once `told` exists) does not.
    pub(super) fn after_finish_holds(
        &self,
        project_id: i64,
        runs: impl IntoIterator<Item = PathBuf>,
    ) -> bool {
        let now = now();
        runs.into_iter().any(|run| {
            if run.join("status").is_file() || run.join("result").is_file() {
                return false;
            }
            let Some(about) = std::fs::read_to_string(run.join("about.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            else {
                return false;
            };
            if !about["started"]
                .as_i64()
                .is_some_and(|s| (0..AFTER_FINISH_HOLDS).contains(&(now - s)))
            {
                return false;
            }
            let name = run.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if let Some(rest) = name.strip_prefix('p') {
                return rest.split('-').next().and_then(|n| n.parse::<i64>().ok())
                    == Some(project_id);
            }
            if !name.starts_with('t') {
                return false;
            }
            let tasks: Vec<i64> = serde_json::from_value(about["tasks"].clone())
                .ok()
                .filter(|t: &Vec<i64>| !t.is_empty())
                .or_else(|| about["task"].as_i64().map(|t| vec![t]))
                .unwrap_or_default();
            tasks.into_iter().any(|tid| {
                self.row("tasks", tid)
                    .ok()
                    .and_then(|t| t["project_id"].as_i64())
                    == Some(project_id)
            })
        })
    }

    /// The projects whose ready-made build is to be made now.
    fn ready_due(&self, holds: fn(&Engine, i64) -> bool) -> Vec<i64> {
        self.db(|c| {
            project_folder::rows(
                c,
                "WHERE ready_build != '' AND archived_ts = 0 AND paused_ts = 0 ORDER BY id",
                [],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter(|p| p["id"].as_i64().is_some_and(|id| !holds(self, id)))
        .filter(|p| self.ready_wanted(p).is_some())
        .filter_map(|p| p["id"].as_i64())
        .collect()
    }

    /// The commit a project's ready-made build is to be made from, when it is not made or tried already.
    fn ready_wanted(&self, project: &Value) -> Option<String> {
        command_of(project)?;
        let id = project["id"].as_i64()?;
        let tip = worktree::head_of(Path::new(project.folder()), project.base_branch()).ok()?;
        let said: Value =
            serde_json::from_str(project["ready_said"].as_str().unwrap_or("")).unwrap_or_default();
        let tried = said["commit"].as_str() == Some(&tip)
            && said["made_by"].as_str() == Some(&made_by(project));
        let gone = said["state"] == "made" && about(&self.ready_dir(id)).is_none();
        // One in place of a damaged one that merely failed does not count as tried for good.
        let again = said[DAMAGED].as_str() == Some(&tip)
            && now() - said["ts"].as_i64().unwrap_or(0)
                >= said[AGAIN_IN].as_i64().unwrap_or(AGAIN_AFTER);
        (!tried || gone || again).then_some(tip)
    }

    /// The tasks at work that have made no test run yet, and could start from the build of the commit `old` but not from
    /// the one of `new` that is to take its place: most often because that saw a file which the task does not have. One
    /// that works with no sandbox could start from neither.
    fn left_behind(&self, project_id: i64, repo: &Path, old: &str, new: &str) -> Vec<i64> {
        self.db(|c| {
            db::rows(
                c,
                "SELECT k.id, k.base_sha FROM seen_tasks k WHERE k.project_id = ?1 AND k.state NOT IN ('merged', 'done', 'discarded') \
                 AND (EXISTS (SELECT 1 FROM turn_line l WHERE l.task_id = k.id) OR EXISTS (SELECT 1 FROM turns t \
                 JOIN sessions s ON s.id = t.session_id WHERE s.task_id = k.id AND (t.state = 'running' OR t.ended_ts > ?2))) \
                 ORDER BY k.id",
                params![project_id, now() - STILL_AT_WORK],
            )
        })
        .unwrap_or_default()
        .iter()
        .filter_map(|t| Some((t["id"].as_i64()?, t["base_sha"].as_str()?)))
        // One with a copy made ahead has the build it could start from.
        .filter(|(id, _)| self.no_run_yet(*id) && !lock(&self.ahead).contains_key(id))
        .filter(|(_, base)| !goes_on_to(repo, new, base, false) && goes_on_to(repo, old, base, false))
        .filter(|(id, _)| self.with_no_sandbox(*id, "workroom").is_none())
        .map(|(id, _)| id)
        .collect()
    }

    /// A task's first run makes the folder, whatever becomes of it: nothing is put there for the task any more, as a run may
    /// be using it.
    fn no_run_yet(&self, task_id: i64) -> bool {
        std::fs::symlink_metadata(self.builds().join(format!("a{task_id}"))).is_err()
    }

    /// Is there a build that the task's runs go on from? Not after a run that kept nothing, which leaves its folder empty:
    /// the next run that builds asks for the ready-made build again.
    pub(super) fn keeps_a_build(&self, task_id: i64) -> bool {
        !check::top_names(&self.builds().join(format!("a{task_id}"))).is_empty()
    }

    /// The folders of the project's ready-made build, by name; none where it has none.
    pub(super) fn built_folders(&self, project: &Value) -> Vec<String> {
        let ready = self.ready_dir(project["id"].as_i64().unwrap_or(0));
        let names = about(&ready).map(|_| check::top_names(&ready.join(BUILD)));
        let names = names.unwrap_or_default().into_iter();
        names.map(|n| n.to_string_lossy().into_owned()).collect()
    }

    /// Give a task the ready-made build in `from` before its first run, as that would have taken it: `put` copies or moves
    /// it. Called with `ready` held.
    fn give_ready(
        &self,
        task_id: i64,
        from: &Path,
        put: impl FnOnce(&Path, &Path) -> Result<(), String>,
    ) {
        let bytes = about(from.parent().unwrap_or(from))
            .and_then(|a| a["bytes"].as_u64())
            .unwrap_or(0);
        let own = lock(&self.ahead).contains_key(&task_id);
        if own
            || !self.no_run_yet(task_id)
            || put(from, &self.builds().join(format!("a{task_id}"))).is_err()
        {
            return;
        }
        // One that ended meanwhile has had its copies dropped, and nobody would drop this one.
        let ended = self
            .row("tasks", task_id)
            .map_or(true, |t| TaskState::is_closed(&t));
        if ended {
            return self.drop_run_builds(task_id);
        }
        self.tell(
            task_id,
            0,
            &format!(
                "This task got a copy of the project's ready-made build for its test runs ({}), as the next one is made \
                 from files that it does not have.",
                crate::copy_size::bytes_words(bytes)
            ),
        );
    }

    /// What is kept for the ready-made builds of projects that want none any more, and what a cut-off left of one, by
    /// name: `s3`, `s3.new` and `s3.old` in `check-builds`, `b3` (the files of the commit) in `check-copies`. None of it
    /// is in use: nothing is being made now (`making_ready`), a copy of `s3` holds `ready`, and what a copy made ahead
    /// still reads is left out.
    fn ready_unwanted(&self) -> Vec<String> {
        let Ok(projects) = self.db(|c| project_folder::rows(c, "WHERE archived_ts = 0", [])) else {
            return Vec::new();
        };
        let wanted: Vec<i64> = projects
            .iter()
            .filter(|p| command_of(p).is_some())
            .filter_map(|p| p["id"].as_i64())
            .collect();
        let of = |dir: PathBuf, letter: char| {
            check::top_names(&dir).into_iter().filter_map(move |name| {
                let name = name.into_string().ok()?;
                let (id, rest) = name
                    .strip_prefix(letter)
                    .map(|n| n.split_once('.').unwrap_or((n, "")))?;
                let id: i64 = id.parse().ok()?;
                Some((id, letter == 's' && !rest.is_empty(), name))
            })
        };
        of(self.builds(), 's')
            .chain(of(self.home.join("check-copies"), 'b'))
            .filter(|(id, left, _)| *left || !wanted.contains(id))
            .map(|(_, _, name)| name)
            .filter(|name| !self.is_read(&self.builds().join(name)))
            .collect()
    }

    fn drop_ready(&self, name: &str) {
        if name.starts_with('b') {
            return self.drop_check_copy(name.trim_end_matches(".index"));
        }
        let _held = lock(&self.ready);
        if self.is_read(&self.builds().join(name)) {
            return;
        }
        self.remove_kept(&self.builds().join(name), &format!("ready-{name}"));
    }

    /// Make a project's ready-made build, once the machine has room and nothing else waits for it.
    fn make_ready(&self, project_id: i64, holds: fn(&Engine, i64) -> bool) {
        self.make_ready_with(project_id, holds, |p, commit, from, place| {
            self.make_ready_now(p, commit, from, place)
        });
    }

    fn make_ready_with(
        &self,
        project_id: i64,
        holds: fn(&Engine, i64) -> bool,
        build: impl FnOnce(&Value, &str, Option<Value>, check_line::Place) -> Value,
    ) {
        // A restart that waits does not wait for this: it is made after it.
        let restarting = || self.starts_no_turns();
        let held = || restarting() || holds(self, project_id);
        if held() {
            return;
        }
        // What it goes on from is copied before it has a place on the machine, which a copy never holds.
        let from = self
            .row("projects", project_id)
            .ok()
            .and_then(|p| self.copy_of_the_one_before(&p));
        let place = self.last_heavy_place("The project's ready-made build", &held);
        let Some(place) = place else {
            return self.drop_begun(project_id);
        };
        if held() {
            return self.drop_begun(project_id);
        }
        // As it is now: the wait may have been long, and the branch moved on.
        let Ok(project) = self.row("projects", project_id) else {
            return self.drop_begun(project_id);
        };
        let Some(commit) = self.ready_wanted(&project) else {
            return self.drop_begun(project_id);
        };
        let started = Instant::now();
        let mut said = build(&project, &commit, from, place);
        // Cut off by a restart: not tried, so it is made after it. Only the restart check, never the command after
        // Finish: a build that failed by itself while the command ran counts as tried.
        if restarting() && said["state"] != "made" {
            return;
        }
        let before: Value =
            serde_json::from_str(project["ready_said"].as_str().unwrap_or("")).unwrap_or_default();
        if said["state"] != "made" && before[DAMAGED].as_str() == Some(&commit) {
            // Still to be made in place of the damaged one ([`Engine::ready_wanted`]), and known as such once it is.
            said[DAMAGED] = json!(commit);
            said[AGAIN_IN] = json!(pause_after(&before, &made_by(&project)));
        }
        said["commit"] = json!(commit);
        said["made_by"] = json!(made_by(&project));
        said["ts"] = json!(now());
        said["ms"] = json!(started.elapsed().as_millis() as i64);
        let _ = self.db(|c| {
            db::exec(
                c,
                &project_folder::set("ready_said = ?1", 2),
                params![said.to_string(), project_id],
            )
        });
        self.happened(
            "workroom",
            "project.ready_made",
            &format!("project/{project_id}"),
            json!({"project": project_id, "commit": commit, "command": project["ready_build"], "state": said["state"],
                "why": clip(said["why"].as_str().unwrap_or(""), 600), "bytes": said["bytes"], "duration_ms": said["ms"]}),
        );
        self.emit(0, 0, "state", json!({"project": project_id}));
    }

    /// Where a project's next ready-made build is made, until it is whole.
    fn next_ready(&self, project_id: i64) -> PathBuf {
        self.builds().join(format!("s{project_id}.new"))
    }

    fn drop_begun(&self, project_id: i64) {
        check::remove_tree(&self.next_ready(project_id));
    }

    /// Can the next one be made on from the one before, `before`?
    fn goes_on(&self, project: &Value, before: &Value, commit: &str) -> bool {
        let id = project["id"].as_i64().unwrap_or(0);
        let of = |key: &str| before[key].as_u64().unwrap_or_default() as f64;
        // After one that failed the next is made from nothing: what was kept may be what it failed on.
        let said: Value =
            serde_json::from_str(project["ready_said"].as_str().unwrap_or("")).unwrap_or_default();
        said["state"] != "failed"
            && before["made_by"].as_str() == Some(&made_by(project))
            && of("bytes") <= GROWN * of("first_bytes")
            && before["commit"].as_str().is_some_and(|c| {
                let cargos = cargos::any_in(&self.ready_dir(id).join(BUILD));
                goes_on_to(Path::new(project.folder()), c, commit, cargos)
            })
    }

    /// Lay out a copy of the ready-made build where the next is to be made on from it. What it was made from is given, when
    /// the copy is there.
    fn copy_of_the_one_before(&self, project: &Value) -> Option<Value> {
        let id = project["id"].as_i64()?;
        self.drop_begun(id);
        let commit = self.ready_wanted(project)?;
        let ready = self.ready_dir(id);
        let before = about(&ready)?;
        let bytes = before["bytes"].as_u64().unwrap_or(0);
        if crate::disk::disk_short(&self.home, bytes) || !self.goes_on(project, &before, &commit) {
            return None;
        }
        let new = self.next_ready(id);
        crate::fsutil::private_dir(&new).ok()?;
        match Self::copy_build(&ready.join(BUILD), &new.join(BUILD)) {
            Ok(()) => Some(before),
            // Whatever the reason, the next is made from nothing.
            Err(_) => {
                self.drop_begun(id);
                None
            }
        }
    }

    /// The build itself: `state` is `made` or `failed`, with `why` and the end of what it printed.
    /// `from`: what was laid out to go on from ([`Engine::copy_of_the_one_before`]). `place`: its place on the machine, given
    /// back once the command has ended.
    fn make_ready_now(
        &self,
        project: &Value,
        commit: &str,
        from: Option<Value>,
        place: check_line::Place,
    ) -> Value {
        let failed = |why: String, output: &str| json!({"state": "failed", "why": why, "output": tail(&redact(output), SAID)});
        let id = project["id"].as_i64().unwrap_or(0);
        let repo = PathBuf::from(project.folder());
        let ready = self.ready_dir(id);
        let (new, mut old) = (
            self.next_ready(id),
            self.builds().join(format!("s{id}.old")),
        );
        // The branch may have moved on while this waited for its place.
        let goes_on = from.is_some_and(|b| self.goes_on(project, &b, commit));
        if !goes_on {
            check::remove_tree(&new);
        }
        let before = about(&ready);
        let of = |key: &str| {
            before
                .as_ref()
                .and_then(|b| b[key].as_u64())
                .unwrap_or_default()
        };
        // While it is made the disk holds the one before as well. A copy of that is there already.
        let more = if goes_on { 0 } else { of("bytes") };
        if crate::disk::disk_short(&self.home, more) {
            check::remove_tree(&new);
            // After a damaged one there is none.
            let stays = before.as_ref().map_or("", |_| "; the one before stays");
            return failed(format!("{NO_ROOM}{stays}"), "");
        }
        if let Err(e) = crate::fsutil::private_dir(&new) {
            return failed(e, "");
        }
        let build = new.join(BUILD);
        // The files of the commit and nothing else: never a task's worktree, nor what is not committed in the project.
        let copy = match self.check_copy(&format!("b{id}"), &repo, commit, check::Holds::Nothing) {
            Ok(copy) => copy,
            Err(e) => {
                check::remove_tree(&new);
                return failed(format!("the commit could not be laid out: {e}"), "");
            }
        };
        let low = |key: &str| {
            let c = project[key].as_str().unwrap_or("").trim();
            if c.is_empty() {
                String::new()
            } else {
                at_low_priority(c)
            }
        };
        let mut kept = Kept::at(build.clone(), None);
        let end = self.check_in_sandbox(
            (
                &format!("ready-{id}"),
                check::Keeps::Folder(&mut kept),
                self.command_limit().unwrap_or(WITH_NO_END),
            ),
            &self.project_agent(project),
            &copy,
            (&repo, commit),
            (
                &low("check_prepare"),
                &low("ready_build"),
                &check_fix::check_needs(project),
                true,
            ),
            (None, &|| {}),
        );
        drop(place);
        let goes_on = goes_on && !kept.from_nothing;
        // Nothing has used this one yet, and it is noted as it is after this.
        cargos::forget_older_sessions(&build);
        let bytes = bytes_of(&build);
        let why = match end.state {
            "passed" | "unsure" if check::top_names(&build).is_empty() => {
                "it ended well and left nothing to keep: only folders at the top of the project that its ignore rules \
                 leave out are kept"
                    .to_string()
            }
            // Not sure that every part went well is no reason to build it all in each task: what a task's own run
            // finds missing, it builds.
            "passed" | "unsure" => String::new(),
            _ => end.why.replace(verdict::MAY_FAIL, MAY_FAIL),
        };
        if !why.is_empty() {
            check::remove_tree(&new);
            return failed(why, &end.output);
        }
        let first = if goes_on { of("first_bytes") } else { bytes };
        let said: Value =
            serde_json::from_str(project["ready_said"].as_str().unwrap_or("")).unwrap_or_default();
        let words = json!({"commit": commit, "made_by": made_by(project), "bytes": bytes, "first_bytes": first, "noted": true,
            IN_PLACE: said[DAMAGED].as_str() == Some(commit)});
        // The disk has it now as it was made: what is read later is held against this.
        let noted = ahead::contents(&build)
            .map_err(|e| e.to_string())
            .and_then(|text| {
                let private = crate::fsutil::WriteOpts::PRIVATE;
                crate::fsutil::write_atomic(&new.join(CONTENTS), &text, private)
                    .map_err(|e| e.to_string())
            });
        if let Err(why) = noted {
            check::remove_tree(&new);
            return failed(format!("what is in it could not be noted: {why}"), "");
        }
        // First the tasks at work that could use this one and not the next: a copy for each, and the last gets it as it is.
        let mut behind = before
            .as_ref()
            .and_then(|b| b["commit"].as_str())
            .map(|old| self.left_behind(id, &repo, old, commit))
            .unwrap_or_default();
        let last = behind.pop();
        for task_id in behind {
            let _held = lock(&self.ready);
            if !crate::disk::disk_short(&self.home, of("bytes")) {
                self.give_ready(task_id, &ready.join(BUILD), Self::copy_build);
            }
        }
        // Last of all: one without it is not whole, and is never used.
        let swapped = crate::fsutil::write_atomic(
            &new.join(ABOUT),
            words.to_string().as_bytes(),
            crate::fsutil::WriteOpts::PRIVATE,
        )
        .and_then(|_| {
            let _held = lock(&self.ready);
            // One that a slow copy still reads stays under its name; this one gets another, and both go at a later look.
            let mut n = 1;
            while self.is_read(&old) {
                n += 1;
                old = self.builds().join(format!("s{id}.old{n}"));
            }
            check::remove_tree(&old);
            if ready.exists() {
                std::fs::rename(&ready, &old)?;
            }
            std::fs::rename(&new, &ready).inspect_err(|_| {
                let _ = std::fs::rename(&old, &ready);
            })?;
            if let Some(task_id) = last.filter(|_| !crate::disk::disk_short(&self.home, 0)) {
                let put = if self.is_read(&old) {
                    Self::copy_build
                } else {
                    Self::move_build
                };
                self.give_ready(task_id, &old.join(BUILD), put);
            }
            Ok(())
        });
        // Nothing begins to read it here any more. What still does ends before the look that removes it.
        if !self.is_read(&old) {
            check::remove_tree(&old);
        }
        if let Err(e) = swapped {
            check::remove_tree(&new);
            return failed(format!("it could not be put in its place: {e}"), "");
        }
        json!({"state": "made", "bytes": bytes, "from_nothing": !goes_on})
    }
}

/// The list of the files of the build in `from`, as a copy of that build has it.
fn files_for_a_copy(from: &Path) -> Option<Files> {
    let mut files = Files::read(&std::fs::read_to_string(list_of(from)).ok()?)?;
    for f in files.files.values_mut() {
        f.was = ANOTHER;
    }
    files.ready = true;
    Some(files)
}

/// How many bytes of the disk stay free beside a copy made ahead, where Workroom wants to keep `floor` free: a quarter of
/// that. The first run would make the same copy down to [`crate::disk::LOW_SPACE`] a little later, so waiting for more room
/// saves none; it only leaves some for a copy that no run comes for.
fn free_beside_ahead(floor: u64) -> u64 {
    (floor / 4).max(crate::disk::LOW_SPACE)
}

/// May what was built with the files in `list` be of use with those in `work`? No where it is plain that [`settle::settle`] will say
/// no, by the same rules: a file is gone, a link leads elsewhere, a makefile is another one. The times of all files and what
/// is new are looked at only there.
fn may_fit(list: &Files, work: &Path, cargos: bool) -> bool {
    list.files.iter().all(|(path, seen)| {
        if let Some(link) = path.strip_suffix("//") {
            return link_hash(&work.join(link)).is_ok_and(|sha| sha == seen.sha);
        }
        if path.ends_with('/') || cargos {
            return true;
        }
        let at = work.join(path);
        std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_file())
            && (!is_makefile(path)
                || seen.sha == REWRITTEN
                || hash_of(&at).is_ok_and(|sha| sha == seen.sha))
    })
}

/// Can what was built from the commit `from` be the start of a build of the commit `to`, or of a task that began there,
/// as far as the two commits tell? The same rules as [`settle::settle`]'s, with `cargos` those for what Cargo built.
fn goes_on_to(repo: &Path, from: &str, to: &str, cargos: bool) -> bool {
    worktree::files_between(repo, from, to).is_ok_and(|changes| {
        changes.iter().all(|c| {
            !c.link
                && (cargos || !c.gone && !is_makefile(&c.path))
                && !c.path.contains(char::REPLACEMENT_CHARACTER)
        })
    })
}

/// What a whole ready-made build says of itself; none for one that is not there, or not whole.
fn about(ready: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(ready.join(ABOUT)).ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
#[path = "ready_cargo_tests.rs"]
mod cargo_tests;

#[cfg(test)]
mod tests {
    use super::files::{set_time, time_of};
    use super::*;

    /// A project with a ready-made build of a.txt = "one", task 1 whose work has a.txt = "two" with the same length and an
    /// OLD time, and no run yet.
    fn given_to(name: &str) -> (testdir::TestDir, Arc<Engine>, PathBuf, PathBuf, Value) {
        let dir = testdir::TestDir::new("wr", name);
        let eng = crate::engine::tests::engine_in(&dir, "");
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        for a in [
            vec!["init", "-q"],
            vec!["config", "user.email", "a@example.com"],
            vec!["config", "user.name", "a"],
        ] {
            assert!(std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(a)
                .status()
                .unwrap()
                .success());
        }
        std::fs::write(repo.join(".gitignore"), "out/\n").unwrap();
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        let build = eng.builds().join("s1").join(BUILD);
        std::fs::create_dir_all(build.join("out")).unwrap();
        std::fs::write(build.join("out/a"), "one\n").unwrap();
        let mut k = Kept::at(build.clone(), None);
        let commit = dir.join("commit");
        std::fs::create_dir_all(&commit).unwrap();
        std::fs::write(commit.join(".gitignore"), "out/\n").unwrap();
        std::fs::write(commit.join("a.txt"), "one\n").unwrap();
        k.settle((&commit, &commit), &build, Ok(vec![]));
        std::fs::create_dir_all(build.join("out")).unwrap();
        std::fs::write(build.join("out/a"), "one\n").unwrap();
        k.ended();
        std::fs::write(
            eng.builds().join("s1").join(ABOUT),
            json!({"commit":"x","bytes":4}).to_string(),
        )
        .unwrap();
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::write(work.join(".gitignore"), "out/\n").unwrap();
        std::fs::write(work.join("a.txt"), "two\n").unwrap();
        for f in [".gitignore", "a.txt"] {
            set_time(&work.join(f), (1_000_000_000, 0)).unwrap();
        }
        (
            dir,
            eng,
            repo,
            work,
            json!({"id": 1, "ready_build": "make", "check_command": "make"}),
        )
    }
    fn used_as_new(k: &Kept, work: &Path) -> (bool, bool) {
        let out = k.folder.join("out/a");
        let newer = std::fs::metadata(&out)
            .is_ok_and(|m| time_of(&m) > time_of(&std::fs::metadata(work.join("a.txt")).unwrap()));
        (out.exists(), newer)
    }
    fn give(eng: &Engine) {
        let _h = lock(&eng.ready);
        Engine::copy_build(
            &eng.builds().join("s1").join(BUILD),
            &eng.builds().join("a1"),
        )
        .unwrap();
    }

    #[test]
    fn a_build_given_after_a_run_was_refused_one_is_not_used_by_it() {
        let (_d, eng, repo, work, project) = given_to("given-a");
        // The disk was short (or the build was just being swapped) as the run began.
        let mut k = eng.kept_for_runs(1, &json!({"id": 1, "ready_build": ""}), None);
        assert!(!k.same_place());
        let _ = project;
        give(&eng);
        crate::fsutil::private_dir(&k.folder).unwrap();
        eng.settle_kept(&mut k, &work, &work, &repo);
        let (there, newer) = used_as_new(&k, &work);
        assert!(
            !(there && newer),
            "make takes out/a (one) for newer than a.txt (two): stale build used unsettled"
        );
    }

    #[test]
    fn a_given_build_without_its_list_is_not_used() {
        let (_d, eng, repo, work, project) = given_to("given-b");
        let mut k = eng.kept_for_runs(1, &project, None);
        assert!(k.same_place());
        give(&eng);
        // kept_for_runs looked before the rename and removed the list after it.
        let _ = std::fs::remove_file(list_of(&k.folder));
        eng.settle_kept(&mut k, &work, &work, &repo);
        let (there, newer) = used_as_new(&k, &work);
        assert!(!(there && newer), "stale build used without its list");
    }

    #[test]
    fn a_build_given_after_the_run_was_asked_for_is_settled_like_a_copy() {
        let (_d, eng, repo, work, project) = given_to("given-c");
        let mut k = eng.kept_for_runs(1, &project, None);
        give(&eng);
        eng.settle_kept(&mut k, &work, &work, &repo);
        let (there, newer) = used_as_new(&k, &work);
        assert!(!(there && newer), "stale");
        assert!(there);
    }

    /// Task `id` of project 1, with turns that ended well: how many, and whether it made a run of tests.
    fn worked(eng: &Engine, id: i64, turns: i64, ran: bool) {
        eng.db(|c| {
            let with = params![id];
            db::insert(c, "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (?1, 1, 't', 'p', 'idle', 10)", with)?;
            db::insert(c, "INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (?1, ?1, 'author', 'a', 'idle', 10)", with)?;
            for _ in 0..turns {
                db::insert(c, "INSERT INTO turns (session_id, prompt, state, started_ts) VALUES (?1, 'p', 'done', 10)", with)?;
            }
            let said = if ran { r#"{"text":"x","check_quick":"running"}"# } else { r#"{"text":"x"}"# };
            db::insert(c, "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (10, ?1, 0, 'note', ?2)", params![id, said])
        })
        .unwrap();
    }

    #[test]
    fn a_copy_is_made_ahead_where_the_projects_tasks_run_tests() {
        let (_d, eng, ..) = given_to("likely");
        let likely = |id: i64| eng.likely_to_run(1, id, 0).unwrap();
        worked(&eng, 100, 0, false);
        // Too few to say anything.
        worked(&eng, 1, 1, false);
        worked(&eng, 2, 1, false);
        assert!(likely(100));
        // Three, and none ran one. A task without a turn that ended is not asked.
        worked(&eng, 3, 1, false);
        worked(&eng, 4, 0, true);
        assert!(!likely(100));
        // One in three.
        worked(&eng, 5, 1, true);
        assert!(!likely(100), "one of four");
        worked(&eng, 6, 1, true);
        assert!(likely(100), "two of five");
        // Only the last ten count.
        for id in 10..20 {
            worked(&eng, id, 1, false);
        }
        assert!(!likely(100));
        // Another project's say nothing here.
        assert!(eng.likely_to_run(2, 100, 0).unwrap());
    }

    #[test]
    fn tasks_that_only_looked_or_waited_do_not_say_that_tests_are_run() {
        let (_d, eng, ..) = given_to("only-looked");
        worked(&eng, 100, 0, false);
        for id in 1..=3 {
            worked(&eng, id, 1, false);
            // As a run leaves them: it waits, goes, and ends; and one that was never made.
            for said in [
                json!({"check_try": "waiting", "run": 1, "command": "ls"}),
                json!({"check_try": "running", "run": 1, "command": "ls", "reads": true}),
                json!({"check_try": "passed", "run": 1, "command": "ls", "output": "a.txt"}),
                json!({"check_try": "room", "run": 2, "command": "make"}),
                json!({"check_quick": "dropped", "run": 2, "command": "make"}),
            ] {
                eng.db(|c| db::insert(c, "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (10, ?1, 0, 'note', ?2)", params![id, said.to_string()]))
                    .unwrap();
            }
        }
        assert!(!eng.likely_to_run(1, 100, 0).unwrap());
        let ran = json!({"check_try": "running", "run": 3, "command": "make", "reads": false});
        eng.db(|c| db::insert(c, "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (10, 1, 0, 'note', ?1)", params![ran.to_string()]))
            .unwrap();
        assert!(eng.likely_to_run(1, 100, 0).unwrap());
    }

    /// The names of what there is of copies made before a first run.
    fn copies(eng: &Engine) -> Vec<OsString> {
        let mut names = check::top_names(&eng.builds());
        names.retain(|n| n.to_string_lossy().contains(AHEAD));
        names
    }

    #[test]
    fn what_ends_one_copy_leaves_the_one_that_a_run_began_after_it() {
        let (_d, eng, ..) = given_to("another");
        let first = eng.new_copy(1, true).unwrap();
        eng.drop_this(1, &first);
        let second = eng.new_copy(1, false).unwrap();
        // The thread of the first one hears only now how that went.
        eng.no_copy_of_it(1, &first);
        let there = lock(&eng.ahead).get(&1).cloned();
        assert!(there.is_some_and(|c| Arc::ptr_eq(&c, &second)));
        assert!(second.is_under_way(), "it was stopped");
        eng.drop_this(1, &second);
        assert!(lock(&eng.ahead).is_empty());
    }

    #[test]
    fn while_a_run_of_the_task_goes_or_waits_no_copy_is_made_ahead() {
        let (_d, eng, ..) = given_to("run-goes");
        let n = eng.check_line.join_as(1, "make", false).unwrap();
        assert!(eng.new_copy(1, true).is_none(), "it waits");
        assert!(eng.check_line.my_turn(1, n));
        assert!(eng.new_copy(1, true).is_none(), "it goes");
        // The run itself may have one.
        let copy = eng.new_copy(1, false).unwrap();
        eng.drop_this(1, &copy);
        let end = check_line::End {
            text: String::new(),
            short: None,
            state: "passed",
        };
        eng.check_line.end(1, n, end);
        assert!(eng.new_copy(1, true).is_some());
    }

    #[test]
    fn only_one_in_place_of_a_damaged_one_is_made_again_from_the_same_commit_after_it_failed() {
        let (_d, eng, repo, _, project) = given_to("again");
        for a in [
            vec!["add", "-A"],
            vec!["commit", "-q", "-m", "one"],
            vec!["branch", "-M", "main"],
        ] {
            let git = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(a)
                .status();
            assert!(git.unwrap().success());
        }
        let tip = worktree::head(&repo).unwrap();
        let wanted = |mut said: Value| {
            let mut project = project.clone();
            project["path"] = json!(repo);
            project["base_branch"] = json!("main");
            said["made_by"] = json!(made_by(&project));
            project["ready_said"] = json!(said.to_string());
            eng.ready_wanted(&project).is_some()
        };
        let long_ago = now() - AGAIN_AFTER;
        let failed = |ts: i64| json!({"state": "failed", "commit": tip, "ts": ts});
        assert!(wanted(json!({})), "none was tried");
        assert!(!wanted(failed(long_ago)), "the one before it is there");
        let in_place = |ts: i64| {
            let mut said = failed(ts);
            said[DAMAGED] = json!(tip);
            said
        };
        assert!(wanted(in_place(long_ago)));
        assert!(!wanted(in_place(now())), "not at each look");
        // As `give_up_ready` leaves it: made at the next look.
        assert!(wanted(
            json!({"state": "failed", "ts": now(), DAMAGED: tip})
        ));
        // One that failed more than once waits longer.
        let mut twice = in_place(long_ago);
        twice[AGAIN_IN] = json!(2 * AGAIN_AFTER);
        assert!(!wanted(twice.clone()));
        twice["ts"] = json!(now() - 2 * AGAIN_AFTER);
        assert!(wanted(twice));
    }

    #[test]
    fn the_pauses_after_one_that_fails_each_time_get_longer_up_to_a_day() {
        let mut said = json!({"state": "failed", DAMAGED: "x"});
        let mut hours = Vec::new();
        for _ in 0..7 {
            let pause = pause_after(&said, "make");
            hours.push(pause / 3600);
            said = json!({"state": "failed", DAMAGED: "x", "made_by": "make", AGAIN_IN: pause});
        }
        assert_eq!(hours, [1, 2, 4, 8, 16, 24, 24]);
        assert_eq!(
            pause_after(&said, "make all"),
            AGAIN_AFTER,
            "another command"
        );
    }

    #[test]
    fn a_task_with_no_sandbox_is_not_given_the_build_that_is_replaced() {
        let (dir, eng, repo, ..) = given_to("left-behind");
        let git = |args: &[&str]| {
            let git = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .status();
            assert!(git.unwrap().success());
        };
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "one"]);
        let old = worktree::head(&repo).unwrap();
        std::fs::write(repo.join("new.txt"), "new\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-q", "-m", "a new file"]);
        let new = worktree::head(&repo).unwrap();
        let project = eng.db(|c| project_folder::for_a_test(c, "p", &repo.to_string_lossy()));
        assert_eq!(project.unwrap(), 1);
        worked(&eng, 1, 1, false);
        eng.db(|c| {
            db::exec(c, "UPDATE tasks SET base_sha = ?1", params![old])?;
            db::exec(c, "UPDATE turns SET ended_ts = ?1", params![now()])
        })
        .unwrap();
        assert_eq!(eng.left_behind(1, &repo, &old, &new), [1]);
        // The same data, with the settings that let agents work without one.
        drop(eng);
        let open = crate::engine::tests::engine_in(
            &dir,
            "sandbox = \"off\"\n[sandbox]\noff = \"always\"\n",
        );
        assert!(open.with_no_sandbox(1, "workroom").is_some());
        assert!(open.left_behind(1, &repo, &old, &new).is_empty());
    }

    #[test]
    fn a_run_that_is_stopped_before_its_copy_is_decided_begins_none() {
        let (_d, eng, repo, work, project) = given_to("stopped-early");
        let over = AtomicBool::new(false);
        let run = || {
            let gone = || over.load(Ordering::SeqCst);
            eng.copy_for_run(1, &project, (&repo, &work), &gone, &|| {})
        };
        let copy = eng.new_copy(1, true).unwrap();
        std::thread::scope(|s| {
            let run = s.spawn(run);
            while !copy.is_waited_for() {
                std::thread::yield_now();
            }
            // As `stop_runs` does.
            over.store(true, Ordering::SeqCst);
            eng.drop_ahead(1);
            assert!(run.join().unwrap().is_err());
        });
        assert!(lock(&eng.ahead).is_empty() && copies(&eng).is_empty());
        // The stop was over before the run looked.
        assert!(run().is_err());
        assert!(lock(&eng.ahead).is_empty() && copies(&eng).is_empty());
        // And without one there is a copy.
        over.store(false, Ordering::SeqCst);
        assert!(run().unwrap().is_some_and(|c| c.is_whole()));
    }

    #[test]
    fn a_run_says_that_it_waits_also_while_others_keep_it_from_beginning() {
        let (_d, eng, repo, work, project) = given_to("says-so");
        let (says, heard) = std::sync::mpsc::sync_channel(1);
        std::thread::scope(|s| {
            let held = lock(&eng.ready);
            let run = s.spawn(|| {
                eng.copy_for_run(1, &project, (&repo, &work), &|| false, &|| {
                    says.send(eng.waits_for_copy(1)).unwrap()
                })
            });
            let said = heard.recv_timeout(Duration::from_secs(20));
            drop(held);
            assert!(run.join().unwrap().is_ok());
            assert_eq!(said, Ok(true), "not a word while it waited");
        });
        assert!(!eng.waits_for_copy(1));
    }

    #[test]
    fn a_copy_counts_what_the_others_still_write_and_the_run_says_why_it_has_none() {
        let (_d, eng, repo, work, project) = given_to("others");
        let run = || eng.copy_for_run(1, &project, (&repo, &work), &|| false, &|| {});
        // More than any disk has.
        let other = eng.new_copy(2, false).unwrap();
        other.takes(1 << 60);
        let why = run().err().unwrap();
        assert_eq!(why, NO_ROOM);
        let mut kept = eng.kept_for_runs(1, &project, Some(&why));
        eng.settle_kept(&mut kept, &work, &work, &repo);
        let said: String = eng
            .db(|c| {
                let sql = "SELECT group_concat(data) FROM events WHERE task_id = 1";
                c.query_row(sql, [], |r| r.get(0))
                    .map_err(|e| e.to_string())
            })
            .unwrap();
        assert!(
            said.contains(&format!("could not be copied ({NO_ROOM})")),
            "{said}"
        );
        // It writes nothing any more.
        eng.drop_this(2, &other);
        assert!(run().unwrap().is_some());
    }

    #[test]
    fn a_copy_ahead_leaves_a_quarter_of_the_room_and_never_less_than_the_least() {
        let gb = |n: u64| n << 30;
        for (floor, least) in [(80, 20), (8, 2), (4, 2), (0, 2)] {
            assert_eq!(free_beside_ahead(gb(floor)), gb(least), "{floor} GB");
        }
    }

    #[test]
    fn a_task_whose_turns_end_without_a_run_gets_no_copy_ahead_any_more() {
        let (_d, eng, ..) = given_to("turns-without");
        worked(&eng, 1, 1, false);
        worked(&eng, 2, 2, false);
        assert!(eng.likely_to_run(1, 1, 0).unwrap());
        assert!(!eng.likely_to_run(1, 2, 0).unwrap());
    }

    #[test]
    fn a_work_copy_with_its_own_build_folder_says_why_the_run_leaves_the_kept_build_out() {
        let (_d, eng, repo, work, project) = given_to("own-folder");
        let notes = || -> Vec<String> {
            eng.db(|c| {
                db::rows(
                    c,
                    "SELECT data FROM events WHERE task_id = 1 AND kind = 'note' ORDER BY id",
                    [],
                )
            })
            .unwrap()
            .into_iter()
            .map(|r| {
                let v: Value = serde_json::from_str(r["data"].as_str().unwrap()).unwrap();
                v["text"].as_str().unwrap().to_string()
            })
            .collect()
        };
        let ignores = |n: &str| worktree::ignores_in(&repo, &work, n);
        let one_sentence = |s: &str| s.ends_with('.') && !s.contains(". ");
        // Before any run kept a build: without a folder of its own, nothing is said.
        let k = eng.kept_for_runs(1, &project, None);
        assert!(!k.waits(&work, ignores) && notes().is_empty());
        // With a build folder of its own: told once, naming the folder and the ready-made build.
        std::fs::create_dir_all(work.join("out")).unwrap();
        std::fs::write(work.join("out/x"), "mine").unwrap();
        let k = eng.kept_for_runs(1, &project, None);
        assert!(k.ready.is_some() && k.waits(&work, ignores));
        let got = notes();
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(
            one_sentence(&got[0])
                && got[0].contains("`out/`")
                && got[0].contains("ready-made build"),
            "{}",
            got[0]
        );
        // An empty ignored folder is nobody's: nothing is said.
        std::fs::remove_file(work.join("out/x")).unwrap();
        let k = eng.kept_for_runs(1, &project, None);
        assert!(!k.waits(&work, ignores) && notes().len() == 1);
        // After the task has a kept build (`a1`): without a folder of its own, nothing is said.
        give(&eng);
        let k = eng.kept_for_runs(1, &project, None);
        assert!(k.ready.is_none() && !k.waits(&work, ignores) && notes().len() == 1);
        // With a build folder of its own: told once, naming the folder and the build kept for this task.
        std::fs::write(work.join("out/x"), "mine").unwrap();
        let k = eng.kept_for_runs(1, &project, None);
        assert!(k.waits(&work, ignores));
        let got = notes();
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(
            one_sentence(&got[1])
                && got[1].contains("`out/`")
                && got[1].contains("build kept for this task's test runs")
                && got[1].contains("put aside")
                && !got[1].contains("ready-made build"),
            "{}",
            got[1]
        );
        // Multiple folders are named in order.
        std::fs::create_dir_all(eng.builds().join("a1/gen")).unwrap();
        std::fs::create_dir_all(work.join("gen")).unwrap();
        std::fs::write(work.join("gen/y"), "mine").unwrap();
        let k = eng.kept_for_runs(1, &project, None);
        assert!(k.waits(&work, ignores));
        let got = notes();
        assert_eq!(got.len(), 3, "{got:?}");
        assert!(
            one_sentence(&got[2])
                && got[2].contains("`gen/` and `out/`")
                && got[2].contains("those folders are gone"),
            "{}",
            got[2]
        );
        // A task whose kept build is apart (`apart: true`) does not wait and says nothing.
        std::fs::write(
            list_of(&eng.builds().join("a1")),
            Files::unknown(Some((1, 0))).text(),
        )
        .unwrap();
        let k = eng.kept_for_runs(1, &project, None);
        assert!(!k.waits(&work, ignores) && notes().len() == 3);
    }

    #[test]
    fn a_ready_made_build_that_is_not_there_yet_is_not_told_to_the_agent() {
        let (_d, eng, repo, ..) = given_to("note-not-built");
        let p = eng
            .db(|c| project_folder::for_a_test(c, "p", &repo.to_string_lossy()))
            .unwrap();
        let task = eng
            .db(|c| {
                db::exec(
                    c,
                    &project_folder::set("check_command = 'make', ready_build = 'make'", 1),
                    params![p],
                )?;
                db::insert(
                    c,
                    "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)",
                    params![p],
                )
            })
            .unwrap();
        let ctx = TurnCtx {
            task_id: task,
            ..TurnCtx::for_tests()
        };
        let told = || {
            eng.work_note_for(&ctx, true)
                .unwrap()
                .contains("keeps ready")
        };
        assert!(told(), "with about.json and out/");
        std::fs::remove_file(eng.builds().join(format!("s{p}/{ABOUT}"))).unwrap();
        assert!(!told(), "without about.json");
    }

    fn holds_af(e: &Engine, p: i64) -> bool {
        e.after_finish_holds(p, e.after_finish_runs())
    }
    fn af_run(e: &Engine, name: &str, about: Option<Value>, extra: &[(&str, &str)]) -> PathBuf {
        let dir = e.home.join("after-finish").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(a) = about {
            std::fs::write(dir.join("about.json"), a.to_string()).unwrap();
        }
        for (f, b) in extra {
            std::fs::write(dir.join(f), b).unwrap();
        }
        dir
    }
    fn git_main(repo: &Path) -> String {
        for a in [
            vec!["add", "-A"],
            vec!["commit", "-q", "-m", "c"],
            vec!["branch", "-M", "main"],
        ] {
            assert!(std::process::Command::new("git")
                .arg("-C")
                .arg(repo)
                .args(a)
                .status()
                .unwrap()
                .success());
        }
        worktree::head(repo).unwrap()
    }
    fn ready_proj(e: &Engine, name: &str, repo: &Path) -> i64 {
        let p = e
            .db(|c| project_folder::for_a_test(c, name, &repo.to_string_lossy()))
            .unwrap();
        e.db(|c| {
            db::exec(
                c,
                &project_folder::set("check_command = 'true', ready_build = 'make'", 1),
                params![p],
            )
        })
        .unwrap();
        p
    }

    #[test]
    fn a_running_command_after_finish_holds_its_own_projects_build() {
        let (dir, eng, repo, ..) = given_to("af-holds");
        let p = ready_proj(&eng, "p", &repo);
        git_main(&repo);
        worked(&eng, 1, 1, false);
        assert_eq!(eng.ready_due(holds_af), [p]);
        // No about.json (could not start): does not hold.
        af_run(&eng, "t1-1", None, &[("result", "not started")]);
        assert_eq!(eng.ready_due(holds_af), [p]);
        // Own task run with after_finish_waits off still holds, and survives a restart.
        eng.db(|c| {
            db::exec(
                c,
                &project_folder::set("after_finish_waits = ?1", 2),
                params![rows::NOT_WAITED_FOR, p],
            )
        })
        .unwrap();
        let own = af_run(
            &eng,
            "t1-2",
            Some(json!({"task": 1, "tasks": [1], "group": false, "started": now()})),
            &[],
        );
        assert!(eng.ready_due(holds_af).is_empty());
        drop(eng);
        let eng = crate::engine::tests::engine_in(&dir, "");
        assert!(eng.ready_due(holds_af).is_empty(), "held after restart");
        // Ended badly (status written before told): releases immediately.
        std::fs::write(own.join("status"), "1").unwrap();
        assert_eq!(eng.ready_due(holds_af), [p]);
        // Group run for several tasks holds until `told`.
        let grp = af_run(
            &eng,
            &format!("p{p}-3"),
            Some(json!({"task": 1, "tasks": [1], "group": true, "started": now()})),
            &[],
        );
        assert!(eng.ready_due(holds_af).is_empty());
        std::fs::write(grp.join("told"), "").unwrap();
        assert_eq!(eng.ready_due(holds_af), [p]);
    }

    #[test]
    fn another_projects_command_holds_nothing() {
        let (dir, eng, repo_a, ..) = given_to("af-other");
        git_main(&repo_a);
        let repo_b = dir.join("repo-b");
        std::fs::create_dir_all(&repo_b).unwrap();
        for a in [
            vec!["init", "-q"],
            vec!["config", "user.email", "a@example.com"],
            vec!["config", "user.name", "a"],
        ] {
            assert!(std::process::Command::new("git")
                .arg("-C")
                .arg(&repo_b)
                .args(a)
                .status()
                .unwrap()
                .success());
        }
        std::fs::write(repo_b.join("b.txt"), "b\n").unwrap();
        git_main(&repo_b);
        let (a, b) = (
            ready_proj(&eng, "a", &repo_a),
            ready_proj(&eng, "b", &repo_b),
        );
        worked(&eng, 1, 1, false);
        af_run(
            &eng,
            "t1-1",
            Some(json!({"task": 1, "tasks": [1], "started": now()})),
            &[],
        );
        af_run(
            &eng,
            &format!("p{a}-2"),
            Some(json!({"group": true, "started": now()})),
            &[],
        );
        assert_eq!(eng.ready_due(holds_af), [b]);
    }

    #[test]
    fn a_command_that_hangs_holds_it_for_half_an_hour() {
        let (_d, eng, repo, ..) = given_to("af-hang");
        let p = ready_proj(&eng, "p", &repo);
        git_main(&repo);
        let put = |started: i64| {
            let _ = std::fs::remove_dir_all(eng.home.join("after-finish").join(format!("p{p}-1")));
            af_run(
                &eng,
                &format!("p{p}-1"),
                Some(json!({"group": true, "started": started})),
                &[],
            );
        };
        put(now() - (AFTER_FINISH_HOLDS - 60));
        assert!(eng.ready_due(holds_af).is_empty(), "just before 30 min");
        put(now() - (AFTER_FINISH_HOLDS + 60));
        assert_eq!(eng.ready_due(holds_af), [p], "just after 30 min");
        put(now() + 60);
        assert_eq!(eng.ready_due(holds_af), [p], "future start");
    }

    #[test]
    fn a_build_that_waits_for_its_place_gives_way_to_the_command() {
        let (dir, eng, repo, ..) = given_to("af-waits");
        drop(eng);
        let eng = crate::engine::tests::engine_in(&dir, "[machine]\ncommands = \"1\"\n");
        let p = ready_proj(&eng, "p", &repo);
        let tip = git_main(&repo);
        let (src, dst) = (eng.builds().join("s1"), eng.ready_dir(p));
        if src != dst {
            std::fs::rename(&src, &dst).unwrap();
        }
        let prev = json!({
            "commit": tip,
            "made_by": made_by(&eng.row("projects", p).unwrap()),
            "bytes": 4,
            "first_bytes": 4,
            "noted": false,
        });
        std::fs::write(dst.join(ABOUT), prev.to_string()).unwrap();
        std::fs::write(repo.join("b.txt"), "two\n").unwrap();
        git_main(&repo);
        let built = AtomicBool::new(false);
        let build = |_: &Value, _: &str, _: Option<Value>, _: check_line::Place| {
            built.store(true, Ordering::SeqCst);
            json!({"state": "made"})
        };
        // Held at start: copy_of_the_one_before is not begun.
        let af = af_run(
            &eng,
            &format!("p{p}-1"),
            Some(json!({"group": true, "started": now()})),
            &[],
        );
        eng.make_ready_with(p, holds_af, build);
        assert!(!built.load(Ordering::SeqCst) && !eng.next_ready(p).exists());
        std::fs::remove_dir_all(&af).unwrap();
        // Waiting in last_heavy_place: hold a real heavy place so make_ready_with blocks in the machine line.
        let one = || check_line::Has {
            most: 1,
            need: 0,
            free: Some(100),
            floor: None,
        };
        let busy = eng
            .check_line
            .place_of(99, (p, "busy"), "busy", &one, &|| false, &|| {})
            .unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            let t = s.spawn(|| {
                tx.send(()).unwrap();
                eng.make_ready_with(p, holds_af, build);
            });
            rx.recv().unwrap();
            let end = Instant::now() + Duration::from_secs(60);
            while eng.check_line.waiting(&one).is_empty() {
                if t.is_finished() {
                    t.join().unwrap();
                    panic!("the thread ended before waiting in the heavy line");
                }
                assert!(Instant::now() < end, "must wait first");
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(eng.next_ready(p).exists(), "copy_of_the_one_before ran");
            af_run(
                &eng,
                &format!("p{p}-2"),
                Some(json!({"group": true, "started": now()})),
                &[],
            );
            t.join().unwrap();
        });
        drop(busy);
        assert!(!built.load(Ordering::SeqCst) && !eng.next_ready(p).exists());
        assert!(eng.row("projects", p).unwrap()["ready_said"]
            .as_str()
            .unwrap_or("")
            .is_empty());
    }

    #[test]
    fn one_that_failed_while_the_command_ran_counts_as_tried() {
        let (_d, eng, repo, ..) = given_to("af-tried");
        let p = ready_proj(&eng, "p", &repo);
        let tip = git_main(&repo);
        let project = eng.row("projects", p).unwrap();
        eng.make_ready_with(p, holds_af, |_, _, _, _| {
            af_run(
                &eng,
                &format!("p{p}-1"),
                Some(json!({"group": true, "started": now()})),
                &[],
            );
            json!({"state": "failed", "why": "exit 3", "output": ""})
        });
        let said: Value = serde_json::from_str(
            eng.row("projects", p).unwrap()["ready_said"]
                .as_str()
                .unwrap_or("{}"),
        )
        .unwrap();
        assert_eq!(
            (&said["state"], &said["commit"], &said["made_by"]),
            (&json!("failed"), &json!(tip), &json!(made_by(&project)))
        );
        std::fs::remove_dir_all(eng.home.join("after-finish")).unwrap();
        assert!(
            eng.ready_due(holds_af).is_empty(),
            "not retried after command ends"
        );
    }
}
