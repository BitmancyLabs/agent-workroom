//! The merge into the project and the base into a task branch.

use super::*;

#[test]
fn a_worktree_a_commit_a_diff_and_a_merge() {
    let (_temp, dir, wt) = repo("flow");
    let found = inspect(&dir).unwrap();
    assert_eq!(found.branch, "main");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    assert_eq!(base, found.head);
    assert_eq!(commit_all(&wt, "nothing", "agent").unwrap(), None);
    std::fs::write(wt.join("b.txt"), "two\n").unwrap();
    let sha = commit_all(&wt, "add b", "agent").unwrap().unwrap();
    let d = diff(&wt, &base, 1 << 20).unwrap();
    assert_eq!(d.files, vec![("A".to_string(), "b.txt".to_string())]);
    assert!(d.patch.contains("+two"));
    assert!(
        !dir.join("b.txt").exists(),
        "the project folder is untouched before the merge"
    );
    let merged = merge(&dir, "main", "", &sha, "Merge task 1").unwrap();
    assert_ne!(merged, sha);
    assert!(dir.join("b.txt").exists());
}

#[test]
fn a_task_lands_as_one_commit_and_what_a_turn_wrote_and_a_later_one_took_away_is_not_in_the_history(
) {
    let (_temp, dir, wt) = repo("squash");
    let before = head(&dir).unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::create_dir_all(wt.join("scratch")).unwrap();
    std::fs::write(wt.join("scratch/secret.env"), "TOKEN=x\n").unwrap();
    std::fs::write(wt.join("b.txt"), "one\n").unwrap();
    commit_all(&wt, "turn 1", "agent").unwrap().unwrap();
    std::fs::remove_dir_all(wt.join("scratch")).unwrap();
    std::fs::write(wt.join("b.txt"), "two\n").unwrap();
    let tip = commit_all(&wt, "turn 2", "agent").unwrap().unwrap();
    let merged = merge(&dir, "main", "", &tip, "Merge task T1: the work (Workroom)").unwrap();
    assert_eq!(
        git(&dir, &["rev-list", "--parents", "-n", "1", &merged])
            .unwrap()
            .split_whitespace()
            .count(),
        2,
        "one commit, on the base alone"
    );
    assert_eq!(parent(&dir, &merged).unwrap(), before);
    assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "two\n");
    let history = git(&dir, &["log", "--all", "--format=%H", "--", "scratch"]).unwrap();
    let on_main = git(&dir, &["log", "main", "--format=%H", "--", "scratch"]).unwrap();
    assert!(
        !history.trim().is_empty() && on_main.trim().is_empty(),
        "the scratch folder is in the task's commits, never main's"
    );
    let message = git(&dir, &["log", "-1", "--format=%B", &merged]).unwrap();
    assert!(
        message.starts_with("Merge task T1: the work (Workroom)"),
        "{message}"
    );
    assert!(
        message.contains("Co-Authored-By: Agent <"),
        "the agent is named beside the person, not by its id: {message}"
    );
}

#[test]
fn a_merge_that_conflicts_is_taken_back() {
    let (_temp, dir, wt) = repo("conflict");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("a.txt"), "theirs\n").unwrap();
    let sha = commit_all(&wt, "theirs", "agent").unwrap().unwrap();
    std::fs::write(dir.join("a.txt"), "ours\n").unwrap();
    let before = commit_all(&dir, "ours", "person").unwrap().unwrap();
    // an edit of the person's that is in no commit yet
    std::fs::write(dir.join("notes.txt"), "committed\n").unwrap();
    let before = commit_all(&dir, "notes", "person")
        .unwrap()
        .unwrap_or(before);
    std::fs::write(dir.join("notes.txt"), "not committed\n").unwrap();
    let why = merge(&dir, "main", "", &sha, "Merge")
        .unwrap_err()
        .words("the task's branch", "main");
    assert!(why.contains("taken back"), "{why}");
    assert_eq!(head(&dir).unwrap(), before);
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).unwrap(),
        "ours\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("notes.txt")).unwrap(),
        "not committed\n",
        "the person's edit was lost"
    );
    assert_eq!(
        git(&dir, &["status", "--porcelain"]).unwrap(),
        " M notes.txt\n"
    );
}

