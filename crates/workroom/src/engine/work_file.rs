//! One file of a commit: as the page shows it (a picture, a document's words, a table), and whole, for the person to
//! save where they like. Read from the commit, never from the files on disk.

use base64ct::{Base64, Encoding};

use super::*;

/// The largest file that is handed over whole.
pub(super) const WHOLE: usize = 25 << 20;

/// The most of a text, and of a picture or an office file, that the page is given to show.
const TEXT: usize = 1 << 20;
const PICTURE: usize = 5 << 20;

/// The kind of picture a path is, by its name.
fn picture(path: &str) -> Option<&'static str> {
    let lower = path.to_ascii_lowercase();
    [
        ("png", "image/png"),
        ("jpg", "image/jpeg"),
        ("jpeg", "image/jpeg"),
        ("gif", "image/gif"),
        ("webp", "image/webp"),
    ]
    .iter()
    .find(|(end, _)| lower.ends_with(&format!(".{end}")))
    .map(|(_, t)| *t)
}

/// How much of a file is read to show it. A Word document or an Excel workbook is read for its text (`office`), from up
/// to a picture's size.
fn most(path: &str) -> usize {
    if picture(path).is_some() || office::kind_of(path).is_some() {
        PICTURE
    } else {
        TEXT
    }
}

/// One file at `commit` as the page shows it, named as the `side` it was asked for: text up to 1 MB, a picture (PNG,
/// JPEG, GIF or WebP, by its name) up to 5 MB as base64, what a Word document or an Excel workbook says. `kind` is
/// `missing` where the commit has no such file.
pub(super) fn shown(dir: &Path, commit: &str, path: &str, side: &str) -> Value {
    let mut v = match worktree::blob_at(dir, commit, path, most(path)) {
        Some((bytes, cut)) => looks(path, &bytes, cut),
        None => json!({"kind": "missing"}),
    };
    v["path"] = json!(path);
    v["side"] = json!(side);
    v
}

/// A file the person opens from a list, by its bytes, as the page shows it ([`shown`]).
pub(super) fn opened(path: &str, bytes: &[u8]) -> Value {
    let part = &bytes[..bytes.len().min(most(path))];
    let mut v = looks(path, part, part.len() < bytes.len());
    v["path"] = json!(path);
    v
}

/// The file's kind and what is shown of it; `cut` when `bytes` are not all of it.
fn looks(path: &str, bytes: &[u8], cut: bool) -> Value {
    let picture = picture(path);
    let office = office::kind_of(path).is_some();
    match picture {
        _ if cut && (picture.is_some() || office) => json!({"kind": "too_large", "max": PICTURE}),
        Some(t) => {
            json!({"kind": "image", "type": t, "size": bytes.len(), "data": Base64::encode_string(bytes)})
        }
        None if office => office::read(path, bytes),
        None if bytes.contains(&0) => json!({"kind": "binary", "size": bytes.len()}),
        None => json!({"kind": "text", "text": String::from_utf8_lossy(bytes), "cut": cut}),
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
        let repo = PathBuf::from(project.folder());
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
