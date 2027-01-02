//! Which check that failed online goes back to the task's agent, and how often, with the stand-in for GitHub of
//! `finish_pull_tests.rs`.
// fits: engine/pull_failed.rs engine/pull_follow.rs engine/check_ci.rs engine/check_ci/*.rs tests/fake_gh_pulls.py

use super::super::finish_pull::tests::{again, git, Online};
use super::super::leads::Standings;
use super::*;

const LOG: &str =
    "##[group]Run links\nbroken link: prices.html\n##[error]Process completed with exit code 1.";

/// A task whose work is online, and whose checks there ended so.
fn failed(name: &str, jobs: &Value, other: &str) -> (Online, i64) {
    let o = Online::on(name);
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.there(&["say", "7", "checks", "FAILURE"]);
    ran(&o, jobs, other);
    (o, t)
}

fn ran(o: &Online, jobs: &Value, other: &str) {
    o.there(&["ran", "7", &jobs.to_string(), other]);
}

fn links() -> Value {
    json!([
        ["spelling", "success", ""],
        ["Links of @ann", "failure", LOG]
    ])
}

/// The same in a project that has what failed run once more.
fn failed_once(name: &str, jobs: &Value, other: &str) -> (Online, i64) {
    let o = Online::on(name);
    once_more(&o);
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.there(&["say", "7", "checks", "FAILURE"]);
    ran(&o, jobs, other);
    (o, t)
}

fn once_more(o: &Online) {
    let on = project_folder::set("check_ci = 'github', check_ci_again = 'once'", 1);
    o.p.set(&on, o.p.project);
}

/// The second time goes on so there, and GitHub says this of the whole.
fn second(o: &Online, end: &str, log: &str, says: &str) {
    let jobs = json!([["spelling", "success", ""], ["Links of @ann", end, log]]);
    // The whole first: the engine's own look may come between the two.
    o.there(&["say", "7", "checks", says]);
    o.there(&["again", "7", &jobs.to_string()]);
}

/// How often GitHub was asked to run something once more.
fn asks(o: &Online) -> usize {
    let log = std::fs::read_to_string(o.p.dir.join("log")).unwrap();
    log.matches("rerun-failed-jobs").count()
}

/// It waits online for what runs once more, and its agent has nothing.
fn waits(o: &Online, t: i64) {
    o.look();
    goes(o, t);
    let place = o.p.view(t);
    assert_eq!((way(o, t), sent(o, t)), (String::new(), 0), "{place}");
    assert_eq!(o.p.e.standing_word(t), "online");
    let words = place.to_string();
    assert!(
        words.contains("What failed online runs once more there"),
        "{words}"
    );
    // A coordinator hears the same, without the check's name.
    let told = o.p.e.stands_now(&o.p.e.row("tasks", t).unwrap(), 99, 0);
    let bare = text(&place, "why").replace(" (Links of @ann)", "");
    assert!(words.contains("(Links of @ann)"), "{words}");
    assert!(
        told.contains(text(&place, "words")) && told.contains(&bare) && !told.contains("@ann"),
        "{told}"
    );
    assert_eq!(asks(o), 1);
}

#[test]
fn a_row_without_names_stands_as_the_row_does() {
    let again = json!({"runs": ["1"], "old": [2], "failed": ["Links of @ann", "flow of @ann"]});
    for (way, more) in [
        ("", json!({"again": again})),
        ("", json!({"again": again, "passed": true})),
        ("", json!({"again": again, "output": "@ann"})),
        (GOES_BACK, json!({"names": "@ann", "output": "@ann"})),
        ("check", json!({"names": "@ann", "given": true})),
        ("check", json!({"names": "@ann", "left": "said @ann"})),
        ("check", json!({"cancelled": "@ann"})),
        (
            "check",
            json!({"joins": true, "names": "", "cancelled": "@ann"}),
        ),
    ] {
        let mut failed = more.clone();
        failed["of"] = json!("s");
        let row = json!({"state": "open", "number": 7, "way": way, "sent": "s", "there": "s", "at": "h", "seen": "h",
            "failed": failed.to_string()});
        let page = super::super::finish_pull::words(&row);
        let told = super::super::finish_pull::words(&pull_follow::without_names(row));
        assert_eq!(told.0, page.0, "{way} {more}");
        assert!(!told.1.contains("@ann"), "{way} {more}: {told:?}");
    }
}

/// How often the task's agent was sent it, or it was put in the line of turns, as the conversation says.
fn sent(o: &Online, t: i64) -> usize {
    o.said(t).matches("\"online_fix\":").count()
}

fn way(o: &Online, t: i64) -> String {
    text(&o.row(t), "way").to_string()
}

/// Agents may start here, and there is room for one, which another task has: a turn that starts stands in the line.
fn one_at_a_time(o: &mut Online) -> turn_line::Taken {
    let gh = lock(&o.p.e.pulls.stands_in).clone();
    o.p.e = crate::engine::tests::engine_in(&o.p.dir, "[machine]\nturns = \"1\"\n");
    *lock(&o.p.e.pulls.stands_in) = gh;
    o.clock_waits();
    let hash = crate::consent::hash(&o.p.e.facts());
    o.p.e.accept_consent(&hash).unwrap();
    let other = o.p.task("b.txt", "two\n");
    let extra = composer::Extra::default();
    o.p.e.place(other, "claude", true, &extra).unwrap().unwrap()
}

/// The clock's look, whose work is done here and not on a thread.
fn goes(o: &Online, t: i64) {
    o.p.e.online_failure_goes(t);
}

#[test]
fn it_goes_back_once_for_each_commit_also_after_a_restart() {
    let (mut o, t) = failed("pf-once", &links(), "");
    let _room = one_at_a_time(&mut o);
    o.look();
    assert_eq!(way(&o, t), GOES_BACK);
    let place = o.p.view(t);
    assert_eq!(place["still"], false, "{place}");
    assert!(text(&place, "why").contains("Links of @ann"), "{place}");
    let check = o.p.e.online_failure(t).unwrap();
    let told = check_fix::online_told("make test", text(&check, "output"), false);
    assert!(told.contains("broken link: prices.html"), "{told}");
    assert!(told.contains("`make test` passed on this same work"));
    assert!(
        !told.contains("Links of") && !told.contains("@ann"),
        "{told}"
    );
    goes(&o, t);
    assert_eq!(sent(&o, t), 1, "{}", o.said(t));
    assert_eq!((way(&o, t), o.p.notices("pull-")), ("check".into(), 0));
    o.look();
    goes(&o, t);
    // Stopped after it was sent and before the row said so: the next Workroom reads that in the conversation.
    let cut = "UPDATE pull_requests SET way = 'goes_back', failed = json_remove(failed, '$.given') WHERE task_id = ?1";
    o.p.set(cut, t);
    o = again(o);
    goes(&o, t);
    assert_eq!((sent(&o, t), way(&o, t)), (1, "check".into()));
    assert_eq!(kept(&o.row(t))["given"], true);
}

/// What kept its Finish out, as the task keeps it.
fn kept_out(o: &Online, t: i64) -> String {
    text(&o.p.e.row("tasks", t).unwrap(), "kept_out").to_string()
}

#[test]
fn one_that_fails_while_its_agent_is_on_a_message_owes_no_finish() {
    let (o, t) = failed("pf-message", &links(), "");
    o.look();
    let waits = "INSERT INTO queued (task_id, text, created_ts) VALUES (?1, 'another thing', 1)";
    o.p.set(waits, t);
    goes(&o, t);
    assert!(
        o.said(t).contains("it was working on your message"),
        "{}",
        o.said(t)
    );
    assert_eq!((sent(&o, t), kept_out(&o, t)), (0, String::new()));
}

