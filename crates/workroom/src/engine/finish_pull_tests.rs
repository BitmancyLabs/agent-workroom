//! Finished work that goes in through a pull request, with a real engine over a real repository, a copy of it online in a
//! folder beside, and a stand-in for GitHub (`tests/fake_gh_pulls.py`).
// fits: engine/finish_pull.rs engine/pull_follow.rs engine/pull_host.rs tests/fake_gh_pulls.py

use super::*;
use crate::engine::finish_line::tests::{open, place, Place};

const URL: &str = "https://github.com/acme/widget.git";

pub(in crate::engine) struct Online {
    pub p: Place,
}

pub(in crate::engine) fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A project on github.com, so far as git and Workroom can tell, whose main follows the one there.
pub(in crate::engine) fn online(name: &str) -> Online {
    let p = place(name, false);
    let (folder, up) = (p.dir.join("project"), p.dir.join("online.git"));
    let at = up.to_string_lossy().into_owned();
    git(&p.dir, &["init", "-q", "--bare", "-b", "main", &at]);
    git(&folder, &["remote", "add", "origin", URL]);
    git(&folder, &["config", &format!("url.{at}.insteadOf"), URL]);
    git(&folder, &["config", "user.name", "Pat"]);
    git(&folder, &["config", "user.email", "pat@example.invalid"]);
    git(&folder, &["push", "-q", "-u", "origin", "main"]);
    let o = Online { p };
    o.stand_in();
    o
}

impl Online {
    /// The program the engine asks in place of gh.
    fn stand_in(&self) {
        let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_gh_pulls.py");
        let gh = self.p.dir.join("gh");
        let words = format!("exec python3 '{fake}' '{}' gh \"$@\"", self.p.dir.display());
        crate::test_script::script(&gh, &words);
        *lock(&self.p.e.pulls.stands_in) = Some(gh.to_string_lossy().into_owned());
        self.clock_waits();
    }

    /// The engine looks at no pull request of the project by itself and sends no failure of one back to its agent, or it
    /// would do so between any two steps of a test: at the end of a turn, say, as its clock stands still in a unit test
    /// (`clock.rs`). Said of each new engine; the test looks itself (`look`).
    pub fn clock_waits(&self) {
        self.p.wait("no look of the clock goes on", || {
            lock(&self.p.e.pulls.looking).insert(self.p.project)
        });
    }

    /// For what the clock's looks do, and those that a press begins: they come from now on, until `clock_waits`.
    pub fn clock_looks(&self) {
        lock(&self.p.e.pulls.looking).remove(&self.p.project);
    }

    pub fn on(name: &str) -> Online {
        let o = online(name);
        let on = o.p.e.set_finish_by(o.p.project, &json!({"online": true}));
        assert_eq!(on.unwrap()["finish_by"], "pull_request");
        o
    }

    pub fn up(&self) -> PathBuf {
        self.p.dir.join("online.git")
    }

    pub fn folder(&self) -> PathBuf {
        self.p.dir.join("project")
    }

    pub fn wt(&self, id: i64) -> PathBuf {
        self.p.dir.join(format!("home/worktrees/t{id}"))
    }

