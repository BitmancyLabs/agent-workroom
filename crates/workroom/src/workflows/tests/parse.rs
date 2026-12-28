//! What the reader accepts, fills in, warns about and refuses.

use super::*;

#[test]
fn what_is_written_after_an_action_that_ends_its_list_is_said() {
    let text = PLAIN.replace(
        "    category: active\n",
        "    category: active\n    on:\n      enter: [start_agent, wait_for_person]\n      turn_end: [use_outcome]\n    outcomes:\n      ok: done\n",
    );
    let p = parse("plain", &text).unwrap();
    assert!(
        p.warnings
            .iter()
            .any(|w| w.step == "doing" && w.text.contains("end their list")),
        "{:?}",
        p.warnings
    );
    let fine = text.replace("[start_agent, wait_for_person]", "[start_agent]");
    assert!(parse("plain", &fine).unwrap().warnings.is_empty());
}

#[test]
fn a_step_that_waits_for_the_check_says_which_result_it_has_no_way_for() {
    let with = |list: &str, outcomes: &str| {
        let text = PLAIN.replace(
            "    category: active\n",
            &format!("    category: active\n    show: [check]\n    on:\n      enter: [{list}]\n    outcomes:\n{outcomes}"),
        );
        parse("plain", &text).unwrap()
    };
    let p = with("run_check", "      ok: done\n      failed: todo\n");
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    let step = p.workflow.steps.iter().find(|s| s.id == "doing").unwrap();
    assert!(step.runs_check());
    let json = p.workflow.json();
    let step = &json["steps"].as_array().unwrap()[1];
    assert_eq!(step["on"]["enter"], json!(["run_check"]));
    assert_eq!(
        (&step["next_move"], &step["show"]),
        (&json!("workroom"), &json!(["check"]))
    );
    let said = with("run_check", "      ok: done\n").warnings;
    assert!(
        said.iter()
            .any(|w| w.step == "doing" && w.text.contains("where failed leads")),
        "{said:?}"
    );
    let after = with(
        "run_check, use_outcome",
        "      ok: done\n      failed: todo\n",
    )
    .warnings;
    assert!(
        after.iter().any(|w| w.text.contains("end their list")),
        "{after:?}"
    );
}

#[test]
fn the_check_runs_beside_an_agent_that_only_reads_and_whose_word_is_followed() {
    let with = |lines: &str, enter: &str, outcomes: &str| {
        let text = PLAIN.replace(
            "    category: active\n",
            &format!("    category: active\n{lines}    beside: [run_check]\n    on:\n      enter: [{enter}]\n      turn_end: [use_outcome]\n    outcomes:\n{outcomes}"),
        );
        parse("plain", &text).map_err(|said| super::super::first(&said))
    };
    let reads = "    access: read\n";
    let fine = with(
        reads,
        "start_agent",
        "      approve: done\n      failed: todo\n",
    )
    .unwrap();
    assert!(fine.warnings.is_empty(), "{:?}", fine.warnings);
    assert!(fine.workflow.step("doing").unwrap().runs_check());
    assert_eq!(
        fine.workflow.json()["steps"][1]["beside"],
        json!(["run_check"])
    );
    assert!(fine.workflow.json()["steps"][0]["beside"].is_null());
    let silent = with(reads, "start_agent", "      approve: done\n").unwrap();
    assert!(
        silent
            .warnings
            .iter()
            .any(|w| w.step == "doing" && w.text.contains("where failed leads")),
        "{:?}",
        silent.warnings
    );
    for (lines, enter, outcomes, said) in [
        ("", "start_agent", "      approve: done\n", "only reads"),
        (
            reads,
            "wait_for_person",
            "      approve: done\n",
            "starts its agent",
        ),
        (
            reads,
            "start_agent, run_check",
            "      approve: done\n",
            "keep one of the two",
        ),
        (
            reads,
            "start_agent",
            "      approve: done\n      ok: done\n",
            "leave out the outcome ok",
        ),
        (
            reads,
            "start_agent",
            "      failed: todo\n",
            "no outcome the agent can report",
        ),
    ] {
        let why = with(lines, enter, outcomes).unwrap_err();
        assert!(why.contains(said), "{why}");
    }
    // A command after the turn would put its own word in the place of the agent's.
    let after = "start_agent]\n      turn_end: [{run_command: {run: [make]}}, use_outcome]\n      comment: [start_agent";
    let text = PLAIN.replace(
        "    category: active\n",
        &format!("    category: active\n{reads}    beside: [run_check]\n    on:\n      enter: [{after}]\n    outcomes:\n      approve: done\n"),
    );
    let why = super::super::first(&parse("plain", &text).unwrap_err());
    assert!(why.contains("speak in the agent's place"), "{why}");
}

#[test]
fn a_step_waits_for_the_quick_check_by_its_own_name_and_its_own_words() {
    let step = |lines: &str, enter: &str, outcomes: &str| {
        let text = PLAIN.replace(
            "    category: active\n",
            &format!("    category: active\n{lines}    on:\n      enter: [{enter}]\n      turn_end: [use_outcome]\n    outcomes:\n{outcomes}"),
        );
        parse("plain", &text).map_err(|said| super::super::first(&said))
    };
    let alone = |outcomes: &str| step("", "run_quick_check", outcomes).unwrap();
    let fine = alone("      nothing-found: done\n      found: todo\n");
    assert!(fine.warnings.is_empty(), "{:?}", fine.warnings);
    let doing = fine.workflow.step("doing").unwrap();
    // It is the quick check's step and never the full one's.
    assert!(doing.runs_quick_check() && !doing.runs_check());
    assert_eq!(doing.next_move(), "workroom");
    assert_eq!(
        fine.workflow.json()["steps"][1]["on"]["enter"],
        json!(["run_quick_check"])
    );
    // The full check's words say nothing here.
    let silent = alone("      ok: done\n      failed: todo\n").warnings;
    assert!(
        silent
            .iter()
            .any(|w| w.text.contains("nothing-found") && w.text.contains("found lead")),
        "{silent:?}"
    );

    let beside = "    access: read\n    beside: [run_quick_check]\n";
    let stops = format!("{beside}    stop_rest_on: [found, changes]\n");
    let ways = "      approve: done\n      changes: todo\n      found: todo\n";
    let fine = step(&stops, "start_agent", ways).unwrap();
    assert!(fine.warnings.is_empty(), "{:?}", fine.warnings);
    let doing = fine.workflow.step("doing").unwrap();
    assert!(doing.runs_quick_check() && !doing.runs_check());
    for (lines, enter, outcomes, said) in [
        (
            beside,
            "start_agent",
            "      approve: done\n      nothing-found: done\n",
            "leave out the outcome nothing-found",
        ),
        (
            beside,
            "start_agent",
            "      found: todo\n",
            "no outcome the agent can report",
        ),
        (
            beside,
            "start_agent, run_quick_check",
            ways,
            "keep one of the two",
        ),
        (
            beside,
            "start_agent, run_check",
            ways,
            "give one of the two a step of its own",
        ),
        (
            "    access: read\n    beside: [run_check, run_quick_check]\n",
            "start_agent",
            ways,
            "beside names both checks",
        ),
    ] {
        let why = step(lines, enter, outcomes).unwrap_err();
        assert!(why.contains(said), "{why}");
    }
}

#[test]
fn only_outcomes_of_a_step_where_two_things_run_at_once_may_stop_the_rest() {
    let with = |lines: &str| {
        let text = PLAIN.replace(
            "    category: active\n",
            &format!("    category: active\n    access: read\n{lines}    on:\n      enter: [start_agent]\n      turn_end: [use_outcome]\n    outcomes:\n      approve: done\n      changes: todo\n      failed: todo\n"),
        );
        parse("plain", &text).map_err(|said| super::super::first(&said))
    };
    let beside = "    beside: [run_check]\n";
    let plain = with(beside).unwrap();
    assert!(plain.workflow.json()["steps"][1]["stop_rest_on"].is_null());
    let fine = with(&format!("{beside}    stop_rest_on: [failed, changes]\n")).unwrap();
    assert!(fine.warnings.is_empty(), "{:?}", fine.warnings);
    assert_eq!(
        fine.workflow.json()["steps"][1]["stop_rest_on"],
        json!(["failed", "changes"])
    );
    for (lines, said) in [
        ("    stop_rest_on: [failed]\n".to_string(), "needs beside"),
        (
            format!("{beside}    stop_rest_on: [not-run]\n"),
            "names \"not-run\", which is no outcome of the step",
        ),
        (
            format!("{beside}    stop_rest_on: [failed, failed]\n"),
            "names \"failed\" twice",
        ),
        (
            format!("{beside}    stop_rest_on: failed\n"),
            "must be a list",
        ),
    ] {
        let why = with(&lines).unwrap_err();
        assert!(why.contains(said), "{why}");
    }
}

