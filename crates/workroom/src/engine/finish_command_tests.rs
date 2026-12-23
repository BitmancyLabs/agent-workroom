//! What a project's commands after Finish hold up, with a real engine and real commands, in a repository and in a plain
//! folder.

use super::*;
use crate::engine::finish_line::tests::{in_both, open, place, Place};

impl Place {
    fn sets(&self, body: Value) {
        self.e.set_after_finish(self.project, &body).unwrap();
    }

    /// What the commands wrote, a line each.
    fn wrote(&self) -> Vec<String> {
        let text = std::fs::read_to_string(self.dir.join("wrote")).unwrap_or_default();
        text.lines().map(str::to_string).collect()
    }

    /// A command that writes `what` once the file `gate` is there.
    fn once(&self, gate: &str, what: &str) -> String {
        format!(
            "while [ ! -e '{}' ]; do sleep 0.05; done; echo \"{what}\" >> '{}'",
            self.dir.join(gate).display(),
            self.dir.join("wrote").display()
        )
    }

    fn opens(&self, gate: &str) {
        std::fs::write(self.dir.join(gate), "").unwrap();
    }

    fn standing(&self, id: i64) -> &'static str {
        self.e.standing_word(id)
    }

    /// Until the task's command ended and the project lets go of it. That comes a moment after its end is said, so that
    /// what goes in next goes in after all of it is said.
    fn over(&self, what: &str, id: i64) {
        self.wait(what, || {
            self.standing(id) == "finished"
                && self
                    .e
                    .finish_command(self.project)
                    .is_ok_and(|out| out.is_none_or(|out| out.ended.is_some()))
        });
    }
}

#[test]
fn a_command_sees_only_its_own_tasks_work_when_two_are_finished_together() {
    in_both("fc-own", |p| {
        let (one, two) = (p.task("a.txt", "one's\n"), p.task("b.txt", "two's\n"));
        p.sets(
            json!({"command": p.once("go", "$WORKROOM_TASK: $(cat a.txt b.txt | tr '\\n' ' ')")}),
        );
        assert!(p.finish(one).unwrap()["in_line"].is_null());
        assert_eq!(p.finish(two).unwrap()["in_line"], true);
        p.walk();
        let view = p.view(two);
        assert_eq!(
            (p.state(two).as_str(), p.read("b.txt")),
            ("idle", "one\n".into())
        );
        assert_eq!(view["waits_for"], "runs");
        assert_eq!(
            view["words"],
            "In line to finish: waits for the step after Finish of \u{201c}t\u{201d}"
        );
        assert_eq!(view["still"], false, "nothing is the person's to put right");
        assert_eq!(p.standing(one), "finishing");
        p.opens("go");
        p.wait("both commands ran", || p.wrote().len() == 2);
        assert_eq!(
            p.wrote(),
            [format!("{one}: one's one "), format!("{two}: one's two's ")]
        );
        p.over("the second one's command ended", two);
        assert!(matches!(p.e.finish_command(p.project), Ok(None)));
    });
}

/// The command for all that was finished together is said to run only once it started, which takes long on a busy machine.
#[test]
fn a_task_is_not_finished_while_the_command_for_all_of_them_is_started() {
    in_both("fc-together-starts", |p| {
        let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
        p.finish(one).unwrap();
        p.finish(two).unwrap();
        p.wait("both are in", || p.state(two) == "merged");
        let standing = || (p.standing(one), p.standing(two));
        p.wait("nothing follows", || standing() == ("finished", "finished"));
        let run = p.dir.join("together");
        std::fs::create_dir(&run).unwrap();
        p.e.finish_waits_for(p.project, true, &[one], &run).unwrap();
        assert_eq!(standing(), ("finishing", "finished"));
        p.e.finish_command_ended(&run, "failed");
        assert_eq!(standing(), ("finished", "finished"));
    });
}

