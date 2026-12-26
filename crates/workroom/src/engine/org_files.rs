//! The files of the settings folder that the page writes (organizations, named agents, workflows, prompts), each
//! change written to the record. A file written is taken back when the record cannot take it; a removal is written
//! to the record first, so a removal that is not in it does not happen.

use std::path::Path;

use serde_json::{json, Value};

use super::{no, Engine, Refusal, R};
use crate::fsutil::{write_atomic, WriteOpts};

/// The record's `file`: the file's place inside the settings folder, which names nothing of the machine.
pub(super) fn inside(root: &Path, file: &Path) -> String {
    relative(root, file).to_string_lossy().into_owned()
}

/// A file's place inside `root`; the file as it is when it is not in it.
pub(super) fn relative<'a>(root: &Path, file: &'a Path) -> &'a Path {
    file.strip_prefix(root).unwrap_or(file)
}

/// One change of a file, as the record has it.
pub(super) struct FileEntry<'a> {
    pub action: &'a str,
    pub subject: &'a str,
    pub detail: Value,
}

/// The first of `ID`, `ID-2`, `ID-3` and so on that names no `.md` file of the folder yet, and no folder in it: what a
/// removed agent left there (its notes, where they could not be removed) is not the next one's. A link that leads
/// nowhere has its name too.
pub(super) fn free_id(dir: &Path, id: String) -> String {
    let taken = |id: &str| {
        let folder = dir.join(id);
        dir.join(format!("{id}.md")).symlink_metadata().is_ok()
            || folder.is_symlink()
            || folder.is_dir()
    };
    if !taken(&id) {
        return id;
    }
    let short: String = id.chars().take(36).collect();
    let short = short.trim_end_matches('-');
    (2..)
        .map(|n| format!("{short}-{n}"))
        .find(|id| !taken(id))
        .unwrap_or(id)
}

/// One change of a named agent's or a goal's file, in its organization.
pub(super) struct OrgFile<'a> {
    pub org: &'a str,
    pub root: &'a Path,
    pub file: &'a Path,
    pub action: &'a str,
    pub subject: &'a str,
}

impl Engine {
    /// Write to the record that a named agent's or a goal's file was just written: all it holds (`all`), with the
    /// file and the organization. As [`Engine::record_written`] otherwise.
    pub(super) fn record_org_file(&self, at: OrgFile, before: Option<&str>, all: Value) -> R<()> {
        let mut detail = all;
        detail["file"] = json!(inside(at.root, at.file));
        detail["org"] = json!(at.org);
        self.record_written(
            at.file,
            before,
            FileEntry {
                action: at.action,
                subject: at.subject,
                detail,
            },
        )
    }

    /// Remove a named agent's or a goal's file; the record keeps what it said (`text`).
    pub(super) fn remove_org_file(&self, at: OrgFile, id: &str, text: &str) -> R<()> {
        let detail =
            json!({"id": id, "org": at.org, "file": inside(at.root, at.file), "text": text});
        self.remove_recorded(
            &[at.file],
            FileEntry {
                action: at.action,
                subject: at.subject,
                detail,
            },
            cannot_remove,
        )
    }

    /// Write to the record, as the person, that `file` was just written. When the record cannot take it, the file
    /// is put back as it was, `before` (`None`: it was not there, and is removed), and the change is refused.
    pub(super) fn record_written(
        &self,
        file: &Path,
        before: Option<&str>,
        entry: FileEntry,
    ) -> R<()> {
        written_or_undone(file, before, || {
            self.rec("person", entry.action, entry.subject, entry.detail)
        })
    }

    /// Remove `files`, after the record took the removal (which holds what they said): when it cannot, nothing is
    /// removed. `cannot` words a file that could not be removed after all.
    pub(super) fn remove_recorded<P: AsRef<Path>>(
        &self,
        files: &[P],
        entry: FileEntry,
        cannot: impl Fn(&Path, std::io::Error) -> Refusal,
    ) -> R<()> {
        removed_after(
            files,
            || self.rec("person", entry.action, entry.subject, entry.detail),
            cannot,
        )
    }
}

