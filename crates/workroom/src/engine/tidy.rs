//! What a merged task leaves on disk, taken away where nothing is lost by it.
//!
//! A merged task's work is in its project's base branch. Its worktree, with whatever build output the agent made in
//! it, and its branch are of no more use then, and a Workroom that runs for months would keep every one. So at the
//! merge, and once a day (from the start on) for tasks merged before:
//! - the worktree is removed, unless something in it is not committed (a file a person wrote there by hand, say, or
//!   one the ignore rules leave out of every commit, such as a `.env` copied in) or a merge is in progress in it:
//!   then it stays, and the task says why. So it does for a folder that git reports nothing of and no commit holds
//!   (`worktree::held_nowhere`), which the task names. Build output that a task's commits leave out (`worktree::BUILD_OUTPUT`:
//!   the `__pycache__` a test run wrote, say) is nobody's work and does not keep it, nor do the folders the project's
//!   check carries in (installed packages), nor an ignored folder with no file in it, nor a file or folder the
//!   person named in the project's settings as written by a command (`made.rs`: a built page, say, that the ignore
//!   rules leave out; the command writes it again, and the settings page says that such files are not kept). The
//!   worktree is taken out of the repository at once and its folder
//!   moved aside (`worktree::worktree_set_aside`); its files, gigabytes of build output maybe, are deleted after, on
//!   a thread of their own, so nothing else waits for that (`delete_aside`);
//! - a worktree that git can't read any more is not removed: it is moved to `unreadable-copies` in the data folder, and
//!   the task says so (`set_copy_aside`, which a Discard, a reopening and the undo of a keep go through too). Git there
//!   is cut off from the project (`worktree::cut_off`). Where Workroom was stopped after the move, the first look after
//!   the start does it (`cut_left_aside`) and says it (`tell_untold_aside`);
//! - the task's branch is deleted, but only when the base branch holds its last commit and no worktree has it
//!   checked out.
//!
//! A task ended as done (`done.rs`: it changed nothing) is looked at the same way: its branch goes only where the base
//! holds it, so one with commits that undo each other stays.
//!
//! A message to the task makes both again from the base branch (`reopen`), as for a discarded task. The diff of a
//! merged task is read in the project folder, between the commits the task kept. A discarded task keeps its branch:
//! its work is nowhere else.
//!
//! The same daily look forgets the lines that went to and came from an agent's program (`frames`) once they are
//! older than `FRAMES_KEEP_SECS`. They are kept to look into a turn by hand; Workroom itself reads them back only
//! beside a start, to tell which older turns had their whole cost counted (`track/older.rs`). What a turn said is in
//! its events, which stay. (The lines agents had sent again, kept by earlier versions, are
//! cleared apart from this look, once and later after a start: `space.rs`.) For the same time it keeps the folder of each run of a project's
//! command for after Finish (`after-finish/tN-TIME/`, with all that the command printed) once its end was said; the
//! end of what it printed is in the record and the task's conversation. And it takes away the read-only views of
//! the repository (`git-views/sN`) of sessions whose task was merged or discarded: a session makes its view again
//! before its next turn.

use std::collections::BTreeSet;

use super::copy_unread::can_read;
use super::*;

/// How often merged tasks are looked at again, after the look at start.
pub const TIDY_EVERY_SECS: i64 = 24 * 3600;

/// How long the lines of an agent's program are kept: 30 days, what Claude Code keeps its own conversation files for
/// unless told otherwise.
pub const FRAMES_KEEP_SECS: i64 = 30 * 24 * 3600;
/// How many of the oldest lines are looked at in one step, so the database is not held for long.
const FRAMES_BATCH: i64 = 5000;

/// What a worktree's folder is renamed to while its files are deleted (`delete_aside`): beside it, `.t12` then this
/// and a number. One left by a Workroom that stopped meanwhile is deleted at the next daily look.
const ASIDE: &str = ".removing-";

