//! A task's folder that is set aside no longer reaches its project: another copy may get the entry its `.git` file names,
//! and a commit typed in the old folder would land on that one's branch.
//!
//! Git keeps the history of a submodule in the copy's entry in the project, which goes when the copy is set aside. So
//! each is swapped with the submodule's `.git` file first, in one step: there is no moment without a `.git`, and as a
//! folder of that name it is never handed to an agent and gets into no commit. Where that can't be, a history with work
//! of its own is kept in the project's git folder ([`KEPT`]).

use super::*;
use std::fs::{self, symlink_metadata};
use std::io;
use std::os::unix::fs::MetadataExt;

/// What the `.git` file of a folder set aside held before, beside it.
pub const LINK_WAS: &str = ".git-was";

/// Points nowhere. With no `.git` git would take a repository further up. Its last name is not a worktree's: by that
/// `git worktree repair` would join the folder again.
const CUT: &str = "gitdir: /set-aside-by-workroom\n";

/// The folder in the project's git folder where histories are kept, for each folder set aside one of its name.
const KEPT: &str = "workroom-submodules";

/// The setting by which a history names its submodule's folder.
const FOLDER: &str = "core.worktree";

/// Swap what is at two names in one step. The caller's, as this crate calls no more of the system than the standard library.
pub type Swap = fn(&Path, &Path) -> io::Result<()>;

/// Whether the folder is cut off already ([`cut_off`]).
pub fn is_cut_off(folder: &Path) -> bool {
    let link = folder.join(".git");
    symlink_metadata(&link).is_ok_and(|m| m.is_file())
        && fs::read_to_string(&link).is_ok_and(|held| held == CUT)
}

/// Put a `.git` file that points nowhere in the place of the folder's own, which is kept as [`LINK_WAS`]. A `.git` folder
/// is a repository of its own and stays. `new` is a free name on the same disk, outside the folder.
pub fn cut_off(folder: &Path, new: &Path) -> io::Result<()> {
    let link = folder.join(".git");
    let there = symlink_metadata(&link).ok();
    if is_cut_off(folder) || there.as_ref().is_some_and(|m| m.is_dir()) {
        return Ok(());
    }
    if let Some(there) = there {
        let (mut was, mut n) = (folder.join(LINK_WAS), 1);
        while let Err(e) = fs::hard_link(&link, &was) {
            // Stopped here before: it is the same file.
            if symlink_metadata(&was).is_ok_and(|m| m.ino() == there.ino()) {
                break;
            }
            if e.kind() != io::ErrorKind::AlreadyExists {
                return Err(e);
            }
            n += 1;
            was = folder.join(format!("{LINK_WAS}-{n}"));
        }
    }
    fs::write(new, CUT)?;
    fs::rename(new, &link)
}

/// The git folder that all worktrees of the project share.
fn shared(project: &Path) -> Option<PathBuf> {
    let common = one_line(project, &["rev-parse", "--git-common-dir"]).ok()?;
    Some(project.join(common))
}

/// Where git keeps the histories of the submodules of the copy (its path without a link): in its entry in the project,
/// which is found by what the entry itself says.
fn modules_of(project: &Path, copy: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(shared(project)?.join("worktrees")).ok()?;
    let its = entries.flatten().map(|e| e.path()).find(|entry| {
        let named = fs::read_to_string(entry.join("gitdir")).unwrap_or_default();
        let link = entry.join(named.trim_end_matches(['\n', '\r']));
        let folder = link.parent().and_then(|f| f.canonicalize().ok());
        folder.is_some_and(|f| f == copy)
    });
    its.map(|entry| entry.join("modules"))
}

/// The histories of submodules in an entry's `modules`, one in another before that one.
fn histories_in(modules: &Path) -> Vec<PathBuf> {
    let (mut found, mut open) = (Vec::new(), vec![modules.to_path_buf()]);
    while let Some(dir) = open.pop() {
        let inside = fs::read_dir(&dir).into_iter().flatten().flatten();
        for at in inside.filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let at = at.path();
            if at.join("HEAD").is_file() && at.join("objects").is_dir() {
                open.push(at.join("modules"));
                found.push(at);
            } else {
                // A submodule's name may have a `/` in it.
                open.push(at);
            }
        }
    }
    found.reverse();
    found
}

/// The submodule's name, those it lies in first: mostly its folder too.
fn name_of(modules: &Path, history: &Path) -> String {
    let below = history.strip_prefix(modules).unwrap_or(history);
    below.to_string_lossy().replace("/modules/", "/")
}

/// Git's settings in a file of a history. Git run in the history itself would go by them.
fn setting(history: &Path, file: &str, ask: &[&str]) -> Result<String, String> {
    let file = history.join(file);
    let file = file.to_string_lossy();
    one_line(Path::new("/"), &[&["config", "-f", &file], ask].concat())
}

/// What a history says its folder is, in each file that says it: the first one counts.
fn folder_set(history: &Path) -> Vec<(&'static str, String)> {
    let set = |file| Some((file, setting(history, file, &["--get", FOLDER]).ok()?));
    let files = ["config.worktree", "config"];
    files.into_iter().filter_map(set).collect()
}

fn unset_folder(history: &Path) {
    for (file, _) in folder_set(history) {
        let _ = setting(history, file, &["--unset-all", FOLDER]);
    }
}

