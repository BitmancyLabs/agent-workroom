//! Worktrees and branches.

use super::*;

/// Made by hand, so that git itself would refuse both folders: a look that asked it would find no merge in them.
#[test]
fn a_merge_in_progress_is_seen_with_no_git_program() {
    let temp = temp("merging");
    let (copy, kept, plain) = (
        temp.join("copy"),
        temp.join("repo/worktrees/t1"),
        temp.join("plain"),
    );
    for dir in [&copy, &kept, &plain.join(".git")] {
        std::fs::create_dir_all(dir).unwrap();
    }
    assert!(!merging(&copy), "no git folder at all");
    for at in [kept.display().to_string(), "../repo/worktrees/t1".into()] {
        std::fs::write(copy.join(".git"), format!("gitdir: {at}\n")).unwrap();
        assert!(!merging(&copy), "{at}: no merge");
        std::fs::write(kept.join("MERGE_HEAD"), "x\n").unwrap();
        assert!(merging(&copy), "{at}");
        assert_eq!(merge_head(&copy), None, "git does not know this folder");
        std::fs::remove_file(kept.join("MERGE_HEAD")).unwrap();
    }
    assert!(!merging(&plain));
    std::fs::write(plain.join(".git/MERGE_HEAD"), "x\n").unwrap();
    assert!(merging(&plain), "a folder that is no worktree of another");
    assert!(!merging(Path::new("")), "a task with no copy yet");
}

/// A task's folder that has lost its `.git` lies in whatever repository is further up: a home folder kept in git, say.
#[test]
fn a_folder_with_no_repository_of_its_own_uses_none_further_up() {
    let (temp, dir, _) = repo("further-up");
    let head = one_line(&dir, &["rev-parse", "HEAD"]).unwrap();
    let copy = dir.join("tasks/t1");
    std::fs::create_dir_all(&copy).unwrap();
    std::fs::write(copy.join("b.txt"), "the agent's\n").unwrap();
    std::fs::write(dir.join("own.txt"), "the person's\n").unwrap();
    let by_a_link = temp.join("link");
    std::os::unix::fs::symlink(&copy, &by_a_link).unwrap();
    for at in [&copy, &by_a_link] {
        assert!(commit_work(at, "work", "agent").is_err(), "{at:?}");
        assert!(uncommitted(at).is_err() && crate::head(at).is_err());
        // Who asks whether there is one further up is told.
        assert!(inspect(at).unwrap_err().contains("is inside a repository"));
        assert!(in_a_repository(at) && can_start_tracking(at).is_err());
    }
    assert_eq!(one_line(&dir, &["rev-parse", "HEAD"]).unwrap(), head);
    let staged = git(&dir, &["diff", "--cached", "--name-only"]).unwrap();
    assert_eq!(staged, "", "nothing of theirs is taken in");
}

