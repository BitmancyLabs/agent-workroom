//! One file of a commit: as the page shows it (a picture, a document's words, a table), and whole, for the person to
//! save where they like. Read from the commit, never from the files on disk.

use base64ct::{Base64, Encoding};

use super::*;

/// The largest file that is handed over whole.
pub(super) const WHOLE: usize = 25 << 20;

/// One file at `commit` as the page shows it, named as the `side` it was asked for: text up to 1 MB, a picture (PNG,
/// JPEG, GIF or WebP, by its name) up to 5 MB as base64, what a Word document or an Excel workbook says. `kind` is
/// `missing` where the commit has no such file.
pub(super) fn shown(dir: &Path, commit: &str, path: &str, side: &str) -> Value {
    const TEXT: usize = 1 << 20;
    const PICTURE: usize = 5 << 20;
    let lower = path.to_ascii_lowercase();
    let picture = [
        ("png", "image/png"),
        ("jpg", "image/jpeg"),
        ("jpeg", "image/jpeg"),
        ("gif", "image/gif"),
        ("webp", "image/webp"),
    ]
    .iter()
    .find(|(end, _)| lower.ends_with(&format!(".{end}")))
    .map(|(_, t)| *t);
    // A Word document or an Excel workbook is read for its text (`office`), from up to a picture's size.
    let office = office::kind_of(path);
    let max = if picture.is_some() || office.is_some() {
        PICTURE
    } else {
        TEXT
    };
    let Some((bytes, cut)) = worktree::blob_at(dir, commit, path, max) else {
        return json!({"path": path, "side": side, "kind": "missing"});
    };
    match picture {
        Some(t) if !cut => {
            json!({"path": path, "side": side, "kind": "image", "type": t, "size": bytes.len(),
                "data": Base64::encode_string(&bytes)})
        }
        Some(_) => json!({"path": path, "side": side, "kind": "too_large", "max": max}),
        None if office.is_some() && cut => {
            json!({"path": path, "side": side, "kind": "too_large", "max": max})
        }
        None if office.is_some() => {
            let mut v = office::read(path, &bytes);
            v["path"] = json!(path);
            v["side"] = json!(side);
            v
        }
        None if bytes.contains(&0) => {
            json!({"path": path, "side": side, "kind": "binary", "size": bytes.len()})
        }
        None => {
            json!({"path": path, "side": side, "kind": "text", "text": String::from_utf8_lossy(&bytes), "cut": cut})
        }
    }
}

/// The bytes of one file at `commit`, whole, or why it cannot be handed over.
pub(super) fn whole(dir: &Path, commit: &str, path: &str) -> R<Vec<u8>> {
    let found = (!commit.is_empty())
        .then(|| worktree::blob_at(dir, commit, path, WHOLE))
        .flatten();
    match found {
        None => Err(no(
            404,
            format!("{path} is not a plain file, or is not there"),
        )),
        Some((_, true)) => Err(no(
            413,
            format!(
                "{path} is larger than {} MB, the most that is handed over here",
                WHOLE >> 20
            ),
        )),
        Some((bytes, false)) => Ok(bytes),
    }
}

/// [`whole`], as the page takes it: its bytes as base64 (`data`).
pub(super) fn whole_view(dir: &Path, commit: &str, path: &str) -> R<Value> {
    let bytes = whole(dir, commit, path)?;
    Ok(json!({"name": path, "bytes": bytes.len(), "data": Base64::encode_string(&bytes)}))
}

/// The commit a file is read from: the one the person looked at (`at`), where the work, now at `head`, was made from it;
/// `head` where they name none.
pub(super) fn looked_at(dir: &Path, head: String, at: &str) -> R<String> {
    if at.is_empty() || at == head {
        return Ok(head);
    }
    if !worktree::holds(dir, &head, at) {
        return Err(no(
            409,
            "these files are not the ones you looked at any more. Open them again",
        ));
    }
    Ok(at.to_string())
}

impl Engine {
    /// Where a task's work is: a repository, and the commit it is at there. Its work copy, or its branch in the
    /// project once the copy is gone; the commit is empty when there is no work yet.
    pub(super) fn where_work_is(&self, task: &Value) -> R<(PathBuf, String)> {
        let worktree = task["worktree"].as_str().unwrap_or("");
        let wt = Path::new(worktree);
        if !worktree.is_empty() && wt.is_dir() && worktree::is_worktree(wt) {
            return Ok((wt.to_path_buf(), worktree::head(wt).unwrap_or_default()));
        }
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let repo = PathBuf::from(project["path"].as_str().unwrap_or(""));
        let branch = task["branch"].as_str().unwrap_or("");
        let head = if !branch.is_empty() && worktree::branch_exists(&repo, branch) {
            worktree::head_of(&repo, branch).unwrap_or_default()
        } else {
            task["head_sha"].as_str().unwrap_or("").to_string()
        };
        Ok((repo, head))
    }

    /// One file of a task's work as it is, whole, for the person to save.
    pub fn task_file_whole(&self, task_id: i64, path: &str, at: &str) -> R<Value> {
        let (dir, head) = self.where_work_is(&self.row("tasks", task_id)?)?;
        let head = looked_at(&dir, head, at)?;
        whole_view(&dir, &head, path)
    }
}