#[test]
fn one_merged_there_after_the_mend_owes_no_finish() {
    let (mut o, t) = failed("pf-merged", &links(), "");
    let _room = one_at_a_time(&mut o);
    o.look();
    goes(&o, t);
    assert!(kept_out(&o, t).contains("a check failed online"));
    // Its agent mended it, and somebody merges what was sent all the same.
    o.p.e.leave_line(t);
    o.p.works(t, "a.txt", "two, better\n");
    o.there(&["merge", "7", "squash"]);
    o.look();
    assert!(
        o.said(t)
            .contains("that part of this task is in the project"),
        "{}",
        o.said(t)
    );
    assert_eq!(kept_out(&o, t), "");
}

#[test]
fn nothing_goes_back_while_one_still_runs() {
    let runs = json!([["links", "failure", LOG], ["spelling", "", ""]]);
    let (o, t) = failed("pf-runs", &runs, "");
    let waits = |o: &Online| {
        o.look();
        goes(o, t);
        assert_eq!((way(o, t), sent(o, t)), (String::new(), 0));
        assert_eq!(o.p.e.standing_word(t), "online");
    };
    waits(&o);
    // Another service's word on the commit is still to come.
    ran(&o, &links(), "pending");
    waits(&o);
    ran(&o, &links(), "success");
    o.look();
    assert_eq!(way(&o, t), GOES_BACK);
    // One that never ends does not hold it up for ever: then the person has it.
    let (o, t) = failed("pf-runs-on", &runs, "");
    let sql = "UPDATE pull_requests SET since = since - 8000 WHERE task_id = ?1";
    o.p.set(sql, t);
    o.look();
    let place = o.p.view(t);
    assert_eq!(place["still"], true, "{place}");
    assert!(text(&place, "why").contains("have not ended"), "{place}");
}

#[test]
fn what_no_agent_can_mend_is_the_persons_and_says_why() {
    // Another service said so, whatever was cancelled beside it: there are no lines to give.
    let cancelled = json!([["links", "cancelled", ""]]);
    for (n, jobs) in [json!([]), cancelled].iter().enumerate() {
        let (o, t) = failed(&format!("pf-other-{n}"), jobs, "failure");
        o.look();
        goes(&o, t);
        assert_eq!((way(&o, t), sent(&o, t)), ("check".into(), 0));
        assert_eq!(o.p.e.standing_word(t), "online_back");
        let why = text(&o.p.view(t), "why").to_string();
        assert!(why.contains("GitHub has no lines of it"), "{why}");
        assert_eq!(o.p.notices("pull-"), 1);
    }
    // The sign-in may not read what a job wrote: asked for a few times.
    let (o, t) = failed("pf-unread", &json!([["links", "failure", null]]), "");
    o.look();
    o.look();
    assert_eq!((way(&o, t), o.p.notices("pull-")), (String::new(), 0));
    o.look();
    goes(&o, t);
    let why = text(&o.p.view(t), "why").to_string();
    assert!(why.contains("could not be read"), "{why}");
    assert_eq!((sent(&o, t), o.p.notices("pull-")), (0, 1));
}

#[test]
fn a_job_that_was_cancelled_there_is_named_and_looked_at_again_once_it_runs_again() {
    for end in ["failure", "success"] {
        // The last one only says that not all the others passed.
        let cancelled = json!([
            ["links", "cancelled", ""],
            ["spelling", "success", ""],
            ["all checks", "failure", "links: cancelled", "last"]
        ]);
        let (o, t) = failed(&format!("pf-cancelled-{end}"), &cancelled, "");
        // Longer ago than other checks are waited for.
        let sql = "UPDATE pull_requests SET since = since - 8000 WHERE task_id = ?1";
        o.p.set(sql, t);
        let theirs = || {
            o.look();
            goes(&o, t);
            let place = o.p.view(t);
            assert_eq!(text(&place, "words"), "A check was cancelled online");
            let why = text(&place, "why");
            assert!(why.contains("links, cancelled after 17 minutes."), "{why}");
            assert_eq!((way(&o, t), sent(&o, t)), ("check".into(), 0));
            assert_eq!(o.p.notices("pull-"), 1);
        };
        theirs();
        // Looks that could not read it change nothing, however many there are.
        let down = o.p.dir.join("down");
        std::fs::write(&down, "gh: Server Error (HTTP 502)\tcheck-runs").unwrap();
        for _ in 0..=TRIES {
            theirs();
        }
        std::fs::remove_file(down).unwrap();
        // Somebody has it run again, which GitHub says of the whole only a moment later.
        ran(&o, &json!([["links", "", ""]]), "");
        o.look();
        assert_eq!((way(&o, t), o.p.e.standing_word(t)), ("".into(), "online"));
        // Then it is a check like any other.
        ran(&o, &json!([["links", end, LOG]]), "");
        if end == "success" {
            o.there(&["say", "7", "checks", "SUCCESS"]);
        }
        o.look();
        let goes_on = if end == "failure" { GOES_BACK } else { "" };
        assert_eq!(way(&o, t), goes_on);
    }
}

#[test]
fn a_commit_that_somebody_added_there_is_not_the_agents() {
    let o = Online::on("pf-added");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.there(&["add", "7", "b.txt", "of somebody"]);
    o.there(&["say", "7", "checks", "FAILURE"]);
    ran(&o, &links(), "");
    o.look();
    goes(&o, t);
    assert_eq!((way(&o, t), sent(&o, t)), ("check".into(), 0));
    assert!(o.p.e.online_failure(t).is_none());
    assert_eq!(o.p.e.standing_word(t), "online_back");
}

#[test]
fn the_rounds_and_the_setting_are_those_of_a_check_at_finish() {
    let (o, t) = failed("pf-rounds", &links(), "");
    let prompt = |text: String| {
        o.p.e
            .emit(t, 0, "prompt", json!({"by": "workroom", "text": text}))
    };
    // One of each: they count together.
    prompt(check_fix::fix_prompt("x", ("it failed", true), "", 1, 2));
    prompt(check_fix::online_told("", LOG, false));
    o.look();
    goes(&o, t);
    let said = o.said(t);
    assert!(
        said.contains(
            "A check failed again, this time online. Workroom sent it back to the agent 2 times"
        ),
        "{said}"
    );
    assert_eq!((sent(&o, t), way(&o, t)), (0, "check".into()));
    assert_eq!(o.p.e.standing_word(t), "online_back");
    assert_eq!(o.p.notices("pull-"), 1);

    let (o, t) = failed("pf-never", &links(), "");
    let never = project_folder::set("check_fix = '0'", 1);
    o.p.set(&never, o.p.project);
    o.look();
    goes(&o, t);
    let said = o.said(t);
    assert!(
        said.contains("settings say not to send a failed check back"),
        "{said}"
    );
    assert_eq!((sent(&o, t), way(&o, t)), (0, "check".into()));
}

