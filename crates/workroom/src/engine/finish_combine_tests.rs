//! Finished work that clashes and is combined for the line, with a real engine over real folders. What its agent does is
//! done here by hand; that it is asked is in the flow check's `finish_combine` part.

use super::*;
use crate::engine::finish_line::tests::{in_both, open, place, Place};

/// One is in, two clashes with it, and three waits behind two. The line is held by a pause.
struct Clash {
    p: Place,
    two: i64,
    three: i64,
}

impl Clash {
    fn new(p: Place) -> Clash {
        let (one, two, three) = (
            p.task("a.txt", "one's\n"),
            p.task("a.txt", "two's\n"),
            p.task("c.txt", "three's\n"),
        );
        p.finish(one).unwrap();
        let c = Clash { p, two, three };
        c.pauses(true);
        // Something goes in now, so both take their places.
        let moving = c.p.e.finish_begin(c.p.project).unwrap();
        c.p.finish(two).unwrap();
        c.p.finish(three).unwrap();
        drop(moving);
        c
    }

    fn pauses(&self, on: bool) {
        let sql = if on {
            "UPDATE projects SET paused_ts = 5 WHERE id = ?1"
        } else {
            "UPDATE projects SET paused_ts = 0 WHERE id = ?1"
        };
        self.p.set(sql, self.p.project);
    }

    /// The line found the clash, and its agent was asked.
    fn asked(&self) {
        self.p.set(
            "UPDATE finish_line SET state = 'combines', kind = 'clash', rounds = 1, \
             why = 'newer work in main changed the same file: a.txt' WHERE task_id = ?1",
            self.two,
        );
        lock(&self.p.e.finish_line.combining).insert(self.two, false);
    }

    /// As [`Clash::asked`], with its one check as `state`. The check is there first: a setting starts a look at the line
    /// of its own, which would find combined work with no check in between.
    fn asked_with_its_check(&self, state: &str) {
        self.p
            .set("DELETE FROM checks WHERE task_id = ?1", self.two);
        self.p.check(self.two, state);
        self.asked();
    }

    fn copy(&self) -> PathBuf {
        self.p.dir.join(format!("home/worktrees/t{}", self.two))
    }

    fn git(&self, args: &[&str]) {
        let mut c = Command::new("git");
        c.current_dir(self.copy())
            .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
            .args(args)
            .output()
            .unwrap();
    }

    /// Its agent put the two together.
    fn combined(&self) {
        self.git(&["merge", "-q", "main"]);
        assert!(worktree::merge_head(&self.copy()).is_some(), "they clash");
        std::fs::write(self.copy().join("a.txt"), "one's and two's\n").unwrap();
        self.git(&["commit", "-qam", "combined"]);
        assert!(worktree::merge_head(&self.copy()).is_none());
    }

    fn goes_in(&self) {
        let body = json!({"goes_in": true});
        self.p.e.set_after_combine(self.p.project, &body).unwrap();
        // The look along the line that follows it is over.
        drop(self.p.e.finish_alone(self.p.project).unwrap());
    }

    fn row(&self) -> Value {
        self.p.e.finish_row(self.two).unwrap_or(Value::Null)
    }

    fn at(&self) -> (String, String) {
        let row = self.row();
        (text(&row, "state").into(), text(&row, "kind").into())
    }

    fn words(&self) -> String {
        text(&self.p.view(self.two), "words").to_string()
    }
}

