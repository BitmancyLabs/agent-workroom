//! What the page of one task given to several agents shows, in one answer: the person's words, how the choice stands, and
//! for each attempt who does it, how it stands, what it said last, what it changed, what the project's check said, how
//! long it worked, what it used, and what it asks (`GET /api/projects/N/tries/ID`).
//!
//! It is read from what each attempt's own page reads ([`Engine::task_view_after`], [`Engine::diff_cut`]), so the two
//! never differ. Long answers and changes are cut here and say so: the rest is on the attempt's own page. What is not
//! known, or not there yet, is null, and never a 0.
//!
//! Nothing here compares the attempts: no score, and no order but the one the person named them in. While who does what is
//! hidden (`attempts_hidden.rs`), the order is one that was drawn, and what gives an attempt's agent away is null.
//!
//! Area: Turns.

use super::attempts_hidden::{is_hidden, say_without_names};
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

/// The seconds its turns worked, and since when the one that runs does: without the time a turn stood still for the
/// person's answer, which says how quick they were, and nothing of the agent. `asked`: its questions and requests, of
/// `permissions`. While one is open the turn does not work, so `since` is null then.
fn worked(turns: &[Value], asked: &[Value], now: i64) -> Value {
    let int = |t: &Value, key: &str| t[key].as_i64().unwrap_or(0);
    let (mut secs, mut since) = (0, None);
    for t in turns {
        let runs = t["state"] == "running";
        let start = int(t, "started_ts");
        let end = if runs { now } else { int(t, "ended_ts") };
        let mine = asked.iter().filter(|p| p["turn_id"] == t["id"]);
        let mut waits: Vec<(i64, i64)> = mine
            .map(|p| match p["state"] == "pending" {
                true => (int(p, "asked_ts"), end),
                false => (int(p, "asked_ts"), int(p, "answered_ts").min(end)),
            })
            .collect();
        waits.sort_unstable();
        // Two that are open at once are one wait.
        let (mut waited, mut until) = (0, start);
        for (from, to) in waits {
            waited += (to - from.max(until)).max(0);
            until = until.max(to);
        }
        let open = asked
            .iter()
            .any(|p| p["turn_id"] == t["id"] && p["state"] == "pending");
        if runs && !open {
            since = Some(start + waited);
        } else {
            secs += (end - start - waited).max(0);
        }
    }
    json!({"secs": secs, "since": since})
}

/// An attempt as its card shows it while who does it is hidden: no agent and no use. A question's card does not name it
/// either: of the places it reaches, only what a command reaches is said, the ones the person `opened` to every agent's
/// by their names. That it runs with no sandbox is said only where it asks something, since the answer goes by it.
fn hide_doer(one: &mut Value, tried: &Value, opened: &[(String, u16)]) {
    one["agent"] = Value::Null;
    one["used"] = Value::Null;
    say_without_names(one, tried);
    let asks = one["asks"].as_array().is_some_and(|a| !a.is_empty());
    let view = &mut one["ask_view"];
    for place in view["commands_network"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        if !opened.iter().any(|(h, p)| *place == format!("{h}:{p}")) {
            *place = json!("its own model server");
        }
    }
    view["network"] = view["commands_network"].clone();
    view["no_sandbox"] = json!(asks && view["no_sandbox"] == json!(true));
    view["task"]["speaker"] = Value::Null;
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
        let tried = self.tried_now(first)?;
        // While the choice is open: how all of them stand, in the words of their row in the lists.
        let piece = self.pieces_with(&tried, &[]).into_iter().next();
        let mut attempts = Vec::new();
        for a in &rows {
            let mut one = self.attempt_view(a)?;
            let hidden = tried
                .iter()
                .find(|t| t["task_id"] == a["task"] && is_hidden(t));
            if let Some(t) = hidden {
                hide_doer(&mut one, t, &self.agents().every.commands_egress);
            }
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
        let (asked, counted, said) = self.db(|c| {
            Ok((
                db::rows(
                    c,
                    "SELECT turn_id, state, asked_ts, answered_ts FROM permissions WHERE task_id = ?1",
                    params![task_id],
                )?,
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
        one["worked"] = worked(turns, &asked, now());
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

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(turn: i64, state: &str, from: i64, to: i64) -> Value {
        json!({"turn_id": turn, "state": state, "asked_ts": from, "answered_ts": to})
    }

    #[test]
    fn worked_leaves_out_the_time_a_turn_waited_for_the_person() {
        let ended = json!({"id": 1, "state": "done", "started_ts": 100, "ended_ts": 200});
        let runs = json!({"id": 2, "state": "running", "started_ts": 300});
        let one =
            |asked: &[Value]| worked(std::slice::from_ref(&ended), asked, 900)["secs"].clone();
        assert_eq!(one(&[]), 100);
        assert_eq!(one(&[asked(1, "allowed", 110, 170)]), 40);
        // Two open at once are one wait, also one inside the other; two apart are both taken off.
        let both = [asked(1, "allowed", 110, 170), asked(1, "denied", 120, 180)];
        assert_eq!(one(&both), 30);
        let inside = [asked(1, "allowed", 110, 170), asked(1, "allowed", 120, 130)];
        assert_eq!(one(&inside), 40);
        let apart = [asked(1, "allowed", 160, 170), asked(1, "allowed", 110, 120)];
        assert_eq!(one(&apart), 80);
        // One that was cancelled after its turn ended, and one of another turn.
        assert_eq!(one(&[asked(1, "cancelled", 190, 260)]), 90);
        assert_eq!(one(&[asked(2, "allowed", 110, 170)]), 100);

        // The turn that runs: `since` moves on by what it waited, and stands still while a question is open.
        let both = [ended, runs];
        assert_eq!(worked(&both, &[], 340), json!({"secs": 100, "since": 300}));
        let answered = asked(2, "allowed", 310, 330);
        assert_eq!(
            worked(&both, std::slice::from_ref(&answered), 340),
            json!({"secs": 100, "since": 320})
        );
        let open = [answered, asked(2, "pending", 335, 0)];
        for now in [340, 900] {
            assert_eq!(
                worked(&both, &open, now),
                json!({"secs": 115, "since": null})
            );
        }
    }

    #[test]
    fn a_question_of_a_hidden_attempt_says_what_a_command_reaches_and_no_name() {
        let mut one = json!({"agent": {"named": "Ada"}, "used": {"cost_usd": 1.0}, "asks": [{"id": 1}],
            "ask_view": {"network": ["api.example.com:443", "models.lan:80"], "commands_network": ["pypi.org:443", "models.lan:80"],
                "no_sandbox": true, "task": {"id": 3, "speaker": "Ada"}}});
        let tried = json!({"names": [["Ada", "its agent"]]});
        hide_doer(&mut one, &tried, &[("pypi.org".into(), 443)]);
        let reaches = json!(["pypi.org:443", "its own model server"]);
        assert_eq!(one["ask_view"]["commands_network"], reaches);
        assert_eq!(one["ask_view"]["network"], reaches);
        assert_eq!(one["ask_view"]["no_sandbox"], true);
        assert!(!one.to_string().contains("Ada") && !one.to_string().contains("models.lan"));
        assert!(one["agent"].is_null() && one["used"].is_null());
        // With nothing asked, that it has no sandbox would only say which one it is.
        one["asks"] = json!([]);
        hide_doer(&mut one, &tried, &[]);
        assert_eq!(one["ask_view"]["no_sandbox"], false);
    }
}