/// The name a worktree's folder is moved aside to, beside it.
fn aside_of(wt: &Path) -> PathBuf {
    let name = wt
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    wt.with_file_name(format!(".{name}{ASIDE}{nanos}"))
}

/// Delete a folder moved aside, on a thread of its own: no lock is held while its files go. A folder an agent left
/// without permission bits is taken too (`fence::remove`). What cannot be deleted stays until the next daily look.
fn delete_aside(aside: PathBuf) {
    std::thread::spawn(move || {
        // So that the flow check sees that nothing waits for the deleting.
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SLOW_REMOVE"));
        delete_now(&aside);
    });
}

/// Delete a folder moved aside, here and now.
pub(super) fn delete_now(aside: &Path) {
    let emptied = fence::sys::open_dir_readable(aside)
        .map_err(|e| e.to_string())
        .and_then(|top| fence::remove::empty_dir(&top).map_err(|e| e.to_string()));
    if let Err(e) = emptied.and_then(|_| std::fs::remove_dir(aside).map_err(|e| e.to_string())) {
        eprintln!(
            "workroom: {} could not be deleted ({e}); the next daily look tries again",
            aside.to_string_lossy()
        );
    }
}

/// Swap what is at two names in one step ([`worktree::Swap`]).
pub(super) fn swap(a: &Path, b: &Path) -> std::io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    Ok(renameat_with(CWD, a, CWD, b, RenameFlags::EXCHANGE)?)
}

/// Cut a folder in `unreadable-copies`, or one in it, off its project ([`worktree::cut_off`]). The log says where it fails.
fn cut_off(aside: &Path, folder: &Path) {
    let name = aside.file_name().unwrap_or_default().to_string_lossy();
    if let Err(e) = worktree::cut_off(folder, &aside.with_file_name(format!(".{name}.git"))) {
        eprintln!("workroom: git in {} may still reach the project, as its .git file could not be replaced: {e}", folder.display());
    }
}

/// Of which task a folder in `unreadable-copies` is, and when it was moved there, by its name ([`Engine::set_copy_aside`]).
fn aside_name(folder: &std::fs::DirEntry) -> Option<(i64, i64)> {
    let name = folder.file_name().to_string_lossy().into_owned();
    let mut parts = name.strip_prefix('t')?.split('-');
    let mut number = || parts.next()?.parse::<i64>().ok();
    Some((number()?, number()?))
}

/// The task whose conversation tells of a copy: the copy's own, or the one it is a part of.
fn told_in(copy: &Value) -> i64 {
    let of = copy["part_of"].as_i64().filter(|of| *of != 0);
    of.or(copy["id"].as_i64()).unwrap_or(0)
}

