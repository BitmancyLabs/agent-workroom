//! The line of finished work, with a real engine over real folders: a repository with git, and a plain folder.

use super::*;
use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[path = "finish_line_fault_tests.rs"]
mod faults;

const SOON: Duration = Duration::from_secs(30);

pub(in crate::engine) struct Place {
    pub(in crate::engine) dir: testdir::TestDir,
    pub(in crate::engine) e: Arc<Engine>,
    pub(in crate::engine) project: i64,
    kept: bool,
}

pub(in crate::engine) fn open(dir: &Path) -> Arc<Engine> {
    crate::engine::tests::engine_in(dir, "")
}

/// What a test does with git itself, in the folder or in the history Workroom keeps of it.
fn git(p: &Place, args: &[&str]) -> String {
    let mut c = Command::new("git");
    c.current_dir(p.folder());
    if p.kept {
        c.arg("--git-dir")
            .arg(p.dir.join("history.git"))
            .arg("--work-tree")
            .arg(p.folder());
    }
    let out = c
        .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
        .args(args)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

pub(in crate::engine) fn place(name: &str, kept: bool) -> Place {
    let dir = testdir::TestDir::new("wr", name);
    let folder = dir.join("project");
    std::fs::create_dir(&folder).unwrap();
    for f in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(folder.join(f), "one\n").unwrap();
    }
    let history = dir.join("history.git");
    if !kept {
        for args in [&["init", "-q", "-b", "main"][..], &["add", "-A"]] {
            let ran = Command::new("git").current_dir(&folder).args(args).status();
            assert!(ran.unwrap().success());
        }
        worktree::commit_all(&folder, "first", "test").unwrap();
    } else {
        worktree::start_history(&folder, &history, "first").unwrap();
    }
    let e = open(&dir);
    let project = e
        .db(|c| {
            let kept_in = history.to_string_lossy();
            let new = project_folder::New {
                name: "p",
                folder: &folder.to_string_lossy(),
                base_branch: "main",
                history: if kept { &kept_in } else { "" },
                kind: "",
            };
            project_folder::add(c, &new)
        })
        .unwrap();
    Place {
        dir,
        e,
        project,
        kept,
    }
}

impl Place {
    pub(in crate::engine) fn is_kept(&self) -> bool {
        self.kept
    }

    fn folder(&self) -> PathBuf {
        self.dir.join("project")
    }

    pub(in crate::engine) fn read(&self, f: &str) -> String {
        std::fs::read_to_string(self.folder().join(f)).unwrap_or_default()
    }

