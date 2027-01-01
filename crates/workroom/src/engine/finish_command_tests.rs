//! What a project's commands after Finish hold up, with a real engine and real commands, in a repository and in a plain
//! folder.

use super::*;
use crate::engine::after_finish::OwnRun;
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
    // Its own command waits for a file of this test's folder: left behind, it would look for it for hours.
    p.over("the second's own command ended", two);
    drop((old, older));
}

/// Workroom was stopped in the middle of saying how a command ended: how it did is known, so nobody has to look.
#[test]
fn an_end_that_was_being_said_at_a_stop_is_said_after_it() {
    for (name, then, goes_on) in [
        ("fc-said-well", "", true),
        ("fc-said-badly", "; exit 3", false),
    ] {
        let mut p = place(name, false);
        let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
        p.sets(json!({"command": p.once("go", "x") + then}));
        p.finish(one).unwrap();
        p.finish(two).unwrap();
        let run = p.e.after_finish_last(one, 0).unwrap();
        std::fs::write(run.join("told"), "").unwrap();
        p.opens("go");
        p.wait("the command to end", || run.join("status").is_file());
        let old = std::mem::replace(&mut p.e, open(&p.dir));
        p.wait("its end is kept", || run.join("result").is_file());
        let sql = "SELECT group_concat(data, ' | ') AS said FROM events WHERE task_id = ?1";
        let row = p.e.db(|c| db::one(c, sql, params![one])).unwrap();
        let said = row.unwrap()["said"].to_string();
        if goes_on {
            assert!(said.contains("ended well (0)"), "{said}");
            p.wait("the second is in", || p.state(two) == "merged");
            // Not left behind, looking for a file of a folder that is gone.
            p.over("the second's own command ended", two);
        } else {
            assert!(
                said.contains("failed after") && said.contains("(exit code 3)"),
                "{said}"
            );
            p.walk();
            let why = p.view(two)["why"].to_string();
            assert!(why.contains("did not go well"), "{why}");
            assert_eq!(p.state(two), "idle");
        }
        drop(old);
    }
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

/// Where the line does not wait for the command that runs once for several.
impl Place {
    fn sets_unwaited(&self, each: &str, group: &str) {
        self.sets(
            json!({"command": each, "next_waits": false, "group": group, "group_waits": false}),
        );
    }

    /// The task's own command ended so many seconds ago.
    fn ended_ago(&self, id: i64, seconds: u64) {
        let run = self.e.after_finish_last(id, 0).unwrap();
        let kept = std::fs::File::options()
            .write(true)
            .open(run.join("result"));
        let then = std::time::SystemTime::now() - Duration::from_secs(seconds);
        kept.unwrap().set_modified(then).unwrap();
    }

    fn group_failed(&self) -> bool {
        let runs = self.e.finish_commands(self.project).unwrap();
        runs.iter().any(|r| r.group && r.ended.is_some())
    }

    fn standings(&self, tasks: &[i64]) -> Vec<&'static str> {
        tasks.iter().map(|t| self.standing(*t)).collect()
    }
}

#[test]
fn what_is_finished_while_the_one_for_several_runs_goes_in_and_has_one_more_run() {
    in_both("fc-free", |p| {
        let first = p.task("a.txt", "2\n");
        let later = [
            p.task("b.txt", "2\n"),
            p.task("c.txt", "2\n"),
            p.task("d.txt", "2\n"),
        ];
        p.sets_unwaited("", &p.once("go", "$WORKROOM_TASKS"));
        p.finish(first).unwrap();
        p.wait("it runs", || {
            p.e.finish_group_runs(p.project).unwrap().is_some()
        });
        for t in later {
            p.finish(t).unwrap();
        }
        p.wait("nobody waits for it", || {
            later.iter().all(|t| p.state(*t) == "merged")
        });
        p.walk();
        // Theirs is still to come, and they say so.
        assert_eq!(p.standings(&later), ["finishing"; 3]);
        let told = |id: i64| {
            let sql = "SELECT id FROM events WHERE task_id = ?1 AND data LIKE '%runs once more afterwards%'";
            p.e.db(|c| db::rows(c, sql, params![id])).unwrap().len()
        };
        assert_eq!(later.map(told), [1; 3]);
        assert_eq!(told(first), 0);
        // Nor does the person start a second one beside it.
        let again = p.e.after_finish_again(first, &json!({"group": true}));
        assert_eq!(again.unwrap_err().status, 409);
        p.opens("go");
        p.wait("two runs", || p.wrote().len() == 2);
        let [a, b, c] = later;
        assert_eq!(p.wrote(), [first.to_string(), format!("{a} {b} {c}")]);
        p.wait("all are finished", || {
            p.standings(&later) == ["finished"; 3] && p.e.finish_rows(p.project).is_empty()
        });
        p.walk();
        assert_eq!(p.wrote().len(), 2, "nothing is left to run for");
    });
}