impl Engine {
    /// Move a task's copy that git can't read, or whose work can't be saved for the reason `not_saved` (`copy` is its row,
    /// or a part's), to `unreadable-copies` in the data folder, for it may hold files that are nowhere else. The
    /// conversation and the record say where it is, whatever comes after. Nothing deletes it: neither a failed move, nor a
    /// later look. A removal of Workroom's own has given the folder another name first ([`ASIDE`]), so what stands under
    /// its own name is no such leftover. One with nothing in it is deleted, and gives None.
    pub(super) fn set_copy_aside(
        &self,
        copy: &Value,
        not_saved: Option<&str>,
    ) -> Result<Option<PathBuf>, String> {
        let wt = Path::new(copy["worktree"].as_str().unwrap_or(""));
        let project = self.row("projects", copy["project_id"].as_i64().unwrap_or(0));
        let project = project.map_err(|e| e.text)?;
        let repo = Path::new(project.folder());
        if std::fs::remove_dir(wt).is_ok() {
            worktree::prune_under(repo, wt.parent().unwrap_or(wt));
            return Ok(None);
        }
        let (id, task_id) = (copy["id"].as_i64().unwrap_or(0), told_in(copy));
        let name = project["name"].as_str().filter(|_| id != task_id);
        let whose = name.map_or(String::new(), |name| format!(" for {name}"));
        let what = match not_saved {
            Some(why) => format!("The work in the task's folder{whose} could not be saved: {why}"),
            None => format!("The task's folder{whose} could not be read"),
        };
        let dir = self.home.join("unreadable-copies");
        let moved = crate::fsutil::private_dir(&dir).and_then(|()| {
            let to = crate::fsutil::free_name(&dir, &format!("t{id}-{}", now()));
            // So that the flow check can stop Workroom there, with the folder still in use.
            let ready = || crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SLOW_HISTORIES"));
            let linked = worktree::set_aside_with_histories(repo, wt, &to, swap, ready)?;
            Ok((to, linked))
        });
        let (to, linked) = moved.map_err(|mut e| {
            // EXDEV: a rename goes no further than its disk.
            if e.contains("(os error 18)") {
                e = format!("{} is on another disk than Workroom's own folder", wt.display());
            }
            format!("{what}. The folder could not be set aside either, so it stays where it is, with everything in it: {e}")
        })?;
        // So that the flow check can stop Workroom here (`cut_left_aside`, `tell_untold_aside`).
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SLOW_ASIDE"));
        cut_off(&to, &to);
        for submodule in linked {
            cut_off(&to, &to.join(submodule));
        }
        worktree::drop_joining(repo, wt);
        self.tell_aside(copy, &whose, &to, &what);
        Ok(Some(to))
    }

    /// Say in the record and then in the conversation that a task's copy was set aside, `to` where, and why. In this order,
    /// as the conversation is what [`Engine::tell_untold_aside`] goes by.
    fn tell_aside(&self, copy: &Value, whose: &str, to: &Path, why: &str) {
        let (id, task_id) = (copy["id"].as_i64().unwrap_or(0), told_in(copy));
        let mut detail =
            json!({"what": "set aside", "folder": to, "was": copy["worktree"], "why": why});
        if id != task_id {
            detail["part_of"] = json!(task_id);
        }
        self.note(id, "workroom", "work.problem", detail);
        let cut = match (worktree::is_cut_off(to), to.join(worktree::LINK_WAS)) {
            (true, was) if was.symlink_metadata().is_ok() => " Git commands no longer work there; what its .git file held is beside it, in .git-was.",
            (true, _) => " Git commands no longer work there.",
            // A repository of its own.
            _ if to.join(".git").is_dir() => "",
            _ => " It could not be cut off from the project, so make no commit there.",
        };
        let project = self.row("projects", copy["project_id"].as_i64().unwrap_or(0));
        let kept = project.map(|p| worktree::histories_kept_words(Path::new(p.folder()), to));
        let kept = kept.ok().flatten().unwrap_or_default();
        // The place comes first: the page cuts a long reason short.
        let text = format!("The task's folder{whose} was set aside with everything in it, and is now at {}. Take from it what you still need: Workroom does not delete it by itself.{cut}{kept} {why}.", to.display());
        let mut note = json!({"text": text, "set_aside": to});
        // What a cut start left (`cut_start.rs`): a task that has no folder written down was not started yet.
        if copy["before_start"] == true || copy["worktree"] == "" {
            note["before_start"] = json!(true);
        }
        self.emit(task_id, 0, "note", note);
    }

    /// Cut off each copy that was set aside and still has its link: by an earlier version, or Workroom was stopped right
    /// after the move. Also one that was told of, or whose task is gone.
    fn cut_left_aside(&self) {
        let folders = std::fs::read_dir(self.home.join("unreadable-copies"));
        for folder in folders.into_iter().flatten().flatten() {
            let (at, name) = (folder.path(), aside_name(&folder));
            let Some((id, _)) = name.filter(|_| at.is_dir() && !worktree::is_cut_off(&at)) else {
                continue;
            };
            let task_id = self.row("tasks", id).map_or(id, |copy| told_in(&copy));
            // One that is being set aside now is cut off once this is free.
            let _one_at_a_time = self.starting.of(task_id);
            cut_off(&at, &at);
        }
    }

