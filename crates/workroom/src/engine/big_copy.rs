//! A task's copy of the project that has grown past what a sandbox is handed ([`Engine::copy_limits`]: with nothing
//! set, the project's own size and 4 GB), as an agent's builds make it grow. Every turn needs a sandbox, a message's, a
//! workflow's and an update's alike, so such a task could do nothing more until somebody deleted files by hand.
//!
//! It is made smaller in steps, and the copy is made once more as soon as it fits ([`Engine::copy_or_clear`]). What may
//! go is decided by `worktree::made_again`: only what git ignores and a known tool can make again with no network.
//!
//! 1. Caches that only make the next small build quicker (cargo's `incremental`, the Python tools') are deleted.
//! 2. Whole build folders are moved out of the copy, the biggest first, one at a time. They are kept for a day, or
//!    until the task ends, and the conversation has a button that puts each back ([`Engine::put_back`]). When the
//!    disk is short of room this step is left out: keeping them would fill it, and deleting them is the person's.
//! 3. Where that is not enough, nothing more goes by itself. The conversation says what is big, and offers to delete
//!    the parts git leaves out, each by its name: the person decides ([`Engine::clear_big`]).
//!
//! The same is done at a turn's end, when the work the agent leaves in its sandbox is too big to be taken back.
//! In the middle of a turn nothing is cleared: an agent whose `run_check` is refused for the size of its work copy is
//! told what is big, and deletes it itself ([`Engine::big_words`]).
//! A project's check has its own copy and its own way (`check.rs`), since all of its build output may go.

use std::ffi::OsStr;

use fence::copy::{InReport, Limits};
use fence::sys;
use worktree::made_again::{Kind, LeftOut, Tree};

use crate::copy_size::{
    beside, bytes_words, count_words, most_words, too_big, Own, MORE_IN_SETTINGS, MOST_FILES,
};
use crate::disk::disk_short;

use super::*;

/// The most parts offered to delete, and the most of the project's own named.
const OFFERED: usize = 5;
const NAMED: usize = 3;
/// The part of a limit something must take to be worth naming, and the bytes that are worth it whatever the limit is.
const WORTH_NAMING: f64 = 0.01;
const MUCH: u64 = 1 << 30;
/// From this many files on, their number is said beside their size.
const MANY_FILES: u64 = 10_000;
/// How long a build folder moved out of a task's copy is kept, and the name it has meanwhile, in a folder of its own:
/// `set-aside/tTASK/ID/folder`, beside `about.json`, which says where it was. The id is when it was moved, in
/// nanoseconds. What is moved for a task that goes on goes when the task ends, if that is sooner.
const KEPT_SECS: i64 = 24 * 3600;
const SET_ASIDE: &str = "set-aside";
const FOLDER: &str = "folder";
/// How long work that did not come out of a sandbox can still be brought back, without the last full stop. The agent's
/// copy outlives its program, but not a new sandbox: that one is filled from the task, and the old copy is put aside
/// whole, with a note that says where (`live_for`).
pub(super) const UNTIL_A_NEW_ONE: &str =
    " If Workroom restarts first, or this task gets newer files or other settings, \
    the agent starts without this work, and Workroom keeps it in a folder and says which";

/// How much of a copy's limits something takes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Size {
    bytes: u64,
    entries: u64,
}

impl Size {
    /// The part of the limit it comes closest to.
    fn share(self, limits: &Limits) -> f64 {
        let of = |n: u64, most: u64| n as f64 / most.max(1) as f64;
        of(self.bytes, limits.max_bytes).max(of(self.entries, limits.max_files))
    }

    fn worth_naming(self, limits: &Limits) -> bool {
        self.bytes >= MUCH || self.share(limits) >= WORTH_NAMING
    }

    fn words(self) -> String {
        if self.entries >= MANY_FILES {
            format!(
                "{}, {} files",
                bytes_words(self.bytes),
                count_words(self.entries)
            )
        } else {
            bytes_words(self.bytes)
        }
    }
}

impl Size {
    /// For a person: how much it is of what there is too much of, bytes or files.
    fn part(self, by_files: bool) -> String {
        if by_files {
            format!("{} files", count_words(self.entries))
        } else {
            bytes_words(self.bytes)
        }
    }

    /// Is the number of files the only limit it is over? A person is told of that number only then.
    fn by_files(self, limits: &Limits) -> bool {
        self.entries > limits.max_files && self.bytes <= limits.max_bytes
    }

    /// For a person: how much it is, and the most an agent can work with.
    fn too_much(self, limits: &Limits) -> String {
        let by_files = self.by_files(limits);
        let (is, most) = (
            self.part(by_files),
            Size {
                bytes: limits.max_bytes,
                entries: limits.max_files,
            }
            .part(by_files),
        );
        if self.share(limits) <= 1.0 {
            // The third limit: the length of all the names together.
            "made of more long file names than an agent can work with".to_string()
        } else if is == most {
            format!("a little over {most}, and that is the most an agent can work with")
        } else {
            format!("{is}, and {most} is the most an agent can work with")
        }
    }
}

/// The size of what is at `rel` below `top`, as a copy counts it: every entry, and each file's bytes, a second name
/// of a file (a hard link) again. No link is followed; git's own data is not counted, nor what `skip` names.
fn measure(top: &Path, rel: &str, skip: &HashSet<&str>) -> Size {
    let mut size = Size::default();
    let mut open = vec![rel.to_string()];
    while let Some(rel) = open.pop() {
        let at = top.join(&rel);
        let Ok(meta) = std::fs::symlink_metadata(&at) else {
            continue;
        };
        if !rel.is_empty() {
            size.entries += 1;
        }
        if meta.is_file() {
            size.bytes += meta.len();
        } else if meta.is_dir() {
            for name in std::fs::read_dir(&at).into_iter().flatten().flatten() {
                let name = name.file_name().to_string_lossy().into_owned();
                let child = if rel.is_empty() {
                    name.clone()
                } else {
                    format!("{rel}/{name}")
                };
                if !fence::copy::is_git_folder(&name) && !skip.contains(child.as_str()) {
                    open.push(child);
                }
            }
        }
    }
    size
}

