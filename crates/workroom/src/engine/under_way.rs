//! The items under way in a workflow, for the page's picture of it: in which step each one is, whether something works
//! on it now, and the moves it made last, so that the page can show it going along the arrows.

use super::orgs::usable;
use super::task_facts::step_of;
use super::*;
use crate::workflows;

/// The most items an answer names: the ones that came to their step last.
const MOST: i64 = 200;
/// How many of an item's last moves are told: a page that asks again soon misses none, also of a few quick ones.
const MOVES: i64 = 8;
/// How many seconds an item closed as it came to its last step is still told of, for the page to show it on its way.
const ARRIVES: i64 = 60;

impl Engine {
    /// `GET /api/orgs/ORG/workflows/ID/items`. Only items of this organization, in any of its projects, that are not
    /// finished, closed or discarded; and, for a moment, one its workflow closed as it came to a final step with nothing
    /// changed: it is closed at once there, and the page still shows its way into that step. An item goes on by the
    /// workflow of the organization it was made in, also once its project was put in another: this one is told nothing of
    /// it any more.
    pub fn workflow_items(&self, org: &str, id: &str) -> R<Value> {
        usable(org)?;
        if !workflows::word_ok(id) {
            return Err(not_found("workflow", id));
        }
        // Read before the items, so that a move made in between counts as a later one.
        let last = self.db(|c| db::rows(c, "SELECT COALESCE(MAX(id), 0) AS id FROM events", []))?;
        let (rows, acted_on) = self.with_acted_on(|| {
            self.db(|c| {
                db::rows(
                    c,
                    // A task from before organizations has none written, and is in the built-in one.
                    "SELECT id, project_id, title, state, step, step_ts, created_ts, flow, workflow, workflow_sha FROM seen_tasks \
                     WHERE workflow = ?1 AND COALESCE(NULLIF(org, ''), ?2) = ?3 AND (state NOT IN ('merged', 'done', 'discarded') \
                       OR (state = 'done' AND step_ts > ?5)) \
                     ORDER BY step_ts DESC, id DESC LIMIT ?4",
                    params![id, crate::orgs::DEFAULT, org, MOST, now() - ARRIVES],
                )
            })
        })?;
        let here = self.projects_in(org)?;
        let mut items = Vec::new();
        for t in &rows {
            if !here.iter().any(|p| p["id"] == t["project_id"]) {
                continue;
            }
            // Closed in a step on the way, by a person or a coordinator: it is in no step any more.
            if TaskState::is_closed(t) && !self.in_a_final_step(t) {
                continue;
            }
            let task_id = t["id"].as_i64().unwrap_or(0);
            let status = self.flow_status(t, acted_on.has(t));
            items.push(json!({
                "id": task_id,
                "project": t["project_id"],
                "title": t["title"],
                "step": t["step"],
                "working": t["state"] == "working" || status["busy"] == json!(true),
                "moves": self.last_moves(task_id)?,
            }));
        }
        Ok(json!({"org": org, "workflow": id, "last": last[0]["id"], "items": items}))
    }

    fn in_a_final_step(&self, t: &Value) -> bool {
        self.version(t["workflow_sha"].as_str().unwrap_or(""))
            .is_ok_and(|p| {
                step_of(&p, t["step"].as_str().unwrap_or(""))
                    .is_some_and(|s| s["final"] == json!(true))
            })
    }

    /// The last moves of an item, oldest first, each with a number that grows from one to the next (`n`).
    fn last_moves(&self, task_id: i64) -> R<Vec<Value>> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT id, data FROM events WHERE kind = 'note' AND task_id = ?1 AND data LIKE '%\"moved\"%' ORDER BY id DESC LIMIT ?2",
                params![task_id, MOVES],
            )
        })?;
        Ok(rows
            .iter()
            .rev()
            .filter_map(|r| {
                let data: Value = serde_json::from_str(r["data"].as_str()?).ok()?;
                let m = &data["moved"];
                // `again` is a step run once more, not a move.
                (m["from"] != m["to"] || m["word"].is_string()).then(
                    || json!({"n": r["id"], "from": m["from"], "to": m["to"], "word": m["word"]}),
                )
            })
            .collect())
    }
}
