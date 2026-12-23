//! The line of finished work when something fails or stands in its way: a write after the work is in, a record that
//! cannot be written, an edit of the person's own, and what a cut finish left in the project.

use super::*;

const LOCKED: &str = "BEGIN SELECT RAISE(ABORT, 'database is locked'); END";

impl Place {
    fn sql(&self, sql: &str) {
        self.e.db(|c| db::exec(c, sql, [])).unwrap();
    }

    fn count(&self, sql: &str) -> usize {
        self.e.db(|c| db::rows(c, sql, [])).unwrap().len()
    }

    /// Everything the task's conversation and its notices say.
    fn told(&self, id: i64) -> String {
        let sql = "SELECT data AS said FROM events WHERE task_id = ?1 \
                   UNION ALL SELECT title || ' ' || body FROM notices WHERE task_id = ?1";
        json!(self.e.db(|c| db::rows(c, sql, params![id])).unwrap()).to_string()
    }

    /// The task is finished with somebody at the line, so that it goes in from there and not at once.
    fn finish_in_line(&self, id: i64) {
        let moving = self.e.finish_begin(self.project).unwrap();
        assert_eq!(self.finish(id).unwrap()["in_line"], true);
        drop(moving);
    }

    /// A command after Finish that writes a line each time, and how often it ran.
    fn command(&self) -> PathBuf {
        let ran = self.dir.join("ran");
        let command = format!("echo x >> '{}'", ran.display());
        self.e
            .db(|c| {
                db::exec(
                    c,
                    "UPDATE projects SET after_finish = ?1 WHERE id = ?2",
                    params![command, self.project],
                )
            })
            .unwrap();
        ran
    }

    fn merges_recorded(&self, id: i64) -> Value {
        let all = self.e.record_entries(Some(id), Some("task.merge"), 9);
        all.unwrap()["total"].clone()
    }

    /// The files the commit that finished the task changed.
    fn files_of(&self, id: i64) -> Vec<String> {
        let mark = format!("--grep=^Merge task T{id}:");
        let sha = git(
            self,
            &["log", "--first-parent", "--format=%H", &mark, "main"],
        );
        assert_eq!(sha.lines().count(), 1, "{sha}");
        let parent = format!("{sha}^1");
        let names = git(self, &["diff", "--name-only", &parent, &sha]);
        names.lines().map(str::to_string).collect()
    }
}

fn lines(file: &Path) -> usize {
    let all = std::fs::read_to_string(file).unwrap_or_default();
    all.lines().count()
}

/// The record takes nothing while this is there, as when the database stays locked just then; the rest of it goes on.
const NO_RECORD: &str = "CREATE TRIGGER no_record BEFORE INSERT ON ledger_intent \
                         BEGIN SELECT RAISE(FAIL, 'database is locked'); END";
const RECORD_AGAIN: &str = "DROP TRIGGER no_record";

/// Workroom stops, all of it, and starts again over the same data once `between` is done to its database.
fn start_again(p: Place, between: &str) -> Place {
    let Place {
        dir,
        e,
        project,
        kept,
    } = p;
    let old = Arc::downgrade(&e);
    drop(e);
    let since = std::time::Instant::now();
    while old.strong_count() > 0 {
        assert!(since.elapsed() < SOON, "the old one never ends");
        std::thread::sleep(Duration::from_millis(10));
    }
    let db = rusqlite::Connection::open(crate::paths::db_file(&dir.join("home"))).unwrap();
    db.execute_batch(between).unwrap();
    drop(db);
    Place {
        e: open(&dir),
        dir,
        project,
        kept,
    }
}