/// `file` with the text it had before a change that is not to be; false where that could not be written.
pub(super) fn put_back(file: &Path, before: &str) -> bool {
    write_atomic(file, before.as_bytes(), WriteOpts::PLAIN).is_ok()
}

fn written_or_undone(
    file: &Path,
    before: Option<&str>,
    record: impl FnOnce() -> Result<(), String>,
) -> R<()> {
    let Err(e) = record() else {
        return Ok(());
    };
    let undone = match before {
        Some(text) => put_back(file, text),
        None => std::fs::remove_file(file).is_ok(),
    };
    Err(no(
        500,
        format!(
            "the change could not be written to the record ({e}), so it {}",
            if undone {
                "was taken back"
            } else {
                "is in the file but NOT in the record"
            }
        ),
    ))
}

fn removed_after<P: AsRef<Path>>(
    files: &[P],
    record: impl FnOnce() -> Result<(), String>,
    cannot: impl Fn(&Path, std::io::Error) -> Refusal,
) -> R<()> {
    record().map_err(|e| {
        no(
            500,
            format!("the change could not be written to the record ({e}), so nothing was removed"),
        )
    })?;
    for file in files {
        let file = file.as_ref();
        std::fs::remove_file(file).map_err(|e| cannot(file, e))?;
    }
    Ok(())
}

/// The words for a file that could not be removed, as most removals give them.
pub(super) fn cannot_remove(file: &Path, e: std::io::Error) -> Refusal {
    no(500, format!("cannot remove {}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_id_gets_a_number_and_stays_short() {
        let dir = testdir::TestDir::new("wr-org-files", "free");
        let take = |id: &str| std::fs::write(dir.join(format!("{id}.md")), "").unwrap();
        assert_eq!(free_id(&dir, "writer".into()), "writer");
        take("writer");
        assert_eq!(free_id(&dir, "writer".into()), "writer-2");
        take("writer-2");
        assert_eq!(free_id(&dir, "writer".into()), "writer-3");
        std::fs::create_dir(dir.join("left")).unwrap();
        assert_eq!(free_id(&dir, "left".into()), "left-2");
        // Cut to leave room for the number, and never at a dash before it.
        let long = format!("{}-{}", "a".repeat(35), "b".repeat(4));
        take(&long);
        assert_eq!(free_id(&dir, long), format!("{}-2", "a".repeat(35)));
    }

    #[test]
    fn a_file_is_named_by_its_place_in_the_folder() {
        let root = Path::new("/settings");
        assert_eq!(
            inside(root, Path::new("/settings/orgs/a/agents/b.md")),
            "orgs/a/agents/b.md"
        );
        // One outside it is named as it is.
        assert_eq!(
            inside(root, Path::new("/elsewhere/b.md")),
            "/elsewhere/b.md"
        );
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("wr-org-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_the_record_did_not_take_is_put_back() {
        let dir = folder("written");
        let file = dir.join("a.md");
        // Changed: the text from before is there again, written whole.
        std::fs::write(&file, "new").unwrap();
        let refused = written_or_undone(&file, Some("old"), || Err("full".into())).unwrap_err();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "old");
        assert!(
            refused.text.contains("(full), so it was taken back"),
            "{}",
            refused.text
        );
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("a.md")]);
        // Made: it is gone again.
        assert!(written_or_undone(&file, None, || Err("full".into())).is_err());
        assert!(!file.exists());
        // Taken: left as written.
        std::fs::write(&file, "new").unwrap();
        written_or_undone(&file, Some("old"), || Ok(())).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_removal_is_in_the_record_before_the_file_goes() {
        let dir = folder("removed");
        let file = dir.join("a.md");
        std::fs::write(&file, "text").unwrap();
        // The record could not take it: nothing is removed.
        let refused = removed_after(&[&file], || Err("full".into()), cannot_remove).unwrap_err();
        assert!(
            refused.text.contains("so nothing was removed"),
            "{}",
            refused.text
        );
        assert!(file.exists());
        // The file is still there when the record is written.
        let mut there_when_recorded = false;
        removed_after(
            &[&file],
            || {
                there_when_recorded = file.exists();
                Ok(())
            },
            cannot_remove,
        )
        .unwrap();
        assert!(there_when_recorded);
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