#[test]
fn combined_work_is_shown_first_and_goes_in_when_it_is_finished_again() {
    in_both("fb-shown", |p| {
        let c = Clash::new(p);
        c.asked();
        c.pauses(false);
        assert_eq!(c.p.e.standing_word(c.two), "line_to_finish");
        assert!(c
            .words()
            .starts_with("In line to finish: its agent combines it with newer work in "));
        // The other passes it meanwhile.
        c.p.set("UPDATE tasks SET state = 'working' WHERE id = ?1", c.two);
        c.p.walk();
        assert_eq!(c.p.state(c.three), "merged");
        assert_eq!(c.at().0, "combines");

        c.p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", c.two);
        c.combined();
        c.p.walk();
        c.p.walk();
        assert_eq!(c.at(), ("left".into(), COMBINED.into()));
        assert!(
            c.words().ends_with(": look at it, then finish it"),
            "{}",
            c.words()
        );
        assert_eq!(c.p.read("a.txt"), "one's\n", "nobody has seen it");
        assert_eq!(c.p.e.standing_word(c.two), "sent_back");
        assert_eq!(c.p.notices(&format!("finish-combined-{}", c.two)), 1);
        assert_eq!(c.p.notices(&format!("finish-left-{}", c.two)), 0);

        c.p.finish(c.two).unwrap();
        assert_eq!(
            (c.p.state(c.two).as_str(), c.p.read("a.txt").as_str()),
            ("merged", "one's and two's\n")
        );
    });
}

#[test]
fn where_the_project_says_so_it_goes_in_by_itself_ahead_of_what_came_later() {
    in_both("fb-alone", |p| {
        let c = Clash::new(p);
        c.goes_in();
        c.asked();
        c.combined();
        c.p.walk();
        // Not from a paused project, and at its old place.
        assert_eq!(c.at().0, "waits");
        assert_eq!(
            (
                c.p.view(c.two)["ahead"].clone(),
                c.p.view(c.three)["ahead"].clone()
            ),
            (json!(0), json!(1))
        );
        c.pauses(false);
        c.p.wait("both are in", || c.p.state(c.three) == "merged");
        assert_eq!(
            (c.p.state(c.two).as_str(), c.p.read("a.txt").as_str()),
            ("merged", "one's and two's\n")
        );
    });
}

#[test]
fn its_check_decides_whether_it_goes_in_alone() {
    let c = Clash::new(place("fb-check", false));
    c.goes_in();
    c.asked();
    c.combined();
    lock(&c.p.e.checking).insert(c.two, None);
    c.p.walk();
    assert_eq!(c.at().0, "combines", "its check is about to begin");
    c.p.check(c.two, "running");
    lock(&c.p.e.checking).remove(&c.two);
    c.p.walk();
    assert_eq!(c.at().0, "combines", "its check runs");
    c.p.set("DELETE FROM checks WHERE task_id = ?1", c.two);
    c.p.check(c.two, "unsure");
    c.p.walk();
    assert_eq!(c.at(), ("left".into(), "check".into()));
    assert!(c.words().contains("not known to have passed"));

    // One that failed is never combined work to finish, whoever decides.
    for alone in [true, false] {
        c.p.e
            .set_after_combine(c.p.project, &json!({"goes_in": alone}))
            .unwrap();
        c.asked_with_its_check("failed");
        c.p.walk();
        assert_eq!(c.at(), ("left".into(), "check".into()));
        assert!(c.words().contains("its check did not pass"));
    }
    // One that is not known to have passed is shown.
    c.asked_with_its_check("unsure");
    c.p.walk();
    assert_eq!(c.at(), ("left".into(), COMBINED.into()));

    c.goes_in();
    c.asked_with_its_check("passed");
    c.p.walk();
    assert_eq!(c.at().0, "waits");
}

#[test]
fn what_was_not_combined_leaves_with_both_reasons() {
    // Its agent ended, and half of it stands in the task's copy.
    let c = Clash::new(place("fb-half", false));
    c.asked();
    c.git(&["merge", "-q", "main"]);
    c.p.walk();
    assert_eq!(c.at(), ("left".into(), "clash".into()));
    assert!(
        c.words().contains("a.txt. Its agent did not combine"),
        "{}",
        c.words()
    );
    assert_eq!(c.p.notices(&format!("finish-left-{}", c.two)), 1);

    // Nothing of it was begun.
    let c = Clash::new(place("fb-none", false));
    c.asked();
    c.p.walk();
    assert_eq!(c.at(), ("left".into(), "clash".into()));

    // Its agent cannot start here: nobody accepted "Before you start". The next one is in all the same.
    in_both("fb-refused", |p| {
        let kind = if p.is_kept() { "choice" } else { "clash" };
        let c = Clash::new(p);
        c.pauses(false);
        c.p.wait("it left, and the next is in", || {
            c.at().0 == "left" && c.p.state(c.three) == "merged"
        });
        assert_eq!(c.at().1, kind);
        assert!(
            c.words().contains("a.txt") && c.words().contains("Its agent could not combine it: "),
            "{}",
            c.words()
        );
        assert_eq!(c.p.read("a.txt"), "one's\n");
    });
}