#[test]
fn a_merge_over_the_persons_uncommitted_edits_names_them_and_says_what_to_do() {
    let (_temp, dir, wt) = repo("in-the-way");
    // Compiled files the project tracks, as a first commit can hold them.
    std::fs::create_dir(dir.join("__pycache__")).unwrap();
    std::fs::write(dir.join("__pycache__/app.pyc"), "one").unwrap();
    std::fs::write(dir.join("__pycache__/my app.pyc"), "one").unwrap();
    // A task's own commit leaves new build output out; the person's first commit did not.
    git(&dir, &["add", "-A"]).unwrap();
    git(
        &dir,
        &[
            "-c",
            "user.name=person",
            "-c",
            &format!("user.email={EMAIL}"),
            "commit",
            "-q",
            "-m",
            "with pyc",
        ],
    )
    .unwrap();
    let before = head(&dir).unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("__pycache__/app.pyc"), "task").unwrap();
    std::fs::write(wt.join("__pycache__/my app.pyc"), "task").unwrap();
    std::fs::write(wt.join("new.txt"), "task").unwrap();
    let sha = commit_all(&wt, "task", "agent").unwrap().unwrap();
    // The person runs the tests in the project folder: the compiled files change there, and one is staged.
    std::fs::write(dir.join("__pycache__/app.pyc"), "mine").unwrap();
    std::fs::write(dir.join("__pycache__/my app.pyc"), "mine").unwrap();
    git(&dir, &["add", "--", "__pycache__/my app.pyc"]).unwrap();
    std::fs::write(dir.join("new.txt"), "mine").unwrap();
    // An edit the merge does not touch is not named.
    std::fs::write(dir.join("a.txt"), "mine\n").unwrap();

    let why = merge(&dir, "main", "", &sha, "Merge")
        .unwrap_err()
        .words("the task's branch", "main");
    assert!(
        !why.contains("Please commit your changes"),
        "git's own words: {why}"
    );
    assert!(
        why.starts_with("Not merged: the project folder has changes that are in no commit"),
        "{why}"
    );
    assert!(
        why.contains(
            "Changed there: __pycache__/app.pyc and __pycache__/my app.pyc. Put them back as they were committed with \
             `git restore --staged --worktree -- __pycache__/app.pyc '__pycache__/my app.pyc'` in the project folder, or commit them"
        ),
        "{why}"
    );
    assert!(
        why.contains("New there, not committed: new.txt. Move them out of the project folder, or commit them"),
        "{why}"
    );
    assert!(!why.contains("a.txt"), "{why}");
    assert!(
        why.ends_with("Then finish again. Nothing was changed"),
        "{why}"
    );
    assert_eq!(head(&dir).unwrap(), before, "nothing was merged");
    assert_eq!(
        std::fs::read_to_string(dir.join("__pycache__/app.pyc")).unwrap(),
        "mine"
    );

    // Done as it says, the merge goes through.
    git(
        &dir,
        &[
            "restore",
            "--staged",
            "--worktree",
            "--",
            "__pycache__/app.pyc",
            "__pycache__/my app.pyc",
        ],
    )
    .unwrap();
    std::fs::remove_file(dir.join("new.txt")).unwrap();
    merge(&dir, "main", "", &sha, "Merge").unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("__pycache__/app.pyc")).unwrap(),
        "task"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).unwrap(),
        "mine\n",
        "the other edit stays"
    );
}

#[test]
fn the_persons_own_merge_in_progress_is_left_alone() {
    let (_temp, dir, wt) = repo("own-merge");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("b.txt"), "task\n").unwrap();
    let sha = commit_all(&wt, "task", "agent").unwrap().unwrap();
    // the person starts a conflicting merge of their own and resolves it, without committing yet
    git(&dir, &["checkout", "-q", "-b", "side"]).unwrap();
    std::fs::write(dir.join("a.txt"), "side\n").unwrap();
    commit_all(&dir, "side", "person").unwrap().unwrap();
    git(&dir, &["checkout", "-q", "main"]).unwrap();
    std::fs::write(dir.join("a.txt"), "main\n").unwrap();
    commit_all(&dir, "main", "person").unwrap().unwrap();
    let (code, out, _) = run(
        &dir,
        &[
            "-c",
            "user.name=person",
            "-c",
            &format!("user.email={EMAIL}"),
            "merge",
            "side",
        ],
    )
    .unwrap();
    assert!(
        code != 0 && out.contains("CONFLICT"),
        "the person's merge must conflict for this test: {out}"
    );
    std::fs::write(dir.join("a.txt"), "resolved by hand\n").unwrap();
    git(&dir, &["add", "a.txt"]).unwrap();
    let theirs = merge_head(&dir).expect("the person's merge is in progress");

    let why = merge(&dir, "main", "", &sha, "Merge")
        .unwrap_err()
        .words("the task's branch", "main");
    assert!(why.contains("a merge of its own in progress"), "{why}");
    assert_eq!(
        merge_head(&dir),
        Some(theirs),
        "the person's merge was ended"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).unwrap(),
        "resolved by hand\n",
        "the person's resolution was lost"
    );
}

