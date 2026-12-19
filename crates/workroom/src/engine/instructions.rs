//! A project's instructions: the person's standing words for every agent that works on the project, written on the
//! page (the project's settings), as a Claude project's instructions are. They are not a file in the project: a
//! project's own `AGENTS.md` or `CLAUDE.md` is read as ever (`turn/spawn.rs`), and a project that is a plain folder,
//! or one whose files are not the person's to change, has these too.
//!
//! The agent is told them at the start of each turn, after its organization's and goal's notes and before its named
//! agent's instructions and the project's files, so a change reaches the next turn of every task of the project. In
//! the record: `project.instructions`, by the person, with the text's SHA-256.

use super::*;

/// The longest instructions, in characters.
pub const MAX_INSTRUCTIONS: usize = 8000;

impl Engine {
    /// Set or clear a project's instructions. Empty means none.
    pub fn set_instructions(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"].as_str() == Some(chats::CHATS) {
            return Err(no(409, "quick chats have no project instructions"));
        }
        let text = body["text"]
            .as_str()
            .ok_or_else(|| no(400, "send {\"text\": \"...\"}; empty text means none"))?
            .trim()
            .to_string();
        if text.chars().count() > MAX_INSTRUCTIONS || text.contains('\0') {
            return Err(no(
                400,
                format!("a project's instructions are at most {MAX_INSTRUCTIONS} characters"),
            ));
        }
        if project["instructions"].as_str() == Some(text.as_str()) {
            return Ok(project);
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE projects SET instructions = ?1 WHERE id = ?2",
                params![text, project_id],
            )
        })?;
        self.rec(
            "person",
            "project.instructions",
            &format!("project/{project_id}"),
            json!({"project": project_id, "text": text, "sha256": ledger::hex::sha256_hex(&text)}),
        )
        .map_err(|e| {
            no(
                500,
                format!("the change could not be written to the record: {e}"),
            )
        })?;
        self.emit(0, 0, "state", json!({"project": project_id}));
        self.row("projects", project_id)
    }

    /// The project's instructions as they are now, for the agent of a turn on it.
    pub(in crate::engine) fn instructions_note(&self, ctx: &TurnCtx) -> Option<String> {
        let task = self.task(ctx.task_id).ok()?;
        let project = self.row("projects", task.project_id).ok()?;
        let text = project["instructions"].as_str().unwrap_or("").trim();
        let name = project["name"].as_str().unwrap_or("");
        (!text.is_empty()).then(|| {
            format!("\n\nThe person's instructions for every task of the project {name:?}, which you follow:\n\n{text}")
        })
    }
}