#[test]
fn one_that_clashes_for_the_third_time_is_the_persons() {
    let c = Clash::new(place("fb-rounds", false));
    c.p.set(
        "UPDATE finish_line SET rounds = 2 WHERE task_id = ?1",
        c.two,
    );
    c.pauses(false);
    c.p.walk();
    assert_eq!(c.at(), ("left".into(), "clash".into()));
    assert!(!c.words().contains("Its agent"), "{}", c.words());
    // Shown and finished again, how often it was combined is still known.
    c.asked();
    c.combined();
    c.p.walk();
    let moving = c.p.e.finish_begin(c.p.project).unwrap();
    c.p.finish(c.two).unwrap();
    drop(moving);
    assert_eq!((c.at().0.as_str(), int(&c.row(), "rounds")), ("waits", 1));
}

#[test]
fn the_person_takes_it_out_or_writes_to_it_while_it_is_combined() {
    let c = Clash::new(place("fb-out", false));
    c.goes_in();
    c.asked();
    c.p.e.finish_out(c.two).unwrap();
    assert_eq!(c.row(), Value::Null);
    c.combined();
    c.pauses(false);
    c.p.wait("the other is in", || c.p.state(c.three) == "merged");
    assert_eq!(c.p.state(c.two), "idle", "it goes in only when finished");

    c.p.finish(c.two).unwrap();
    // The line may be looked along just then.
    c.p.wait("it is in", || c.p.state(c.two) == "merged");
}

#[test]
fn a_restart_finds_what_was_combined_and_asks_again_where_nobody_was_asked() {
    let mut c = Clash::new(place("fb-restart", false));
    c.asked();
    c.combined();
    let old = std::mem::replace(&mut c.p.e, open(&c.p.dir));
    drop(old);
    c.p.walk();
    assert_eq!(c.at(), ("left".into(), COMBINED.into()));

    // Stopped between the two: the row says so, and its agent was not asked. While the project is paused it is not.
    let mut c = Clash::new(place("fb-unasked", false));
    c.asked();
    let old = std::mem::replace(&mut c.p.e, open(&c.p.dir));
    drop(old);
    c.p.walk();
    assert_eq!(c.at().0, "combines");
    c.pauses(false);
    // Asked again, which is refused here.
    c.p.wait("it is asked", || c.at().0 == "left");
    assert!(c.words().contains("Its agent could not combine it: "));
}

#[test]
fn a_command_after_finish_means_combined_work_is_shown() {
    let p = place("fb-command", false);
    let set = |body: Value| p.e.set_after_combine(p.project, &body);
    let kept = || text(&p.e.row("projects", p.project).unwrap(), "after_combine").to_string();
    assert_eq!(kept(), "");
    assert!(set(json!({"goes_in": "yes"})).is_err() && set(json!({})).is_err());
    for command in [
        json!({"command": "true"}),
        json!({"command": "", "group": "true"}),
    ] {
        set(json!({"goes_in": true})).unwrap();
        assert_eq!(kept(), GOES_IN);
        p.e.set_after_finish(p.project, &command).unwrap();
        assert_eq!(kept(), "", "a command was set");
        assert_eq!(set(json!({"goes_in": true})).unwrap_err().status, 409);
        // Taken away, it does not go back by itself.
        p.e.set_after_finish(p.project, &json!({"command": "", "group": ""}))
            .unwrap();
        assert_eq!(kept(), "");
    }
}