/// A path as a person reads it: a folder with a `/` at its end.
fn shown(top: &Path, rel: &str) -> String {
    let folder = std::fs::symlink_metadata(top.join(rel)).is_ok_and(|m| m.is_dir());
    format!("{rel}{}", if folder { "/" } else { "" })
}

/// Delete the file or folder at `rel` below `top`. No link is followed, on the way there or inside it, so nothing
/// outside `top` can go, also while a program of the agent's changes the folder.
pub(super) fn delete(top: &Path, rel: &str) -> Result<(), String> {
    if let Some(why) = fence::copy::path_refusal(rel) {
        return Err(why.to_string());
    }
    let at = top.join(rel);
    let (Some(parent), Some(name)) = (at.parent(), at.file_name()) else {
        return Err("not a path below the copy".into());
    };
    let said = |e: std::io::Error| e.to_string();
    let parent = sys::open_dir_readable(parent).map_err(said)?;
    let name: &OsStr = name;
    match sys::meta_at(&parent, name).map_err(said)?.map(|m| m.kind) {
        Some(sys::Kind::Dir) => {
            let folder = sys::open_dir_readable(&at).map_err(said)?;
            fence::remove::empty_dir(&folder).map_err(said)?;
            sys::rmdir_at(&parent, name).map_err(said)
        }
        Some(_) => sys::unlink_at(&parent, name).map_err(said),
        None => Err("it is not there any more".into()),
    }
}

/// What can be deleted at a person's word: all that git leaves out of a commit, and build output a task's commits
/// leave out without a rule.
fn clearable(tree: Tree) -> Result<Vec<LeftOut>, String> {
    let mut found: Vec<LeftOut> = tree
        .left_out()?
        .into_iter()
        .filter(|l| tree.wholly_left_out(&l.path))
        .collect();
    found.extend(tree.build_output_without_a_rule()?);
    Ok(found)
}

/// What was made in a task and is part of its work, by a page's name for it, beside those of [`kind_word`].
const MADE: &str = "made";

/// What the task made since the commit its change is counted from (`Tree::made_since`).
fn made_in(task: &Value, tree: Tree) -> Vec<String> {
    match task["base_sha"].as_str() {
        Some(base) if !base.is_empty() => tree.made_since(base).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Has the person's own folder every file at `rel` below `top` too, by its name and size? Only then may they be told
/// that nothing is lost with it.
fn also_in(folder: &Path, top: &Path, rel: &str) -> bool {
    let mut open = vec![PathBuf::from(rel)];
    let mut files = 0;
    while let Some(rel) = open.pop() {
        let Ok(here) = std::fs::symlink_metadata(top.join(&rel)) else {
            return false;
        };
        if here.is_dir() {
            let Ok(inside) = std::fs::read_dir(top.join(&rel)) else {
                return false;
            };
            open.extend(inside.flatten().map(|e| rel.join(e.file_name())));
        } else {
            files += 1;
            if !std::fs::symlink_metadata(folder.join(&rel))
                .is_ok_and(|m| m.file_type() == here.file_type() && m.len() == here.len())
            {
                return false;
            }
        }
    }
    files > 0
}

/// The names right below `rel` in `top`, as paths below `top`.
fn inside(top: &Path, rel: &str) -> Vec<String> {
    std::fs::read_dir(top.join(rel))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !fence::copy::is_git_folder(n))
        .map(|n| {
            if rel.is_empty() {
                n
            } else {
                format!("{rel}/{n}")
            }
        })
        .collect()
}

/// The biggest of a copy's files that `skip` does not name, the biggest first. A folder that holds nearly all of it says
/// little: what is in it is named instead.
fn biggest_own(top: &Path, skip: &HashSet<&str>, limits: &Limits) -> Vec<(String, Size)> {
    let mut at = String::new();
    loop {
        let mut all: Vec<(String, Size)> = inside(top, &at)
            .into_iter()
            .filter(|rel| !skip.contains(rel.as_str()))
            .map(|rel| {
                let size = measure(top, &rel, skip);
                (rel, size)
            })
            .collect();
        all.sort_by(|a, b| b.1.share(limits).total_cmp(&a.1.share(limits)));
        let whole: f64 = all.iter().map(|(_, s)| s.share(limits)).sum();
        let into = all.first().filter(|(rel, size)| {
            size.share(limits) > 0.9 * whole
                && std::fs::symlink_metadata(top.join(rel)).is_ok_and(|m| m.is_dir())
                // One folder of many small files is the thing to name.
                && inside(top, rel)
                    .iter()
                    .any(|c| measure(top, c, skip).share(limits) >= 0.1)
        });
        if let Some((rel, _)) = into {
            at = rel.clone();
            continue;
        }
        all.retain(|(_, size)| size.worth_naming(limits));
        all.truncate(NAMED);
        return all;
    }
}

/// What is in `work` and not in `worktree`, or with another size there: the highest folders that are new, and files.
fn new_in(work: &Path, worktree: &Path, limits: &Limits) -> Vec<(String, Size)> {
    let none = HashSet::new();
    let mut open = inside(work, "");
    let mut new = Vec::new();
    while let Some(rel) = open.pop() {
        let Ok(here) = std::fs::symlink_metadata(work.join(&rel)) else {
            continue;
        };
        match std::fs::symlink_metadata(worktree.join(&rel)) {
            Ok(had) if had.is_dir() && here.is_dir() => open.extend(inside(work, &rel)),
            Ok(had) if had.is_file() && here.is_file() && had.len() == here.len() => {}
            _ => {
                let size = measure(work, &rel, &none);
                new.push((rel, size));
            }
        }
    }
    new.sort_by(|a, b| b.1.share(limits).total_cmp(&a.1.share(limits)));
    new.retain(|(_, size)| size.worth_naming(limits));
    new.truncate(NAMED);
    new
}

/// Files and folders with their sizes, for a person: `Videos/ (5 GB) and notes.mov (1 GB)`.
fn named(top: &Path, all: &[(String, Size)], by_files: bool) -> String {
    let words: Vec<String> = all
        .iter()
        .map(|(rel, size)| format!("{} ({})", shown(top, rel), size.part(by_files)))
        .collect();
    match words.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, before)) => format!("{} and {last}", before.join(", ")),
        None => String::new(),
    }
}

fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Built => "built",
        Kind::Downloads => "downloads",
        Kind::Mixed => "mixed",
        Kind::Other => "other",
    }
}

/// The first few of what went, each with its size.
fn list_of(gone: &[(String, Size)]) -> String {
    let mut names: Vec<String> = gone
        .iter()
        .take(OFFERED)
        .map(|(rel, size)| format!("{rel}/ ({})", size.words()))
        .collect();
    if gone.len() > OFFERED {
        names.push(format!("and {} smaller", gone.len() - OFFERED));
    }
    names.join(", ")
}

/// Folders with their sizes, the biggest first.
fn sized(top: &Path, found: Vec<String>, limits: &Limits) -> Vec<(String, Size)> {
    let none = HashSet::new();
    let mut all: Vec<(String, Size)> = found
        .into_iter()
        .map(|rel| {
            let size = measure(top, &rel, &none);
            (rel, size)
        })
        .collect();
    all.sort_by(|a, b| b.1.share(limits).total_cmp(&a.1.share(limits)));
    all
}

fn fits(top: &Path, limits: &Limits) -> bool {
    measure(top, "", &HashSet::new()).share(limits) <= 1.0
}

/// Move the folder at `rel` below `top` into `kept`, a new folder on the same disk. No link is followed. `ended`: its
/// task has ended already, so it is kept for the whole day all the same.
fn set_aside(top: &Path, rel: &str, kept: &Path, ended: bool) -> Result<(), String> {
    if let Some(why) = fence::copy::path_refusal(rel) {
        return Err(why.to_string());
    }
    let at = top.join(rel);
    let (Some(parent), Some(name)) = (at.parent(), at.file_name()) else {
        return Err("not a path below the copy".into());
    };
    crate::fsutil::private_dir(kept)?;
    let about = json!({"path": rel, "ended": ended}).to_string();
    let moved = std::fs::write(kept.join("about.json"), about)
        .and_then(|()| {
            sys::rename_new_at(
                sys::open_dir_readable(parent)?,
                name,
                sys::open_dir_readable(kept)?,
                OsStr::new(FOLDER),
            )
        })
        .map_err(|e| e.to_string());
    if moved.is_err() {
        let _ = std::fs::remove_file(kept.join("about.json"));
        let _ = std::fs::remove_dir(kept);
    }
    moved
}

/// Move the folder kept in `kept` back to `rel` below `top`, unless something is there now. Folders on the way that
/// are gone are made again; no link is followed.
fn move_back(top: &Path, rel: &str, kept: &Path) -> Result<(), String> {
    if let Some(why) = fence::copy::path_refusal(rel) {
        return Err(why.to_string());
    }
    let at = top.join(rel);
    let (Some(parent), Some(name)) = (at.parent(), at.file_name()) else {
        return Err("not a path below the copy".into());
    };
    let taken = |at: &Path| format!("something else is at {} now", at.display());
    if std::fs::symlink_metadata(&at).is_ok() {
        return Err(taken(Path::new(rel)));
    }
    let mut way = top.to_path_buf();
    for part in Path::new(rel).parent().into_iter().flatten() {
        way.push(part);
        match std::fs::symlink_metadata(&way) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(taken(way.strip_prefix(top).unwrap_or(&way))),
            Err(_) => std::fs::create_dir(&way).map_err(|e| e.to_string())?,
        }
    }
    sys::open_dir_readable(kept)
        .and_then(|from| {
            sys::rename_new_at(
                from,
                OsStr::new(FOLDER),
                sys::open_dir_readable(parent)?,
                name,
            )
        })
        .map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(kept.join("about.json"));
    let _ = std::fs::remove_dir(kept);
    Ok(())
}

impl Engine {
    /// Refuse to copy a big project where the disk has no room for one: a full disk stops Workroom and more. One no
    /// bigger than what is built beside a project fits in the room that is looked after anyway (`disk_room.rs`).
    pub(super) fn room_for_a_copy(&self, own: Option<Own>) -> R<()> {
        let own = own.map_or(0, |own| own.bytes);
        let short = || crate::disk::free_now(&self.home).is_some() && disk_short(&self.home, own);
        if own <= beside().max_bytes || !short() {
            return Ok(());
        }
        Err(no(
            409,
            format!(
                "the agent could not start: it needs a copy of your project, which is {}, and the disk with \
                 Workroom's data has too little room for one. Make room on that disk, then try again",
                bytes_words(own)
            ),
        ))
    }

    /// Fill the sandbox's work copy from the task's worktree. A copy that is too big is made smaller first; one that
    /// is too big still is refused, and the conversation says what is big.
    pub(super) fn hand_in_or_clear(
        &self,
        fence: &mut Session,
        task: &Value,
        sid: i64,
        worktree: &Path,
    ) -> R<InReport> {
        // Where the disk can share a file's blocks the sandbox's copy takes no room.
        if !crate::disk::shares_blocks(fence.work_copy()) {
            self.room_for_a_copy(Own::at(worktree))?;
        }
        fence.set_limits(self.copy_limits(worktree));
        // What was copied until a refusal goes, whatever comes next: it is gigabytes, and a copy starts from nothing.
        let mut hand_in = || {
            fence.hand_in(worktree).inspect_err(|_| {
                let _ = sys::open_dir_readable(fence.work_copy())
                    .and_then(|top| fence::remove::empty_dir(&top));
            })
        };
        let first = hand_in();
        if first.as_ref().is_err_and(|e| too_big(&e.to_string())) {
            self.emit_passing(
                task["id"].as_i64().unwrap_or(0),
                "preparing",
                json!({"text": "This task's copy of your project is too big for the agent: looking for what can be cleared"}),
            );
        }
        let tree = Tree {
            worktree,
            copy: None,
        };
        self.copy_or_clear(task, sid, tree, first, hand_in)
            .map_err(|e| match e.to_string() {
                why if too_big(&why) => self.say_too_big(task, sid, worktree),
                why => no(
                    500,
                    format!("the worktree could not be handed to the sandbox: {why}"),
                ),
            })
    }