#[test]
fn one_whose_own_command_takes_long_or_fails_holds_up_no_other() {
    let p = place("fc-slow", false);
    let (slow, bad, quick) = (
        p.task("a.txt", "2\n"),
        p.task("b.txt", "2\n"),
        p.task("c.txt", "2\n"),
    );
    let own = |id: i64, does: &str| format!("[ $WORKROOM_TASK != {id} ] || {{ {does}; }}");
    p.sets_unwaited(
        &format!(
            "{}; {}",
            own(slow, &p.once("slow", "sent $WORKROOM_TASK")),
            own(bad, &format!("[ -e '{}' ]", p.dir.join("mended").display()))
        ),
        &p.once("go", "all $WORKROOM_TASKS"),
    );
    p.opens("go");
    for t in [slow, bad, quick] {
        p.finish(t).unwrap();
    }
    let own_ended = |id: i64| matches!(p.e.after_finish_end_of(id, 0), Some(OwnRun::Ended { .. }));
    p.wait("two of their own ended", || {
        own_ended(bad) && own_ended(quick)
    });
    p.walk();
    assert!(
        p.wrote().is_empty(),
        "the slow one still comes: it is waited for"
    );
    // Not for longer than the person says, counted from when the first was ready and not from its Finish.
    p.set(
        "UPDATE finish_line SET went = went - 5000 WHERE task_id = ?1",
        slow,
    );
    p.walk();
    assert!(p.wrote().is_empty());
    p.sets(json!({"command": p.e.project(p.project).unwrap().after_finish, "group": p.e.project(p.project).unwrap().after_group, "group_minutes": 1}));
    p.ended_ago(quick, 61);
    p.set(
        "UPDATE finish_line SET went = went - 61 WHERE task_id = ?1",
        quick,
    );
    p.wait("it ran for the one that was ready", || {
        p.wrote() == [format!("all {quick}")]
    });
    p.wait("said", || p.standing(quick) == "finished");
    assert_eq!(p.standings(&[slow, bad]), ["finishing", "finished"]);
    // The slow one is in the next, and the one that failed once it was run again.
    p.opens("slow");
    p.wait("the slow one's", || p.wrote().len() == 3);
    assert_eq!(
        p.wrote()[1..],
        [format!("sent {slow}"), format!("all {slow}")]
    );
    p.walk();
    assert_eq!(p.wrote().len(), 3);
    p.opens("mended");
    p.wait("nothing runs", || {
        p.e.finish_group_runs(p.project).unwrap().is_none()
    });
    p.e.after_finish_again(bad, &Value::Null).unwrap();
    p.wait("the one that failed", || p.wrote().len() == 4);
    assert_eq!(p.wrote()[3], format!("all {bad}"));
}

#[test]
fn one_for_several_that_fails_stops_nobody_and_the_next_is_for_its_tasks_too() {
    in_both("fc-owed", |p| {
        let (one, two, three) = (
            p.task("a.txt", "2\n"),
            p.task("b.txt", "2\n"),
            p.task("c.txt", "2\n"),
        );
        let mended = p.dir.join("mended");
        let writes = p.once("go", "$WORKROOM_TASKS");
        p.sets_unwaited(
            "",
            &format!("[ -e '{}' ] || exit 1; {writes}", mended.display()),
        );
        p.opens("go");
        p.finish(one).unwrap();
        p.wait("it failed", || p.group_failed());
        p.walk();
        p.walk();
        let ends = || {
            let said = p.e.record_entries(None, Some("project.after_group_end"), 9);
            said.unwrap()["total"].as_i64()
        };
        assert_eq!(ends(), Some(1), "it is not tried again by itself");
        assert!(matches!(p.e.finish_command(p.project), Ok(None)));
        p.finish(two).unwrap();
        p.wait("the second is in, and its run failed as well", || {
            p.state(two) == "merged" && ends() == Some(2) && p.group_failed()
        });
        assert_eq!(p.e.finish_commands(p.project).unwrap().len(), 1);
        p.opens("mended");
        p.finish(three).unwrap();
        p.wait("one ran well for all three", || {
            p.wrote() == [format!("{one} {two} {three}")]
        });
        p.wait("all are finished", || {
            p.standings(&[one, two, three]) == ["finished"; 3]
        });
        p.wait("nothing is owed", || {
            p.e.finish_commands(p.project).unwrap().is_empty()
        });
    });
}