#[test]
fn the_tasks_coordinator_hears_of_it_without_a_name_from_online() {
    let (o, t) = failed("pf-lead", &links(), "");
    let lead = o.p.task("b.txt", "two\n");
    let project = o.p.project;
    let sql = format!("UPDATE tasks SET lead_of = {project} WHERE id = ?1");
    o.p.set(&sql, lead);
    let sql = format!("UPDATE projects SET lead_on = 1, lead_task = {lead} WHERE id = ?1");
    o.p.set(&sql, project);
    let sql = format!("UPDATE tasks SET source = 'lead:{lead}' WHERE id = ?1");
    o.p.set(&sql, t);
    o.look();
    o.p.e.online_failure_over(t, false);
    let one = |sql: &str| {
        let row = o.p.e.db(|c| db::one(c, sql, []));
        text(&row.unwrap().unwrap(), "said").to_string()
    };
    let told = one("SELECT body AS said FROM notices WHERE key LIKE 'pull-%'");
    assert!(told.contains("Links of @ann"), "{told}");
    // As the agent is given it: with where the task stands now.
    let news = || {
        let rows =
            o.p.e
                .db(|c| db::rows(c, "SELECT * FROM messages ORDER BY id", []));
        let told: Vec<String> = rows
            .unwrap()
            .iter()
            .map(|m| o.p.e.news_told(m, &[]))
            .collect();
        told.join(" ")
    };
    let failed = news();
    assert!(
        failed.contains("A check failed online") && failed.contains("Where these tasks stand now"),
        "{failed}"
    );
    assert!(!failed.contains("@ann"), "{failed}");
    // Nor of who closed it.
    o.there(&["close", "7", "bob"]);
    o.look();
    let news = news();
    let told = "its pull request #7: \u{201c}Closed online, not merged";
    assert!(news.contains(told), "{news}");
    assert!(!news.contains("@ann") && !news.contains("bob"), "{news}");
}

#[test]
fn a_workflow_that_stopped_has_seen_to_a_check_online_and_not_to_the_projects_own() {
    let (o, t) = failed("pf-flagged", &links(), "");
    o.look();
    let online = o.p.e.online_failure(t).unwrap();
    let own = json!({"id": 1});
    let stopped = json!({"text": "The workflow stopped.", "workflow": {"waiting": "flagged"}});
    o.p.e.emit(t, 0, "note", stopped);
    let came = |check: &Value| o.p.e.came_of_failure(t, check).unwrap();
    assert_eq!((came(&online), came(&own)), (Some(false), None));
}

/// The task, and `beside`, are on a workflow whose step `done` says that `failed` leads to `build`, which has `limit`.
fn on_a_workflow(o: &Online, t: i64, limit: &str, beside: Option<i64>) {
    let parsed = format!(
        r#"{{"steps": [{{"id": "build", "name": "Building", "category": "active", {limit}}},
            {{"id": "done", "name": "Finished", "category": "done", "final": true, "outcomes": {{"failed": "build"}}}}]}}"#
    );
    let sql = "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('v1', 'mine', '', ?1, 1)";
    o.p.e.db(|c| db::exec(c, sql, params![parsed])).unwrap();
    let on = |id: i64, step: &str| {
        let sql = format!(
            "UPDATE tasks SET workflow = 'mine', workflow_sha = 'v1', step = '{step}', visits = '{{\"build\":1}}' WHERE id = ?1"
        );
        o.p.set(&sql, id);
    };
    on(t, "done");
    if let Some(other) = beside {
        on(other, "build");
    }
}

/// How often the workflow followed it.
fn followed(o: &Online, t: i64) -> usize {
    o.said(t).matches("\"result\":\"failed\"").count()
}

