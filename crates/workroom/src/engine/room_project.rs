//! The project a team chat is about, and the folders its agents read together.
//!
//! The person may say which project of the team chat's organization it is about, when they make it or later
//! (`rooms.project`). While it is, each of its agents is shown the project's folder, read-only, as a folder the person
//! shared (`shares.rs`, `project_of_team`): nothing is kept for each agent, so none is left with a folder the team chat is
//! not about any more. They read the brief there and write in the team's files; what goes into the project the person
//! puts there (`chat_files.rs`).
//!
//! An agent that asks to read another folder asks for itself, but the team works on one thing: the person can let every
//! agent of the team chat read it with one answer, and the one that asked goes on in the team chat.

use super::shares::{share_lines, BY_ROOM};
use super::*;

impl Engine {
    /// The project named in `body`, checked for a team chat of `org`: 0 for none (`null`, 0 or not there).
    pub(super) fn project_for_room(&self, body: &Value, org: &str) -> R<i64> {
        let id = match &body["project"] {
            Value::Null => 0,
            given => given
                .as_i64()
                .ok_or_else(|| no(400, "project: the number of a project, or null for none"))?,
        };
        if id == 0 {
            return Ok(0);
        }
        let project = self.project(id)?;
        if project.is_chats() {
            return Err(no(400, "the quick chats are no project"));
        }
        if self
            .room_reads(&json!({"project": id, "org": org}))
            .is_none()
        {
            return Err(no(
                400,
                format!(
                    "{:?} is archived, or a project of another organization than this team chat",
                    project.name
                ),
            ));
        }
        self.shareable(self.chats_project()?, project.folder())?;
        Ok(id)
    }

    /// Whether each of these agents may speak in a team chat about a project (`for_project.rs`). One about none (0) may have
    /// any agent of its organization. One whose file is gone since is in the team chat already, and is not asked about.
    pub(super) fn agents_for_room(&self, about: i64, agents: &[String]) -> R<()> {
        if about == 0 {
            return Ok(());
        }
        let project = self.row("projects", about)?;
        let org = self.org_of_project(&project);
        for id in agents {
            if let Ok(a) = agents_page::named_agent(&org, id) {
                self.may_be_used(&for_project::Put::agent(&a), &project)?;
            }
        }
        Ok(())
    }

    /// The person says which project a team chat is about, another than before, or none: `{"project": N}` or null.
    /// Counts from each agent's next turn.
    pub fn room_project(&self, id: i64, body: &Value) -> R<Value> {
        let room = self.room_row(id)?;
        let project = self.project_for_room(body, room["org"].as_str().unwrap_or(""))?;
        // The project it is about already stays, wherever the files of its agents say they are for by now.
        if room["project"].as_i64() != Some(project) {
            let members = self.room_members(id)?;
            let agents = members.iter().filter_map(|m| m["agent"].as_str());
            self.agents_for_room(project, &agents.map(str::to_string).collect::<Vec<_>>())?;
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE rooms SET project = ?1 WHERE id = ?2",
                params![project, id],
            )
        })?;
        let name = self.project(project).map(|p| p.name);
        self.happened(
            "person",
            "room.project",
            &format!("room/{id}"),
            json!({"project": project, "name": name.unwrap_or_else(|_| "no project".into())}),
        );
        self.room_changed(id);
        self.room_view(id)
    }

    /// The project a team chat is about, as its page shows it; null for none, and for one its agents may not read now.
    pub(super) fn project_of_room(&self, room: &Value) -> Value {
        self.room_reads(room)
            .map_or(Value::Null, |p| json!({"id": p.id, "name": p.name}))
    }

    /// The person lets an agent of a team chat read the folder it asked for (`folder`), or with `"all": true` every
    /// agent of it. The one that asked in the team chat goes on there, so the others read what comes of it; one that
    /// asked in its own chat goes on in that.
    pub fn allow_in_room(self: &Arc<Self>, id: i64, share: i64, body: &Value) -> R<Value> {
        let members = self.room_members(id)?;
        let ask = self.row("shares", share)?;
        let asker = members
            .iter()
            .find(|m| m["task_id"] == ask["task_id"])
            .ok_or_else(|| no(404, "no agent of this team chat asked for that"))?;
        let name = |m: &Value| m["name"].as_str().unwrap_or("").to_string();
        let task_id = asker["task_id"].as_i64().unwrap_or(0);
        if self.task(task_id)?.is_closed() {
            return Err(no(
                409,
                format!(
                    "{}'s own chat was discarded: it reads nothing now",
                    name(asker)
                ),
            ));
        }
        let mut did = self.allow_share(
            share,
            &json!({"folder": body["folder"], "for": "task", "tell": false}),
        )?;
        let allowed = self.row("shares", share)?;
        let folder = allowed["folder"].as_str().unwrap_or("");
        // The words of the ask are the agent's: the others are told whose ask it was, not those.
        let what = format!("a folder {} asked to read", name(asker));
        let all = body["all"] == json!(true);
        let (mut left_out, mut why) = (Vec::new(), Vec::new());
        for m in members.iter().filter(|m| all && *m != asker) {
            let chat = m["task_id"].as_i64().unwrap_or(0);
            if self.task(chat).is_ok_and(|t| t.is_closed()) {
                continue;
            }
            if let Err(e) = self.share_with_chat(chat, folder, &what) {
                left_out.push(name(m));
                why.push(format!("{}: {}", name(m), e.text));
            }
        }
        did["told"] = if self.asked_in_room(id, ask["from_turn"].as_i64().unwrap_or(0)) {
            let whom = match (all, left_out.is_empty()) {
                (false, _) => "you, read-only".into(),
                (true, true) => "everyone here, read-only".into(),
                (true, false) => {
                    format!("everyone here but {}, read-only", left_out.join(" and "))
                }
            };
            let text = format!(
                "@{} I shared the folder you asked for with {whom}. Go on with what you asked it for.",
                asker["agent"].as_str().unwrap_or(""),
            );
            match self.room_say(id, &json!({"text": text})) {
                Ok(_) => json!(true),
                Err(e) => json!(e.text),
            }
        } else {
            let at = did["at"].as_str().unwrap_or("").to_string();
            self.tell_shared(task_id, ask["what"].as_str().unwrap_or(""), &at, "task")
        };
        did["left_out"] = json!(why);
        self.room_changed(id);
        Ok(did)
    }

    /// What an agent of a team chat is told, as each turn of its begins, of the person's folders its sandbox shows (`shown`): some
    /// agent programs are told the rest only when their conversation begins, and this may have changed since. Empty for
    /// a task of no team chat.
    pub(super) fn folders_told(&self, task: &Value, shown: &[Value]) -> String {
        if task["room"].as_str().unwrap_or("").is_empty() {
            return String::new();
        }
        if shown.is_empty() {
            return "No folder of the person's is shared with you now.".into();
        }
        let project = if shown.iter().any(|s| s["by"] == BY_ROOM) {
            "Look in the project's folder first for what they gave the team to go by (a brief, prices, notes). To \
             change one of its files, write the whole new version into your working folder under the same path: the \
             person puts it into the project. "
        } else {
            ""
        };
        format!(
            "Folders of the person's you can read now, read-only:\n{}\n{project}Another agent may find the same folder \
             under another name.",
            share_lines(shown).join("\n")
        )
    }

    /// Whether the team chat began this turn, and not a message in the agent's own chat.
    fn asked_in_room(&self, id: i64, turn: i64) -> bool {
        self.row("turns", turn)
            .is_ok_and(|t| t["by"] == format!("room:{id}"))
    }
}