#[test]
fn a_schedule_may_name_the_step_its_items_are_made_in() {
    let head = "schema: 1\nid: daily\nname: Daily\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n  \
                - id: work\n    name: Working\n    category: active\n  - id: check\n    name: Checking\n    category: active\n    \
                manual: false\n  - id: done\n    name: Done\n    category: done\n";
    let with = |step: &str| {
        format!("{head}schedules:\n  - id: s\n    cron: \"0 9 * * *\"\n    title: T\n    project: p\n    step: {step}\n")
    };
    let w = parse("daily", &with("work")).unwrap().workflow;
    assert_eq!(w.schedules[0].step, "work");
    assert_eq!(w.json()["schedules"][0]["step"], "work");
    let plain = parse("daily", &with("todo").replace("    step: todo\n", ""))
        .unwrap()
        .workflow;
    assert!(plain.schedules[0].step.is_empty() && plain.json()["schedules"][0]["step"].is_null());
    for (step, said) in [
        ("nowhere", "names the step \"nowhere\", which is not there"),
        (
            "check",
            "only the workflow's own moves lead to (manual: false)",
        ),
        ("done", "a step that ends the work"),
        ("Not A Word", "must be"),
    ] {
        let got = refusal("daily", &with(step));
        assert!(got.contains(said), "{step}: {got}");
    }
}

#[test]
fn schedules_read_with_nothing_of_the_machine_in_them() {
    let head = "schema: 1\nid: daily\nname: Daily\nstart: todo\nsteps:\n  - id: todo\n    name: To do\n    category: backlog\n";
    let text = format!(
        "{head}schedules:\n  - id: morning\n    cron: \"0 9 * * 1-5\"\n    tz: Europe/Berlin\n    title: Morning look\n    \
         prompt: Read the inbox.\n    project: letters\n    agent: builder\n    overlap: allow\n  - id: hourly\n    \
         cron: \"0 * * * *\"\n    title: Hourly\n    project: letters\n"
    );
    let w = parse("daily", &text).unwrap().workflow;
    assert_eq!(w.schedules.len(), 2);
    let (a, b) = (&w.schedules[0], &w.schedules[1]);
    assert_eq!(
        (
            a.id.as_str(),
            a.cron.as_str(),
            a.tz.as_str(),
            a.title.as_str(),
            a.prompt.as_str(),
            a.project.as_str(),
            a.agent.as_str(),
            a.overlap.as_str()
        ),
        (
            "morning",
            "0 9 * * 1-5",
            "Europe/Berlin",
            "Morning look",
            "Read the inbox.",
            "letters",
            "builder",
            "allow"
        )
    );
    assert_eq!(
        (
            b.tz.as_str(),
            b.prompt.as_str(),
            b.agent.as_str(),
            b.overlap.as_str()
        ),
        ("", "", "", "skip")
    );
    assert_eq!(w.json()["schedules"][1]["tz"], "UTC");
    // A workflow with none reads as it did before there were schedules: the same parsed form.
    let plain = parse("daily", head).unwrap().workflow;
    assert!(plain.schedules.is_empty() && plain.json().get("schedules").is_none());
    // One schedule with a key set to something else, or taken out (`-`), and whatever follows it.
    let one = |key: &str, value: &str, after: &str| {
        let lines: String = [
            ("id", "s"),
            ("cron", "\"0 9 * * *\""),
            ("title", "T"),
            ("project", "p"),
            (key, value),
        ]
        .iter()
        .enumerate()
        .filter(|(i, (k, v))| (*i == 4 || *k != key) && !k.is_empty() && *v != "-")
        .map(|(_, (k, v))| format!("    {k}: {v}\n"))
        .collect();
        refusal("daily", &format!("{head}schedules:\n  -\n{lines}{after}"))
    };
    assert_eq!(one("", "", ""), "(it was read)");
    for (key, value, after, said) in [
        ("project", "/srv/work/letter", "", "never a folder"),
        ("project", "../letter", "", "never a folder"),
        ("cron", "\"61 * * * *\"", "", "cron: minute"),
        ("cron", "\"@daily\"", "", "five fields"),
        ("tz", "/etc/passwd", "", "is not a time zone's name"),
        ("overlap", "queue", "", "overlap is skip or allow"),
        ("agent", "Not A Word", "", "agent \"Not A Word\" must be"),
        ("home", "/srv", "", "\"home\" is not a key a schedule has"),
        ("command", "[\"rm\"]", "", "is not a key a schedule has"),
        (
            "",
            "",
            "  - id: s\n    cron: \"0 9 * * *\"\n    title: T\n    project: p\n",
            "the schedule id \"s\" is there twice",
        ),
        ("cron", "-", "", "a schedule needs a cron line"),
        ("title", "-", "", "a schedule needs a title"),
        ("project", "-", "", "a schedule needs a project"),
        ("id", "-", "", "a schedule needs an id"),
    ] {
        let got = one(key, value, after);
        assert!(got.contains(said), "{key}: {value}: {got}");
    }
    let many: String = (0..=MAX_SCHEDULES)
        .map(|i| format!("  - id: s{i}\n    cron: \"0 9 * * *\"\n    title: T\n    project: p\n"))
        .collect();
    let got = refusal("daily", &format!("{head}schedules:\n{many}"));
    assert!(
        got.contains("more than 20 schedules") || got.contains("too long a list"),
        "{got}"
    );
    assert!(
        refusal("daily", &format!("{head}schedules: daily\n")).contains("schedules must be a list")
    );
}

#[test]
fn a_plain_board_reads_with_what_it_leaves_out_filled_in() {
    let p = parse("plain", PLAIN).unwrap();
    assert_eq!(p.warnings, []);
    let w = p.workflow;
    assert_eq!((w.id.as_str(), w.start.as_str()), ("plain", "todo"));
    assert_eq!(w.steps.len(), 3);
    assert!(w.steps.iter().all(|s| s.manual
        && s.max_visits == DEFAULT_MAX_VISITS
        && s.ask_again == DEFAULT_ASK_AGAIN));
    assert_eq!(w.edges(), []);
    assert!(w.step("done").unwrap().is_final() && !w.step("doing").unwrap().is_final());
    assert_eq!(w.steps[1].line, 9);
}

#[test]
fn a_step_says_what_its_agent_may_do_with_the_work() {
    let p = parse("plain", PLAIN).unwrap();
    assert!(
        p.workflow.steps.iter().all(|s| s.access == "write"),
        "a step that does not say changes the work, as before"
    );
    let text = PLAIN.replacen(
        "    category: active\n",
        "    category: active\n    access: read\n",
        1,
    );
    assert_ne!(text, PLAIN);
    let p = parse("plain", &text).unwrap();
    assert_eq!(p.warnings, []);
    assert_eq!(p.workflow.step("doing").unwrap().access, ACCESS_READ);
    let json = p.workflow.json();
    assert_eq!(json["steps"][1]["access"], "read");
    assert_eq!(json["steps"][0]["access"], "write");
}

