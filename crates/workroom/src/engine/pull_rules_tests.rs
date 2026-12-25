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
    o.p.e.pull_hold(t);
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
    o.p.e.pull_rules_again(t).unwrap();
    o.p.wait("GitHub to be told again", || {
        o.pulls()[0]["auto"] == "squash"
    });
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
    o.p.e.pull_hold(t);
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
    o.p.e.pull_hold(t);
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
    assert_eq!(rules(&o, t), (OFF.into(), OFF_WAY.into()));
    let why = text(&o.p.view(t), "why").to_string();
    assert!(why.contains("somebody added to it online"), "{why}");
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
    o.there(&["say", &a, "mergeStateStatus", "BEHIND"]);
    std::fs::write(o.p.dir.join("down"), "merge conflict\tupdate-branch").unwrap();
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