    /// What copying `tree` gave (`last`), or, when that was refused for its size, what copying it `again` gives once
    /// it is smaller: its caches deleted, then, while it does not fit, its build folders moved aside, the biggest
    /// first. The conversation and the record say what went.
    pub(super) fn copy_or_clear<T, E: std::fmt::Display>(
        &self,
        task: &Value,
        sid: i64,
        tree: Tree,
        mut last: Result<T, E>,
        mut again: impl FnMut() -> Result<T, E>,
    ) -> Result<T, E> {
        let refused = |r: &Result<T, E>| r.as_ref().is_err_and(|e| too_big(&e.to_string()));
        // Without the task it is not known what must stay (`kept_out_by_workroom`).
        let Some(task_id) = task["id"].as_i64().filter(|_| refused(&last)) else {
            return last;
        };
        let top = tree.copy.unwrap_or(tree.worktree);
        let kept = self.kept_out_by_workroom(task);
        let (mut gone, mut aside, mut left) = (Vec::new(), Vec::new(), Vec::new());
        let limits = self.copy_limits(tree.worktree);
        let looked = |found: Result<Vec<String>, String>| {
            sized(
                top,
                found.unwrap_or_else(|e| {
                    self.tell_failed(
                        task_id,
                        sid,
                        &format!("Old build files could not be looked for in this task's copy of the project: {e}"),
                    );
                    Vec::new()
                }),
                &limits,
            )
        };
        for (rel, size) in looked(tree.caches(&kept)) {
            match delete(top, &rel) {
                Ok(()) => gone.push((rel, size)),
                Err(e) => left.push(format!("{rel}/ ({e})")),
            }
        }
        if !gone.is_empty() && fits(top, &limits) {
            last = again();
        }
        if refused(&last) {
            for (rel, size) in looked(tree.build_folders(&kept)) {
                if disk_short(&self.home, size.bytes) {
                    break;
                }
                match self.keep_a_day(task_id, top, &rel, false) {
                    Ok(id) => aside.push((id, (rel, size))),
                    Err(e) => {
                        left.push(format!("{rel}/ ({e})"));
                        continue;
                    }
                }
                if fits(top, &limits) {
                    last = again();
                    if !refused(&last) {
                        break;
                    }
                }
            }
        }
        self.say_cleared(task_id, sid, &gone, &aside, &left);
        last
    }

    /// Move a build folder out of a task's copy, to be kept for a day ([`set_aside`]). Returns the id to put it back by.
    pub(super) fn keep_a_day(
        &self,
        task_id: i64,
        top: &Path,
        rel: &str,
        ended: bool,
    ) -> Result<String, String> {
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
            .to_string();
        set_aside(top, rel, &self.kept_aside(task_id, &id), ended).map(|()| id)
    }

    /// Where a build folder moved out of a task's copy is kept: on the disk its copy is on.
    fn kept_aside(&self, task_id: i64, id: &str) -> PathBuf {
        self.home
            .join(SET_ASIDE)
            .join(format!("t{task_id}"))
            .join(id)
    }

