//! What a person is shown of a trial (`trials.rs`): on the card of the suggestion how the two attempts stand, and on their
//! page what is tried. What each attempt did is read by the card from the page's own answer (`attempts_view.rs`), so the
//! two never differ.
//!
//! The words of a trial are its organization's. Where its project is in another one by now, its page says only that it was
//! a trial, and the card only that the project moved.
//!
//! Area: Turns.

use super::attempts::{names_in_trial, page_of};
use super::attempts_row::Piece;
use super::*;

/// The last trial of each suggestion that waits, and the title of the task it did again.
const LAST: &str = "SELECT r.*, t.project_id, t.state, k.title AS task_title \
     FROM trials r JOIN tries t ON t.id = r.try_id JOIN suggestions s ON s.id = r.suggestion \
       LEFT JOIN seen_tasks k ON k.id = r.from_task \
     WHERE s.state = 'open' AND r.try_id = (SELECT MAX(l.try_id) FROM trials l WHERE l.suggestion = r.suggestion)";

fn names(trial: &Value) -> [&'static str; 2] {
    let word = |key: &str| trial[key].as_str().unwrap_or("");
    names_in_trial(word("kind"), word("action"))
}

/// What the card and the page both say: which task was done again, and the words that were tried.
fn tried(trial: &Value, title: &Value) -> Value {
    json!({
        "task": {"id": trial["from_task"], "title": title}, "text": trial["text"], "was": trial["was"],
        "stepless": trial["stepless"] == json!(1), "names": names(trial),
    })
}

impl Engine {
    /// Put on each suggestion that waits what its last trial is, with how the two stand while it is open (`words`).
    pub(super) fn say_trials(&self, state: &mut Value, pieces: &[Piece]) {
        let Some(open) = state["suggestions"]
            .as_array_mut()
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        let trials = self.db(|c| db::rows(c, LAST, [])).unwrap_or_default();
        for s in open {
            let Some(t) = trials.iter().find(|t| t["suggestion"] == s["id"]) else {
                continue;
            };
            if !self.trial_is_here(t) {
                s["trial"] = json!({"moved": true});
                continue;
            }
            let id = t["try_id"].as_i64().unwrap_or(0);
            let piece = pieces.iter().find(|p| p.stands().0 == id);
            let mut said = tried(t, &t["task_title"]);
            said["try"] = json!(id);
            said["project_id"] = t["project_id"].clone();
            said["page"] = json!(page_of(t["project_id"].as_i64().unwrap_or(0), id));
            said["open"] = json!(t["state"] == "open");
            said["runs"] = json!(piece.is_some_and(|p| p.runs));
            said["words"] = json!(piece.map_or("", |p| p.stands().1));
            s["trial"] = said;
        }
    }

    /// Put on the answer of a piece of work's page that it is a trial, and what is tried (`trial`), and give each attempt
    /// its name. Nothing for any other work.
    pub(super) fn say_trial(&self, view: &mut Value) -> R<()> {
        let id = view["id"].as_i64().unwrap_or(0);
        let Some(mut trial) = self.trial_row(id)? else {
            return Ok(());
        };
        let names = names(&trial);
        for (a, name) in view["attempts"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .zip(names)
        {
            a["name"] = json!(name);
        }
        let (kind, action) = (trial["kind"].clone(), trial["action"].clone());
        trial["project_id"] = view["project_id"].clone();
        if !self.trial_is_here(&trial) {
            view["title"] = json!(format!("Trial of a {}", kind.as_str().unwrap_or("note")));
            view["trial"] = json!({"moved": true, "kind": kind, "action": action, "names": names});
            return Ok(());
        }
        let (title, waits) = self.db(|c| {
            Ok((
                db::one(
                    c,
                    "SELECT title FROM seen_tasks WHERE id = ?1",
                    params![trial["from_task"].as_i64()],
                )?,
                db::one(
                    c,
                    "SELECT 1 AS open FROM suggestions WHERE id = ?1 AND state = 'open'",
                    params![trial["suggestion"].as_i64()],
                )?,
            ))
        })?;
        let mut said = tried(&trial, &title.unwrap_or_default()["title"]);
        for key in ["suggestion", "kind", "action", "note", "agent_name"] {
            said[key] = trial[key].clone();
        }
        // Its card is still there to go back to.
        said["waits"] = json!(waits.is_some());
        view["trial"] = said;
        Ok(())
    }
}