    /// A task at rest whose work writes `text` to `file`.
    pub(in crate::engine) fn task(&self, file: &str, text: &str) -> i64 {
        let id = self
            .e
            .db(|c| {
                // On its workflow as every task is: one that is on none is of an earlier version, and the next start
                // changes the database for it, which it refuses while the engine that was stopped still writes.
                let t = db::insert(
                    c,
                    "INSERT INTO tasks (project_id, title, prompt, state, created_ts, workflow, workflow_sha, step, visits) \
                     SELECT ?1, 't', 'p', 'idle', 1, workflow, sha, 'doing', '{\"doing\":1,\"todo\":1}' \
                     FROM workflow_versions WHERE workflow = ?2",
                    params![self.project, crate::workflows::BUILTIN],
                )?;
                db::insert(
                    c,
                    "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, 'author', 'claude', 'idle', 1)",
                    params![t],
                )?;
                // Its workflow too: a database that needs nothing more is opened again without a copy of it, which
                // the engine that is still there would write into.
                db::migrate(c)?;
                Ok(t)
            })
            .unwrap();
        let wt = self.dir.join(format!("home/worktrees/t{id}"));
        let branch = format!("task/t{id}");
        let base = worktree::worktree_add(&self.folder(), &wt, &branch, "main").unwrap();
        self.e
            .db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET branch = ?1, worktree = ?2, base_sha = ?3 WHERE id = ?4",
                    params![branch, wt.to_string_lossy(), base, id],
                )
            })
            .unwrap();
        self.works(id, file, text);
        id
    }

    pub(in crate::engine) fn works(&self, id: i64, file: &str, text: &str) {
        let wt = self.dir.join(format!("home/worktrees/t{id}"));
        std::fs::write(wt.join(file), text).unwrap();
        worktree::commit_all(&wt, "work", "agent").unwrap();
    }

    /// Turns on a task of accounts with ids of their own: two of Claude Code, one of a program of the settings' own, one
    /// that is removed after its turn, and Antigravity's own login.
    pub(in crate::engine) fn accounts_work(&self, id: i64) {
        let wt = self.dir.join(format!("home/worktrees/t{id}"));
        let accounts = [
            ("customer-x", AgentKind::Claude),
            ("customer-y", AgentKind::Claude),
            ("customer-own", AgentKind::Acp),
        ];
        let accounts = accounts.map(|(id, kind)| agent::accounts::Account {
            id: id.into(),
            kind,
            label: "The customer".into(),
            login_dir: None,
            program: None,
            server: None,
            acp: Default::default(),
        });
        Arc::make_mut(&mut lock(&self.e.agents).1).accounts = accounts.into();
        for by in [
            "customer-x",
            "customer-y",
            "customer-own",
            "customer-gone",
            "antigravity",
        ] {
            std::fs::write(wt.join("d.txt"), by.replace("customer", "by")).unwrap();
            worktree::commit_all(&wt, "work", by).unwrap().unwrap();
        }
    }

    /// Who is named at the start of each such line in `log`, whole commits of the project after [`Place::accounts_work`].
    pub(in crate::engine) fn named(log: &str, line: &str) -> Vec<String> {
        assert!(!log.to_lowercase().contains("customer"), "{log}");
        log.lines()
            .filter_map(|l| l.trim().strip_prefix(line))
            .map(|l| l.split(['<', '(']).next().unwrap().trim().to_string())
            .collect()
    }

    pub(in crate::engine) fn finish(&self, id: i64) -> R<Value> {
        let wt = self.dir.join(format!("home/worktrees/t{id}"));
        let head = worktree::head(&wt).unwrap_or_else(|_| "0".repeat(40));
        self.e.merge(id, Some(&head), None, "")
    }

    /// Until nobody is at the line: what a look did can be seen before that look is over. It only watches, as asking
    /// for the line makes the one at it look once more.
    fn until_free(&self) {
        let since = std::time::Instant::now();
        while !self.e.finish_is_free(self.project) {
            assert!(since.elapsed() < SOON, "the line is never free");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A Finish with nobody at the line, so that it goes in at once; pressed during a look, it waits for the next one.
    fn finish_at_once(&self, id: i64) {
        self.until_free();
        let done = self.finish(id).unwrap();
        assert!(done["merge_commit"].is_string(), "{done} {}", self.now());
    }

    pub(in crate::engine) fn state(&self, id: i64) -> String {
        text(&self.e.row("tasks", id).unwrap(), "state").to_string()
    }

    pub(in crate::engine) fn view(&self, id: i64) -> Value {
        self.e.finish_view().remove(&id).unwrap_or(Value::Null)
    }

    /// What each task was told last, for a test that waited in vain.
    fn now(&self) -> String {
        let sql = "SELECT t.id, t.state, (SELECT group_concat(data, ' | ') FROM events WHERE task_id = t.id) AS said, \
                   (SELECT group_concat(state || ' ' || why) FROM checks WHERE task_id = t.id) AS checks FROM tasks t";
        json!(self.e.db(|c| db::rows(c, sql, [])).unwrap_or_default()).to_string()
    }

    /// The commits that say a task's work went in.
    fn went_in(&self, id: i64) -> usize {
        let all = git(self, &["log", "--first-parent", "--format=%s", "main"]);
        let mark = format!("Merge task T{id}:");
        all.lines().filter(|l| l.starts_with(&mark)).count()
    }

    pub(in crate::engine) fn wait(&self, what: &str, done: impl Fn() -> bool) {
        let since = std::time::Instant::now();
        while !done() {
            assert!(
                since.elapsed() < SOON,
                "{what}: {:?} {}",
                self.e.finish_rows(self.project),
                self.now()
            );
            self.e.finish_soon();
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The line, with nobody else at it.
    fn alone(&self) -> Moving {
        let since = std::time::Instant::now();
        loop {
            self.until_free();
            if let Some(m) = self.e.finish_begin(self.project) {
                return m;
            }
            assert!(since.elapsed() < SOON, "the line is never free");
        }
    }

    /// One look at the line, whole, with nobody else at it, as `finish_soon` has it.
    pub(in crate::engine) fn walk(&self) {
        let _moving = self.alone();
        self.e.finish_walk(self.project);
    }

    /// `does` with nobody looking along the line meanwhile.
    pub(in crate::engine) fn held(&self, does: impl FnOnce()) {
        let _moving = self.alone();
        does();
    }

    /// Workroom ends at `at`: in what `does` does, or in a look of its own beside that, which may be there first. It moves
    /// no line after that; the next one is a new engine over the same folders.
    pub(in crate::engine) fn cut(&self, at: &'static str, does: impl FnOnce()) {
        *lock(&self.e.finish_line.cut) = at;
        let _ = catch_unwind(AssertUnwindSafe(does));
        // Somebody at the line then goes on with it a moment later.
        self.wait("it was cut", || *lock(&self.e.finish_line.ended));
    }

    pub(in crate::engine) fn set(&self, sql: &str, id: i64) {
        self.e.db(|c| db::exec(c, sql, params![id])).unwrap();
    }

    pub(in crate::engine) fn check(&self, id: i64, state: &str) {
        let head =
            worktree::head(&self.dir.join(format!("home/worktrees/t{id}"))).unwrap_or_default();
        self.e
            .db(|c| {
                db::insert(
                    c,
                    "INSERT INTO checks (task_id, project_id, head, command, by, state, why, started_ts) \
                     VALUES (?1, ?2, ?3, 'x', 'workroom', ?4, ?5, 1)",
                    params![id, self.project, head, state, if state == "error" { check::CUT_BY_A_STOP } else { "" }],
                )
            })
            .unwrap();
    }

    pub(in crate::engine) fn notices(&self, key: &str) -> usize {
        let sql = "SELECT id FROM notices WHERE key LIKE ?1 || '%'";
        self.e.db(|c| db::rows(c, sql, params![key])).unwrap().len()
    }
}

/// The same in a repository and in a plain folder.
pub(in crate::engine) fn in_both(name: &str, test: impl Fn(Place)) {
    test(place(name, false));
    test(place(&format!("{name}-kept"), true));
}

#[test]
fn an_accounts_id_is_not_in_the_commit_of_a_finish() {
    let p = place("fl-account", false);
    let t = p.task("a.txt", "two\n");
    p.accounts_work(t);
    let wt = p.dir.join(format!("home/worktrees/t{t}"));
    std::fs::write(wt.join("e.txt"), "theirs\n").unwrap();
    git(&p, &["-C", &wt.to_string_lossy(), "add", "-A"]);
    let sam = "--author=Sam Else <sam@example.invalid>";
    let args = ["-C", &wt.to_string_lossy(), "commit", "-qm", "mine", sam];
    git(&p, &args);
    p.finish_at_once(t);
    let log = git(&p, &["log", "-1", "--format=fuller"]);
    assert_eq!(
        Place::named(&log, "Co-Authored-By: "),
        ["Agent", "Claude Code", "Antigravity CLI", "Sam Else"],
        "{log}"
    );
    assert!(log.contains("Sam Else <sam@example.invalid>"), "{log}");
}

#[test]
fn with_nothing_ahead_a_finish_goes_in_at_once_and_leaves_nothing_in_the_line() {
    in_both("fl-alone", |p| {
        let t = p.task("a.txt", "two\n");
        let done = p.finish(t).unwrap();
        assert!(done["merge_commit"].is_string() && done["in_line"].is_null());
        assert_eq!(
            (p.state(t).as_str(), p.read("a.txt")),
            ("merged", "two\n".into())
        );
        assert!(p.e.finish_rows(p.project).is_empty());
        // A clash is refused as ever, with what the page asks then, and nothing stays of it either.
        let (one, two) = (p.task("b.txt", "x\n"), p.task("b.txt", "y\n"));
        p.finish(one).unwrap();
        let no = p.finish(two).unwrap_err();
        let api = no.api.unwrap();
        assert!(api["combine"].is_object() || api["both_changed"].is_array());
        assert!(p.e.finish_rows(p.project).is_empty());
        assert_eq!(p.state(two), "idle");
    });
}

/// The clock and the end of every turn look along the line. One of them just as the person finishes a task does not take it
/// from them: its work is in when Finish is answered, and not "in line" with nothing ahead.
#[test]
fn a_look_at_the_line_as_a_task_is_finished_leaves_it_to_the_person() {
    in_both("fl-looked-at", |p| {
        *lock(&p.e.finish_line.looked_at) = true;
        for text in ["two\n", "three\n"] {
            let t = p.task("a.txt", text);
            let done = p.finish(t).unwrap();
            assert!(done["merge_commit"].is_string(), "{done}");
            assert_eq!(
                (p.state(t).as_str(), p.read("a.txt")),
                ("merged", text.into())
            );
        }
        // While another one is at the line it waits, and goes in from there.
        let t = p.task("b.txt", "two\n");
        let moving = p.e.finish_begin(p.project).unwrap();
        assert_eq!(p.finish(t).unwrap()["in_line"], true);
        drop(moving);
        p.wait("it is in", || p.state(t) == "merged");
    });
}

/// Whoever waits for the line does not keep the one at it there: each look that was asked for meanwhile is one more.
#[test]
fn a_slow_look_is_over_also_while_somebody_waits_for_the_line() {
    let p = place("fl-slow-look", false);
    let mut moving = p.e.finish_begin(p.project).unwrap();
    // As `finish_soon` looks, each time for longer than anybody waits between two asks.
    let looks = std::thread::spawn(move || {
        let mut looks = 1;
        loop {
            std::thread::sleep(Duration::from_millis(500));
            if moving.over() || looks == 20 {
                return looks;
            }
            looks += 1;
        }
    });
    assert!(p.e.finish_alone(p.project).is_ok());
    assert_eq!(looks.join().unwrap(), 1);
}

#[test]
fn three_finished_at_once_go_in_in_order_and_the_one_that_clashes_is_passed() {
    in_both("fl-three", |p| {
        let (one, two, three) = (
            p.task("a.txt", "one's\n"),
            p.task("a.txt", "two's\n"),
            p.task("c.txt", "three's\n"),
        );
        // Something goes in now.
        let moving = p.e.finish_begin(p.project).unwrap();
        for (t, ahead) in [(one, 0), (two, 1), (three, 2)] {
            let said = p.finish(t).unwrap();
            assert_eq!(said["in_line"], true);
            assert_eq!(p.view(t)["ahead"], ahead);
        }
        assert_eq!(p.view(three)["words"], "In line to finish: 2 ahead of it");
        assert_eq!(p.e.standing_word(three), "line_to_finish");
        let run = |t| p.e.finish_row(t).map(|r| int(&r, "run"));
        assert!(
            run(one).is_some() && run(one) == run(three),
            "one run of the line"
        );
        drop(moving);
        p.wait("the third is in", || p.state(three) == "merged");
        assert_eq!(
            (p.state(one), p.state(two)),
            ("merged".into(), "idle".into())
        );
        assert_eq!(
            (p.read("a.txt"), p.read("c.txt")),
            ("one's\n".into(), "three's\n".into())
        );
        // Its agent is to combine it, which cannot start here (`finish_combine.rs`).
        p.wait("it left", || p.view(two)["state"] == "left");
        let left = p.view(two);
        assert_eq!(left["kind"], if p.kept { "choice" } else { "clash" });
        let words = text(&left, "words");
        assert!(
            words.starts_with("Left the line: ")
                && words.contains("a.txt")
                && !words.contains("nothing changed"),
            "{words}"
        );
        assert_eq!(p.e.standing_word(two), "sent_back");
        assert_eq!(p.notices(&format!("finish-left-{two}")), 1);
        // The run is over: nobody waits, and only the one that waits for the person is kept.
        p.wait("the run is over", || p.e.finish_rows(p.project).len() == 1);
        // In git, both went in with no update and no new commit of their own.
        assert_eq!(
            (p.went_in(one), p.went_in(two), p.went_in(three)),
            (1, 0, 1)
        );
    });
}

#[test]
fn projects_do_not_wait_for_each_other() {
    let p = place("fl-projects", false);
    let other = p.dir.join("other");
    std::fs::create_dir(&other).unwrap();
    let id =
        p.e.db(|c| project_folder::for_a_test(c, "q", &other.to_string_lossy()))
            .unwrap();
    let _here = p.e.finish_begin(p.project).unwrap();
    assert!(p.e.finish_begin(p.project).is_none());
    assert!(p.e.finish_begin(id).is_some());
}

#[test]
fn the_person_lets_one_go_first_and_takes_one_out() {
    let p = place("fl-moves", false);
    let tasks = [
        p.task("a.txt", "2\n"),
        p.task("b.txt", "2\n"),
        p.task("c.txt", "2\n"),
    ];
    let moving = p.e.finish_begin(p.project).unwrap();
    for t in tasks {
        p.finish(t).unwrap();
    }
    p.e.finish_first(tasks[2]).unwrap();
    assert_eq!(p.view(tasks[2])["words"], "In line to finish: it is next");
    assert_eq!(p.view(tasks[0])["ahead"], 1);
    p.e.finish_out(tasks[1]).unwrap();
    assert!(p.view(tasks[1]).is_null());
    assert_eq!(p.e.finish_out(tasks[1]).unwrap_err().status, 409);
    drop(moving);
    p.wait("two are in", || p.state(tasks[0]) == "merged");
    let log = git(&p, &["log", "--format=%s", "-2"]);
    let order: Vec<&str> = log.lines().collect();
    assert!(
        order[1].starts_with(&format!("Merge task T{}:", tasks[2])),
        "{log}"
    );
    assert_eq!((p.state(tasks[1]), p.went_in(tasks[1])), ("idle".into(), 0));
}

#[test]
fn work_that_changed_or_was_written_to_or_stopped_leaves_and_a_discarded_task_too() {
    let p = place("fl-leaves", false);
    let moving = p.e.finish_begin(p.project).unwrap();
    let new = |f: &str| {
        let t = p.task(f, "2\n");
        p.finish(t).unwrap();
        t
    };
    let (written, stopped, gone, changed) =
        (new("a.txt"), new("b.txt"), new("c.txt"), new("d.txt"));
    p.e.finish_written_to(written);
    let answer = p.e.stop(stopped).unwrap();
    assert_eq!(answer, json!({"ok": true, "stopped": ["finish_line"]}));
    assert_eq!(
        p.e.stop(stopped).unwrap_err().status,
        409,
        "as with nothing to stop"
    );
    p.e.discard(gone).unwrap();
    for t in [written, stopped, gone] {
        assert!(p.e.finish_row(t).is_none());
    }
    p.works(changed, "d.txt", "not read\n");
    drop(moving);
    p.wait("it left", || p.view(changed)["state"] == "left");
    assert_eq!(p.view(changed)["words"], "Left the line: its work changed");
    for t in [written, stopped, gone, changed] {
        assert_eq!(p.went_in(t), 0);
    }
    assert_eq!(p.read("d.txt"), "");
    // Finished again as it is now, it goes in.
    p.finish_at_once(changed);
    assert_eq!(p.read("d.txt"), "not read\n");
}

#[test]
fn a_paused_projects_line_stands_still_and_goes_on_after_it() {
    let p = place("fl-pause", false);
    let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
    let moving = p.e.finish_begin(p.project).unwrap();
    p.finish(one).unwrap();
    p.finish(two).unwrap();
    p.e.pause_project(p.project, &json!({})).unwrap();
    drop(moving);
    p.walk();
    assert_eq!(
        (p.went_in(one), p.view(two)["ahead"].as_u64()),
        (0, Some(1))
    );
    assert_eq!(
        p.view(two)["why"],
        "The line stands still while the project is paused"
    );
    p.e.pause_project(p.project, &json!({"paused": false}))
        .unwrap();
    p.wait("both are in", || p.state(two) == "merged");
    assert_eq!(p.state(one), "merged");
}

#[test]
fn a_check_that_runs_is_waited_for_and_others_pass() {
    let p = place("fl-check", false);
    let ends = "UPDATE checks SET state = 'passed' WHERE task_id = ?1";
    let fails = "UPDATE checks SET state = 'failed' WHERE task_id = ?1";
    let (passes, bad, other) = (
        p.task("a.txt", "2\n"),
        p.task("b.txt", "2\n"),
        p.task("c.txt", "2\n"),
    );
    for t in [passes, bad] {
        p.check(t, "running");
        assert_eq!(p.finish(t).unwrap()["in_line"], true);
        assert_eq!(p.view(t)["words"], "In line to finish: waits for its check");
    }
    // Nobody who could go is ahead of it.
    p.finish_at_once(other);
    p.set(ends, passes);
    p.wait("it passed", || p.state(passes) == "merged");
    p.set(fails, bad);
    p.wait("it failed", || p.view(bad)["state"] == "left");
    assert_eq!(
        p.view(bad)["words"],
        "Left the line: its check did not pass"
    );
    assert_eq!(p.e.standing_word(bad), "check_failed");
    // Known to have failed, it is the person's to finish all the same.
    p.finish_at_once(bad);
}

/// A check that ends without an error and is not known to have passed: whoever finished the task has not seen that.
#[test]
fn a_check_that_ends_unsure_sends_the_work_back_and_the_person_decides() {
    let p = place("fl-check-unsure", false);
    let t = p.task("a.txt", "2\n");
    p.check(t, "running");
    p.finish(t).unwrap();
    p.set("UPDATE checks SET state = 'unsure' WHERE task_id = ?1", t);
    p.wait("it left", || p.view(t)["state"] == "left");
    assert_eq!(
        p.view(t)["words"],
        "Left the line: its check is not known to have passed"
    );
    assert_eq!(p.went_in(t), 0);
    p.finish_at_once(t);
}

/// A check that its step stopped, having no need of it any more, says nothing of the work: it does not let it in.
#[test]
fn a_check_that_its_step_stopped_lets_nothing_in() {
    let p = place("fl-check-stopped", false);
    let t = p.task("a.txt", "2\n");
    p.check(t, "running");
    p.finish(t).unwrap();
    p.set("UPDATE checks SET state = 'stopped' WHERE task_id = ?1", t);
    // One is run for it then, which this project cannot: it has no check command.
    p.wait("it left", || p.view(t)["state"] == "left");
    assert_eq!(p.went_in(t), 0);
    let words = p.view(t)["words"].to_string();
    assert!(words.contains("its check could not run again"), "{words}");
}

/// The check fails at any moment while the line is looked along: its work never goes in.
#[test]
fn a_check_that_fails_while_the_line_is_looked_at_keeps_the_work_out() {
    let p = place("fl-check-race", false);
    for n in 0..25 {
        let t = p.task(&format!("f{n}.txt"), "2\n");
        p.check(t, "running");
        p.finish(t).unwrap();
        std::thread::scope(|s| {
            s.spawn(|| (0..20).for_each(|_| p.e.finish_soon()));
            std::thread::sleep(Duration::from_micros(300 * n));
            p.set("UPDATE checks SET state = 'failed' WHERE task_id = ?1", t);
        });
        p.wait("it left", || p.view(t)["state"] == "left");
        assert_eq!(p.went_in(t), 0);
    }
}

/// Where the project's check waits for Finish, only a check of the very commit that was finished lets it in: no quick
/// check does, whatever it said, and no check of earlier work.
#[test]
fn where_the_check_waits_for_finish_work_goes_in_only_with_a_check_of_its_very_commit() {
    let p = place("fl-check-at-finish", false);
    let when = |when: &str| {
        p.set(
            &project_folder::set(
                &format!("check_command = 'x', quick_check = 'q', check_when = '{when}'"),
                1,
            ),
            p.project,
        );
    };
    let t = p.task("a.txt", "2\n");
    let wt = p.dir.join(format!("home/worktrees/t{t}"));
    // Each time it goes into the line anew.
    let stands = || {
        let head = worktree::head(&wt).unwrap();
        p.e.finish_put_back(t);
        let project = p.e.row("projects", p.project).unwrap();
        p.e.finish_put(t, &project, &head, None, "").unwrap();
        p.e.finish_check(&p.e.finish_row(t).unwrap())
    };
    let quick = |state: &str| {
        let head = worktree::head(&wt).unwrap();
        p.e.db(|c| {
            db::exec(
                c,
                "INSERT INTO quick_checks (task_id, head, command, state, started_ts) VALUES (?1, ?2, 'q', ?3, 1)",
                params![t, head, state],
            )
        })
        .unwrap();
    };
    let _alone = p.alone();
    // As ever for the other two: work that no check has seen goes in.
    for other in ["", "turn", "asked"] {
        when(other);
        assert_eq!(stands(), Check::Fine, "{other}");
    }
    when("finish");
    assert_eq!(stands(), Check::Needed);
    for state in ["running", "nothing", "found"] {
        quick(state);
        assert_eq!(stands(), Check::Needed, "a quick check: {state}");
    }
    assert_eq!(
        p.e.finish_held(&p.e.finish_row(t).unwrap()).as_deref(),
        Some("waits for its check")
    );
    p.check(t, "passed");
    assert_eq!(stands(), Check::Fine);
    assert!(
        p.e.quick_standing(t).is_null(),
        "all of it is checked: that is what is told"
    );
    p.works(t, "a.txt", "3\n");
    assert_eq!(stands(), Check::Needed, "a new commit needs another");
    // One that was ended before it said anything is none. One that failed is the person's to look past.
    p.check(t, "error");
    assert_eq!(stands(), Check::Needed);
    p.set(
        "UPDATE checks SET why = 'a person stopped it' WHERE task_id = ?1",
        t,
    );
    assert_eq!(stands(), Check::Needed);
    // Nor is one that its step stopped: what the quick check said is still what is told.
    p.check(t, "stopped");
    assert_eq!(stands(), Check::Needed);
    assert!(!p.e.quick_standing(t).is_null());
    p.check(t, "failed");
    assert_eq!(stands(), Check::Fine);
    // The project has another check now.
    p.set("UPDATE checks SET command = 'old' WHERE task_id = ?1", t);
    assert_eq!(stands(), Check::Needed);
    // Its quick check goes, with the task that made it say: the check is asked for all the same.
    p.set(&project_folder::set("quick_check = ''", 1), p.project);
    assert_eq!(stands(), Check::Needed);
    let head = worktree::head(&wt).unwrap();
    let project = p.e.row("projects", p.project).unwrap();
    assert!(p.e.finish_checks_first(t, &project, &head));
    // What cannot be read, or is worked at, is not known: that is not "nothing to check".
    p.set("UPDATE tasks SET state = 'working' WHERE id = ?1", t);
    assert_eq!(
        p.e.finish_check(&p.e.finish_row(t).unwrap()),
        Check::Unknown
    );
    p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", t);
    let (link, aside) = (wt.join(".git"), wt.join("git-aside"));
    std::fs::rename(&link, &aside).unwrap();
    std::fs::write(&link, "gitdir: /nowhere\n").unwrap();
    let row = p.e.finish_row(t).unwrap();
    assert_eq!(p.e.finish_check(&row), Check::Unknown);
    p.e.finish_walk(p.project);
    assert_eq!(p.view(t)["state"], "waits", "{}", p.view(t));
    assert!(text(&p.view(t), "words").contains("cannot be read now"));
    std::fs::rename(&aside, &link).unwrap();
    assert_eq!(p.e.finish_check(&row), Check::Needed);
    // Work that changes nothing has nothing to check.
    p.works(t, "a.txt", "one\n");
    assert_eq!(stands(), Check::Fine);
}

/// A check that ends badly between the question of Finish and the Finish: the person was not told, so nothing goes in and
/// nothing stands in the line. Asked anew, they are told, and it is theirs to look past.
#[test]
fn a_check_that_failed_since_the_question_refuses_the_finish() {
    in_both("fl-told", |p| {
        // As the request comes: first what was shown is held to, then the work goes in.
        let sends = |t: i64, checked: Value| {
            let head = p.e.diff_to_finish(t).unwrap()["head"].clone();
            p.e.finish_shown(t, &json!({"head": head, "checked": checked}))
        };
        let ends = |t: i64, state: &str, why: &str| {
            let sql = format!("UPDATE checks SET state = '{state}', why = '{why}' WHERE id = (SELECT MAX(id) FROM checks WHERE task_id = ?1)");
            p.set(&sql, t);
        };
        let t = p.task("a.txt", "2\n");
        assert_eq!(p.e.diff_to_finish(t).unwrap()["checked"], 0);
        for (state, why, words) in [
            ("failed", "", "its check did not pass"),
            ("unsure", "", "its check is not known to have passed"),
            ("error", "no room", "its check could not run: no room"),
        ] {
            p.check(t, "running");
            let asked = p.e.diff_to_finish(t).unwrap();
            assert!(asked["not_passed"].is_null(), "{asked}");
            let told = asked["checked"].clone();
            assert!(sends(t, told.clone()).is_ok(), "it still runs");
            ends(t, state, why);
            let no = sends(t, told).unwrap_err();
            assert_eq!(no.status, 409);
            assert!(no.text.contains(words), "{}", no.text);
            assert_eq!((p.went_in(t), p.view(t)), (0, Value::Null));
            // Without a number, and with one that is too high: as ever.
            assert!(sends(t, Value::Null).is_ok());
            assert!(sends(t, json!(i64::MAX)).is_ok());
            let now = p.e.diff_to_finish(t).unwrap();
            assert_eq!(now["not_passed"]["state"], state);
            assert!(sends(t, now["checked"].clone()).is_ok(), "{state}");
        }
        // One that passed, or was stopped, is nothing they had to be told.
        for (state, why) in [("passed", ""), ("stopped", ""), ("error", check::STOPPED)] {
            p.check(t, "running");
            let told = p.e.diff_to_finish(t).unwrap()["checked"].clone();
            ends(t, state, why);
            assert!(sends(t, told).is_ok(), "{state} {why}");
        }
        // A task that stands in the line keeps its place: the line sends it back.
        p.check(t, "running");
        let told = p.e.diff_to_finish(t).unwrap()["checked"].clone();
        p.held(|| {
            assert_eq!(p.finish(t).unwrap()["in_line"], true);
            ends(t, "failed", "");
            assert!(sends(t, told).is_ok());
        });
        p.wait("it left", || p.view(t)["state"] == "left");
    });
}

/// Finish pressed again after the check failed and before the line looked: nobody has been told of the failure, so it is
/// not looked past. Whatever says when the project's check runs.
#[test]
fn a_failure_is_known_only_once_the_task_has_left_the_line() {
    for when in ["turn", "asked", "finish"] {
        let p = place(&format!("fl-twice-{when}"), false);
        p.set(
            &project_folder::set(
                &format!("check_command = 'x', quick_check = 'q', check_when = '{when}'"),
                1,
            ),
            p.project,
        );
        let t = p.task("a.txt", "2\n");
        p.check(t, "running");
        p.held(|| {
            assert_eq!(p.finish(t).unwrap()["in_line"], true);
            p.set("UPDATE checks SET state = 'failed' WHERE task_id = ?1", t);
            for _ in 0..2 {
                assert_eq!(p.finish(t).unwrap()["in_line"], true, "{when}");
            }
        });
        // And with nobody at the line, where a Finish goes in at once.
        assert!(p.finish(t).unwrap()["merge_commit"].is_null(), "{when}");
        p.wait("it left", || p.view(t)["state"] == "left");
        assert_eq!(p.went_in(t), 0, "{when}");
        p.finish_at_once(t);
    }
}

/// What the quick check found can be sent to the agent beside a full check of the same work that was stopped, as its step
/// had no need of it: that one says nothing. One that came to an end is what counts.
#[test]
fn what_a_quick_check_found_is_sent_beside_a_check_that_was_stopped() {
    for (state, refused) in [("passed", true), ("stopped", false)] {
        let p = place(&format!("fl-send-{state}"), false);
        let t = p.task("a.txt", "2\n");
        let head = worktree::head(&p.dir.join(format!("home/worktrees/t{t}"))).unwrap();
        p.e.db(|c| {
            db::exec(
                c,
                "INSERT INTO quick_checks (task_id, head, command, state, started_ts) VALUES (?1, ?2, 'q', 'found', 1)",
                params![t, head],
            )
        })
        .unwrap();
        p.check(t, state);
        let said = p.e.send_check_to_agent(t).err().map(|e| e.text);
        let no_failure = said.as_deref() == Some("the task's last check did not fail");
        assert_eq!(no_failure, refused, "{state}: {said:?}");
    }
}

/// A work copy that cannot be read keeps its task's place for a while, as that may be over soon, and not for good.
#[test]
fn a_work_copy_that_cannot_be_read_for_good_leaves_the_line_and_says_what() {
    let p = place("fl-unread", false);
    p.set(
        &project_folder::set(
            "check_command = 'x', quick_check = 'q', check_when = 'finish'",
            1,
        ),
        p.project,
    );
    let t = p.task("a.txt", "2\n");
    let wt = p.dir.join(format!("home/worktrees/t{t}"));
    let (link, aside) = (wt.join(".git"), wt.join("git-aside"));
    let holds = |d| *lock(&p.e.finish_line.unread_holds) = Some(d);
    p.held(|| {
        let project = p.e.row("projects", p.project).unwrap();
        let head = worktree::head(&wt).unwrap();
        p.e.finish_put(t, &project, &head, None, "").unwrap();
        std::fs::rename(&link, &aside).unwrap();
        std::fs::write(&link, "gitdir: /nowhere\n").unwrap();
        for _ in 0..2 {
            p.e.finish_walk(p.project);
            assert_eq!(p.view(t)["state"], "waits", "{}", p.view(t));
        }
        // Another cause for not knowing begins the count anew.
        p.set("UPDATE tasks SET state = 'working' WHERE id = ?1", t);
        p.e.finish_walk(p.project);
        assert!(lock(&p.e.finish_line.unread).is_empty());
        p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", t);
        holds(Duration::ZERO);
        p.e.finish_walk(p.project);
    });
    let words = text(&p.view(t), "words").to_string();
    assert_eq!(p.view(t)["state"], "left", "{words}");
    assert!(
        // What git says after that is its own, and not the same in every version of it.
        words.starts_with(
            "Left the line: its work copy could not be read for 5 minutes: git rev-parse failed: "
        ),
        "{words}"
    );
    assert_eq!(p.went_in(t), 0);
}

/// A check that cannot be started: the answer to Finish says that the work was sent back, and not that it waits.
#[test]
fn a_finish_whose_check_cannot_be_started_says_only_that_it_left() {
    let p = place("fl-no-start", false);
    p.set(
        &project_folder::set(
            "check_command = 'x', quick_check = 'q', check_when = 'finish'",
            1,
        ),
        p.project,
    );
    let t = p.task("a.txt", "2\n");
    // Its agent is offered no more, and no other one's sandbox takes the check.
    p.set("UPDATE tasks SET kind = 'gone' WHERE id = ?1", t);
    p.until_free();
    let said = p.finish(t).unwrap();
    let words = text(&said["finish_line"], "words");
    assert!(
        said["in_line"] == false
            && words.starts_with("Left the line: its check could not run: ")
            && !words.contains("waits"),
        "{said}"
    );
    assert_eq!(p.went_in(t), 0);
    // Known by now, it is the person's to finish all the same.
    p.finish_at_once(t);
}

/// Nobody mended work that was combined and whose check could not start; and what a quick check found is told first.
#[test]
fn what_kept_a_finish_out_is_said_of_the_commit_it_was_about() {
    let p = place("fl-kept-out", false);
    let columns = "check_command = 'x', quick_check = 'q', check_when = 'finish'";
    p.set(&project_folder::set(columns, 1), p.project);
    let t = p.task("a.txt", "2\n");
    p.check(t, "passed");
    p.set("UPDATE tasks SET head_sha = 'both' WHERE id = ?1", t);
    let row = json!({"task_id": t, "state": "combines", "seen": "old"});
    p.set(
        "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, choices) \
         VALUES (?1, 1, 1, 1, 1, 'combines', 'old', '')",
        t,
    );
    let why = "combined, but its check could not run: gone";
    p.e.finish_leaves(&row, why, "check");
    let said = p.e.task_status(t, 0).unwrap();
    assert_eq!(said["kept_out"], json!({"why": why, "mended": false}));
    // Its workflow has it: the line's row is gone.
    p.e.finish_closed(t);
    assert_eq!(p.e.standing_word(t), "sent_back");
    p.set(
        "INSERT INTO quick_checks (task_id, head, command, state, started_ts) VALUES (?1, 'both', 'q', 'found', 1)",
        t,
    );
    assert_eq!(p.e.standing_word(t), "quick_check_found");
}

#[test]
fn a_check_a_restart_cut_is_no_failed_check() {
    let p = place("fl-check-cut", false);
    let t = p.task("a.txt", "2\n");
    p.check(t, "running");
    p.finish(t).unwrap();
    p.set(
        "UPDATE checks SET state = 'error', why = 'Workroom ended while it ran' WHERE task_id = ?1",
        t,
    );
    assert_eq!(p.e.finish_check(&p.e.finish_row(t).unwrap()), Check::Cut);
    // It runs again; this project has no check to run any more, and the task says so.
    p.wait("it left", || p.view(t)["state"] == "left");
    let words = p.view(t)["words"].to_string();
    assert!(words.contains("could not run again"), "{words}");
}

#[test]
fn an_edit_of_the_persons_own_in_the_way_stops_the_line_once_and_it_goes_on_by_itself() {
    let p = place("fl-edit", false);
    let (one, two) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
    std::fs::write(p.folder().join("a.txt"), "mine\n").unwrap();
    // With nothing ahead it is refused as ever.
    assert_eq!(p.finish(one).unwrap_err().status, 409);
    let moving = p.e.finish_begin(p.project).unwrap();
    p.finish(one).unwrap();
    p.finish(two).unwrap();
    drop(moving);
    p.wait("it stands still", || p.view(one)["still"] == true);
    for _ in 0..3 {
        p.walk();
    }
    let why = p.view(one)["why"].to_string();
    assert!(
        why.contains("a.txt") && why.contains("the line goes on by itself"),
        "{why}"
    );
    assert_eq!(p.view(two)["why"], "The line stands still");
    let said = "SELECT id FROM events WHERE task_id = ?1 AND data LIKE '%The line stands still%'";
    assert_eq!(
        p.e.db(|c| db::rows(c, said, params![one])).unwrap().len(),
        1
    );
    assert_eq!(p.notices("finish-still-"), 1);
    assert_eq!(p.read("a.txt"), "mine\n");
    std::fs::write(p.folder().join("a.txt"), "one\n").unwrap();
    p.wait("both are in", || p.state(two) == "merged");
    assert_eq!(p.read("a.txt"), "2\n");
}

#[test]
fn a_plain_folders_own_edits_are_saved_first_and_stop_nothing() {
    let p = place("fl-edit-kept", true);
    let t = p.task("a.txt", "2\n");
    std::fs::write(p.folder().join("b.txt"), "mine\n").unwrap();
    p.finish(t).unwrap();
    assert_eq!(
        (p.read("a.txt"), p.read("b.txt")),
        ("2\n".into(), "mine\n".into())
    );
}

#[test]
fn a_choice_between_two_versions_holds_only_for_the_versions_that_were_seen() {
    let p = place("fl-choice", true);
    let (one, two) = (p.task("a.txt", "one's\n"), p.task("b.txt", "two's\n"));
    std::fs::write(p.folder().join("a.txt"), "mine\n").unwrap();
    std::fs::write(p.folder().join("b.txt"), "mine\n").unwrap();
    let head = |t: i64| worktree::head(&p.dir.join(format!("home/worktrees/t{t}"))).unwrap();
    // Refused and saved: these are the versions the person chooses from.
    for t in [one, two] {
        assert!(p.finish(t).unwrap_err().api.unwrap()["both_changed"].is_array());
    }
    let moving = p.e.finish_begin(p.project).unwrap();
    for (t, f) in [(one, "a.txt"), (two, "b.txt")] {
        let choices = json!({f: "agent"});
        p.e.merge(t, Some(&head(t)), Some(&choices), "").unwrap();
    }
    std::fs::write(p.folder().join("b.txt"), "mine again\n").unwrap();
    drop(moving);
    p.wait("the second left", || p.view(two)["state"] == "left");
    assert_eq!(
        (p.state(one), p.read("a.txt")),
        ("merged".into(), "one's\n".into())
    );
    assert_eq!(
        (p.view(two)["kind"].as_str(), p.read("b.txt")),
        (Some("choice"), "mine again\n".into())
    );
    // The bell asks until they choose again, not until the work is in.
    let unread = || {
        let sql = "SELECT id FROM notices WHERE task_id = ?1 AND read_ts = 0";
        p.e.db(|c| db::rows(c, sql, params![two])).unwrap().len()
    };
    p.wait("the bell to say so", || unread() == 1);
    // It says so in the middle of a look, and a Finish pressed during one waits for the next.
    p.until_free();
    assert!(p.finish(two).unwrap_err().api.unwrap()["both_changed"].is_array());
    let _moving = p.e.finish_begin(p.project).unwrap();
    let choices = json!({"b.txt": "agent"});
    p.e.merge(two, Some(&head(two)), Some(&choices), "")
        .unwrap();
    assert_eq!((p.state(two), unread()), ("idle".into(), 0));
}

/// Workroom ends at `at` while `t` goes in; then it starts again over the same data.
fn stop_at(p: &mut Place, t: i64, at: &'static str) {
    p.cut(at, || drop(p.finish(t)));
    assert_eq!(p.e.finish_row(t).unwrap()["state"], "going", "{at}");
    // Its command after Finish is still to start: whoever waits for the task is not told that it is over.
    if p.state(t) == "merged" {
        assert_eq!(p.e.standing_word(t), "finishing", "{at}");
    }
}

#[test]
fn a_stop_at_any_point_of_going_in_puts_the_work_in_once_and_runs_what_follows_once() {
    for (n, at) in [
        "before",
        "committed",
        "tidied",
        "recorded",
        "merged",
        "told",
    ]
    .into_iter()
    .enumerate()
    {
        for kept in [false, true] {
            let mut p = place(&format!("fl-stop-{n}-{kept}"), kept);
            let ran = p.dir.join("ran");
            p.e.db(|c| {
                db::exec(
                    c,
                    &project_folder::set("after_finish = ?1", 2),
                    params![format!("echo x >> '{}'", ran.display()), p.project],
                )
            })
            .unwrap();
            let (t, next) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
            // A check of its built something.
            let wt = p.dir.join(format!("home/worktrees/t{t}"));
            let checked = worktree::head(&wt).unwrap();
            let (key, holds) = (format!("t{t}"), check::Holds::Earlier);
            p.e.check_copy(&key, &wt, &checked, holds).unwrap();
            stop_at(&mut p, t, at);
            // One more waits behind it.
            p.e.finish_put(
                next,
                &p.e.row("projects", p.project).unwrap(),
                &worktree::head(&p.dir.join(format!("home/worktrees/t{next}"))).unwrap(),
                None,
                "",
            )
            .unwrap();
            p.e = open(&p.dir);
            let known = p.state(t);
            assert_eq!(
                known,
                if at == "before" { "idle" } else { "merged" },
                "{at} {kept}"
            );
            p.wait("both are in", || {
                p.state(next) == "merged" && p.state(t) == "merged"
            });
            assert_eq!((p.went_in(t), p.went_in(next)), (1, 1), "{at} {kept}");
            // What it built is there for the next, but not where nobody knows any more what the person chose of it.
            let seed = p.dir.join(format!("home/check-copies/k{}", p.project));
            assert_eq!(seed.is_dir(), at != "committed" || !kept, "{at} {kept}");
            assert_eq!(
                (p.read("a.txt"), p.read("b.txt")),
                ("2\n".into(), "2\n".into())
            );
            let merges = p.e.record_entries(Some(t), Some("task.merge"), 9).unwrap();
            assert_eq!(merges["total"], 1, "{at} {kept}");
            let times = || {
                std::fs::read_to_string(&ran)
                    .unwrap_or_default()
                    .lines()
                    .count()
            };
            p.wait("the command after Finish of both", || times() == 2);
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(times(), 2, "{at} {kept}");
            p.wait("the run is over", || p.e.finish_rows(p.project).is_empty());
        }
    }
}

/// At a start the command after Finish of one may be over at once, and who watches it looks along the line.
#[test]
fn what_a_start_brings_to_its_end_is_left_to_who_is_at_the_line() {
    let p = place("fl-start-held", false);
    let t = p.task("a.txt", "2\n");
    p.held(|| {
        assert_eq!(p.finish(t).unwrap()["in_line"], true);
        p.set(
            "UPDATE finish_line SET state = 'going' WHERE task_id = ?1",
            t,
        );
        p.e.finish_after_restart(&p.e.left_by_stop().unwrap().finishes);
        assert_eq!(p.e.finish_row(t).unwrap()["state"], "going");
    });
    p.e.finish_after_restart(&p.e.left_by_stop().unwrap().finishes);
    p.e.finish_soon();
    p.wait("it is in", || p.state(t) == "merged");
    assert_eq!(p.went_in(t), 1);
}

/// The project's command after Finish writes a line into the file this gives.
fn after_finish_writes(p: &Place) -> PathBuf {
    let ran = p.dir.join("ran");
    let set = project_folder::set("after_finish = ?1", 2);
    let command = format!("echo x >> '{}'", ran.display());
    p.e.db(|c| db::exec(c, &set, params![command, p.project]))
        .unwrap();
    ran
}

/// A disk that comes and goes: a look may find the project's folder away as it reads the task's copy, and there a moment
/// later.
#[test]
fn a_project_folder_that_comes_back_during_a_look_leaves_nobody_out() {
    let p = place("fl-flaps", false);
    let t = p.task("a.txt", "2\n");
    p.check(t, "running");
    p.finish(t).unwrap();
    let row = p.e.finish_row(t).unwrap();
    let project = p.e.row("projects", p.project).unwrap();
    let moving = p.alone();
    p.set("UPDATE checks SET state = 'passed' WHERE task_id = ?1", t);
    let (folder, away) = (p.folder(), p.dir.join("away"));
    let over = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                for (from, to) in [(&folder, &away), (&away, &folder)] {
                    std::fs::rename(from, to).unwrap();
                    std::thread::sleep(Duration::from_millis(3));
                }
            }
        });
        for _ in 0..200 {
            let _ = p.e.finish_next(&project);
        }
        over.store(true, Ordering::Relaxed);
    });
    let now = p.e.finish_row(t).unwrap();
    assert_eq!((&now["state"], &now["why"]), (&row["state"], &row["why"]));
    drop(moving);
    p.wait("it is in", || p.state(t) == "merged");
}