#[test]
fn a_merged_task_branch_starts_again_from_the_base_and_a_removed_worktree_comes_back() {
    let (_temp, dir, wt) = repo("restart");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("b.txt"), "task\n").unwrap();
    let work = commit_all(&wt, "task", "agent").unwrap().unwrap();
    let merged = merge(&dir, "main", "", &work, "Merge task").unwrap();
    keep_finished(&dir, "T1-0", &work).unwrap();
    // The branch's work is on the base as one commit, and its own commits are kept apart: it starts again at the
    // base's tip, with no commit of its own.
    assert_eq!(
        restart_from_base(&wt, "main", "Restart").unwrap(),
        Updated::Merged(merged.clone())
    );
    assert_eq!(head(&wt).unwrap(), merged);
    assert_eq!(
        restart_from_base(&wt, "main", "Restart").unwrap(),
        Updated::UpToDate
    );

    // Removed (the task was discarded) and made again: on its branch, with the work the branch holds.
    std::fs::write(wt.join("c.txt"), "more\n").unwrap();
    let more = commit_all(&wt, "more", "agent").unwrap().unwrap();
    worktree_remove(&dir, &wt).unwrap();
    assert!(!wt.exists());
    assert_eq!(worktree_readd(&dir, &wt, "task/t1", "main").unwrap(), more);
    assert!(wt.join("c.txt").exists());

    // A branch the base does not hold gets the base merged in instead.
    std::fs::write(dir.join("d.txt"), "main moves\n").unwrap();
    commit_all(&dir, "main moves", "person").unwrap().unwrap();
    assert!(matches!(
        restart_from_base(&wt, "main", "Restart").unwrap(),
        Updated::Merged(_)
    ));
    assert!(wt.join("d.txt").exists() && wt.join("c.txt").exists());
}

#[test]
fn the_base_comes_into_a_task_branch_cleanly_or_with_marked_conflicts() {
    let (_temp, dir, wt) = repo("update");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    assert_eq!(
        merge_base_in(&wt, "", "main", "Update").unwrap(),
        Updated::UpToDate
    );
    std::fs::write(dir.join("new.txt"), "from main\n").unwrap();
    commit_all(&dir, "main moves", "person").unwrap().unwrap();
    std::fs::write(wt.join("b.txt"), "task\n").unwrap();
    commit_all(&wt, "task", "agent").unwrap().unwrap();
    assert!(matches!(
        merge_base_in(&wt, "", "main", "Update").unwrap(),
        Updated::Merged(_)
    ));
    assert!(wt.join("new.txt").exists());

    std::fs::write(dir.join("a.txt"), "main says\n").unwrap();
    commit_all(&dir, "main edits a", "person").unwrap().unwrap();
    std::fs::write(wt.join("a.txt"), "task says\n").unwrap();
    commit_all(&wt, "task edits a", "agent").unwrap().unwrap();
    assert_eq!(
        merge_base_in(&wt, "", "main", "Update").unwrap(),
        Updated::Conflicts(vec!["a.txt".to_string()])
    );
    assert!(std::fs::read_to_string(wt.join("a.txt"))
        .unwrap()
        .contains("<<<<<<<"));
    // the author resolves; the next commit concludes the merge, and the task then merges into the base
    std::fs::write(wt.join("a.txt"), "both say\n").unwrap();
    let sha = commit_all(&wt, "resolved", "agent").unwrap().unwrap();
    assert_eq!(merge_head(&wt), None);
    merge(&dir, "main", "", &sha, "Merge task").unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("a.txt")).unwrap(),
        "both say\n"
    );
}

