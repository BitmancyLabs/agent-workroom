//! What a finish cut half way left in the project (`cut.rs`).

use super::*;

/// A project whose task changed `a.txt` and added `new.txt`, while the project got `b.txt`; plain when `kept`.
struct Cut {
    temp: Temp,
    dir: PathBuf,
    wt: PathBuf,
    was: String,
    tip: String,
    work: String,
    how: Join,
}

fn cut(name: &str, kept: bool) -> Cut {
    let (temp, dir, wt) = if kept {
        let temp = temp(name);
        let dir = temp.join("Family");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        start_history(&dir, &temp.join("history/f.git"), "start").unwrap();
        let wt = temp.join("t1");
        (temp, dir, wt)
    } else {
        repo(name)
    };
    let was = head(&dir).unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("a.txt"), "the task's\n").unwrap();
    std::fs::write(wt.join("new.txt"), "new\n").unwrap();
    let work = commit_all(&wt, "work", "agent").unwrap().unwrap();
    std::fs::write(dir.join("b.txt"), "b\n").unwrap();
    let tip = if kept {
        save_folder(&dir, "yours").unwrap().unwrap()
    } else {
        commit_all(&dir, "b", "test").unwrap().unwrap()
    };
    let how = if kept { Join::Keep } else { Join::Finish };
    Cut {
        temp,
        dir,
        wt,
        was,
        tip,
        work,
        how,
    }
}

impl Cut {
    fn look(&self) -> HalfDone {
        let s = Sides {
            repo: &self.dir,
            was: &self.was,
            base: "main",
            tip: &self.tip,
            work: &self.work,
            made: &[],
        };
        let beside = self.temp.join("beside");
        let found = half_done(&s, self.how, &beside).unwrap();
        assert!(!beside.exists(), "nothing stays of the look");
        found
    }

    /// What a finish does before its commit, and no more.
    fn stage(&self) {
        let how: &[&str] = match self.how {
            Join::Keep => &["merge", "--no-ff", "--no-commit"],
            _ => &["merge", "--squash", "--no-commit"],
        };
        let id = ["-c", "user.name=t", "-c", "user.email=t@localhost"];
        // A clash ends it with an error, which is what is looked at then.
        let _ = run(&self.dir, &[&id[..], how, &[self.work.as_str()]].concat());
    }

    fn read(&self, f: &str) -> String {
        std::fs::read_to_string(self.dir.join(f)).unwrap_or_else(|_| "(none)".into())
    }
}

#[test]
fn what_a_cut_finish_staged_is_its_own_and_is_taken_back() {
    for kept in [false, true] {
        let c = cut(if kept { "cut-own-kept" } else { "cut-own" }, kept);
        assert_eq!(c.look(), HalfDone::Nothing);
        c.stage();
        assert_eq!(c.read("a.txt"), "the task's\n");
        assert_eq!(c.look(), HalfDone::Ours, "kept: {kept}");
        // An edit to a file the finish has nothing to do with is no part of it, and stays.
        std::fs::write(c.dir.join("b.txt"), "mine\n").unwrap();
        assert_eq!(c.look(), HalfDone::Ours);
        take_back(&c.dir).unwrap();
        assert_eq!(c.look(), HalfDone::Nothing);
        assert_eq!(
            (c.read("a.txt"), c.read("new.txt"), c.read("b.txt")),
            ("one\n".into(), "(none)".into(), "mine\n".into())
        );
        assert_eq!(head(&c.dir).unwrap(), c.tip);
    }
}

#[test]
fn an_edit_in_what_a_cut_finish_staged_is_never_taken_for_its_own() {
    for kept in [false, true] {
        let c = cut(if kept { "cut-edit-kept" } else { "cut-edit" }, kept);
        c.stage();
        // Changed since, in the folder only, and then staged too.
        std::fs::write(c.dir.join("a.txt"), "mine\n").unwrap();
        assert_eq!(c.look(), HalfDone::Unsure(vec!["a.txt".into()]));
        git(&c.dir, &["add", "a.txt"]).unwrap();
        assert_eq!(c.look(), HalfDone::Unsure(vec!["a.txt".into()]));
        assert_eq!(c.read("a.txt"), "mine\n");
        // The person says to take it back: their edit is kept beside.
        let copies = take_back_beside(&c.dir, &["a.txt".into()], "as it was").unwrap();
        assert_eq!(copies, ["a (as it was).txt"]);
        assert_eq!(c.read("a (as it was).txt"), "mine\n");
        assert_eq!(c.read("a.txt"), "one\n");
        assert_eq!(c.look(), HalfDone::Nothing);
    }
}

#[test]
fn staged_work_of_the_persons_own_is_not_a_cut_finish() {
    let c = cut("cut-staged", false);
    std::fs::write(c.dir.join("mine.txt"), "mine\n").unwrap();
    git(&c.dir, &["add", "mine.txt"]).unwrap();
    assert!(matches!(c.look(), HalfDone::Unsure(files) if files.contains(&"mine.txt".into())));
    // Nor is one staged on a base that has moved since.
    git(&c.dir, &["rm", "-q", "--cached", "mine.txt"]).unwrap();
    c.stage();
    commit_all(&c.wt, "nothing", "agent").unwrap();
    let moved = Cut {
        tip: c.was.clone(),
        ..c
    };
    assert!(matches!(moved.look(), HalfDone::Unsure(_)));
}

#[test]
fn a_clash_left_marked_is_its_own_until_someone_wrote_in_it() {
    let c = cut("cut-clash", true);
    std::fs::write(c.dir.join("a.txt"), "yours\n").unwrap();
    let tip = save_folder(&c.dir, "yours too").unwrap().unwrap();
    let c = Cut { tip, ..c };
    c.stage();
    assert_eq!(unmerged(&c.dir).unwrap(), ["a.txt"]);
    assert_eq!(c.look(), HalfDone::Ours);
    let marked = c.read("a.txt");
    std::fs::write(c.dir.join("a.txt"), format!("{marked}more\n")).unwrap();
    assert_eq!(c.look(), HalfDone::Unsure(vec!["a.txt".into()]));
}

#[test]
fn the_commits_a_branch_got_are_told_with_their_messages() {
    let c = cut("cut-after", false);
    assert!(commits_after(&c.dir, &c.tip, "main").unwrap().is_empty());
    let sha = merge(
        &c.dir,
        "main",
        &c.was,
        &c.work,
        "Merge task T1: x (Workroom)",
    )
    .unwrap();
    let after = commits_after(&c.dir, &c.was, "main").unwrap();
    assert_eq!(after.len(), 2);
    assert_eq!(after[0].0, sha);
    assert!(after[0].1.starts_with("Merge task T1: x (Workroom)"));
}