/// The page may look between the end of a run and Workroom's note of it: its reads cannot write, and lose no answer.
#[test]
fn a_page_that_looks_as_a_command_ends_is_answered() {
    let p = place("fc-page-looks", false);
    let run = p.dir.join("ran");
    std::fs::create_dir(&run).unwrap();
    p.e.finish_waits_for(p.project, false, &[1], &run).unwrap();
    std::fs::write(run.join("result"), "done").unwrap();
    let look = || p.e.finish_command(p.project);
    assert!(matches!(crate::page_reads::reading(look), Ok(None)));
    let left = |c: &rusqlite::Connection| db::rows(c, "SELECT * FROM finish_command", []);
    assert!(p.e.db(left).unwrap().is_empty());
}

#[test]
fn one_that_fails_stops_the_line_once_until_it_ran_well_again() {
    in_both("fc-fails", |p| {
        let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
        p.sets(json!({"command": format!("test -e '{}'", p.dir.join("mended").display())}));
        p.finish(one).unwrap();
        p.over("it failed", one);
        assert_eq!(p.finish(two).unwrap()["in_line"], true);
        p.wait("the line says so", || p.view(two)["still"] == true);
        p.walk();
        let why = p.view(two)["why"].to_string();
        assert!(
            why.contains("The line stands still") && why.contains("did not go well"),
            "{why}"
        );
        assert_eq!(
            (p.view(two)["waits_for"].as_str(), p.state(two).as_str()),
            (Some("ended"), "idle")
        );
        assert_eq!(p.notices("finish-still-"), 1, "said once");
        p.opens("mended");
        p.e.finish_run_again(two, &Value::Null).unwrap();
        p.wait("the second is in", || p.state(two) == "merged");
    });
}

#[test]
fn the_person_lets_the_line_go_on_without_it() {
    let p = place("fc-go-on", false);
    let (one, two, three) = (
        p.task("a.txt", "2\n"),
        p.task("b.txt", "2\n"),
        p.task("c.txt", "2\n"),
    );
    p.sets(json!({"command": p.once("go", "$WORKROOM_TASK")}));
    p.finish(one).unwrap();
    p.finish(two).unwrap();
    assert_eq!(
        p.e.finish_run_again(two, &Value::Null).unwrap_err().status,
        409,
        "it still runs"
    );
    p.e.finish_go_on(two, &Value::Null).unwrap();
    p.wait("the second is in", || p.state(two) == "merged");
    // The second's own command holds the third.
    assert_eq!(p.finish(three).unwrap()["in_line"], true);
    p.walk();
    assert_eq!(p.state(three), "idle");
    // Switched off, nothing waits any more, now or later.
    p.sets(json!({"command": p.once("go", "$WORKROOM_TASK"), "next_waits": false}));
    p.wait("the third is in", || p.state(three) == "merged");
    assert!(matches!(p.e.finish_command(p.project), Ok(None)));
    assert!(p.wrote().is_empty());
    p.opens("go");
    p.wait("all three ran", || p.wrote().len() == 3);
    assert_eq!(
        p.e.finish_go_on(three, &Value::Null).unwrap_err().status,
        409
    );
}

#[test]
fn a_restart_keeps_the_line_waiting_and_an_end_it_missed_is_no_good_end() {
    let mut p = place("fc-restart", false);
    let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
    p.sets(json!({"command": p.once("go", "x")}));
    p.finish(one).unwrap();
    p.finish(two).unwrap();
    let old = std::mem::replace(&mut p.e, open(&p.dir));
    p.walk();
    assert_eq!(
        (p.state(two).as_str(), p.view(two)["waits_for"].as_str()),
        ("idle", Some("runs"))
    );
    // Its end was said and not kept: the Workroom that said it was stopped just then.
    let run =
        p.e.db(|c| db::one(c, "SELECT run FROM finish_command", []))
            .unwrap()
            .unwrap();
    let run = PathBuf::from(run["run"].as_str().unwrap());
    std::fs::write(run.join("told"), "").unwrap();
    let older = std::mem::replace(&mut p.e, open(&p.dir));
    p.walk();
    let why = p.view(two)["why"].to_string();
    assert!(why.contains("is not known to have gone well"), "{why}");
    assert_eq!(p.state(two), "idle");
    p.opens("go");
    p.e.finish_go_on(two, &Value::Null).unwrap();
    p.wait("the second is in", || p.state(two) == "merged");
    drop((old, older));
}