    /// Tell of the copies that were set aside and that no conversation names: Workroom was stopped between the move and
    /// the note. A folder's name says whose it is, and when it was moved ([`Engine::set_copy_aside`]): one from before its
    /// task was made is of another task that had the number, in a database that an older copy has replaced since.
    pub(super) fn tell_untold_aside(&self) {
        let Ok(folders) = std::fs::read_dir(self.home.join("unreadable-copies")) else {
            return;
        };
        for folder in folders.flatten() {
            let Some((id, moved)) = aside_name(&folder) else {
                continue;
            };
            let Ok(copy) = self.row("tasks", id) else {
                continue;
            };
            if copy["created_ts"].as_i64().is_none_or(|made| moved < made) {
                continue;
            }
            let task_id = told_in(&copy);
            // One that is being set aside now is told of once this is free.
            let _one_at_a_time = self.starting.of(task_id);
            let sql = "SELECT json_extract(data, '$.set_aside') AS at FROM events WHERE task_id = ?1 AND kind = 'note' \
                       AND json_valid(data) AND json_extract(data, '$.set_aside') IS NOT NULL";
            let Ok(told) = self.db(|c| db::rows(c, sql, params![task_id])) else {
                continue;
            };
            // By its name alone, which is the folder's own: the data folder may have been moved since.
            let named = |r: &Value| {
                let at = Path::new(r["at"].as_str().unwrap_or("")).file_name();
                at.is_some_and(|n| *n == *folder.file_name())
            };
            if told.iter().any(named) {
                continue;
            }
            let project = self.row("projects", copy["project_id"].as_i64().unwrap_or(0));
            let mut whose = String::new();
            if let Ok(project) = &project {
                let ours = self.home.join("worktrees");
                worktree::prune_under(Path::new(project.folder()), &ours);
                if let Some(name) = project["name"].as_str().filter(|_| id != task_id) {
                    whose = format!(" for {name}");
                }
            }
            let why = "Workroom was stopped at that moment, so it is said only now";
            self.tell_aside(&copy, &whose, &folder.path(), why);
        }
    }

    /// Before a task's copy is made again: one that is there and that git can't read is set aside. Refused, with the copy
    /// as it is, while the project itself can't be read: the copy may be well again once the project is back.
    pub(super) fn make_way(&self, copy: &Value) -> R<()> {
        let wt = Path::new(copy["worktree"].as_str().unwrap_or(""));
        if !wt.is_dir() || worktree::is_worktree(wt) {
            return Ok(());
        }
        let project = self.row("projects", copy["project_id"].as_i64().unwrap_or(0))?;
        let folder = project.folder();
        if !can_read(Path::new(folder)) {
            return Err(no(409, format!("the project's folder {folder} can't be read now, so the task's folder was left as it is. Try again once the project's folder is back")));
        }
        let moved = self.set_copy_aside(copy, None).map_err(|e| no(409, e));
        moved.map(drop)
    }

    /// Say in the conversation that a finished task's copy can't be set aside: once, though each daily look tries again.
    fn say_it_stays(&self, copy: &Value, why: &str) {
        let (task_id, wt) = (told_in(copy), copy["worktree"].as_str());
        let sql =
            "SELECT 1 AS n FROM events WHERE task_id = ?1 AND kind = 'note' AND json_valid(data) \
                   AND json_extract(data, '$.stays') = ?2 LIMIT 1";
        let said = self.db(|c| db::one(c, sql, params![task_id, wt]));
        if matches!(said, Ok(None)) {
            let note = json!({"text": why, "stays": wt, "error": true});
            self.emit(task_id, 0, "note", note);
        }
    }

