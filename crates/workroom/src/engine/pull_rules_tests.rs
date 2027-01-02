//! What GitHub is told of merging by itself, and what is told to the person, with the stand-in for GitHub of
//! `finish_pull_tests.rs`.
// fits: engine/pull_rules.rs engine/pull_host.rs tests/fake_gh_pulls.py

use super::super::finish_pull::tests::Online;
use super::*;

/// What was asked of `gh`, each request in one line.
fn asked(o: &Online) -> Vec<String> {
    std::fs::read_to_string(o.p.dir.join("log"))
        .unwrap_or_default()
        .lines()
        .map(|l| {
            let words: Vec<String> = serde_json::from_str(l).unwrap();
            words.join(" ")
        })
        .collect()
}

fn told(o: &Online, what: &str) -> usize {
    asked(o).iter().filter(|l| l.contains(what)).count()
}

/// Online, and GitHub merges by itself. What is opened there waits for its rules until a test says that they are met.
fn by_rules(name: &str) -> Online {
    let o = Online::on(name);
    let set = json!({"online": true, "rules": true});
    let on = o.p.e.set_finish_by(o.p.project, &set).unwrap();
    assert_eq!(
        (&on["finish_by"], &on["finish_merge"]),
        (&json!("pull_request"), &json!("rules"))
    );
    o
}

/// The person's Finish, before GitHub is asked about it again: it waits for a check there.
fn sent(o: &Online, id: i64) -> i64 {
    o.finish(id);
    let number = int(&o.row(id), "number");
    o.there(&["say", &number.to_string(), "mergeStateStatus", "BLOCKED"]);
    number
}

fn rules(o: &Online, id: i64) -> (String, String) {
    let row = o.row(id);
    (text(&row, "rules").into(), text(&row, "way").into())
}

#[test]
fn github_merges_what_was_sent_once_its_rules_are_met() {
    let o = by_rules("pr-met");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    let at = text(&o.row(t), "sent").to_string();
    let command =
        format!("pr merge {n} --repo acme/widget --auto --squash --match-head-commit {at}");
    assert_eq!(told(&o, &command), 1, "{:?}", asked(&o));
    assert_eq!(rules(&o, t), (ON.into(), String::new()));
    let place = o.p.view(t);
    assert!(
        text(&place, "why").contains("once its rules are met"),
        "{place}"
    );
    assert_eq!(place["still"], false);
    // Told once.
    o.look();
    o.look();
    assert_eq!((told(&o, "pr merge"), told(&o, "--admin")), (1, 0));
    assert_ne!(o.p.state(t), "merged");
    o.there(&["met", &n]);
    o.look();
    assert_eq!(o.p.state(t), "merged");
    assert!(o.folder().join("a.txt").exists());
}

#[test]
fn where_nothing_is_in_its_way_it_is_merged_at_once() {
    let o = by_rules("pr-at-once");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.look();
    o.look();
    assert_eq!(o.p.state(t), "merged");
}

#[test]
fn a_finish_says_who_merges_and_is_held_to_it() {
    let o = by_rules("pr-shown");
    let t = o.p.task("a.txt", "two\n");
    let ask = o.p.e.finish_online_ask(
        &o.p.e.row("tasks", t).unwrap(),
        &o.p.e.row("projects", o.p.project).unwrap(),
    );
    assert_eq!(
        (&ask["goes"], &ask["rules"]),
        (&json!("acme/widget:rules"), &json!(true))
    );
    let no = o.p.e.finish_shown(t, &json!({"online": "acme/widget"}));
    let no = no.unwrap_err();
    assert!(no.text.contains("GitHub merges once its rules are met"));
    o.p.e
        .finish_shown(t, &json!({"online": "acme/widget:rules"}))
        .unwrap();
    // Without rules it is the other way round.
    let set = |rules: bool| {
        let set = json!({"online": true, "rules": rules});
        o.p.e.set_finish_by(o.p.project, &set).unwrap();
    };
    set(false);
    assert!(o
        .p
        .e
        .finish_shown(t, &json!({"online": "acme/widget:rules"}))
        .is_err());
    // One that is online already keeps what the person was shown.
    let n = sent(&o, t);
    set(true);
    o.look();
    assert_eq!((told(&o, "pr merge"), rules(&o, t).0.as_str()), (0, ""));
    assert!(
        o.p.e.pull_rules_again(t).is_err(),
        "#{n} is somebody's to merge"
    );
    // Set back to the project here, nothing of it is left.
    let off = o.p.e.set_finish_by(o.p.project, &json!({"online": false}));
    assert_eq!(off.unwrap()["finish_merge"], "");
}

#[test]
fn a_message_to_its_agent_stops_it_and_a_press_lets_it_go_on() {
    let o = by_rules("pr-held");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    assert_eq!(o.pulls()[0]["auto"], "squash");
    o.p.e.pull_hold(t, WROTE);
    o.p.wait("GitHub to be told", || o.row(t)["armed"] == "");
    o.look();
    assert_eq!(o.pulls()[0]["auto"], Value::Null);
    assert_eq!(rules(&o, t), (HELD.into(), OFF_WAY.into()));
    let place = o.p.view(t).clone();
    assert_eq!(
        (&place["kind"], &place["still"]),
        (&json!(OFF_WAY), &json!(true))
    );
    assert!(text(&place, "why").contains("you wrote to its agent"));
    // They know what they did: no notice of it.
    let notices =
        o.p.e
            .db(|c| db::rows(c, "SELECT * FROM notices", []))
            .unwrap();
    assert!(notices.is_empty(), "{notices:?}");
    o.there(&["met", &n]);
    o.look();
    assert_ne!(o.p.state(t), "merged", "nobody merges it");
    o.there(&["say", &n, "mergeStateStatus", "BLOCKED"]);
    // The press has the pull requests looked at, at once.
    o.clock_looks();
    o.p.e.pull_rules_again(t).unwrap();
    o.p.wait("GitHub to be told again", || {
        o.pulls()[0]["auto"] == "squash"
    });
    o.clock_waits();
    o.there(&["met", &n]);
    o.p.wait("it to come in", || {
        o.look();
        o.p.state(t) == "merged"
    });
}