#[test]
fn work_that_is_in_is_never_said_not_to_be_when_the_write_after_it_fails() {
    // The first write, and the one that marks the task as finished.
    for (column, in_line) in [
        ("merge_sha", false),
        ("merge_sha", true),
        ("state", false),
        ("state", true),
    ] {
        in_both(&format!("ff-write-{column}-{in_line}"), |p| {
            let ran = p.command();
            let t = p.task("a.txt", "2\n");
            p.sql(&format!(
                "CREATE TRIGGER locked BEFORE UPDATE OF {column} ON tasks {LOCKED}"
            ));
            if in_line {
                p.finish_in_line(t);
                p.walk();
            } else {
                let said = p.finish(t).unwrap_err();
                assert_eq!(said.status, 500);
                assert!(
                    said.text.contains("is in") && said.text.contains("database is locked"),
                    "{}",
                    said.text
                );
            }
            assert_eq!((p.went_in(t), p.read("a.txt").as_str()), (1, "2\n"));
            // Pressed again, and looked at again, it does not go in a second time.
            let _ = p.finish(t);
            p.walk();
            assert_eq!(p.went_in(t), 1);
            let view = p.view(t);
            assert_eq!(view["state"], "going", "{view}");
            assert!(text(&view, "why").contains("database is locked"), "{view}");
            assert!(!p.told(t).contains("Nothing of it went in"), "{}", p.now());
            assert!(!p.told(t).contains("did not go in"), "{}", p.now());
            // Neither a message nor a discard would take its work back out: they are refused, and say so.
            for no in [
                p.e.discard(t),
                p.e.prompt_or_queue(t, &json!({"text": "more"})),
            ] {
                let no = no.unwrap_err();
                assert!(
                    no.status == 409 && no.text.contains("in the project already"),
                    "{}",
                    no.text
                );
            }
            // One finished behind it waits for it.
            let next = p.task("b.txt", "2\n");
            assert_eq!(p.finish(next).unwrap()["in_line"], true);
            p.walk();
            assert_eq!((p.went_in(next), lines(&ran)), (0, 0));
            p.sql("DROP TRIGGER locked");
            p.wait("both are in", || {
                p.state(t) == "merged" && p.state(next) == "merged"
            });
            assert_eq!((p.went_in(t), p.went_in(next)), (1, 1));
            assert_eq!(p.merges_recorded(t), 1);
            p.wait("the command after Finish of both", || lines(&ran) == 2);
            p.wait("the run is over", || p.e.finish_rows(p.project).is_empty());
        });
    }
}

#[test]
fn a_record_that_cannot_be_written_holds_nothing_up_and_gets_one_entry_once_it_can() {
    for in_line in [false, true] {
        in_both(&format!("ff-record-{in_line}"), |p| {
            let ran = p.command();
            let (t, next) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
            p.sql(NO_RECORD);
            for id in [t, next] {
                if in_line {
                    p.finish_in_line(id);
                } else {
                    p.finish(id).unwrap();
                }
            }
            p.wait("both are in", || {
                p.state(t) == "merged" && p.state(next) == "merged"
            });
            p.wait("the command after Finish of both", || lines(&ran) == 2);
            assert_eq!(p.merges_recorded(t), 0, "it waits beside the record");
            let told = p.told(t);
            assert!(
                !told.contains("Left the line") && !told.contains("did not go in"),
                "{told}"
            );
            p.sql(RECORD_AGAIN);
            p.wait("the entries are written", || {
                p.merges_recorded(t) == 1 && p.merges_recorded(next) == 1
            });
            p.wait("the run is over", || p.e.finish_rows(p.project).is_empty());
            assert_eq!((p.went_in(t), lines(&ran)), (1, 2));
        });
    }
}

/// The entry waits beside the record, and what follows the finish is done again: no second one is written, neither
/// while it waits nor after a start.
#[test]
fn a_finish_brought_to_its_end_again_while_its_entry_waits_has_one_entry() {
    in_both("ff-record-owed", |p| {
        let t = p.task("a.txt", "2\n");
        p.sql(NO_RECORD);
        p.sql(&format!(
            "CREATE TRIGGER locked BEFORE UPDATE OF state ON tasks {LOCKED}"
        ));
        assert_eq!(p.finish(t).unwrap_err().status, 500);
        for _ in 0..3 {
            p.walk();
        }
        assert_eq!(p.view(t)["state"], "going");
        p.sql("DROP TRIGGER locked");
        p.wait("its finish is at its end", || p.state(t) == "merged");
        p.sql(RECORD_AGAIN);
        p.wait("nothing waits any more", || {
            p.e.recorder.waiting().steps == 0
        });
        assert_eq!((p.merges_recorded(t), p.went_in(t)), (json!(1), 1));
    });
    for at in ["tidied", "recorded", "merged"] {
        in_both(&format!("ff-record-stop-{at}"), |mut p| {
            let ran = p.command();
            let t = p.task("a.txt", "2\n");
            p.sql(NO_RECORD);
            stop_at(&mut p, t, at);
            let waits = p.dir.join("home/record/waiting.ndjson");
            let kept = std::fs::read_to_string(&waits).unwrap_or_default();
            assert_eq!(kept.contains("task.merge"), at != "tidied", "{at}: {kept}");
            let p = start_again(p, RECORD_AGAIN);
            p.wait("it is in", || p.state(t) == "merged");
            p.wait("nothing waits any more", || {
                p.e.recorder.waiting().steps == 0
            });
            p.wait("the command after Finish", || lines(&ran) == 1);
            assert_eq!((p.merges_recorded(t), p.went_in(t)), (json!(1), 1), "{at}");
        });
    }
}

