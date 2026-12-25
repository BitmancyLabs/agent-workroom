//! What the page of one task given to several agents shows, in one answer: the person's words, how the choice stands, and
//! for each attempt who does it, how it stands, what it said last, what it changed, what the project's check said, how
//! long it worked, what it used, and what it asks (`GET /api/projects/N/tries/ID`).
//!
//! It is read from what each attempt's own page reads ([`Engine::task_view_after`], [`Engine::diff_cut`]), so the two
//! never differ. Long answers and changes are cut here and say so: the rest is on the attempt's own page. What is not
//! known, or not there yet, is null, and never a 0.
//!
//! Nothing here compares the attempts: no score, and no order but the one the person named them in.
//!
//! Area: Turns.

use super::attempts::tried_rows;
use super::*;

/// The most of an attempt's last answer, in characters.
const MAX_SAID: usize = 4_000;
/// The most of its change, in bytes, and of its list of files.
const MAX_SHOWN_PATCH: usize = 60_000;
const MAX_SHOWN_FILES: usize = 200;

/// What an attempt's turns used, from what was counted of each (`meter`): the sum of what is known, null where nothing
/// is, and how many turns that ended said nothing.
fn used(turns: &[Value]) -> Value {
    let known = |key: &str| turns.iter().filter_map(|t| t[key].as_f64()).sum::<f64>();
    let some = |key: &str| turns.iter().any(|t| !t[key].is_null());
    let missing = |key: &str| {
        let ended = turns.iter().filter(|t| t["state"] != "running");
        ended.filter(|t| t[key].is_null()).count()
    };
    json!({
        "cost_usd": some("cost_usd").then(|| known("cost_usd")),
        "cost_missing": missing("cost_usd"),
        "tokens": some("tokens").then(|| known("tokens") as i64),
        "tokens_missing": missing("tokens"),
    })
}

/// The seconds its turns worked, and since when the one that runs does.
fn worked(turns: &[Value]) -> Value {
    let int = |t: &Value, key: &str| t[key].as_i64().unwrap_or(0);
    let ended = turns.iter().filter(|t| t["state"] != "running");
    let secs: i64 = ended
        .map(|t| (int(t, "ended_ts") - int(t, "started_ts")).max(0))
        .sum();
    let running = turns.iter().find(|t| t["state"] == "running");
    json!({"secs": secs, "since": running.map(|t| int(t, "started_ts"))})
}

/// The fields of `of` that are named.
fn only(of: &Value, keys: &[&str]) -> Value {
    if !of.is_object() {
        return Value::Null;
    }
    Value::Object(
        keys.iter()
            .map(|k| (k.to_string(), of[*k].clone()))
            .collect(),
    )
}

impl Engine {
    /// `GET /api/projects/N/tries/ID`: the piece of work with all that its page shows.
    pub fn try_view(&self, project_id: i64, id: i64) -> R<Value> {
        let mut view = self.try_said(project_id, id)?;
        let project = self.row("projects", project_id)?;
        let rows = view["attempts"].as_array().cloned().unwrap_or_default();
        let first = rows.first().map_or(0, |a| a["task"].as_i64().unwrap_or(0));
        let tried = self.db(|c| tried_rows(c, first))?;
        // While the choice is open: how all of them stand, in the words of their row in the lists.
        let piece = self.pieces_with(&tried, &[]).into_iter().next();
        let mut attempts = Vec::new();
        for a in &rows {
            let mut one = self.attempt_view(a)?;
            let stands = piece.iter().flat_map(|p| &p.attempts);
            for s in stands.filter(|s| s["task"] == a["task"]) {
                for key in ["stands", "says", "waits"] {
                    one[key] = s[key].clone();
                }
            }
            if one["says"].is_null() {
                one["says"] = json!(match a["state"].as_str() {
                    _ if a["task"] == view["kept_task"] => "kept",
                    Some("discarded") => "discarded",
                    _ => "being stopped",
                });
            }
            attempts.push(one);
        }
        // The words, the files and the goal are the same for each of them: they were given once.
        if let Ok(task) = self.row("tasks", first) {
            view["prompt"] = task["prompt"].clone();
            view["goal"] = task["goal"].clone();
        }
        view["attachments"] = attempts
            .first_mut()
            .map_or(Value::Null, |a| a["attachments"].take());
        view["try"] = piece.map_or(Value::Null, |p| p.said());
        // A project of plain documents, whose history Workroom keeps: the page speaks of no git there.
        view["documents"] = json!(kept::is_kept(&project));
        view["has_check"] = json!(!project["check_command"].as_str().unwrap_or("").is_empty());
        view["attempts"] = json!(attempts);
        self.say_trial(&mut view)?;
        Ok(view)
    }