#[test]
fn a_restart_between_two_for_several_loses_none_and_runs_none_twice() {
    let mut p = place("fc-free-restart", false);
    let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
    p.sets_unwaited("", &p.once("go", "$WORKROOM_TASKS"));
    p.finish(one).unwrap();
    p.wait("it runs", || {
        p.e.finish_group_runs(p.project).unwrap().is_some()
    });
    p.finish(two).unwrap();
    p.wait("the second is in", || p.state(two) == "merged");
    // The one that stops starts nothing any more.
    let ask = crate::engine::restart::Ask {
        now: true,
        ..Default::default()
    };
    let how = crate::engine::restart::How::InPlace;
    p.e.restart_ask(ask, how, 0).unwrap();
    assert!(p.e.starts_no_turns());
    let old = std::mem::replace(&mut p.e, open(&p.dir));
    drop(old);
    p.e.after_finish_resume();
    p.walk();
    assert_eq!(p.standings(&[one, two]), ["finishing"; 2]);
    assert!(p.wrote().is_empty());
    p.opens("go");
    p.wait("each has its run", || p.wrote().len() == 2);
    assert_eq!(p.wrote(), [one.to_string(), two.to_string()]);
    p.wait("both are finished", || {
        p.standings(&[one, two]) == ["finished"; 2]
    });
    p.walk();
    assert_eq!(p.wrote().len(), 2);
}