/// A file of the person's that no commit holds, because a rule leaves it out, where the task's work has one too.
#[test]
fn an_ignored_file_in_the_way_stops_the_line_and_is_never_written_over() {
    in_both("ff-ignored", |p| {
        std::fs::write(p.folder().join(".gitignore"), ".env\n").unwrap();
        if p.kept {
            worktree::save_folder(&p.folder(), "rules").unwrap();
        } else {
            worktree::commit_all(&p.folder(), "rules", "test").unwrap();
        }
        std::fs::write(p.folder().join(".env"), "mine\n").unwrap();
        let t = p.task(".gitignore", "");
        p.works(t, ".env", "the agent's\n");
        let next = p.task("b.txt", "2\n");
        // With nothing ahead it is refused, as it is without a line.
        assert_eq!(p.finish(t).unwrap_err().status, 409);
        p.finish_in_line(t);
        p.finish_in_line(next);
        p.wait("it stands still", || p.view(t)["still"] == true);
        for _ in 0..3 {
            p.walk();
        }
        let why = p.view(t)["why"].to_string();
        assert!(
            why.contains(".env") && why.contains("then the line goes on by itself"),
            "{why}"
        );
        assert_eq!(p.notices("finish-still-"), 1);
        assert!(!p.told(t).contains("Left the line"), "{}", p.now());
        assert_eq!(
            (p.read(".env").as_str(), p.went_in(t), p.went_in(next)),
            ("mine\n", 0, 0)
        );
        std::fs::rename(p.folder().join(".env"), p.folder().join("my.env")).unwrap();
        p.wait("both are in", || {
            p.state(t) == "merged" && p.state(next) == "merged"
        });
        assert_eq!(
            (p.read(".env").as_str(), p.read("my.env").as_str()),
            ("the agent's\n", "mine\n")
        );
    });
}

/// The project let go of the commit the task started from, and something is in the way: each look asks what the finish
/// would write, and leaves nothing in the project.
#[test]
fn looking_at_a_line_that_stands_still_leaves_nothing_in_the_project() {
    let p = place("ff-loose", false);
    std::fs::write(p.folder().join("c.txt"), "set aside\n").unwrap();
    worktree::commit_all(&p.folder(), "set aside", "test").unwrap();
    let t = p.task("a.txt", "2\n");
    git(&p, &["reset", "-q", "--hard", "HEAD~1"]);
    std::fs::write(p.folder().join("b.txt"), "moved\n").unwrap();
    worktree::commit_all(&p.folder(), "moved", "test").unwrap();
    std::fs::write(p.folder().join("a.txt"), "mine\n").unwrap();
    let before = git(&p, &["count-objects"]);
    p.finish_in_line(t);
    for _ in 0..3 {
        p.walk();
    }
    assert_eq!(p.view(t)["still"], true, "{}", p.now());
    assert_eq!(git(&p, &["count-objects"]), before);
    std::fs::write(p.folder().join("a.txt"), "one\n").unwrap();
    p.wait("it is in", || p.state(t) == "merged");
    assert_eq!(p.files_of(t), ["a.txt"]);
    assert_eq!(p.read("c.txt"), "one\n", "what was let go stays away");
}

/// The task could not be read just when its way was looked at: that is nothing of the person's in the way.
#[test]
fn a_look_that_fails_says_nothing_and_the_next_one_asks_again() {
    let p = place("ff-look", false);
    let t = p.task("a.txt", "2\n");
    let moving = p.e.finish_begin(p.project).unwrap();
    p.finish(t).unwrap();
    let row = p.e.finish_row(t).unwrap();
    let project = p.e.row("projects", p.project).unwrap();
    // As in a look, and as in a finish that was refused.
    for state in ["waits", "going"] {
        p.set(
            &format!("UPDATE finish_line SET state = '{state}' WHERE task_id = ?1"),
            t,
        );
        p.sql("ALTER TABLE tasks RENAME TO away");
        let free = p.e.finish_way_is_free(&row, &project);
        p.sql("ALTER TABLE away RENAME TO tasks");
        assert!(!free);
        let view = p.view(t);
        assert_eq!(view["state"], "waits", "{view}");
        assert_eq!(view["still"], false, "{view}");
        assert_eq!(p.notices("finish-"), 0, "{}", p.now());
    }
    assert!(p.e.finish_way_is_free(&row, &project));
    drop(moving);
    p.wait("it is in", || p.state(t) == "merged");
    assert_eq!(p.went_in(t), 1);
}