#[test]
fn a_workflow_whose_step_has_had_its_tries_stops_once_and_the_person_has_it() {
    let (o, t) = failed("pf-capped", &links(), "");
    on_a_workflow(&o, t, r#""max_visits": 1"#, None);
    o.look();
    goes(&o, t);
    goes(&o, t);
    let said = o.said(t);
    assert_eq!(said.matches("The workflow stopped").count(), 1, "{said}");
    assert!(said.contains("The last time, a check failed online. The end"));
    assert_eq!((followed(&o, t), sent(&o, t)), (1, 0), "{said}");
    assert_eq!(way(&o, t), "check");
    assert_eq!(o.p.e.standing_word(t), "online_back");
    let place = o.p.view(t);
    let why = text(&place, "why");
    assert!(why.contains("Its agent was not given that"), "{place}");
    assert_eq!(o.p.notices("pull-"), 1);
}

/// One whose failed check leads to a step that is full, and the task that is in there.
fn before_a_full_step(name: &str) -> (Online, i64, i64) {
    let o = Online::on(name);
    let rules = project_folder::set("finish_merge = 'rules'", 1);
    o.p.set(&rules, o.p.project);
    std::fs::write(o.p.dir.join("state"), "BLOCKED").unwrap();
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.look();
    o.there(&["say", "7", "checks", "FAILURE"]);
    ran(&o, &links(), "");
    let other = o.p.task("b.txt", "two\n");
    on_a_workflow(&o, t, r#""max_items": 1"#, Some(other));
    // One that was in the step before comes back to it past the limit.
    o.p.set("UPDATE tasks SET visits = '{}' WHERE id = ?1", t);
    o.look();
    goes(&o, t);
    (o, t, other)
}

#[test]
fn one_that_waits_for_room_keeps_no_look_from_the_projects_others() {
    let (o, t, _) = before_a_full_step("pf-room-beside");
    o.p.wait("GitHub to be told", || {
        text(&o.row(t), "rules") == pull_rules::HELD
    });
    let beside = o.p.task("c.txt", "two\n");
    o.finish(beside);
    o.look();
    o.there(&["merge", "8", "squash"]);
    // The clock's look, in its order.
    o.clock_looks();
    o.p.e.pull_look_now(o.p.project);
    o.p.e.online_failures_go();
    o.p.e.pulls_soon();
    o.p.wait("the other one to come in", || o.p.state(beside) == "merged");
    assert_eq!(way(&o, t), GOES_BACK);
}

#[test]
fn where_the_step_is_full_it_waits_for_room_once_and_goes_when_there_is_some() {
    let (o, t, other) = before_a_full_step("pf-room");
    goes(&o, t);
    let said = o.said(t);
    assert_eq!((followed(&o, t), sent(&o, t)), (1, 0), "{said}");
    assert_eq!(said.matches("Waits for room").count(), 1, "{said}");
    assert_eq!(way(&o, t), GOES_BACK);
    o.p.wait("GitHub to be told", || o.pulls()[0]["auto"].is_null());
    // The other one leaves the step.
    o.p.set("UPDATE tasks SET step = 'done' WHERE id = ?1", other);
    o.p.e.room_soon();
    o.p.wait("it to move", || {
        o.said(t).contains("Moved from Finished to Building")
    });
    o.clock_looks();
    o.p.wait("the clock's look to find it moved", || {
        o.p.e.online_failures_go();
        way(&o, t) == "check"
    });
    assert_eq!(followed(&o, t), 1);
    assert_eq!(kept(&o.row(t))["given"], true);
}

#[test]
fn one_whose_workflow_has_it_already_is_not_sent_to_its_agent_too() {
    let (o, t) = failed("pf-has-it", &links(), "");
    on_a_workflow(&o, t, r#""max_visits": 3"#, None);
    o.look();
    // As a start or the end of a pause finds it, before the wait is taken up again.
    let waits = json!({"running": {"action": "run_check", "step": "done", "trigger": "enter", "by": "online"}});
    let sql = format!("UPDATE tasks SET flow = '{waits}' WHERE id = ?1");
    o.p.set(&sql, t);
    goes(&o, t);
    let said = o.said(t);
    assert!(!said.contains("\"online_"), "{said}");
    assert_eq!(way(&o, t), GOES_BACK);
}

#[test]
fn nothing_is_concluded_while_its_workflow_acts_on_it() {
    let (o, t) = failed("pf-acts", &links(), "");
    on_a_workflow(&o, t, r#""max_visits": 3"#, None);
    o.look();
    // In the middle of a move: the item is in its new step, and the conversation does not say so yet.
    lock(&o.p.e.flowing).insert(t);
    o.p.set("UPDATE tasks SET step = 'build' WHERE id = ?1", t);
    goes(&o, t);
    let said = o.said(t);
    assert!(!said.contains("\"online_"), "{said}");
    assert_eq!(way(&o, t), GOES_BACK, "not said to be the person's");
    // Said, and the step's own actions still to come.
    let moved =
        json!({"text": "Moved.", "moved": {"from": "done", "to": "build", "by": "workflow"}});
    o.p.e.emit(t, 0, "note", moved);
    goes(&o, t);
    assert_eq!(way(&o, t), GOES_BACK, "not said to be given");
    lock(&o.p.e.flowing).remove(&t);
    goes(&o, t);
    assert_eq!(way(&o, t), "check");
    assert_eq!(kept(&o.row(t))["given"], true);
}

#[test]
fn in_a_paused_project_it_is_the_persons_until_that_goes_on() {
    let (o, t) = failed("pf-paused", &links(), "");
    let pause = |ts: i64| {
        let sql = format!("UPDATE projects SET paused_ts = {ts} WHERE id = ?1");
        o.p.set(&sql, o.p.project);
    };
    pause(5);
    o.look();
    let place = o.p.view(t);
    assert_eq!(place["still"], true, "{place}");
    assert!(
        text(&place, "why").contains("while the project is paused"),
        "{place}"
    );
    pause(0);
    o.look();
    assert_eq!(way(&o, t), GOES_BACK);
    let why = || text(&o.p.view(t), "why").to_string();
    assert!(why().ends_with("Its agent gets that next"), "{}", why());
    // Paused only now, after its lines were read.
    pause(5);
    let once = "Its agent gets that once the project goes on";
    assert!(why().ends_with(once), "{}", why());
}

#[test]
fn github_does_not_merge_what_went_back() {
    let mut o = Online::on("pf-held");
    let _room = one_at_a_time(&mut o);
    let rules = project_folder::set("finish_merge = 'rules'", 1);
    o.p.set(&rules, o.p.project);
    std::fs::write(o.p.dir.join("state"), "BLOCKED").unwrap();
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.look();
    assert_eq!(o.pulls()[0]["auto"], "squash");
    o.there(&["say", "7", "checks", "FAILURE"]);
    ran(&o, &links(), "");
    o.look();
    goes(&o, t);
    o.p.wait("GitHub to be told", || o.pulls()[0]["auto"].is_null());
    o.look();
    assert_eq!(text(&o.row(t), "rules"), pull_rules::HELD);
    assert_eq!(o.pulls()[0]["state"], "OPEN");
}

#[test]
fn one_that_passes_the_second_time_goes_on_as_if_it_had_at_once() {
    let o = Online::on("pf-second");
    once_more(&o);
    let rules = project_folder::set("finish_merge = 'rules'", 1);
    o.p.set(&rules, o.p.project);
    std::fs::write(o.p.dir.join("state"), "BLOCKED").unwrap();
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.look();
    o.there(&["say", "7", "checks", "FAILURE"]);
    ran(&o, &links(), "");
    // Asked, GitHub shows the first time for a moment yet; then the second goes on.
    waits(&o, t);
    waits(&o, t);
    second(&o, "", "", "PENDING");
    waits(&o, t);
    assert_eq!(o.pulls()[0]["auto"], "squash", "GitHub merges it still");
    second(&o, "success", "", "SUCCESS");
    o.there(&["met", "7"]);
    o.p.wait("it to come in", || {
        o.look();
        o.p.state(t) == "merged"
    });
    let said = o.said(t);
    let once = |words: &str| assert_eq!(said.matches(words).count(), 1, "{words}: {said}");
    once("so GitHub was asked to run it once more");
    once("passed only the second time. The first time, 1 check did not pass (Links of @ann)");
    assert_eq!((sent(&o, t), asks(&o), o.p.notices("pull-")), (0, 1, 0));
}

#[test]
fn one_that_fails_twice_goes_back_with_the_second_lines_also_over_a_restart() {
    let (mut o, t) = failed_once("pf-twice", &links(), "");
    waits(&o, t);
    // The next Workroom.
    let _room = one_at_a_time(&mut o);
    waits(&o, t);
    let log = LOG.replace("prices.html", "news.html");
    second(&o, "failure", &log, "FAILURE");
    o.look();
    assert_eq!((way(&o, t), asks(&o)), (GOES_BACK.into(), 1));
    let check = o.p.e.online_failure(t).unwrap();
    let told = text(&check, "output");
    assert!(
        told.contains("news.html") && !told.contains("prices.html"),
        "{told}"
    );
    assert!(!told.contains("@ann"), "{told}");
    assert!(o
        .said(t)
        .contains("Links of @ann. That was the second time."));
    goes(&o, t);
    o.look();
    assert_eq!((sent(&o, t), asks(&o)), (1, 1));
}

#[test]
fn what_deserves_no_second_time_goes_its_way_at_once() {
    // Its lines name a file of the work.
    let named = json!([["links", "failure", "a.txt has a broken link"]]);
    let (o, t) = failed_once("pf-named", &named, "");
    o.look();
    assert_eq!((way(&o, t), asks(&o)), (GOES_BACK.into(), 0));
    // Another service failed too, which would stay so.
    let (o, t) = failed_once("pf-service", &links(), "failure");
    o.look();
    assert_eq!((way(&o, t), asks(&o)), (GOES_BACK.into(), 0));
    // Somebody had it run once more there already: that counts, and there is no third time.
    let (o, t) = failed_once("pf-by-hand", &links(), "");
    second(&o, "failure", LOG, "FAILURE");
    o.look();
    assert_eq!((way(&o, t), asks(&o)), (GOES_BACK.into(), 0));
    // The project does not say so.
    let (o, t) = failed("pf-off", &links(), "");
    o.look();
    assert_eq!((way(&o, t), asks(&o)), (GOES_BACK.into(), 0));
    assert!(!o.said(t).contains("once more"), "{}", o.said(t));
}

#[test]
fn where_github_refuses_the_words_say_which_sign_in_lacks_what() {
    for (key, whose) in [
        ("", "gh uses on this computer"),
        ("git", "git uses for this repository"),
    ] {
        let (o, t) = failed_once(&format!("pf-refused{key}"), &links(), "");
        let helper = "!f() { echo username=pat; echo password=gits; }; f";
        git(&o.folder(), &["config", "credential.helper", helper]);
        let with = project_folder::set(&format!("finish_key = '{key}'"), 1);
        o.p.set(&with, o.p.project);
        let no =
            "gh: Resource not accessible by personal access token (HTTP 403)\trerun-failed-jobs";
        std::fs::write(o.p.dir.join("down"), no).unwrap();
        o.look();
        assert_eq!((way(&o, t), asks(&o)), (GOES_BACK.into(), 1));
        let said = o.said(t);
        assert!(
            said.contains(&format!(
                "GitHub did not take the ask. The key that {whose}"
            )) && said.contains("Actions: Read and write"),
            "{said}"
        );
        let told = text(&o.p.e.online_failure(t).unwrap(), "output").to_string();
        assert!(!told.contains("Read and write"), "{told}");
        // Kept for the project too, which its settings show.
        let project = o.p.e.row("projects", o.p.project).unwrap();
        let kept = text(&project, "check_ci_refused");
        assert!(kept.contains(&format!("The key that {whose}")), "{kept}");
        assert_eq!(o.p.notices("project-"), 1);
    }
}

#[test]
fn while_the_project_is_paused_nothing_is_run_once_more() {
    let (o, t) = failed_once("pf-second-paused", &links(), "");
    pause(&o, 5);
    o.look();
    assert_eq!((way(&o, t), asks(&o)), ("check".into(), 0));
    pause(&o, 0);
    waits(&o, t);
    // Paused after it was asked for: what comes of it is read, and nothing begins.
    pause(&o, 5);
    waits(&o, t);
    second(&o, "failure", LOG, "FAILURE");
    o.look();
    assert_eq!(way(&o, t), GOES_BACK);
    let why = text(&o.p.view(t), "why").to_string();
    assert!(why.ends_with("once the project goes on"), "{why}");
}

#[test]
fn a_second_time_that_takes_too_long_is_the_persons_until_it_ends() {
    for end in ["failure", "success"] {
        let (o, t) = failed_once(&format!("pf-second-long-{end}"), &links(), "");
        waits(&o, t);
        let sql = "UPDATE pull_requests SET since = since - 8000 WHERE task_id = ?1";
        o.p.set(sql, t);
        // While it runs, nothing has failed for GitHub.
        second(&o, "", "", "PENDING");
        waits(&o, t);
        let sql =
            "UPDATE pull_requests SET failed = json_set(failed, '$.asked', 1) WHERE task_id = ?1";
        o.p.set(sql, t);
        let theirs = || {
            o.look();
            let why = text(&o.p.view(t), "why").to_string();
            assert!(
                why.contains("once more there, and that has not ended"),
                "{why}"
            );
            assert_eq!(o.p.e.standing_word(t), "online_back");
            assert_eq!((way(&o, t), o.p.notices("pull-")), ("check".into(), 1));
        };
        theirs();
        theirs();
        // One look that could not read it changes nothing.
        let down = o.p.dir.join("down");
        std::fs::write(&down, "gh: Server Error (HTTP 502)\tcheck-runs").unwrap();
        theirs();
        std::fs::remove_file(down).unwrap();
        // It ends after all.
        let says = if end == "failure" {
            "FAILURE"
        } else {
            "SUCCESS"
        };
        second(&o, end, LOG, says);
        o.look();
        let (goes_on, words) = match end {
            "failure" => (GOES_BACK, "That was the second time"),
            _ => ("", "passed only the second time"),
        };
        assert_eq!((way(&o, t), asks(&o)), (goes_on.into(), 1));
        assert_eq!(o.said(t).matches(words).count(), 1, "{}", o.said(t));
    }
}

#[test]
fn newer_work_ends_the_wait_for_a_second_time() {
    // The person wrote to its agent, which changed something: the second time says nothing of that.
    let (o, t) = failed_once("pf-second-moved", &links(), "");
    waits(&o, t);
    o.p.works(t, "a.txt", "three\n");
    let head = worktree::head(&o.wt(t)).unwrap();
    let sql = format!("UPDATE tasks SET head_sha = '{head}' WHERE id = ?1");
    o.p.set(&sql, t);
    second(&o, "failure", LOG, "FAILURE");
    o.look();
    goes(&o, t);
    assert_eq!((sent(&o, t), asks(&o)), (0, 1));
    assert!(!o.said(t).contains("second time"), "{}", o.said(t));
}

#[test]
fn a_look_that_a_whole_finish_overtook_writes_nothing() {
    let (o, t) = failed("pf-overtaken", &links(), "");
    let project = o.p.e.row("projects", o.p.project).unwrap();
    let before = o.row(t);
    let repo = finish_pull::repo_of(&before, &project).unwrap();
    // The same commit was sent again since that look read the row.
    let sql = "UPDATE pull_requests SET since = since + 1 WHERE task_id = ?1";
    o.p.set(sql, t);
    let look = |row: &Value| {
        o.p.e
            .look_at_failed(&project, &repo, row, &Value::Null, None)
    };
    assert!(look(&before).is_null());
    assert!(kept(&o.row(t)).is_null());
    assert!(look(&o.row(t))["output"].is_string());
    assert!(kept(&o.row(t))["output"].is_string());
}

#[test]
fn a_new_commit_is_asked_about_anew_and_a_closed_task_not_at_all() {
    let (o, t) = failed("pf-anew", &links(), "");
    o.look();
    goes(&o, t);
    assert_eq!(way(&o, t), "check");
    // More work of the task's is sent, and fails there too.
    o.p.works(t, "a.txt", "three\n");
    assert!(o.p.e.online_failure(t).is_none());
    o.finish(t);
    assert!(
        kept(&o.row(t)).is_null(),
        "what is kept is of the commit before"
    );
    ran(&o, &links(), "");
    o.look();
    assert_eq!(way(&o, t), GOES_BACK);
    // Discarded before its agent got it, nothing is sent.
    o.p.e.discard(t).unwrap();
    goes(&o, t);
    assert!(o.p.e.online_failure(t).is_none());
    assert_eq!((sent(&o, t), o.p.state(t)), (0, "discarded".into()));
    // Merged there all the same, failed check or not: it comes in, and nothing is sent.
    let (o, t) = failed("pf-merged", &links(), "");
    o.look();
    o.there(&["merge", "7", "squash"]);
    o.look();
    goes(&o, t);
    assert_eq!((sent(&o, t), o.p.state(t)), (0, "merged".into()));
}

/// Work that GitHub merges by itself, thrown out of its line once, and in it again. Nobody but the test looks at it.
fn in_line_again(name: &str) -> (Online, i64) {
    let o = Online::on(name);
    let rules = project_folder::set("finish_merge = 'rules'", 1);
    o.p.set(&rules, o.p.project);
    std::fs::write(o.p.dir.join("state"), "BLOCKED").unwrap();
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.look();
    o.there(&["line", "7", "main", &links().to_string()]);
    out(&o);
    assert_eq!((row_int(&o, t, "again"), line_asks(&o)), (1, 0));
    (o, t)
}

/// The project is paused since `ts`, or goes on (0).
fn pause(o: &Online, ts: i64) {
    let sql = format!("UPDATE projects SET paused_ts = {ts} WHERE id = ?1");
    o.p.set(&sql, o.p.project);
}

fn row_int(o: &Online, t: i64, key: &str) -> i64 {
    o.row(t)[key].as_i64().unwrap()
}

/// GitHub throws it out, more than a minute after it was told, and Workroom looks.
fn out(o: &Online) {
    o.there(&["out", "7", "failed_checks"]);
    let sql = "UPDATE pull_requests SET rules_at = rules_at - 60, since = since - 60 WHERE project_id = ?1";
    o.p.set(sql, o.p.project);
    o.look();
}

/// The same a second time, after a run of it `on` that ended so. The second look is the one that decides.
fn out_again(o: &Online, on: &str, jobs: &Value) {
    o.there(&["line", "7", on, &jobs.to_string()]);
    out(o);
    o.look();
}

/// How often GitHub was asked for the runs in its line.
fn line_asks(o: &Online) -> usize {
    let log = std::fs::read_to_string(o.p.dir.join("log")).unwrap();
    log.matches("event=merge_group").count()
}

/// It is the person's, who may have GitHub merge it after all, with these words, and its agent has nothing of it.
fn is_the_persons(o: &Online, t: i64, says: &str) {
    goes(o, t);
    let place = o.p.view(t);
    let why = text(&place, "why");
    assert_eq!((text(&place, "kind"), sent(o, t)), ("off", 0), "{place}");
    assert!(
        why.contains(says) && why.contains("once more by itself"),
        "{why}"
    );
    assert_eq!(o.p.notices("pull-"), 1);
}

#[test]
fn thrown_out_of_githubs_line_again_its_agent_gets_it_once_and_what_it_mends_goes_in() {
    let (mut o, t) = in_line_again("pf-line");
    o.there(&["line", "7", "main", &links().to_string()]);
    out(&o);
    assert_eq!(
        (way(&o, t), line_asks(&o)),
        (String::new(), 0),
        "one look decides nothing"
    );
    o.look();
    assert_eq!((way(&o, t), o.p.notices("pull-")), (GOES_BACK.into(), 0));
    let check = o.p.e.online_failure(t).unwrap();
    let told = check_fix::online_told("", text(&check, "output"), check["line"] == true);
    for says in [
        "broken link: prices.html",
        "GitHub's line for merging",
        "the newest version of the project",
        "An Update brings",
    ] {
        assert!(told.contains(says), "{told}");
    }
    assert!(
        !told.contains("Links of") && !told.contains("exactly the work"),
        "{told}"
    );
    // Workroom ends before it was sent: the next one has what was read.
    let _room = one_at_a_time(&mut o);
    o.look();
    o.look();
    goes(&o, t);
    assert_eq!(sent(&o, t), 1, "{}", o.said(t));
    o.p.wait("GitHub to be told", || {
        text(&o.row(t), "rules") == pull_rules::HELD
    });
    o.look();
    goes(&o, t);
    assert_eq!(
        (sent(&o, t), line_asks(&o), o.p.notices("pull-")),
        (1, 1, 0)
    );
    assert_eq!(o.pulls()[0]["auto"], Value::Null);
    // Mended and finished again, it goes in.
    o.p.e.leave_line(t);
    o.p.works(t, "a.txt", "two, better\n");
    o.finish(t);
    o.look();
    assert_eq!(
        (row_int(&o, t, "again"), &o.pulls()[0]["auto"]),
        (0, &json!("squash"))
    );
    o.there(&["met", "7"]);
    o.p.wait("it to come in", || {
        o.look();
        o.p.state(t) == "merged"
    });
    assert_eq!(o.p.read("a.txt"), "two, better\n");
}

#[test]
fn finished_again_with_the_same_commit_what_failed_in_the_line_before_counts_for_nothing() {
    let (o, t) = in_line_again("pf-line-same");
    out_again(&o, "main", &links());
    // Its agent had it, and found nothing to mend.
    o.p.e.online_failure_over(t, true);
    assert_eq!(kept(&o.row(t))["given"], true);
    let before = o.row(t);
    // An Update that changes none of its files moves the task on, and Finish sends the commit that is there already.
    let empty = ["commit", "-q", "--allow-empty", "-m", "Update"];
    let done = std::process::Command::new("git")
        .args(["-c", "user.name=a", "-c", "user.email=a@example.invalid"])
        .args(empty)
        .current_dir(o.wt(t))
        .status();
    assert!(done.unwrap().success());
    let head = worktree::head(&o.wt(t)).unwrap();
    let sql = format!("UPDATE tasks SET head_sha = '{head}' WHERE id = ?1");
    o.p.set(&sql, t);
    o.finish(t);
    let row = o.row(t);
    assert_eq!(row["sent"], before["sent"]);
    assert_ne!(row["seen"], before["seen"]);
    o.look();
    out(&o);
    out_again(&o, "main", &links());
    assert_eq!((way(&o, t), line_asks(&o)), (GOES_BACK.into(), 2));
}

#[test]
fn what_failed_in_the_line_with_others_work_or_cannot_be_told_is_the_persons() {
    let (o, t) = in_line_again("pf-line-others");
    out_again(&o, "others", &links());
    is_the_persons(&o, t, "others' work was tested together with it");
    // Their press has it join again, and what failed before counts for nothing then.
    o.p.e.pull_rules_again(t).unwrap();
    assert!(kept(&o.row(t)).is_null());

    let (o, t) = in_line_again("pf-line-name");
    out_again(&o, "something-else", &links());
    is_the_persons(&o, t, "can't tell for sure what was tested");

    // Only runs of the time before this work was sent.
    let (o, t) = in_line_again("pf-line-before");
    o.p.set(
        "UPDATE pull_requests SET since = since + 9000 WHERE task_id = ?1",
        t,
    );
    out_again(&o, "main", &links());
    is_the_persons(&o, t, "can't tell for sure what was tested");

    // Another service's check failed there.
    let (o, t) = in_line_again("pf-line-service");
    out_again(&o, "main", &json!([]));
    is_the_persons(&o, t, "GitHub has no lines of it");

    // One was only cancelled there.
    let (o, t) = in_line_again("pf-line-cancelled");
    out_again(&o, "main", &json!([["links", "cancelled", ""]]));
    is_the_persons(&o, t, "did not run to its end: links, cancelled");

    // The sign-in may not read it: asked for a few times.
    let (o, t) = in_line_again("pf-line-unread");
    out_again(&o, "main", &json!([["links", "failure", null]]));
    o.look();
    assert_eq!((way(&o, t), o.p.notices("pull-")), (String::new(), 0));
    o.look();
    is_the_persons(&o, t, "could not be read");
}

/// The same as `in_line_again`, in a project that has what failed run once more.
fn in_line_once(name: &str) -> (Online, i64) {
    let (o, t) = in_line_again(name);
    once_more(&o);
    (o, t)
}

/// A run of the line `on` with these jobs, whose time is up there, and the looks at that.
fn out_late(o: &Online, on: &str, jobs: &Value) {
    o.there(&["line", "7", on, &jobs.to_string()]);
    o.there(&["out", "7", "checks_timed_out"]);
    let sql = "UPDATE pull_requests SET rules_at = rules_at - 60, since = since - 60 WHERE project_id = ?1";
    o.p.set(sql, o.p.project);
    o.look();
    o.look();
}

/// It is in the line again, in nobody's hands, and that was said so often.
fn joined(o: &Online, t: i64, again: i64, said: usize) {
    o.look();
    goes(o, t);
    let place = o.p.view(t);
    assert_eq!((way(o, t), sent(o, t)), (String::new(), 0), "{place}");
    assert_eq!(row_int(o, t, "again"), again, "{}", o.row(t));
    assert_eq!(o.pulls()[0]["auto"], "squash");
    assert_eq!(o.p.e.standing_word(t), "online");
    assert!(o.p.e.online_failure(t).is_none());
    assert_eq!((joins(o, t).len(), o.p.notices("pull-")), (said, 0));
}

/// The notes that it joins once more.
fn joins(o: &Online, t: i64) -> Vec<Value> {
    let sql = "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%has it join the line once more%'";
    let notes = o.p.e.db(|c| db::rows(c, sql, params![t])).unwrap();
    let read = |n: &Value| serde_json::from_str(text(n, "data")).unwrap();
    notes.iter().map(read).collect()
}

#[test]
fn thrown_out_twice_by_what_names_no_changed_file_it_joins_once_more_and_is_merged() {
    let (o, t) = in_line_once("pf-line-joins");
    out_again(&o, "main", &links());
    joined(&o, t, 2, 1);
    let note = &joins(&o, t)[0];
    for says in ["a second time", "Links of @ann", "No line of that names"] {
        assert!(text(note, "text").contains(says), "{note}");
        assert!(text(&o.p.view(t), "why").contains(says), "{}", o.p.view(t));
    }
    // The page shows Details only of a note that is a line of its own.
    assert_eq!(note["warn"], true);
    let lines = text(note, "output");
    assert!(lines.contains("broken link: prices.html"), "{note}");
    assert!(!o.row(t).to_string().contains("broken link"));
    o.there(&["met", "7"]);
    o.look();
    assert_eq!((o.p.state(t), joins(&o, t).len()), ("merged".into(), 1));
}

#[test]
fn thrown_out_a_third_time_its_agent_gets_it_once_and_it_joins_no_more() {
    let (mut o, t) = in_line_once("pf-line-third");
    out_again(&o, "main", &links());
    joined(&o, t, 2, 1);
    let other = json!([["Prices", "failure", "the third time's own line"]]);
    out_again(&o, "main", &other);
    assert_eq!((way(&o, t), row_int(&o, t, "again")), (GOES_BACK.into(), 2));
    let check = o.p.e.online_failure(t).unwrap();
    assert!(text(&check, "output").contains("the third time's own line"));
    assert!(!text(&check, "output").contains("broken link"), "{check}");
    assert!(
        o.said(t).contains("That was the third time"),
        "{}",
        o.said(t)
    );
    let _room = one_at_a_time(&mut o);
    goes(&o, t);
    o.look();
    goes(&o, t);
    assert_eq!((sent(&o, t), joins(&o, t).len()), (1, 1));

    // Out a third time with no run of its own: what the second wrote is not taken for it.
    let (o, t) = in_line_once("pf-line-third-none");
    out_again(&o, "main", &links());
    joined(&o, t, 2, 1);
    // The first time's run began more than a minute before the second's, as it does there.
    let mut there = o.pulls();
    there[0]["line"][0]["made"] = json!(1);
    std::fs::write(o.p.dir.join("pulls.json"), json!(there).to_string()).unwrap();
    out(&o);
    o.look();
    goes(&o, t);
    let why = text(&o.p.view(t), "why").to_string();
    assert!(
        why.contains("twice more by itself") && why.contains("a third time"),
        "{why}"
    );
    assert!(why.contains("can't tell for sure what was tested"), "{why}");
    // Their press begins the count anew.
    o.p.e.pull_rules_again(t).unwrap();
    o.look();
    joined_anew(&o, t);
}

fn joined_anew(o: &Online, t: i64) {
    assert_eq!((row_int(o, t, "again"), way(o, t)), (0, String::new()));
    assert_eq!(o.pulls()[0]["auto"], "squash");
    assert!(kept(&o.row(t)).is_null());
}

#[test]
fn what_names_a_changed_file_or_cannot_be_read_goes_its_way_the_second_time() {
    let named = json!([
        ["links", "failure", LOG],
        ["texts", "failure", "a.txt:1: two words"]
    ]);
    // Read, and with no changed file named, it joins; else it is as without the setting.
    let (o, t) = in_line_once("pf-line-unnamed");
    out_again(&o, "main", &links());
    joined(&o, t, 2, 1);

    let (o, t) = in_line_once("pf-line-named");
    out_again(&o, "main", &named);
    let at = (way(&o, t), row_int(&o, t, "again"), joins(&o, t).len());
    assert_eq!(at, (GOES_BACK.into(), 1, 0));

    let (o, t) = in_line_once("pf-line-unreadable");
    out_again(&o, "main", &json!([["links", "failure", null]]));
    o.look();
    o.look();
    is_the_persons(&o, t, "could not be read");

    let (o, t) = in_line_again("pf-line-off");
    out_again(&o, "main", &links());
    let at = (way(&o, t), row_int(&o, t, "again"), joins(&o, t).len());
    assert_eq!(at, (GOES_BACK.into(), 1, 0));
}

#[test]
fn with_others_work_in_the_run_it_joins_too_and_no_agent_gets_the_lines() {
    let (o, t) = in_line_once("pf-line-with-others");
    // The others' checks still run there: that is waited for.
    o.there(&["line", "7", "others", &json!([["x", "", ""]]).to_string()]);
    out(&o);
    o.look();
    assert_eq!((way(&o, t), row_int(&o, t, "again")), (String::new(), 1));
    out_again(&o, "others", &links());
    joined(&o, t, 2, 1);
    assert!(text(&joins(&o, t)[0], "output").contains("broken link"));
    // The third time it is the person's, and no agent's.
    out_again(&o, "others", &links());
    goes(&o, t);
    let why = text(&o.p.view(t), "why").to_string();
    assert!(
        why.contains("twice more") && why.contains("others' work"),
        "{why}"
    );
    assert!(sent(&o, t) == 0 && o.p.e.online_failure(t).is_none());

    let (o, t) = in_line_once("pf-line-others-named");
    let named = json!([["texts", "failure", "a.txt:1: two words"]]);
    out_again(&o, "others", &named);
    is_the_persons(&o, t, "others' work was tested together with it");
}

#[test]
fn paused_or_stopped_before_github_was_told_it_joins_once_and_says_so_once() {
    let (o, t) = in_line_once("pf-line-joins-paused");
    pause(&o, 5);
    out_again(&o, "main", &links());
    let held = |o: &Online| {
        assert_eq!(
            (kept(&o.row(t))["joins"] == true, o.p.notices("pull-")),
            (true, 0)
        );
        assert_eq!((row_int(o, t, "again"), joins(o, t).len()), (1, 0));
        assert_eq!((&o.pulls()[0]["auto"], sent(o, t)), (&Value::Null, 0));
        let why = text(&o.p.view(t), "why").to_string();
        assert!(why.contains("as soon as it can"), "{why}");
    };
    held(&o);
    // Workroom stops with that in the row, and the next one goes by it.
    let o = again(o);
    o.look();
    held(&o);
    let asked = line_asks(&o);
    pause(&o, 0);
    // GitHub is told, and no answer comes: Workroom stops there.
    let down = o.p.dir.join("down");
    std::fs::write(&down, "HTTP 502\tpr merge\n").unwrap();
    o.look();
    o.look();
    let row = o.row(t);
    assert_eq!((text(&row, "armed"), row_int(&o, t, "again")), ("asked", 2));
    std::fs::remove_file(down).unwrap();
    let o = again(o);
    o.look();
    joined(&o, t, 2, 1);
    assert_eq!(line_asks(&o), asked, "the lines are read once");
}

#[test]
fn written_to_before_it_joins_once_more_it_does_not() {
    let (o, t) = in_line_once("pf-line-joins-held");
    pause(&o, 5);
    out_again(&o, "main", &links());
    assert_eq!(kept(&o.row(t))["joins"], true);
    o.p.e.pull_hold(t, pull_rules::WROTE);
    pause(&o, 0);
    o.look();
    o.look();
    assert_eq!((row_int(&o, t, "again"), joins(&o, t).len()), (1, 0));
    assert_eq!(o.pulls()[0]["auto"], Value::Null);
}

#[test]
fn checks_that_do_not_end_in_time_there_have_it_join_again_and_then_are_the_persons() {
    // The last job still waits for a machine.
    let waits = json!([["texts", "success", ""], ["links", "", ""]]);
    let (o, t) = in_line_once("pf-line-late");
    out_late(&o, "main", &waits);
    joined(&o, t, 2, 1);
    let note = &joins(&o, t)[0];
    let says = "its checks there did not end in time, and none of them had failed";
    assert!(text(note, "text").contains(says), "{note}");
    assert!(!note.to_string().contains("Details"), "{note}");
    assert!(text(&o.p.view(t), "why").contains(says));
    out_late(&o, "main", &waits);
    goes(&o, t);
    let place = o.p.view(t);
    assert_eq!((text(&place, "kind"), sent(&o, t)), ("off", 0), "{place}");
    let why = text(&place, "why");
    assert!(
        why.contains("twice more") && why.contains("did not end in time"),
        "{why}"
    );
    assert!(!why.contains("failed"), "{why}");

    // Without the setting it is the person's the second time.
    let (o, t) = in_line_again("pf-line-late-off");
    out_late(&o, "main", &waits);
    is_the_persons(&o, t, "did not end in time");

    // A check of another service's had failed: that is no run in which none had.
    let (o, t) = in_line_once("pf-line-late-service");
    let service = json!([["links", "", ""], ["scan", "failure", "", "elsewhere"]]);
    out_late(&o, "main", &service);
    is_the_persons(&o, t, "did not end in time");
    let why = text(&o.p.view(t), "why").to_string();
    assert!(
        why.contains("GitHub has no lines of it that Workroom can read")
            && !why.contains("what failed there"),
        "{why}"
    );
    assert!(joins(&o, t).is_empty());

    // Unreadable after retries when time was up: neutral words, not claiming anything failed.
    let (o, t) = in_line_once("pf-line-late-unread");
    out_late(&o, "main", &json!([["links", "failure", null]]));
    o.look();
    o.look();
    is_the_persons(&o, t, "how its checks stood there could not be read");
    let why = text(&o.p.view(t), "why").to_string();
    assert!(!why.contains("what failed"), "{why}");
}

#[test]
fn a_cancelled_job_when_time_was_up_is_named_and_does_not_change_joining() {
    let cancelled = json!([["links", "cancelled", ""], ["texts", "", ""]]);
    let (o, t) = in_line_once("pf-line-late-cancelled");
    let asked = line_asks(&o);
    out_late(&o, "main", &cancelled);
    joined(&o, t, 2, 1);
    assert_eq!(line_asks(&o), asked + 1);
    let note = &joins(&o, t)[0];
    let said = text(note, "text");
    assert!(
        said.contains("links, cancelled after 17 minutes")
            && said.contains("Not run to its end there:")
            && !said.contains("Details"),
        "{note}"
    );
    let why = text(&o.p.view(t), "why").to_string();
    assert!(why.contains("links, cancelled after 17 minutes"), "{why}");
    // The third time it is the person's, still naming it, without saying it caused the timeout.
    out_late(&o, "main", &cancelled);
    goes(&o, t);
    let place = o.p.view(t);
    assert_eq!((text(&place, "kind"), sent(&o, t)), ("off", 0), "{place}");
    let why = text(&place, "why");
    assert!(
        why.contains("twice more")
            && why.contains("Not run to its end there: links, cancelled after 17 minutes"),
        "{why}"
    );
    assert_eq!(o.p.notices("pull-"), 1);
    assert!(o.p.e.online_failure(t).is_none());

    // Without the setting it is the person's the second time, naming it.
    let (o, t) = in_line_again("pf-line-late-cancelled-off");
    out_late(&o, "main", &cancelled);
    is_the_persons(&o, t, "links, cancelled after 17 minutes");
    assert!(joins(&o, t).is_empty());

    // With another service failing too, it is the person's with that reason, not the cancelled job.
    let (o, t) = in_line_once("pf-line-late-cancelled-service");
    let both = json!([
        ["links", "cancelled", ""],
        ["scan", "failure", "", "elsewhere"]
    ]);
    out_late(&o, "main", &both);
    is_the_persons(&o, t, "GitHub has no lines of it");
    let why = text(&o.p.view(t), "why").to_string();
    assert!(
        !why.contains("what failed there") && !why.contains("links, cancelled"),
        "{why}"
    );
    assert!(joins(&o, t).is_empty());
}

#[test]
fn a_job_that_had_failed_when_time_was_up_goes_back_while_another_still_waits() {
    let jobs = |log: &str| json!([["texts", "failure", log], ["links", "", ""]]);
    let (o, t) = in_line_once("pf-line-late-named");
    out_late(&o, "main", &jobs("a.txt:1: two words"));
    assert_eq!((way(&o, t), joins(&o, t).len()), (GOES_BACK.into(), 0));
    // The third time, whatever it names.
    let (o, t) = in_line_once("pf-line-late-third");
    out_late(&o, "main", &jobs("prices.html:1: two words"));
    joined(&o, t, 2, 1);
    out_late(&o, "main", &jobs("prices.html:1: two words"));
    assert_eq!((way(&o, t), joins(&o, t).len()), (GOES_BACK.into(), 1));
}

#[test]
fn one_call_to_github_that_fails_is_tried_again_before_it_is_decided_who_has_it() {
    for on in ["main", "others"] {
        let (o, t) = in_line_once(&format!("pf-line-blip-{on}"));
        o.there(&["line", "7", on, &links().to_string()]);
        out(&o);
        // The first of the calls that read that run fails, and no other.
        let (gh, real) = (o.p.dir.join("gh"), o.p.dir.join("gh-real"));
        std::fs::rename(&gh, &real).unwrap();
        let (real, blip) = (real.display(), o.p.dir.join("blip"));
        let blip = blip.display();
        let words = format!(
            "case \"$*\" in *check-runs*) [ -e '{blip}' ] || {{ touch '{blip}'; echo 'HTTP 502' >&2; exit 1; }};; esac\n\
             exec '{real}' \"$@\""
        );
        crate::test_script::script(&gh, &words);
        o.look();
        assert!(o.p.dir.join("blip").exists());
        goes(&o, t);
        let at = (way(&o, t), sent(&o, t), o.p.notices("pull-"));
        assert_eq!(at, (String::new(), 0, 0), "{on}: {}", o.row(t));
        o.look();
        joined(&o, t, 2, 1);
    }
}

#[test]
fn with_a_commit_of_somebody_on_top_nothing_is_read_of_the_line() {
    let (o, t) = in_line_again("pf-line-added");
    o.there(&["add", "7", "b.txt", "of somebody"]);
    out_again(&o, "main", &links());
    goes(&o, t);
    assert_eq!(
        (text(&o.row(t), "rules"), sent(&o, t), line_asks(&o)),
        (pull_rules::OFF, 0, 0)
    );
}

#[test]
fn what_failed_in_the_line_waits_while_the_project_is_paused() {
    let (o, t) = in_line_again("pf-line-paused");
    pause(&o, 5);
    out_again(&o, "main", &links());
    let why = text(&o.p.view(t), "why").to_string();
    assert!(why.contains("while the project is paused"), "{why}");
    assert_eq!((way(&o, t), line_asks(&o)), ("check".into(), 0));
    pause(&o, 0);
    o.look();
    assert_eq!((way(&o, t), line_asks(&o)), (GOES_BACK.into(), 1));
}

#[test]
fn what_failed_in_the_line_is_the_persons_where_the_settings_send_nothing_back() {
    let (o, t) = in_line_again("pf-line-never");
    let never = project_folder::set("check_fix = '0'", 1);
    o.p.set(&never, o.p.project);
    out_again(&o, "main", &links());
    goes(&o, t);
    o.look();
    let place = o.p.view(t);
    assert_eq!((text(&place, "kind"), sent(&o, t)), ("off", 0), "{place}");
    assert!(text(&place, "why").contains("Links of @ann"), "{place}");
    assert_eq!(o.p.notices("pull-"), 1);
}