#[test]
fn one_in_githubs_own_line_is_taken_out_of_it() {
    let o = by_rules("pr-queue");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    o.there(&["say", &n, "isInMergeQueue", "yes"]);
    o.look();
    assert_eq!(rules(&o, t), (ON.into(), "queued".into()));
    o.p.e.pull_hold(t, WROTE);
    o.p.wait("GitHub to be told", || o.row(t)["armed"] == "");
    assert_eq!(
        (
            told(&o, "dequeuePullRequest("),
            told(&o, "disablePullRequestAutoMerge(")
        ),
        (1, 1)
    );
}

#[test]
fn what_github_cannot_be_told_is_told_to_the_person_and_tried_again() {
    let o = by_rules("pr-still");
    let t = o.p.task("a.txt", "two\n");
    sent(&o, t);
    o.look();
    let down = o.p.dir.join("down");
    std::fs::write(&down, "no route to host\tmutation").unwrap();
    o.p.e.pull_hold(t, WROTE);
    o.p.wait("it to be tried", || {
        rules(&o, t) == (STILL.into(), OFF_WAY.into())
    });
    let place = o.p.view(t).clone();
    assert!(text(&place, "words").contains("may still merge"), "{place}");
    std::fs::remove_file(&down).unwrap();
    o.look();
    assert_eq!(rules(&o, t), (HELD.into(), OFF_WAY.into()));
    assert_eq!(o.pulls()[0]["auto"], Value::Null);
}

#[test]
fn turned_off_there_the_person_is_told_and_nothing_is_turned_on_by_itself() {
    let o = by_rules("pr-off");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    o.there(&["off", &n, "The \u{e9}tat of the checks"]);
    o.look();
    assert_eq!(
        rules(&o, t),
        (ON.into(), String::new()),
        "GitHub may be slow to show it"
    );
    let sql = "UPDATE pull_requests SET rules_at = rules_at - 100 WHERE task_id = ?1";
    o.p.e.db(|c| db::exec(c, sql, params![t])).unwrap();
    // One look says nothing yet: it may be merged in this moment.
    o.look();
    o.look();
    assert_eq!(rules(&o, t), (OFF.into(), OFF_WAY.into()));
    let place = o.p.view(t).clone();
    assert!(
        text(&place, "why").contains("The \u{e9}tat of the checks"),
        "{place}"
    );
    o.look();
    assert_eq!(told(&o, "pr merge"), 1);
    let sql = "SELECT * FROM notices WHERE kind = 'failed'";
    assert_eq!(o.p.e.db(|c| db::rows(c, sql, [])).unwrap().len(), 1);
}

#[test]
fn what_somebody_added_and_nobody_read_here_is_not_merged_by_itself() {
    let o = by_rules("pr-added");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.there(&["add", &n, "theirs.txt", "x"]);
    let sql = "UPDATE pull_requests SET rules_at = rules_at - 100 WHERE task_id = ?1";
    o.p.e.db(|c| db::exec(c, sql, params![t])).unwrap();
    o.look();
    assert_eq!(told(&o, "pr merge"), 0);
    assert_eq!(rules(&o, t), (OFF.into(), ADDED_WAY.into()));
    let why = text(&o.p.view(t), "why").to_string();
    assert!(
        why.contains("you have not read here what was added"),
        "{why}"
    );
}

#[test]
fn more_work_goes_along_and_is_what_github_is_told_to_merge() {
    let o = by_rules("pr-more");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    o.p.works(t, "b.txt", "three\n");
    o.finish(t);
    o.look();
    let row = o.row(t);
    assert_eq!((&row["armed"], &row["rules"]), (&row["sent"], &json!(ON)));
    // From now on somebody merges: GitHub is told so before more goes to it.
    let set = json!({"online": true, "rules": false});
    o.p.e.set_finish_by(o.p.project, &set).unwrap();
    o.p.works(t, "c.txt", "four\n");
    let down = o.p.dir.join("down");
    std::fs::write(&down, "no route to host\tmutation").unwrap();
    let was = o.pulls()[0]["head"].clone();
    o.finish(t);
    assert!(
        text(&o.p.view(t), "words").contains("could not be told not to"),
        "{}",
        o.p.view(t)
    );
    assert_eq!(o.pulls()[0]["head"], was, "nothing was sent");
    assert_eq!(o.row(t)["rules"], ON);
    std::fs::remove_file(&down).unwrap();
    o.finish(t);
    assert_eq!(
        (&o.row(t)["rules"], &o.pulls()[0]["auto"]),
        (&json!(""), &Value::Null)
    );
    o.there(&["met", &n]);
    o.look();
    assert_ne!(o.p.state(t), "merged");
}

#[test]
fn github_brings_those_that_are_behind_up_to_date_one_at_a_time() {
    let o = by_rules("pr-behind");
    let (one, two) = (o.p.task("a.txt", "two\n"), o.p.task("b.txt", "two\n"));
    let (a, b) = (sent(&o, one).to_string(), sent(&o, two).to_string());
    o.look();
    o.there(&["push", "newer.txt", "x"]);
    for n in [&a, &b] {
        o.there(&["say", n, "mergeStateStatus", "BEHIND"]);
    }
    // The first waits for somebody to look at it: it holds nobody up.
    o.there(&["say", &a, "reviewDecision", "REVIEW_REQUIRED"]);
    o.look();
    assert_eq!(
        (
            told(&o, &format!("pulls/{a}/update")),
            told(&o, &format!("pulls/{b}/update"))
        ),
        (0, 1)
    );
    for t in [one, two] {
        assert_eq!(o.p.view(t)["still"], false, "nobody has to do anything");
    }
    // While the checks of that one run, no other is touched.
    o.there(&["say", &b, "checks", "PENDING"]);
    o.there(&["say", &a, "reviewDecision", "APPROVED"]);
    o.look();
    assert_eq!(told(&o, &format!("pulls/{a}/update")), 0);
    o.there(&["say", &b, "checks", "SUCCESS"]);
    o.there(&["met", &b]);
    o.look();
    assert_eq!(told(&o, &format!("pulls/{a}/update")), 1);
    assert_eq!(
        o.p.state(two),
        "merged",
        "brought up to date by GitHub, all of it is what was sent"
    );
    // One that GitHub cannot bring up to date is the person's.
    std::fs::write(
        o.p.dir.join("down"),
        "gh: merge conflict between base and head (HTTP 422)\tupdate-branch",
    )
    .unwrap();
    o.there(&["say", &a, "mergeStateStatus", "BEHIND"]);
    o.look();
    let place = o.p.view(one).clone();
    assert_eq!(place["still"], true);
    assert!(text(&place, "why").contains("merge conflict"), "{place}");
}