#[test]
fn nothing_goes_in_when_the_place_to_look_from_cannot_be_kept() {
    for in_line in [false, true] {
        in_both(&format!("ff-tip-{in_line}"), |mut p| {
            let t = p.task("a.txt", "2\n");
            p.sql(&format!(
                "CREATE TRIGGER locked BEFORE UPDATE OF tip ON finish_line WHEN NEW.tip != '' {LOCKED}"
            ));
            // Workroom would stop with the work just in, and could not know that after its start.
            *lock(&p.e.finish_line.cut) = "committed";
            if in_line {
                p.finish_in_line(t);
                let _ = catch_unwind(AssertUnwindSafe(|| p.walk()));
            } else {
                let said = catch_unwind(AssertUnwindSafe(|| p.finish(t)));
                assert_eq!(said.expect("it is refused").unwrap_err().status, 500);
            }
            assert_eq!((p.went_in(t), p.read("a.txt").as_str()), (0, "one\n"));
            if in_line {
                // It keeps its place, and the line says why it stands still.
                let view = p.view(t);
                assert_eq!(view["state"], "waits", "{view}");
                assert!(text(&view, "why").contains("database is locked"), "{view}");
            }
            p.sql("DROP TRIGGER locked");
            p.e = open(&p.dir);
            if !in_line {
                p.finish(t).unwrap();
            }
            p.wait("it is in", || p.state(t) == "merged");
            assert_eq!(p.went_in(t), 1);
        });
    }
}

/// While the line stands still, a look changes nothing: no news again, no place given up and taken again.
#[test]
fn a_line_that_stands_still_does_nothing_until_what_is_in_the_way_changed() {
    let p = place("ff-still", false);
    let t = p.task("a.txt", "2\n");
    // The project's coordinator started the task, so it hears of it.
    let lead = p
        .e
        .db(|c| {
            db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts, lead_of) VALUES (?1, 'l', 'p', 'idle', 1, ?1)",
                params![p.project],
            )
        })
        .unwrap();
    p.sql(&format!("UPDATE tasks SET source = 'lead:{lead}'"));
    p.sql(&format!(
        "UPDATE projects SET lead_on = 1, lead_task = {lead}"
    ));
    p.sql("CREATE TABLE seen (what TEXT)");
    p.sql(
        "CREATE TRIGGER goes AFTER UPDATE OF state ON finish_line WHEN NEW.state = 'going' \
         BEGIN INSERT INTO seen VALUES ('going'); END",
    );
    std::fs::write(p.folder().join("a.txt"), "mine\n").unwrap();
    p.finish_in_line(t);
    p.wait("it stands still", || p.view(t)["still"] == true);
    for _ in 0..5 {
        p.walk();
    }
    let news = |p: &Place| {
        let sql = "SELECT text FROM messages WHERE to_task = ?1";
        let all = json!(p.e.db(|c| db::rows(c, sql, params![lead])).unwrap()).to_string();
        all.matches("The line stands still").count()
    };
    assert_eq!(news(&p), 1, "the coordinator is told once");
    assert_eq!(p.count("SELECT what FROM seen"), 0, "it never went in");
    assert_eq!(p.notices("finish-still-"), 1);
    // Another reason is news again; the first one again is not.
    std::fs::write(p.folder().join("a.txt"), "one\n").unwrap();
    std::fs::write(p.folder().join("own.txt"), "mine\n").unwrap();
    git(&p, &["add", "own.txt"]);
    for _ in 0..3 {
        p.walk();
    }
    assert!(text(&p.view(t), "why").contains("own.txt"), "{}", p.now());
    assert_eq!((news(&p), p.notices("finish-still-")), (2, 2));
    git(&p, &["rm", "-q", "--cached", "own.txt"]);
    p.wait("it is in", || p.state(t) == "merged");
    assert_eq!(p.count("SELECT what FROM seen"), 1);
}

/// What Workroom was stopped in the middle of putting in for the first of the two, with an edit of the person's own in
/// it since; the second is finished after the start.
fn half(name: &str, kept: bool) -> (Place, i64, i64) {
    let mut p = place(name, kept);
    let (t, next) = (p.task("a.txt", "2\n"), p.task("b.txt", "2\n"));
    stop_at(&mut p, t, "before");
    staged(&p, t);
    std::fs::write(p.folder().join("a.txt"), "mine\n").unwrap();
    p.e = open(&p.dir);
    (p, t, next)
}

