//! What of an agent's work is not committed: a file that holds what looks like a sign-in token, and one whose two
//! versions are not combined yet. A turn's end asks here (`turn/keep_work.rs`, `turn/keep_parts.rs`), and so does whatever
//! else commits what lies in a task's worktree.
//!
//! Area: Project setup.

use super::part_copies::PartCopy;
use super::*;

/// The largest file looked at.
const LARGEST_READ: usize = 8 << 20;

/// How a turn's outcome names the files that were put back for holding something shaped like a sign-in token.
pub(super) const TOKENS_NOT_KEPT: &str =
    "these files hold what looks like a sign-in token and were not kept";

/// A worktree whose files are looked at, and what goes before a file's name where a person reads it: nothing for the
/// task's own, the copy's name for another project's.
pub(super) struct Tree<'a> {
    pub wt: &'a Path,
    pub within: String,
}

impl<'a> Tree<'a> {
    pub fn own(wt: &'a Path) -> Tree<'a> {
        Tree {
            wt,
            within: String::new(),
        }
    }

    pub fn of(part: &'a PartCopy) -> Tree<'a> {
        Tree {
            wt: &part.worktree,
            within: format!("{}/", part.here()),
        }
    }

    pub fn named(&self, path: &str) -> String {
        format!("{}{path}", self.within)
    }
}

impl Engine {
    /// Put back every file with new content that holds something shaped like a sign-in token. `also` are files to look
    /// at that git may ignore. Gives what to say when a file that would be committed was one. An error means that one
    /// may still be there.
    ///
    /// What a file already held on the very same line before this work does not hold it back: it is in the project's
    /// history as it is, so putting the file back would only lose the work. That is said each time, and only what is
    /// new counts. Before this work is the last commit; while a merge is in progress it is the project's side of it
    /// alone, so that a line the project took out meanwhile does not come back with the task's side.
    ///
    /// A file that is not committed (git ignores it, or it is build output) is removed when its text holds a token
    /// shape, and that is told but does not fail the turn. A binary one that is not committed is not looked at: build
    /// tools copy the text of the sources into what they make, and a program whose sources hold token-shaped test
    /// text (Workroom's own) would have its build output called a leak. The sources themselves are looked at.
    pub(super) fn drop_tokens(
        &self,
        task_id: i64,
        sid: i64,
        tree: &Tree,
        also: &[String],
    ) -> Result<Option<String>, String> {
        let wt = tree.wt;
        // Every commit of the item's work comes by here first, and git is asked below what it would take.
        attached_folder::kept_out_of_commits(wt)?;
        let mut seen = worktree::Seen::default();
        let mut committed = worktree::changed(wt)?;
        committed.retain(|p| worktree::build_output_of(wt, p, &mut seen).is_none());
        let mut others: Vec<String> = also
            .iter()
            .filter(|p| !committed.contains(p))
            .cloned()
            .collect();
        others.sort();
        others.dedup();
        let text_of = |path: &str| {
            let file = wt.join(path);
            let small = std::fs::symlink_metadata(&file)
                .is_ok_and(|m| m.is_file() && m.len() <= LARGEST_READ as u64);
            let bytes = small.then(|| std::fs::read(&file).ok()).flatten()?;
            Some((
                String::from_utf8_lossy(&bytes).into_owned(),
                bytes.contains(&0),
            ))
        };
        let mut removed = Vec::new();
        let mut removed_where = Vec::new();
        for path in others {
            let found = match text_of(&path) {
                Some((text, false)) => tokens_in_file(&text, "").0,
                _ => continue,
            };
            if !found.is_empty() {
                worktree::restore_path(wt, &path)?;
                removed_where.push(say_where(&tree.named(&path), &found));
                removed.push(tree.named(&path));
            }
        }
        if !removed.is_empty() {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("Removed from the worktree, as they held what looks like a sign-in token: {}. They were not going to be committed (ignored or build output).", removed_where.join(", "))}),
            );
            self.note(
                task_id,
                "workroom",
                "work.token_removed",
                json!({"session": sid, "files": removed}),
            );
        }
        let (mut found, mut found_where, mut were_there) = (Vec::new(), Vec::new(), Vec::new());
        let project = worktree::merge_head(wt);
        let before_this = project.as_deref().unwrap_or("HEAD");
        for path in committed {
            let Some((text, _)) = text_of(&path).filter(|(text, _)| has_token(text)) else {
                continue;
            };
            let before = worktree::blob_at(wt, before_this, &path, LARGEST_READ)
                .map(|(bytes, _)| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default();
            let (new, old) = tokens_in_file(&text, &before);
            if new.is_empty() {
                were_there.push(say_where(&tree.named(&path), &old));
            } else {
                worktree::restore_path(wt, &path)?;
                found_where.push(say_where(&tree.named(&path), &new));
                found.push(tree.named(&path));
            }
        }
        if !were_there.is_empty() {
            self.emit(
                task_id,
                sid,
                "note",
                json!({"text": format!("Kept, though it holds what looks like a sign-in token: {}. The same line was in the file before this work.", were_there.join(", "))}),
            );
        }
        if found.is_empty() {
            return Ok(None);
        }
        let text = format!("{TOKENS_NOT_KEPT}: {}", found_where.join(", "));
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": format!("Not brought back: {text}."), "error": true}),
        );
        self.note(
            task_id,
            "workroom",
            "work.problem",
            json!({"session": sid, "what": "sign-in token", "files": found}),
        );
        Ok(Some(text))
    }

    /// Commit what is in the worktree outside a turn's own end, with the same checks: no token, and no file that git still
    /// lists with two versions, with marks or without: only a turn's end concludes on those (`turn/keep_work.rs`).
    pub(super) fn commit_rest(
        &self,
        task_id: i64,
        sid: i64,
        wt: &Path,
        what: &str,
    ) -> Result<Option<String>, String> {
        self.drop_tokens(task_id, sid, &Tree::own(wt), &[])?;
        let open = worktree::unmerged(wt)?;
        if !open.is_empty() {
            return Err(format!(
                "the two versions of these files are not combined yet: {}",
                open.join(", ")
            ));
        }
        worktree::commit_all(wt, &format!("T{task_id}: {what}"), &self.agent_id(task_id))
    }
}