/// The project's folder is on a disk that is not there when Workroom starts again, or its history was written anew.
#[test]
fn a_stop_with_the_projects_folder_away_at_the_next_start_leaves_out_nothing_that_follows() {
    for (n, at) in ["committed", "tidied", "recorded", "merged", "told"]
        .into_iter()
        .enumerate()
    {
        in_both(&format!("fl-away-{n}"), |mut p| {
            let ran = after_finish_writes(&p);
            let times = || {
                let all = std::fs::read_to_string(&ran).unwrap_or_default();
                all.lines().count()
            };
            let (t, next) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
            stop_at(&mut p, t, at);
            p.e.finish_put(
                next,
                &p.e.row("projects", p.project).unwrap(),
                &worktree::head(&p.dir.join(format!("home/worktrees/t{next}"))).unwrap(),
                None,
                "",
            )
            .unwrap();
            let began = usize::from(at == "told");
            p.wait("the command that began", || times() == began);
            let away = p.dir.join("away");
            std::fs::rename(p.folder(), &away).unwrap();
            p.e = open(&p.dir);
            if at == "told" {
                p.wait("the end of its command is kept", || {
                    matches!(p.e.finish_command(p.project), Ok(None))
                });
            }
            for _ in 0..3 {
                p.walk();
            }
            // Nobody goes in, nothing runs, and the task is not told to be over.
            assert_eq!((times(), p.state(next).as_str()), (began, "idle"), "{at}");
            let (word, why) = (p.e.standing_word(t), p.view(t)["why"].to_string());
            if at == "told" {
                // Its command ran, so nothing of it waits for the folder.
                assert_eq!(p.view(t), Value::Null, "{at}");
                assert_eq!(p.notices("finish-owed-"), 0, "{at}");
            } else if at == "merged" {
                assert_eq!(word, "finishing", "{at}");
                assert!(why.contains("cannot be read now"), "{at} {why}");
                assert_eq!(p.notices("finish-owed-"), 1, "{at}: said once");
            } else {
                // Nothing says for certain yet that it is in.
                assert_eq!(word, "line_to_finish", "{at}");
                assert!(why.contains("Workroom looks again by itself"), "{at} {why}");
                // Finished once more, it is not put in a second time, and nothing else is promised.
                assert_eq!(p.finish(t).unwrap()["in_line"], true, "{at}");
                assert!(!p.now().contains("when its turn comes"), "{}", p.now());
            }
            // The one that waits did not change, though its own copy may not be readable either.
            let view = p.view(next);
            assert_eq!(view["state"], "waits", "{at}");
            if at == "told" {
                let why = text(&view, "why");
                assert!(why.contains("the project's folder"), "{at} {why}");
                assert!(why.contains("cannot be read now"), "{at} {why}");
            }
            std::fs::rename(&away, p.folder()).unwrap();
            p.wait("both are in", || {
                p.state(next) == "merged" && p.state(t) == "merged"
            });
            assert_eq!((p.went_in(t), p.went_in(next)), (1, 1), "{at}");
            p.wait("the command after Finish of both", || times() == 2);
            p.wait("the run is over", || p.e.finish_rows(p.project).is_empty());
            assert_eq!(times(), 2, "{at}");
            assert_eq!(p.e.standing_word(t), "finished", "{at}");
            let merges = p.e.record_entries(Some(t), Some("task.merge"), 9).unwrap();
            assert_eq!(merges["total"], 1, "{at}");
        });
    }
}