#[test]
fn a_paused_project_tells_github_nothing_new() {
    let o = by_rules("pr-paused");
    let t = o.p.task("a.txt", "two\n");
    sent(&o, t);
    let pause = |on: i64| {
        let sql = "UPDATE projects SET paused_ts = ?1 WHERE id = ?2";
        o.p.e
            .db(|c| db::exec(c, sql, params![on, o.p.project]))
            .unwrap();
    };
    pause(1);
    o.p.e.pulls_walk(o.p.project);
    assert_eq!(told(&o, "pr merge"), 0);
    pause(0);
    o.look();
    assert_eq!(told(&o, "pr merge"), 1);
}

#[test]
fn it_is_turned_on_only_where_the_repository_allows_it() {
    let o = Online::on("pr-allowed");
    std::fs::write(
        o.p.dir.join("rules"),
        r#"["REQUIRED_STATUS_CHECKS", "PULL_REQUEST", "DELETION"]"#,
    )
    .unwrap();
    let says = o.p.e.finish_rules(o.p.project).unwrap();
    assert_eq!(
        (&says["can"], &says["waits_for"]),
        (&json!(true), &json!(["checks", "review"]))
    );
    std::fs::write(o.p.dir.join("no-auto"), "").unwrap();
    let set = json!({"online": true, "rules": true});
    let no = o.p.e.set_finish_by(o.p.project, &set).unwrap_err();
    assert!(no.text.contains("Allow auto-merge"));
    let by = o.p.e.finish_by(o.p.project).unwrap();
    assert_eq!((&by["online"], &by["rules"]), (&json!(true), &json!(false)));
}

#[test]
fn where_a_finish_goes_says_who_merges_it() {
    assert_eq!(
        goes_where(&goes("acme/widget", true)),
        ("acme/widget", true)
    );
    assert_eq!(
        goes_where(&goes("acme/widget", false)),
        ("acme/widget", false)
    );
    assert_eq!(goes_where(&goes("", false)), ("", false));
}

#[test]
fn one_that_github_stopped_merging_says_so_only_where_nothing_else_is_in_its_way() {
    let row = json!({"rules": OFF, "armed": ""});
    let open = Pull::default();
    assert_eq!(way_of(&row, &open), OFF_WAY);
    let clash = Pull {
        in_the_way: "clash",
        ..Pull::default()
    };
    assert_eq!(way_of(&row, &clash), "clash");
    // Somebody turned it on there.
    let theirs = Pull {
        by_itself: true,
        ..Pull::default()
    };
    assert_eq!(way_of(&row, &theirs), "");
    assert_eq!(
        way_of(&json!({"rules": OFF, "armed": "c"}), &theirs),
        OFF_WAY
    );
    assert_eq!(way_of(&json!({"rules": ON}), &open), "");
}

#[test]
fn one_that_github_took_out_of_its_line_joins_it_once_more_by_itself() {
    let o = by_rules("pr-out");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    let again = || int(&o.row(t), "again");
    // In the first minute GitHub may only be slow to show what it was told.
    o.there(&["out", &n, "failed_checks"]);
    o.look();
    assert_eq!((told(&o, "pr merge"), again()), (1, 0));
    older(&o, A_WHILE);
    o.look();
    assert_eq!((told(&o, "pr merge"), again()), (2, 1));
    assert_eq!(rules(&o, t), (ON.into(), String::new()));
    let place = o.p.view(t);
    assert!(text(&place, "why").contains("in line once more"), "{place}");
    assert_eq!(place["still"], false);
    let first_notes = |t: i64| {
        let sql = "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%back in line once more by itself%'";
        o.p.e.db(|c| db::rows(c, sql, params![t])).unwrap()
    };
    assert_eq!(first_notes(t).len(), 1, "first join writes one note");
    o.look();
    assert_eq!(first_notes(t).len(), 1, "still one note on later looks");
    // The same commit, by the same rules.
    let at = text(&o.row(t), "sent").to_string();
    let command =
        format!("pr merge {n} --repo acme/widget --auto --squash --match-head-commit {at}");
    assert_eq!((told(&o, &command), told(&o, "--admin")), (2, 0));
    // A second time it is the person's, and their press counts from the start.
    o.there(&["out", &n, "failed_checks"]);
    older(&o, A_WHILE);
    // One look says nothing yet: it may be merged in this moment.
    o.look();
    o.look();
    assert_eq!(told(&o, "pr merge"), 2);
    assert_eq!(rules(&o, t), (OFF.into(), OFF_WAY.into()));
    assert!(text(&o.p.view(t), "why").contains("once more by itself, and is not in it any more"));
    o.p.e.pull_rules_again(t).unwrap();
    o.look();
    assert_eq!((told(&o, "pr merge"), again()), (3, 0));
    o.there(&["met", &n]);
    o.look();
    assert_eq!(o.p.state(t), "merged");
}

#[test]
fn one_whose_checks_did_not_end_in_time_there_joins_again_the_first_time_and_is_merged() {
    let o = by_rules("pr-out-late");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    o.there(&["out", &n, "checks_timed_out"]);
    older(&o, A_WHILE);
    o.look();
    assert_eq!((told(&o, "pr merge"), int(&o.row(t), "again")), (2, 1));
    let why = text(&o.p.view(t), "why").to_string();
    assert!(why.contains("do not end in time"), "{why}");
    let sql = "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%did not end in time%' AND data LIKE '%back in line once more by itself%'";
    let notes = o.p.e.db(|c| db::rows(c, sql, params![t])).unwrap();
    assert_eq!(notes.len(), 1, "late first join writes one note");
    o.there(&["met", &n]);
    o.look();
    assert_eq!(o.p.state(t), "merged");
    // Where somebody merges such work by now, it is theirs, with the reason.
    let t = o.p.task("a.txt", "three\n");
    let n = sent(&o, t).to_string();
    o.look();
    let set = json!({"online": true, "rules": true, "hold": "*.txt"});
    o.p.e.set_finish_by(o.p.project, &set).unwrap();
    o.there(&["out", &n, "checks_timed_out"]);
    older(&o, A_WHILE);
    o.look();
    o.look();
    let why = text(&o.p.view(t), "why").to_string();
    assert!(
        why.contains("its checks there did not end in time"),
        "{why}"
    );
}