#[test]
fn a_half_done_change_is_compared_again_only_when_the_folder_changed() {
    for kept in [false, true] {
        let (p, t, _) = half(&format!("ff-compare-{kept}"), kept);
        p.wait("it stands still", || p.view(t)["still"] == true);
        p.walk();
        // git keeps a folder for every copy of the project it writes out: a comparison makes one and removes it.
        let copies = if kept {
            p.dir.join("history.git/worktrees")
        } else {
            p.folder().join(".git/worktrees")
        };
        let at = || std::fs::metadata(&copies).unwrap().modified().unwrap();
        let before = at();
        std::thread::sleep(Duration::from_millis(30));
        for _ in 0..3 {
            p.walk();
        }
        assert_eq!(at(), before, "nothing changed, so nothing is compared");
        // The person puts it back as it was staged: it is Workroom's own again, and the line goes on by itself.
        std::fs::write(p.folder().join("a.txt"), "2\n").unwrap();
        p.wait("it is in", || p.state(t) == "merged");
        assert_eq!(p.went_in(t), 1);
    }
}

#[test]
fn a_half_done_change_stays_known_and_can_be_taken_back_whatever_became_of_its_task() {
    for how in ["out", "stopped", "written to", "discarded", "first"] {
        for kept in [false, true] {
            let what = format!("{how} {kept}");
            let (p, t, next) = half(&format!("ff-half-{}-{kept}", &how[..3]), kept);
            match how {
                "out" => {
                    p.e.finish_out(t).unwrap();
                }
                "stopped" => {
                    p.e.stop(t).unwrap();
                }
                "written to" => p.e.finish_written_to(t),
                "discarded" => {
                    p.e.discard(t).unwrap();
                }
                _ => {
                    assert_eq!(p.finish(next).unwrap()["in_line"], true);
                    p.e.finish_first(next).unwrap();
                }
            }
            if how != "first" {
                assert_eq!(p.finish(next).unwrap()["in_line"], true, "{what}");
            }
            for _ in 0..2 {
                p.walk();
            }
            let view = p.view(next);
            let why = text(&view, "why");
            assert!(
                why.contains("Nothing was taken back") && !why.contains("of its own in progress"),
                "{what}: {view}"
            );
            assert_eq!(
                (&view["still"], &view["cut"]),
                (&json!(true), &json!(true)),
                "{what}"
            );
            assert_eq!(
                (p.read("a.txt").as_str(), p.went_in(t), p.went_in(next)),
                ("mine\n", 0, 0),
                "{what}"
            );
            // Known over one more start too.
            let p = Place {
                e: open(&p.dir),
                ..p
            };
            p.walk();
            assert_eq!(p.view(next)["cut"], true, "{what}");
            p.e.finish_take_back(next).unwrap();
            p.wait("the next one is in", || p.state(next) == "merged");
            assert_eq!(p.files_of(next), ["b.txt"], "{what}");
            assert_eq!(p.read("a (as it was at the restart).txt"), "mine\n");
            if how == "first" {
                p.wait("the first one follows", || p.state(t) == "merged");
                assert_eq!(p.files_of(t), ["a.txt"]);
            } else {
                assert_eq!((p.read("a.txt").as_str(), p.went_in(t)), ("one\n", 0));
            }
        }
    }
}

#[test]
fn what_the_person_staged_never_goes_in_with_a_task() {
    let p = place("ff-staged-own", false);
    let t = p.task("a.txt", "2\n");
    std::fs::write(p.folder().join("own.txt"), "mine\n").unwrap();
    git(&p, &["add", "own.txt"]);
    let no = p.finish(t).unwrap_err();
    assert!(
        no.status == 409 && no.text.contains("own.txt"),
        "{}",
        no.text
    );
    p.finish_in_line(t);
    p.wait("it stands still", || p.view(t)["still"] == true);
    let why = p.view(t)["why"].to_string();
    assert!(why.contains("own.txt") && why.contains("staged"), "{why}");
    assert_eq!(p.went_in(t), 0);
    git(&p, &["reset", "-q", "--", "own.txt"]);
    p.wait("it is in", || p.state(t) == "merged");
    assert_eq!(p.files_of(t), ["a.txt"]);
    assert_eq!(p.read("own.txt"), "mine\n");
}