const ANEW: &str =
    "UPDATE finish_line SET tip = '1234567890123456789012345678901234567890' WHERE task_id = ?1";

#[test]
fn work_known_to_be_in_needs_no_look_from_where_the_project_was() {
    in_both("fl-anew", |mut p| {
        let ran = after_finish_writes(&p);
        let t = p.task("a.txt", "2\n");
        stop_at(&mut p, t, "merged");
        p.set(ANEW, t);
        p.e = open(&p.dir);
        p.wait("the command after Finish", || ran.is_file());
        p.wait("the run is over", || p.e.finish_rows(p.project).is_empty());
    });
}

#[test]
fn work_marked_as_in_whose_commit_was_written_anew_has_its_command_run() {
    in_both("fl-reworded", |mut p| {
        let ran = after_finish_writes(&p);
        let t = p.task("a.txt", "2\n");
        stop_at(&mut p, t, "merged");
        git(&p, &["commit", "--amend", "-q", "-m", "in my own words"]);
        assert_eq!(p.went_in(t), 0);
        p.e = open(&p.dir);
        p.wait("the command after Finish", || ran.is_file());
        p.wait("the run is over", || p.e.finish_rows(p.project).is_empty());
        assert_eq!(
            (p.state(t), p.read("a.txt")),
            ("merged".into(), "2\n".into())
        );
    });
}