    /// One attempt as the page shows it beside the others. `row`: where it stands (`try_said`).
    fn attempt_view(&self, row: &Value) -> R<Value> {
        let task_id = row["task"].as_i64().unwrap_or(0);
        // With no event of its conversation: only its last answer is shown.
        let v = self.task_view_after(task_id, i64::MAX)?;
        let turns = v["turns"].as_array().map_or(&[][..], Vec::as_slice);
        let (counted, said) = self.db(|c| {
            Ok((
                db::rows(
                    c,
                    "SELECT state, model, cost_usd, \
                       CASE WHEN COALESCE(input_tokens, output_tokens, cache_read_tokens, cache_write_tokens) IS NOT NULL \
                         THEN COALESCE(input_tokens, 0) + COALESCE(output_tokens, 0) + COALESCE(cache_read_tokens, 0) \
                           + COALESCE(cache_write_tokens, 0) END AS tokens \
                     FROM meter WHERE task_id = ?1 ORDER BY turn_id",
                    params![task_id],
                )?,
                db::one(
                    c,
                    "SELECT e.data FROM events e JOIN sessions s ON s.id = e.session_id \
                     WHERE e.task_id = ?1 AND e.kind = 'say' AND s.role = 'author' ORDER BY e.id DESC LIMIT 1",
                    params![task_id],
                )?,
            ))
        })?;
        let mut one = row.clone();
        one["used"] = used(&counted);
        one["worked"] = worked(turns);
        let task = &v["task"];
        one["agent"] = json!({
            "named": task["agent_name"], "runs_as": task["runs_as"], "runs_as_name": task["runs_as_name"],
            "model": task["model"], "effort": task["effort"],
            // What answered, as its program said: for one that was left to the agent's own choice.
            "answered": counted.iter().rev().find_map(|t| t["model"].as_str().filter(|m| !m.is_empty())),
        });
        let said = said
            .and_then(|e| serde_json::from_str::<Value>(e["data"].as_str()?).ok())
            .and_then(|e| Some(e["text"].as_str()?.trim().to_string()))
            .unwrap_or_default();
        one["said"] = json!(said.chars().take(MAX_SAID).collect::<String>());
        one["said_cut"] = json!(said.chars().nth(MAX_SAID).is_some());
        one["changes"] = self.changes_view(task_id);
        one["check"] = only(
            &v["check"],
            &["state", "current", "why", "duration_ms", "command", "head"],
        );
        one["quick_check"] = only(&v["quick_check"], &["state", "current", "words"]);
        // Why its last turn failed or was cut, where it was.
        one["last_turn"] = only(&task["last_turn"], &["state", "outcome"]);
        one["attachments"] = task["prompt_attachments"].clone();
        // What it asks, with what the card of a question or a request says of the place it is asked in.
        one["asks"] = v["permissions"].clone();
        one["ask_view"] = json!({
            "chat": v["chat"], "network": v["network"], "commands_network": v["commands_network"],
            "no_sandbox": v["no_sandbox"], "task": only(task, &["id", "room", "speaker", "finish_line"]),
            "turns": turns.iter().map(|t| only(t, &["id", "access"])).collect::<Vec<_>>(),
        });
        Ok(one)
    }

    /// What an attempt changed since the version of the project all of them started from: each file with how much, and
    /// the change itself. One that cannot be read says why, and the rest of the page is there all the same.
    fn changes_view(&self, task_id: i64) -> Value {
        let read = || -> R<Value> {
            let d = self.diff_cut(task_id, MAX_SHOWN_PATCH)?;
            let task = self.row("tasks", task_id)?;
            let (base, head) = (d["base"].as_str().unwrap_or(""), d["head"].as_str());
            let lines = match head.filter(|h| !h.is_empty() && !base.is_empty()) {
                Some(head) => {
                    let (dir, _) = self.where_work_is(&task)?;
                    worktree::lines_to(&dir, base, head).map_err(|e| no(500, e))?
                }
                None => Vec::new(),
            };
            let listed = d["files"].as_array().map_or(&[][..], Vec::as_slice);
            let of = |path: &Value| lines.iter().find(|(p, _)| json!(p) == *path);
            let files: Vec<Value> = listed
                .iter()
                .take(MAX_SHOWN_FILES)
                .map(|f| {
                    let mut f = f.clone();
                    // Null for a file with no lines to count, such as a picture.
                    let n = of(&f["path"]).and_then(|(_, n)| *n);
                    f["add"] = json!(n.map(|n| n.0));
                    f["del"] = json!(n.map(|n| n.1));
                    f
                })
                .collect();
            let counted = || lines.iter().filter_map(|(_, n)| *n);
            Ok(json!({
                "files": files, "count": listed.len(), "patch": d["patch"], "cut": d["cut"], "head": d["head"],
                "add": counted().map(|n| n.0).sum::<u64>(), "del": counted().map(|n| n.1).sum::<u64>(),
            }))
        };
        read().unwrap_or_else(|e| json!({"problem": e.text}))
    }
}