/// Git refuses a squash over staged files, but for a task that started from the newest base: there it adds the task's
/// change to what is staged, and one commit would hold both.
#[test]
fn a_finish_takes_nothing_that_is_staged_in_the_project_into_its_commit() {
    let (temp, dir, wt) = repo("staged");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("task.txt"), "task\n").unwrap();
    let work = commit_all(&wt, "work", "agent").unwrap().unwrap();
    let other = temp.join("t2");
    worktree_add(&dir, &other, "task/t2", "main").unwrap();
    std::fs::write(other.join("other.txt"), "other\n").unwrap();
    let half = commit_all(&other, "work", "agent").unwrap().unwrap();
    let before = head(&dir).unwrap();

    // The person's own, and what a finish of another task left when it was cut.
    std::fs::write(dir.join("own.txt"), "mine\n").unwrap();
    git(&dir, &["add", "own.txt"]).unwrap();
    let refused = |named: &str| {
        let why = merge(&dir, "main", &before, &work, "Merge")
            .unwrap_err()
            .words("the task", "main");
        assert!(why.contains("staged") && why.contains(named), "{why}");
        assert_eq!(head(&dir).unwrap(), before, "nothing went in");
        assert!(!dir.join("task.txt").exists());
    };
    refused("own.txt");
    git(&dir, &["rm", "-q", "--cached", "own.txt"]).unwrap();
    git(&dir, &["merge", "--squash", "--no-commit", &half]).unwrap();
    refused("other.txt");
    git(&dir, &["reset", "--merge"]).unwrap();

    merge(&dir, "main", &before, &work, "Merge").unwrap();
    let its = git(&dir, &["diff", "--name-only", &before, "HEAD"]).unwrap();
    assert_eq!(its.trim(), "task.txt");
}

#[test]
fn a_merge_takes_the_commit_that_was_read_and_nothing_after_it() {
    let (_temp, dir, wt) = repo("read");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("read.txt"), "read\n").unwrap();
    let read = commit_all(&wt, "read", "agent").unwrap().unwrap();
    std::fs::write(wt.join("later.txt"), "later\n").unwrap();
    commit_all(&wt, "later", "agent").unwrap().unwrap();
    for name in ["task/t1", "--abort", ""] {
        let why = merge(&dir, "main", "", name, "Merge")
            .unwrap_err()
            .words("the task's branch", "main");
        assert!(why.contains("not the full hash"), "{why}");
    }
    merge(&dir, "main", "", &read, "Merge").unwrap();
    assert!(dir.join("read.txt").exists() && !dir.join("later.txt").exists());
}

/// A folder of the project became one file there, while the task changed what was in the folder.
#[test]
fn a_clash_over_a_folder_that_became_a_file_changes_nothing_in_the_project() {
    let (_temp, dir, wt) = repo("folder-to-file");
    std::fs::create_dir(dir.join("config")).unwrap();
    std::fs::write(dir.join("config/app"), "1\n2\n3\n").unwrap();
    commit_all(&dir, "config", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("config/app"), "1\n2\n3\nthe task's\n").unwrap();
    std::fs::write(wt.join("config/more"), "new\n").unwrap();
    let work = commit_all(&wt, "turn", "agent").unwrap().unwrap();
    std::fs::remove_dir_all(dir.join("config")).unwrap();
    std::fs::write(dir.join("config"), "all in one file\n").unwrap();
    commit_all(&dir, "one file", "person").unwrap().unwrap();
    // An edit of the person's that is in no commit yet.
    std::fs::write(dir.join("a.txt"), "not committed\n").unwrap();
    let why = merge(&dir, "main", "", &work, "Merge task T1")
        .unwrap_err()
        .words("the task's branch", "main");
    assert!(why.contains("taken back; nothing changed"), "{why}");
    let now = git(&dir, &["status", "--porcelain"]).unwrap();
    assert_eq!(now, " M a.txt\n", "only the person's own edit");
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
    assert_eq!(read("config"), "all in one file\n");
    assert_eq!(read("a.txt"), "not committed\n");
}

