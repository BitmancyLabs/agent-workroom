//! What a project's coordinator (`leads.rs`) is told of where a task stands, and whether one needs the person so that
//! the coordinator is started for it.
//!
//! Nothing is worked out here: where a task stands is the word the page shows ([`Engine::task_status`], which
//! `workroom task` prints too), and whose move it is `whose_move.rs` says, so the coordinator is never told anything else
//! than the person sees. It is told less of GitHub: no name or reason from there ([`place_without_names`]). What Workroom
//! does not know is said as that.
//!
//! Area: Turns.

use super::leads::Standings;
use super::maker::{maker_of, Driver, Maker};
use super::whose_move::STOPS;
use super::*;

/// Beside [`STOPS`]: what went wrong and does not mend by itself.
const WRONG: &[&str] = &[
    "failed",
    "interrupted",
    "check_failed",
    "sent_back",
    "online_back",
];

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("").trim()
}

/// Where the task stands, from its status: the page's word, for an agent. `last`: it is in a final step of its workflow.
fn place_words(status: &Value, last: bool) -> String {
    let words = match text(status, "standing") {
        "working" if status["state"] == TaskState::Working => "its agent is working",
        "working" => "something still runs on it: its check, or a step of its workflow",
        "asks" => "waits for the person to answer its agent",
        "held" => "came from outside, and waits for the person to let it in",
        "decide" => "waits for the person (its workflow asks them)",
        "choice" => "waits for the person to choose between two versions of a file",
        "before_you_start" => "waits for the person to accept \u{201c}Before you start\u{201d}",
        "not_started" => "not started",
        "resting" => "waits until its account's usage limit resets, and goes on by itself",
        "restarting" => "goes on by itself once Workroom has restarted",
        "starts_later" => "could not start yet, and is tried again by itself",
        "agent_paused" => "waits until the person starts its paused agent again",
        "in_line" | "waits_for_room" => "waits in line for room, and goes on by itself",
        "waits_for_tasks" => "waits for other tasks to be finished",
        "waits_for_items" => "waits for the tasks it made",
        "line_to_finish" => "its Finish is under way",
        "online" => "finished, and waits online",
        "online_back" => "finished and online, and does not go on there by itself",
        "sent_back" => "was finished, and did not go in",
        "failed" => "its last turn failed",
        "stopped" => "its last turn was stopped",
        "interrupted" => "its last turn was cut, and does not go on by itself",
        "check_failed" => "its turn has ended, and its check did not pass",
        "check_unsure" => "its turn has ended, and its check is not known to have passed",
        "quick_check_found" => "its turn has ended, and its quick check found something",
        "ready" => "its turn has ended, with work that nobody has finished yet",
        "answer" => "its turn has ended; it changed no file, so its answer is all there is",
        "ended" => "its workflow has ended, with nothing to bring in",
        "finished" => "finished: its work is in the project on this machine",
        "finishing" => {
            "finished: its work is in the project on this machine, and what follows a Finish still runs"
        }
        "done" => "closed: it changed nothing in the files, so there was nothing to bring in",
        "discarded" => "discarded",
        other => other,
    };
    let step = match text(status, "step") {
        "" => String::new(),
        step if last => format!(" (in the final step {step:?} of its workflow)"),
        step => format!(" (step {step:?})"),
    };
    format!("{words}{step}")
}

