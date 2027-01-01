//! A person's file that an ignore rule leaves out is in no commit, and git writes over it without a word. Nothing that
//! writes into a project's own folder may.

use super::*;
use std::collections::BTreeMap;

const MINE: &str = "the only copy\n";

fn put(top: &Path, file: &str, text: &str) {
    let at = top.join(file);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, text).unwrap();
}

fn read(top: &Path, file: &str) -> String {
    std::fs::read_to_string(top.join(file)).unwrap_or_default()
}

/// A git project with `rules` in its `.gitignore`, the person's ignored `file` in its folder, and a task that takes the
/// rules away and commits `theirs`. Gives the task's commit too.
fn git_project(name: &str, rules: &str, file: &str, theirs: &str) -> (Temp, PathBuf, String) {
    let (t, dir, wt) = repo(name);
    put(&dir, ".gitignore", rules);
    commit_all(&dir, "rules", "test").unwrap().unwrap();
    put(&dir, file, MINE);
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, ".gitignore", "");
    put(&wt, theirs, "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    (t, dir, work)
}

/// The same with a plain folder whose history Workroom keeps.
fn plain_folder(name: &str) -> (Temp, PathBuf, String) {
    let t = temp(name);
    let dir = t.join("Marketing");
    put(&dir, ".gitignore", "private/\n");
    put(&dir, "plan.md", "plan\n");
    put(&dir, "private/list.txt", MINE);
    start_history(&dir, &t.join("history/marketing.git"), "first").unwrap();
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, ".gitignore", "");
    put(&wt, "private/list.txt", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    (t, dir, work)
}

#[test]
fn a_finish_does_not_write_over_an_ignored_file_and_goes_through_once_it_is_moved() {
    let (_t, dir, work) = git_project("ignored", ".env\n", ".env", ".env");
    let before = head(&dir).unwrap();
    let why = merge(&dir, "main", "", &work, "Finish")
        .unwrap_err()
        .words("the task", "main");
    assert_eq!(
        why,
        "Not merged: .env in the project folder is in no commit, because an ignore rule leaves it out, and a file of \
         the same name would replace it for good. Move or rename it first, then finish again. Nothing was \
         changed"
    );
    assert_eq!(
        (read(&dir, ".env").as_str(), head(&dir).unwrap()),
        (MINE, before)
    );
    std::fs::rename(dir.join(".env"), dir.join("my.env")).unwrap();
    merge(&dir, "main", "", &work, "Finish").unwrap();
    assert_eq!(read(&dir, ".env"), "the agent's\n");
    assert_eq!(read(&dir, "my.env"), MINE);
}