#[test]
fn what_was_finished_together_has_one_run_and_a_finish_meanwhile_waits_for_the_next() {
    in_both("fc-group", |p| {
        let tasks = [
            p.task("a.txt", "2\n"),
            p.task("b.txt", "2\n"),
            p.task("c.txt", "2\n"),
        ];
        let late = p.task("d.txt", "2\n");
        p.sets(json!({"command": "", "group": p.once("go", "$WORKROOM_TASKS | $(echo $WORKROOM_TITLES)")}));
        let moving = p.e.finish_begin(p.project).unwrap();
        for t in tasks {
            p.finish(t).unwrap();
        }
        drop(moving);
        p.wait("all three are in", || {
            tasks.iter().all(|t| p.state(*t) == "merged")
        });
        p.walk();
        for t in tasks {
            assert_eq!(p.standing(t), "finishing");
        }
        assert_eq!(p.finish(late).unwrap()["in_line"], true);
        p.walk();
        assert_eq!(p.state(late), "idle");
        assert_eq!(
            p.view(late)["words"],
            "In line to finish: waits for the step for all that was finished together"
        );
        p.opens("go");
        p.wait("two runs", || p.wrote().len() == 2);
        let [a, b, c] = tasks;
        assert_eq!(
            p.wrote(),
            [format!("{a} {b} {c} | t t t"), format!("{late} | t")]
        );
        for t in tasks {
            p.wait("it is said in each", || p.standing(t) == "finished");
        }
        p.wait("nothing stays in the line", || {
            p.e.finish_rows(p.project).is_empty()
        });
        p.wait("both ends are in the record", || {
            let said = p.e.record_entries(None, Some("project.after_group_end"), 9);
            said.unwrap()["total"] == 2
        });
    });
}

#[test]
fn the_first_of_a_group_waits_no_longer_than_the_person_says() {
    let p = place("fc-longest", false);
    let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
    p.sets(json!({"command": "", "group": p.once("go", "$WORKROOM_TASKS"), "group_minutes": 5}));
    p.opens("go");
    p.check(two, "running");
    let moving = p.e.finish_begin(p.project).unwrap();
    p.finish(one).unwrap();
    p.finish(two).unwrap();
    drop(moving);
    p.wait("the first is in", || p.state(one) == "merged");
    p.walk();
    assert_eq!(
        (p.wrote().len(), p.standing(one)),
        (0, "finishing"),
        "another still waits"
    );
    p.set(
        "UPDATE finish_line SET went = went - 301 WHERE task_id = ?1",
        one,
    );
    p.wait("it ran for the first alone", || {
        p.wrote() == [one.to_string()]
    });
    assert_eq!(p.state(two), "idle");
}

#[test]
fn a_group_waits_for_the_commands_of_its_own_tasks_and_one_that_fails_is_run_again_for_all() {
    let p = place("fc-both", false);
    let (one, two, next) = (
        p.task("a.txt", "2\n"),
        p.task("b.txt", "2\n"),
        p.task("c.txt", "2\n"),
    );
    let mended = p.dir.join("mended");
    p.sets(json!({
        "command": p.once("go", "own $WORKROOM_TASK"),
        "group": format!("test -e '{}' || exit 1; {}", mended.display(), p.once("go", "all $WORKROOM_TASKS")),
    }));
    p.finish(one).unwrap();
    p.finish(two).unwrap();
    p.opens("go");
    let failed = || {
        let run = p.e.finish_command(p.project).unwrap();
        run.is_some_and(|r| r.group && r.ended.is_some())
    };
    p.wait("the group's failed", failed);
    assert_eq!(p.wrote(), [format!("own {one}"), format!("own {two}")]);
    assert_eq!(p.finish(next).unwrap()["in_line"], true);
    p.opens("mended");
    // From either task's own conversation, for both.
    p.e.after_finish_again(one, &json!({"group": true}))
        .unwrap();
    p.wait("the next is out too", || p.wrote().len() == 5);
    assert_eq!(
        p.wrote()[2..],
        [
            format!("all {one} {two}"),
            format!("own {next}"),
            format!("all {next}")
        ]
    );
}

