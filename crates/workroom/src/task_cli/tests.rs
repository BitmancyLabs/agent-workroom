use super::*;

fn given(args: &[&str]) -> Given {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    Given::read(&args, &["--message", "--request"], &["--allow", "--deny"]).unwrap_or_default()
}

fn why<T>(r: Result<T, Fault>) -> String {
    match r {
        Ok(_) => String::new(),
        Err(Fault::Wrong(why)) => format!("wrong: {why}"),
        Err(Fault::Failed(why)) => format!("failed: {why}"),
        Err(Fault::TimeIsUp(why)) => format!("time is up: {why}"),
    }
}

#[test]
fn a_project_is_found_by_name_id_or_folder_and_else_by_where_the_command_runs() {
    let projects = [
        json!({"id": 1, "name": "site", "path": "/srv/site"}),
        json!({"id": 2, "name": "docs", "path": "/srv/site/docs"}),
        json!({"id": 3, "name": "twice", "path": "/srv/a"}),
        json!({"id": 4, "name": "twice", "path": "/srv/b"}),
        json!({"id": 5, "name": "1", "path": "/srv/c"}),
    ];
    let find = |named: Option<&str>, here: &str| {
        project_of(&projects, named, Path::new(here)).map(|p| p["id"].as_i64().unwrap())
    };
    assert_eq!(find(None, "/srv/site/src"), Ok(1));
    assert_eq!(find(None, "/srv/site/docs/en"), Ok(2), "the nearest one");
    assert!(find(None, "/srv/site-old")
        .unwrap_err()
        .contains("--project"));
    assert_eq!(find(Some("docs"), "/"), Ok(2));
    assert_eq!(find(Some("2"), "/"), Ok(2));
    assert_eq!(find(Some("1"), "/"), Ok(5), "a name comes before a number");
    assert!(find(Some("twice"), "/")
        .unwrap_err()
        .contains("more than one"));
    assert!(find(Some("nope"), "/").unwrap_err().contains("site, docs"));
}

#[test]
fn an_agent_is_a_program_an_account_or_a_named_agent_and_never_a_guess() {
    let project = json!({"kinds": [{"word": "claude", "name": "Claude Code"}, {"word": "work", "name": "Work login"}]});
    let named = [json!({"id": "reviewer", "name": "The reviewer"})];
    let find = |want: &str| agent_of(&project, &named, want);
    assert_eq!(find("claude"), Ok(("kind", "claude".into())));
    assert_eq!(find("claude code"), Ok(("kind", "claude".into())));
    assert_eq!(find("work"), Ok(("kind", "work".into())));
    assert_eq!(find("The reviewer"), Ok(("agent", "reviewer".into())));
    assert!(find("codex")
        .unwrap_err()
        .contains("claude, work, reviewer"));
}

#[test]
fn a_task_is_titled_by_its_first_line() {
    assert_eq!(
        title_of("\n# Fix the login\n\nIt is broken."),
        "Fix the login"
    );
    let long = title_of(&"word ".repeat(40));
    assert!(long.chars().count() <= 80 && long.ends_with('…'), "{long}");
    assert_eq!(title_of("###\n"), "Task");
}

#[test]
fn a_workflow_is_found_by_id_or_name_and_never_a_guess() {
    let listed = [
        json!({"id": "ship", "name": "Ship it"}),
        json!({"id": "a", "name": "Twice"}),
        json!({"id": "b", "name": "twice"}),
    ];
    let got = |want: &str| workflow_of(&listed, want);
    assert_eq!(got("ship"), Ok("ship".to_string()));
    assert_eq!(got("ship IT"), Ok("ship".to_string()));
    assert!(got("twice").unwrap_err().contains("name its id"));
    assert!(got("nope").unwrap_err().ends_with("ship, a, b"));
}