/// Combined by its agent, allowed to go in by itself, and it stands in line behind a pause.
fn combined_and_waits(name: &str) -> Clash {
    let c = Clash::new(place(name, false));
    c.goes_in();
    c.asked();
    c.combined();
    c.p.walk();
    assert_eq!(c.at().0, "waits");
    c
}

#[test]
fn a_command_set_while_combined_work_waits_never_runs_on_it_unseen() {
    let c = combined_and_waits("fb-late-command");
    let wrote = c.p.dir.join("wrote");
    let command = format!("cat a.txt >> '{}'", wrote.display());
    c.p.e
        .set_after_finish(c.p.project, &json!({"command": command}))
        .unwrap();
    assert_eq!(
        c.p.e.row("projects", c.p.project).unwrap()["after_combine"],
        ""
    );
    c.pauses(false);
    for _ in 0..40 {
        c.p.e.finish_soon();
        std::thread::sleep(Duration::from_millis(100));
    }
    let ran = std::fs::read_to_string(&wrote).unwrap_or_default();
    assert!(
        c.p.state(c.two) == "idle" && !ran.contains("one's and two's"),
        "nobody saw it: {} and the command outside the sandbox ran on {ran:?}",
        c.p.state(c.two)
    );
}

#[test]
fn show_me_first_holds_for_combined_work_that_waits_already() {
    let c = combined_and_waits("fb-late-shown");
    c.p.e
        .set_after_combine(c.p.project, &json!({"goes_in": false}))
        .unwrap();
    c.pauses(false);
    c.p.walk();
    assert_eq!(c.p.state(c.two), "idle", "it went in unseen");
}

#[test]
fn what_another_turn_did_after_the_combining_is_shown() {
    let c = Clash::new(place("fb-other", false));
    c.goes_in();
    c.asked();
    c.combined();
    c.p.check(c.two, "running");
    c.p.walk();
    assert_eq!(c.at().0, "combines");
    // Another task's agent wrote to it while that check ran, and its agent did what was asked.
    std::fs::write(c.copy().join("b.txt"), "asked for by another agent\n").unwrap();
    c.git(&["commit", "-qam", "something else"]);
    c.p.check(c.two, "passed");
    c.pauses(false);
    c.p.walk();
    assert_eq!(
        c.p.read("b.txt"),
        "one\n",
        "work that is no combining went in unseen"
    );
}

#[test]
fn combined_work_waits_for_the_answer_to_its_agents_question() {
    let c = Clash::new(place("fb-asks", false));
    c.goes_in();
    c.asked();
    c.combined();
    c.p.set(
        "INSERT INTO shares (project_id, task_id, state, by, ts) VALUES (1, ?1, 'asked', 'agent', 1)",
        c.two,
    );
    c.pauses(false);
    c.p.walk();
    assert_eq!(
        c.p.state(c.two),
        "idle",
        "it went in while its agent waits for an answer"
    );
}

#[test]
fn taken_out_before_its_agent_was_asked_it_is_not_asked() {
    let c = Clash::new(place("fb-out-early", false));
    let hash = crate::consent::hash(&c.p.e.facts());
    c.p.e.accept_consent(&hash).unwrap();
    c.p.set(
        "UPDATE finish_line SET state = 'combines', kind = 'clash', rounds = 1, why = 'x' WHERE task_id = ?1",
        c.two,
    );
    let held = c.p.e.starting.of(c.two);
    c.p.e.finish_combine_begins(c.two);
    std::thread::sleep(Duration::from_millis(300));
    assert!(c.p.e.finish_stopped(c.two).unwrap().is_some());
    assert_eq!(c.row(), Value::Null);
    drop(held);
    std::thread::sleep(Duration::from_secs(4));
    assert!(
        worktree::merge_head(&c.copy()).is_none(),
        "the person stopped it, and the update was made and its agent asked: {}",
        json!(c
            .p
            .e
            .db(|d| db::rows(
                d,
                "SELECT data FROM events WHERE task_id = ?1",
                params![c.two]
            ))
            .unwrap())
    );
}