#[test]
fn one_that_a_person_took_out_or_whose_own_check_failed_does_not_join_again() {
    let o = by_rules("pr-out-by");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    o.there(&["off", &n, "taken out"]);
    older(&o, A_WHILE);
    // One look says nothing yet: it may be merged in this moment.
    o.look();
    o.look();
    assert_eq!(rules(&o, t).0, OFF);
    o.p.e.pull_rules_again(t).unwrap();
    o.look();
    o.there(&["say", &n, "checks", "FAILURE"]);
    o.there(&["out", &n, "failed_checks"]);
    older(&o, A_WHILE);
    o.look();
    o.look();
    assert_eq!(rules(&o, t), (OFF.into(), "check".into()));
    assert_eq!((told(&o, "pr merge"), int(&o.row(t), "again")), (2, 0));
}

/// `gh` as a slow or lost answer has it: what holds `of` is done, then waits for the file `go`, and ends with an error.
fn lost_answer(o: &Online, of: &str) {
    let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_gh_pulls.py");
    let d = o.p.dir.display();
    let words = format!(
        "python3 '{fake}' '{d}' gh \"$@\"\nr=$?\ncase \"$*\" in *'{of}'*) touch '{d}/took'; \
         while [ ! -e '{d}/go' ]; do sleep 0.05; done; echo 'timed out' >&2; exit 1;; esac\nexit $r"
    );
    crate::test_script::script(&o.p.dir.join("gh"), &words);
}

fn go(o: &Online) {
    std::fs::write(o.p.dir.join("go"), "").unwrap();
}

fn older(o: &Online, by: i64) {
    let sql = "UPDATE pull_requests SET rules_at = rules_at - ?1, since = since - ?1";
    o.p.e.db(|c| db::exec(c, sql, params![by])).unwrap();
}

#[test]
fn what_is_added_after_github_was_told_stops_it_until_that_was_read_here() {
    let o = by_rules("pr-added-later");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    // The newest work of the project, brought in there with GitHub's button, is nothing new.
    o.there(&["push", "newer.txt", "x"]);
    o.there(&["update", &n]);
    o.look();
    assert_eq!(
        (rules(&o, t).0.as_str(), &o.pulls()[0]["auto"]),
        (ON, &json!("squash"))
    );
    // What cannot be read is not said to be somebody's.
    o.there(&["add", &n, "theirs.txt", "x"]);
    let away = o.p.dir.join("away.git");
    std::fs::rename(o.up(), &away).unwrap();
    let head = o.pulls()[0]["head"].clone();
    let read = o.p.e.pull_added(
        &json!({"number": 7, "there": head, "sent": head}),
        &o.p.e.row("projects", o.p.project).unwrap(),
    );
    assert_eq!(read, None);
    std::fs::rename(&away, o.up()).unwrap();
    o.look();
    assert_eq!(rules(&o, t), (OFF.into(), ADDED_WAY.into()));
    assert_eq!(o.pulls()[0]["auto"], Value::Null);
    o.there(&["met", &n]);
    o.look();
    assert_ne!(o.p.state(t), "merged");
    assert!(!o.folder().join("theirs.txt").exists());
    let no = o.p.e.pull_rules_again(t).unwrap_err();
    assert!(no.text.contains("somebody added to it online"));
}

#[test]
fn written_to_while_github_takes_it_with_no_answer_it_is_told_not_to() {
    let o = by_rules("pr-lost");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    lost_answer(&o, "pr merge");
    let (e, project) = (o.p.e.clone(), o.p.project);
    let walk = std::thread::spawn(move || e.pulls_walk(project));
    o.p.wait("it is taken", || o.p.dir.join("took").exists());
    o.p.e.pull_hold(t, WROTE);
    let words = text(&o.p.view(t), "words").to_string();
    assert!(words.contains("may still merge"), "{words}");
    go(&o);
    walk.join().unwrap();
    o.p.wait("GitHub to be told", || rules(&o, t).0 == HELD);
    assert_eq!(o.pulls()[0]["auto"], Value::Null);
    o.there(&["met", &n]);
    o.look();
    assert_ne!(o.p.state(t), "merged");
}

#[test]
fn after_a_lost_answer_a_finish_that_somebody_merges_is_not_merged_by_github() {
    let o = by_rules("pr-lost-more");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    lost_answer(&o, "pr merge");
    go(&o);
    o.look();
    assert_eq!(
        (&o.row(t)["armed"], &o.pulls()[0]["auto"]),
        (&json!(ASKED), &json!("squash"))
    );
    let set = json!({"online": true, "rules": false});
    o.p.e.set_finish_by(o.p.project, &set).unwrap();
    o.p.works(t, "c.txt", "four\n");
    o.finish(t);
    assert_eq!(
        (&o.row(t)["armed"], &o.pulls()[0]["auto"]),
        (&json!(""), &Value::Null)
    );
    o.there(&["met", &n]);
    o.look();
    assert_ne!(o.p.state(t), "merged");
}

#[test]
fn a_lost_answer_is_looked_for_and_not_asked_for_twice() {
    let o = by_rules("pr-lost-on");
    let t = o.p.task("a.txt", "two\n");
    sent(&o, t);
    lost_answer(&o, "pr merge");
    go(&o);
    o.look();
    o.look();
    let row = o.row(t);
    assert_eq!((&row["armed"], &row["rules"]), (&row["sent"], &json!(ON)));
    assert_eq!(told(&o, "pr merge"), 1);
}

#[test]
fn written_to_while_more_of_it_fails_to_go_the_earlier_part_is_held_too() {
    let o = by_rules("pr-held-more");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    let hook = o.up().join("hooks/pre-receive");
    std::fs::create_dir_all(o.up().join("hooks")).unwrap();
    let d = o.p.dir.display();
    let waits = format!("touch '{d}/took'; while [ ! -e '{d}/go' ]; do sleep 0.05; done; exit 1");
    crate::test_script::script(&hook, &waits);
    o.p.works(t, "b.txt", "three\n");
    o.p.finish(t).unwrap();
    o.p.wait("it is pushed", || o.p.dir.join("took").exists());
    o.p.e.finish_written_to(t);
    // The clock looked meanwhile, and would look again much later.
    let later = std::time::Instant::now() + std::time::Duration::from_secs(3600);
    lock(&o.p.e.pulls.next).insert(o.p.project, later);
    go(&o);
    o.p.wait("it left the line", || {
        let row = o.p.e.finish_row(t);
        row.is_none_or(|r| text(&r, "state") == "left")
    });
    o.p.wait("the clock looks at once", || {
        let next = lock(&o.p.e.pulls.next);
        next.get(&o.p.project).is_none_or(|at| *at < later)
    });
    std::fs::remove_file(&hook).unwrap();
    o.look();
    assert_eq!(rules(&o, t).0, HELD);
    assert_eq!(o.pulls()[0]["auto"], Value::Null);
    o.there(&["met", &n]);
    o.look();
    assert_ne!(o.p.state(t), "merged");
}