/// The person gave a file another name and edits it there, in no commit yet, and the task removed it under the old one: git
/// says that it clashes and does not touch the edit, which the taking back must not either.
#[test]
fn a_clash_over_a_file_with_an_edit_in_no_commit_leaves_the_edit() {
    for (i, finish) in [true, false].into_iter().enumerate() {
        let (_temp, dir, wt) = repo(&format!("edit-in-clash-{i}"));
        std::fs::write(dir.join("old.txt"), "1\n2\n3\n4\n").unwrap();
        commit_all(&dir, "old", "test").unwrap().unwrap();
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::remove_file(wt.join("old.txt")).unwrap();
        let work = commit_all(&wt, "turn", "agent").unwrap().unwrap();
        std::fs::rename(dir.join("old.txt"), dir.join("new.txt")).unwrap();
        commit_all(&dir, "renamed", "person").unwrap().unwrap();
        std::fs::write(dir.join("new.txt"), "1\n2\n3\n4\nnot committed\n").unwrap();
        let why = match finish {
            true => merge(&dir, "main", "", &work, "Merge task T1"),
            false => merge_in(&dir, "main", &work, "Merge", "press Update again"),
        };
        assert_eq!(why, Err(NotMerged::Clash(vec!["new.txt".into()])));
        let now = git(&dir, &["status", "--porcelain"]).unwrap();
        assert_eq!(now, " M new.txt\n", "only the person's own edit");
        let text = std::fs::read_to_string(dir.join("new.txt")).unwrap();
        assert!(text.ends_with("not committed\n"), "{text}");
    }
}

/// Git cannot put the person's file back here, as the program its settings name for that fails.
#[test]
fn a_merge_that_cannot_be_taken_back_is_not_said_to_be() {
    let (_temp, dir, wt) = repo("not-taken-back");
    std::fs::write(dir.join(".gitattributes"), "a.txt filter=own\n").unwrap();
    commit_all(&dir, "own", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("a.txt"), "the task's\n").unwrap();
    let work = commit_all(&wt, "turn", "agent").unwrap().unwrap();
    std::fs::remove_file(dir.join("a.txt")).unwrap();
    std::fs::create_dir(dir.join("a.txt")).unwrap();
    std::fs::write(dir.join("a.txt/in"), "a folder now\n").unwrap();
    std::fs::write(dir.join("b.txt"), "two\n").unwrap();
    commit_all(&dir, "folder", "person").unwrap().unwrap();
    std::fs::write(wt.join("b.txt"), "the task's\n").unwrap();
    std::fs::write(dir.join(".gitattributes"), "b.txt filter=own\n").unwrap();
    commit_all(&dir, "own b", "person").unwrap().unwrap();
    let work = commit_all(&wt, "turn 2", "agent").unwrap().unwrap_or(work);
    // It works once, for the merge, and not for what comes after.
    let once = dir.join(".git/once");
    let smudge = format!("sh -c 'mkdir {} && cat'", once.display());
    git(&dir, &["config", "filter.own.smudge", &smudge]).unwrap();
    git(&dir, &["config", "filter.own.required", "true"]).unwrap();
    git(&dir, &["config", "filter.own.clean", "cat"]).unwrap();
    let why = merge(&dir, "main", "", &work, "Merge task T1")
        .unwrap_err()
        .words("the task's branch", "main");
    assert!(why.contains("could not be taken back"), "{why}");
    assert!(!why.contains("nothing changed"), "{why}");
}

/// How the person's own merges go in this repository, in its `.git/config`.
#[test]
fn a_repositorys_own_settings_for_merges_do_not_stop_a_finish() {
    for (i, (key, value)) in [
        ("merge.ff", "false"),
        ("merge.ff", "only"),
        ("branch.main.mergeOptions", "--no-ff"),
        ("branch.main.mergeOptions", "--ff-only"),
    ]
    .into_iter()
    .enumerate()
    {
        let (temp, dir, wt) = repo(&format!("own-merge-settings-{i}"));
        git(&dir, &["config", key, value]).unwrap();
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        std::fs::write(wt.join("b.txt"), "two\n").unwrap();
        let work = commit_all(&wt, "turn", "agent").unwrap().unwrap();
        std::fs::write(dir.join("c.txt"), "main moved\n").unwrap();
        let tip = commit_all(&dir, "main", "person").unwrap().unwrap();
        let sides = Sides {
            repo: &dir,
            was: "",
            base: "main",
            tip: &tip,
            work: &work,
            made: &[],
        };
        let online = for_online(&sides, None, &temp.join("send"), "Online").map(drop);
        let here = merge(&dir, "main", "", &work, "Merge task T1")
            .map(drop)
            .map_err(|e| e.words("the work", "main"));
        assert_eq!((here, online), (Ok(()), Ok(())), "{key}={value}");
    }
}