    /// Take a task's worktree away: out of the repository at once, its files deleted after, with no lock held
    /// (`delete_aside`). Where it cannot be moved aside, it is removed as git removes it, here and now. Never one that git
    /// can't read ([`Engine::set_copy_aside`]).
    pub(super) fn remove_worktree(&self, repo: &Path, wt: &Path) -> Result<(), String> {
        worktree::drop_joining(repo, wt);
        let aside = aside_of(wt);
        match worktree::worktree_set_aside(repo, wt, &aside) {
            Ok(()) => {
                delete_aside(aside);
                Ok(())
            }
            Err(_) => worktree::worktree_remove(repo, wt),
        }
    }

    /// Delete a build folder kept outside a task's copy (`big_copy.rs`) as a worktree's files are deleted: moved
    /// beside the worktrees at once, its files after. False when it could not be moved, and is where it was.
    pub(super) fn remove_aside(&self, kept: &Path, task: &str) -> bool {
        let aside = self.set_aside_to_delete(kept, task);
        aside.map(delete_aside).is_some()
    }

    /// Move a folder beside the worktrees under a name that says it is to be deleted, for [`delete_now`]: where it is
    /// then. What is not deleted, the next daily look deletes. None when it could not be moved.
    pub(super) fn set_aside_to_delete(&self, kept: &Path, name: &str) -> Option<PathBuf> {
        let aside = aside_of(&self.home.join("worktrees").join(name));
        std::fs::rename(kept, &aside).ok().map(|()| aside)
    }

    /// Take away a folder Workroom kept for a task's runs, so that nothing waits while its files go
    /// ([`Engine::remove_aside`]). What cannot be moved aside (a link, or a folder on another disk) is removed here and
    /// now; one that is not there is no error. `name` is what it is called while its files go.
    pub(super) fn remove_kept(&self, kept: &Path, name: &str) {
        let folder = std::fs::symlink_metadata(kept).is_ok_and(|m| m.is_dir());
        let aside = folder
            && crate::fsutil::private_dir(&self.home.join("worktrees")).is_ok()
            && self.remove_aside(kept, name);
        if !aside {
            check::remove_tree(kept);
        }
    }

    /// The folders moved aside that are still there (Workroom stopped while they were deleted, or one could not
    /// be): deleted now, each on its own thread.
    fn delete_left_aside(&self) {
        let Ok(entries) = std::fs::read_dir(self.home.join("worktrees")) else {
            return;
        };
        let going = lock(&self.disk_room.going).clone();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.')
                && name.contains(ASIDE)
                && e.file_type().is_ok_and(|t| t.is_dir())
                && !going.contains(&e.path())
            {
                delete_aside(e.path());
            }
        }
    }
}

/// What was taken away for one merged task.
#[derive(Default)]
pub(super) struct Tidied {
    pub worktree_removed: bool,
    pub branch_removed: bool,
    /// Git could not read the worktree, and it was set aside: the conversation says where.
    pub set_aside: bool,
    /// Why the worktree stays, when it does.
    pub kept: Option<String>,
    /// The same as a sentence for whoever never used git, where it stays for a folder in it that no commit holds.
    pub stays: String,
}

/// Why a worktree stays that holds files the ignore rules leave out: the first few of them.
fn ignored_words(paths: &[String]) -> String {
    const SHOWN: usize = 3;
    let list = paths
        .iter()
        .take(SHOWN)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let more = match paths.len().saturating_sub(SHOWN) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    format!(
        "{list}{more} in it {} left out of every commit by the ignore rules; move {} out, and the next daily look removes it",
        if paths.len() == 1 { "is" } else { "are" },
        if paths.len() == 1 { "it" } else { "them" },
    )
}

impl Tidied {
    /// Say that the copy `wt` stays for the folders `found` in it.
    fn stay_for(&mut self, wt: &Path, found: &[worktree::HeldNowhere]) {
        let mut why = worktree::held_nowhere_words(found);
        if found.iter().any(|f| f.link) {
            why += ". The project has only a link to such a repository";
        }
        self.stays = format!(
            " The task's own copy of the files stays, at {}: {why}.",
            wt.display()
        );
        self.kept = Some(why);
    }