#[test]
fn a_branch_is_deleted_only_when_the_base_holds_it_and_no_worktree_has_it() {
    let (_temp, dir, wt) = repo("branchgone");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("b.txt"), "two\n").unwrap();
    let tip = commit_all(&wt, "work", "agent").unwrap().unwrap();
    assert!(
        !remove_branch_if_held(&dir, "task/t1", "main").unwrap(),
        "not while main lacks its commit"
    );
    merge(&dir, "main", "", &tip, "Merge task T1").unwrap();
    assert!(
        !remove_branch_if_held(&dir, "task/t1", "main").unwrap(),
        "main holds the work as one commit of its own, not the branch's: not until the branch's commits are kept"
    );
    keep_finished(&dir, "T1-0", &tip).unwrap();
    assert!(
        !remove_branch_if_held(&dir, "task/t1", "main").unwrap(),
        "not while a worktree has it checked out"
    );
    worktree_remove(&dir, &wt).unwrap();
    assert!(remove_branch_if_held(&dir, "task/t1", "main").unwrap());
    assert!(!branch_exists(&dir, "task/t1"));
    assert!(
        !remove_branch_if_held(&dir, "task/t1", "main").unwrap(),
        "a branch that is gone is not deleted again"
    );
    let d = diff_to(&dir, &parent(&dir, &tip).unwrap(), &tip, 1 << 20).unwrap();
    assert_eq!(
        d.files,
        vec![("A".to_string(), "b.txt".to_string())],
        "the change is still read in the project folder"
    );
    assert_eq!(
        lines_to(&dir, &parent(&dir, &tip).unwrap(), &tip).unwrap(),
        vec![("b.txt".to_string(), Some((1, 0)))],
        "with how many lines of each file"
    );
    assert!(
        keep_finished(&dir, "../heads/main", &tip).is_err(),
        "a kept name is one plain word"
    );
    // A branch whose last commit main does not hold stays, worktree or not.
    worktree_add(&dir, &wt, "task/t2", "main").unwrap();
    std::fs::write(wt.join("c.txt"), "three\n").unwrap();
    commit_all(&wt, "more", "agent").unwrap().unwrap();
    worktree_remove(&dir, &wt).unwrap();
    assert!(!remove_branch_if_held(&dir, "task/t2", "main").unwrap());
    assert!(branch_exists(&dir, "task/t2"));
}

fn listed(dir: &Path) -> Vec<String> {
    git(dir, &["worktree", "list", "--porcelain"])
        .unwrap()
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .map(str::to_string)
        .collect()
}

/// Only the worktrees in Workroom's own folder whose folder is gone are forgotten: a person's own worktree of the
/// project, on a disk that is not plugged in now, stays listed, as does a locked one of ours.
#[test]
fn only_workroom_s_own_missing_worktrees_are_pruned() {
    let (temp, dir, _wt) = repo("pruneown");
    let ours = temp.join("worktrees");
    let theirs = temp.join("elsewhere");
    std::fs::create_dir_all(&ours).unwrap();
    std::fs::create_dir_all(&theirs).unwrap();
    let (gone, kept, locked, persons) = (
        ours.join("t1"),
        ours.join("t2"),
        ours.join("t3"),
        theirs.join("mine"),
    );
    worktree_add(&dir, &gone, "task/t1", "main").unwrap();
    worktree_add(&dir, &kept, "task/t2", "main").unwrap();
    worktree_add(&dir, &locked, "task/t3", "main").unwrap();
    worktree_add(&dir, &persons, "mine", "main").unwrap();
    git(&dir, &["worktree", "lock", &locked.to_string_lossy()]).unwrap();
    for d in [&gone, &locked, &persons] {
        std::fs::remove_dir_all(d).unwrap();
    }
    assert_eq!(prune_under(&dir, &ours), 1);
    let now = listed(&dir);
    let has = |p: &Path| now.iter().any(|l| Path::new(l) == p);
    assert!(!has(&gone), "{now:?}");
    assert!(has(&kept) && has(&locked) && has(&persons), "{now:?}");
    // The branch of the one forgotten is free again: a worktree can have it.
    worktree_readd(&dir, &gone, "task/t1", "main").unwrap();
    assert!(is_worktree(&gone));
    assert!(
        listed(&dir).iter().any(|l| Path::new(l) == persons),
        "readd prunes only beside it"
    );
}

/// A worktree set aside is out of the repository at once (its branch free, git lists it no more), while its
/// files are still there under the other name, to be deleted after.
#[test]
fn a_worktree_set_aside_is_forgotten_and_its_files_kept_aside() {
    let (temp, dir, wt) = repo("setaside");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::create_dir_all(wt.join("node_modules/x")).unwrap();
    std::fs::write(wt.join("node_modules/x/i.js"), "1").unwrap();
    let aside = temp.join(".t1.removing-1");
    worktree_set_aside(&dir, &wt, &aside).unwrap();
    assert!(!wt.exists());
    assert!(aside.join("node_modules/x/i.js").is_file());
    assert!(!listed(&dir).iter().any(|l| Path::new(l) == wt));
    assert!(!is_worktree(&aside), "its .git points nowhere now");
    worktree_readd(&dir, &wt, "task/t1", "main").unwrap();
    assert!(is_worktree(&wt));
}