#[test]
fn every_shape_a_file_can_be_in_the_way_in_is_seen() {
    for (name, rules, file, theirs, named) in [
        (
            "file-for-folder",
            "notes\n",
            "notes",
            "notes/a.txt",
            "notes",
        ),
        (
            "folder-for-file",
            "notes/\n",
            "notes/deep/a.txt",
            "notes",
            "notes",
        ),
        (
            "odd-name",
            "*.txt\n",
            "a \"b\"\u{e9}.txt",
            "a \"b\"\u{e9}.txt",
            "a \"b\"\u{e9}.txt",
        ),
    ] {
        let (_t, dir, work) = git_project(name, rules, file, theirs);
        let why = merge(&dir, "main", "", &work, "Finish")
            .unwrap_err()
            .words("the task", "main");
        assert!(why.starts_with(&format!("Not merged: {named} in")), "{why}");
        assert_eq!(read(&dir, file), MINE, "{name}");
    }
    // A link of the person's to a file elsewhere: neither the link nor what it leads to is written.
    let (t, dir, work) = git_project("link", ".env\n", ".env", ".env");
    std::fs::rename(dir.join(".env"), t.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(t.join("elsewhere"), dir.join(".env")).unwrap();
    merge(&dir, "main", "", &work, "Finish").unwrap_err();
    assert!(dir.join(".env").is_symlink() && read(&t, "elsewhere") == MINE);
}

/// The rule may be the person's alone: a line they have not committed, or one in the repository's own exclude file.
#[test]
fn a_rule_only_the_person_has_counts_as_well() {
    for own in [".gitignore", ".git/info/exclude"] {
        let (_t, dir, wt) = repo(&format!("own-rule-{}", own.len()));
        put(&dir, own, "local.db\n");
        put(&dir, "local.db", MINE);
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        put(&wt, "local.db", "the agent's\n");
        git(&wt, &["add", "-f", "--", "local.db"]).unwrap();
        let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
        merge(&dir, "main", "", &work, "Finish").unwrap_err();
        assert_eq!(read(&dir, "local.db"), MINE, "{own}");
    }
}

#[test]
fn an_ignored_file_that_the_work_does_not_write_or_the_history_holds_is_in_no_ones_way() {
    // Beside what the work writes, in the same folder.
    let (_t, dir, work) = git_project("beside", "out/\n", "out/mine.txt", "out/theirs.txt");
    merge(&dir, "main", "", &work, "Finish").unwrap();
    assert_eq!(read(&dir, "out/mine.txt"), MINE);
    assert_eq!(read(&dir, "out/theirs.txt"), "the agent's\n");
    // Ignored by a rule, and tracked all the same: git knows it, and its change comes in.
    let (_t, dir, wt) = repo("tracked");
    put(&dir, "kept.log", "one\n");
    commit_all(&dir, "log", "test").unwrap().unwrap();
    put(&dir, ".gitignore", "*.log\n");
    commit_all(&dir, "rules", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, "kept.log", "two\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    merge(&dir, "main", "", &work, "Finish").unwrap();
    assert_eq!(read(&dir, "kept.log"), "two\n");
}

#[test]
fn a_file_with_changes_and_an_ignored_one_are_both_named() {
    let (_t, dir, wt) = repo("both-named");
    put(&dir, ".gitignore", ".env\n");
    commit_all(&dir, "rules", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, ".gitignore", "");
    put(&wt, ".env", "the agent's\n");
    put(&wt, "a.txt", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    put(&dir, ".env", MINE);
    put(&dir, "a.txt", "mine\n");
    let why = merge(&dir, "main", "", &work, "Finish")
        .unwrap_err()
        .words("the task", "main");
    assert!(why.contains("Changed there: a.txt."), "{why}");
    assert!(why.contains("leaves them out: .env."), "{why}");
    assert_eq!(
        (read(&dir, ".env").as_str(), read(&dir, "a.txt").as_str()),
        (MINE, "mine\n")
    );
}

#[test]
fn keeping_work_in_a_plain_folder_does_not_write_over_an_ignored_file() {
    let (_t, dir, work) = plain_folder("kept");
    let before = head(&dir).unwrap();
    // As for a file both changed: a choice does not write over it either.
    let choice = BTreeMap::from([("private/list.txt".to_string(), Choice::Agents)]);
    for choices in [BTreeMap::new(), choice] {
        assert!(save_folder(&dir, "before").unwrap().is_none());
        let Err(KeepRefused::Other(why)) = keep_work(&dir, "main", &work, "keep", &choices) else {
            panic!("it was kept");
        };
        assert_eq!(
            why,
            "private/list.txt in your folder is left out of its saved versions, and a file of the same name would \
             replace it for good. Move or rename it first, then keep the work again"
        );
        assert_eq!(
            (read(&dir, "private/list.txt").as_str(), head(&dir).unwrap()),
            (MINE, before.clone())
        );
    }
    // Where a command writes files again, the work comes in by another way.
    let why = finish_forward(&dir, "main", &before, &work, "finish again").unwrap_err();
    assert!(why
        .words("the task", "main")
        .contains("private/list.txt in your folder"));
    assert_eq!(read(&dir, "private/list.txt"), MINE);

    std::fs::rename(dir.join("private/list.txt"), dir.join("private/mine.txt")).unwrap();
    let keep = keep_work(&dir, "main", &work, "keep", &BTreeMap::new()).unwrap();
    undo_keep(&dir, &keep, "undo").unwrap();
    assert_eq!(read(&dir, "private/mine.txt"), MINE);
    assert!(!dir.join("private/list.txt").exists());
    forget_history(&dir);
}

#[test]
fn an_undo_does_not_write_over_a_file_made_since_that_a_rule_leaves_out() {
    let t = temp("undo");
    let dir = t.join("Marketing");
    put(&dir, "draft.txt", "first\n");
    start_history(&dir, &t.join("history/marketing.git"), "first").unwrap();
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::remove_file(wt.join("draft.txt")).unwrap();
    put(&wt, ".gitignore", "draft.txt\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    let keep = keep_work(&dir, "main", &work, "keep", &BTreeMap::new()).unwrap();
    put(&dir, "draft.txt", MINE);
    assert!(save_folder(&dir, "since").unwrap().is_none());
    let why = undo_keep(&dir, &keep, "undo").unwrap_err();
    assert!(
        why.starts_with("draft.txt in your folder is left out"),
        "{why}"
    );
    assert_eq!(read(&dir, "draft.txt"), MINE);
    std::fs::remove_file(dir.join("draft.txt")).unwrap();
    undo_keep(&dir, &keep, "undo").unwrap();
    assert_eq!(read(&dir, "draft.txt"), "first\n");
    forget_history(&dir);
}

#[test]
fn bringing_the_base_up_to_date_does_not_write_over_an_ignored_file() {
    let (_t, _seed, project, up, push) = remote::behind_by("ignored-remote");
    push("local.db");
    fetch_upstream(&project, &up, std::time::Duration::from_secs(20)).unwrap();
    put(&project, ".git/info/exclude", "local.db\n");
    put(&project, "local.db", MINE);
    let before = head(&project).unwrap();
    let why = fast_forward(&project, "main", &up).unwrap_err();
    assert!(
        why.starts_with("local.db in the project folder is in no commit"),
        "{why}"
    );
    assert_eq!(
        (read(&project, "local.db").as_str(), head(&project).unwrap()),
        (MINE, before)
    );
    std::fs::remove_file(project.join("local.db")).unwrap();
    fast_forward(&project, "main", &up).unwrap();
}

/// The base let go of the commit the task started from: only the task's own change goes onto it, and that is what is
/// looked at, not all that differs since the two sides parted.
#[test]
fn a_finish_onto_a_base_that_was_moved_looks_at_the_tasks_own_change() {
    // The old base had dropped x.txt, and the task writes it again as it once was. The new base ignores it.
    let (_t, dir, wt) = repo("pick-writes");
    put(&dir, "x.txt", "the agent's\n");
    let parted = commit_all(&dir, "first", "test").unwrap().unwrap();
    std::fs::remove_file(dir.join("x.txt")).unwrap();
    let was = commit_all(&dir, "set aside", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, "x.txt", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    git(&dir, &["reset", "-q", "--hard", &parted]).unwrap();
    std::fs::remove_file(dir.join("x.txt")).unwrap();
    put(&dir, ".gitignore", "x.txt\n");
    commit_all(&dir, "moved", "test").unwrap().unwrap();
    put(&dir, "x.txt", MINE);
    for refused in [
        takes_a_finish(&dir, "main", &was, &work, "finish again").unwrap_err(),
        merge(&dir, "main", &was, &work, "Finish").unwrap_err(),
    ] {
        let why = refused.words("the task", "main");
        assert!(
            why.starts_with("Not merged: x.txt in the project folder"),
            "{why}"
        );
    }
    assert_eq!(read(&dir, "x.txt"), MINE);

    // The old base held x.txt and the task never touched it: nothing is in the way of its work.
    let (_t, dir, wt) = repo("pick-passes");
    let parted = head(&dir).unwrap();
    put(&dir, "x.txt", "old\n");
    let was = commit_all(&dir, "set aside", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, "work.txt", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    git(&dir, &["reset", "-q", "--hard", &parted]).unwrap();
    put(&dir, ".gitignore", "x.txt\n");
    commit_all(&dir, "moved", "test").unwrap().unwrap();
    put(&dir, "x.txt", MINE);
    // What is staged there would go into the task's commit: a pick takes it along without a word. To ask makes nothing.
    put(&dir, "own.txt", MINE);
    git(&dir, &["add", "own.txt"]).unwrap();
    let objects = git(&dir, &["count-objects"]).unwrap();
    let why = takes_a_finish(&dir, "main", &was, &work, "finish again").unwrap_err();
    assert!(why.words("the task", "main").contains("staged"));
    assert_eq!(git(&dir, &["count-objects"]).unwrap(), objects);
    merge(&dir, "main", &was, &work, "Finish").unwrap_err();
    git(&dir, &["rm", "-q", "--cached", "own.txt"]).unwrap();
    takes_a_finish(&dir, "main", &was, &work, "finish again").unwrap();
    merge(&dir, "main", &was, &work, "Finish").unwrap();
    assert_eq!(read(&dir, "x.txt"), MINE);
    assert_eq!(read(&dir, "work.txt"), "the agent's\n");
}

/// Both gave one file another name, and both changed a second one: the person is asked about that one, and their folder
/// is as it was until they have chosen.
#[test]
fn a_folder_is_as_it_was_while_a_choice_waits_where_both_also_renamed_a_file() {
    let t = temp("renamed-and-changed");
    let dir = t.join("Marketing");
    put(&dir, "plan.md", "plan\n");
    put(&dir, "notes.md", "one\n");
    start_history(&dir, &t.join("history/marketing.git"), "first").unwrap();
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::rename(wt.join("plan.md"), wt.join("plan-final.md")).unwrap();
    put(&wt, "notes.md", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    std::fs::rename(dir.join("plan.md"), dir.join("plan-2026.md")).unwrap();
    put(&dir, "notes.md", MINE);
    save_folder(&dir, "yours").unwrap();
    let keep = |choices| keep_work(&dir, "main", &work, "keep", &choices);
    let Err(KeepRefused::BothChanged(files)) = keep(BTreeMap::new()) else {
        panic!("both changed notes.md");
    };
    let named: Vec<&str> = files.iter().map(|c| c.file.as_str()).collect();
    assert_eq!(named, ["notes.md"]);
    let now = (read(&dir, "notes.md"), dir.join("plan-final.md").exists());
    assert_eq!(now, (MINE.to_string(), false), "nothing changed in it");
    assert_eq!(merge_head(&dir), None);
    keep([("notes.md".to_string(), Choice::Mine)].into()).unwrap();
    assert_eq!(read(&dir, "notes.md"), MINE);
    forget_history(&dir);
}

/// An undo that cannot be committed, and one that was cut before its commit: the next save finds nothing in its way.
#[test]
fn an_undo_that_did_not_go_through_leaves_nothing_in_progress() {
    let t = temp("undo-not-through");
    let dir = t.join("Marketing");
    put(&dir, "plan.md", "plan\n");
    put(&dir, "notes.md", "one\n");
    start_history(&dir, &t.join("history/marketing.git"), "first").unwrap();
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, "plan.md", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    let kept = keep_work(&dir, "main", &work, "keep", &BTreeMap::new()).unwrap();
    git(&dir, &["config", "commit.cleanup", "no such way"]).unwrap();
    let why = undo_keep(&dir, &kept, "undo").unwrap_err();
    assert!(why.contains("could not be undone"), "{why}");
    assert_eq!(
        (in_progress(&dir), read(&dir, "plan.md")),
        (None, "the agent's\n".into())
    );
    git(&dir, &["config", "--unset", "commit.cleanup"]).unwrap();
    // Cut: what git had done by then. The person writes on meanwhile, also in the file it had put back.
    git(&dir, &["revert", "--no-commit", "-m", "1", &kept]).unwrap();
    put(&dir, "plan.md", MINE);
    put(&dir, "notes.md", "two\n");
    let copies = take_back_undo(&dir, "mine").unwrap();
    assert_eq!(copies, ["plan (mine).md"]);
    assert_eq!(read(&dir, "plan (mine).md"), MINE);
    assert_eq!(read(&dir, "plan.md"), "the agent's\n");
    assert_eq!(read(&dir, "notes.md"), "two\n");
    save_folder(&dir, "yours").unwrap().unwrap();
    undo_keep(&dir, &kept, "undo").unwrap();
    assert_eq!(read(&dir, "plan.md"), "plan\n");
    forget_history(&dir);
}

/// Every other way in which newer work comes into a task's copy: a start pressed again, a task taken up again, work that
/// is online, and a commit made of the two with the files a command writes.
#[test]
fn nothing_that_comes_into_a_tasks_copy_writes_over_an_ignored_file_there() {
    type Way = fn(&Path, &str, &str) -> Result<(), String>;
    let ways: [(&str, bool, Way); 5] = [
        ("start", false, |wt, was, _| {
            start_over_at_base(wt, was, "main").map(drop)
        }),
        ("reopen", false, |wt, _, _| {
            restart_from_base(wt, "main", "again").map(drop)
        }),
        ("reopen-own", true, |wt, _, _| {
            restart_from_base(wt, "main", "again").map(drop)
        }),
        ("online", true, |wt, _, tip| {
            merge_online_in(wt, tip, "join").map(drop)
        }),
        ("made", false, |wt, was, tip| forward(wt, was, tip)),
    ];
    for (name, works, way) in ways {
        let (_t, dir, wt) = repo(&format!("ignored-into-{name}"));
        put(&dir, ".gitignore", ".env*\n");
        commit_all(&dir, "rules", "test").unwrap().unwrap();
        let was = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        if works {
            put(&wt, "b.txt", "work\n");
            commit_all(&wt, "turn", "agent").unwrap().unwrap();
        }
        let before = head(&wt).unwrap();
        put(&dir, ".gitignore", "");
        for n in 0..12 {
            put(&wt, &format!(".env{n}"), MINE);
            put(&dir, &format!(".env{n}"), "an example\n");
        }
        // One that is the same in both is lost to nobody, unless what comes in is a merge: that may be taken back.
        put(&wt, ".env-same", "an example\n");
        put(&dir, ".env-same", "an example\n");
        let tip = commit_all(&dir, "env", "test").unwrap().unwrap();
        let why = way(&wt, &was, &tip).unwrap_err();
        let more = if works { 5 } else { 4 };
        let named = format!("and {more} more in the task's own copy are in no commit");
        assert!(why.contains(&named), "{name}: {why}");
        assert_eq!(read(&wt, ".env3"), MINE, "{name}");
        assert_eq!(
            (head(&wt).unwrap(), in_progress(&wt)),
            (before, None),
            "{name}"
        );
        for n in 0..12 {
            std::fs::remove_file(wt.join(format!(".env{n}"))).unwrap();
        }
        if works {
            std::fs::remove_file(wt.join(".env-same")).unwrap();
        }
        way(&wt, &was, &tip).unwrap();
        assert_eq!(read(&wt, ".env3"), "an example\n", "{name}");
    }
}

/// A `.env` in the task's own copy, which a rule leaves out of every commit, and the project starts a file of that name.
#[test]
fn an_update_does_not_write_over_an_ignored_file_in_the_tasks_copy() {
    for works in [true, false] {
        let (_t, dir, wt) = repo(&format!("ignored-update-{works}"));
        put(&dir, ".gitignore", ".env\n");
        commit_all(&dir, "rules", "test").unwrap().unwrap();
        let was = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        if works {
            put(&wt, "b.txt", "work\n");
            commit_all(&wt, "turn", "agent").unwrap().unwrap();
        }
        put(&wt, ".env", MINE);
        assert_eq!(ignored_work(&wt, &[]).unwrap(), [".env"]);
        put(&dir, ".gitignore", "");
        put(&dir, ".env", "an example\n");
        commit_all(&dir, "env", "test").unwrap().unwrap();
        let why = merge_base_in(&wt, &was, "main", "update");
        assert_eq!(read(&wt, ".env"), MINE, "{why:?}");
        assert!(why.unwrap_err().starts_with(".env"));
        std::fs::remove_file(wt.join(".env")).unwrap();
        merge_base_in(&wt, &was, "main", "update").unwrap();
        assert_eq!(read(&wt, ".env"), "an example\n");
    }
}

/// Git would write the same bytes over the file, call it its own, and take it away with the rest of the merge.
#[test]
fn an_ignored_file_that_the_task_has_too_is_there_after_a_finish_that_clashed() {
    let (_t, dir, wt) = repo("same-bytes");
    put(&dir, ".gitignore", ".env\n");
    commit_all(&dir, "rules", "test").unwrap().unwrap();
    put(&dir, ".env", MINE);
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, ".gitignore", "");
    put(&wt, ".env", MINE);
    put(&wt, "a.txt", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    put(&dir, "a.txt", "the person's\n");
    commit_all(&dir, "mine", "test").unwrap().unwrap();
    let why = merge(&dir, "main", "", &work, "Finish")
        .unwrap_err()
        .words("the task", "main");
    assert_eq!(read(&dir, ".env"), MINE, "{why}");
}

#[test]
fn an_ignored_file_that_the_task_has_too_is_there_while_a_keep_waits_for_a_choice() {
    let t = temp("same-bytes-plain");
    let dir = t.join("Marketing");
    put(&dir, ".gitignore", "private/\n");
    put(&dir, "plan.md", "plan\n");
    put(&dir, "private/list.txt", MINE);
    start_history(&dir, &t.join("history/marketing.git"), "first").unwrap();
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, ".gitignore", "");
    put(&wt, "private/list.txt", MINE);
    put(&wt, "plan.md", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    put(&dir, "plan.md", "the person's\n");
    save_folder(&dir, "yours").unwrap();
    let kept = keep_work(&dir, "main", &work, "keep", &BTreeMap::new());
    assert!(matches!(kept, Err(KeepRefused::Other(w)) if w.starts_with("private/list.txt")));
    assert_eq!(read(&dir, "private/list.txt"), MINE);
    forget_history(&dir);
}

#[test]
fn an_ignored_file_that_the_task_has_too_is_there_after_a_keep_is_undone() {
    let t = temp("same-bytes-undo");
    let dir = t.join("Marketing");
    put(&dir, ".gitignore", "private/\nmine/\n");
    put(&dir, "private/list.txt", MINE);
    start_history(&dir, &t.join("history/marketing.git"), "first").unwrap();
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, ".gitignore", "");
    put(&wt, "private/list.txt", MINE);
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    let keep = || keep_work(&dir, "main", &work, "keep", &BTreeMap::new());
    assert!(matches!(keep(), Err(KeepRefused::Other(_))));
    // Moved away first, as the words say, it is no part of what an undo takes out.
    std::fs::rename(dir.join("private"), dir.join("mine")).unwrap();
    let kept = keep().unwrap();
    undo_keep(&dir, &kept, "undo").unwrap();
    assert_eq!(read(&dir, "mine/list.txt"), MINE);
    forget_history(&dir);
}

#[test]
fn an_ignored_file_that_the_project_has_too_is_in_the_copy_after_an_update_is_left() {
    let (_t, dir, wt) = repo("same-bytes-update");
    put(&dir, ".gitignore", ".env\n");
    commit_all(&dir, "rules", "test").unwrap().unwrap();
    let was = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, "a.txt", "the agent's\n");
    commit_all(&wt, "turn", "agent").unwrap().unwrap();
    put(&wt, ".env", MINE);
    put(&dir, ".gitignore", "");
    put(&dir, ".env", MINE);
    put(&dir, "a.txt", "the person's\n");
    commit_all(&dir, "env", "test").unwrap().unwrap();
    let why = merge_base_in(&wt, &was, "main", "update").unwrap_err();
    assert!(why.starts_with(".env in the task's own copy"), "{why}");
    assert_eq!(read(&wt, ".env"), MINE);
}

#[test]
fn a_cut_undo_is_not_taken_back_into_the_place_of_a_disk_that_is_away() {
    let t = temp("undo-away");
    let dir = t.join("Share");
    put(&dir, "plan.md", "plan\n");
    put(&dir, "notes.md", "one\n");
    start_history(&dir, &t.join("history/share.git"), "first").unwrap();
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, "plan.md", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    let kept = keep_work(&dir, "main", &work, "keep", &BTreeMap::new()).unwrap();
    git(&dir, &["revert", "--no-commit", "-m", "1", &kept]).unwrap();
    let disk = t.join("disk");
    std::fs::rename(&dir, &disk).unwrap();
    std::fs::create_dir(&dir).unwrap();
    let took = take_back_undo(&dir, "mine");
    let there: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    let saved = save_folder(&dir, "next start");
    let has = git(&dir, &["ls-tree", "--name-only", "HEAD"]).unwrap();
    forget_history(&dir);
    assert!(
        there.is_empty(),
        "took {took:?}; written {there:?}; the save then: {saved:?}; the history holds {has:?}"
    );
}

#[test]
fn a_clash_is_taken_back_where_the_task_removed_a_linked_repository() {
    let (_t, dir, wt) = repo("sub");
    let sub = dir.join("lib");
    put(&sub, "in.txt", "theirs\n");
    git(&sub, &["init", "-q", "-b", "main"]).unwrap();
    commit_all(&sub, "sub", "test").unwrap().unwrap();
    git(&dir, &["add", "lib"]).unwrap();
    git(
        &dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "link",
        ],
    )
    .unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    git(&wt, &["rm", "-q", "--cached", "lib"]).unwrap();
    let _ = std::fs::remove_dir(wt.join("lib"));
    put(&wt, "a.txt", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    put(&dir, "a.txt", "the person's\n");
    commit_all(&dir, "mine", "test").unwrap().unwrap();
    assert_eq!(git(&dir, &["status", "--porcelain"]).unwrap(), "");
    let why = merge(&dir, "main", "", &work, "Finish")
        .unwrap_err()
        .words("the task", "main");
    assert_eq!(git(&dir, &["status", "--porcelain"]).unwrap(), "", "{why}");
}

#[test]
fn a_take_back_that_cannot_go_on_leaves_no_copy_each_time() {
    let t = temp("copies");
    let dir = t.join("Share");
    put(&dir, "plan.md", "plan\n");
    start_history(&dir, &t.join("history/share.git"), "first").unwrap();
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, "plan.md", "the agent's\n");
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    let kept = keep_work(&dir, "main", &work, "keep", &BTreeMap::new()).unwrap();
    git(&dir, &["revert", "--no-commit", "-m", "1", &kept]).unwrap();
    put(&dir, "plan.md", MINE);
    // The git that was killed at the commit leaves it.
    put(&t.join("history/share.git"), "index.lock", "");
    let took: Vec<_> = (0..4).map(|_| take_back_undo(&dir, "mine")).collect();
    let there: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    forget_history(&dir);
    assert!(there.len() <= 2, "{took:?} {there:?}");
}

/// The same where the copy was made and git then fails: the edit is in its own place again.
#[test]
fn a_take_back_that_fails_after_the_copy_puts_the_edit_back() {
    let (_t, dir, _) = repo("copies-back");
    put(&dir, "a.txt", "staged\n");
    put(&dir, "b.txt", "staged\n");
    git(&dir, &["add", "-A"]).unwrap();
    put(&dir, "a.txt", MINE);
    // Not named to it, so git refuses to go over this one.
    put(&dir, "b.txt", "another edit\n");
    for _ in 0..2 {
        take_back_beside(&dir, &["a.txt".to_string()], "mine").unwrap_err();
        assert_eq!(read(&dir, "a.txt"), MINE);
        assert!(!dir.join("a (mine).txt").exists());
    }
    take_back_beside(&dir, &["a.txt".to_string(), "b.txt".to_string()], "mine").unwrap();
    assert_eq!(read(&dir, "a (mine).txt"), MINE);
}