    /// The words for the task's conversation.
    pub(super) fn words(&self, branch: &str, base: &str) -> String {
        let mut s = String::new();
        if self.worktree_removed {
            s.push_str(" Its worktree is removed");
            if self.branch_removed {
                s.push_str(&format!(
                    " and the branch {branch} is deleted ({base} holds it)"
                ));
            }
            s.push_str("; a message to this task makes them again from the base branch.");
        } else if let Some(why) = &self.kept {
            s.push_str(&format!(" Its worktree stays: {why}."));
        } else if self.set_aside && self.branch_removed {
            s.push_str(&format!(" The branch {branch} is deleted ({base} holds it); a message to this task makes it and a new worktree from the base branch."));
        }
        s
    }
}

impl Engine {
    /// Take away a merged task's worktree and branch where nothing is lost by it. The caller holds `starting`; only
    /// the moving aside happens under it, the deleting of the files after (`remove_worktree`).
    pub(super) fn tidy_merged(&self, task: &Value, repo: &Path, base: &str) -> Tidied {
        let mut t = Tidied::default();
        let worktree = task["worktree"].as_str().unwrap_or("");
        let branch = task["branch"].as_str().unwrap_or("");
        let wt = Path::new(worktree);
        if !worktree.is_empty() && wt.is_dir() && !worktree::is_worktree(wt) {
            // While the project itself can't be read, the copy may be well again later.
            let to = can_read(repo).then(|| self.set_copy_aside(task, None));
            match to {
                None => t.kept = Some("the project's folder can't be read now".to_string()),
                Some(Ok(to)) => (t.set_aside, t.worktree_removed) = (to.is_some(), to.is_none()),
                Some(Err(e)) => {
                    self.say_it_stays(task, &e);
                    t.kept = Some("it could not be set aside".to_string());
                }
            }
        } else if !worktree.is_empty() && wt.is_dir() {
            let found = worktree::held_nowhere(wt, repo);
            // A repository somebody took out of it is no work of theirs: the project has its link as before.
            let changed = |_| match worktree::uncommitted_work(wt)? {
                0 => Ok(0),
                n => worktree::links_taken_out(wt).map(|gone| n.saturating_sub(gone)),
            };
            match &found {
                Ok(found) if !found.is_empty() => t.stay_for(wt, found),
                _ => {}
            }
            match found.and_then(changed) {
                _ if t.kept.is_some() => {}
                Ok(0) if worktree::merge_head(wt).is_some() => {
                    t.kept = Some("a merge is in progress in it".to_string());
                }
                Ok(0) => match worktree::ignored_work(wt, &self.keeps_no_worktree(task)) {
                    Ok(left) if !left.is_empty() => t.kept = Some(ignored_words(&left)),
                    Ok(_) => match self.remove_worktree(repo, wt) {
                        Ok(()) => t.worktree_removed = true,
                        Err(e) => t.kept = Some(format!("it could not be removed: {e}")),
                    },
                    Err(e) => t.kept = Some(format!("what is in it could not be read: {e}")),
                },
                Ok(1) => t.kept = Some("a file in it is not committed".to_string()),
                Ok(n) => t.kept = Some(format!("{n} files in it are not committed")),
                Err(e) => t.kept = Some(format!("what is in it could not be read: {e}")),
            }
        }
        if t.kept.is_none() && !branch.is_empty() {
            // A task merged before its last commit was kept (`head_sha`) shows its change from the branch: the commit
            // is kept now, so the change is still shown once the branch is gone.
            if task["head_sha"].as_str().unwrap_or("").is_empty() {
                if let Ok(tip) = worktree::head_of(repo, branch) {
                    let id = task["id"].as_i64().unwrap_or(0);
                    let _ = self.db(|c| {
                        db::exec(
                            c,
                            "UPDATE tasks SET head_sha = ?1 WHERE id = ?2 AND head_sha = ''",
                            params![tip, id],
                        )
                    });
                }
            }
            t.branch_removed = worktree::remove_branch_if_held(repo, branch, base).unwrap_or(false);
        }
        t
    }