#[test]
fn a_step_that_tries_things_is_stored_so_that_an_older_workroom_keeps_nothing_of_it() {
    let text = PLAIN.replacen(
        "    category: active\n",
        "    category: active\n    access: try\n",
        1,
    );
    assert_ne!(text, PLAIN);
    let workflow = parse("plain", &text).unwrap().workflow;
    assert_eq!(workflow.step("doing").unwrap().access, ACCESS_TRY);
    // Stored: such a Workroom asks whether a step's access is `read`, and takes any other word for `write`.
    let stored = &workflow.json()["steps"][1];
    assert_eq!(stored["access"], ACCESS_READ);
    assert_eq!(stored["tries"], true);
    // The page is told the file's own word.
    let shown = &workflow.shown()["steps"][1];
    assert_eq!(shown["access"], ACCESS_TRY);
    assert!(shown.get("tries").is_none());
    // Of any other step neither says more than before.
    let plain = parse("plain", PLAIN).unwrap().workflow;
    assert_eq!(plain.json(), plain.shown());
    assert!(!plain.json().to_string().contains("tries"));
}

#[test]
fn the_words_an_older_workroom_knows_refuse_a_step_that_tries_things() {
    let was = super::super::parse::word_refused("access", "try", &[ACCESS_WRITE, ACCESS_READ]);
    assert_eq!(
        was.as_deref(),
        Some("access \"try\" is not one of write, read")
    );
    assert_eq!(
        super::super::parse::word_refused("access", "try", &ACCESS),
        None
    );
}

#[test]
fn a_step_can_want_a_new_conversation_each_time() {
    let with = |line: &str| {
        let text = PLAIN.replacen(
            "    category: active\n",
            &format!("    category: active\n{line}"),
            1,
        );
        assert_ne!(text, PLAIN);
        parse("plain", &text)
    };
    let plain = parse("plain", PLAIN).unwrap().workflow;
    assert!(
        plain.json()["steps"][1]["conversation"].is_null(),
        "a step that does not say is as before"
    );
    let fresh = with("    conversation: new\n").unwrap();
    assert_eq!(fresh.warnings, []);
    assert_eq!(
        fresh.workflow.json()["steps"][1]["conversation"],
        CONVERSATION_NEW
    );
    let said = with("    conversation: fresh\n").unwrap_err();
    assert!(said[0].text.contains("own, new"), "{}", said[0].text);
}

#[test]
fn a_step_says_what_its_agent_is_shown() {
    let p = parse("plain", PLAIN).unwrap();
    assert!(
        p.workflow.steps.iter().all(|s| s.show.is_empty()),
        "a step that does not say is shown nothing more, as before"
    );
    let text = PLAIN.replacen(
        "    category: active\n",
        "    category: active\n    show: [last_message, diff, command_output]\n",
        1,
    );
    assert_ne!(text, PLAIN);
    let p = parse("plain", &text).unwrap();
    assert_eq!(p.warnings, []);
    let step = p.workflow.step("doing").unwrap();
    assert_eq!(step.show, ["last_message", "diff", "command_output"]);
    let json = p.workflow.json();
    assert_eq!(
        json["steps"][1]["show"],
        json!(["last_message", "diff", "command_output"])
    );
    assert_eq!(json["steps"][0]["show"], json!([]));
}

#[test]
fn a_step_may_say_what_it_is_for() {
    let p = parse("plain", PLAIN).unwrap();
    assert!(p.workflow.steps.iter().all(|s| s.about.is_empty()));
    assert!(
        p.workflow.json()["steps"][0].get("about").is_none(),
        "a step that does not say has no about"
    );
    let text = PLAIN.replacen(
        "    category: active\n",
        "    category: active\n    about: An agent works on the item\n",
        1,
    );
    assert_ne!(text, PLAIN);
    let p = parse("plain", &text).unwrap();
    assert_eq!(p.warnings, []);
    assert_eq!(
        p.workflow.step("doing").unwrap().about,
        "An agent works on the item"
    );
    assert_eq!(
        p.workflow.json()["steps"][1]["about"],
        "An agent works on the item"
    );
    // One line, as the workflow's own about.
    let long = PLAIN.replacen(
        "    category: active\n",
        &format!("    category: active\n    about: {}\n", "a".repeat(301)),
        1,
    );
    assert!(first(&parse("plain", &long).unwrap_err()).contains("about"));
    let two = PLAIN.replacen(
        "    category: active\n",
        "    category: active\n    about: |\n      one\n      two\n",
        1,
    );
    assert!(first(&parse("plain", &two).unwrap_err()).contains("about"));
}

#[test]
fn who_has_the_next_move_is_worked_out_from_what_a_step_does() {
    let p = parse("build-and-check", FULL).unwrap();
    let next = |id: &str| p.workflow.step(id).unwrap().next_move();
    assert_eq!(next("todo"), NEXT_PERSON, "no actions: someone moves it");
    assert_eq!(next("build"), NEXT_AGENT);
    assert_eq!(next("check"), NEXT_WORKROOM, "a command runs");
    assert_eq!(next("split"), NEXT_WORKROOM, "items are made");
    assert_eq!(next("approve"), NEXT_PERSON, "it waits for you");
    assert_eq!(next("needs-me"), NEXT_PERSON);
    assert_eq!(next("finished"), NEXT_NOBODY);
    let json = p.workflow.json();
    let steps = json["steps"].as_array().unwrap();
    assert!(steps
        .iter()
        .all(|s| NEXT_MOVES.contains(&s["next_move"].as_str().unwrap())));
    assert_eq!(steps[1]["next_move"], "agent");
    // The built-in workflow's steps follow the task: a person moves each.
    let b = parse(BUILTIN, BUILTIN_TEXT).unwrap();
    for s in &b.workflow.steps {
        assert_eq!(
            s.next_move(),
            if s.is_final() {
                NEXT_NOBODY
            } else {
                NEXT_PERSON
            },
            "{}",
            s.id
        );
    }
}

#[test]
fn every_trigger_and_action_reads_and_the_arrows_come_from_the_steps() {
    let p = parse("build-and-check", FULL).unwrap();
    assert_eq!(p.warnings, [], "{:?}", p.warnings);
    let w = p.workflow;
    let build = w.step("build").unwrap();
    assert_eq!(
        (
            build.agent.as_str(),
            build.prompt.as_str(),
            build.max_visits
        ),
        ("builder", "prompts/build.md", 4)
    );
    assert_eq!(build.on[0], ("enter".to_string(), vec![Action::StartAgent]));
    assert_eq!(
        w.step("check").unwrap().on[0].1,
        [
            Action::RunCommand {
                run: vec!["make".into(), "test".into()],
                timeout: 600,
                again: false,
            },
            Action::UseOutcome
        ]
    );
    assert!(!w.step("check").unwrap().manual);
    match &w.step("split").unwrap().on[0].1[0] {
        Action::CreateItems(items) => {
            assert_eq!(items.len(), 2);
            assert_eq!(
                items[0].prompt,
                "Write the release notes.\nKeep them short.\n"
            );
            assert_eq!(items[0].workflow, "simple");
        }
        other => panic!("{other:?}"),
    }
    let edges: Vec<String> = w
        .edges()
        .iter()
        .map(|e| format!("{}-{}->{}:{}", e.from, e.word, e.to, e.kind))
        .collect();
    assert_eq!(
        edges,
        [
            "build-done->check:outcome",
            "build-blocked->needs-me:outcome",
            "build-->needs-me:on_cap",
            "check-ok->approve:outcome",
            "check-failed->build:outcome",
            "split-->approve:move_to",
            "approve-approve->finished:outcome",
            "approve-reject->build:outcome",
            "needs-me-retry->build:outcome",
            "needs-me-stop->dropped:outcome",
        ]
    );
    let drawn = w.edges_json();
    assert_eq!(drawn[4]["back"], true, "check -> build leads back");
    assert_eq!(drawn[0]["back"], false);
    // The board: by category in the fixed order, then as the file has them.
    let mut board: Vec<&Step> = w.steps.iter().collect();
    board.sort_by_key(|s| category_rank(&s.category));
    let board: Vec<&str> = board.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        board,
        ["todo", "build", "check", "split", "approve", "needs-me", "finished", "dropped"]
    );
    // As JSON an action is what the file writes.
    let v = w.json();
    assert_eq!(v["steps"][1]["on"]["enter"], json!(["start_agent"]));
    assert_eq!(
        v["steps"][2]["on"]["enter"][0],
        json!({"run_command": {"run": ["make", "test"], "timeout": 600}})
    );
    assert_eq!(v["steps"][4]["outcomes"]["reject"], "build");
}