#[test]
fn no_command_runs_by_itself_for_work_the_person_took_back_out_of_the_project() {
    for how in ["reset", "more", "anew"] {
        let mut p = place(&format!("fl-reset-{how}"), false);
        let (ran, all) = (after_finish_writes(&p), p.dir.join("all"));
        let set = project_folder::set("after_group = ?1", 2);
        let command = format!("echo x >> '{}'", all.display());
        p.e.db(|c| db::exec(c, &set, params![command, p.project]))
            .unwrap();
        let t = p.task("a.txt", "2\n");
        stop_at(&mut p, t, "merged");
        git(&p, &["reset", "-q", "--hard", "HEAD~1"]);
        match how {
            "more" => drop(git(&p, &["commit", "-q", "--allow-empty", "-m", "another"])),
            "anew" => p.set(ANEW, t),
            _ => {}
        }
        p.e = open(&p.dir);
        p.wait("the run is over", || p.e.finish_rows(p.project).is_empty());
        let said = p.now().replace('\\', "");
        assert!(said.contains(r#""after_finish":"failed""#), "{said}");
        assert!(
            p.now().contains("is not there as it went in"),
            "{}",
            p.now()
        );
        assert_eq!((ran.exists(), p.read("a.txt")), (false, "one\n".into()));
        // That for all that was finished together ran, as it is for more than this one.
        p.wait("the command for all of them", || all.is_file());
        // The person's to say.
        p.wait("it runs again", || {
            p.e.after_finish_again(t, &json!({})).is_ok()
        });
        p.wait("the command after Finish", || ran.is_file());
    }
}

/// A plain folder gets no commit for a task without a change of its own.
#[test]
fn a_stop_after_a_task_that_changed_nothing_has_its_command_run_too() {
    in_both("fl-nothing-new", |mut p| {
        let ran = after_finish_writes(&p);
        let t = p.task("a.txt", "one\n");
        stop_at(&mut p, t, "merged");
        p.e = open(&p.dir);
        p.wait("the command after Finish", || ran.is_file());
        p.wait("the run is over", || p.e.finish_rows(p.project).is_empty());
        assert!(!p.now().contains("as it went in"), "{}", p.now());
    });
}

#[test]
fn work_that_is_in_cannot_be_taken_back_out_while_its_command_waits_for_the_folder() {
    let mut p = place("fl-undo", true);
    let ran = after_finish_writes(&p);
    let t = p.task("a.txt", "2\n");
    stop_at(&mut p, t, "merged");
    let away = p.dir.join("away");
    std::fs::rename(p.folder(), &away).unwrap();
    p.e = open(&p.dir);
    p.walk();
    let alone = p.e.finish_alone(p.project).unwrap();
    std::fs::rename(&away, p.folder()).unwrap();
    for refused in [
        p.e.unkeep(t).unwrap_err(),
        p.e.after_finish_again(t, &json!({})).unwrap_err(),
    ] {
        assert_eq!(refused.status, 409);
        assert!(
            refused.text.contains("still bringing its finish"),
            "{}",
            refused.text
        );
    }
    drop(alone);
    p.wait("the command after Finish", || ran.is_file());
    p.wait("the run is over", || p.e.finish_rows(p.project).is_empty());
    assert_eq!(
        (p.state(t), p.read("a.txt")),
        ("merged".into(), "2\n".into())
    );
    p.e.unkeep(t).unwrap();
    assert_eq!(
        (p.state(t), p.read("a.txt")),
        ("idle".into(), "one\n".into())
    );
}

/// Combined work that went in by itself, where the project no longer lets such work in.
#[test]
fn combined_work_is_looked_for_before_it_is_said_not_to_have_gone_in() {
    in_both("fl-combined-away", |mut p| {
        let t = p.task("a.txt", "2\n");
        stop_at(&mut p, t, "committed");
        p.set(
            "UPDATE finish_line SET kind = 'combined' WHERE task_id = ?1",
            t,
        );
        let away = p.dir.join("away");
        std::fs::rename(p.folder(), &away).unwrap();
        p.e = open(&p.dir);
        p.walk();
        assert_eq!(p.view(t)["state"], "waits", "{}", p.now());
        std::fs::rename(&away, p.folder()).unwrap();
        p.wait("it is in", || p.state(t) == "merged");
        assert_eq!(p.went_in(t), 1);
    });
}

/// One finished before and reopened holds the commit of then, which says nothing of what is finished now.
#[test]
fn the_commit_of_an_earlier_finish_never_stands_for_a_later_one() {
    in_both("fl-earlier", |mut p| {
        let t = p.task("a.txt", "2\n");
        stop_at(&mut p, t, "committed");
        p.set(ANEW, t);
        p.set(
            "UPDATE tasks SET merge_sha = 'before', \
             head_sha = (SELECT seen FROM finish_line WHERE task_id = tasks.id) WHERE id = ?1",
            t,
        );
        p.e = open(&p.dir);
        p.walk();
        let view = p.view(t);
        assert_eq!(
            (&view["state"], &view["still"]),
            (&json!("waits"), &json!(true))
        );
        assert_eq!(p.state(t), "idle");
        // Whether it is in is the person's to say; what they are told to do does it.
        assert!(text(&view, "why").contains("finish it again"), "{view}");
        p.e.finish_out(t).unwrap();
        p.finish_at_once(t);
    });
}

/// What git leaves when the program that finishes is ended between staging the change and committing it.
fn staged(p: &Place, t: i64) {
    let seen = text(&p.e.finish_row(t).unwrap(), "seen").to_string();
    let how: &[&str] = if p.kept {
        &["merge", "--no-ff", "--no-commit"]
    } else {
        &["merge", "--squash", "--no-commit"]
    };
    git(p, &[how, &[seen.as_str()]].concat());
    assert_eq!(p.read("a.txt"), "2\n");
}

#[test]
fn a_change_that_was_only_staged_is_taken_back_and_goes_in_once() {
    in_both("fl-staged", |mut p| {
        let t = p.task("a.txt", "2\n");
        stop_at(&mut p, t, "before");
        staged(&p, t);
        p.e = open(&p.dir);
        assert_eq!((p.read("a.txt").as_str(), p.went_in(t)), ("one\n", 0));
        p.wait("it is in", || p.state(t) == "merged");
        assert_eq!((p.read("a.txt").as_str(), p.went_in(t)), ("2\n", 1));
    });
}

#[test]
fn an_edit_in_what_was_staged_is_never_taken_back_and_the_line_asks() {
    in_both("fl-unsure", |mut p| {
        let (t, next) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
        stop_at(&mut p, t, "before");
        staged(&p, t);
        std::fs::write(p.folder().join("a.txt"), "mine\n").unwrap();
        p.e = open(&p.dir);
        assert_eq!(p.finish(next).unwrap()["in_line"], true);
        for _ in 0..3 {
            p.walk();
        }
        let view = p.view(t);
        assert_eq!((&view["still"], &view["cut"]), (&json!(true), &json!(true)));
        assert!(
            text(&view, "why").contains("Nothing was taken back"),
            "{view}"
        );
        assert_eq!(
            (p.read("a.txt").as_str(), p.went_in(t), p.went_in(next)),
            ("mine\n", 0, 0)
        );
        // The person says so: their edit is kept beside, and the line goes on.
        p.e.finish_take_back(t).unwrap();
        p.wait("both are in", || p.state(next) == "merged");
        assert_eq!((p.read("a.txt").as_str(), p.went_in(t)), ("2\n", 1));
        assert_eq!(p.read("a (as it was at the restart).txt"), "mine\n");
        assert_eq!(p.e.finish_take_back(t).unwrap_err().status, 409);
    });
}

#[test]
fn a_restart_keeps_every_place() {
    let mut p = place("fl-restart", false);
    let tasks = [
        p.task("a.txt", "2\n"),
        p.task("b.txt", "2\n"),
        p.task("c.txt", "2\n"),
    ];
    let moving = p.e.finish_begin(p.project).unwrap();
    for t in tasks {
        p.finish(t).unwrap();
    }
    p.e.finish_first(tasks[2]).unwrap();
    let places = |p: &Place| -> Vec<Value> {
        let rows = p.e.finish_rows(p.project);
        rows.iter()
            .map(|r| json!([r["task_id"], r["state"], r["run"]]))
            .collect()
    };
    let before = places(&p);
    assert_eq!(before[0][0], tasks[2]);
    let new = open(&p.dir);
    let old = std::mem::replace(&mut p.e, new);
    let _still = p.e.finish_begin(p.project);
    assert_eq!(places(&p), before);
    drop(_still);
    p.wait("all are in", || {
        tasks.iter().all(|t| p.state(*t) == "merged")
    });
    drop((moving, old));
}

/// Only the person's own requests put work in the line or move it: nothing an agent's tool, a workflow or a message
/// runs calls these. A new caller belongs in the API's routes, or this rule is broken.
#[test]
fn nothing_but_the_persons_requests_finishes_work_or_moves_the_line() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let acts = [
        "finish_first(",
        "finish_go_on(",
        "finish_run_again(",
        "finish_out(",
        "finish_take_back(",
        "finish_or_wait(",
        "engine.merge(",
        "self.merge(",
        "engine.set_after_combine(",
        // What sends it online, or takes it back from there (`finish_pull.rs`).
        "set_finish_by(",
        "pull_take_back(",
        "pull_send(",
        "pull_rules_again(",
        "pull_merge_by_itself(",
        // Closing a task that changed nothing (`done.rs`).
        "nothing_to_finish(",
        "end_unchanged(",
        "mark_done(",
    ];
    let mut callers = BTreeSet::new();
    let mut look = vec![src.clone()];
    while let Some(dir) = look.pop() {
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
            if f.is_dir() {
                look.push(f);
                continue;
            }
            let Ok(code) = std::fs::read_to_string(&f) else {
                continue;
            };
            for a in acts {
                let calls = code.lines().any(|l| {
                    l.contains(a) && !l.contains("fn ") && !l.trim_start().starts_with("//")
                });
                if calls {
                    let name = f.strip_prefix(&src).unwrap().to_string_lossy().into_owned();
                    callers.insert(format!("{name} {a}"));
                }
            }
        }
    }
    let tests = [
        "pull_text_tests.rs",
        "pull_key_tests.rs",
        "finish_line_tests.rs",
        "finished_tests.rs",
        "finish_line_fault_tests.rs",
        "finish_command_tests.rs",
        "finish_combine_tests.rs",
        "finish_pull_tests.rs",
        "pull_rules_tests.rs",
        "pull_failed_tests.rs",
    ];
    callers.retain(|c| !tests.iter().any(|t| c.contains(t)));
    let want = [
        "api/routes.rs end_unchanged(",
        "api/routes.rs engine.merge(",
        "api/routes.rs engine.set_after_combine(",
        "api/routes.rs finish_first(",
        "api/routes.rs finish_go_on(",
        "api/routes.rs finish_out(",
        "api/routes.rs finish_run_again(",
        "api/routes.rs finish_take_back(",
        "api/routes.rs nothing_to_finish(",
        "api/routes.rs pull_rules_again(",
        "api/routes.rs pull_take_back(",
        "api/routes.rs set_finish_by(",
        // Their workflow's last step, the person's request, and the coordinator's `end_task`. They close, and
        // `closing_a_task_has_no_call_that_brings_work_in` holds that closing never brings work in.
        "engine/actions/closing.rs mark_done(",
        "engine/done.rs mark_done(",
        // Only in the task's turn in the line, where the person's Finish put it.
        "engine/finish_pull.rs pull_send(",
        "engine/leads.rs mark_done(",
        // Only where the row of that Finish says that GitHub merges it.
        "engine/pull_rules.rs pull_merge_by_itself(",
        "engine/tasks.rs finish_or_wait(",
    ];
    assert_eq!(callers.iter().map(String::as_str).collect::<Vec<_>>(), want);
}

/// Closing a task that changed nothing is another act than finishing one: no line of it calls what brings work into the
/// project, or has the line of finished work looked along, which would bring in the next one's.
#[test]
fn closing_a_task_has_no_call_that_brings_work_in() {
    let read = |f: &str| {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/engine");
        std::fs::read_to_string(src.join(f)).unwrap()
    };
    let part = |code: &str, from: &str| {
        let at = code.find(from).unwrap_or_else(|| panic!("no {from}"));
        let rest = &code[at..];
        rest[..rest.find("\n    }\n").unwrap()].to_string()
    };
    let closing = [
        read("done.rs"),
        read("actions/closing.rs"),
        part(&read("finish_line.rs"), "fn finish_closed("),
        part(&read("leads.rs"), "fn lead_end("),
    ]
    .concat();
    for call in [
        ".merge(",
        "worktree::merge(",
        "keep_work(",
        "merge_seen(",
        "merge_repo(",
        "went_in(",
        "finish_or_wait(",
        "finish_goes(",
        "finish_walk(",
        "finish_soon(",
        "finish_let_go(",
    ] {
        let found = closing
            .lines()
            .find(|l| l.contains(call) && !l.trim_start().starts_with("//"));
        assert_eq!(found, None, "closing a task calls {call}");
    }
}