/// Whose the task is now: who made it, or who drives it since.
fn whose_words(task: &Value, lead: i64, quiet: bool) -> String {
    let source = text(task, "source");
    let own = source == format!("lead:{lead}");
    match maker_of(task) {
        Maker::Command(driver) => {
            let who = match driver {
                Driver::Named(name) => format!("{name:?}"),
                _ => "a script".into(),
            };
            let since = if own { ", since you made it" } else { "" };
            let quiet = if quiet {
                ", which was not heard from for a long time"
            } else {
                ""
            };
            format!("driven by {who} with the task command{since}{quiet}")
        }
        Maker::Coordinator(id) if id == lead => "made by you".into(),
        Maker::Coordinator(_) => "made by a coordinator before you".into(),
        Maker::Task(parent) => format!("made by the workflow of task {parent}"),
        Maker::Person => {
            let handed: Value = serde_json::from_str(text(task, "handed")).unwrap_or_default();
            if handed.is_object() {
                let by = match text(&handed, "name") {
                    "" => "somebody",
                    name => name,
                };
                let why = match text(&handed, "why") {
                    "" => String::new(),
                    why => format!(" ({why})"),
                };
                return format!("the person's: {by} gave it to them{why}");
            }
            match (own, source.split_once(':')) {
                (true, _) => "made by you, and taken up by the person since".into(),
                (_, Some((kind @ ("schedule" | "hook"), _))) if text(task, "driver").is_empty() => {
                    let kind = if kind == "hook" { "webhook" } else { kind };
                    format!("made by a {kind}, and nobody has taken it up")
                }
                _ => "the person's".into(),
            }
        }
    }
}

/// How its check stands; empty where a check says nothing of it yet.
fn check_part(status: &Value) -> String {
    // What went in is not at the task's copy any more, which the check is held against.
    if TaskState::is_closed(status) {
        let not_passed = text(&status["went_in_check"], "words");
        return match (text(status, "state"), status["check"].is_null()) {
            ("merged", true) => "no check has run on it".into(),
            ("merged", false) if not_passed.is_empty() => "its check passed".into(),
            ("merged", false) => format!("its check {not_passed}"),
            _ => String::new(),
        };
    }
    let mut out = leads::check_words(&status["check"]);
    if out.is_empty() && ["ready", "ended"].contains(&text(status, "standing")) {
        out = "no check has run on it".into();
    }
    // Only the quick check looked at the work: said as that, never as its check.
    let quick = text(&status["quick_check"], "words");
    match (out.is_empty(), quick.is_empty()) {
        (_, true) => out,
        (true, false) => quick.into(),
        (false, false) => format!("{out}; {quick}"),
    }
}

/// The task's place after Finish as a coordinator may hear of it: as the page says it, without the names and reasons from
/// GitHub, which go to no agent (`pull_follow.rs`). `row`: its pull request.
fn place_without_names(place: &Value, row: Option<Value>) -> Value {
    let mut bare = place.clone();
    let why = pull_follow::TASK_SAYS;
    match text(place, "state") {
        "online" => {
            let (words, its) = match row {
                Some(row) => finish_pull::words(&pull_follow::without_names(row)),
                None => (
                    "Online".into(),
                    "how it stands could not be read now".into(),
                ),
            };
            bare["words"] = json!(words);
            // What a merged one still waits for here is Workroom's own word.
            if place["kind"] != "merged" || place["still"] == json!(true) {
                bare["why"] = json!(its);
            }
        }
        // It could not be sent: GitHub's answer may be the reason.
        "left" if place["online"] == json!(true) && place["kind"] == "refused" => {
            bare["words"] = json!("Left the line");
            bare["why"] = json!(why);
        }
        _ if place["online"] == json!(true) && place["still"] == json!(true) => {
            bare["why"] = json!(why);
        }
        _ => {}
    }
    bare
}

/// Where its Finish stands, and who pressed it (`who`), in the page's words, which speak to the person: the place is one
/// of [`place_without_names`]. Empty where nobody finished it.
fn finish_part(status: &Value, who: &str) -> String {
    let place = &status["finish_line"];
    let (words, why) = (text(place, "words"), text(place, "why"));
    let said = match why {
        "" => format!("\u{201c}{words}\u{201d}"),
        why => format!("\u{201c}{words}: {why}\u{201d}"),
    };
    match text(place, "state") {
        "" => {
            let kept_out = &status["kept_out"];
            if kept_out.is_object() {
                let since = match kept_out["mended"] == json!(true) {
                    true => "; its work changed since",
                    false => "",
                };
                return format!("its Finish did not go in: {}{since}", text(kept_out, "why"));
            }
            String::new()
        }
        "online" => format!(
            "{who} pressed Finish; its pull request #{}: {said}",
            place["number"]
        ),
        "left" => format!("{who} pressed Finish, and it is not in: {said}"),
        _ => format!("{who} pressed Finish, and it is under way: {said}"),
    }
}