#[test]
fn the_built_in_workflow_reads_as_a_file_and_follows_the_task() {
    let p = parse(BUILTIN, BUILTIN_TEXT).unwrap();
    assert_eq!(p.warnings, [], "{:?}", p.warnings);
    let w = builtin();
    let steps: Vec<(&str, &str)> = w
        .steps
        .iter()
        .map(|s| (s.id.as_str(), s.category.as_str()))
        .collect();
    assert_eq!(
        steps,
        [
            ("todo", "backlog"),
            ("doing", "active"),
            ("done", "done"),
            ("stopped", "stopped")
        ]
    );
    assert!(
        w.steps.iter().all(|s| !s.manual),
        "its steps follow the task"
    );
    // Every state a task has is a step of it: one never started is to do, a merged one done, a discarded one
    // stopped, and everything between doing.
    use crate::task_state::TaskState;
    for (state, step) in [
        (TaskState::New, "todo"),
        (TaskState::Working, "doing"),
        (TaskState::Idle, "doing"),
        (TaskState::Merged, "done"),
        (TaskState::Done, "done"),
        (TaskState::Discarded, "stopped"),
    ] {
        assert_eq!(state.step(), step);
        assert!(w.step(state.step()).is_some());
    }
    assert_eq!(w.start, TaskState::New.step());
    assert_eq!(ledger::hex::sha256_hex(BUILTIN_TEXT).len(), 64);
}

#[test]
fn each_thing_that_is_wrong_refuses_the_file_and_says_where() {
    let with = |old: &str, new: &str| {
        assert!(FULL.contains(old), "{old}");
        FULL.replacen(old, new, 1)
    };
    let cases: Vec<(String, &str)> = vec![
        // A key that is not known, at each level.
        (
            with("start: todo", "start: todo\nsecrets: [KEY]"),
            "line 6: \"secrets\" is not a key a workflow has",
        ),
        (
            with("    agent: builder", "    agent: builder\n    model: big"),
            "step build: \"model\" is not a key a step has",
        ),
        (
            with(
                "    agent: builder",
                "    agent: builder\n    egress: example.com:443",
            ),
            "\"egress\" is not a key a step has",
        ),
        // What an agent may do with the work: the words Workroom has, and no other.
        (
            with(
                "    agent: builder",
                "    agent: builder\n    access: admin",
            ),
            "step build: access \"admin\" is not one of write, read, try",
        ),
        (
            with(
                "    agent: builder",
                "    agent: builder\n    access: [read]",
            ),
            "step build: access must be text",
        ),
        // What its agent is shown: the words Workroom has, each once.
        (
            with(
                "    agent: builder",
                "    agent: builder\n    show: [diff, secrets]",
            ),
            "step build: show \"secrets\" is not one of diff, last_message, command_output, check, notes, since_last",
        ),
        (
            with(
                "    agent: builder",
                "    agent: builder\n    show: [diff, diff]",
            ),
            "step build: show has \"diff\" twice",
        ),
        (
            with("    agent: builder", "    agent: builder\n    show: diff"),
            "step build: show must be a list",
        ),
        (
            with("timeout: 600 }", "timeout: 600, shell: true }"),
            "\"shell\" is not a key run_command has",
        ),
        (
            with(
                "- title: Tell the others",
                "- title: Tell the others\n              agent: x",
            ),
            "\"agent\" is not a key an item of create_items has",
        ),
        (
            with("comment: [start_agent]", "push: [start_agent]"),
            "\"push\" is not a trigger",
        ),
        (
            with("comment: [start_agent]", "comment: [merge]"),
            "\"merge\" is not an action",
        ),
        (
            with("- move_to: approve", "- merge: now"),
            "\"merge\" is not an action",
        ),
        // A step that is named and not there.
        (
            with("start: todo", "start: nowhere"),
            "start names the step \"nowhere\", which is not there",
        ),
        (
            with("on_cap: needs-me", "on_cap: nowhere"),
            "step build: on_cap names the step \"nowhere\"",
        ),
        (
            with("done: check", "done: nowhere"),
            "the outcome done names the step \"nowhere\"",
        ),
        (
            with("- move_to: approve", "- move_to: nowhere"),
            "move_to in on.children_done names the step \"nowhere\"",
        ),
        // Ids and words.
        (
            with("  - id: check", "  - id: build"),
            "the step id \"build\" is there twice",
        ),
        (
            with("  - id: check", "  - id: Check"),
            "a step's id \"Check\" must be a lower-case letter",
        ),
        (
            with("  - id: check", "  - id: 2check"),
            "must be a lower-case letter",
        ),
        (
            with("      ok: approve", "      OK: approve"),
            "the outcome word \"OK\" must be",
        ),
        (
            with("      ok: approve", "      all_good: approve"),
            "the outcome word \"all_good\"",
        ),
        (
            with("category: waiting", "category: review"),
            "category \"review\" is not one of backlog, active, waiting, done, stopped",
        ),
        (
            with("category: waiting", "category: in_progress"),
            "is not one of",
        ),
        // Values of the wrong kind.
        (with("schema: 1", "schema: 2"), "schema must be 1"),
        (with("schema: 1", "schema: \"1\""), "schema must be 1"),
        (with("schema: 1\n", ""), "the file has no schema"),
        (
            with("name: Build and check", "name: 7"),
            "name must be text, not a number: put it in quotes",
        ),
        (with("name: Build and check\n", ""), "the file has no name"),
        (
            with("name: Build and check", "name: \"\""),
            "a workflow's name is empty",
        ),
        (
            with("    name: Building\n", ""),
            "step build: a step needs a name",
        ),
        (
            with("    name: Building", "    name: \"a\\nb\""),
            "name is one line of plain text",
        ),
        (
            with("    category: active\n    agent", "    agent"),
            "step build: a step needs a category",
        ),
        (
            with("max_visits: 4", "max_visits: 0"),
            "max_visits must be a whole number from 1 to 50",
        ),
        (with("max_visits: 4", "max_visits: 51"), "from 1 to 50"),
        (
            with("max_visits: 4", "max_visits: 4\n    ask_again: 4"),
            "ask_again must be a whole number from 0 to 3",
        ),
        (
            with("max_visits: 4", "max_visits: 4\n    ask_again: -1"),
            "ask_again must be a whole number from 0 to 3",
        ),
        (
            with("max_visits: 4", "max_visits: 2.5"),
            "max_visits must be a whole number",
        ),
        (
            with("max_visits: 4", "max_visits: many"),
            "max_visits must be a whole number",
        ),
        (
            with("manual: false", "manual: no"),
            "manual must be true or false",
        ),
        (
            with("agent: builder", "agent: The Builder"),
            "agent \"The Builder\" must be the id of a named agent",
        ),
        (
            with("agent: builder", "agent: ../other/agents/x"),
            "must be the id of a named agent",
        ),
        // A command is a list of words.
        (
            with("run: [\"make\", \"test\"]", "run: make test"),
            "run is a list of words, the program first",
        ),
        (
            with(
                "run_command: { run: [\"make\", \"test\"], timeout: 600 }",
                "run_command: make test",
            ),
            "run_command is a map",
        ),
        (
            with(
                "run_command: { run: [\"make\", \"test\"], timeout: 600 }",
                "run_command: [make, test]",
            ),
            "run_command is a map",
        ),
        (
            with("run: [\"make\", \"test\"]", "run: []"),
            "run must name a program",
        ),
        (
            with("run: [\"make\", \"test\"]", "run: [make, 3]"),
            "a word of run must be text, not a number",
        ),
        (
            with("run: [\"make\", \"test\"]", "run: [make, [a]]"),
            "a word of run must be text, not a list",
        ),
        (
            with("run: [\"make\", \"test\"], ", ""),
            "run_command needs run",
        ),
        (
            with("timeout: 600", "timeout: 0"),
            "timeout must be a whole number from 1 to 86400",
        ),
        (
            with("timeout: 600", "timeout: 99999"),
            "timeout must be a whole number",
        ),
        (
            with("enter: [start_agent]", "enter: start_agent"),
            "on.enter must be a list",
        ),
        (
            with("enter: [start_agent]", "enter: [{start_agent: true}]"),
            "start_agent takes no value",
        ),
        (
            with("enter: [start_agent]", "enter: [move_to]"),
            "move_to needs a value",
        ),
        (
            with(
                "enter: [start_agent]",
                "enter: [{move_to: check, use_outcome: x}]",
            ),
            "an action is one key",
        ),
        (
            with("- title: Tell the others", "- prompt: Tell the others"),
            "an item of create_items needs a title",
        ),
        (
            with("workflow: simple", "workflow: ../x"),
            "workflow \"../x\" must be",
        ),
        // A prompt stays inside the organization's folder.
        (
            with("prompts/build.md", "/etc/passwd"),
            "must be a path inside the organization's folder",
        ),
        (
            with("prompts/build.md", "../other/build.md"),
            "must stay inside the organization's folder",
        ),
        (
            with("prompts/build.md", "prompts/../../build.md"),
            "must stay inside",
        ),
        (
            with("prompts/build.md", "~/build.md"),
            "must be a path inside",
        ),
        (
            with("prompts/build.md", "prompts/.hidden.md"),
            "no hidden file",
        ),
        (
            with("prompts/build.md", "config.toml"),
            "must be a .md or .txt file",
        ),
        (
            with("prompts/build.md", "prompts\\\\build.md"),
            "must be a path inside",
        ),
        // The strict part of YAML.
        (
            with("category: backlog", "category: &c backlog"),
            "an anchor",
        ),
        (with("category: waiting", "category: *c"), "not YAML"),
        (with("name: Build and check", "name: !!str Build"), "a tag"),
        (format!("{FULL}---\nschema: 1\n"), "a second document"),
        (
            with("start: todo", "start: todo\nstart: build"),
            "the key \"start\" is there twice",
        ),
        (with("steps:", "steps: {}\nwas:"), "steps must be a list"),
        ("- a\n- b\n".to_string(), "a workflow file must be a map"),
        (String::new(), "a workflow file must be a map"),
        (
            format!("{FULL}#{}\n", "x".repeat(MAX_TEXT)),
            "longer than 64 KB",
        ),
    ];
    for (text, why) in &cases {
        let said = refusal("build-and-check", text);
        assert!(said.contains(why), "wanted {why:?}, got: {said}");
    }
    // The file's name is the id.
    assert!(refusal("other", FULL).contains("id is \"build-and-check\" and the file is other.yaml"));
    // Everything that is wrong is said at once, each with its line.
    let two = with("start: todo", "start: nowhere").replace("max_visits: 4", "max_visits: 0");
    let wrong = parse("build-and-check", &two).unwrap_err();
    assert_eq!(wrong.len(), 2, "{wrong:?}");
    assert_eq!((wrong[0].line, wrong[1].line), (5, 17));
    assert_eq!(wrong[1].step, "build");
    assert!(first(&wrong).ends_with("(and 1 more)"));
}