    /// What somebody does on GitHub.
    pub fn there(&self, args: &[&str]) {
        let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_gh_pulls.py");
        let out = Command::new("python3")
            .arg(fake)
            .arg(&*self.p.dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// The pull requests there, as the stand-in keeps them.
    pub fn pulls(&self) -> Vec<Value> {
        let kept = std::fs::read(self.p.dir.join("pulls.json")).unwrap_or_default();
        serde_json::from_slice(&kept).unwrap_or_default()
    }

    /// The person's Finish, and the line's look at it.
    pub fn finish(&self, id: i64) -> Value {
        let done = self.p.finish(id).unwrap();
        assert_eq!(done["in_line"], true, "{done}");
        self.p.wait("it was sent or left", || {
            self.p
                .e
                .finish_row(id)
                .is_none_or(|r| text(&r, "state") == "left")
        });
        self.p.view(id)
    }

    /// A look at them of the test's own: the only one there is (`clock_waits`).
    pub fn look(&self) {
        self.p.wait("nobody is at the line", || {
            self.p.e.finish_is_free(self.p.project)
        });
        self.p.e.pulls_walk(self.p.project);
    }

    pub fn said(&self, id: i64) -> String {
        let sql = "SELECT group_concat(data, ' | ') AS said FROM events WHERE task_id = ?1";
        let row = self.p.e.db(|c| db::one(c, sql, params![id])).unwrap();
        text(&row.unwrap(), "said").to_string()
    }

    /// The person gives the project another address on github.com, which git finds in the folder `at`.
    fn goes_to(&self, name: &str, at: &Path) {
        let (url, at) = (
            format!("https://github.com/acme/{name}.git"),
            at.to_string_lossy(),
        );
        git(
            &self.folder(),
            &["config", &format!("url.{at}.insteadOf"), &url],
        );
        git(&self.folder(), &["remote", "set-url", "origin", &url]);
    }

    /// The stand-in answers for a repository of this name too, with the pull requests kept in the folder `of`.
    fn answers_to(&self, name: &str, of: &Path) {
        let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_gh_pulls.py");
        let gh = self.p.dir.join("gh");
        let was = std::fs::read_to_string(&gh).unwrap();
        let so = format!(
            "#!/bin/bash\ncase \"$*\" in *{name}*) exec python3 '{fake}' '{}' gh \"${{@//{name}/widget}}\";; esac\n",
            of.display()
        );
        std::fs::write(&gh, was.replace("#!/bin/sh\n", &so)).unwrap();
    }

    /// What the question before a Finish says.
    fn asks_first(&self, id: i64) -> Value {
        let row = |table: &str, id: i64| self.p.e.row(table, id).unwrap();
        self.p
            .e
            .finish_online_ask(&row("tasks", id), &row("projects", self.p.project))
    }

    pub fn tip(&self) -> String {
        git(&self.folder(), &["rev-parse", "main"])
    }

    pub fn row(&self, id: i64) -> Value {
        self.p.e.pull_row(id).unwrap_or(Value::Null)
    }
}

#[test]
fn a_finish_opens_a_pull_request_and_the_task_is_finished_when_it_is_merged() {
    for how in ["merge", "squash", "rebase"] {
        let o = Online::on(&format!("fp-{how}"));
        let t = o.p.task("a.txt", "two\n");
        let before = o.tip();
        let place = o.finish(t);
        assert_eq!(
            (
                text(&place, "state"),
                text(&place, "words"),
                &place["number"]
            ),
            ("online", "Waits online", &json!(7)),
            "{place} {}",
            o.said(t)
        );
        assert_eq!(o.p.e.standing_word(t), "online");
        assert_eq!((o.tip(), o.p.read("a.txt")), (before, "one\n".into()));
        let pull = &o.pulls()[0];
        assert_eq!(
            (&pull["base"], &pull["title"]),
            (&json!("main"), &json!("t"))
        );
        // Others go on meanwhile, on their own.
        o.there(&["push", "c.txt", "three"]);
        o.there(&["merge", "7", how, "bob"]);
        o.look();
        assert_eq!(o.p.state(t), "merged", "{how}: {}", o.said(t));
        assert_eq!(o.p.read("a.txt"), "two\n");
        assert_eq!(o.p.read("c.txt"), "three\n");
        assert_eq!(o.tip(), git(&o.up(), &["rev-parse", "main"]));
        assert!(o.row(t).is_null() && o.p.view(t).is_null());
        assert!(!o.wt(t).exists(), "its copy is cleared as after any Finish");
        let said = o.said(t);
        assert!(
            said.contains("Pull request #7 was merged online by bob."),
            "{said}"
        );
        let entries =
            o.p.e
                .record_entries(Some(t), Some("task.merge"), 9)
                .unwrap();
        assert_eq!(entries["entries"].as_array().unwrap().len(), 1);
        // Another look finds nothing to do.
        o.look();
        assert_eq!(o.said(t), said);
    }
}

#[test]
fn only_what_was_read_is_sent_and_in_the_persons_name() {
    let o = Online::on("fp-read");
    let t = o.p.task("secret.txt", "not for others\n");
    std::fs::remove_file(o.wt(t).join("secret.txt")).unwrap();
    o.p.works(t, "a.txt", "two\n");
    o.finish(t);
    let branch = text(&o.row(t), "branch").to_string();
    let log = git(
        &o.up(),
        &["log", "--format=%an <%ae>|%s", &format!("main..{branch}")],
    );
    assert_eq!(log, "Pat <pat@example.invalid>|t");
    let all = git(&o.up(), &["rev-list", "--objects", "--all"]);
    assert!(!all.contains("secret.txt"), "{all}");
}

#[test]
fn an_accounts_id_is_in_no_commit_sent_for_a_pull_request() {
    let o = Online::on("fp-account");
    let t = o.p.task("a.txt", "two\n");
    o.p.accounts_work(t);
    o.finish(t);
    o.p.works(t, "a.txt", "three\n");
    o.p.set("UPDATE tasks SET head_sha = 'newer' WHERE id = ?1", t);
    o.finish(t);
    let commits = format!("main..{}", text(&o.row(t), "branch"));
    let log = git(&o.up(), &["log", "--format=fuller", &commits]);
    let once = ["Agent", "Claude Code", "Antigravity CLI"];
    assert_eq!(
        Place::named(&log, "Co-Authored-By: "),
        [once, once].concat(),
        "{log}"
    );
}

#[test]
fn more_work_goes_into_the_same_pull_request_when_it_is_finished_again() {
    let o = Online::on("fp-more");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    let first = o.row(t);
    // The same again is refused, and says why.
    let no = o.p.finish(t).unwrap_err();
    assert!(
        no.text.contains("online already, in pull request #7"),
        "{}",
        no.text
    );
    o.p.works(t, "a.txt", "two\nthree\n");
    o.p.set("UPDATE tasks SET head_sha = 'newer' WHERE id = ?1", t);
    let place = o.p.view(t);
    assert_eq!(
        (&place["newer"], &place["still"]),
        (&json!(true), &json!(false))
    );
    assert_ne!(o.p.e.standing_word(t), "online");
    o.finish(t);
    assert_eq!(o.pulls().len(), 1);
    let now = o.row(t);
    assert_eq!(now["branch"], first["branch"]);
    let up = |of: &str| git(&o.up(), &["rev-parse", of]);
    assert_eq!(
        up(&format!("{}^", text(&now, "sent"))),
        text(&first, "sent")
    );
    assert_eq!(up(text(&now, "branch")), text(&now, "sent"));
}

#[test]
fn what_came_after_a_first_part_was_merged_stays_a_change_of_its_own() {
    let o = Online::on("fp-part");
    let t = o.p.task("a.txt", "one\nfirst\n");
    o.finish(t);
    o.p.works(t, "a.txt", "one\nfirst, better\n");
    o.there(&["push", "c.txt", "three"]);
    o.there(&["merge", "7", "squash"]);
    // While its agent works nothing of it is touched.
    o.p.set("UPDATE tasks SET state = 'working' WHERE id = ?1", t);
    o.look();
    assert_eq!(
        (o.row(t)["state"].clone(), o.p.read("a.txt")),
        (json!("merged"), "one\n".into())
    );
    o.p.set("UPDATE tasks SET state = 'idle' WHERE id = ?1", t);
    o.look();
    assert_eq!(o.p.state(t), "idle");
    assert_eq!(o.p.read("a.txt"), "one\nfirst\n");
    let diff = o.p.e.diff(t).unwrap();
    assert_eq!(diff["files"].as_array().unwrap().len(), 1, "{diff}");
    assert!(
        text(&diff, "patch").contains("-first\n+first, better"),
        "{diff}"
    );
    // It is finished as any other, by a pull request of its own.
    o.finish(t);
    let pulls = o.pulls();
    assert_eq!(pulls.len(), 2, "{}", o.said(t));
    o.there(&["merge", "8"]);
    o.look();
    assert_eq!(
        (o.p.state(t), o.p.read("a.txt")),
        ("merged".into(), "one\nfirst, better\n".into())
    );
}

/// The check may name the very thing it found, so its words go no further than this computer's conversation and command.
#[test]
fn what_the_push_check_printed_is_under_details_and_in_no_bell_or_record() {
    let o = Online::on("fp-push-check");
    let hook = o.folder().join(".git/hooks/pre-push");
    let says = "echo 'notes.txt:3: Maple Street' >&2\necho 'pre-push: refused; a private name' >&2\nexit 1";
    crate::test_script::script(&hook, says);
    let t = o.p.task("a.txt", "two\n");
    let sql = "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%Left the line%'";
    let notes = || o.p.e.db(|c| db::rows(c, sql, params![t])).unwrap();
    // Refused twice, it is said twice: once for each Finish.
    for n in 1..=2 {
        let place = o.finish(t);
        o.p.wait("it is said", || notes().len() == n);
        let note: Value = serde_json::from_str(text(&notes()[n - 1], "data")).unwrap();
        assert!(
            text(&note, "output").contains("notes.txt:3: Maple Street"),
            "{note}"
        );
        assert!(
            text(&note, "text").contains("would be sent. Its words are under Details. Nothing"),
            "{note}"
        );
        // Where there are no Details, none are promised, and nothing of the check's own is told.
        assert!(!place.to_string().contains("Details"), "{place}");
        assert!(!place.to_string().contains("Maple"), "{place}");
        let status = o.p.e.task_status(t, 0).unwrap();
        let printed = text(&status["finish_line"], "printed");
        assert!(printed.contains("Maple Street"), "{status}");
    }
    let sql = "SELECT title, body FROM notices WHERE task_id = ?1";
    let bell = json!(o.p.e.db(|c| db::rows(c, sql, params![t])).unwrap()).to_string();
    let kept = o.p.e.record_entries(Some(t), None, 99).unwrap().to_string();
    for told in [bell, kept] {
        assert!(told.contains("a private name is in what"), "{told}");
        assert!(
            !told.contains("Maple") && !told.contains("Details"),
            "{told}"
        );
    }
    // Of a push that failed with no check in it, git's words are there too, and no check is named.
    crate::test_script::script(&hook, "exit 1");
    o.finish(t);
    o.p.wait("it is said", || notes().len() == 3);
    let note: Value = serde_json::from_str(text(&notes()[2], "data")).unwrap();
    assert!(
        text(&note, "output").contains("failed to push some refs")
            && !text(&note, "text").contains("push check"),
        "{note}"
    );
    std::fs::remove_file(&hook).unwrap();
    assert_eq!(o.finish(t)["state"], "online", "{}", o.said(t));
}

#[test]
fn a_stop_at_any_step_opens_no_second_pull_request_and_finishes_once() {
    for at in ["online-kept", "online-pushed", "online-opened"] {
        let o = Online::on(&format!("fp-cut-{at}"));
        let t = o.p.task("a.txt", "two\n");
        o.p.held(|| {
            assert_eq!(o.p.finish(t).unwrap()["in_line"], true);
        });
        o.p.cut(at, || o.p.walk());
        assert_eq!(o.row(t)["state"], "sending", "{at}");
        assert_eq!(o.p.e.standing_word(t), "line_to_finish");
        // The next Workroom goes on from there.
        let o = again(o);
        o.p.wait("it is sent", || o.row(t)["state"] == "open");
        assert_eq!(o.pulls().len(), 1, "{at}");
    }
    for at in [
        "online-lands",
        "tidied",
        "recorded",
        "merged",
        "online-landed",
    ] {
        let o = Online::on(&format!("fp-cut-{at}"));
        let runs = o.p.dir.join("runs");
        let command = format!("echo x >> '{}'", runs.display());
        o.p.e
            .set_after_finish(o.p.project, &json!({"command": command}))
            .unwrap();
        let t = o.p.task("a.txt", "two\n");
        o.finish(t);
        o.there(&["merge", "7", "squash"]);
        o.p.cut(at, || o.look());
        // Its command after Finish is still to start: whoever waits for the task is not told that it is over.
        if o.p.state(t) == "merged" {
            assert_eq!(o.p.e.standing_word(t), "finishing", "{at}");
        }
        let o = again(o);
        // Its own command may run by now, and what is left to do comes after that.
        o.p.wait("it is over", || {
            o.look();
            o.row(t).is_null()
        });
        assert_eq!(o.p.state(t), "merged", "{at}");
        let entries =
            o.p.e
                .record_entries(Some(t), Some("task.merge"), 9)
                .unwrap();
        assert_eq!(entries["entries"].as_array().unwrap().len(), 1, "{at}");
        o.p.wait("the command ran", || runs.exists());
        o.look();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(std::fs::read_to_string(&runs).unwrap(), "x\n", "{at}: once");
    }
}

/// The project stands still for a command that failed. What a stop left of the very task it was for does not wait for that:
/// it would read as finishing for good, and nobody be told that the command failed.
#[test]
fn a_stop_after_a_command_that_fails_leaves_nothing_that_waits_for_it() {
    let o = Online::on("fp-cut-fails");
    o.p.e
        .set_after_finish(o.p.project, &json!({"command": "false"}))
        .unwrap();
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.there(&["merge", "7", "squash"]);
    o.p.cut("online-landed", || o.look());
    let o = again(o);
    o.p.wait("the command failed", || {
        let out = o.p.e.finish_command(o.p.project).unwrap();
        out.is_some_and(|out| out.ended.is_some())
    });
    o.look();
    assert!(o.row(t).is_null(), "{}", o.row(t));
    assert_eq!(o.p.e.standing_word(t), "finished");
}

/// The next Workroom, over the same folders.
pub fn again(mut o: Online) -> Online {
    o.p.e = open(&o.p.dir);
    o.stand_in();
    o
}

#[test]
fn one_that_is_closed_there_is_the_persons_again_and_a_new_finish_opens_a_new_one() {
    let o = Online::on("fp-closed");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.there(&["close", "7", "bob"]);
    o.look();
    o.look();
    let place = o.p.view(t);
    assert_eq!(
        (text(&place, "words"), &place["still"]),
        ("Closed by bob online, not merged", &json!(true))
    );
    assert_eq!(o.p.e.standing_word(t), "online_back");
    assert_eq!(o.p.notices("pull-"), 1, "told once");
    // Its workflow goes on by itself meanwhile: that is said first, but never of one that is open there.
    let waits = ["run_check", "run_command"]
        .map(|action| json!({"running": {"action": action, "waits": true}}).to_string());
    let word_while = |flow: &str| {
        let set = |flow: &str| {
            o.p.set(
                &format!("UPDATE tasks SET flow = '{flow}' WHERE id = ?1"),
                t,
            )
        };
        set(flow);
        let word = o.p.e.standing_word(t);
        set("");
        word
    };
    assert_eq!(waits.each_ref().map(|f| word_while(f)), ["working"; 2]);
    o.finish(t);
    assert_eq!(o.row(t)["number"], 8, "{}", o.said(t));
    assert_eq!(o.p.e.standing_word(t), "online");
    assert_eq!(waits.each_ref().map(|f| word_while(f)), ["online"; 2]);
    o.there(&["say", "8", "checks", "FAILURE"]);
    o.look();
    o.look();
    assert_eq!(waits.each_ref().map(|f| word_while(f)), ["online_back"; 2]);
}

#[test]
fn what_is_in_its_way_there_is_said_once_and_what_goes_by_itself_is_not() {
    let o = Online::on("fp-way");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    for (key, value, word, words) in [
        ("isInMergeQueue", "yes", "online", "Waits online"),
        ("isInMergeQueue", "no", "online", "Waits online"),
        (
            "reviewDecision",
            "CHANGES_REQUESTED",
            "online_back",
            "Changes were asked for online",
        ),
        ("checks", "FAILURE", "online_back", "A check failed online"),
    ] {
        o.there(&["say", "7", key, value]);
        o.look();
        o.look();
        assert_eq!(o.p.e.standing_word(t), word, "{key} {value}");
        assert_eq!(o.p.view(t)["words"], words);
    }
    assert_eq!(o.p.notices("pull-"), 2);
    o.there(&["push", "a.txt", "theirs"]);
    o.look();
    assert_eq!(o.p.view(t)["words"], "Clashes with newer work online");
    assert_eq!(o.p.notices("pull-"), 3);
}

#[test]
fn what_others_added_there_comes_into_the_task_before_more_is_sent() {
    let o = Online::on("fp-added");
    let runs = o.p.dir.join("runs");
    let command = format!("echo x >> '{}'", runs.display());
    o.p.e
        .set_after_finish(o.p.project, &json!({"command": command}))
        .unwrap();
    let (t, other) = (o.p.task("a.txt", "two\n"), o.p.task("b.txt", "two\n"));
    o.finish(t);
    o.there(&["add", "7", "c.txt", "from bob"]);
    o.p.works(t, "a.txt", "two\nthree\n");
    let left = o.finish(t);
    assert!(
        text(&left, "words").contains("somebody added to pull request #7"),
        "{left}"
    );
    assert_eq!(o.p.read("a.txt"), "one\n");
    let hash = crate::consent::hash(&o.p.e.facts());
    o.p.e.accept_consent(&hash).unwrap();
    o.p.e.update(t, false).unwrap();
    assert_eq!(
        std::fs::read_to_string(o.wt(t).join("c.txt")).unwrap(),
        "from bob\n"
    );
    o.finish(t);
    assert_eq!(o.pulls().len(), 1);
    // All of it was read: the command after Finish runs.
    o.there(&["merge", "7", "squash"]);
    o.look();
    assert_eq!(o.p.state(t), "merged", "{}", o.said(t));
    o.p.wait("the command ran", || runs.exists());
    o.p.wait("it ended", || o.p.e.finish_stands(o.p.project).is_none());
    // What nobody read here comes in too, and the command waits for the person.
    o.finish(other);
    o.there(&["add", "8", "c.txt", "from bob again"]);
    o.there(&["merge", "8", "squash"]);
    o.look();
    assert_eq!(
        (o.p.state(other), o.p.read("c.txt")),
        ("merged".into(), "from bob again\n".into())
    );
    assert!(
        o.said(other).contains("nobody read that here"),
        "{}",
        o.said(other)
    );
    assert_eq!(std::fs::read_to_string(&runs).unwrap(), "x\n");
}

#[test]
fn a_branch_set_back_online_does_not_get_back_what_was_taken_out() {
    let o = Online::on("fp-back");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    let first = o.row(t);
    o.p.works(t, "key.txt", "not for others\n");
    o.finish(t);
    let branch = format!("refs/heads/{}", text(&first, "branch"));
    git(&o.up(), &["update-ref", &branch, text(&first, "sent")]);
    std::fs::remove_file(o.wt(t).join("key.txt")).unwrap();
    o.p.works(t, "b.txt", "in its place\n");
    o.finish(t);
    let there = git(&o.up(), &["rev-list", "--objects", &branch]);
    assert!(
        there.contains("b.txt") && !there.contains("key.txt"),
        "{there}\n{}",
        o.said(t)
    );
}

#[test]
fn work_that_would_take_unsent_work_of_the_project_along_is_not_sent() {
    let o = Online::on("fp-own");
    std::fs::write(o.folder().join("own.txt"), "mine\n").unwrap();
    git(&o.folder(), &["add", "own.txt"]);
    git(&o.folder(), &["commit", "-q", "-m", "My own change"]);
    let t = o.p.task("a.txt", "two\n");
    let left = o.finish(t);
    assert!(text(&left, "words").contains("My own change"), "{left}");
    assert!(o.pulls().is_empty() && o.row(t).is_null());
    assert_eq!(
        git(&o.up(), &["branch", "--format=%(refname:short)"]),
        "main"
    );
}

#[test]
fn an_edit_in_the_way_of_the_merged_work_is_said_once_and_it_comes_in_when_that_is_gone() {
    let o = Online::on("fp-edit");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.there(&["merge", "7"]);
    std::fs::write(o.folder().join("a.txt"), "mine\n").unwrap();
    o.look();
    o.look();
    assert_eq!(o.p.e.standing_word(t), "online_back");
    assert_eq!(o.p.view(t)["words"], "Merged online, not here yet");
    assert_eq!(
        (o.p.read("a.txt"), o.p.notices("pull-")),
        ("mine\n".into(), 1)
    );
    std::fs::write(o.folder().join("a.txt"), "one\n").unwrap();
    o.look();
    assert_eq!(
        (o.p.state(t), o.p.read("a.txt")),
        ("merged".into(), "two\n".into())
    );
}

#[test]
fn a_paused_project_takes_nothing_in_and_github_away_is_no_news_for_a_day() {
    let o = Online::on("fp-pause");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    std::fs::write(o.p.dir.join("down"), "gh: no route").unwrap();
    o.look();
    assert_eq!(
        (o.p.e.standing_word(t), o.p.notices("pull-")),
        ("online", 0)
    );
    o.p.set(
        "UPDATE pull_requests SET unread = unread - 90000 WHERE task_id = ?1",
        t,
    );
    o.look();
    assert_eq!(
        (o.p.e.standing_word(t), o.p.notices("pull-")),
        ("online_back", 1)
    );
    std::fs::remove_file(o.p.dir.join("down")).unwrap();
    o.there(&["merge", "7"]);
    o.p.e
        .pause_project(o.p.project, &json!({"paused": true}))
        .unwrap();
    o.look();
    assert_eq!(
        (o.p.state(t), o.p.read("a.txt")),
        ("idle".into(), "one\n".into())
    );
    o.p.e
        .pause_project(o.p.project, &json!({"paused": false}))
        .unwrap();
    o.look();
    assert_eq!(o.p.state(t), "merged");
}

#[test]
fn discarding_and_taking_back_close_it_there_first_and_not_when_it_was_merged() {
    let o = Online::on("fp-discard");
    let (one, two, three) = (
        o.p.task("a.txt", "two\n"),
        o.p.task("b.txt", "two\n"),
        o.p.task("c.txt", "two\n"),
    );
    for t in [one, two, three] {
        o.finish(t);
    }
    std::fs::write(o.p.dir.join("down"), "gh: no route").unwrap();
    assert!(o
        .p
        .e
        .discard(one)
        .unwrap_err()
        .text
        .contains("Nothing was done"));
    std::fs::remove_file(o.p.dir.join("down")).unwrap();
    o.p.e.discard(one).unwrap();
    o.p.e.pull_take_back(two).unwrap();
    o.there(&["merge", "9"]);
    assert!(o
        .p
        .e
        .discard(three)
        .unwrap_err()
        .text
        .contains("was merged online"));
    let states: Vec<String> = o.pulls().iter().map(|p| text(p, "state").into()).collect();
    assert_eq!(states, ["CLOSED", "CLOSED", "MERGED"]);
    assert_eq!(
        (o.p.state(one), o.p.e.standing_word(two), o.row(two)),
        ("discarded".into(), "ready", Value::Null)
    );
    o.look();
    assert_eq!(o.p.state(three), "merged");
}

#[test]
fn with_the_projects_folder_gone_that_is_what_is_missing_and_not_github() {
    let o = Online::on("fp-folder-gone");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    let (folder, away) = (o.folder(), o.p.dir.join("away"));
    std::fs::rename(&folder, &away).unwrap();
    // A second press gets no further, so the first promises nothing of it.
    let refusals = [o.p.e.discard(t), o.p.e.discard(t), o.p.e.pull_take_back(t)];
    for refused in refusals {
        let said = refused.unwrap_err().text;
        let place = folder.to_string_lossy();
        assert!(
            said.contains(&format!("the project's folder {place} is not there"))
                && !said.contains("GitHub"),
            "{said}"
        );
    }
    std::fs::rename(&away, &folder).unwrap();
    assert!(o.wt(t).is_dir() && o.pulls().len() == 1);
    std::fs::write(o.p.dir.join("down"), "gh: no route").unwrap();
    let said = o.p.e.discard(t).unwrap_err().text;
    assert!(
        said.contains("GitHub could not be asked about pull request #"),
        "{said}"
    );
}

#[test]
fn a_clash_goes_to_the_agent_and_nothing_is_sent() {
    let o = Online::on("fp-clash");
    let t = o.p.task("a.txt", "ours\n");
    o.there(&["push", "a.txt", "theirs"]);
    o.p.finish(t).unwrap();
    // Its agent cannot start here.
    o.p.wait("it left", || o.p.view(t)["state"] == "left");
    assert_eq!(o.p.view(t)["kind"], "clash", "{}", o.p.view(t));
    assert!(o.pulls().is_empty() && o.row(t).is_null());
    assert_eq!(
        o.p.read("a.txt"),
        "theirs\n",
        "the project has the newest version, to combine with"
    );
}

#[test]
fn the_setting_is_turned_on_only_where_it_can_work() {
    let refused = |p: &Place| {
        let no =
            p.e.set_finish_by(p.project, &json!({"online": true}))
                .unwrap_err();
        assert_eq!(no.status, 409);
        no.text
    };
    for kept in [false, true] {
        let p = place(&format!("fp-none-{kept}"), kept);
        assert!(refused(&p).contains("no copy online"));
        assert_eq!(p.e.finish_by(p.project).unwrap()["can"], "");
    }
    let o = online("fp-set");
    let can = o.p.e.finish_by(o.p.project).unwrap();
    assert_eq!(
        (&can["can"], &can["repo"], &can["base"], &can["online"]),
        (
            &json!("github"),
            &json!("acme/widget"),
            &json!("main"),
            &json!(false)
        )
    );
    std::fs::write(o.p.dir.join("reader"), "").unwrap();
    assert!(refused(&o.p).contains("may not send work to acme/widget"));
    std::fs::remove_file(o.p.dir.join("reader")).unwrap();
    std::fs::write(o.p.dir.join("down"), "gh: not signed in").unwrap();
    assert!(refused(&o.p).contains("gh auth login"));
    std::fs::remove_file(o.p.dir.join("down")).unwrap();
    // Work of the project's own that is not online yet.
    git(
        &o.folder(),
        &["commit", "-q", "--allow-empty", "-m", "nothing"],
    );
    std::fs::write(o.folder().join("own.txt"), "mine\n").unwrap();
    git(&o.folder(), &["add", "own.txt"]);
    git(&o.folder(), &["commit", "-q", "-m", "My own change"]);
    assert!(refused(&o.p).contains("My own change"));
    git(&o.folder(), &["push", "-q", "origin", "main"]);
    // What is pushed goes to another place than what is fetched.
    let fork = "https://github.com/pat/widget.git";
    git(&o.folder(), &["config", "remote.origin.pushurl", fork]);
    assert!(refused(&o.p).contains("only that works so far"));
    git(&o.folder(), &["config", "--unset", "remote.origin.pushurl"]);
    git(
        &o.folder(),
        &[
            "config",
            "remote.origin.url",
            "https://gitlab.com/acme/widget.git",
        ],
    );
    assert!(refused(&o.p).contains("not on github.com"));
    assert_eq!(o.p.e.finish_by(o.p.project).unwrap()["can"], "elsewhere");
}

#[test]
fn a_finish_goes_only_where_the_person_was_shown_it_goes() {
    let o = online("fp-shown");
    let t = o.p.task("a.txt", "two\n");
    let shown = |online: Value| o.p.e.finish_shown(t, &json!({ "online": online }));
    assert!(shown(Value::Null).is_ok());
    assert_eq!(shown(json!("acme/widget")).unwrap_err().status, 409);
    o.p.e
        .set_finish_by(o.p.project, &json!({"online": true}))
        .unwrap();
    // Nobody has seen combined work by itself, so none of it is sent.
    let alone = json!({"goes_in": true});
    assert!(o.p.e.set_after_combine(o.p.project, &alone).is_err());
    let no = shown(Value::Null).unwrap_err();
    assert_eq!(no.api.unwrap()["finish_online"]["repo"], "acme/widget");
    assert!(shown(json!("acme/widget")).is_ok());
    assert_eq!(o.p.e.diff_to_finish(t).unwrap()["online"]["title"], "t");
}

#[test]
fn a_project_that_did_not_choose_it_asks_nothing_of_anybody_online() {
    let o = online("fp-off");
    let t = o.p.task("a.txt", "two\n");
    let done = o.p.finish(t).unwrap();
    assert!(done["merge_commit"].is_string(), "{done}");
    o.look();
    assert!(!o.p.dir.join("log").exists(), "gh was asked");
    assert_eq!(
        git(&o.up(), &["branch", "--format=%(refname:short)"]),
        "main"
    );
}

#[test]
fn a_command_for_all_that_was_finished_together_runs_for_what_was_merged_online() {
    let o = Online::on("fp-group");
    let runs = o.p.dir.join("runs");
    let body =
        json!({"command": "", "group": format!("echo $WORKROOM_TASKS >> '{}'", runs.display())});
    o.p.e.set_after_finish(o.p.project, &body).unwrap();
    let (one, two) = (o.p.task("a.txt", "two\n"), o.p.task("b.txt", "two\n"));
    o.finish(one);
    o.finish(two);
    o.there(&["merge", "7"]);
    o.there(&["merge", "8"]);
    o.look();
    o.p.wait("it ran", || {
        std::fs::read_to_string(&runs).is_ok_and(|t| t.ends_with('\n'))
    });
    let ran = std::fs::read_to_string(&runs).unwrap();
    assert!(ran.contains(&one.to_string()), "{ran}");
}

impl Online {
    /// The task's work goes on after it was sent.
    fn goes_on(&self, t: i64, file: &str, words: &str) {
        self.p.works(t, file, words);
        self.p
            .set("UPDATE tasks SET head_sha = 'newer' WHERE id = ?1", t);
    }

    /// The task is open, and its change now is `patch` on top of the project.
    fn has_left(&self, t: i64, patch: &str) {
        assert_eq!(self.p.state(t), "idle", "{}", self.said(t));
        assert!(self.wt(t).exists() && self.row(t).is_null());
        let diff = self.p.e.diff(t).unwrap();
        assert!(text(&diff, "patch").contains(patch), "{diff}");
    }
}

#[test]
fn one_merged_just_before_more_of_it_came_does_not_finish_the_task() {
    let o = Online::on("fp-lost");
    let t = o.p.task("a.txt", "one\nfirst\n");
    o.finish(t);
    o.goes_on(t, "a.txt", "one\nfirst\nsecond\n");
    // Somebody merges it right after Workroom asked how it stands, and its branch stays there.
    let (gh, real) = (o.p.dir.join("gh"), o.p.dir.join("gh-real"));
    std::fs::rename(&gh, &real).unwrap();
    let fake = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake_gh_pulls.py");
    let (d, up) = (o.p.dir.display(), o.up().display().to_string());
    let branch = format!("refs/heads/{}", text(&o.row(t), "branch"));
    let words = format!(
        "'{}' \"$@\"; s=$?\ncase \"$*\" in *state=all*) [ -e '{d}/once' ] || {{ touch '{d}/once'\n\
         b=$(git -C '{up}' rev-parse '{branch}'); python3 '{fake}' '{d}' merge 7 squash bob\n\
         git -C '{up}' update-ref '{branch}' $b; }};; esac\nexit $s",
        real.display()
    );
    crate::test_script::script(&gh, &words);
    o.finish(t);
    o.look();
    assert_eq!(o.p.read("a.txt"), "one\nfirst\n");
    o.has_left(t, "+second");
    assert!(
        o.said(t).contains("without the last of what you sent"),
        "{}",
        o.said(t)
    );
    let said = o.p.e.task_status(t, 0).unwrap();
    assert_eq!(said["standing"], "sent_back");
    let why = "it was merged online without all of what was sent";
    assert_eq!(said["kept_out"], json!({"why": why, "mended": false}));
    // The rest goes as a pull request of its own.
    o.finish(t);
    o.there(&["merge", "8", "squash", "bob"]);
    o.look();
    assert_eq!(
        (o.p.state(t), o.p.read("a.txt")),
        ("merged".into(), "one\nfirst\nsecond\n".into())
    );
}

#[test]
fn one_whose_branch_was_set_back_or_changed_before_it_was_merged_keeps_the_rest_here() {
    // Set back to the first part.
    let o = Online::on("fp-set-back");
    let t = o.p.task("a.txt", "one\nfirst\n");
    let base = o.tip();
    o.finish(t);
    let first = text(&o.row(t), "sent").to_string();
    o.goes_on(t, "b.txt", "second\n");
    o.finish(t);
    o.there(&["back", "7", &first]);
    o.there(&["merge", "7", "squash", "bob"]);
    o.look();
    o.has_left(t, "+second");
    assert!(!text(&o.p.e.diff(t).unwrap(), "patch").contains("+first"));
    // Set back to before all of it, with something else in its place.
    let t = o.p.task("c.txt", "mine\n");
    o.finish(t);
    o.there(&["back", "8", &base]);
    o.there(&["add", "8", "d.txt", "theirs"]);
    o.there(&["merge", "8", "squash", "bob"]);
    o.look();
    o.has_left(t, "+mine");
    assert!(o.said(t).contains("did not have what you sent"));
}

#[test]
fn work_shown_as_going_into_the_project_never_goes_online_and_the_other_way_round() {
    let o = online("fp-turned");
    let turn = |online: bool| {
        let set = json!({ "online": online });
        o.p.e.set_finish_by(o.p.project, &set).unwrap();
    };
    let t = o.p.task("a.txt", "two\n");
    for on in [true, false] {
        o.p.held(|| {
            assert_eq!(o.p.finish(t).unwrap()["in_line"], true);
            turn(on);
        });
        o.p.walk();
        o.p.wait("it left", || o.p.view(t)["state"] == "left");
        let words = text(&o.p.view(t), "words").to_string();
        let said = if on {
            "goes online now"
        } else {
            "goes straight into it now"
        };
        assert!(words.contains(said), "{words}");
    }
    assert_eq!((o.pulls().len(), o.p.read("a.txt")), (0, "one\n".into()));
}

#[test]
fn what_is_in_a_pull_request_is_followed_and_added_to_after_the_setting_is_turned_off() {
    let o = Online::on("fp-off-open");
    let t = o.p.task("a.txt", "one\nfirst\n");
    o.p.held(|| {
        o.p.finish(t).unwrap();
    });
    // Cut on its way, and turned off before Workroom goes on.
    o.p.cut("online-opened", || o.p.walk());
    let off = json!({"online": false});
    o.p.e.set_finish_by(o.p.project, &off).unwrap();
    let o = again(o);
    o.p.wait("it is sent", || o.row(t)["state"] == "open");
    o.goes_on(t, "a.txt", "one\nfirst\nsecond\n");
    let ask = o.p.e.diff_to_finish(t).unwrap()["online"].clone();
    assert_eq!(ask["number"], 7, "{ask}");
    o.finish(t);
    assert_eq!((o.pulls().len(), o.p.read("a.txt")), (1, "one\n".into()));
    o.there(&["merge", "7", "merge", "bob"]);
    o.look();
    assert_eq!(
        (o.p.state(t), o.p.read("a.txt")),
        ("merged".into(), "one\nfirst\nsecond\n".into())
    );
    // The next one goes straight in.
    let next = o.p.task("b.txt", "two\n");
    assert!(o.p.finish(next).unwrap()["merge_commit"].is_string());
}

#[test]
fn one_merged_into_another_branch_can_be_let_go_or_finished_again_or_comes_in_later() {
    let o = Online::on("fp-elsewhere");
    let all: Vec<i64> = ["a.txt", "b.txt", "c.txt"]
        .iter()
        .map(|f| o.p.task(f, "two\n"))
        .collect();
    for (n, t) in all.iter().enumerate() {
        let n = (7 + n).to_string();
        o.finish(*t);
        o.there(&["onto", &n, "next"]);
        o.there(&["merge", &n, "merge", "bob"]);
    }
    o.look();
    for t in &all {
        let place = o.p.view(*t);
        assert_eq!(
            (&place["kind"], &place["still"], text(&place, "words")),
            (
                &json!("elsewhere"),
                &json!(true),
                "Merged online, but not into main"
            )
        );
        assert_eq!(o.p.e.standing_word(*t), "online_back");
    }
    let said = o.said(all[0]);
    o.look();
    assert_eq!(o.said(all[0]), said, "it is said once");
    // Let go of, the task is as it was before Finish.
    o.p.e.pull_take_back(all[0]).unwrap();
    assert_eq!(o.p.e.standing_word(all[0]), "ready");
    assert!(o.said(all[0]).contains("is not waited for any more"));
    // Finished again, it gets one of its own.
    o.finish(all[1]);
    assert_eq!(
        (&o.row(all[1])["number"], &o.row(all[1])["state"]),
        (&json!(10), &json!("open"))
    );
    // Or the other branch goes into main, and that is that.
    let next = git(&o.up(), &["rev-parse", "next"]);
    git(&o.up(), &["update-ref", "refs/heads/main", &next]);
    o.look();
    assert_eq!(o.p.state(all[2]), "merged");
}

#[test]
fn one_merged_as_a_commit_that_is_not_said_is_asked_about_again() {
    let o = Online::on("fp-as-none");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.there(&["merge", "7", "merge", "bob"]);
    o.there(&["say", "7", "mergeCommit", "none"]);
    o.look();
    assert_eq!(
        (&o.row(t)["state"], o.p.view(t)["still"].clone()),
        (&json!("open"), json!(false))
    );
    o.there(&["say", "7", "mergeCommit", "known"]);
    o.look();
    assert_eq!(o.p.state(t), "merged");
}

#[test]
fn the_command_after_finish_waits_for_the_person_where_a_merge_there_held_something_of_its_own() {
    let o = Online::on("fp-in-merge");
    let runs = o.p.dir.join("runs");
    let command = json!({"command": format!("echo x >> '{}'", runs.display())});
    o.p.e.set_after_finish(o.p.project, &command).unwrap();
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.there(&["push", "c.txt", "three"]);
    o.there(&["update", "7"]);
    let (branch, tmp) = (text(&o.row(t), "branch").to_string(), o.p.dir.join("tmp"));
    let at = tmp.to_str().unwrap();
    git(&o.up(), &["worktree", "add", "-q", "--detach", at, &branch]);
    std::fs::write(tmp.join("hidden.txt"), "nobody read this\n").unwrap();
    git(&tmp, &["add", "-A"]);
    git(&tmp, &["commit", "-q", "--amend", "--no-edit"]);
    o.there(&["back", "7", &git(&tmp, &["rev-parse", "HEAD"])]);
    o.there(&["merge", "7", "squash", "bob"]);
    o.look();
    assert_eq!(o.p.state(t), "merged");
    assert!(o.folder().join("hidden.txt").exists() && !runs.exists());
    assert!(o.said(t).contains("nobody read that here"), "{}", o.said(t));
}

#[test]
fn a_cut_finish_puts_nothing_back_that_was_taken_out_online_meanwhile() {
    let o = Online::on("fp-cut-back");
    let t = o.p.task("a.txt", "one\nfirst\n");
    o.finish(t);
    let first = text(&o.row(t), "sent").to_string();
    o.goes_on(t, "key.txt", "not for others\n");
    o.finish(t);
    std::fs::remove_file(o.wt(t).join("key.txt")).unwrap();
    o.goes_on(t, "a.txt", "one\nfirst\nthird\n");
    o.p.held(|| {
        o.p.finish(t).unwrap();
    });
    o.p.cut("online-kept", || o.p.walk());
    o.there(&["back", "7", &first]);
    let branch = format!("refs/heads/{}", text(&o.row(t), "branch"));
    let o = again(o);
    o.p.wait("it is sent", || o.row(t)["state"] == "open");
    let there = git(&o.up(), &["rev-list", "--objects", &branch]);
    assert!(!there.contains("key.txt"), "{there}");
    o.there(&["merge", "7", "squash", "bob"]);
    o.look();
    assert_eq!(
        (o.p.state(t), o.p.read("a.txt")),
        ("merged".into(), "one\nfirst\nthird\n".into())
    );
}

#[test]
fn one_merged_while_a_finish_of_more_was_cut_is_seen_and_the_rest_stays() {
    let o = Online::on("fp-cut-merged");
    let t = o.p.task("a.txt", "one\nfirst\n");
    o.finish(t);
    o.goes_on(t, "b.txt", "second\n");
    o.p.held(|| {
        o.p.finish(t).unwrap();
    });
    o.p.cut("online-kept", || o.p.walk());
    o.there(&["merge", "7", "squash", "bob"]);
    let o = again(o);
    o.p.wait("it left the line", || !o.p.e.in_finish_line(t));
    o.look();
    assert_eq!(o.p.read("a.txt"), "one\nfirst\n");
    o.has_left(t, "+second");
}

#[test]
fn an_edit_by_hand_is_kept_when_an_earlier_part_was_merged() {
    let o = Online::on("fp-by-hand");
    let t = o.p.task("a.txt", "one\nfirst\n");
    o.finish(t);
    o.goes_on(t, "b.txt", "second\n");
    std::fs::write(o.wt(t).join("e.txt"), "by hand\n").unwrap();
    o.there(&["push", "c.txt", "three"]);
    o.there(&["merge", "7", "squash", "bob"]);
    o.look();
    o.has_left(t, "+by hand");
    assert_eq!(
        std::fs::read_to_string(o.wt(t).join("c.txt")).unwrap(),
        "three\n"
    );
}

#[test]
fn where_the_check_waits_for_finish_only_work_that_passed_it_is_sent() {
    let o = Online::on("fp-check-first");
    let sql = project_folder::set("check_command = 'x', check_when = 'finish'", 1);
    o.p.set(&sql, o.p.project);
    let (one, two) = (o.p.task("a.txt", "two\n"), o.p.task("b.txt", "two\n"));
    let diff = o.p.e.diff_to_finish(one).unwrap();
    assert_eq!(
        (&diff["check_first"], &diff["online"]["repo"]),
        (&json!(true), &json!("acme/widget"))
    );
    for t in [one, two] {
        o.p.check(t, "running");
        assert_eq!(o.p.finish(t).unwrap()["in_line"], true);
    }
    o.p.walk();
    assert!(o.pulls().is_empty(), "nothing goes before its check ended");
    o.p.set("UPDATE checks SET state = 'passed' WHERE task_id = ?1", one);
    o.p.set("UPDATE checks SET state = 'failed' WHERE task_id = ?1", two);
    o.p.walk();
    o.p.wait("one is sent", || o.row(one)["state"] == "open");
    o.p.wait("the other left", || o.p.view(two)["state"] == "left");
    assert_eq!(o.pulls().len(), 1);
}

impl Online {
    /// Another project, a repository of its own without a copy online, which tasks of this one may change too.
    fn beside(&self, name: &str) -> i64 {
        let folder = self.p.dir.join(name);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("a.txt"), "one\n").unwrap();
        for args in [&["init", "-q", "-b", "main"][..], &["add", "-A"]] {
            git(&folder, args);
        }
        git(&folder, &["commit", "-q", "-m", "first"]);
        let id = self
            .p
            .e
            .db(|c| project_folder::for_a_test(c, name, &folder.to_string_lossy()))
            .unwrap();
        let also = json!({ "projects": [id] });
        self.p.e.set_together(self.p.project, &also).unwrap();
        id
    }

    /// The task `id` works there too from now on: its copy of that project.
    fn also_works_in(&self, id: i64, other: i64) -> PathBuf {
        self.p.e.make_parts(id, &[other]).unwrap();
        self.p.e.parts_worktrees(id, "person").unwrap();
        let part = self.p.e.parts_of(id).unwrap().remove(0);
        PathBuf::from(text(&part, "worktree"))
    }

    /// What it changed there, as the end of its turn keeps it.
    fn changes_there(&self, id: i64, there: &Path) {
        std::fs::write(there.join("d.txt"), "new\n").unwrap();
        worktree::commit_all(there, "there", "test").unwrap();
        self.p.e.name_parts(id, &self.wt(id)).unwrap();
    }

    /// Why its Finish cannot go in, as its confirm would say it.
    fn why_not(&self, id: i64) -> String {
        text(&self.p.e.diff_to_finish(id).unwrap()["online"], "why").to_string()
    }
}

#[test]
fn work_in_several_projects_goes_in_nowhere_while_one_of_them_sends_its_work_online() {
    let o = Online::on("fp-several");
    let docs = o.beside("docs");
    let by = |project: i64, how: &str| {
        let sql = &project_folder::set("finish_by = ?1", 2);
        o.p.e
            .db(|c| db::exec(c, sql, params![how, project]))
            .unwrap()
    };
    let t = o.p.task("a.txt", "two\n");
    let there = o.also_works_in(t, docs);
    // It may change the other one, and did not: its work is of this project alone.
    assert_eq!(o.why_not(t), "");
    assert!(o
        .p
        .e
        .finish_shown(t, &json!({"online": "acme/widget"}))
        .is_ok());

    o.changes_there(t, &there);
    let why = o.why_not(t);
    assert!(
        why.contains("also changed the project \"docs\"")
            && why.contains("It goes into the project")
    );
    let before = o.tip();
    let refused = |what: &str| {
        let shown = o.p.e.finish_shown(t, &Value::Null).unwrap_err();
        assert!(shown.text.contains(what), "shown, without {what:?}");
        let no = o.p.finish(t).unwrap_err();
        assert!(
            no.status == 409 && no.text.contains(what),
            "finished, without {what:?}"
        );
        assert!(o.p.e.finish_row(t).is_none(), "it stands in no line");
        assert!(!o.p.dir.join("docs/d.txt").exists() && o.tip() == before);
    };
    refused("several projects can't go in through a pull request");
    // The other project's choice counts as much, and is the one that is named.
    by(o.p.project, "");
    by(docs, "pull_request");
    refused("In the settings of \"docs\"");

    // Chosen while the task waits: its turn sends it back, with nothing in anywhere.
    by(docs, "");
    let line = o.p.e.finish_begin(o.p.project).unwrap();
    assert_eq!(o.p.finish(t).unwrap()["in_line"], true);
    by(docs, "pull_request");
    drop(line);
    o.p.e.finish_soon();
    o.p.wait("it left the line", || o.p.e.left_finish_line(t));
    o.p.wait("the conversation says why", || {
        o.said(t).contains("In the settings of")
    });
    assert!(!o.p.dir.join("docs/d.txt").exists() && o.tip() == before);

    by(docs, "");
    o.p.finish(t).unwrap();
    o.p.wait("it is in both", || o.p.state(t) == "merged");
    assert!(o.p.dir.join("docs/d.txt").exists() && o.folder().join("a.txt").exists());
    assert!(o.pulls().is_empty());
}

#[test]
fn one_that_changed_another_project_after_it_went_online_is_taken_back_first() {
    let o = Online::on("fp-several-open");
    let docs = o.beside("docs");
    let t = o.p.task("a.txt", "two\n");
    let there = o.also_works_in(t, docs);
    // Only this project's work so far: it goes online like any other.
    o.finish(t);
    assert_eq!(o.row(t)["state"], "open");
    o.p.e
        .set_finish_by(o.p.project, &json!({"online": false}))
        .unwrap();
    o.changes_there(t, &there);
    assert!(o.why_not(t).contains("Take its pull request back"));
    o.p.e.pull_take_back(t).unwrap();
    assert_eq!(o.why_not(t), "");
    o.p.finish(t).unwrap();
    o.p.wait("it is in both", || o.p.state(t) == "merged");
    assert!(o.p.dir.join("docs/d.txt").exists());
}

#[test]
fn what_ended_online_without_coming_in_does_not_hold_a_finish_into_the_project() {
    // Its branch went there, and no pull request could be opened for it.
    let o = Online::on("fp-not-opened");
    let t = o.p.task("a.txt", "two\n");
    let down = o.p.dir.join("down");
    std::fs::write(&down, "gh: Validation Failed\t-X POST").unwrap();
    o.finish(t);
    assert_eq!(
        (&o.row(t)["state"], &o.row(t)["number"]),
        (&json!("sending"), &json!(0))
    );
    // And one that was closed there.
    std::fs::remove_file(&down).unwrap();
    let closed = o.p.task("b.txt", "two\n");
    o.finish(closed);
    let number = o.row(closed)["number"].to_string();
    o.there(&["close", &number, "bob"]);
    o.look();
    assert_eq!(o.row(closed)["state"], "closed");

    let off = json!({"online": false});
    o.p.e.set_finish_by(o.p.project, &off).unwrap();
    for id in [t, closed] {
        assert!(o.p.e.finish_shown(id, &json!({})).is_ok());
        o.p.finish(id).unwrap();
        o.p.wait("it is in the project", || o.p.state(id) == "merged");
        o.look();
        assert_eq!(o.row(id), Value::Null, "nothing is followed online");
        assert!(o.p.view(id).is_null(), "nor said of it");
        let said =
            o.p.e
                .record_entries(Some(id), Some("task.merge"), 9)
                .unwrap();
        assert!(
            !said.to_string().contains("pull_request"),
            "it did not come by one"
        );
    }
}

#[test]
fn work_in_another_project_that_came_after_it_was_sent_is_not_lost_when_that_is_merged() {
    // Named by the task's own commit as at the end of a turn, or not yet: a stop came between, or it was committed by hand.
    for named in [true, false] {
        let o = Online::on(&format!("fp-later-there-{named}"));
        let docs = o.beside("docs");
        let t = o.p.task("a.txt", "two\n");
        let there = o.also_works_in(t, docs);
        o.finish(t);
        if named {
            o.changes_there(t, &there);
        } else {
            std::fs::write(there.join("d.txt"), "new\n").unwrap();
            worktree::commit_all(&there, "there", "test").unwrap();
        }
        o.there(&["merge", "7", "squash", "bob"]);
        o.look();
        assert_ne!(o.p.state(t), "merged", "named: {named}");
        assert!(there.join("d.txt").exists(), "its copy there stays");
        // What it has now is what is shown and finished, with no step between.
        o.p.e
            .set_finish_by(o.p.project, &json!({"online": false}))
            .unwrap();
        o.p.finish(t).unwrap();
        o.p.wait("it is in both", || o.p.state(t) == "merged");
        assert!(o.p.dir.join("docs/d.txt").exists() && o.folder().join("a.txt").exists());
    }
}

/// The repository got another name on GitHub, which answers to both, and the person set the project's remote to the new
/// one, as GitHub says to.
#[test]
fn more_work_goes_into_the_open_pull_request_after_the_repository_was_renamed() {
    let o = Online::on("fp-renamed");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    let first = o.row(t);
    o.answers_to("widget-two", &o.p.dir);
    o.goes_to("widget-two", &o.up());
    o.p.works(t, "a.txt", "two\nthree\n");
    o.p.set("UPDATE tasks SET head_sha = 'newer' WHERE id = ?1", t);
    // The press learns the name. They were told that it opens one, so it says where the work goes before it is sent.
    let press = || o.p.e.finish_shown(t, &json!({"online": "acme/widget-two"}));
    let no = press().unwrap_err();
    assert!(
        no.text.contains("#7 is open in acme/widget-two"),
        "{}",
        no.text
    );
    assert_eq!(
        (&no.api.unwrap()["finish_online"], &o.asks_first(t)),
        (
            &o.asks_first(t),
            &o.p.e.diff_to_finish(t).unwrap()["online"]
        )
    );
    assert_eq!(
        o.asks_first(t)["number"],
        7,
        "the confirm says that it goes into this one"
    );
    assert!(press().is_ok());
    o.finish(t);
    let there: Vec<_> = o
        .pulls()
        .iter()
        .map(|p| (p["number"].clone(), p["state"].clone()))
        .collect();
    assert_eq!(there, [(json!(7), json!("OPEN"))], "{}", o.said(t));
    assert_eq!(o.row(t)["branch"], first["branch"]);
    assert_eq!(o.row(t)["repo"], "acme/widget-two");
    o.there(&["merge", "7", "squash", "bob"]);
    o.look();
    assert_eq!(o.p.state(t), "merged", "{}", o.said(t));
    assert_eq!(o.p.read("a.txt"), "two\nthree\n");
}

/// What the page reads again and again, a task's changes and how it stands, goes by what is known here. The clock's look at
/// the pull requests learns the repository's new name, and keeps it.
#[test]
fn reading_a_task_asks_github_nothing_and_a_look_keeps_the_repositorys_new_name() {
    let o = Online::on("fp-renamed-read");
    let rules = json!({"online": true, "rules": true, "hold": "a.txt"});
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.p.e.set_finish_by(o.p.project, &rules).unwrap();
    o.answers_to("widget-two", &o.p.dir);
    o.goes_to("widget-two", &o.up());
    o.p.works(t, "a.txt", "two\nthree\n");
    o.p.set("UPDATE tasks SET head_sha = 'newer' WHERE id = ?1", t);
    let asked = || std::fs::read_to_string(o.p.dir.join("log")).unwrap();
    let before = asked();
    let ask = o.p.e.diff_to_finish(t).unwrap()["online"].clone();
    assert_eq!(
        (&ask["repo"], &ask["held"]),
        (&json!("acme/widget-two"), &json!("a.txt"))
    );
    assert_eq!(o.p.e.task_status(t, 0).unwrap()["person_merges"], "a.txt");
    assert_eq!(asked(), before, "nothing was asked of GitHub");
    o.look();
    assert_ne!(asked(), before);
    assert_eq!(o.row(t)["repo"], "acme/widget-two");
    assert_eq!(o.asks_first(t)["number"], 7);
}

/// The project was given another repository, a copy of the first, which has a number 7 of somebody else's.
#[test]
fn another_repositorys_pull_request_of_the_same_number_is_not_taken_for_the_tasks() {
    let o = Online::on("fp-copy");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    let copy = o.p.dir.join("copy");
    std::fs::create_dir(&copy).unwrap();
    let up = copy.join("online.git");
    git(
        &o.up(),
        &["clone", "-q", "--bare", ".", &up.to_string_lossy()],
    );
    git(&up, &["branch", "theirs", "main"]);
    let mut theirs = o.pulls();
    theirs[0]["branch"] = json!("theirs");
    std::fs::write(copy.join("pulls.json"), json!(theirs).to_string()).unwrap();
    o.answers_to("widget-copy", &copy);
    o.goes_to("widget-copy", &up);
    o.p.works(t, "a.txt", "two\nthree\n");
    o.p.set("UPDATE tasks SET head_sha = 'newer' WHERE id = ?1", t);
    let ask = o.asks_first(t);
    assert_eq!(
        (&ask["repo"], &ask["number"]),
        (&json!("acme/widget-copy"), &Value::Null),
        "the confirm says that a new one is opened: {ask}"
    );
    // There is nothing of the task's to bring in from there.
    let (task, project) = (
        o.p.e.row("tasks", t).unwrap(),
        o.p.e.row("projects", o.p.project).unwrap(),
    );
    assert!(!o.p.e.pull_added_in(&task, &project).unwrap());
    // The push is refused there: the task's is the one it was, in the repository it is in.
    let hook = up.join("hooks/pre-receive");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    o.finish(t);
    let row = o.row(t);
    assert_eq!(
        (&row["repo"], &row["number"], &row["state"]),
        (&json!("acme/widget"), &json!(7), &json!("open")),
        "{}",
        o.said(t)
    );
    std::fs::remove_file(&hook).unwrap();
    o.finish(t);
    let row = o.row(t);
    assert_eq!(
        (&row["repo"], &row["number"]),
        (&json!("acme/widget-copy"), &json!(8)),
        "{}",
        o.said(t)
    );
    let said = "Its earlier pull request #7 in acme/widget is not followed any more";
    // It is said a moment after the task has left the line.
    o.p.wait("the earlier one is named", || o.said(t).contains(said));
}

/// GitHub cannot say whether a repository of another name is the same one: nothing is sent on a guess.
#[test]
fn with_github_away_a_renamed_repository_gets_no_second_pull_request() {
    let o = Online::on("fp-renamed-away");
    let t = o.p.task("a.txt", "two\n");
    o.finish(t);
    o.goes_to("widget-two", &o.up());
    o.p.works(t, "a.txt", "two\nthree\n");
    o.p.set("UPDATE tasks SET head_sha = 'newer' WHERE id = ?1", t);
    std::fs::write(o.p.dir.join("down"), "error connecting to api.github.com\n").unwrap();
    let no =
        o.p.e
            .finish_shown(t, &json!({"online": "acme/widget-two"}))
            .unwrap_err();
    assert!(no.text.contains("could not be asked"), "{}", no.text);
    assert_eq!(o.row(t)["repo"], "acme/widget");
}
