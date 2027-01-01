//! What of an agent's work is not committed: a file that holds what looks like a sign-in token, and one whose two
//! versions are not combined yet. A turn's end asks here (`turn/keep_work.rs`, `turn/keep_parts.rs`), and so does whatever
//! else commits what lies in a task's worktree.
//!
//! Area: Project setup.

use super::part_copies::PartCopy;
use super::*;

/// Why work is still outside, after how many files it is, where a sandbox ended with files its take-back left out.
pub(super) const LEFT_OUT: &str =
    " files were left out of a take-back in which files holding a sign-in token were put back";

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

/// The first folder or file on the way to `rel` in `top` that this user can't open.
fn closed_at(top: &Path, rel: &str) -> Option<PathBuf> {
    use rustix::fs::{access, Access};
    let (mut at, mut left) = (top.to_path_buf(), Path::new(rel).components());
    loop {
        // Asked, never opened: the agent may have put a pipe there.
        let need = match at.is_dir() {
            true => Access::READ_OK | Access::EXEC_OK,
            false => Access::READ_OK,
        };
        if access(&at, need) == Err(rustix::io::Errno::ACCESS) {
            return Some(at);
        }
        at.push(left.next()?);
    }
}

/// What helps where work could not be brought out of the sandbox because a folder or file can't be opened: who opens it
/// goes by where it is closed, in the task's folder (`tree`) or in the agent's `copy`. The fence's words (`why`) name it,
/// but do not always say on which side. Empty for any other reason.
pub(super) fn what_helps(why: &str, tree: &Tree, copy: &Path) -> String {
    let name = why.contains("(os error 13)").then(|| {
        let quoted = why.get(why.find('"')?..=why.rfind('"')?)?;
        serde_json::from_str::<String>(quoted).ok()
    });
    let Some(name) = name.flatten() else {
        return String::new();
    };
    let rel = match name.as_str() {
        "the work copy" | "the host folder" => "",
        rel => rel,
    };
    if let Some(at) = closed_at(tree.wt, rel) {
        format!(
            " You can't open {}, which is in this task's folder. Open it again (chmod u+rwX), then send a message to this \
             task: this work is brought back with that turn's.",
            at.display()
        )
    } else if let Some(at) = closed_at(copy, rel) {
        let rel = at.strip_prefix(copy).unwrap_or(&at).to_string_lossy();
        format!(
            " In the agent's own copy {} is closed. Ask the agent in a message to open it again: this work is brought back \
             at the end of that turn.",
            tree.named(if rel.is_empty() { "." } else { &rel })
        )
    } else {
        String::new()
    }
}

/// That all of it was. Not so any more once the task got a new copy (`new_copy.rs`), which takes these words back.
pub(super) const ALL_KEPT: [&str; 2] = [
    " What you had written so far was kept and committed.",
    " What you had written so far was kept.",
];

/// What the agent is told of what it had written, when a turn that was cut goes on. `outside`: not all of it came back.
pub(super) fn written_so_far(outside: bool, committed: bool) -> &'static str {
    if outside {
        " Workroom could not bring back all you had written, so some of it may not be in your working folder."
    } else if committed {
        ALL_KEPT[0]
    } else {
        ALL_KEPT[1]
    }
}

impl Engine {
    /// Write down why work of a session's is still in its folder, the task's own and each other project's, or that all of
    /// it came out (none). While this stands nothing empties that folder.
    pub(super) fn work_is_outside(&self, sid: i64, why: &[String]) {
        let why: Vec<String> = why.iter().map(|w| clip(w, 600)).collect();
        self.save("what of a turn's work is still outside", |c| {
            db::exec(
                c,
                "UPDATE sessions SET work_pending = ?1 WHERE id = ?2 AND work_pending != ?1",
                params![why.join("; "), sid],
            )
            .map(|_| ())
        });
    }

    /// Of what is written down there, the files a take-back left out: bringing the rest back does not settle them.
    pub(super) fn left_out_before(&self, sid: i64) -> Vec<String> {
        let row = self.row("sessions", sid).unwrap_or_default();
        let why = row["work_pending"].as_str().unwrap_or("").split("; ");
        why.filter(|w| w.ends_with(LEFT_OUT))
            .map(String::from)
            .collect()
    }

    /// For a person: that not all a task's agent wrote was brought back, why, and where those files are. None where it was.
    pub(super) fn not_brought_back(&self, task_id: i64) -> Option<String> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT id, work_pending FROM sessions WHERE task_id = ?1 AND work_pending != '' ORDER BY id",
                params![task_id],
            )
        });
        let said = rows.unwrap_or_default().into_iter().filter_map(|s| {
            let dir = self.home.join("sessions").join(format!("s{}", s["id"]));
            // As the next sandbox names it (`live_for`): with other projects' copies there, the folder of them all.
            let at = match dir.join(part_copies::MORE).is_dir() {
                true => dir,
                false => dir.join("work"),
            };
            at.is_dir().then(|| {
                let why = s["work_pending"].as_str().unwrap_or("");
                format!(
                    "Not all of what the agent wrote was brought back ({why}). Those files are in {}.",
                    at.display()
                )
            })
        });
        Some(said.collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty())
    }

    /// The same to follow a sentence of the conversation's, which stays true once the files are moved.
    pub(super) fn and_not_brought_back(&self, task_id: i64) -> String {
        self.not_brought_back(task_id).map_or(String::new(), |left| {
            format!(" {left} When the agent works on this task again they are moved, and the conversation says where to.")
        })
    }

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn who_opens_what_is_closed_goes_by_where_it_is_closed_and_not_by_the_words() {
        let top = std::env::temp_dir().join(format!("workroom-closed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let (task, copy) = (top.join("task"), top.join("copy"));
        for side in [&task, &copy] {
            std::fs::create_dir_all(side.join("a/b")).unwrap();
            std::fs::write(side.join("a/b/c \"d\".txt"), "x").unwrap();
        }
        let helps = |why: &str| what_helps(why, &Tree::own(&task), &copy);
        let shut = |at: PathBuf, bits| {
            std::fs::set_permissions(at, std::fs::Permissions::from_mode(bits)).unwrap()
        };
        // The same words for either side, with quotes in the name.
        let why = r#"refused: cannot compare "a/b/c \"d\".txt": Permission denied (os error 13)"#;
        assert_eq!(helps(why), "", "closed on neither side");
        // Not by its own bits: the folder above it, which can be listed and not entered.
        shut(copy.join("a"), 0o600);
        assert!(helps(why).contains("the agent's own copy a is closed"));
        shut(task.join("a/b/c \"d\".txt"), 0);
        assert!(helps(why).contains(&format!("can't open {}", task.join("a/b/c").display())));
        shut(copy.join("a"), 0o700);
        assert_eq!(helps(&why.replace("os error 13", "os error 5")), "");
        assert_eq!(
            helps(r#"refused: folders nested more than 100 deep at "a/b""#),
            ""
        );
        shut(copy.clone(), 0);
        let whole = r#"refused: cannot list "the work copy": Permission denied (os error 13)"#;
        assert!(helps(whole).contains("the agent's own copy . is closed"));
        shut(copy, 0o700);
        std::fs::remove_dir_all(&top).unwrap();
    }
}