/// Each refusal here is compared whole: the line, the step, every word and the order.
#[test]
fn a_refusal_is_said_word_for_word_on_its_line_and_for_its_step() {
    let with = |old: &str, new: &str| {
        assert!(PLAIN.contains(old), "{old}");
        PLAIN.replacen(old, new, 1)
    };
    // Lines added to the step `doing`, which starts on line 9: the first of them is line 12.
    let doing = |lines: &str| {
        with(
            "    category: active\n",
            &format!("    category: active\n{lines}"),
        )
    };
    let enter = |action: &str| doing(&format!("    on:\n      enter:\n        - {action}\n"));
    let schedule = |lines: &str| format!("{PLAIN}schedules:\n{lines}");
    let long = "word ".repeat(agent_files::MAX_INSTRUCTIONS / 5 + 1);
    let many = |item: &str, sep: &str| vec![item; MAX_LIST + 1].join(sep);
    let words: Vec<String> = (0..=MAX_LIST).map(|i| format!("w{i}: done")).collect();
    let head = "schema: 1\nid: plain\nname: Plain\nstart: todo\n";
    let steps: String = (0..=MAX_STEPS)
        .map(|i| format!("  - {{id: s{i}, name: S, category: done}}\n"))
        .collect();
    let times: String = (0..=MAX_SCHEDULES)
        .map(|i| format!("  - {{id: s{i}, cron: \"0 9 * * *\", title: T, project: p}}\n"))
        .collect();
    let twice = vec!["line 12, step doing: independent_of names \"todo\" twice"; MAX_LIST];
    let cases: Vec<(String, String)> = [
        // The file's own keys.
        (
            with("id: plain\n", ""),
            "the file has no id (the file's name without .yaml)",
        ),
        (
            with("start: todo\n", ""),
            "the file has no start (the id of the step a new item is in)",
        ),
        (
            head.to_string(),
            "the file has no steps | line 4: start names the step \"todo\", which is not there",
        ),
        (
            format!("{head}steps: []\n"),
            "line 4: start names the step \"todo\", which is not there | line 5: a workflow needs at least one step",
        ),
        (
            format!("{head}steps:\n{steps}"),
            "line 4: start names the step \"todo\", which is not there | line 6: steps is too long a list",
        ),
        (
            "- a\n".to_string(),
            "line 1: a workflow file must be a map of keys, not a list",
        ),
        // A step's id, which every other message of the step is said with, and its name.
        (
            format!("{PLAIN}  - nope\n"),
            "line 15: a step must be a map of keys, not text",
        ),
        (
            format!("{PLAIN}  - name: No id\n    category: later\n"),
            "line 15: a step needs an id | line 16: category \"later\" is not one of backlog, active, waiting, done, stopped",
        ),
        (
            with("name: Doing", "name: \"\""),
            "line 9, step doing: a step's name is empty",
        ),
        // A name that was refused anywhere above keeps an empty one from being said; one below does not.
        (
            with("name: To do", "name: 7").replace("name: Doing", "name: \"\""),
            "line 7, step todo: name must be text, not a number: put it in quotes",
        ),
        (
            with("name: To do", "name: \"\"").replace("name: Doing", "name: 7"),
            "line 6, step todo: a step's name is empty | line 10, step doing: name must be text, not a number: put it in quotes",
        ),
        // What goes on beside the step's agent.
        (
            doing("    beside: [start_agent, run_check, run_check]\n"),
            "line 9, step doing: beside needs a step whose agent only reads the work (access: read): one that changes it would change what is being checked | line 9, step doing: beside needs a step that starts its agent (start_agent) and follows the word it reports (turn_end: [use_outcome]) | line 9, step doing: the project's check runs beside the agent here, and the step has no outcome the agent can report (failed and not-run are the check's own) | line 12, step doing: beside \"start_agent\" is not one of run_check, run_quick_check | line 12, step doing: beside has \"run_check\" twice",
        ),
        // The steps whose agent may not take a turn here.
        (
            doing("    independent_of: todo\n"),
            "line 12, step doing: independent_of must be a list, not text",
        ),
        (
            doing("    independent_of: [todo, Todo, todo]\n"),
            "line 12, step doing: a step of independent_of \"Todo\" must be a lower-case letter, then lower-case letters, digits and dashes | line 12, step doing: independent_of names \"todo\" twice",
        ),
        (
            doing("    independent_of: [nowhere, doing]\n"),
            "line 9, step doing: independent_of names the step \"nowhere\", which is not there | line 9, step doing: independent_of names the step itself: name the steps whose agent may not take a turn here",
        ),
        (
            doing(&format!("    independent_of: [{}]\n", many("todo", ", "))),
            &format!(
                "line 12, step doing: independent_of names at most 20 steps | {}",
                twice.join(" | ")
            ),
        ),
        // Triggers, actions and outcomes.
        (
            doing("    on: [enter]\n"),
            "line 12, step doing: on must be a map of keys, not a list",
        ),
        (
            doing(&format!("    on:\n      enter: [{}]\n", many("use_outcome", ", "))),
            "line 13, step doing: on.enter has too many actions",
        ),
        (
            enter("3"),
            "line 14, step doing: an action is a word or a map of one key, not a number",
        ),
        (
            doing("    outcomes: [done]\n"),
            "line 12, step doing: outcomes must be a map of keys, not a list",
        ),
        (
            doing(&format!("    outcomes: {{{}}}\n", words.join(", "))),
            "line 12, step doing: outcomes has too many words",
        ),
        (
            doing("    outcomes: {ok: 3}\n"),
            "line 12, step doing: an outcome's step must be text, not a number: put it in quotes",
        ),
        // The values of an action.
        (
            enter("run_command: 3"),
            "line 14, step doing: run_command must be a map of keys, not a number",
        ),
        (
            enter("run_command: {run: 3}"),
            "line 14, step doing: run must be a list, not a number",
        ),
        (
            enter(&format!(
                "run_command: {{run: [\"{}\", \"a\\0b\"]}}",
                "a ".repeat(MAX_ARG)
            )),
            "line 14, step doing: a word of run is too long, or holds a NUL | line 14, step doing: a word of run is too long, or holds a NUL",
        ),
        (
            enter("create_items: note"),
            "line 14, step doing: create_items must be a list, not text",
        ),
        (
            enter("create_items: []"),
            "line 14, step doing: create_items needs at least one item",
        ),
        (
            enter("create_items: [note]"),
            "line 14, step doing: an item of create_items must be a map of keys, not text",
        ),
        (
            enter(&format!("create_items: [{{title: T, prompt: \"{long}\"}}]")),
            "line 14, step doing: an item's prompt is too long",
        ),
        // Schedules, which are of no step.
        (
            schedule("  - daily\n"),
            "line 16: a schedule must be a map of keys, not text",
        ),
        (
            schedule(&format!(
                "  - id: s\n    cron: \"0 9 * * *\"\n    title: T\n    project: p\n    prompt: \"{long}\"\n"
            )),
            "line 20: a schedule's prompt is too long",
        ),
        (schedule(&times), "line 16: more than 20 schedules"),
    ]
    .into_iter()
    .map(|(text, said)| (text, said.to_string()))
    .collect();
    for (text, said) in &cases {
        assert_eq!(&refusal("plain", text), said, "{text}");
    }
}