/// A step of a workflow's way back, as the coordinator hears of it: `times` sent back, the last from the step `from`.
fn back_words(times: usize, from: &str, read: bool) -> String {
    let times = match times {
        1 => "once".to_string(),
        n => format!("{n} times"),
    };
    let read = if read {
        "and was read again after that"
    } else {
        "and was not read again yet"
    };
    format!(
        "since you last heard of it, it was sent back {times}, last from the step {from:?}, {read}"
    )
}

impl Engine {
    /// Who pressed the Finish that is under way or went online, for the coordinator.
    fn who_finished(&self, task: &Value) -> String {
        if let Maker::Command(driver) = maker_of(task) {
            return match driver {
                Driver::Named(name) => format!("{name:?}"),
                _ => "a script".into(),
            };
        }
        let id = task["id"].as_i64().unwrap_or(0);
        let row = self.pull_row(id).or_else(|| self.finish_row(id));
        let person = row.as_ref().map_or("", people::of);
        let name = self.db(|c| people::name_of(c, person));
        match name.ok().flatten() {
            Some((name, _)) if !name.is_empty() => name,
            _ => "the person".into(),
        }
    }

    /// Whether the work of a finished task is online too, as far as this machine knows: nobody is asked now.
    fn merged_where(&self, task: &Value) -> String {
        let Ok(project) = self.row("projects", task["project_id"].as_i64().unwrap_or(0)) else {
            return String::new();
        };
        let (dir, commit) = (Path::new(project.folder()), text(task, "merge_sha"));
        match worktree::upstream_of(dir, project.base_branch()) {
            None => "only there: its branch follows none online".into(),
            Some(_) if commit.is_empty() => "not known whether it is online too".into(),
            Some(up) if worktree::has_commit(dir, &up.tracking, commit) => {
                format!("online too, in {}", up.short())
            }
            Some(up) => format!(
                "not online as far as this machine knows: {} did not have it when Workroom or git last looked",
                up.short()
            ),
        }
    }

    /// Whether the task was sent back in its workflow since `since`, and read again after that.
    fn back_since(&self, task: &Value, since: i64) -> Option<String> {
        if !Self::on_own_workflow(task) {
            return None;
        }
        let id = task["id"].as_i64()?;
        let parsed = self.version(text(task, "workflow_sha")).ok()?;
        let moves = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT ts, json_extract(data, '$.moved.from') AS a, json_extract(data, '$.moved.to') AS b FROM events \
                     WHERE task_id = ?1 AND kind = 'note' AND ts >= ?2 AND json_valid(data) \
                     AND json_extract(data, '$.moved.from') IS NOT NULL ORDER BY id",
                    params![id, since],
                )
            })
            .ok()?;
        let back: Vec<&Value> = moves
            .iter()
            .filter(|m| crate::track::marks::leads_back(&parsed, text(m, "a"), text(m, "b")))
            .collect();
        let last = back.last()?;
        let read = self.db(|c| {
            db::one(
                c,
                "SELECT 1 FROM turns t JOIN sessions s ON s.id = t.session_id WHERE s.task_id = ?1 AND t.read_only = 1 \
                 AND t.state = 'done' AND t.started_ts >= ?2 LIMIT 1",
                params![id, last["ts"].as_i64().unwrap_or(0)],
            )
        });
        let from = text(last, "a");
        let name = task_facts::step_of(&parsed, from).map_or("", |s| text(s, "name"));
        let name = if name.is_empty() { from } else { name };
        Some(back_words(back.len(), name, matches!(read, Ok(Some(_)))))
    }
}