#[test]
fn a_full_line_does_not_keep_the_one_for_several_from_starting_in_time() {
    let p = place("fc-full-line", false);
    let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
    p.sets(json!({"command": p.once("own", "own $WORKROOM_TASK"), "group": p.once("go", "all $WORKROOM_TASKS"), "group_minutes": 1}));
    p.opens("go");
    p.finish(one).unwrap();
    p.finish(two).unwrap();
    // The first waited its minute out by the time its own command ends; the second stands in line behind it.
    p.wait("the first's own runs", || {
        p.e.after_finish_runs().count() == 1
    });
    p.set(
        "UPDATE finish_line SET went = went - 61 WHERE task_id = ?1",
        one,
    );
    p.held(|| {
        p.opens("own");
        let since = std::time::Instant::now();
        while !matches!(p.e.after_finish_end_of(one, 0), Some(OwnRun::Ended { .. })) {
            assert!(since.elapsed() < Duration::from_secs(60), "it never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
        p.ended_ago(one, 61);
    });
    p.wait("all of it ran", || p.wrote().len() == 4);
    assert_eq!(
        p.wrote(),
        [
            format!("own {one}"),
            format!("all {one}"),
            format!("own {two}"),
            format!("all {two}")
        ]
    );
}

#[test]
fn switching_the_wait_for_the_one_for_several_moves_the_line_and_forgets_nothing() {
    let p = place("fc-switch", false);
    let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
    let mended = p.dir.join("mended");
    let group = format!(
        "[ -e '{}' ] || exit 1; {}",
        mended.display(),
        p.once("go", "$WORKROOM_TASKS")
    );
    p.opens("go");
    p.sets(json!({"command": "", "group": group}));
    p.finish(one).unwrap();
    p.wait("it failed", || p.group_failed());
    assert_eq!(p.finish(two).unwrap()["in_line"], true);
    p.wait("the line says so", || p.view(two)["still"] == true);
    p.opens("mended");
    let bad = json!({"command": "", "group": group, "group_waits": 1});
    assert_eq!(
        p.e.set_after_finish(p.project, &bad).unwrap_err().status,
        400
    );
    let kept = p.e.set_after_finish(
        p.project,
        &json!({"command": "", "group": group, "group_waits": false}),
    );
    assert_eq!(kept.unwrap()["after_group_waits"], "no");
    p.wait("one run for both", || p.wrote() == [format!("{one} {two}")]);
    // An older page says nothing of it: it stays.
    p.sets(json!({"command": "", "group": group, "group_minutes": 3}));
    assert!(!p.e.project(p.project).unwrap().waits_for_group());
}

/// Workroom was stopped after it said how a task's own command ended, and before it kept that.
#[test]
fn an_end_that_was_said_and_not_kept_is_known_after_a_restart() {
    let p = place("fc-said-only", false);
    let run = |name: &str, status: Option<&str>| {
        let run = p.e.home.join("after-finish").join(name);
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(
            run.join("about.json"),
            json!({"command": "true"}).to_string(),
        )
        .unwrap();
        std::fs::write(run.join("told"), "").unwrap();
        if let Some(status) = status {
            std::fs::write(run.join("status"), status).unwrap();
        }
    };
    run("t7-100", Some("0"));
    run("t8-100", Some("3"));
    run("t9-100", None);
    // Of two in one second the later counts.
    run("t7-100-1", Some("0"));
    run("t7-90", Some("5"));
    let well = |id: i64| match p.e.after_finish_end_of(id, 50) {
        Some(OwnRun::Ended { well, .. }) => Some(well),
        _ => None,
    };
    assert_eq!(
        [well(7), well(8), well(9)],
        [None; 3],
        "as it ends, it runs still"
    );
    p.e.after_finish_resume();
    assert_eq!(
        [well(7), well(8), well(9)],
        [Some(true), Some(false), Some(false)]
    );
    assert!(p.e.after_finish_last(7, 0).unwrap().ends_with("t7-100-1"));
    assert!(p.e.after_finish_end_of(7, 101).is_none());
}

/// Such a command ends so each time, and there is nothing to run again.
#[test]
fn one_whose_own_command_cannot_be_judged_is_not_left_out() {
    let p = place("fc-unsure", false);
    let one = p.task("a.txt", "2\n");
    p.sets_unwaited("sh -c 'true | cat; true'", &p.once("go", "$WORKROOM_TASKS"));
    p.opens("go");
    p.finish(one).unwrap();
    p.wait("it ran for it", || p.wrote() == [one.to_string()]);
    let run = p.e.after_finish_last(one, 0).unwrap();
    assert_eq!(
        std::fs::read_to_string(run.join("result")).unwrap(),
        "unsure"
    );
}

#[test]
fn a_task_that_is_taken_up_again_leaves_nothing_owed_for_ever() {
    let p = place("fc-taken-up", false);
    let [one, two, three, four] = ["a.txt", "b.txt", "c.txt", "d.txt"].map(|f| p.task(f, "2\n"));
    let mended = p.dir.join("mended");
    let writes = p.once("go", "$WORKROOM_TASKS");
    p.sets_unwaited(
        "",
        &format!("[ -e '{}' ] || exit 1; {writes}", mended.display()),
    );
    p.opens("go");
    p.held(|| {
        p.finish(one).unwrap();
        p.finish(two).unwrap();
    });
    p.wait("it failed for both", || p.group_failed());
    // The person wrote to it again.
    p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", two);
    p.opens("mended");
    p.finish(three).unwrap();
    p.wait("nothing is owed", || {
        p.wrote().len() == 1 && p.e.finish_commands(p.project).unwrap().is_empty()
    });
    p.finish(four).unwrap();
    p.wait("the next ran", || p.wrote().len() == 2);
    assert_eq!(p.wrote(), [format!("{one} {three}"), four.to_string()]);
}

/// Workroom was stopped just before a task's own command, and was away for days.
#[test]
fn one_whose_own_command_never_began_days_ago_is_told_of_and_holds_up_no_other() {
    let p = place("fc-days", false);
    let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
    p.sets_unwaited("true", &p.once("go", "$WORKROOM_TASKS"));
    p.finish(one).unwrap();
    p.wait("it runs", || {
        p.e.finish_group_runs(p.project).unwrap().is_some()
    });
    p.opens("go");
    p.wait("it ended", || {
        p.standing(one) == "finished" && p.e.finish_rows(p.project).is_empty()
    });
    let (at, runs) = (now() - 200_000, p.e.home.join("after-finish"));
    p.held(|| {
        std::fs::remove_dir_all(&runs).unwrap();
        std::fs::create_dir_all(runs.join(format!("t{one}-{at}"))).unwrap();
        p.set("DELETE FROM events WHERE task_id = ?1", one);
        let sql =
            "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, went) \
                   VALUES (?1, ?2, 1, ?3, 1, 'in', '', ?3)";
        p.e.db(|c| db::exec(c, sql, params![one, p.project, at]))
            .unwrap();
    });
    assert_eq!(p.standing(one), "finishing");
    p.e.after_finish_resume();
    assert_eq!(
        p.standing(one),
        "finished",
        "it is told that it did not start"
    );
    p.finish(two).unwrap();
    p.wait("the other's", || {
        p.wrote() == [one.to_string(), two.to_string()]
    });
}

/// Its new work is what puts the command right, so it does not wait for it, and nobody goes in before it.
#[test]
fn a_task_whose_own_command_failed_is_finished_again_before_the_others() {
    in_both("fc-again", |p| {
        let (one, two) = (p.task("a.txt", "bad\n"), p.task("b.txt", "2\n"));
        p.opens("go");
        p.sets(json!({"command": format!("grep -q good a.txt || exit 1; {}", p.once("go", "$WORKROOM_TASK"))}));
        p.finish(one).unwrap();
        p.over("it failed", one);
        p.finish(two).unwrap();
        p.wait("the line says so", || p.view(two)["still"] == true);
        // Its agent had a turn, or there is nothing to take up again.
        let turn = "INSERT INTO turns (session_id, prompt, state, started_ts) \
                    SELECT id, 'p', 'done', 1 FROM sessions WHERE task_id = ?1";
        p.set(turn, one);
        p.e.reopen(one, "put it right").unwrap();
        p.works(one, "a.txt", "good\n");
        // While its check runs the others still wait.
        p.check(one, "running");
        assert_eq!(p.finish(one).unwrap()["in_line"], true);
        p.walk();
        assert_eq!((p.state(one), p.state(two)), ("idle".into(), "idle".into()));
        let (first, then) = (p.view(one), p.view(two));
        assert_eq!((&first["ahead"], &then["ahead"]), (&json!(0), &json!(0)));
        assert_eq!(
            (&first["still"], &first["waits_for"]),
            (&json!(false), &Value::Null)
        );
        p.set("UPDATE checks SET state = 'passed' WHERE task_id = ?1", one);
        p.wait("both are in", || p.wrote().len() == 2);
        assert_eq!(p.wrote(), [one.to_string(), two.to_string()]);
        p.over("the last command ended", two);
    });
}

/// What was finished before the one that failed goes out only once that is put right, as while the line stands still.
#[test]
fn the_one_for_several_waits_for_a_task_that_comes_again() {
    let p = place("fc-again-group", false);
    let (one, two) = (p.task("b.txt", "2\n"), p.task("a.txt", "bad\n"));
    p.opens("go");
    p.sets(
        json!({"command": "! grep -q bad a.txt", "group": p.once("go", "$WORKROOM_TASKS"), "group_minutes": 1}),
    );
    p.held(|| {
        p.finish(one).unwrap();
        p.finish(two).unwrap();
    });
    p.over("the second's failed", two);
    let turn = "INSERT INTO turns (session_id, prompt, state, started_ts) \
                SELECT id, 'p', 'done', 1 FROM sessions WHERE task_id = ?1";
    p.set(turn, two);
    p.e.reopen(two, "put it right").unwrap();
    p.works(two, "a.txt", "good\n");
    p.check(two, "running");
    p.finish(two).unwrap();
    p.set(
        "UPDATE finish_line SET went = went - 61 WHERE task_id = ?1",
        one,
    );
    p.ended_ago(one, 61);
    p.walk();
    p.walk();
    assert_eq!(p.wrote(), Vec::<String>::new());
    assert!(p.e.finish_group_runs(p.project).unwrap().is_none());
    p.set("UPDATE checks SET state = 'passed' WHERE task_id = ?1", two);
    p.wait("one run for both", || p.wrote() == [format!("{two} {one}")]);
}