#[test]
fn an_answer_fits_what_is_asked() {
    let ask = json!({"id": 5, "waiting": [{"kind": "permission", "request": 9}]});
    let q = |n: usize| {
        let all: Vec<Value> = (0..n)
            .map(|i| json!({"question": format!("q{i}")}))
            .collect();
        json!({"id": 5, "waiting": [{"kind": "question", "request": 9, "questions": all}]})
    };
    let got = |status: &Value, args: &[&str]| {
        answer_for(status, &given(args)).map(|(one, body)| (one["request"].clone(), body))
    };

    let (n, body) = got(&ask, &["5", "--allow"]).ok().unwrap();
    assert_eq!((n, &body), (json!(9), &json!({"decision": "allow"})));
    let (_, body) = got(&ask, &["5", "--deny", "--message", "not that"])
        .ok()
        .unwrap();
    assert_eq!(body, json!({"decision": "deny", "message": "not that"}));
    let (_, body) = got(&q(2), &["5", "Blue", "Yes"]).ok().unwrap();
    assert_eq!(body["answers"], json!({"q0": "Blue", "q1": "Yes"}));

    for (status, args) in [
        (&ask, &["5"][..]),
        (&ask, &["5", "yes"][..]),
        (&ask, &["5", "--allow", "--deny"][..]),
        (&ask, &["5", "--allow", "--message", "x"][..]),
        (&q(1), &["5", "--allow"][..]),
        (&q(1), &["5", "Dark", "blue"][..]),
    ] {
        assert!(why(got(status, args)).starts_with("wrong: "), "{args:?}");
    }
}

#[test]
fn an_answer_never_goes_to_a_request_that_was_not_meant() {
    let status = |waiting: Value| json!({"id": 5, "page": "PAGE", "waiting": waiting});
    let two = status(
        json!([{"kind": "permission", "request": 9}, {"kind": "permission", "request": 10}]),
    );
    let got = |s: &Value, args: &[&str]| {
        answer_for(s, &given(args)).map(|(one, body)| (one["request"].clone(), body))
    };
    let said = why(got(&two, &["5", "--allow"]));
    assert!(said.contains("--request (9, 10)"), "{said}");
    assert_eq!(
        got(&two, &["5", "--allow", "--request", "10"])
            .ok()
            .unwrap()
            .0,
        10
    );
    // The request the caller saw was answered meanwhile: the one that came after it is not allowed in its place.
    let next = status(json!([{"kind": "permission", "request": 11}]));
    assert!(why(got(&next, &["5", "--allow", "--request", "9"])).starts_with("failed: "));
    assert!(why(got(&status(json!([])), &["5", "--allow"])).contains("asks nothing"));
    let folder = status(json!([{"kind": "folder", "share": 1}]));
    assert!(why(got(&folder, &["5", "--allow"])).contains("PAGE"));
}

#[test]
fn finish_names_the_check_before_anyway_only_where_the_check_did_not_pass() {
    assert_eq!(
        not_ready(5, &json!({"standing": "check_failed"})),
        "not finished: task 5 is not ready (its check did not pass). See `workroom task show 5`. \
         If the work is not at fault, `workroom task check 5` runs the check again, and only what it then finds counts. \
         --anyway brings the work in although its check did not pass"
    );
    assert_eq!(
        not_ready(5, &json!({"standing": "check_unsure"})),
        "not finished: task 5 is not ready (its check is not known to have passed: look at it). See `workroom task show 5`. \
         If the work is not at fault, `workroom task check 5` runs the check again, and only what it then finds counts. \
         --anyway brings the work in although its check is not known to have passed"
    );
    assert_eq!(
        not_ready(5, &json!({"standing": "failed"})),
        "not finished: task 5 is not ready (its last turn failed). See `workroom task show 5`. \
         --anyway finishes it as it is"
    );
}

#[test]
fn finish_says_what_takes_on_a_task_that_waits_online_and_never_names_anyway() {
    let first = "Take it on: workroom task update 5, then workroom task finish 5. ";
    for (kind, said) in [
        ("check", "a check failed there: finished again as it is, the same check would stand. Take it on: workroom task update 5 once newer work is in the project, then workroom task finish 5; or run the check again online. "),
        ("clash", &format!("it clashes with newer work there. {first}")),
        ("behind", &format!("newer work went in there before it. {first}")),
        ("added", &format!("somebody added to it there, which is not in the task yet. {first}")),
        ("review", "somebody asked for changes there. Take it on: read online what was asked, then workroom task send 5 TEXT. "),
        ("person", "a person merges it there, because of a file it changes. "),
    ] {
        let place = json!({"kind": kind, "url": "https://x/7"});
        let got = not_ready(5, &json!({"id": 5, "standing": "online_back", "finish_line": place}));
        assert_eq!(got, format!("not finished: task 5 is online, and {said}Its pull request: https://x/7"));
    }
    assert_eq!(
        not_ready(5, &json!({"id": 5, "standing": "online_back", "finish_line": {"kind": "merged"}})),
        "not finished: task 5 is not ready (online in a pull request that does not go on without you). See `workroom task show 5`."
    );
}

#[test]
fn every_command_is_in_the_usage_once() {
    let said = usage();
    for c in COMMANDS {
        assert_eq!(
            said.matches(&format!("workroom task {} ", c.name)).count(),
            1
        );
    }
}