    /// What the ignore rules leave out and still does not keep a merged task's worktree: what Workroom keeps out
    /// itself (`kept_out_by_workroom`), and the files and folders the person said a command writes (`made.rs`), with
    /// all that is in such a folder. That is the person's word, not something looked into here: the command writes
    /// them again from the sources, which the base branch holds, and the settings page says they are not kept. A
    /// project with the files named and no command has none.
    fn keeps_no_worktree(&self, task: &Value) -> Vec<String> {
        let mut paths = self.kept_out_by_workroom(task);
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0));
        if let Some(made) = project.ok().as_ref().and_then(made::MadeFiles::of) {
            paths.extend(made.files);
        }
        paths
    }

    /// The ignored folders that do not keep a merged task's worktree: those its check carries in, and the one
    /// files attached to messages are saved in (copies of what the person sent). While the task goes on they are
    /// needed: `big_copy.rs` never clears them by itself.
    pub(super) fn kept_out_by_workroom(&self, task: &Value) -> Vec<String> {
        let mut folders = self.carried_folders(task);
        folders.push(attached_folder::SAVED_DIR.join("/"));
        folders
    }

    /// The folders the task's project's check carries in from the worktree (installed packages): what the check
    /// needs, made again by an install, so they do not keep a worktree.
    fn carried_folders(&self, task: &Value) -> Vec<String> {
        self.row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()
            .and_then(|p| check::carry_paths(p["check_carry"].as_str().unwrap_or("")).ok())
            .unwrap_or_default()
    }

    /// Once a day, and at the first look after a start: the merged tasks whose worktree or branch is still there
    /// (merged by an earlier version, or kept at the merge for something not committed that is gone since).
    pub(super) fn tidy_tick(&self, now: i64) {
        let first = {
            let mut last = lock(&self.tidied);
            if *last != 0 && now - *last < TIDY_EVERY_SECS {
                return;
            }
            std::mem::replace(&mut *last, now) == 0
        };
        let frames = self.forget_old_frames(now);
        let runs = self.forget_old_after_finish(now);
        let views = self.forget_left_git_views();
        let quick = self.forget_left_quick_checks();
        let projects = project_folder::ROWS;
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    &format!("SELECT t.id, p.path, p.base_branch FROM seen_tasks t JOIN {projects} p ON p.id = t.project_id \
                     WHERE t.state IN ('merged', 'done') ORDER BY t.id"),
                    [],
                )
            })
            .unwrap_or_default();
        let mut done = Vec::new();
        let mut repos = BTreeSet::new();
        for r in rows {
            let task_id = r["id"].as_i64().unwrap_or(0);
            let repo = PathBuf::from(r.folder());
            let base = r.base_branch();
            if !repo.is_dir() {
                continue;
            }
            repos.insert(repo.clone());
            let _one_at_a_time = self.starting.of(task_id);
            // Looked at again under the lock: a message may have reopened it meanwhile.
            let Ok(task) = self.row("tasks", task_id) else {
                continue;
            };
            let worktree = task["worktree"].as_str().unwrap_or("");
            let branch = task["branch"].as_str().unwrap_or("");
            if !(task["state"] == TaskState::Merged || task["state"] == TaskState::Done)
                || !matches!(self.running_session(task_id), Ok(None))
                || ((worktree.is_empty() || !Path::new(worktree).is_dir())
                    && (branch.is_empty() || !worktree::branch_exists(&repo, branch)))
            {
                continue;
            }
            self.drop_task_lives(task_id);
            self.drop_task_copies(task_id);
            let t = self.tidy_merged(&task, &repo, base);
            self.disk_room_soon(&t);
            if t.worktree_removed || t.branch_removed {
                done.push(json!({"task": task_id, "worktree_removed": t.worktree_removed, "branch_removed": t.branch_removed}));
                let text = t.words(branch, base);
                self.tell(task_id, 0, text.trim());
            }
        }
        // Only the worktrees in Workroom's own folder whose folder is gone: the person's others stay listed.
        let ours = self.home.join("worktrees");
        for repo in &repos {
            worktree::prune_under(repo, &ours);
        }
        if first {
            self.cut_left_aside();
        }
        self.tell_untold_aside();
        self.delete_left_aside();
        if !done.is_empty() || frames > 0 || runs > 0 || views > 0 || quick > 0 {
            self.happened(
                "workroom",
                "workroom.tidy",
                "workroom",
                json!({"tasks": done, "frames_removed": frames, "after_finish_removed": runs, "git_views_removed": views,
                    "quick_checks_removed": quick}),
            );
        }
    }

    /// Take away the folders of runs of a command for after Finish whose end was said (`told`) and that started more
    /// than `FRAMES_KEEP_SECS` ago. A run not said yet is still watched, and stays. Says how many went.
    fn forget_old_after_finish(&self, now: i64) -> usize {
        let Ok(list) = std::fs::read_dir(self.home.join("after-finish")) else {
            return 0;
        };
        let mut gone = 0;
        for run in list.flatten().map(|e| e.path()) {
            let started = std::fs::read_to_string(run.join("about.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|a| a["started"].as_i64());
            let old = started.is_some_and(|s| now - s > FRAMES_KEEP_SECS);
            if run.is_dir()
                && run.join("told").is_file()
                && old
                && std::fs::remove_dir_all(&run).is_ok()
            {
                gone += 1;
            }
        }
        gone
    }

    /// Take away the views of the repository (`git-views/sN`) of sessions that have no sandbox now and whose task was
    /// merged or discarded, or that Workroom has no session for. A check's view (`cN`) goes when its check ends. Says
    /// how many went.
    fn forget_left_git_views(&self) -> usize {
        let Ok(list) = std::fs::read_dir(self.home.join("git-views")) else {
            return 0;
        };
        let mut gone = 0;
        for dir in list.flatten().map(|e| e.path()) {
            let Some(sid) = dir
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.strip_prefix("parts-").unwrap_or(n))
                .and_then(|n| n.strip_prefix('s'))
                .and_then(|n| n.parse::<i64>().ok())
            else {
                continue;
            };
            // Under the gate a task's start goes through: a message may reopen a discarded task, and its new sandbox
            // would be handed this folder. A sandbox being made now is of a task that is open again, so its view stays.
            let _one_at_a_time = self.starting.any();
            if !dir.is_dir() || lock(&self.live).contains_key(&sid) {
                continue;
            }
            let Ok(state) = self.db(|c| {
                db::one(
                    c,
                    "SELECT t.state FROM sessions s JOIN tasks t ON t.id = s.task_id WHERE s.id = ?1",
                    params![sid],
                )
            }) else {
                continue;
            };
            let state = state.map(|r| r["state"].as_str().unwrap_or("").to_string());
            let left = match state.as_deref() {
                None => true,
                Some(s) => TaskState::parse(s).is_some_and(TaskState::closed),
            };
            if left && std::fs::remove_dir_all(&dir).is_ok() {
                gone += 1;
            }
        }
        gone
    }

    /// Forget the lines of agents' programs older than `FRAMES_KEEP_SECS`, oldest first, a batch at a time; they
    /// are in the order they were written, so it stops at the first batch that is not all old. Says how many went.
    fn forget_old_frames(&self, now: i64) -> usize {
        let before = now - FRAMES_KEEP_SECS;
        let mut gone = 0;
        loop {
            let n = self
                .db(|c| {
                    db::exec(
                        c,
                        "DELETE FROM frames WHERE id IN (SELECT id FROM frames ORDER BY id LIMIT ?2) AND ts < ?1",
                        params![before, FRAMES_BATCH],
                    )
                })
                .unwrap_or(0);
            gone += n;
            if (n as i64) < FRAMES_BATCH {
                return gone;
            }
        }
    }
}