/// Of several attempts at the same work the person chooses one first: until then none is closed, as none is finished.
#[test]
fn an_attempt_is_not_closed_before_the_choice() {
    let p = place("fl-close-attempt", false);
    let t = p.task("a.txt", "one\n");
    p.set("UPDATE tasks SET head_sha = base_sha WHERE id = ?1", t);
    p.e.db(|c| {
        let made = db::insert(
            c,
            "INSERT INTO tries (project_id, title, base_sha, created_ts) VALUES (?1, 't', '', 1)",
            params![p.project],
        )?;
        db::exec(
            c,
            "INSERT INTO attempts (task_id, try_id, place) VALUES (?1, ?2, 1)",
            params![t, made],
        )
    })
    .unwrap();
    let close = || p.e.end_unchanged(t, &whose_move::Driver::Person);
    let no = close().unwrap_err();
    assert!(
        no.status == 409 && no.text.contains("Choose the one to keep first"),
        "{}",
        no.text
    );
    assert_eq!(p.state(t), "idle");
    p.set(
        "UPDATE tries SET state = 'kept', kept_task = ?1 WHERE state = 'open'",
        t,
    );
    close().unwrap();
    assert_eq!(p.state(t), "done");
}

/// A closed task is given no message any more, and what follows a turn would find it closed: neither is lost by closing.
#[test]
fn closing_waits_for_messages_and_for_what_follows_a_turn() {
    in_both("fl-close-waits", |p| {
        let t = p.task("a.txt", "one\n");
        p.set("UPDATE tasks SET head_sha = base_sha WHERE id = ?1", t);
        let sender = p.task("b.txt", "one\n");
        let close = || p.e.end_unchanged(t, &whose_move::Driver::Person);
        let row = json!({"from_task": sender, "from_turn": 0, "from_actor": "agent:x", "from_name": "X", "to_task": t,
            "text": "Which port?", "needs_reply": 1, "reply_to": 0, "chain": 0, "hop": 0, "state": "waiting", "why": ""});
        let (m, _) = p.e.db(|c| messages::write_message(c, &row)).unwrap();
        for (state, word) in [
            ("waiting", "would be lost"),
            ("held", "let it go or drop it"),
        ] {
            p.set(
                &format!("UPDATE messages SET state = '{state}' WHERE id = ?1"),
                m,
            );
            let no = close().unwrap_err();
            assert!(no.status == 409 && no.text.contains(word), "{}", no.text);
            assert_eq!(text(&p.e.row("messages", m).unwrap(), "state"), state);
            assert_eq!(p.state(t), "idle");
        }
        p.set(
            "UPDATE messages SET state = 'delivered', delivered_turn = 1 WHERE id = ?1",
            m,
        );
        // The turn has ended and the row says idle; its check or its workflow's step is still to come.
        let follows = p.e.following(t);
        let no = close().unwrap_err();
        assert!(
            no.status == 409 && no.text.contains("what follows it"),
            "{}",
            no.text
        );
        assert_eq!(p.state(t), "idle");
        drop(follows);
        close().unwrap();
        assert_eq!(p.state(t), "done");
        // Said for someone who never used git.
        let said = p.now();
        let note = &said[said.find("Closed: this task").unwrap()..];
        let note = &note[..note.find("\"}").unwrap_or(note.len())];
        assert!(
            note.contains("own copy of the project's files is removed"),
            "{note}"
        );
        for word in ["worktree", "branch", "commit", "main"] {
            assert!(!note.contains(word), "{word}: {note}");
        }
    });
}

/// `end_task` is for a task the coordinator started and still drives.
#[test]
fn a_coordinator_closes_no_task_that_is_not_its_own_any_more() {
    in_both("fl-lead-own", |p| {
        let lead = p.task("a.txt", "one\n");
        p.set(
            &format!("UPDATE tasks SET lead_of = {} WHERE id = ?1", p.project),
            lead,
        );
        p.set(
            &format!("UPDATE projects SET lead_on = 1, lead_task = {lead} WHERE id = ?1"),
            p.project,
        );
        // A failed look here names what it looked for, not what the refusal said: that can hold an account's name,
        // and the code scanner takes a printed one for a leak.
        let end = |t: i64| p.e.lead_call(lead, 0, "end_task", &json!({"task": t}));
        let refused = |t: i64, word: &str| {
            let no = end(t).unwrap_err();
            assert!(no.status == 403 && no.text.contains(word), "{word}");
            assert_eq!(p.state(t), "idle");
        };
        // The person's own, which it never started.
        refused(p.task("b.txt", "one\n"), "you did not start this task");
        let its = || {
            let t = p.task("c.txt", "one\n");
            p.set(
                &format!(
                    "UPDATE tasks SET source = 'lead:{lead}', head_sha = base_sha WHERE id = ?1"
                ),
                t,
            );
            t
        };
        // Written to by the person, given to them, and written to by somebody's script.
        let (taken, given, driven) = (its(), its(), its());
        p.e.driven_by(taken, &whose_move::Driver::Person);
        p.e.hand_over(given, &whose_move::Driver::Script, "")
            .unwrap();
        p.e.driven_by(driven, &whose_move::Driver::Script);
        for t in [taken, given, driven] {
            refused(t, "taken this task up");
        }
        // A message to one of its own waits: it is told what an agent can do, not what the person sees on the page.
        let told = its();
        let row = json!({"from_task": given, "from_turn": 0, "from_actor": "agent:x", "from_name": "X", "to_task": told,
            "text": "Which port?", "needs_reply": 1, "reply_to": 0, "chain": 0, "hop": 0, "state": "waiting", "why": ""});
        let (m, _) = p.e.db(|c| messages::write_message(c, &row)).unwrap();
        for (state, word) in [
            ("waiting", "(send_message)"),
            ("held", "only the person can"),
        ] {
            p.set(
                &format!("UPDATE messages SET state = '{state}' WHERE id = ?1"),
                m,
            );
            let no = end(told).unwrap_err();
            assert!(no.status == 409 && no.text.contains(word), "{word}");
            for page in ["Needs you", "waits for you"] {
                assert!(!no.text.contains(page), "{page}");
            }
            assert_eq!(p.state(told), "idle");
        }
        // The coordinator's own message takes it back.
        p.e.maker_wrote(lead, taken);
        for t in [taken, its()] {
            end(t).unwrap();
            assert_eq!(p.state(t), "done");
        }
    });
}

/// A coordinator may close a task it started that changed nothing. One that holds work it can neither close nor finish
/// that way, whatever the task's row says of it, and nothing of any task goes into the project by it.
#[test]
fn a_coordinator_closes_its_unchanged_task_and_never_one_that_holds_work() {
    in_both("fl-lead", |p| {
        let lead = p.task("a.txt", "one\n");
        p.set(
            &format!("UPDATE tasks SET lead_of = {} WHERE id = ?1", p.project),
            lead,
        );
        p.set(
            &format!("UPDATE projects SET lead_on = 1, lead_task = {lead} WHERE id = ?1"),
            p.project,
        );
        let its = |file: &str, text: &str| {
            let t = p.task(file, text);
            p.set(
                &format!(
                    "UPDATE tasks SET source = 'lead:{lead}', head_sha = base_sha WHERE id = ?1"
                ),
                t,
            );
            t
        };
        let end = |t: i64| p.e.lead_call(lead, 0, "end_task", &json!({"task": t}));
        let before = git(&p, &["rev-parse", "main"]);

        // Work in a commit, which the row does not know of; the same known to the row; a file in no commit.
        let hidden = its("a.txt", "two\n");
        let known = its("b.txt", "two\n");
        let tip = worktree::head(&p.dir.join(format!("home/worktrees/t{known}"))).unwrap();
        p.set(
            &format!("UPDATE tasks SET head_sha = '{tip}' WHERE id = ?1"),
            known,
        );
        let loose = its("c.txt", "one\n");
        std::fs::write(
            p.dir.join(format!("home/worktrees/t{loose}/c.txt")),
            "two\n",
        )
        .unwrap();
        for t in [hidden, known, loose] {
            let no = end(t).unwrap_err();
            assert_eq!(no.status, 409, "task {t}");
            assert_eq!(p.state(t), "idle");
        }

        // One that waits in the line of finished work stays there, and closing another does not move it.
        p.check(known, "running");
        p.finish(known).unwrap();
        assert_eq!(p.view(known)["state"], "waits");
        let no = end(known).unwrap_err();
        assert!(no.text.contains("take it out of the line"));
        // Finish had the line looked at, in a thread of its own: a look that is late would find the check passed, and
        // let the task in.
        p.until_free();
        p.set(
            "UPDATE checks SET state = 'passed' WHERE task_id = ?1",
            known,
        );
        let unchanged = its("c.txt", "one\n");
        // Not in the middle of a move of its workflow, when its row reads as at rest.
        let moving = p.e.flow_claim(unchanged).ok().unwrap();
        let no = end(unchanged).unwrap_err();
        assert!(no.text.contains("workflow is acting on it"));
        drop(moving);
        end(unchanged).unwrap();
        assert_eq!(p.state(unchanged), "done");
        assert_eq!(p.view(known)["state"], "waits");
        assert_eq!(git(&p, &["rev-parse", "main"]), before);
        for t in [hidden, known, loose, unchanged] {
            assert_eq!(p.went_in(t), 0);
        }
    });
}

#[test]
fn a_look_that_could_not_read_a_copy_is_forgotten_once_the_task_waits_for_something_else() {
    let p = place("fl-stale", false);
    let t = p.task("a.txt", "2\n");
    p.check(t, "running");
    p.finish(t).unwrap();
    let project = p.e.row("projects", p.project).unwrap();
    let _moving = p.alone();
    p.set("UPDATE checks SET state = 'passed' WHERE task_id = ?1", t);
    *lock(&p.e.finish_line.unread_holds) = Some(Duration::from_millis(400));
    let git = p.dir.join(format!("home/worktrees/t{t}/.git"));
    let off = p.dir.join("off");
    let look = |bad: bool| {
        if bad {
            std::fs::rename(&git, &off).unwrap();
        }
        let next = p.e.finish_next(&project).is_some();
        if bad {
            std::fs::rename(&off, &git).unwrap();
        }
        next
    };
    assert!(!look(true));
    assert_eq!(text(&p.e.finish_row(t).unwrap(), "state"), "waits", "first");
    let busy = p.e.following(t);
    for _ in 0..10 {
        assert!(!look(false));
        std::thread::sleep(Duration::from_millis(60));
    }
    drop(busy);
    assert!(!look(true));
    let row = p.e.finish_row(t);
    assert!(
        row.is_some_and(|r| r["state"] == "waits"),
        "left by one bad look: {}",
        p.now()
    );
}

#[test]
fn out_of_the_line_while_it_is_not_known_whether_it_is_in() {
    for how in [
        "out",
        "stop",
        "write",
        "discard",
        "close",
        "after_finish",
        "nothing",
    ] {
        let mut p = place(&format!("fl-not-known-{how}"), false);
        let t = p.task("a.txt", "2\n");
        if how == "after_finish" {
            p.set(&project_folder::set("after_finish = 'true'", 1), p.project);
        }
        if how == "close" {
            p.set("UPDATE tasks SET head_sha = base_sha WHERE id = ?1", t);
        }
        stop_at(&mut p, t, "committed");
        let away = p.dir.join("away");
        std::fs::rename(p.folder(), &away).unwrap();
        p.e = open(&p.dir);
        p.walk();
        let row = p.e.finish_row(t).unwrap();
        assert_eq!(
            (&row["state"], &row["unread"]),
            (&json!("waits"), &json!(1))
        );
        let view = p.view(t);
        assert_eq!(view["stays"], json!(true), "{how}: {view}");
        let why = text(&view, "why");
        assert!(
            why.contains(&p.folder().to_string_lossy().to_string())
                && why.contains("link")
                && why.contains("archive")
                && !why.contains("take this task out of the line"),
            "{how}: {view}"
        );
        let did = match how {
            "out" => p.e.finish_out(t).map(|_| ()),
            "stop" => p.e.stop(t).map(|_| ()),
            "write" => {
                p.e.prompt_or_queue(t, &json!({"text": "go on"}))
                    .map(|_| ())
            }
            "discard" => {
                // Both presses must be refused: a second press would otherwise set the worktree aside.
                let first = p.e.discard(t).unwrap_err();
                assert_eq!(first.status, 409, "discard 1: {}", first.text);
                p.e.discard(t).map(|_| ())
            }
            "close" => p.e.mark_done(t, "person", json!({})).map(|_| ()),
            "after_finish" => p.e.after_finish_again(t, &json!({})).map(|_| ()),
            _ => Ok(()),
        };
        if how == "nothing" {
            assert!(did.is_ok(), "{how}: {did:?}");
        } else {
            let err = did.unwrap_err();
            assert_eq!(err.status, 409, "{how}: {}", err.text);
            assert!(
                err.text.contains("cannot tell yet")
                    && err.text.contains(&p.folder().to_string_lossy().to_string())
                    && err.text.contains("link")
                    && err.text.contains("archive"),
                "{how}: {}",
                err.text
            );
        }
        assert_eq!(text(&p.e.finish_row(t).unwrap(), "state"), "waits", "{how}");
        if how == "out" {
            // A symlink at the original path lets Workroom find the commit and finish the task.
            #[cfg(unix)]
            std::os::unix::fs::symlink(&away, p.folder()).unwrap();
            #[cfg(not(unix))]
            std::fs::rename(&away, p.folder()).unwrap();
        } else {
            std::fs::rename(&away, p.folder()).unwrap();
        }
        p.e.finish_soon();
        p.wait(&format!("{how}: finished"), || p.state(t) == "merged");
        assert_eq!(
            (p.went_in(t), p.read("a.txt").as_str()),
            (1, "2\n"),
            "{how}"
        );
        if how == "out" {
            let _ = std::fs::remove_file(p.folder());
            std::fs::rename(&away, p.folder()).unwrap();
        }
    }
    // Form 2: the project's folder is readable while the row's `tip` is missing from it.
    let mut p = place("fl-not-known-tip", false);
    let t = p.task("a.txt", "2\n");
    stop_at(&mut p, t, "committed");
    p.e.db(|c| {
        db::exec(
            c,
            "UPDATE finish_line SET tip = ?1 WHERE task_id = ?2",
            params!["0".repeat(40), t],
        )
    })
    .unwrap();
    p.e = open(&p.dir);
    p.walk();
    let view = p.view(t);
    assert_eq!(view["stays"], json!(false), "{view}");
    assert!(
        text(&view, "why").contains("take this task out of the line"),
        "{view}"
    );
    p.e.finish_out(t).unwrap();
    assert_eq!(p.went_in(t), 1);
    p.finish(t).unwrap();
    assert_eq!((p.state(t), p.went_in(t)), ("merged".into(), 2));
}

