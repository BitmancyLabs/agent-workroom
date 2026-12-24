//! One file of a commit: as the page shows it (a picture, a document's words, a table), and whole, for the person to
//! save where they like. Read from the commit, never from the files on disk.

use base64ct::{Base64, Encoding};

use super::*;

/// The largest file that is handed over whole.
pub(super) const WHOLE: usize = 25 << 20;

/// The most of a text, and of a picture or an office file, that the page is given to show.
const TEXT: usize = 1 << 20;
const PICTURE: usize = 5 << 20;

/// Whether a path is a picture by its name. Its bytes have the last word ([`picture`]).
fn named_picture(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp"]
        .iter()
        .any(|end| lower.ends_with(end))
}

/// The kind of picture a file is, by its first bytes.
fn picture(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

/// How much of a file is read to show it. A Word document or an Excel workbook is read for its text (`office`), from up
/// to a picture's size.
fn most(path: &str) -> usize {
    if named_picture(path) || office::kind_of(path).is_some() {
        PICTURE
    } else {
        TEXT
    }
}

/// One file at `commit` as the page shows it, named as the `side` it was asked for: text up to 1 MB, a picture (PNG,
/// JPEG, GIF or WebP, by its name and its first bytes) up to 5 MB as base64, what a Word document or an Excel workbook
/// says. `kind` is `missing` where the commit has no such file.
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

/// The file's kind and what is shown of it; `cut` when `bytes` are not all of it. A file that only its name calls a
/// picture is shown as what it is, and of a text no more than of any other text.
fn looks(path: &str, bytes: &[u8], cut: bool) -> Value {
    let picture = named_picture(path).then(|| picture(bytes)).flatten();
    let office = office::kind_of(path).is_some();
    match picture {
        _ if cut && (picture.is_some() || office) => json!({"kind": "too_large", "max": PICTURE}),
        Some(t) => {
            json!({"kind": "image", "type": t, "size": bytes.len(), "data": Base64::encode_string(bytes)})
        }
        None if office => office::read(path, bytes),
        None if bytes.contains(&0) => json!({"kind": "binary", "size": bytes.len()}),
        None => {
            let part = &bytes[..bytes.len().min(TEXT)];
            json!({"kind": "text", "text": String::from_utf8_lossy(part), "cut": cut || part.len() < bytes.len()})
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

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
    const JPEG: &[u8] = b"\xff\xd8\xff\xe0\0\x10JFIF\0";
    const GIF: &[u8] = b"GIF89a\x01\0\x01\0";
    const WEBP: &[u8] = b"RIFF\x24\0\0\0WEBPVP8 ";

    /// `start`, filled up to `len` bytes.
    fn long(start: &[u8], len: usize) -> Vec<u8> {
        let mut v = start.to_vec();
        v.resize(len, b'a');
        v
    }

    #[test]
    fn a_text_named_like_a_picture_is_shown_as_text() {
        for name in ["notes.png", "notes.JPG", "a/notes.jpeg", "n.gif", "n.webp"] {
            let v = opened(name, b"Two words\n");
            assert_eq!(
                v,
                json!({"kind": "text", "text": "Two words\n", "cut": false, "path": name})
            );
        }
        // Words that only begin like a signature, and a file with nothing in it.
        for text in ["", "GIF", "GIF89 is a format", "RIFF, and later WEBP"] {
            let v = opened("notes.png", text.as_bytes());
            assert_eq!((&v["kind"], &v["text"]), (&json!("text"), &json!(text)));
        }
    }

    #[test]
    fn a_long_text_named_like_a_picture_is_cut_as_a_text_is() {
        // Within a picture's limit, and past it: never sent whole, and never "too large".
        for len in [TEXT + 1, PICTURE, PICTURE + 1] {
            let v = opened("notes.png", &long(b"", len));
            assert_eq!((&v["kind"], &v["cut"]), (&json!("text"), &json!(true)));
            assert_eq!(v["text"].as_str().map(str::len), Some(TEXT), "of {len}");
        }
        let v = opened("notes.png", &long(b"", TEXT));
        assert_eq!((&v["kind"], &v["cut"]), (&json!("text"), &json!(false)));
    }

    #[test]
    fn other_bytes_named_like_a_picture_are_binary() {
        let zip = b"PK\x03\x04\0\0".as_slice();
        for bytes in [zip.to_vec(), long(zip, PICTURE + 1)] {
            let v = opened("notes.png", &bytes);
            assert_eq!(v["kind"], "binary");
            assert!(v.get("data").is_none());
        }
    }

    #[test]
    fn a_picture_is_shown_with_the_type_its_bytes_say() {
        for (bytes, kind) in [
            (PNG, "image/png"),
            (JPEG, "image/jpeg"),
            (GIF, "image/gif"),
            (WEBP, "image/webp"),
        ] {
            let v = opened("photo.png", bytes);
            assert_eq!((&v["kind"], &v["type"]), (&json!("image"), &json!(kind)));
            assert_eq!(v["data"], json!(Base64::encode_string(bytes)));
        }
        let v = opened("photo.png", &long(PNG, PICTURE));
        assert_eq!(v["kind"], "image");
        let v = opened("photo.png", &long(JPEG, PICTURE + 1));
        assert_eq!(
            (&v["kind"], &v["max"]),
            (&json!("too_large"), &json!(PICTURE))
        );
    }

    #[test]
    fn other_names_are_shown_as_before() {
        assert_eq!(opened("notes.txt", b"Two words\n")["kind"], "text");
        let v = opened("offer.docx", &long(b"", PICTURE + 1));
        assert_eq!(v["kind"], "too_large");
    }
}