#[test]
fn what_stood_in_its_copy_is_not_combined_work() {
    let c = Clash::new(place("fb-left", false));
    c.asked();
    // Workroom committed what was left in the copy before the update, and was stopped then.
    std::fs::write(c.copy().join("b.txt"), "left\n").unwrap();
    c.git(&["commit", "-qam", "work not yet committed, before an update"]);
    c.p.walk();
    assert_ne!(c.at().1, COMBINED, "{}", c.words());
}

#[test]
fn combined_work_waits_for_the_answer_to_its_workflows_question() {
    let c = Clash::new(place("fb-flow", false));
    c.goes_in();
    c.asked();
    c.combined();
    c.p.set(
        "UPDATE tasks SET flow = '{\"waiting\":\"asked\",\"why\":\"Is this right?\"}' WHERE id = ?1",
        c.two,
    );
    let task = c.p.e.row("tasks", c.two).unwrap();
    assert_eq!(actions::Flow::of(&task).waiting_for_person(), "asked");
    c.pauses(false);
    c.p.walk();
    assert_eq!(
        c.p.state(c.two),
        "idle",
        "it went in past its workflow's question"
    );
}

/// Its task is on a workflow of the person's own from now on, whose version says `parsed`; an empty one cannot be read.
fn on_a_workflow(c: &Clash, parsed: &str) {
    c.p.e
        .db(|d| {
            db::exec(
                d,
                "INSERT OR REPLACE INTO workflow_versions (sha, workflow, text, parsed, created_ts) \
                 VALUES ('v1', 'mine', '', ?1, 1)",
                params![parsed],
            )
        })
        .unwrap();
    c.p.set(
        "UPDATE tasks SET workflow = 'mine', workflow_sha = 'v1' WHERE id = ?1",
        c.two,
    );
}

const NAMED: &str = r#"{"steps": [{"id": "doing", "outcomes": {"combined": "doing"}}]}"#;
const UNNAMED: &str = r#"{"steps": [{"id": "doing", "outcomes": {}}]}"#;

#[test]
fn a_stop_names_combined_work_apart_where_a_reader_is_to_see_it() {
    for (name, parsed, key) in [
        ("fb-stop-named", NAMED, "finish_unread"),
        ("fb-stop-unnamed", UNNAMED, "finish_line"),
    ] {
        let c = Clash::new(place(name, false));
        on_a_workflow(&c, parsed);
        c.asked();
        let answer = c.p.e.stop(c.two).unwrap();
        assert_eq!(answer["stopped"], json!([key]));
    }
}

#[test]
fn combined_work_whose_step_cannot_be_read_stays_out_until_it_can() {
    for (name, parsed) in [("fb-unread-named", NAMED), ("fb-unread-unnamed", UNNAMED)] {
        let c = Clash::new(place(name, false));
        c.goes_in();
        on_a_workflow(&c, "");
        assert!(c.p.e.combined_leads(c.two).is_err(), "not known is not no");
        c.asked();
        c.combined();
        c.p.walk();
        c.p.walk();
        assert_eq!(c.at(), ("combines".into(), "clash".into()));
        let place = c.p.view(c.two);
        assert!(c.words().contains("combined with newer work in main"));
        assert_eq!(place["why"], LEADS_UNREAD);

        on_a_workflow(&c, parsed);
        assert_eq!(
            c.p.e.combined_leads(c.two).ok(),
            Some(parsed == NAMED),
            "{name}"
        );
        c.p.walk();
        let then = if parsed == NAMED {
            ("combines".into(), FOLLOWED.into())
        } else {
            ("waits".into(), COMBINED.into())
        };
        assert_eq!(c.at(), then, "{name}");
    }
}