/// The work is in, and Workroom cannot read that: neither the answer to Stop nor the task's conversation may have it
/// finished again unseen.
#[test]
fn a_stop_names_work_apart_that_may_be_in_the_project_already() {
    let mut p = place("fl-stop-not-known", false);
    let t = p.task("a.txt", "2\n");
    stop_at(&mut p, t, "committed");
    p.set(
        "UPDATE finish_line SET tip = '0000000000000000000000000000000000000000' WHERE task_id = ?1",
        t,
    );
    p.e = open(&p.dir);
    p.walk();
    let answer = p.e.stop(t).unwrap();
    assert_eq!(answer["stopped"], json!(["finish_not_known"]));
    let said = p
        .e
        .db(|c| {
            db::one(
                c,
                "SELECT json_extract(data, '$.text') AS text FROM events WHERE task_id = ?1 AND kind = 'note' \
                 ORDER BY id DESC LIMIT 1",
                params![t],
            )
        })
        .unwrap()
        .unwrap();
    assert_eq!(
        said["text"],
        "Left the line: you stopped it. It is not known whether what you finished is in the project already. Look there \
         before you finish it again."
    );
    assert_eq!(p.went_in(t), 1);
}

#[test]
fn a_part_whose_folder_is_away_refuses_discard_while_archiving_still_works() {
    let p = place("fl-not-known-part", false);
    let t = p.task("a.txt", "2\n");
    let gone = p.dir.join("gone-project");
    let (other, part) = p
        .e
        .db(|c| {
            let other = project_folder::add(
                c,
                &project_folder::New {
                    name: "other",
                    folder: &gone.to_string_lossy(),
                    base_branch: "main",
                    history: "",
                    kind: "",
                },
            )?;
            let part = db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts, part_of) \
                 VALUES (?1, 'p', '', 'idle', 1, ?2)",
                params![other, t],
            )?;
            db::exec(
                c,
                "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, tip, unread, parts) \
                 VALUES (?1, ?2, 1, 1, 1, 'waits', 's', 't', 1, 1)",
                params![part, other],
            )?;
            Ok((other, part))
        })
        .unwrap();
    let err = p.e.discard(t).unwrap_err();
    assert!(
        err.text.contains("cannot tell yet")
            && err.text.contains(&gone.to_string_lossy().to_string()),
        "{}",
        err.text
    );
    assert_eq!(text(&p.e.finish_row(part).unwrap(), "state"), "waits");
    // Archiving the project is still allowed when a folder is gone for good.
    assert!(p.e.archive_project(other, &json!({})).is_ok());
}

#[test]
fn a_stop_names_what_waited_in_the_task_and_that_its_work_left_the_line() {
    let p = place("fl-stop-both", false);
    let t = p.task("a.txt", "2\n");
    let moving = p.e.finish_begin(p.project).unwrap();
    p.finish(t).unwrap();
    p.set(
        "UPDATE tasks SET flow = '{\"running\":{\"action\":\"run_check\",\"step\":\"doing\"}}' WHERE id = ?1",
        t,
    );
    let answer = p.e.stop(t).unwrap();
    assert_eq!(answer["stopped"], json!(["check_wait", "finish_line"]));
    drop(moving);
    assert!(p.e.finish_row(t).is_none());
}

#[test]
fn finish_let_go_keeps_an_unread_away_row_and_drops_a_normal_one() {
    let p = place("fl-let-go-unread", false);
    let normal = p.task("a.txt", "2\n");
    p.check(normal, "running");
    p.finish(normal).unwrap();
    assert!(p.e.finish_let_go(normal, "you took it out").is_some());
    assert!(p.e.finish_row(normal).is_none());

    let mut p = place("fl-let-go-away", false);
    let t = p.task("a.txt", "2\n");
    stop_at(&mut p, t, "committed");
    let away = p.dir.join("away");
    std::fs::rename(p.folder(), &away).unwrap();
    p.e = open(&p.dir);
    p.walk();
    // Also before the first look has written why the line stands.
    p.set("UPDATE finish_line SET still = '' WHERE task_id = ?1", t);
    let of = crate::engine::whose_move::tests::said(&p.e, t);
    assert_eq!(
        (&of["who"], &of["why"]),
        (&json!("you"), &json!("line_stands"))
    );
    assert!(p.e.finish_let_go(t, "you took it out").is_none());
    assert_eq!(text(&p.e.finish_row(t).unwrap(), "state"), "waits");
    let err = p.e.finish_stopped(t).unwrap_err();
    assert!(err.text.contains("cannot tell yet"), "{}", err.text);
    std::fs::rename(&away, p.folder()).unwrap();
    p.e.finish_soon();
    p.wait("it is in", || p.state(t) == "merged");
    assert_eq!(p.went_in(t), 1);
}

#[test]
fn an_unread_row_is_not_let_go_after_the_folder_returns_before_the_next_look() {
    let mut p = place("fl-unread-returned", false);
    let t = p.task("a.txt", "2\n");
    stop_at(&mut p, t, "committed");
    let away = p.dir.join("away");
    std::fs::rename(p.folder(), &away).unwrap();
    p.e = open(&p.dir);
    p.walk();
    p.held(|| {
        std::fs::rename(&away, p.folder()).unwrap();
        let view = p.view(t);
        assert_eq!(view["stays"], json!(true), "{view}");
        assert!(text(&view, "why").contains("looking now"), "{view}");
        let of = crate::engine::whose_move::tests::said(&p.e, t);
        assert_eq!(
            (&of["who"], &of["why"]),
            (&json!(""), &json!("line_to_finish"))
        );
        for (how, res) in [
            ("out", p.e.finish_out(t).map(|_| ())),
            ("stop", p.e.stop(t).map(|_| ())),
            (
                "write",
                p.e.prompt_or_queue(t, &json!({"text": "go on"}))
                    .map(|_| ()),
            ),
        ] {
            let err = res.unwrap_err();
            assert_eq!(err.status, 409, "{how}: {}", err.text);
            assert!(err.text.contains("is looking"), "{how}: {}", err.text);
        }
        let row = p.e.finish_row(t).unwrap();
        assert_eq!(
            (&row["state"], &row["unread"]),
            (&json!("waits"), &json!(1))
        );
    });
    p.e.finish_soon();
    p.wait("it is in", || p.state(t) == "merged");
    assert_eq!((p.went_in(t), p.read("a.txt").as_str()), (1, "2\n"));
}

#[test]
fn an_unread_row_is_looked_at_again_even_while_the_project_is_paused() {
    let mut p = place("fl-unread-paused", false);
    let t = p.task("a.txt", "2\n");
    let other = p.task("b.txt", "2\n");
    stop_at(&mut p, t, "committed");
    let away = p.dir.join("away");
    std::fs::rename(p.folder(), &away).unwrap();
    p.e = open(&p.dir);
    p.walk();
    p.e.pause_project(p.project, &json!({})).unwrap();
    p.held(|| {
        std::fs::rename(&away, p.folder()).unwrap();
        // A second task waiting in the line stays out while paused.
        p.e.db(|c| {
            db::exec(
                c,
                "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, parts) \
                 VALUES (?1, ?2, 99, 1, 1, 'waits', 's', 0)",
                params![other, p.project],
            )
        })
        .unwrap();
        for res in [
            p.e.finish_out(t).map(|_| ()),
            p.e.prompt_or_queue(t, &json!({"text": "go on"}))
                .map(|_| ()),
        ] {
            let err = res.unwrap_err();
            assert_eq!(err.status, 409, "{}", err.text);
            assert!(err.text.contains("is looking"), "{}", err.text);
        }
    });
    // The unread row is settled even while paused; the other task waits for resume.
    p.e.finish_soon();
    p.wait("it is in", || p.state(t) == "merged");
    assert_eq!((p.went_in(t), p.went_in(other)), (1, 0));
    assert_eq!(text(&p.e.finish_row(other).unwrap(), "state"), "waits");
}

#[test]
fn a_task_let_go_first_passes_one_whose_saved_commit_is_missing() {
    let mut p = place("fl-missing-tip-first", false);
    let a = p.task("a.txt", "2\n");
    let b = p.task("b.txt", "2\n");
    stop_at(&mut p, a, "committed");
    p.e.db(|c| {
        db::exec(
            c,
            "UPDATE finish_line SET tip = ?1 WHERE task_id = ?2",
            params!["0".repeat(40), a],
        )
    })
    .unwrap();
    p.e = open(&p.dir);
    p.walk();
    assert_eq!(p.finish(b).unwrap()["in_line"], true);
    p.e.finish_first(b).unwrap();
    p.walk();
    assert_eq!((p.state(b).as_str(), p.went_in(b)), ("merged", 1));
    assert_eq!(text(&p.e.finish_row(a).unwrap(), "state"), "waits");
    p.e.finish_out(a).unwrap();
}

/// In a plain folder both gave one file another name, and both changed a second one.
#[test]
fn a_plain_folder_is_as_it_was_while_its_finish_waits_for_a_choice() {
    let mut p = place("fl-renamed-and-changed", true);
    let t = p.task("b.txt", "the agent's\n");
    let wt = p.dir.join(format!("home/worktrees/t{t}"));
    std::fs::rename(wt.join("a.txt"), wt.join("a-final.txt")).unwrap();
    p.works(t, "b.txt", "the agent's words\n");
    let other = p.task("c.txt", "two\n");
    std::fs::rename(p.folder().join("a.txt"), p.folder().join("a-2026.txt")).unwrap();
    std::fs::write(p.folder().join("b.txt"), "the person's words\n").unwrap();
    let no = p.finish(t).unwrap_err();
    assert!(
        no.text.contains("Nothing in your folder changed"),
        "{}",
        no.text
    );
    let first = p.read("b.txt");
    let others = |p: &Place| p.finish(other).map(drop).map_err(|e| e.text);
    let before = others(&p);
    p.e = open(&p.dir);
    p.e.finish_after_restart(&[]);
    let after = match &before {
        Ok(()) => Ok(()),
        Err(_) => others(&p),
    };
    assert_eq!(
        (first.as_str(), before, after),
        ("the person's words\n", Ok(()), Ok(()))
    );
}

/// A folder of the project became one file there, while a task changed what was in the folder.
#[test]
fn a_finish_that_clashes_over_a_folder_that_became_a_file_leaves_the_project_as_it_was() {
    let p = place("fl-folder-to-file", false);
    std::fs::create_dir(p.folder().join("config")).unwrap();
    std::fs::write(p.folder().join("config/app"), "1\n2\n3\n").unwrap();
    worktree::commit_all(&p.folder(), "config", "person").unwrap();
    let t = p.task("config/app", "1\n2\n3\nthe task's\n");
    p.works(t, "config/more", "new\n");
    let other = p.task("c.txt", "two\n");
    std::fs::remove_dir_all(p.folder().join("config")).unwrap();
    std::fs::write(p.folder().join("config"), "all in one file\n").unwrap();
    worktree::commit_all(&p.folder(), "one file", "person").unwrap();
    let no = p.finish(t).unwrap_err();
    assert!(no.text.contains("nothing changed"), "{}", no.text);
    let status = git(&p, &["status", "--porcelain"]);
    let others = p.finish(other).map(drop).map_err(|e| e.text);
    assert_eq!((status.as_str(), others), ("", Ok(())));
}