#[test]
fn a_check_that_never_ends_holds_up_the_others_for_two_hours_only() {
    let o = by_rules("pr-stuck");
    let (one, two) = (o.p.task("a.txt", "two\n"), o.p.task("b.txt", "two\n"));
    let (a, b) = (sent(&o, one).to_string(), sent(&o, two).to_string());
    o.look();
    o.there(&["push", "newer.txt", "x"]);
    for n in [&a, &b] {
        o.there(&["say", n, "mergeStateStatus", "BEHIND"]);
    }
    o.look();
    o.there(&["say", &a, "checks", "PENDING"]);
    let updates = |n: &str| told(&o, &format!("pulls/{n}/update"));
    older(&o, 3600);
    o.look();
    assert_eq!((updates(&a), updates(&b)), (1, 0));
    older(&o, CHECKS);
    // An answer that did not come is asked for again.
    let down = o.p.dir.join("down");
    std::fs::write(&down, "connection reset by peer\tupdate-branch").unwrap();
    o.look();
    assert_eq!(o.p.view(two)["still"], false);
    std::fs::remove_file(&down).unwrap();
    o.look();
    assert_eq!((updates(&a), updates(&b)), (1, 2));
    assert_eq!(o.pulls()[1]["says"]["mergeStateStatus"], "BLOCKED");
}

#[test]
fn held_while_workroom_waits_to_restart_github_is_told_all_the_same() {
    let o = by_rules("pr-restart");
    let t = o.p.task("a.txt", "two\n");
    sent(&o, t);
    o.look();
    lock(&o.p.e.pulls.looking).insert(o.p.project);
    o.p.e.pull_hold(t, WROTE);
    o.p.wait("GitHub to be told", || o.pulls()[0]["auto"].is_null());
}

#[test]
fn a_look_that_is_asked_for_while_one_goes_on_comes_after_it() {
    let o = by_rules("pr-again");
    let t = o.p.task("a.txt", "two\n");
    sent(&o, t);
    o.look();
    let next = || lock(&o.p.e.pulls.next).get(&o.p.project).copied();
    lost_answer(&o, "pullRequest(number");
    o.clock_looks();
    o.p.e.pull_look_now(o.p.project);
    o.p.wait("a look has asked GitHub", || {
        o.p.e.pulls_soon();
        o.p.dir.join("took").exists()
    });
    o.p.e.pull_look_now(o.p.project);
    let asked = next();
    // Each look asks for the checks once; where that fails, it asks again without them.
    let looks = || told(&o, "statusCheckRollup");
    let before = looks();
    go(&o);
    o.p.wait("that look is over", || {
        !lock(&o.p.e.pulls.looking).contains(&o.p.project)
    });
    // The clock may have begun that one, and even ended it, before this test looked.
    assert!(
        next() == asked || looks() > before,
        "the next one is due at once"
    );
}

#[test]
fn what_github_did_not_answer_is_said_in_plain_words() {
    let said = said_no("`/usr/bin/gh api` ended with 1: error connecting to api.github.com");
    assert_eq!(said, "GitHub did not answer");
    let said = said_no("`/usr/bin/gh pr` ended with 1: GraphQL: Auto merge is not allowed");
    assert_eq!(said, "GraphQL: Auto merge is not allowed");
    for (why, no) in [
        ("gh: merge conflict between base and head (HTTP 422)", true),
        (
            "gh: expected head sha didn\u{2019}t match current head ref. (HTTP 422)",
            false,
        ),
        ("gh: API rate limit exceeded (HTTP 403)", false),
        ("connection reset by peer", false),
        (
            "gh: There are no new commits on the base branch. (HTTP 422)",
            false,
        ),
    ] {
        assert_eq!(says_no(why), no, "{why}");
    }
}

#[test]
fn work_that_changes_a_file_a_person_merges_is_not_merged_by_github() {
    let o = by_rules("pr-files");
    let set = |hold: &str| {
        let body = json!({"online": true, "rules": true, "hold": hold});
        o.p.e.set_finish_by(o.p.project, &body)
    };
    assert_eq!(set("../up").unwrap_err().status, 400);
    assert_eq!(
        set("Makefile\n.github/\n").unwrap()["finish_hold"],
        "Makefile\n.github/"
    );
    let ask = |t: i64| {
        let task = o.p.e.row("tasks", t).unwrap();
        o.p.e
            .finish_online_ask(&task, &o.p.e.row("projects", o.p.project).unwrap())
    };
    let (held, free) = (o.p.task("Makefile", "all:\n"), o.p.task("a.txt", "two\n"));
    assert_eq!(
        (&ask(held)["goes"], &ask(held)["rules"], &ask(held)["held"]),
        (&json!("acme/widget"), &json!(false), &json!("Makefile"))
    );
    assert_eq!(
        (&ask(free)["goes"], &ask(free)["held"]),
        (&json!("acme/widget:rules"), &Value::Null)
    );
    sent(&o, held);
    let n = sent(&o, free).to_string();
    o.look();
    assert_eq!(told(&o, "pr merge"), 1);
    assert_eq!(told(&o, &format!("pr merge {n} ")), 1);
    assert_eq!(rules(&o, held).0, "");
    // One that GitHub is to merge gets such a file: it is told not to, and the button does not turn it on again.
    o.p.works(free, "Makefile", "none:\n");
    assert_eq!(ask(free)["rules"], false);
    o.finish(free);
    o.look();
    assert_eq!(rules(&o, free).0, "");
    assert!(o.pulls().iter().all(|p| p["auto"].is_null()));
    // Taken out of the work again, it is as any other.
    std::fs::remove_file(o.wt(held).join("Makefile")).unwrap();
    o.p.works(held, "b.txt", "x\n");
    assert_eq!(ask(held)["rules"], true);
    // A setting without the lines leaves them.
    let off = json!({"online": true});
    let kept = o.p.e.set_finish_by(o.p.project, &off).unwrap();
    assert_eq!(kept["finish_hold"], "Makefile\n.github/");
}