#[test]
fn a_command_that_cannot_start_does_not_start_over_and_over() {
    let p = place("fc-no-start", false);
    let one = p.task("a.txt", "2\n");
    p.sets(json!({"command": "", "group": "true"}));
    // Where its runs are kept there is a file.
    std::fs::write(p.e.home.join("after-finish"), "").unwrap();
    p.finish(one).unwrap();
    p.walk();
    p.walk();
    let said =
        p.e.record_entries(None, Some("project.after_group_end"), 99)
            .unwrap();
    assert_eq!(said["total"], 1, "{said}");
    assert!(p
        .e
        .finish_command(p.project)
        .unwrap()
        .is_some_and(|r| r.ended.is_some()));
}

#[test]
fn only_a_command_and_a_time_that_make_sense_are_kept() {
    let p = place("fc-set", false);
    let set = |body: Value| p.e.set_after_finish(p.project, &body).map_err(|e| e.status);
    for body in [
        json!({"command": "true", "next_waits": "yes"}),
        json!({"command": "true", "group": 1}),
        json!({"command": "true", "group": "x".repeat(3000)}),
        json!({"command": "true", "group": "true", "group_minutes": 0}),
        json!({"command": "true", "group": "true", "group_minutes": 9999}),
    ] {
        assert_eq!(set(body.clone()), Err(400), "{body}");
        let kept = p.e.project(p.project).unwrap();
        assert_eq!(
            (kept.after_finish.as_str(), kept.after_group.as_str()),
            ("", ""),
            "{body}"
        );
    }
    set(json!({"command": "true", "group": "false", "group_minutes": 7, "next_waits": false}))
        .unwrap();
    // An older page sends the command alone: the rest stays.
    let kept = set(json!({"command": "echo"})).unwrap();
    assert_eq!(kept["after_finish_waits"], "no");
    assert_eq!(
        (
            kept["after_group"].as_str(),
            kept["after_group_wait"].as_str()
        ),
        (Some("false"), Some("7"))
    );
}

#[test]
fn an_older_one_run_again_is_waited_for_beside_one_that_failed() {
    let p = place("fc-older-again", false);
    let (old, one, two) = (
        p.task("a.txt", "2\n"),
        p.task("b.txt", "2\n"),
        p.task("c.txt", "2\n"),
    );
    p.sets(json!({"command": "true"}));
    p.finish(old).unwrap();
    p.over("the older one is done", old);
    p.sets(json!({"command": "false"}));
    p.finish(one).unwrap();
    p.over("the newer one failed", one);
    p.sets(json!({"command": p.once("go", "$WORKROOM_TASK $(cat c.txt)")}));
    p.finish(two).unwrap();
    p.walk();
    assert_eq!(p.state(two), "idle");

    // Two never run at once: not by the task's own button, and not by the line's.
    p.e.after_finish_again(old, &Value::Null).unwrap();
    assert!(p.e.after_finish_again(one, &Value::Null).is_err());
    assert!(p.e.finish_run_again(two, &Value::Null).is_err());
    p.walk();
    assert_eq!(p.state(two), "idle");
    p.opens("go");
    p.over("the older one ran again", old);
    let before = std::fs::read_to_string(p.dir.join("wrote")).unwrap();
    assert!(before.starts_with(&format!("{old} ")), "{before}");

    // The one that failed still keeps the line, and is let go past by itself.
    p.walk();
    assert_eq!(p.state(two), "idle");
    p.e.finish_go_on(two, &Value::Null).unwrap();
    p.wait("the next one is in", || p.state(two) == "merged");
    p.wait("and its own ran", || p.wrote().len() == 2);
    assert_eq!(p.wrote()[0], before.trim_end(), "nothing went in meanwhile");
}