/// A folder of the project became one file there, and the work of a task that changed what was in it stands half merged
/// over that, as a cut finish leaves it, and as versions before this left it after a clash. Gives the task, and another.
fn half_merged(p: &Place) -> (i64, i64) {
    let save = |what: &str| match p.kept {
        true => worktree::save_folder(&p.folder(), what).unwrap(),
        false => worktree::commit_all(&p.folder(), what, "person").unwrap(),
    };
    std::fs::create_dir(p.folder().join("config")).unwrap();
    std::fs::write(p.folder().join("config/app"), "1\n").unwrap();
    save("config");
    let t = p.task("config/app", "1\nthe task's\n");
    let other = p.task("c.txt", "two\n");
    std::fs::remove_dir_all(p.folder().join("config")).unwrap();
    std::fs::write(p.folder().join("config"), "all in one file\n").unwrap();
    save("one file");
    let work = git(p, &["rev-parse", &format!("task/t{t}")]);
    let how = if p.kept { "--no-ff" } else { "--squash" };
    git(p, &["merge", how, "--no-commit", &work]);
    assert!(!git(p, &["ls-files", "-u"]).is_empty());
    if p.kept {
        // That version settled this name too, and the index did not know the file it wrote.
        let named = git(p, &["rev-parse", "HEAD:config"]);
        let whole = format!("100644,{named},config~HEAD");
        git(
            p,
            &["update-index", "--add", "--replace", "--cacheinfo", &whole],
        );
    }
    (t, other)
}

#[test]
fn a_plain_folder_that_was_left_half_merged_comes_free_and_loses_no_edit() {
    for (edits, starts) in [(false, false), (false, true), (true, false)] {
        let mut p = place(&format!("fl-left-{edits}-{starts}"), true);
        let (_, other) = half_merged(&p);
        if edits {
            std::fs::write(p.folder().join("config/app"), "the person's since\n").unwrap();
        }
        if starts {
            p.e = open(&p.dir);
            // `git status` would hold the index, which the one who takes it back needs.
            let merging = || p.dir.join("history.git/MERGE_HEAD").exists();
            p.wait("it is taken back", || !merging());
            p.until_free();
            assert_eq!(git(&p, &["status", "--porcelain"]), "");
        }
        let done = p.finish(other);
        if edits {
            assert!(p.state(other) == "idle", "{done:?}");
            assert_eq!(p.read("config/app"), "the person's since\n");
            continue;
        }
        p.wait("it is in", || p.state(other) == "merged");
        assert_eq!(p.read("config"), "all in one file\n");
        assert_eq!(git(&p, &["status", "--porcelain"]), "");
    }
}

/// A merge of the person's own, of a task's branch even, is theirs to end.
#[test]
fn a_merge_the_person_began_in_the_project_is_not_taken_back() {
    let p = place("fl-own-merge", false);
    let t = p.task("a.txt", "the task's\n");
    let other = p.task("c.txt", "two\n");
    std::fs::write(p.folder().join("a.txt"), "the person's\n").unwrap();
    worktree::commit_all(&p.folder(), "mine", "person").unwrap();
    for how in ["--no-ff", "--squash"] {
        git(&p, &["merge", how, &format!("task/t{t}")]);
        let before = (p.read("a.txt"), git(&p, &["status", "--porcelain"]));
        assert!(before.0.contains("<<<<<<<"), "{before:?}");
        p.e.finish_after_restart(&[]);
        let _ = p.finish(other);
        p.until_free();
        let after = (p.read("a.txt"), git(&p, &["status", "--porcelain"]));
        assert_eq!((after, p.state(other).as_str()), (before, "idle"), "{how}");
        git(&p, &["reset", "--merge"]);
    }
}

/// The one copy of a file that a rule leaves out is in the task's own copy, and the project starts one of that name.
#[test]
fn an_update_keeps_what_only_the_tasks_copy_has() {
    let p = place("fl-update-ignored", false);
    std::fs::write(p.folder().join(".gitignore"), ".env\n").unwrap();
    worktree::commit_all(&p.folder(), "rules", "person").unwrap();
    let t = p.task("a.txt", "two\n");
    let env = p.dir.join(format!("home/worktrees/t{t}/.env"));
    std::fs::write(&env, "the only copy\n").unwrap();
    std::fs::write(p.folder().join(".gitignore"), "").unwrap();
    std::fs::write(p.folder().join(".env"), "an example\n").unwrap();
    worktree::commit_all(&p.folder(), "env", "person").unwrap();
    let hash = crate::consent::hash(&p.e.facts());
    p.e.accept_consent(&hash).unwrap();
    let done = p.e.update(t, false).map(drop).map_err(|e| e.text);
    let now = std::fs::read_to_string(&env).unwrap();
    assert_eq!(now, "the only copy\n", "{done:?} {}", p.now());
}

/// The person's own merges in this repository always make a merge commit, and say so in its `.git/config`.
#[test]
fn a_project_with_no_fast_forward_in_its_own_settings_can_be_finished() {
    let p = place("fl-no-ff", false);
    git(&p, &["config", "merge.ff", "false"]);
    let t = p.task("a.txt", "two\n");
    let done = p.finish(t).map(drop).map_err(|e| e.text);
    assert_eq!((done, p.state(t).as_str()), (Ok(()), "merged"));
}

/// "Take it back" where the person worked on in the folder that one file takes the place of again: what they wrote goes
/// beside that file, also what git does not track, and an ignored file, which git would delete.
#[test]
fn an_edit_in_a_folder_that_is_a_file_again_goes_beside_it() {
    for what in ["app", "notes.txt", "deep/left.log"] {
        let p = place(&format!("fl-beside-{}", &what[..3]), true);
        std::fs::write(p.folder().join(".gitignore"), "*.log\n").unwrap();
        let (_, other) = half_merged(&p);
        let at = p.folder().join("config").join(what);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, "the person's since\n").unwrap();
        let _ = p.finish(other);
        p.until_free();
        assert_eq!(
            std::fs::read_to_string(&at).unwrap(),
            "the person's since\n"
        );
        p.e.finish_take_back(other).map_err(|e| e.text).unwrap();
        assert_eq!(p.read("config"), "all in one file\n", "{what}");
        let leaf = Path::new(what).file_name().unwrap().to_str().unwrap();
        let (stem, dot, end) = match leaf.split_once('.') {
            Some((stem, end)) => (stem, ".", end),
            None => (leaf, "", ""),
        };
        let copy = format!("{stem} (as it was at the restart){dot}{end}");
        assert_eq!(p.read(&copy), "the person's since\n", "{what}");
        p.wait("it is in", || p.state(other) == "merged");
    }
}

/// The same with a keep whose undo was cut, and with a finish that was: nothing is put back into the empty place, and with
/// the disk there again the next thing done with the folder takes it back first.
#[test]
fn what_was_cut_in_a_plain_folder_waits_for_its_disk() {
    for undo in [true, false] {
        let mut p = place(&format!("fl-cut-away-{undo}"), true);
        if undo {
            let t = p.task("a.txt", "the agent's\n");
            p.finish_at_once(t);
            p.until_free();
            git(&p, &["revert", "--no-commit", "-m", "1", "HEAD"]);
        } else {
            half_merged(&p);
        }
        let was = git(&p, &["ls-tree", "-r", "HEAD"]);
        let (folder, disk) = (p.folder(), p.dir.join("disk"));
        std::fs::rename(&folder, &disk).unwrap();
        std::fs::create_dir(&folder).unwrap();
        p.e = open(&p.dir);
        let project = p.e.row("projects", p.project).unwrap();
        for _ in 0..2 {
            let no = p.e.save_kept(&project, "a task started").unwrap_err().text;
            assert!(no.contains("is empty now"), "{undo}: {no}");
        }
        p.until_free();
        assert!(std::fs::read_dir(&folder).unwrap().next().is_none());
        std::fs::remove_dir(&folder).unwrap();
        std::fs::rename(&disk, &folder).unwrap();
        p.e.save_kept(&project, "a task started").unwrap();
        assert_eq!(git(&p, &["ls-tree", "-r", "HEAD"]), was, "{undo}");
        assert_eq!(git(&p, &["status", "--porcelain"]), "", "{undo}");
    }
}

/// Merges the person began at the keyboard, with nothing in them that says who did: a task's branch squashed onto a file
/// they had removed, and what is online brought in, which a task has joined already, with a clash and without.
#[test]
fn a_merge_in_a_repository_that_looks_like_a_cut_finish_is_the_persons() {
    for how in ["squash", "clash", "clean"] {
        let mut p = place(&format!("fl-own-{how}"), false);
        if how == "squash" {
            let t = p.task("a.txt", "the task's\n");
            std::fs::remove_file(p.folder().join("a.txt")).unwrap();
            worktree::commit_all(&p.folder(), "removed", "person").unwrap();
            git(&p, &["merge", "--squash", &format!("task/t{t}")]);
        } else {
            let t = p.task("c.txt", "the task's\n");
            git(&p, &["branch", "-q", "online"]);
            let (there, wt) = (
                p.dir.join("there"),
                p.dir.join(format!("home/worktrees/t{t}")),
            );
            git(
                &p,
                &["worktree", "add", "-q", &there.to_string_lossy(), "online"],
            );
            std::fs::write(there.join("b.txt"), "online\n").unwrap();
            worktree::commit_all(&there, "online", "others").unwrap();
            git(&p, &["update-ref", "refs/remotes/origin/main", "online"]);
            git(&p, &["remote", "add", "origin", "nowhere"]);
            git(
                &p,
                &["branch", "-q", "--set-upstream-to=origin/main", "main"],
            );
            let tip = git(&p, &["rev-parse", "online"]);
            worktree::merge_online_in(&wt, &tip, "join").unwrap();
            let mine = if how == "clash" { "b.txt" } else { "a.txt" };
            std::fs::write(p.folder().join(mine), "the person's\n").unwrap();
            worktree::commit_all(&p.folder(), "mine", "person").unwrap();
            git(&p, &["merge", "--no-ff", "--no-commit", "origin/main"]);
        }
        let now = |p: &Place| {
            (
                git(p, &["status", "--porcelain"]),
                worktree::merge_head(&p.folder()),
            )
        };
        let before = now(&p);
        assert!(!before.0.is_empty(), "{how}");
        p.e = open(&p.dir);
        p.e.finish_after_restart(&[]);
        let other = p.task("new.txt", "two\n");
        if let Err(no) = p.finish(other).map_err(|e| e.text) {
            assert!(no.contains("of its own in progress"), "{how}: {no}");
        }
        // The line asks and says the same, and looks again and again.
        p.held(|| assert_eq!(p.finish(other).unwrap()["in_line"], true));
        p.wait("the line says it", || {
            let row = p.e.finish_row(other).unwrap();
            text(&row, "still").contains("of its own in progress")
        });
        p.until_free();
        assert_eq!(now(&p), before, "{how}");
    }
}

/// A plain folder on a disk that is away: an empty folder stands in its place.
#[test]
fn nothing_goes_into_the_empty_place_of_a_plain_folder_whose_disk_is_away() {
    let p = place("fl-disk-away", true);
    let t = p.task("new.txt", "the agent's work\n");
    let (folder, disk) = (p.folder(), p.dir.join("disk"));
    std::fs::rename(&folder, &disk).unwrap();
    std::fs::create_dir(&folder).unwrap();
    let no = p.finish(t).unwrap_err().text;
    assert!(no.contains("is empty now"), "{no}");
    let project = p.e.row("projects", p.project).unwrap();
    let start = p.e.save_kept(&project, "another task started").unwrap_err();
    assert!(start.text.contains("Is the disk"), "{}", start.text);
    // One that waits in line says why, and goes in by itself once the disk is back.
    p.held(|| assert_eq!(p.finish(t).unwrap()["in_line"], true));
    p.wait("the line says it", || {
        let row = p.e.finish_row(t).unwrap();
        text(&row, "still").contains("is empty now")
    });
    p.until_free();
    assert_eq!(p.state(t), "idle");
    assert!(std::fs::read_dir(&folder).unwrap().next().is_none());
    std::fs::remove_dir(&folder).unwrap();
    std::fs::rename(&disk, &folder).unwrap();
    p.wait("it is in", || p.state(t) == "merged");
    assert_eq!(p.read("new.txt"), "the agent's work\n");
    assert_eq!(p.read("b.txt"), "one\n");
}

/// Finished work that waits in line goes in by itself once the disk is back, also where an undo was cut in the folder.
#[test]
fn finished_work_goes_in_by_itself_once_the_disk_with_a_cut_undo_is_back() {
    let mut p = place("fl-undo-line", true);
    let t = p.task("a.txt", "the agent's\n");
    p.finish_at_once(t);
    p.until_free();
    let other = p.task("c.txt", "two\n");
    git(&p, &["revert", "--no-commit", "-m", "1", "HEAD"]);
    let (folder, disk) = (p.folder(), p.dir.join("disk"));
    std::fs::rename(&folder, &disk).unwrap();
    std::fs::create_dir(&folder).unwrap();
    p.e = open(&p.dir);
    p.held(|| drop(p.finish(other).unwrap()));
    p.wait("it says why it waits", || {
        text(&p.view(other), "why").contains("is empty now")
    });
    assert!(std::fs::read_dir(&folder).unwrap().next().is_none());
    p.held(|| {
        std::fs::remove_dir(&folder).unwrap();
        std::fs::rename(&disk, &folder).unwrap();
    });
    p.wait("it is in", || p.state(other) == "merged");
    assert_eq!(p.read("a.txt"), "the agent's\n");
}