/// The submodule's folder in the copy, of a history in its entry. An agent can write what is in the copy: only a folder
/// in it, by its path without a link, whose `.git` file names this very history.
fn folder_of(modules: &Path, copy: &Path, history: &Path) -> Option<PathBuf> {
    let real = history.canonicalize().ok()?;
    let at = match folder_set(history).first() {
        Some((_, folder)) => real.join(folder),
        // Taken out already by a move that was stopped: the name is what is left to go by.
        None => copy.join(name_of(modules, history)),
    };
    let at = at.canonicalize().ok()?;
    let link = at.join(".git");
    symlink_metadata(&link).ok().filter(|m| m.is_file())?;
    let held = fs::read_to_string(&link).ok()?;
    let names = at.join(held.strip_prefix("gitdir: ")?.trim_end_matches('\n'));
    let its = names.canonicalize().is_ok_and(|n| n == real);
    (its && at != copy && at.starts_with(copy)).then_some(at)
}

/// EXDEV, EINVAL, ENOSYS: another disk, or one that can't swap.
fn elsewhere(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(18 | 22 | 38))
}

/// Try the swap there and back with a file that holds the same, so that nothing is changed by it.
fn try_swap(history: &Path, link: &Path, swap: Swap) -> io::Result<()> {
    let tried = history.with_file_name(".workroom-try");
    let done = fs::copy(link, &tried)
        .and_then(|_| swap(&tried, link))
        .and_then(|()| swap(&tried, link));
    let _ = fs::remove_file(&tried);
    done
}

/// Of what [`held_nowhere`] found in the copy: can the history of each submodule be moved into its folder? Then nothing
/// more is said of where it is; else why not is said too.
pub fn histories_fit(project: &Path, copy: &Path, found: &mut [HeldNowhere], swap: Swap) {
    let apart = format!(", and {HISTORY_APART}");
    let copy = copy.canonicalize().unwrap_or_default();
    for f in found.iter_mut().filter(|f| f.why.ends_with(&apart)) {
        let modules = modules_of(project, &copy).unwrap_or_default();
        let at = copy.join(&f.folder);
        let mut why_not = Some("git's settings for it do not name that folder".to_string());
        for history in histories_in(&modules) {
            let folder = folder_of(&modules, &copy, &history);
            // One in another comes before that one.
            let Some(folder) = folder.filter(|folder| folder.starts_with(&at)) else {
                continue;
            };
            if let Err(e) = try_swap(&history, &folder.join(".git"), swap) {
                let disk = "the project is on another disk, or on one that can't do it";
                why_not = Some(if elsewhere(&e) {
                    disk.into()
                } else {
                    e.to_string()
                });
                break;
            }
            why_not = why_not.filter(|_| folder != at);
        }
        match why_not {
            Some(e) => f.why += &format!(" and can't be moved there: {e}"),
            None => f.why.truncate(f.why.len() - apart.len()),
        }
    }
}

/// Move the copy to `aside` ([`worktree_set_aside`]), first the history of each submodule into its folder. Is one still in
/// the entry then that has work of its own, or of which nobody can tell, all that are there are moved to where they are
/// kept: so they are in no entry that goes, wherever Workroom is stopped. Gives the folders in the copy where the disk
/// can't take a history in, to be cut off as the copy is. `ready` is called right before the copy is moved.
pub fn set_aside_with_histories(
    project: &Path,
    folder: &Path,
    aside: &Path,
    swap: Swap,
    ready: impl FnOnce(),
) -> Result<Vec<PathBuf>, String> {
    let copy = folder.canonicalize().map_err(|e| e.to_string())?;
    let modules = modules_of(project, &copy).unwrap_or_default();
    let (mut linked, mut keep) = (Vec::new(), Vec::new());
    for history in histories_in(&modules) {
        let Some(folder) = folder_of(&modules, &copy, &history) else {
            keep.push(history);
            continue;
        };
        let (link, was) = (folder.join(".git"), folder_set(&history));
        let moved = try_swap(&history, &link, swap).and_then(|()| {
            unset_folder(&history);
            swap(&history, &link)
        });
        let Err(e) = moved else {
            // The link file, which lies there now.
            let _ = fs::remove_file(&history);
            continue;
        };
        for (file, folder) in was {
            let _ = setting(&history, file, &[FOLDER, &folder]);
        }
        let below = folder.strip_prefix(&copy).unwrap_or(&folder).to_path_buf();
        if !elsewhere(&e) {
            let at = below.display();
            return Err(format!("the history of '{at}' could not be moved: {e}"));
        }
        if !matches!(unsaved(&folder, &project.join(&below), true), Ok(None)) {
            keep.push(history);
        }
        linked.push(below);
    }
    // One in another may have gone along with that one.
    let kept = kept_at(project, aside).filter(|_| keep.iter().any(|h| h.is_dir()));
    if let Some(kept) = &kept {
        let moved = fs::create_dir_all(kept.parent().unwrap_or(kept));
        let moved = moved.and_then(|()| fs::rename(&modules, kept));
        moved.map_err(|e| format!("the histories of its submodules could not be kept: {e}"))?;
        // For git to read them there.
        histories_in(kept).iter().for_each(|h| unset_folder(h));
    }
    ready();
    let moved = worktree_set_aside(project, folder, aside);
    if let (Err(_), Some(kept)) = (&moved, &kept) {
        let _ = fs::rename(kept, &modules);
    }
    moved.map(|()| linked)
}

/// Where the histories of submodules in the folder `aside` are kept, if any are.
fn kept_at(project: &Path, aside: &Path) -> Option<PathBuf> {
    Some(shared(project)?.join(KEPT).join(aside.file_name()?))
}

/// The same in words, as a sentence after a blank: by what is there, so also after a stop.
pub fn histories_kept_words(project: &Path, aside: &Path) -> Option<String> {
    let kept = kept_at(project, aside).filter(|kept| kept.is_dir())?;
    let all = histories_in(&kept);
    let names: Vec<_> = all.iter().map(|h| name_of(&kept, h)).collect();
    let (names, at) = (names.join(", "), kept.display());
    Some(format!(
        " What was committed in these submodules is not in it, but in {at}: {names}."
    ))
}
