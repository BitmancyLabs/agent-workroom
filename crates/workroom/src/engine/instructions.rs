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
/// The longest name and one-line goal of a project, in characters.
pub const MAX_NAME: usize = 80;
pub const MAX_ABOUT: usize = 300;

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

    /// Rename a project, or set the one line that says what it is for (its goal), or both: `{"name", "about"}`, each
    /// left as it is when not sent. The name is how the page and the agents call it; its folder does not change. In
    /// the record: `project.describe`, by the person.
    pub fn describe_project(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"].as_str() == Some(chats::CHATS) {
            return Err(no(409, "quick chats are not a project to rename"));
        }
        let one_line = |key: &str, most: usize, empty_ok: bool| -> R<Option<String>> {
            let Some(v) = body.get(key).filter(|v| !v.is_null()) else {
                return Ok(None);
            };
            let text = v
                .as_str()
                .ok_or_else(|| no(400, format!("{key}: text")))?
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if (!empty_ok && text.is_empty()) || text.chars().count() > most {
                let least = if empty_ok { 0 } else { 1 };
                return Err(no(
                    400,
                    format!("{key}: one line of {least} to {most} characters"),
                ));
            }
            Ok(Some(text))
        };
        let name = one_line("name", MAX_NAME, false)?;
        let about = one_line("about", MAX_ABOUT, true)?;
        if name.is_none() && about.is_none() {
            return Err(no(
                400,
                "send {\"name\": \"...\"}, {\"about\": \"...\"} or both",
            ));
        }
        let name = name.unwrap_or_else(|| project["name"].as_str().unwrap_or("").to_string());
        let about = about.unwrap_or_else(|| project["about"].as_str().unwrap_or("").to_string());
        if project["name"].as_str() == Some(name.as_str())
            && project["about"].as_str() == Some(about.as_str())
        {
            return Ok(project);
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE projects SET name = ?1, about = ?2 WHERE id = ?3",
                params![name, about, project_id],
            )
        })?;
        self.rec(
            "person",
            "project.describe",
            &format!("project/{project_id}"),
            json!({"project": project_id, "name": name, "was": project["name"], "about": about}),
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
        let about = project["about"].as_str().unwrap_or("").trim();
        let goal = if about.is_empty() {
            String::new()
        } else {
            format!("\n\nWhat the project {name:?} is for, in the person's words: {about}")
        };
        let told = if text.is_empty() {
            String::new()
        } else {
            format!("\n\nThe person's instructions for every task of the project {name:?}, which you follow:\n\n{text}")
        };
        (!goal.is_empty() || !told.is_empty()).then(|| format!("{goal}{told}"))
    }
}