#[test]
fn a_ready_task_says_that_a_person_merges_it_and_its_agent_knew_the_files() {
    let o = by_rules("pr-files-ready");
    let e = &o.p.e;
    let set = |rules: bool, hold: &str| {
        let body = json!({"online": true, "rules": rules, "hold": hold});
        e.set_finish_by(o.p.project, &body).unwrap();
    };
    let says = |t: i64| {
        let status = e.task_status(t, 0).unwrap();
        assert_eq!(status["standing"], "ready", "{status}");
        status["person_merges"].clone()
    };
    let note = |t: i64, kind| {
        let ctx = TurnCtx {
            task_id: t,
            kind,
            ..TurnCtx::for_tests()
        };
        e.work_note_for(&ctx, true).unwrap_or_default()
    };
    let told = |t: i64| note(t, AgentKind::Claude).contains("merged by a person");
    let (held, free) = (o.p.task("Makefile", "all:\n"), o.p.task("a.txt", "two\n"));
    assert!(says(held).is_null() && !told(held));
    assert_eq!(note(held, AgentKind::Model), "");
    set(true, "Makefile\nb.txt");
    assert_eq!((says(held), says(free)), (json!("Makefile"), Value::Null));
    assert!(told(held) && told(free));
    let model = note(held, AgentKind::Model);
    assert!(model.ends_with("\n  Makefile\n  b.txt") && !model.contains("Finish"));
    o.p.works(held, "b.txt", "x\n");
    assert_eq!(says(held), "Makefile and 1 more");
    // Wherever it rests with Finish on offer: in a step that waits for the person, or after what a quick check found. Not
    // while something else is to come.
    let flow = |id: i64, flow: &str| {
        o.p.set(
            &format!("UPDATE tasks SET flow = '{flow}' WHERE id = ?1"),
            id,
        )
    };
    let at = |t: i64| {
        let status = e.task_status(t, 0).unwrap();
        let of = |key: &str| text(&status, key).to_string();
        (of("standing"), of("person_merges"))
    };
    let is = |standing: &str, files: &str| (standing.to_string(), files.to_string());
    flow(held, r#"{"waiting":"asked"}"#);
    flow(free, r#"{"waiting":"asked"}"#);
    assert_eq!(at(held), is("decide", "Makefile and 1 more"));
    assert_eq!(at(free), is("decide", ""));
    flow(held, "");
    flow(free, "");
    o.p.set("UPDATE tasks SET state = 'working' WHERE id = ?1", held);
    assert_eq!(at(held), is("working", ""));
    o.p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", held);
    // A list of tasks does not ask git for each.
    let list = e.tasks_standing(None, false).unwrap();
    assert!(list["tasks"][0].get("person_merges").is_none(), "{list}");
    // Somebody merges everything there.
    set(false, "Makefile");
    assert!(says(held).is_null() && !told(held));
    set(true, "Makefile");
    // An attempt still to be chosen from is told, as its work may be the one that is kept, and says nothing of Finish.
    e.db(|c| {
        let sql = "INSERT INTO tries (project_id, title, created_ts) VALUES (?1, 't', 1)";
        let id = db::insert(c, sql, params![o.p.project])?;
        let sql = "INSERT INTO attempts (task_id, try_id, place) VALUES (?1, ?2, 1)";
        db::exec(c, sql, params![held, id])
    })
    .unwrap();
    assert!(e.task_status(held, 0).unwrap()["person_merges"].is_null() && told(held));
    // A side question and a quick chat are told nothing.
    o.p.set("UPDATE tasks SET side_of = 1 WHERE id = ?1", free);
    assert!(!told(free));
    o.p.set(
        "UPDATE projects SET kind = 'chats' WHERE id = ?1",
        o.p.project,
    );
    assert!(!told(held));
}

#[test]
fn a_file_named_after_it_was_held_keeps_the_button_from_turning_it_on() {
    let o = by_rules("pr-files-later");
    let t = o.p.task("a.txt", "two\n");
    sent(&o, t);
    o.look();
    let row = "UPDATE pull_requests SET rules = 'held', armed = '' WHERE task_id = ?1";
    o.p.set(row, t);
    let body = json!({"online": true, "rules": true, "hold": "*.txt"});
    o.p.e.set_finish_by(o.p.project, &body).unwrap();
    let no = o.p.e.pull_rules_again(t).unwrap_err();
    assert!(
        no.text.contains("it changes a.txt, which a person merges"),
        "{}",
        no.text
    );
}

/// Work that changes `prices.csv`, which a person merges, sent online: its checks run there.
fn for_a_person(name: &str) -> (Online, i64) {
    let o = by_rules(name);
    let set = json!({"online": true, "rules": true, "hold": "prices.csv"});
    o.p.e.set_finish_by(o.p.project, &set).unwrap();
    let t = o.p.task("prices.csv", "12\n");
    let n = sent(&o, t).to_string();
    o.there(&["say", &n, "checks", "PENDING"]);
    o.look();
    (o, t)
}

/// Where it stands, and what its place says.
fn stands_as(o: &Online, t: i64) -> (&'static str, String) {
    let place = o.p.view(t);
    let said = format!("{}. {}.", text(&place, "words"), text(&place, "why"));
    (o.p.e.standing_word(t), said)
}

const THEIRS: &str = "Waits for a person to merge it online, because it changes prices.csv. ";

#[test]
fn work_a_person_merges_is_theirs_once_its_checks_have_passed_and_they_are_told_once() {
    let (o, t) = for_a_person("pr-person");
    let (at, said) = stands_as(&o, t);
    assert_eq!(at, "online");
    let who = "A person merges it online, because it changes prices.csv. ";
    assert!(said.starts_with(&format!("Waits online. {who}")), "{said}");
    assert!(o.said(t).contains(who), "{}", o.said(t));
    assert_eq!(o.p.notices("pull-"), 0);
    // The list of such files may change: what was said of it stays.
    let set = json!({"online": true, "rules": true, "hold": ""});
    o.p.e.set_finish_by(o.p.project, &set).unwrap();
    o.there(&["say", "7", "checks", "SUCCESS"]);
    o.look();
    let (at, said) = stands_as(&o, t);
    assert_eq!(at, "online_back");
    assert!(said.starts_with(THEIRS), "{said}");
    // Theirs also where a program drives the task: it can't merge it.
    let driven = format!("driver = 'name:ci', driver_ts = {}", now());
    let driven = format!("UPDATE tasks SET {driven} WHERE id = ?1");
    o.p.set(&driven, t);
    assert_eq!(o.p.e.task_status(t, 0).unwrap()["needs_you"], true);
    // They run again, and pass again: that is no news.
    o.there(&["say", "7", "checks", "PENDING"]);
    o.look();
    assert_eq!(stands_as(&o, t).0, "online");
    o.there(&["say", "7", "checks", "SUCCESS"]);
    o.look();
    let sql = "SELECT * FROM notices WHERE key LIKE 'pull-%'";
    let told = o.p.e.db(|c| db::rows(c, sql, [])).unwrap();
    assert_eq!((told.len(), &told[0]["kind"]), (1, &json!("ready")));
    let url = "https://github.com/acme/widget/pull/7";
    assert!(text(&told[0], "body").ends_with(url), "{told:?}");
    assert_eq!(o.said(t).matches(THEIRS).count(), 1);
    // Nobody had GitHub merge it.
    assert!(!asked(&o).iter().any(|l| l.contains("pr merge")));
    // Merged by way of GitHub's own line: there it waits for nobody here.
    o.there(&["say", "7", "isInMergeQueue", "yes"]);
    o.look();
    assert_eq!(stands_as(&o, t).0, "online");
    o.there(&["merge", "7", "squash"]);
    o.look();
    assert_eq!(o.p.state(t), "merged");
}

#[test]
fn one_look_that_fails_does_not_tell_them_again_and_a_day_without_an_answer_does() {
    let (o, t) = for_a_person("pr-person-down");
    o.there(&["say", "7", "checks", "SUCCESS"]);
    o.look();
    assert_eq!(o.p.notices("pull-"), 1);
    std::fs::write(o.p.dir.join("down"), "gh: no route").unwrap();
    o.look();
    assert!(int(&o.row(t), "unread") > 0);
    let (at, said) = stands_as(&o, t);
    assert!(at == "online_back" && said.starts_with(THEIRS), "{said}");
    assert_eq!(o.p.notices("pull-"), 1);
    assert_eq!(o.said(t).matches(THEIRS).count(), 1);
    let sql = "UPDATE pull_requests SET unread = unread - 90000 WHERE task_id = ?1";
    o.p.set(sql, t);
    o.look();
    o.look();
    let sql = "SELECT * FROM notices WHERE key LIKE 'pull-%' ORDER BY id";
    let told = o.p.e.db(|c| db::rows(c, sql, [])).unwrap();
    assert_eq!((told.len(), &told[1]["kind"]), (2, &json!("failed")));
    assert!(
        text(&told[1], "title").contains("Not known how"),
        "{told:?}"
    );
}

#[test]
fn what_tells_them_to_merge_it_online_does_not_say_to_finish_it() {
    let (o, t) = for_a_person("pr-person-bell");
    let parsed =
        r#"{"steps": [{"id": "done", "name": "Finished", "category": "done", "final": true}]}"#;
    let sql = "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('v1', 'mine', '', ?1, 1)";
    o.p.e.db(|c| db::exec(c, sql, params![parsed])).unwrap();
    let sql =
        "UPDATE tasks SET workflow = 'mine', workflow_sha = 'v1', step = 'done' WHERE id = ?1";
    o.p.set(sql, t);
    o.there(&["say", "7", "checks", "SUCCESS"]);
    o.look();
    let task = o.p.e.row("tasks", t).unwrap();
    assert!(matches!(o.p.e.finish_left(&task), Some((_, true))));
    let now = || {
        let all = o.p.e.notices_view(None).unwrap();
        let all = all["notices"].as_array().unwrap().clone();
        let of = |n: &&Value| text(n, "key").starts_with("pull-");
        let n = all.iter().find(of).unwrap();
        (n["kind"].clone(), n["now"].clone())
    };
    assert_eq!(now(), (json!("ready"), Value::Null));
    o.there(&["merge", "7", "squash"]);
    o.look();
    assert_eq!(now().1, "merged");
}

#[test]
fn more_work_is_not_theirs_on_the_checks_of_the_commit_before_it() {
    let (o, t) = for_a_person("pr-person-more");
    o.there(&["say", "7", "checks", "SUCCESS"]);
    o.look();
    assert_eq!(
        (stands_as(&o, t).0, o.p.notices("pull-")),
        ("online_back", 1)
    );
    let before = text(&o.row(t), "sent").to_string();
    o.there(&["say", "7", "checks", "PENDING"]);
    o.p.works(t, "prices.csv", "13\n");
    o.finish(t);
    // GitHub still shows the earlier commit, and that its checks passed.
    let late = Pull {
        number: 7,
        head: before,
        passed: true,
        ..Pull::default()
    };
    o.p.e.pull_known(&o.row(t), &late);
    assert_eq!((stands_as(&o, t).0, o.p.notices("pull-")), ("online", 1));
    // With somebody's own commit on top it stays another one: a while later its checks count.
    let mut row = o.row(t);
    row["since"] = json!(now() - A_WHILE);
    assert_eq!(way_of(&row, &late), PERSON);
    o.there(&["say", "7", "checks", "SUCCESS"]);
    o.look();
    assert_eq!(
        (stands_as(&o, t).0, o.p.notices("pull-")),
        ("online_back", 2)
    );
}

#[test]
fn while_it_waits_it_says_what_is_so_there() {
    // The sign-in may not see its checks, and GitHub says that something is missing.
    let (o, t) = for_a_person("pr-person-unseen");
    let down = o.p.dir.join("down");
    std::fs::write(&down, "HTTP 403\tstatusCheckRollup").unwrap();
    o.look();
    let (at, said) = stands_as(&o, t);
    assert_eq!(at, "online");
    assert!(said.contains("because it changes prices.csv. Workroom can't see"));
    assert!(!said.contains("checks run"), "{said}");
    std::fs::remove_file(&down).unwrap();
    // Somebody has GitHub merge it there.
    let mut pulls = json!(o.pulls());
    pulls[0]["auto"] = json!("squash");
    std::fs::write(o.p.dir.join("pulls.json"), pulls.to_string()).unwrap();
    o.there(&["say", "7", "checks", "SUCCESS"]);
    o.look();
    let (at, said) = stands_as(&o, t);
    assert_eq!((at, o.p.notices("pull-")), ("online", 0));
    assert!(said.contains("GitHub merges it by itself"), "{said}");
    assert!(!said.contains("A person merges"), "{said}");
}

#[test]
fn with_no_checks_it_is_theirs_after_a_moment_in_which_they_could_show() {
    let (o, t) = for_a_person("pr-person-none");
    let kept = o.p.dir.join("pulls.json");
    let none = std::fs::read_to_string(&kept).unwrap();
    std::fs::write(&kept, none.replace(", \"checks\": \"PENDING\"", "")).unwrap();
    o.look();
    assert_eq!(stands_as(&o, t).0, "online");
    older(&o, A_WHILE);
    o.look();
    let (at, said) = stands_as(&o, t);
    assert_eq!(at, "online_back");
    assert!(said.contains("or none has shown so far"), "{said}");
}

#[test]
fn a_check_that_fails_comes_before_the_person_who_merges() {
    let (o, t) = for_a_person("pr-person-fails");
    o.there(&["say", "7", "checks", "FAILURE"]);
    let ran = |jobs: Value| o.there(&["ran", "7", &jobs.to_string()]);
    let links = json!(["links", "failure", "broken"]);
    // Another one still runs: nothing is known to have ended.
    ran(json!([links, ["spelling", "", ""]]));
    o.look();
    assert_eq!((stands_as(&o, t).0, rules(&o, t).1), ("online", "".into()));
    ran(json!([links]));
    o.look();
    assert_eq!(rules(&o, t).1, pull_stands::GOES_BACK);
    assert_eq!(o.p.notices("pull-"), 0);
}

#[test]
fn what_an_earlier_workroom_sent_gets_the_words_and_what_goes_on_is_a_task_again() {
    let (o, t) = for_a_person("pr-person-old");
    let before = "UPDATE pull_requests SET person_merges = NULL WHERE task_id = ?1";
    o.p.set(before, t);
    assert!(stands_as(&o, t).1.contains("Somebody merges it there"));
    o.there(&["say", "7", "checks", "SUCCESS"]);
    o.look();
    let (at, said) = stands_as(&o, t);
    assert!(at == "online_back" && said.starts_with(THEIRS), "{said}");
    o.p.set("UPDATE tasks SET head_sha = 'newer' WHERE id = ?1", t);
    let (at, said) = stands_as(&o, t);
    assert!(!at.starts_with("online"), "{at}");
    assert!(said.starts_with("An earlier part of it is online"));
}

#[test]
fn what_github_or_somebody_merges_asks_nothing_of_the_person() {
    // GitHub does, in the same project.
    let (o, _) = for_a_person("pr-person-others");
    let free = o.p.task("a.txt", "two\n");
    o.finish(free);
    o.there(&["say", "8", "mergeStateStatus", "BLOCKED"]);
    o.there(&["say", "8", "checks", "SUCCESS"]);
    o.look();
    let (at, said) = stands_as(&o, free);
    assert_eq!((at, rules(&o, free).0.as_str()), ("online", ON));
    assert!(said.contains("GitHub merges it once its rules are met"));
    // Somebody merges everything.
    let o = Online::on("pr-person-all");
    let t = o.p.task("prices.csv", "12\n");
    o.finish(t);
    o.there(&["say", "7", "checks", "SUCCESS"]);
    older(&o, A_WHILE);
    o.look();
    let (at, said) = stands_as(&o, t);
    assert_eq!((at, o.p.notices("pull-")), ("online", 0));
    assert!(said.contains("Somebody merges it there"), "{said}");
    assert!(o.said(t).contains("Somebody merges it there. The project"));
}

#[test]
fn joining_again_waits_for_an_answer_and_goes_by_the_setting_of_now() {
    let out = |name: &str| {
        let o = by_rules(name);
        let t = o.p.task("a.txt", "two\n");
        let n = sent(&o, t).to_string();
        o.look();
        o.there(&["out", &n, "failed_checks"]);
        older(&o, A_WHILE);
        (o, t)
    };
    // GitHub cannot be reached in that moment: it is asked again with the next look.
    let (o, t) = out("pr-out-down");
    let down = o.p.dir.join("down");
    std::fs::write(&down, "HTTP 502\tpr merge\n").unwrap();
    o.look();
    assert_eq!(rules(&o, t), (ON.into(), String::new()));
    std::fs::remove_file(down).unwrap();
    o.look();
    let row = o.row(t);
    assert_eq!((&row["armed"], int(&row, "again")), (&row["sent"], 1));
    assert_eq!(o.pulls()[0]["auto"], "squash");
    // The person has somebody merge such work since.
    let (o, t) = out("pr-out-hold");
    let set = json!({"online": true, "rules": true, "hold": "*.txt"});
    o.p.e.set_finish_by(o.p.project, &set).unwrap();
    o.look();
    o.look();
    assert_eq!((rules(&o, t).0.as_str(), told(&o, "pr merge")), (OFF, 1));
    let why = text(&o.p.view(t), "why").to_string();
    assert!(why.contains("checks failed while it waited"), "{why}");
    // Taken out for another reason than checks, it is the person's.
    let (o, t) = out("pr-out-else");
    o.there(&[
        "out",
        &int(&o.row(t), "number").to_string(),
        "queue_cleared",
    ]);
    o.look();
    o.look();
    assert_eq!((rules(&o, t).0.as_str(), told(&o, "pr merge")), (OFF, 1));
}

#[test]
fn out_of_the_line_and_still_open_at_one_look_nothing_is_said_before_the_next() {
    let o = by_rules("pr-out-merged");
    let t = o.p.task("a.txt", "two\n");
    let n = sent(&o, t).to_string();
    o.look();
    older(&o, A_WHILE);
    o.there(&["say", &n, "isInMergeQueue", "yes"]);
    o.look();
    assert_eq!(rules(&o, t), (ON.into(), "queued".into()));
    let before = o.said(t);
    // GitHub takes it out, and gives no reason: a moment later it merges it.
    o.there(&["off", &n, ""]);
    o.there(&["say", &n, "isInMergeQueue", "no"]);
    o.look();
    assert_eq!(rules(&o, t), (ON.into(), String::new()));
    assert_eq!(o.p.e.standing_word(t), "online");
    assert_eq!((o.said(t), o.p.notices("pull-")), (before, 0));
    o.there(&["merge", &n, "squash"]);
    o.p.wait("it to come in", || {
        o.look();
        o.p.state(t) == "merged"
    });
    assert_eq!(o.p.notices("pull-"), 0);
    assert!(!o.said(t).contains("does not merge it by itself"));
}