/// An edit of the person's that is in no commit stays in their folder, whatever becomes of a Finish.
#[test]
fn a_repository_that_stashes_by_itself_keeps_the_persons_edit_in_the_folder() {
    let (_temp, dir, wt) = repo("own-autostash");
    std::fs::write(dir.join("notes.txt"), "committed\n").unwrap();
    commit_all(&dir, "notes", "person").unwrap().unwrap();
    git(&dir, &["config", "merge.autoStash", "true"]).unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("a.txt"), "theirs\n").unwrap();
    let work = commit_all(&wt, "turn", "agent").unwrap().unwrap();
    std::fs::write(dir.join("a.txt"), "ours\n").unwrap();
    commit_all(&dir, "ours", "person").unwrap().unwrap();
    std::fs::write(dir.join("notes.txt"), "not committed\n").unwrap();
    let why = merge(&dir, "main", "", &work, "Merge task T1")
        .unwrap_err()
        .words("the work", "main");
    let notes = std::fs::read_to_string(dir.join("notes.txt")).unwrap();
    let stash = git(&dir, &["stash", "list"]).unwrap();
    assert_eq!(
        (notes.as_str(), stash.as_str()),
        ("not committed\n", ""),
        "{why}"
    );
}

/// Other settings of a repository that change what a merge does, or whether it goes through.
#[test]
fn a_merge_of_workrooms_own_goes_by_none_of_the_repositorys_settings() {
    let (_temp, dir, wt) = repo("own-other-settings");
    for (key, value) in [
        ("merge.verifySignatures", "true"),
        ("merge.log", "true"),
        ("branch.main.mergeOptions", "--no-commit -s ours"),
        ("branch.task/t1.mergeOptions", "--squash"),
    ] {
        git(&dir, &["config", key, value]).unwrap();
    }
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("b.txt"), "two\n").unwrap();
    commit_all(&wt, "a turn", "agent").unwrap().unwrap();
    std::fs::write(dir.join("c.txt"), "main moved\n").unwrap();
    commit_all(&dir, "main", "person").unwrap().unwrap();
    let updated = merge_base_in(&wt, "", "main", "Bring main in").unwrap();
    assert!(matches!(updated, Updated::Merged(_)), "{updated:?}");
    let work = head(&wt).unwrap();
    let merged = merge_in(&dir, "main", &work, "Merge it", "again").unwrap();
    let said = git(&dir, &["log", "-1", "--format=%B", &merged]).unwrap();
    assert_eq!(said.trim(), "Merge it");
    assert_eq!(std::fs::read_to_string(dir.join("b.txt")).unwrap(), "two\n");
}

/// Git can keep how the person settled a clash, and settle the next such one by itself. An update names what clashes all
/// the same: nobody has looked at it here.
#[test]
fn a_clash_that_git_remembers_the_answer_to_is_still_asked_about() {
    let (_temp, dir, wt) = repo("own-rerere");
    git(&dir, &["config", "rerere.enabled", "true"]).unwrap();
    git(&dir, &["config", "rerere.autoUpdate", "true"]).unwrap();
    let own = |at: &Path, args: &[&str]| {
        let id = ["-c", "user.name=t", "-c", "user.email=t@localhost"];
        let mut c = Command::new(GIT);
        c.arg("-C").arg(at).args(id).args(args);
        assert!(c.output().is_ok());
    };
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("a.txt"), "the task's\n").unwrap();
    commit_all(&wt, "turn", "agent").unwrap().unwrap();
    std::fs::write(dir.join("a.txt"), "main's\n").unwrap();
    commit_all(&dir, "main", "person").unwrap().unwrap();
    own(&wt, &["merge", "main"]);
    std::fs::write(wt.join("a.txt"), "both\n").unwrap();
    own(&wt, &["add", "a.txt"]);
    own(&wt, &["commit", "-q", "-m", "settled"]);
    own(&wt, &["reset", "-q", "--hard", "HEAD~1"]);
    let updated = merge_base_in(&wt, "", "main", "Bring main in");
    assert_eq!(updated, Ok(Updated::Conflicts(vec!["a.txt".into()])));
    assert!(has_marks(&wt.join("a.txt")));
}
