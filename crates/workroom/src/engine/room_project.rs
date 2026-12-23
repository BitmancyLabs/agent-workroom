//! The project a team chat is about, and the folders its agents read together.
//!
//! The person may say which project a team chat is about, when they make it or later (`rooms.project`). Each of its
//! agents is then shown the project's folder, read-only, as a folder shared with its chat (`shares.rs`, kept there with
//! `by` as [`BY_ROOM`], so that naming another project takes back these and none the person shared themselves). They
//! read the brief there and write in the team's files; what goes into the project the person puts there
//! (`chat_files.rs`). It has to be a project of the team chat's organization.
//!
//! An agent that asks to read another folder asks for itself, but the team works on one thing: the person can let every
//! agent of the team chat read it with one answer, and the one that asked goes on in the team chat.

use super::*;

/// Who shared a folder, for the ones that come with a team chat's project.
const BY_ROOM: &str = "room";

/// How much of a project's name the agents are told.
const NAME_TOLD: usize = 80;

impl Engine {
    /// The project named in `body`, checked for a team chat of `org`: None for none (`null`, 0 or not there).
    pub(super) fn project_for_room(&self, body: &Value, org: &str) -> R<Option<rows::Project>> {
        let id = match &body["project"] {
            Value::Null => 0,
            given => given
                .as_i64()
                .ok_or_else(|| no(400, "project: the number of a project, or null for none"))?,
        };
        if id == 0 {
            return Ok(None);
        }
        let project = self.project(id)?;
        if project.is_chats() {
            return Err(no(400, "the quick chats are no project"));
        }
        if self.agents().org_of(project.folder()) != org {
            return Err(no(
                400,
                format!(
                    "{:?} is a project of another organization than this team chat",
                    project.name
                ),
            ));
        }
        self.shareable(project.id, project.folder())?;
        Ok(Some(project))
    }

    /// Show the project's folder to every agent of a team chat, from each one's next turn.
    pub(super) fn show_project(&self, chats: &[i64], project: &rows::Project) -> R<()> {
        let what = format!(
            "the folder of the project \u{201c}{}\u{201d}, which this team chat is about",
            clip(&project.name.replace(char::is_control, " "), NAME_TOLD)
        );
        for chat in chats {
            self.share_with_chat(*chat, project.folder(), &what, BY_ROOM)?;
        }
        Ok(())
    }

    /// The person says which project a team chat is about, another than before, or none: `{"project": N}` or null. The
    /// folder that came with the one before is taken back.
    pub fn room_project(&self, id: i64, body: &Value) -> R<Value> {
        let room = self.room_row(id)?;
        let project = self.project_for_room(body, room["org"].as_str().unwrap_or(""))?;
        let chats: Vec<i64> = self
            .room_members(id)?
            .iter()
            .filter_map(|m| m["task_id"].as_i64())
            .collect();
        {
            // Two answers at once, from two windows, go one after the other.
            let _one = lock(&rooms::TURNING);
            let before = self.with_room(&chats)?;
            if let Some(p) = &project {
                self.show_project(&chats, p)?;
            }
            for share in before {
                if project.as_ref().map(|p| json!(p.folder())) != Some(share["folder"].clone()) {
                    self.remove_share(share["id"].as_i64().unwrap_or(0))?;
                }
            }
            let to = project.as_ref().map_or(0, |p| p.id);
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE rooms SET project = ?1 WHERE id = ?2",
                    params![to, id],
                )
            })?;
        }
        let name = project.as_ref().map(|p| p.name.clone());
        self.happened(
            "person",
            "room.project",
            &format!("room/{id}"),
            json!({"project": project.as_ref().map(|p| p.id), "name": name.unwrap_or_else(|| "no project".into())}),
        );
        self.room_changed(id);
        self.room_view(id)
    }

    /// The folders these chats are shown because of their team chat's project.
    fn with_room(&self, chats: &[i64]) -> R<Vec<Value>> {
        let all = self.db(|c| {
            db::rows(
                c,
                "SELECT id, task_id, folder FROM shares WHERE state = 'allowed' AND by = ?1 ORDER BY id",
                params![BY_ROOM],
            )
        })?;
        Ok(all
            .into_iter()
            .filter(|s| s["task_id"].as_i64().is_some_and(|t| chats.contains(&t)))
            .collect())
    }

    /// The project a team chat is about, as its page shows it; null for none.
    pub(super) fn project_of_room(&self, room: &Value) -> Value {
        match self.project(room["project"].as_i64().unwrap_or(0)) {
            Ok(p) => json!({"id": p.id, "name": p.name}),
            Err(_) => Value::Null,
        }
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
        let mut did = self.allow_share(
            share,
            &json!({"folder": body["folder"], "for": "task", "tell": false}),
        )?;
        let allowed = self.row("shares", share)?;
        let mut left_out = Vec::new();
        let all = body["all"] == json!(true);
        for m in members.iter().filter(|m| all && *m != asker) {
            let chat = m["task_id"].as_i64().unwrap_or(0);
            let (folder, what) = (&allowed["folder"], &allowed["what"]);
            if let Err(e) = self.share_with_chat(
                chat,
                folder.as_str().unwrap_or(""),
                what.as_str().unwrap_or(""),
                "person",
            ) {
                left_out.push(format!("{}: {}", m["name"].as_str().unwrap_or(""), e.text));
            }
        }
        let task_id = ask["task_id"].as_i64().unwrap_or(0);
        let at = did["at"].as_str().unwrap_or("").to_string();
        did["told"] = if self.asked_in_room(id, ask["from_turn"].as_i64().unwrap_or(0)) {
            let text = format!(
                "@{} I shared the folder you asked for with {}, read-only, at `{at}`. Go on with what you asked it for.",
                asker["agent"].as_str().unwrap_or(""),
                if all { "everyone here" } else { "you" }
            );
            match self.room_say(id, &json!({"text": text})) {
                Ok(_) => json!(true),
                Err(e) => json!(e.text),
            }
        } else {
            self.tell_shared(task_id, ask["what"].as_str().unwrap_or(""), &at, "task")
        };
        did["left_out"] = json!(left_out);
        self.room_changed(id);
        Ok(did)
    }

    /// Whether the team chat began this turn, and not a message in the agent's own chat.
    fn asked_in_room(&self, id: i64, turn: i64) -> bool {
        self.row("turns", turn)
            .is_ok_and(|t| t["by"] == format!("room:{id}"))
    }
}