impl Standings for Engine {
    fn stands_now(&self, task: &Value, lead: i64, since: i64) -> String {
        let id = task["id"].as_i64().unwrap_or(0);
        let Ok(mut status) = self.task_status(id, 0) else {
            return "where it stands could not be read now".into();
        };
        status["step"] = task["step"].clone();
        let mut pull = self.pull_row(id);
        if let Some(row) = &mut pull {
            row["held"] = json!(self.task_held(id).is_some());
        }
        status["finish_line"] = place_without_names(&status["finish_line"], pull);
        let closed = TaskState::is_closed(task);
        let after = text(&status["after_finish"], "state");
        let parts = [
            place_words(&status, !closed && self.has_ended(task)),
            match task["state"] == TaskState::Merged {
                true => self.merged_where(task),
                false => String::new(),
            },
            whose_words(task, lead, status["move"]["quiet"] == json!(true)),
            check_part(&status),
            finish_part(&status, &self.who_finished(task)),
            match after {
                "" | "started" | "done" => String::new(),
                _ => "the project's command after Finish did not end well".into(),
            },
            self.back_since(task, since).unwrap_or_default(),
        ];
        let said: Vec<String> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        clip(&said.join("; ").replace('\n', " "), 1200)
    }

    fn one_needs_the_person(&self, tasks: &[i64]) -> bool {
        let rows = self.at_once(None, |c| {
            tasks
                .iter()
                .map(|id| db::one(c, "SELECT * FROM seen_tasks WHERE id = ?1", params![id]))
                .collect::<Result<Vec<_>, _>>()
        });
        let Ok((tasks, rows)) = rows else {
            return false;
        };
        let all = waits::HoldsAll::default();
        tasks.iter().flatten().any(|task| {
            // It is the person's to read first: nothing of it is the coordinator's yet.
            if self.not_let_in(task) {
                return false;
            }
            let said = self.move_of(task, &all, Some(&rows));
            let why = text(&said, "why");
            // A start that was refused is nobody's move on the page's list, and nothing tries it again.
            if why == "not_started" {
                return attempts::could_not_start(&task["state"], &task["note"])
                    && !self.has_a_driver(task);
            }
            let gone = said["maker"]["kind"] == "command" && said["quiet"] == json!(true);
            said["who"] == "you"
                && !said["later"].is_object()
                && (STOPS.contains(&why)
                    || WRONG.contains(&why)
                    || !text(task, "handed").is_empty())
                && (gone || !self.has_a_driver(task))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whose(task: Value) -> String {
        whose_words(&task, 7, false)
    }

    #[test]
    fn whose_a_task_is_is_said() {
        for (task, said) in [
            (json!({"source": "lead:7"}), "made by you"),
            (
                json!({"source": "lead:7", "driver": "person"}),
                "made by you, and taken up by the person since",
            ),
            (
                json!({"source": "lead:7", "driver": "script"}),
                "driven by a script with the task command, since you made it",
            ),
            (
                json!({"driver": "name:nightly"}),
                "driven by \"nightly\" with the task command",
            ),
            (json!({"parent_id": 4}), "made by the workflow of task 4"),
            (json!({}), "the person's"),
            (
                json!({"source": "hook:x"}),
                "made by a webhook, and nobody has taken it up",
            ),
            (
                json!({"source": "hook:x", "driver": "person"}),
                "the person's",
            ),
            (
                json!({"driver": "person", "handed": json!({"name": "nightly", "why": "look"}).to_string()}),
                "the person's: nightly gave it to them (look)",
            ),
        ] {
            assert_eq!(whose(task), said);
        }
    }

    #[test]
    fn where_a_finish_stands_is_said_with_who_pressed_it() {
        let place = |place: Value| finish_part(&json!({ "finish_line": place }), "Ann");
        assert_eq!(finish_part(&json!({}), "Ann"), "");
        assert_eq!(
            place(json!({"state": "waits", "words": "In line to finish: next", "why": "It goes in by itself"})),
            "Ann pressed Finish, and it is under way: \u{201c}In line to finish: next: It goes in by itself\u{201d}"
        );
        let online = place(
            json!({"state": "online", "number": 9, "words": "A check failed online", "why": ""}),
        );
        assert!(
            online.contains("pull request #9") && online.contains("A check failed online"),
            "{online}"
        );
        assert!(
            place(json!({"state": "left", "words": "Left the line: x", "why": ""}))
                .contains("it is not in")
        );
        let kept = json!({"kept_out": {"why": "its check failed", "mended": true}});
        assert_eq!(
            finish_part(&kept, "Ann"),
            "its Finish did not go in: its check failed; its work changed since"
        );
    }

    #[test]
    fn a_reason_from_github_for_a_send_that_did_not_go_is_not_told() {
        let said = |place: Value| {
            finish_part(
                &json!({"finish_line": place_without_names(&place, None)}),
                "Ann",
            )
        };
        for place in [
            json!({"state": "left", "online": true, "kind": "refused", "words": "Left the line: GitHub says @ann", "why": ""}),
            json!({"state": "waits", "online": true, "still": true, "words": "Being sent online", "why": "GitHub says @ann"}),
        ] {
            let told = said(place);
            assert!(
                !told.contains("@ann") && told.contains("the task says why"),
                "{told}"
            );
        }
        // Workroom's own reasons are told.
        let own = json!({"state": "left", "online": true, "kind": "check", "words": "Left the line: its check failed", "why": ""});
        assert!(said(own).contains("its check failed"));
    }

    #[test]
    fn a_coordinator_hears_of_a_pull_request_what_the_page_says() {
        let o = finish_pull::tests::Online::on("ls-online");
        let t = o.p.task("a.txt", "two\n");
        let said = || o.p.e.stands_now(&o.p.e.row("tasks", t).unwrap(), 99, 0);
        let pressed = "the person pressed Finish; its pull request #7: \u{201c}";
        o.finish(t);
        let waits = said();
        assert!(
            waits.contains("finished, and waits online") && waits.contains(pressed),
            "{waits}"
        );
        assert!(waits.contains(text(&o.p.view(t), "words")), "{waits}");
        o.there(&["say", "7", "checks", "FAILURE"]);
        o.look();
        let failed = said();
        assert!(
            failed.contains("does not go on there by itself")
                && failed.contains("A check failed online"),
            "{failed}"
        );
        o.there(&["say", "7", "checks", "SUCCESS"]);
        o.there(&["merge", "7", "merge", "bob"]);
        o.look();
        let merged = said();
        assert!(
            merged.contains("finished: its work is in the project on this machine")
                && merged.contains("online too, in origin/main")
                && !merged.contains("pressed Finish"),
            "{merged}"
        );
    }

    #[test]
    fn a_check_is_said_of_what_went_in_and_that_none_ran() {
        let said = |state: &str, standing: &str, check: Value, went: Value| {
            check_part(
                &json!({"state": state, "standing": standing, "check": check, "went_in_check": went}),
            )
        };
        let passed = json!({"state": "passed", "current": false});
        assert_eq!(
            said("merged", "finished", passed.clone(), Value::Null),
            "its check passed"
        );
        assert_eq!(
            said("merged", "finished", passed, json!({"words": "failed"})),
            "its check failed"
        );
        for (state, standing) in [("merged", "finished"), ("idle", "ready")] {
            assert_eq!(
                said(state, standing, Value::Null, Value::Null),
                "no check has run on it"
            );
        }
        let runs = json!({"state": "running"});
        assert_eq!(
            said("idle", "working", runs, Value::Null),
            "its check is running"
        );
    }
}