/// A folder that a removal left half done (its `.git` gone, or pointing nowhere) is no worktree; neither is a
/// folder inside the project.
#[test]
fn a_half_removed_folder_is_not_a_worktree() {
    let (_temp, dir, wt) = repo("halfgone");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    assert!(is_worktree(&wt) && is_worktree(&dir));
    std::fs::create_dir(dir.join("sub")).unwrap();
    assert!(!is_worktree(&dir.join("sub")));
    std::fs::write(wt.join(".git"), "gitdir: /nowhere/at/all\n").unwrap();
    assert!(!is_worktree(&wt));
    std::fs::remove_file(wt.join(".git")).unwrap();
    assert!(!is_worktree(&wt));
}

#[test]
fn a_check_copy_holds_the_commit_and_the_checks_own_build_output() {
    let (temp, dir, wt) = repo("checkcopy");
    std::fs::write(dir.join(".gitignore"), "target/\n").unwrap();
    commit_all(&dir, "ignore", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::create_dir_all(wt.join("src")).unwrap();
    std::fs::write(wt.join("src/lib.txt"), "work\n").unwrap();
    let first = commit_all(&wt, "work", "agent").unwrap().unwrap();
    // Left in the worktree and in no commit: an empty folder a tool made, an ignored build folder the agent
    // made, and a file written after the commit.
    std::fs::create_dir_all(wt.join("crates/.claude/.cc-writes")).unwrap();
    std::fs::create_dir_all(wt.join("target/debug")).unwrap();
    std::fs::write(wt.join("target/debug/planted"), "agent's\n").unwrap();
    std::fs::write(wt.join("late.txt"), "not committed\n").unwrap();
    let (copy, index) = (temp.join("copy"), temp.join("copy.index"));
    std::fs::create_dir(&copy).unwrap();
    check_copy(&wt, &first, &copy, &index).unwrap();
    assert_eq!(
        std::fs::read_to_string(copy.join("src/lib.txt")).unwrap(),
        "work\n"
    );
    assert!(copy.join("a.txt").is_file() && copy.join(".gitignore").is_file());
    for absent in ["crates", "target", "late.txt", ".git"] {
        assert!(!copy.join(absent).exists(), "{absent} came into the copy");
    }
    // The check builds, changes a tracked file and leaves a stray of its own.
    std::fs::create_dir_all(copy.join("target/debug")).unwrap();
    std::fs::write(copy.join("target/debug/built"), "check's\n").unwrap();
    std::fs::write(copy.join("a.txt"), "changed by the check\n").unwrap();
    std::fs::create_dir_all(copy.join("stray/empty")).unwrap();
    std::fs::write(copy.join("notes.txt"), "stray\n").unwrap();
    // The next commit: one file changed, one removed.
    std::fs::write(wt.join("src/lib.txt"), "more work\n").unwrap();
    std::fs::remove_file(wt.join("a.txt")).unwrap();
    std::fs::remove_file(wt.join("late.txt")).unwrap();
    let second = commit_all(&wt, "more", "agent").unwrap().unwrap();
    check_copy(&wt, &second, &copy, &index).unwrap();
    assert_eq!(
        std::fs::read_to_string(copy.join("src/lib.txt")).unwrap(),
        "more work\n"
    );
    assert!(
        !copy.join("a.txt").exists(),
        "a file the commit removed stays"
    );
    assert_eq!(
        std::fs::read_to_string(copy.join("target/debug/built")).unwrap(),
        "check's\n"
    );
    for absent in ["stray", "notes.txt", "late.txt", "target/debug/planted"] {
        assert!(!copy.join(absent).exists(), "{absent} is in the copy");
    }
    // Back to the first commit, as a check of it again would: the changed file is as committed.
    check_copy(&wt, &first, &copy, &index).unwrap();
    assert_eq!(
        std::fs::read_to_string(copy.join("a.txt")).unwrap(),
        "one\n"
    );
    assert!(check_copy(&wt, "no-such-commit", &copy, &index).is_err());
    assert!(check_copy(&wt, &first, Path::new("copy"), &index).is_err());
    // What the copy holds beside the commit's files: its build output, a folder ignored whole said once.
    std::fs::create_dir_all(copy.join("src/target")).unwrap();
    std::fs::write(copy.join("src/target/x"), "nested\n").unwrap();
    std::fs::write(copy.join("untracked.txt"), "not ignored\n").unwrap();
    let mut ignored = ignored_in_copy(&wt, &copy, &index).unwrap();
    ignored.sort();
    assert_eq!(ignored, ["src/target/", "target/"]);
    // The same of a copy of the worktree as it is now: a file that git was told of is left out by no rule.
    for name in ["told.log", "own.log"] {
        std::fs::write(wt.join(name), "x").unwrap();
        std::fs::write(copy.join(name), "x").unwrap();
    }
    git(&wt, &["add", "-f", "told.log"]).unwrap();
    std::fs::write(copy.join(".gitignore"), "target/\n*.log\n").unwrap();
    let mut ignored = ignored_in(&wt, &copy).unwrap();
    ignored.sort();
    assert_eq!(ignored, ["own.log", "src/target/", "target/"]);
}

/// Where a branch is checked out is asked in a way git 2.34 (Ubuntu 22.04) knows too: the project folder for its own
/// branch, the worktree for a task's, none for a branch no worktree has.
#[test]
fn where_a_branch_is_checked_out() {
    let (_temp, dir, wt) = repo("checkedout");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    git(&dir, &["branch", "spare", "main"]).unwrap();
    let canon = |p: Option<PathBuf>| p.map(|p| p.canonicalize().unwrap());
    assert_eq!(
        canon(checked_out_at(&dir, "main").unwrap()),
        Some(dir.canonicalize().unwrap())
    );
    assert_eq!(
        canon(checked_out_at(&dir, "task/t1").unwrap()),
        Some(wt.canonicalize().unwrap())
    );
    assert_eq!(checked_out_at(&dir, "spare").unwrap(), None);
    assert_eq!(checked_out_at(&dir, "not-there").unwrap(), None);
}

/// Tasks of one project that start in the same moment each get their worktree, while others go: git reads the entry of
/// every other worktree of the repository as it adds one, and gives up on one that is half written or half gone.
#[test]
fn worktrees_added_and_removed_at_the_same_moment_do_not_fail_each_other() {
    let (temp, dir, _) = repo("same-moment");
    let failed: Vec<String> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..8)
            .map(|n| {
                let (dir, wt) = (&dir, temp.join(format!("w{n}")));
                let aside = temp.join(format!("w{n}-aside"));
                s.spawn(move || {
                    let branch = format!("task/w{n}");
                    (0..40).try_for_each(|round| {
                        worktree_add(dir, &wt, &branch, "main")?;
                        if round % 2 == 0 {
                            worktree_remove(dir, &wt)?;
                        } else {
                            worktree_set_aside(dir, &wt, &aside)?;
                            std::fs::remove_dir_all(&aside).map_err(|e| e.to_string())?;
                        }
                        match remove_branch_if_held(dir, &branch, "main")? {
                            true => Ok(()),
                            false => Err(format!("{branch} is still held")),
                        }
                    })
                })
            })
            .collect();
        threads
            .into_iter()
            .filter_map(|t| t.join().unwrap().err())
            .collect()
    });
    assert_eq!(failed, Vec::<String>::new());
}