/// What is wrong is told by its line, and on one line in the order it is looked at. A file written on one line
/// shows that order whole: each key as it is read, and only then the steps that are named.
#[test]
fn what_is_wrong_on_one_line_is_said_in_the_order_it_is_looked_at() {
    let text = concat!(
        "{schedules: [{step: gone, id: s, cron: \"0 9 * * *\", title: T, project: p}, ",
        "{id: s, cron: \"0 9 * * *\", title: T, project: p, step: end}, ",
        "{id: u, cron: \"0 9 * * *\", title: T, project: p, step: shut}, {id: v}], ",
        "steps: [",
        "{outcomes: {ok: gone, No: a}, on: {push: [], enter: [merge, {move_to: gone}]}, manual: 1, ask_again: 9, ",
        "on_stall: gone, stall_after: soon, on_cap: gone, max_visits: 0, independent_of: [gone, a], show: [all], ",
        "access: all, prompt: /x, agent: A b, category: later, about: 1, name: 1, more: 1, id: a}, ",
        "{id: a, on_stall: a}, ",
        "{id: shut, name: Shut, category: active, manual: false, stall_after: 1h, on_stall: shut}, ",
        "{id: end, name: End, category: done, stall_after: 1h, on_stall: a}], ",
        "start: gone, about: 1, name: 1, id: other, schema: 2, more: 1}\n",
    );
    let wrong = parse("plain", text).unwrap_err();
    assert!(wrong.iter().all(|w| w.line == 1), "{wrong:?}");
    let said: Vec<(&str, &str)> = wrong
        .iter()
        .map(|w| (w.step.as_str(), w.text.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            // The file's own keys, in a fixed order whatever the file's is.
            ("", "\"more\" is not a key a workflow has (schema, id, name, about, workspace, start, stop_new_when_waiting, steps, schedules)"),
            ("", "schema must be 1: this Workroom reads no other"),
            ("", "id is \"other\" and the file is plain.yaml: they must be the same"),
            ("", "name must be text, not a number: put it in quotes"),
            ("", "about must be text, not a number: put it in quotes"),
            // Each step: its keys in the file's order, then the keys it lacks.
            ("a", "\"more\" is not a key a step has (id, name, about, category, agent, prompt, access, conversation, show, beside, stop_rest_on, independent_of, max_items, max_visits, on_cap, stall_after, on_stall, ask_again, manual, on, outcomes)"),
            ("a", "the outcome word \"No\" must be a lower-case letter, then lower-case letters, digits and dashes"),
            ("a", "\"push\" is not a trigger (enter, turn_end, comment, children_done, unblocked)"),
            ("a", "\"merge\" is not an action (start_agent, use_outcome, wait_for_person, run_check, run_quick_check, move_to, run_command, create_items)"),
            ("a", "manual must be true or false"),
            ("a", "ask_again must be a whole number from 0 to 3"),
            ("a", "stall_after \"soon\" must be a whole number of minutes, hours or days, such as 45m, 2h or 3d, from 1m to 30d"),
            ("a", "max_visits must be a whole number from 1 to 50"),
            ("a", "show \"all\" is not one of diff, last_message, command_output, check, notes, since_last"),
            ("a", "access \"all\" is not one of write, read, try"),
            ("a", "prompt \"/x\" must be a path inside the organization's folder, written from that folder (prompts/build.md)"),
            ("a", "agent \"A b\" must be the id of a named agent of this organization: lower-case letters, digits and dashes"),
            ("a", "category \"later\" is not one of backlog, active, waiting, done, stopped"),
            ("a", "about must be text, not a number: put it in quotes"),
            ("a", "name must be text, not a number: put it in quotes"),
            ("a", "a step needs a name"),
            ("a", "stall_after and on_stall go together: how long an item may stay here with nothing running, and the step it then goes to"),
            ("a", "a step needs a category (backlog, active, waiting, done, stopped)"),
            // Each schedule.
            ("", "the schedule id \"s\" is there twice"),
            ("", "a schedule needs a cron line (cron: \"0 9 * * 1-5\")"),
            // Then the steps that are named, over the whole file: one check after the other.
            ("a", "the step id \"a\" is there twice"),
            ("", "start names the step \"gone\", which is not there"),
            ("", "the schedule \"s\" names the step \"gone\", which is not there"),
            ("", "the schedule \"s\" makes its items in \"end\", a step that ends the work: name a step an item may be moved into"),
            ("", "the schedule \"u\" makes its items in \"shut\", a step only the workflow's own moves lead to (manual: false): name a step an item may be moved into"),
            ("a", "on_cap names the step \"gone\", which is not there"),
            ("a", "on_stall names the step \"gone\", which is not there"),
            ("a", "independent_of names the step \"gone\", which is not there"),
            ("a", "the outcome ok names the step \"gone\", which is not there"),
            ("a", "move_to in on.enter names the step \"gone\", which is not there"),
            ("a", "on_stall names the step itself: name the step an item goes to when it has stayed here too long"),
            ("shut", "on_stall names the step itself: name the step an item goes to when it has stayed here too long"),
            ("end", "a final step has no time limit: an item that has ended stays where it is"),
            ("a", "independent_of names the step itself: name the steps whose agent may not take a turn here"),
        ]
    );
}

/// A made-up value that has the shape of a key (a long run of letters and digits) and of no real vendor's, so
/// that no scanner reads this file as holding one.
fn made_up_key() -> String {
    "k3".repeat(21)
}

#[test]
fn a_text_that_looks_like_a_key_refuses_the_file_and_names_the_line() {
    let key = made_up_key();
    assert!(agent::mcp::looks_like_key(&key));
    let with = |old: &str, new: String| {
        assert!(FULL.contains(old), "{old}");
        FULL.replacen(old, &new, 1)
    };
    for text in [
        // A word of a command.
        with(
            "run: [\"make\", \"test\"]",
            format!("run: [\"make\", \"test\", \"{key}\"]"),
        ),
        // A step's name.
        with("    name: Checking", format!("    name: Check {key}")),
        // A comment, which the reader never sees at all.
        with("steps:\n", format!("steps:\n  # {key}\n")),
    ] {
        let line = text.lines().position(|l| l.contains(key.as_str())).unwrap() + 1;
        let said = refusal("build-and-check", &text);
        assert!(said.contains(&format!("line {line}:")), "{said}");
        assert!(said.contains("looks like a key"), "{said}");
        assert!(
            !said.contains(key.as_str()),
            "the value is said back: {said}"
        );
    }
}