    /// Say in the conversation and the record what went from a task's copy: what was deleted (`gone`), what was moved
    /// aside, each with its id, and what could not be (`left`).
    fn say_cleared(
        &self,
        task_id: i64,
        sid: i64,
        gone: &[(String, Size)],
        aside: &[(String, (String, Size))],
        left: &[String],
    ) {
        if !left.is_empty() {
            self.tell_failed(
                task_id,
                sid,
                &format!(
                    "Old build files that could not be cleared: {}",
                    left.join(", ")
                ),
            );
        }
        if gone.is_empty() && aside.is_empty() {
            return;
        }
        let moved: Vec<(String, Size)> = aside.iter().map(|(_, m)| m.clone()).collect();
        let mut did = Vec::new();
        if !gone.is_empty() {
            did.push(format!(
                "deleted files that only made the next build quicker: {}",
                list_of(gone)
            ));
        }
        if !moved.is_empty() {
            did.push(format!(
                "moved old build files out of it: {}",
                list_of(&moved)
            ));
        }
        let mut text = format!(
            "This task's copy of your project had grown too big for the agent, so Workroom {}. The next build makes them \
             again, so it takes longer. Everything else is as it was.",
            did.join(", and ")
        );
        if !moved.is_empty() {
            text.push_str(
                " What was moved is kept for one day, or until this task ends if that is sooner, and can be put back.",
            );
        }
        let paths: Vec<&String> = gone.iter().chain(&moved).map(|(rel, _)| rel).collect();
        let items: Vec<Value> = aside
            .iter()
            .map(|(id, (rel, size))| {
                json!({"id": id, "path": rel, "shown": format!("{rel}/"), "size": size.words()})
            })
            .collect();
        let bytes: u64 = gone.iter().chain(&moved).map(|(_, s)| s.bytes).sum();
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": text, "cleared": paths, "set_aside": items}),
        );
        self.note(
            task_id,
            "workroom",
            "work.cleared",
            json!({"session": sid, "paths": paths, "bytes": bytes,
                "kept": moved.iter().map(|(rel, _)| rel).collect::<Vec<_>>()}),
        );
    }

    /// What is big in a work copy, in plain words, for an agent that can delete it itself: the caches and the build
    /// folders a build makes again, then what else git leaves out, with why it is not among those.
    pub(super) fn big_words(&self, task: &Value, tree: Tree) -> String {
        let limits = self.copy_limits(tree.worktree);
        let top = tree.copy.unwrap_or(tree.worktree);
        let kept = self.kept_out_by_workroom(task);
        let worth = |mut all: Vec<(String, Size)>| {
            all.retain(|(_, size)| size.worth_naming(&limits));
            all
        };
        let caches = worth(sized(top, tree.caches(&kept).unwrap_or_default(), &limits));
        let folders = worth(sized(
            top,
            tree.build_folders(&kept).unwrap_or_default(),
            &limits,
        ));
        let known: HashSet<&str> = caches
            .iter()
            .chain(&folders)
            .map(|(rel, _)| rel.as_str())
            .collect();
        let mut other: Vec<(Size, String)> = clearable(tree)
            .unwrap_or_default()
            .iter()
            .filter(|l| !known.contains(l.path.as_str()))
            .map(|l| {
                let size = measure(top, &l.path, &known);
                let why = match l.kind {
                    Kind::Downloads => ", holds downloaded files",
                    Kind::Mixed => ", may hold files that no build makes again",
                    Kind::Built | Kind::Other => "",
                };
                let path = shown(top, &l.path);
                (size, format!("{path} ({}{why})", size.words()))
            })
            .filter(|(size, _)| size.worth_naming(&limits))
            .collect();
        other.sort_by(|a, b| b.0.share(&limits).total_cmp(&a.0.share(&limits)));
        other.truncate(OFFERED);
        let mut text = format!(
            "it is {}, and a sandbox takes at most {}.",
            measure(top, "", &HashSet::new()).words(),
            most_words(&limits)
        );
        if !caches.is_empty() {
            text.push_str(&format!(
                " Caches that only make the next build quicker: {}.",
                list_of(&caches)
            ));
        }
        if !folders.is_empty() {
            text.push_str(&format!(
                " Whole build folders, which a build makes again: {}.",
                list_of(&folders)
            ));
        }
        if !other.is_empty() {
            let list: Vec<String> = other.into_iter().map(|(_, words)| words).collect();
            text.push_str(&format!(
                " What else git ignores and is big: {}.",
                list.join(", ")
            ));
        }
        text
    }

    /// Say in the conversation that a task's copy is too big and what the person can do about it, and give the refusal
    /// for whoever asked for the turn. The words are for someone who may know nothing of git or of builds; the rest is
    /// under Details. What to do is said only where it works (`flow_big_copy.py` does each): a task starts from a copy
    /// of the project's folder, so files taken out there leave this task's copy at the next start or update, and are
    /// not in the next task's either, while a smaller file in this task's copy helps this task alone.
    fn say_too_big(&self, task: &Value, sid: i64, worktree: &Path) -> Refusal {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .unwrap_or(Value::Null);
        let folder = PathBuf::from(project.folder());
        let limits = self.copy_limits(worktree);
        let tree = Tree {
            worktree,
            copy: None,
        };
        let none = HashSet::new();
        let total = measure(worktree, "", &none);
        let by_files = total.by_files(&limits);
        let mut offered: Vec<(String, Size, &str)> = clearable(tree)
            .unwrap_or_default()
            .into_iter()
            .map(|l| (l.path, kind_word(l.kind)))
            .chain(made_in(task, tree).into_iter().map(|path| (path, MADE)))
            .map(|(path, kind)| {
                let size = measure(worktree, &path, &none);
                (path, size, kind)
            })
            .collect();
        let not_own: Vec<String> = offered.iter().map(|(path, ..)| path.clone()).collect();
        let own = biggest_own(
            worktree,
            &not_own.iter().map(String::as_str).collect(),
            &limits,
        );
        offered.retain(|(_, size, _)| size.worth_naming(&limits));
        offered.sort_by(|a, b| b.1.share(&limits).total_cmp(&a.1.share(&limits)));
        offered.truncate(OFFERED);
        let without = Size {
            bytes: total
                .bytes
                .saturating_sub(offered.iter().map(|(_, s, _)| s.bytes).sum()),
            entries: total
                .entries
                .saturating_sub(offered.iter().map(|(_, s, _)| s.entries).sum()),
        };
        let enough = !offered.is_empty() && without.share(&limits) <= 1.0;

        let kept = kept::is_kept(&project);
        let base = project.base_branch();
        let new = task["state"] == TaskState::New;
        const START: &str = "press “Start the agent” again";
        let again = words_kept::go_on(if new {
            START
        } else {
            "send your message again"
        });
        let newest = match (new, kept) {
            // Only that brings what is new in the project into a copy no agent worked in (`newest_for_start`).
            (true, _) => START.to_string(),
            (false, true) => {
                format!("press “Bring in my newest files” in this task's details, and {again}")
            }
            (false, false) => {
                format!("press “Update from {base}” in this task's details, and {again}")
            }
        };
        let lead = format!(
            "The agent could not start, because this task's copy of your project is too big. It is {}. None of your own \
             files were changed.",
            total.too_much(&limits)
        );
        let mut ways = Vec::new();
        if enough {
            ways.push(format!(
                "Remove what this task does not need with the buttons below, then {again}."
            ));
        } else {
            let mut way = if kept {
                format!("Move big files this task does not need out of your project folder, then {newest}.")
            } else {
                format!("Take big files this task does not need out of the project (Details says how), then {newest}.")
            };
            if !own.is_empty() {
                way.push_str(&format!(
                    " The biggest: {}.",
                    named(worktree, &own, by_files)
                ));
            }
            way.push_str(" Your next tasks will be smaller too.");
            ways.push(way);
            if kept {
                ways.push(
                    "Or add only the folder this task needs as a project of its own, and make the task there."
                        .to_string(),
                );
            }
            // More files are allowed with more bytes, up to an end of its own.
            if !by_files || limits.max_files < MOST_FILES {
                ways.push(format!(
                    "Or allow more, with {MORE_IN_SETTINGS}, then {again}."
                ));
            }
            if !offered.is_empty() {
                ways.push(
                    "The buttons below remove files from this task's copy. That helps, but is not enough by itself."
                        .to_string(),
                );
            }
        }

        let mut details = format!(
            "An agent works in a sandbox, which takes at most {} here.\nThis task's copy: {}, {} files, in {}",
            most_words(&limits),
            bytes_words(total.bytes),
            count_words(total.entries),
            worktree.display()
        );
        if !kept && !enough {
            details.push_str(&format!(
                "\nA task starts from what is committed on {base}: move the files out of the repository, or remove them \
                 from git, and commit that on {base}."
            ));
        }
        let folders = tree
            .build_folders(&self.kept_out_by_workroom(task))
            .unwrap_or_default();
        if sized(worktree, folders, &limits)
            .first()
            .is_some_and(|(_, size)| disk_short(&self.home, size.bytes))
        {
            details.push_str(
                "\nThe disk is short of room, so Workroom moved no build folder aside by itself.",
            );
        }
        let items: Vec<Value> = offered
            .iter()
            .map(|(rel, size, kind)| {
                json!({"path": rel, "shown": shown(worktree, rel), "size": size.part(by_files), "kind": kind,
                    "in_folder": also_in(&folder, worktree, rel)})
            })
            .collect();
        // `text` is all of it in one, for who reads the conversation without the page.
        let text = format!("{lead} {}", ways.join(" "));
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": text, "lead": lead, "ways": ways, "output": details, "error": true, "too_big": items}),
        );
        self.note(
            task_id,
            "workroom",
            "work.problem",
            json!({"session": sid, "what": "too big", "bytes": total.bytes, "files": total.entries,
                "why": clip(&text, 1000)}),
        );
        no(
            409,
            format!(
                "the agent could not start: this task's copy of your project is too big ({}). The conversation says what \
                 you can do",
                total.part(by_files)
            ),
        )
    }

    /// What to say when a turn's work is too big to be brought into the task (`work`: the agent's copy): the words for
    /// the person, and what stands under Details.
    pub(super) fn not_taken_back(
        &self,
        worktree: &Path,
        work: &Path,
        why: &str,
    ) -> (String, String) {
        let limits = self.copy_limits(worktree);
        let total = measure(work, "", &HashSet::new());
        let new = new_in(work, worktree, &limits);
        let mut text = format!(
            "The agent's work could not be brought into this task, because its copy of your project has grown too big. \
             It is {}.",
            total.too_much(&limits)
        );
        if !new.is_empty() {
            text.push_str(&format!(
                " The biggest new files: {}.",
                named(work, &new, total.by_files(&limits))
            ));
        }
        text.push_str(
            " Nothing is deleted. Tell the agent in your next message what to remove or make smaller.",
        );
        text.push_str(UNTIL_A_NEW_ONE);
        let details = format!(
            "The work could not be brought out of the sandbox: {why}\nIt is still in the sandbox's work copy: {}",
            work.display()
        );
        (text, details)
    }

    /// Delete one of the big parts a task's conversation offered, at the person's word. Only what git leaves out of
    /// every commit now or what this task made, whatever was offered before, and only while no turn runs. What the task
    /// made was part of its work: that it is gone is committed at once.
    pub fn clear_big(&self, task_id: i64, body: &Value) -> R<Value> {
        let path = body["path"].as_str().unwrap_or("").to_string();
        if path.is_empty() {
            return Err(no(400, "path names what to delete, as the task said it"));
        }
        let held = self.starting.of(task_id);
        let worktree = self.copy_at_rest(task_id, false)?;
        // Gigabytes take a while to go: other tasks go on meanwhile, and whatever is about this one waits.
        // A restart waits for it too, as for a start.
        let mut start = self.starting.start(task_id, held);
        let done = start.apart(|| {
            let tree = Tree {
                worktree: &worktree,
                copy: None,
            };
            let found = clearable(tree).map_err(|e| no(500, e))?;
            let task = self.row("tasks", task_id)?;
            // Of the task's own work only what is big enough to have been offered.
            let made = made_in(&task, tree).contains(&path)
                && measure(&worktree, &path, &HashSet::new())
                    .worth_naming(&self.copy_limits(&worktree));
            if !made && !found.iter().any(|l| l.path == path) {
                return Err(no(
                    409,
                    format!("{path} was not removed: it is not there any more, or it is one of your project's own files"),
                ));
            }
            let (name, size) = (
                shown(&worktree, &path),
                measure(&worktree, &path, &HashSet::new()),
            );
            // A sandbox made meanwhile holds a copy of it, which would come back with the next turn's work.
            self.drop_task_lives(task_id);
            delete(&worktree, &path)
                .map_err(|e| no(500, format!("{name} could not be removed: {e}")))?;
            if made {
                // Uncommitted it would still be settled at the next turn's end.
                match self.commit_rest(task_id, 0, &worktree, "removed at the person's word") {
                    Ok(Some(sha)) => {
                        self.db(|c| {
                            db::exec(
                                c,
                                "UPDATE tasks SET head_sha = ?1 WHERE id = ?2",
                                params![sha, task_id],
                            )
                        })?;
                    }
                    Ok(None) => {}
                    Err(e) => self.tell_failed(
                        task_id,
                        0,
                        &format!("{name} is removed, but that could not be saved with the work yet: {e}"),
                    ),
                }
            }
            Ok((name, size, measure(&worktree, "", &HashSet::new())))
        });
        let (name, size, left) = done?;
        self.happened(
            "person",
            "work.cleared",
            &subject(task_id),
            json!({"paths": [path], "bytes": size.bytes}),
        );
        let limits = self.copy_limits(&worktree);
        let fits = left.share(&limits) <= 1.0;
        let next = if fits {
            format!(
                "It is small enough for the agent now: {}.",
                self.goes_on_where_kept(task_id)
                    .unwrap_or("send your message again, or press again what you pressed")
            )
        } else {
            format!(
                "It is still too big: {}. What else you can do is said above.",
                left.too_much(&limits)
            )
        };
        self.emit(
            task_id,
            0,
            "note",
            json!({
                "text": format!("You removed {name} ({}) from this task's copy of your project. {next}", size.words()),
                "cleared": [path],
                "fits": fits,
            }),
        );
        Ok(json!({"ok": true, "fits": fits}))
    }

    /// The task's copy of the project, for the person to change what is in it: only of a task that goes on (`or_finished`:
    /// or is finished, and its copy stayed), and only while no turn runs. The caller holds the gate.
    fn copy_at_rest(&self, task_id: i64, or_finished: bool) -> R<PathBuf> {
        let task = self.row("tasks", task_id)?;
        let finished = task["state"] == TaskState::Merged || task["state"] == TaskState::Done;
        if TaskState::is_closed(&task) && !(or_finished && finished) {
            return Err(no(409, "this task has ended"));
        }
        if self.running_session(task_id)?.is_some() {
            return Err(no(
                409,
                "a turn is running in this task; wait for it or stop it first",
            ));
        }
        let worktree = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if !worktree.is_dir() {
            return Err(no(409, "this task has no work copy"));
        }
        Ok(worktree)
    }

    /// Put a build folder that was moved aside back where it was, at the person's word. When the copy would be too big
    /// again, or something is at that place now, nothing changes and the refusal says so.
    pub fn put_back(&self, task_id: i64, body: &Value) -> R<Value> {
        let id = body["id"].as_str().unwrap_or("");
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err(no(400, "id names what to put back, as the task said it"));
        }
        let held = self.starting.of(task_id);
        let worktree = self.copy_at_rest(task_id, true)?;
        let kept = self.kept_aside(task_id, id);
        let path = std::fs::read_to_string(kept.join("about.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|a| a["path"].as_str().map(str::to_string))
            .ok_or_else(|| {
                no(
                    409,
                    "it is not kept any more: the next build makes it again",
                )
            })?;
        let mut start = self.starting.start(task_id, held);
        let none = HashSet::new();
        let (size, now) =
            start.apart(|| (measure(&kept, FOLDER, &none), measure(&worktree, "", &none)));
        let after = Size {
            bytes: size.bytes + now.bytes,
            entries: size.entries + now.entries,
        };
        let not = |why: String| no(409, format!("{path}/ was not put back: {why}"));
        if std::fs::symlink_metadata(worktree.join(&path)).is_ok() {
            return Err(not(format!("something else is at {path} now")));
        }
        // No agent works in the copy of a finished task.
        let ended = TaskState::is_closed(&self.row("tasks", task_id)?);
        let limits = self.copy_limits(&worktree);
        if !ended && after.share(&limits) > 1.0 {
            return Err(not(format!(
                "with it this task's copy of your project would be too big for the agent again ({})",
                after.part(after.by_files(&limits))
            )));
        }
        // A sandbox made meanwhile lacks it: the next turn's is filled anew.
        self.drop_task_lives(task_id);
        // The gate is held here, so the look that lets old ones go (`forget_set_aside`) is not at it.
        move_back(&worktree, &path, &kept).map_err(not)?;
        self.happened(
            "person",
            "work.put_back",
            &subject(task_id),
            json!({"paths": [path], "bytes": size.bytes}),
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({
                "text": format!("You put {path}/ ({}) back into this task's copy of your project.", size.words()),
                "put_back": id,
            }),
        );
        Ok(json!({"ok": true}))
    }

    /// Let go of the build folders moved aside a day ago, and of those whose task has ended since.
    pub(super) fn forget_set_aside(&self, now: i64) {
        let below = |dir: &Path| {
            std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| (e.path(), e.file_name().to_string_lossy().into_owned()))
                .collect::<Vec<_>>()
        };
        for (of_task, name) in below(&self.home.join(SET_ASIDE)) {
            let Some(task_id) = name.strip_prefix('t').and_then(|n| n.parse().ok()) else {
                continue;
            };
            let _one_at_a_time = self.starting.any();
            let ended = self
                .row("tasks", task_id)
                .is_ok_and(|t| TaskState::is_closed(&t));
            for (kept, id) in below(&of_task) {
                let since = id.parse::<u128>().map_or(0, |n| (n / 1_000_000_000) as i64);
                let whole_day = || {
                    std::fs::read_to_string(kept.join("about.json"))
                        .ok()
                        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                        .is_some_and(|a| a["ended"] == true)
                };
                if now - since >= KEPT_SECS || (ended && !whole_day()) {
                    self.remove_aside(&kept, &name);
                }
            }
            // Goes once it is empty.
            let _ = std::fs::remove_dir(&of_task);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use testdir::TestDir;

    #[test]
    fn a_copy_over_the_sandbox_limits_is_known_by_the_sandbox_words() {
        // The words come from a copy itself, in and out, so a change of them there is seen here.
        let temp = TestDir::new("workroom-big-copy", "words");
        let (host, work) = (temp.join("host"), temp.join("work"));
        std::fs::create_dir_all(host.join("a/b")).unwrap();
        std::fs::write(host.join("a/b/file"), "more than four").unwrap();
        let wide = Limits::default();
        for limits in [
            Limits {
                max_bytes: 4,
                ..wide
            },
            Limits {
                max_files: 2,
                ..wide
            },
            Limits {
                max_files: 0,
                ..wide
            },
            Limits {
                max_name_bytes: 3,
                ..wide
            },
        ] {
            let _ = std::fs::remove_dir_all(&work);
            std::fs::create_dir(&work).unwrap();
            let said = |e: fence::copy::Error| match e {
                fence::copy::Error::Refused(why) | fence::copy::Error::PartWay(why) => why,
            };
            let why = said(fence::copy::copy_in(&host, &work, &limits).unwrap_err());
            assert!(too_big(&why), "in: {why}");
            let _ = std::fs::remove_dir_all(&work);
            std::fs::create_dir(&work).unwrap();
            let why = said(fence::copy::copy_out(&host, &work, None, &limits, None).unwrap_err());
            assert!(too_big(&why), "out: {why}");
        }
        // As a real check ended, its kept cargo output past 4 GiB.
        assert!(too_big(
            "the commit could not be handed to the sandbox: refused: cannot copy \"target/debug/incremental/w-1/dep-graph.bin\": more bytes than this copy may carry"
        ));
        assert!(!too_big("the sandbox could not be made: no bwrap"));
        assert!(!too_big("the check failed"));
    }

    #[test]
    fn a_person_is_told_the_limit_that_was_met_and_no_other() {
        const GB: u64 = 1 << 30;
        let limits = Limits::default();
        let said = |bytes, entries| Size { bytes, entries }.too_much(&limits);
        assert_eq!(bytes_words(4 * GB), "4 GB");
        assert_eq!(bytes_words(10 * GB), "10 GB");
        assert_eq!(bytes_words(61 * GB / 10), "6.1 GB");
        assert_eq!(
            said(6 * GB, 150_000),
            "6 GB, and 4 GB is the most an agent can work with"
        );
        assert_eq!(
            said(GB, 240_000),
            "240,000 files, and 200,000 files is the most an agent can work with"
        );
        assert_eq!(
            said(4 * GB + 1, 9),
            "a little over 4 GB, and that is the most an agent can work with"
        );
        assert!(said(GB, 9).contains("long file names"));
    }

    #[test]
    fn a_folder_is_the_persons_too_only_with_every_file_of_the_same_size() {
        let temp = TestDir::new("workroom-big-copy", "also");
        let (own, copy) = (temp.join("own"), temp.join("copy"));
        for at in [&own, &copy] {
            std::fs::create_dir_all(at.join("film/raw")).unwrap();
            std::fs::write(at.join("film/raw/a"), "same").unwrap();
        }
        assert!(also_in(&own, &copy, "film"));
        std::fs::write(copy.join("film/b"), "the agent's").unwrap();
        assert!(!also_in(&own, &copy, "film") && also_in(&own, &copy, "film/raw"));
        std::fs::write(own.join("film/b"), "another").unwrap();
        assert!(!also_in(&own, &copy, "film"));
        std::fs::create_dir(copy.join("empty")).unwrap();
        assert!(!also_in(&own, &copy, "empty") && !also_in(&own, &copy, "gone"));
    }

    #[test]
    fn a_folder_is_deleted_without_following_a_link_on_the_way_or_in_it() {
        let temp = TestDir::new("workroom-big-copy", "links");
        let (top, out) = (temp.join("top"), temp.join("out"));
        std::fs::create_dir_all(top.join("target/debug")).unwrap();
        std::fs::create_dir_all(out.join("target")).unwrap();
        std::fs::write(out.join("target/mine"), "x").unwrap();
        std::os::unix::fs::symlink(&out, top.join("target/debug/away")).unwrap();
        std::os::unix::fs::symlink(&out, top.join("way")).unwrap();
        assert!(delete(&top, "way/target").is_err());
        assert!(delete(&top, "../out/target").is_err());
        assert!(delete(&top, ".git").is_err());
        delete(&top, "target").unwrap();
        assert!(!top.join("target").exists());
        assert!(out.join("target/mine").is_file());
    }

    #[test]
    fn a_folder_is_moved_aside_and_back_without_following_a_link() {
        let temp = TestDir::new("workroom-big-copy", "aside");
        let (top, out, kept) = (temp.join("top"), temp.join("out"), temp.join("kept/1"));
        std::fs::create_dir_all(top.join("target/debug")).unwrap();
        std::fs::create_dir_all(out.join("debug")).unwrap();
        std::fs::write(top.join("target/debug/app"), "x").unwrap();
        std::os::unix::fs::symlink(&out, top.join("way")).unwrap();
        assert!(set_aside(&top, "way/debug", &kept, false).is_err());
        assert!(!kept.exists() && out.join("debug").is_dir());
        set_aside(&top, "target/debug", &kept, false).unwrap();
        assert!(kept.join("folder/app").is_file() && !top.join("target/debug").exists());
        // Its folder has become a link since, or a file: nothing is put through or over it.
        std::fs::remove_dir(top.join("target")).unwrap();
        std::os::unix::fs::symlink(&out, top.join("target")).unwrap();
        assert!(move_back(&top, "target/debug", &kept).is_err());
        std::fs::remove_dir(out.join("debug")).unwrap();
        assert!(move_back(&top, "target/debug", &kept).is_err());
        assert!(!out.join("debug").exists() && kept.join("folder/app").is_file());
        // Its folder is gone: it is made again.
        std::fs::remove_file(top.join("target")).unwrap();
        move_back(&top, "target/debug", &kept).unwrap();
        assert!(top.join("target/debug/app").is_file() && !kept.exists());
    }

    #[test]
    fn a_size_counts_each_file_and_leaves_out_gits_data_and_what_is_skipped() {
        let temp = TestDir::new("workroom-big-copy", "size");
        std::fs::create_dir_all(temp.join(".git")).unwrap();
        std::fs::create_dir_all(temp.join("web/node_modules")).unwrap();
        for (file, bytes) in [(".git/pack", 900), ("web/node_modules/p", 50), ("web/a", 7)] {
            std::fs::write(temp.join(file), vec![0; bytes]).unwrap();
        }
        assert_eq!(count_words(999), "999");
        assert_eq!(count_words(200_000), "200,000");
        assert_eq!(count_words(1_020_003), "1,020,003");
        let size = |skip: &[&str]| measure(&temp, "", &skip.iter().copied().collect());
        assert_eq!(
            size(&[]),
            Size {
                bytes: 57,
                entries: 4
            }
        );
        assert_eq!(
            size(&["web/node_modules"]),
            Size {
                bytes: 7,
                entries: 2
            }
        );
    }
}
