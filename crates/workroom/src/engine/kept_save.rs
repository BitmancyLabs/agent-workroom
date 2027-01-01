//! Saving a plain folder as it is now, before anything reads its history (`kept.rs` says when). What a cut undo or finish
//! left half done in it is taken back first: nothing else can be done with the folder until then.
//!
//! Area: Finish.

use super::*;

impl Engine {
    /// Save a kept project's folder as it is now, before `why` ("task 4 started"). Nothing for a git project of the
    /// person's own, and nothing when no file changed since the last save.
    pub(super) fn save_kept(&self, project: &Value, why: &str) -> R<()> {
        if !kept::is_kept(project) {
            return Ok(());
        }
        let dir = Path::new(project.folder());
        let saved = self
            .kept_comes_free(project)
            .and_then(|()| worktree::save_folder(dir, &format!("{}{why}", kept::YOUR_OWN)))
            .map_err(|e| {
                no(
                    409,
                    format!("Workroom could not save your folder's newest files first, so nothing was done: {e}"),
                )
            })?;
        if let Some(commit) = saved {
            self.happened(
                "workroom",
                "folder.save",
                &format!("project/{}", project["id"].as_i64().unwrap_or(0)),
                json!({"path": dir.to_string_lossy(), "commit": commit, "before": why}),
            );
        }
        Ok(())
    }

    /// Take back what an undo or a finish of Workroom's own left half done in a plain folder, where that can be: before
    /// each save, as nothing else can be done with the folder until then. An error: an undo is in it still. It costs two
    /// short calls of git where there is nothing.
    pub(super) fn kept_comes_free(&self, project: &Value) -> Result<(), String> {
        let folder = Path::new(project.folder());
        worktree::take_back_undo(folder, finish_line::COPY)?;
        if worktree::merge_head(folder).is_some() {
            // Who is at the line has looked at it already, or is just putting it there.
            if let Some(moving) = self.finish_begin(project["id"].as_i64().unwrap_or(0)) {
                self.finish_half_left(project);
                drop(moving);
                self.finish_soon();
            }
        }
        Ok(())
    }
}