#[test]
fn a_workflow_that_says_the_word_basic_is_read_and_a_key_in_it_is_not() {
    // A `Basic` or `Bearer` word is a secret in a tool's environment, but a workflow file holds prose of its
    // own: "about: A basic board" and a comment saying so are not a key.
    for text in [
        FULL.replace(
            "about: Builds, runs the tests, then asks me",
            "about: A basic board, with a bearer of news",
        ),
        FULL.replace("steps:\n", "steps:\n  # basic checks\n"),
    ] {
        let read = parse("build-and-check", &text);
        assert!(read.is_ok(), "{:?}", read.unwrap_err());
    }
    // A key is still refused, whatever the word beside it.
    let text = FULL.replace(
        "about: Builds, runs the tests, then asks me",
        &format!("about: a basic board, {}", made_up_key()),
    );
    assert!(refusal("build-and-check", &text).contains("looks like a key"));
}

#[test]
fn the_examples_of_the_documents_hold_nothing_that_looks_like_a_key() {
    let example = include_str!("../../../../../docs/examples/workflows/build-and-review.yaml");
    assert!(
        secret_lines(example).is_empty(),
        "{:?}",
        secret_lines(example)
    );
    let read = parse("build-and-review", example);
    assert!(read.is_ok(), "{:?}", read.unwrap_err());

    let doc = include_str!("../../../../../docs/workflows.md");
    let mut found = 0;
    for block in doc.split("```yaml\n").skip(1) {
        let text = block.split("```").next().unwrap();
        if !text.starts_with("schema: 1") {
            continue;
        }
        assert!(
            secret_lines(text).is_empty(),
            "a key looks like it is in a printed example"
        );
        found += 1;
    }
    assert!(found >= 2, "the examples of docs/workflows.md");
    assert!(secret_lines(BUILTIN_TEXT).is_empty());
}

#[test]
fn a_workflow_no_item_can_end_in_is_read_with_a_warning() {
    let open = PLAIN.replace("category: done", "category: waiting");
    let p = parse("plain", &open).unwrap();
    assert!(
        p.warnings[0].text.contains("never ends"),
        "{:?}",
        p.warnings
    );
    // A final step no arrow leads to, where a person may not put an item either.
    let shut = PLAIN.replace("category: done", "category: done\n    manual: false");
    let p = parse("plain", &shut).unwrap();
    assert_eq!(p.warnings.len(), 2, "{:?}", p.warnings);
    assert!(p.warnings[1].text.contains("nothing leads here") && p.warnings[1].step == "done");
    // An arrow reaches it.
    let led = shut.replace(
        "category: active",
        "category: active\n    outcomes: {ok: done}",
    );
    assert_eq!(parse("plain", &led).unwrap().warnings, []);
    let asked = PLAIN.replace(
        "category: active",
        "category: active\n    on: {turn_end: [use_outcome, {run_command: {run: [echo, \"{{item.title}}\"]}}]}",
    );
    let p = parse("plain", &asked).unwrap();
    let texts: Vec<&str> = p.warnings.iter().map(|w| w.text.as_str()).collect();
    assert!(
        texts[0].contains("no outcomes") && texts[1].contains("nothing is filled into"),
        "{texts:?}"
    );
    // A command that does not say how long it may run gets the default.
    assert_eq!(
        p.workflow.steps[1].on[0].1[1],
        Action::RunCommand {
            run: vec!["echo".into(), "{{item.title}}".into()],
            timeout: DEFAULT_TIMEOUT,
            again: false,
        }
    );
}

#[test]
fn a_command_says_whether_it_may_run_again_after_a_restart_with_true_or_false() {
    let enter = |more: &str| {
        let text = FULL.replace("timeout: 600 }", &format!("timeout: 600{more} }}"));
        parse("build-and-check", &text)
            .map(|p| p.workflow.json()["steps"][2]["on"]["enter"][0].clone())
    };
    let plain = json!({"run_command": {"run": ["make", "test"], "timeout": 600}});
    // Not said, or said to be so: what is stored is as it was before there was the setting.
    assert_eq!(enter("").unwrap(), plain);
    assert_eq!(enter(", run_again_after_restart: false").unwrap(), plain);
    assert_eq!(
        enter(", run_again_after_restart: true").unwrap()["run_command"]["run_again_after_restart"],
        true
    );
    for no in ["yes", "1", "\"true\"", "[true]"] {
        let wrong = enter(&format!(", run_again_after_restart: {no}")).unwrap_err();
        assert!(
            wrong[0]
                .text
                .contains("run_again_after_restart must be true or false"),
            "{no}: {wrong:?}"
        );
    }
}

#[test]
fn a_step_with_an_agent_that_nothing_starts_is_read_with_a_warning() {
    // What the graph editor wrote before: an agent on a step, arrows out of it, and no `on`.
    let idle = PLAIN.replace(
        "category: active",
        "category: active\n    agent: planner\n    outcomes:\n      next: done",
    );
    let p = parse("plain", &idle).unwrap();
    assert_eq!(p.warnings.len(), 1, "{:?}", p.warnings);
    assert_eq!(p.warnings[0].step, "doing");
    assert!(
        p.warnings[0].text.contains("names the agent planner")
            && p.warnings[0].text.contains("nothing here starts it"),
        "{:?}",
        p.warnings
    );
    // A prompt with no agent is told by start_agent alone, too.
    let told = PLAIN.replace(
        "category: active",
        "category: active\n    prompt: prompts/doing.md",
    );
    let p = parse("plain", &told).unwrap();
    assert!(
        p.warnings.len() == 1 && p.warnings[0].text.contains("names a prompt"),
        "{:?}",
        p.warnings
    );
    // A start under any trigger is a start: on entering, or when the person writes.
    for on in ["enter: [start_agent]", "comment: [start_agent]"] {
        let started = idle.replace(
            "    outcomes:",
            &format!("    on:\n      {on}\n      turn_end: [use_outcome]\n    outcomes:"),
        );
        assert_eq!(parse("plain", &started).unwrap().warnings, [], "{on}");
    }
    // A final step's agent starts nothing anyway: no word about it.
    let last = PLAIN.replace("category: done", "category: done\n    agent: planner");
    assert_eq!(parse("plain", &last).unwrap().warnings, []);
}