#[test]
fn going_on_past_one_that_failed_does_not_go_past_one_that_runs() {
    let p = place("fc-past-one", false);
    let (old, one, two) = (
        p.task("a.txt", "2\n"),
        p.task("b.txt", "2\n"),
        p.task("c.txt", "2\n"),
    );
    p.sets(json!({"command": "true"}));
    p.finish(old).unwrap();
    p.over("the older one is done", old);
    p.sets(json!({"command": "false"}));
    p.finish(one).unwrap();
    p.over("the newer one failed", one);
    p.finish(two).unwrap();
    p.walk();
    let stands = p.e.finish_command(p.project).unwrap().unwrap();
    let stands_as = stands.name().to_string();
    assert_eq!(
        (stands.tasks, stands.ended.as_deref()),
        (vec![one], Some("failed"))
    );

    p.sets(json!({"command": p.once("go", "$WORKROOM_TASK")}));
    p.e.after_finish_again(old, &Value::Null).unwrap();
    // What is gone past is what the line said it waits for: the one that runs. The one that failed is still there.
    // A press on the page as it was a moment ago passes neither.
    let shown = json!({"run": stands_as});
    assert_eq!(p.e.finish_go_on(two, &shown).unwrap_err().status, 409);
    assert_eq!(p.e.finish_run_again(two, &shown).unwrap_err().status, 409);
    let runs = p.e.finish_command(p.project).unwrap().unwrap();
    assert_eq!((runs.tasks, runs.ended), (vec![old], None));
    p.e.finish_go_on(two, &json!({"run": p.view(two)["waits_run"]}))
        .unwrap();
    p.walk();
    assert_eq!(p.state(two), "idle", "it went in though one failed");
    p.opens("go");
    p.wait("it ran", || p.standing(old) == "finished");
}

#[test]
fn a_command_for_several_is_not_run_for_what_was_finished_before_it_was_set() {
    let p = place("fc-set-later", false);
    let one = p.task("a.txt", "2\n");
    p.sets(json!({"command": "false", "group": "true"}));
    p.finish(one).unwrap();
    p.wait("its own failed", || p.standing(one) == "finished");
    p.walk();
    assert_eq!(p.e.finish_rows(p.project).len(), 1);
    // Taken away, nothing is left that a later one would run for.
    p.sets(json!({"command": "", "group": ""}));
    assert!(p.e.finish_rows(p.project).is_empty());
    p.opens("go");
    p.sets(json!({"command": "", "group": p.once("go", "ran for $WORKROOM_TASKS")}));
    p.walk();
    assert!(p.e.finish_command(p.project).unwrap().is_none());

    let two = p.task("b.txt", "2\n");
    p.finish(two).unwrap();
    p.wait("it ran", || !p.wrote().is_empty());
    assert_eq!(p.wrote(), [format!("ran for {two}")]);
}

#[test]
fn a_command_that_a_stop_kept_from_starting_is_told_of() {
    let mut p = place("fc-never-began", false);
    let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
    p.sets(json!({"command": "", "group": p.once("go", "ran for $WORKROOM_TASKS")}));
    // As it stands between the two steps of a start: the project waits for the run, and the run did not begin.
    let run =
        p.e.home
            .join("after-finish")
            .join(format!("p{}-{}", p.project, now()));
    std::fs::create_dir_all(&run).unwrap();
    p.e.finish_waits_for(p.project, true, &[one, two], &run)
        .unwrap();
    let old = std::mem::replace(&mut p.e, open(&p.dir));
    drop(old);
    p.e.after_finish_resume();
    p.e.after_finish_resume();
    let told = |p: &Place, id: i64| {
        let sql = "SELECT id FROM events WHERE task_id = ?1 AND data LIKE '%did not start%'";
        p.e.db(|c| db::rows(c, sql, params![id])).unwrap().len()
    };
    assert_eq!((told(&p, one), told(&p, two)), (1, 1));
    let stands = p.e.finish_command(p.project).unwrap().unwrap();
    assert_eq!(stands.ended.as_deref(), Some("unknown"));

    // One that nothing waits for is told of as well, and once. Not one of days ago, and not one that was told of.
    let (runs, at) = (p.e.home.join("after-finish"), now());
    for name in [
        format!("t{one}-{at}"),
        format!("t{two}-{}", at - 200_000),
        format!("t{two}-{at}"),
    ] {
        std::fs::create_dir_all(runs.join(name)).unwrap();
    }
    std::fs::write(runs.join(format!("t{two}-{at}")).join("result"), "failed").unwrap();
    p.e.after_finish_resume();
    p.e.after_finish_resume();
    assert_eq!((told(&p, one), told(&p, two)), (2, 1));
}