#[test]
fn a_clash_the_person_settled_while_its_step_could_not_be_read_never_goes_in_by_itself() {
    let c = Clash::new(place("fb-unread-settled", false));
    c.goes_in();
    on_a_workflow(&c, "");
    c.asked();
    c.p.set(
        "UPDATE finish_line SET state = 'left' WHERE task_id = ?1",
        c.two,
    );
    c.combined();
    c.p.held(|| assert!(c.p.e.finish_combines_again(c.two), "it is not dropped"));
    c.p.walk();
    assert_eq!(c.at(), ("combines".into(), SETTLED.into()));
    // Read again, its step names no `combined`: the person sees it, as where that was known at once.
    on_a_workflow(&c, UNNAMED);
    c.p.walk();
    assert_eq!(c.at(), ("left".into(), COMBINED.into()));
}

/// The turns the task had since it was finished, as the record has them.
#[test]
fn only_the_repair_of_its_own_check_may_follow_the_combining() {
    let c = Clash::new(place("fb-turns", false));
    c.asked();
    c.combined();
    std::fs::write(c.copy().join("b.txt"), "repaired\n").unwrap();
    c.git(&["commit", "-qam", "repaired"]);
    let own = |c: &Clash| {
        let head = worktree::head(&c.copy()).unwrap();
        worktree::line_of_work(&c.copy(), text(&c.row(), "seen"), &head).unwrap()
    };
    let shas = own(&c);
    assert_eq!(shas.len(), 2);
    let session = c.p.e.author_session(c.two).unwrap()["id"].as_i64().unwrap();
    let turn = |by: &str, asked: &str, commit: &str| {
        c.p.e
            .db(|d| {
                db::insert(
                    d,
                    "INSERT INTO turns (session_id, prompt, state, started_ts, by, request, commit_sha) \
                     VALUES (?1, ?2, 'done', 1, ?3, ?2, ?4)",
                    params![session, asked, by, commit],
                )
            })
            .unwrap()
    };
    let only = || c.p.e.only_combined(&c.row(), &own(&c));
    assert!(!only(), "no turn of the task made the last commit");
    turn(
        "workroom",
        &format!("{COMBINE_OPENING}main into"),
        &shas[1].0,
    );
    let repair = turn(
        "workroom",
        &format!("{}x`", check_fix::FIX_OPENING),
        &shas[0].0,
    );
    assert!(only());
    // Another agent's message was read in that turn.
    c.p.set(
        "INSERT INTO message_turns (turn_id, chain, hop) VALUES (?1, 1, 1)",
        repair,
    );
    assert!(!only());
    c.p.set("DELETE FROM message_turns WHERE turn_id = ?1", repair);
    turn("person", "And now something else", "");
    assert!(!only());
    c.p.set(
        "UPDATE finish_line SET turn = 1000 WHERE task_id = ?1",
        c.two,
    );
    assert!(!only());
}

/// Workroom ends when the combined work is in, and before what follows a finish is done.
#[test]
fn a_command_set_before_an_unseen_finish_is_brought_to_its_end_is_not_run_for_it() {
    for command in ["command", "group"] {
        let mut c = combined_and_waits(&format!("fb-owed-{command}"));
        c.p.set("DELETE FROM finish_line WHERE task_id = ?1", c.three);
        c.pauses(false);
        c.p.cut("committed", || c.p.walk());
        assert_eq!(c.at(), ("going".into(), COMBINED.into()));
        let wrote = c.p.dir.join("wrote");
        let mut body = json!({"command": "", "group": "", "group_minutes": 1});
        body[command] = json!(format!("cat a.txt > '{}'", wrote.display()));
        c.p.e.set_after_finish(c.p.project, &body).unwrap();
        let old = std::mem::replace(&mut c.p.e, open(&c.p.dir));
        drop(old);
        c.p.wait("it is in", || c.p.state(c.two) == "merged");
        assert_eq!(c.p.read("a.txt"), "one's and two's\n");
        for _ in 0..10 {
            c.p.e.finish_soon();
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(!wrote.exists(), "{command}: it ran on work nobody saw");
    }
}