#[test]
fn the_published_schema_names_the_same_words_as_the_reader() {
    let schema: Value =
        serde_json::from_str(include_str!("../../../../../docs/workflow.schema.json")).unwrap();
    let words = |v: &Value| -> Vec<String> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let keys = |v: &Value| -> Vec<String> {
        v.as_object()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    };
    let sorted = |list: &[&str]| {
        let mut v: Vec<String> = list.iter().map(|s| s.to_string()).collect();
        v.sort();
        v
    };
    assert_eq!(schema["properties"]["schema"]["const"], SCHEMA);
    assert_eq!(keys(&schema["properties"]), sorted(&KEYS));
    assert_eq!(schema["additionalProperties"], false);
    let step = &schema["$defs"]["step"];
    assert_eq!(keys(&step["properties"]), sorted(&STEP_KEYS));
    assert_eq!(step["additionalProperties"], false);
    assert_eq!(words(&step["properties"]["category"]["enum"]), CATEGORIES);
    assert_eq!(words(&step["properties"]["access"]["enum"]), ACCESS);
    assert_eq!(step["properties"]["access"]["default"], ACCESS[0]);
    assert_eq!(
        words(&step["properties"]["conversation"]["enum"]),
        CONVERSATIONS
    );
    assert_eq!(
        step["properties"]["conversation"]["default"],
        CONVERSATIONS[0]
    );
    assert_eq!(words(&step["properties"]["show"]["items"]["enum"]), SHOWS);
    assert_eq!(step["properties"]["show"]["uniqueItems"], true);
    assert_eq!(step["properties"]["show"]["maxItems"], SHOWS.len());
    assert_eq!(
        words(&step["properties"]["beside"]["items"]["enum"]),
        BESIDE
    );
    assert_eq!(
        keys(&step["properties"]["on"]["properties"]),
        sorted(&TRIGGERS)
    );
    assert_eq!(step["properties"]["max_visits"]["maximum"], MAX_VISITS);
    assert_eq!(
        step["properties"]["max_visits"]["default"],
        DEFAULT_MAX_VISITS
    );
    for limit in [
        &step["properties"]["max_items"],
        &schema["properties"]["stop_new_when_waiting"],
    ] {
        assert_eq!(limit["type"], "integer");
        assert_eq!(limit["minimum"], 1);
        assert_eq!(limit["maximum"], MAX_ITEMS_LIMIT);
        assert!(limit.get("default").is_none(), "no limit when not said");
    }
    let schedule = &schema["$defs"]["schedule"];
    assert_eq!(keys(&schedule["properties"]), sorted(&SCHEDULE_KEYS));
    assert_eq!(schedule["additionalProperties"], false);
    assert_eq!(words(&schedule["properties"]["overlap"]["enum"]), OVERLAPS);
    assert_eq!(schema["properties"]["schedules"]["maxItems"], MAX_SCHEDULES);
    let action = &schema["$defs"]["action"]["oneOf"];
    assert_eq!(words(&action[0]["enum"]), PLAIN_ACTIONS);
    let valued: Vec<String> = (1..=3)
        .flat_map(|i| keys(&action[i]["properties"]))
        .collect();
    assert_eq!(valued, VALUE_ACTIONS);
    let run = &action[2]["properties"]["run_command"];
    assert_eq!(run["properties"]["timeout"]["maximum"], MAX_TIMEOUT);
    assert_eq!(run["properties"]["run"]["type"], "array");
    assert_eq!(run["properties"][RUN_AGAIN]["type"], "boolean");
    assert_eq!(run["additionalProperties"], false);
    // The two examples of docs/workflows.md are read by this reader as they are printed there.
    let doc = include_str!("../../../../../docs/workflows.md");
    let mut found = 0;
    for block in doc.split("```yaml\n").skip(1) {
        let text = block.split("```").next().unwrap();
        if !text.starts_with("schema: 1") {
            continue;
        }
        let id = text.lines().find_map(|l| l.strip_prefix("id: ")).unwrap();
        let p = parse(id, text).unwrap_or_else(|w| panic!("{id}: {w:?}"));
        assert_eq!(p.warnings, [], "{id}");
        found += 1;
    }
    assert!(found >= 2, "the examples of docs/workflows.md");
    assert!(
        doc.contains(BUILTIN_TEXT.trim_end()),
        "docs/workflows.md prints the built-in workflow as it is"
    );
}

#[test]
fn a_step_and_a_workflow_may_have_a_limit_on_their_items() {
    // PLAIN with `top` before its steps (they begin on line 5, or one later), and `step` in the step doing.
    let with = |top: &str, step: &str| {
        PLAIN
            .replacen("steps:\n", &format!("{top}steps:\n"), 1)
            .replacen(
                "    category: active\n",
                &format!("    category: active\n{step}"),
                1,
            )
    };
    let (top, step) = ("stop_new_when_waiting: 5\n", "    max_items: 3\n");
    for (top, step, waiting, items) in [
        ("", "", 0, 0),
        (top, "", 5, 0),
        ("", step, 0, 3),
        (top, step, 5, 3),
    ] {
        let p = parse("plain", &with(top, step)).unwrap();
        assert_eq!(p.warnings, []);
        assert_eq!(p.workflow.stop_new_when_waiting, waiting);
        assert_eq!(p.workflow.step("doing").unwrap().max_items, items);
        // A workflow without one says nothing of it, so an item keeps the version it always had.
        let said = |n: i64| (n > 0).then(|| json!(n));
        let v = p.workflow.json();
        assert_eq!(v.get("stop_new_when_waiting").cloned(), said(waiting));
        assert_eq!(v["steps"][1].get("max_items").cloned(), said(items));
        assert_eq!(v["steps"][0].get("max_items"), None);
    }
    for n in ["1", "100"] {
        let (top, step) = (
            format!("stop_new_when_waiting: {n}\n"),
            format!("    max_items: {n}\n"),
        );
        assert!(parse("plain", &with(&top, &step)).is_ok(), "{n}");
    }
    for n in ["0", "101", "-1", "2.5", "three", "\"3\""] {
        let wrong = parse("plain", &with("", &format!("    max_items: {n}\n"))).unwrap_err();
        assert_eq!(
            super::first(&wrong),
            "line 12, step doing: max_items must be a whole number from 1 to 100",
            "{n}"
        );
        let wrong =
            parse("plain", &with(&format!("stop_new_when_waiting: {n}\n"), "")).unwrap_err();
        assert_eq!(
            super::first(&wrong),
            "line 5: stop_new_when_waiting must be a whole number from 1 to 100",
            "{n}"
        );
    }
    let last = PLAIN.replacen(
        "    category: done\n",
        "    category: done\n    max_items: 3\n",
        1,
    );
    let wrong = parse("plain", &last).unwrap_err();
    assert!(
        super::first(&wrong)
            .starts_with("line 12, step done: a final step has no limit on its items"),
        "{wrong:?}"
    );
}

#[test]
fn a_step_may_have_a_time_limit_and_a_step_to_go_to_after_it() {
    for (text, secs) in [
        ("1m", 60),
        ("45m", 2700),
        ("2h", 7200),
        ("3d", 259_200),
        ("30d", MAX_STALL_SECS),
    ] {
        assert_eq!(parse::stall_secs(text), Some(secs), "{text}");
    }
    for text in [
        "", "m", "0m", "59s", "2x", "1.5h", "-1h", "31d", "1 h", "h2", "9999999m",
    ] {
        assert_eq!(parse::stall_secs(text), None, "{text:?}");
    }
    let with = |lines: &str| {
        PLAIN.replacen(
            "    category: active\n",
            &format!("    category: active\n{lines}"),
            1,
        )
    };
    let p = parse("plain", &with("    stall_after: 2h\n    on_stall: todo\n")).unwrap();
    assert_eq!(p.warnings, []);
    let doing = p.workflow.step("doing").unwrap();
    assert_eq!(
        (
            doing.stall_after.as_str(),
            doing.stall_secs,
            doing.on_stall.as_str()
        ),
        ("2h", 7200, "todo")
    );
    let json = p.workflow.json();
    assert_eq!(
        (
            &json["steps"][1]["stall_after"],
            &json["steps"][1]["stall_secs"],
            &json["steps"][1]["on_stall"]
        ),
        (&json!("2h"), &json!(7200), &json!("todo"))
    );
    assert!(
        json["steps"][0].get("stall_secs").is_none(),
        "a step without one says nothing of it"
    );
    assert!(p.workflow.edges().contains(&Edge {
        from: "doing".into(),
        to: "todo".into(),
        word: String::new(),
        kind: "on_stall"
    }));
    for (lines, said) in [
        (
            "    stall_after: 2h\n",
            "stall_after and on_stall go together",
        ),
        (
            "    on_stall: todo\n",
            "stall_after and on_stall go together",
        ),
        (
            "    stall_after: 2 hours\n    on_stall: todo\n",
            "stall_after \"2 hours\" must be",
        ),
        (
            "    stall_after: 2h\n    on_stall: doing\n",
            "on_stall names the step itself",
        ),
        (
            "    stall_after: 2h\n    on_stall: nowhere\n",
            "on_stall names the step \"nowhere\", which is not there",
        ),
    ] {
        let wrong = parse("plain", &with(lines)).unwrap_err();
        assert!(
            wrong.iter().any(|w| w.text.contains(said)),
            "{lines}: {wrong:?}"
        );
    }
    let last = PLAIN.replacen(
        "    category: done\n",
        "    category: done\n    stall_after: 1d\n    on_stall: todo\n",
        1,
    );
    let wrong = parse("plain", &last).unwrap_err();
    assert!(
        wrong
            .iter()
            .any(|w| w.text.contains("a final step has no time limit")),
        "{wrong:?}"
    );
}
