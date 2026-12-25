//! A base whose own commits are set aside (`aside.rs`), and the tasks that started from it before.

use super::remote::behind_by;
use super::*;

const WAIT: std::time::Duration = std::time::Duration::from_secs(20);

fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap_or_else(|_| "(none)".into())
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

fn save(dir: &Path, message: &str) -> String {
    commit_all(dir, message, "test").unwrap().unwrap()
}

/// Commit in the seed and push it, as another person's work on the remote; then fetch it into the project.
fn online(seed: &Path, project: &Path, up: &Upstream, message: &str) -> String {
    let sha = save(seed, message);
    let origin = one_line(project, &["config", "--get", "remote.origin.url"]).unwrap();
    git(seed, &["push", "-q", &origin, "main"]).unwrap();
    fetch_upstream(project, up, WAIT).unwrap();
    sha
}

#[test]
fn work_that_was_squashed_into_the_remote_does_not_hold_the_base_back() {
    let (_t, seed, project, up, _push) = behind_by("aside-squash");
    // Two tasks finished here; on the remote both came in as one commit, and more work followed on the same file.
    write(&project, "one.txt", "1\n");
    save(&project, "Finish one");
    write(&project, "a.txt", "one\ntwo\n");
    let mine = save(&project, "Finish two");
    write(&seed, "one.txt", "1\n");
    write(&seed, "a.txt", "one\ntwo\n");
    save(&seed, "One and two (#7)");
    write(&seed, "a.txt", "one\nthree\n");
    let tip = online(&seed, &project, &up, "Then three");

    let kept = aside_branch("main", &mine);
    assert_eq!(
        forward_or_landed(&project, "main", &up).unwrap(),
        FastForward::Replaced {
            from: mine.clone(),
            to: tip.clone(),
            count: 2,
            own: 2,
            kept: kept.clone()
        }
    );
    assert_eq!(head_of(&project, "main").unwrap(), tip);
    assert_eq!(head_of(&project, &kept).unwrap(), mine);
    assert_eq!(read(&project, "a.txt"), "one\nthree\n");
    assert_eq!(uncommitted(&project).unwrap(), 0);
}

#[test]
fn work_taken_over_commit_by_commit_does_not_hold_the_base_back_but_a_part_of_it_does() {
    let (_t, seed, project, up, _push) = behind_by("aside-picked");
    write(&project, "one.txt", "1\n");
    save(&project, "one");
    write(&project, "two.txt", "2\n");
    save(&project, "two");
    write(&seed, "one.txt", "1\n");
    online(&seed, &project, &up, "one, taken over");
    let (mine, theirs) = (head_of(&project, "main").unwrap(), up.tracking.clone());
    assert!(!landed(&project, &mine, &theirs).unwrap(), "two is missing");
    write(&seed, "between.txt", "x\n");
    save(&seed, "between");
    write(&seed, "two.txt", "2\n");
    online(&seed, &project, &up, "two, taken over");
    assert!(landed(&project, &mine, &theirs).unwrap());
}

#[test]
fn a_change_made_in_a_merge_itself_is_not_taken_for_landed() {
    let (_t, seed, project, up, _push) = behind_by("aside-evil");
    git(&project, &["checkout", "-q", "-b", "side"]).unwrap();
    write(&project, "one.txt", "1\n");
    save(&project, "one");
    git(&project, &["checkout", "-q", "main"]).unwrap();
    write(&project, "two.txt", "2\n");
    save(&project, "two");
    let (user, mail) = ("user.name=t", "user.email=t@localhost");
    git(
        &project,
        &[
            "-c",
            user,
            "-c",
            mail,
            "merge",
            "-q",
            "--no-commit",
            "--no-ff",
            "side",
        ],
    )
    .unwrap();
    write(&project, "only-in-the-merge.txt", "3\n");
    save(&project, "Merge side");
    write(&seed, "one.txt", "1\n");
    save(&seed, "one");
    write(&seed, "two.txt", "2\n");
    online(&seed, &project, &up, "two");
    let mine = head_of(&project, "main").unwrap();
    assert!(!landed(&project, &mine, &up.tracking).unwrap());
}

#[test]
fn a_binary_file_that_differs_is_not_taken_for_landed() {
    let (_t, seed, project, up, _push) = behind_by("aside-binary");
    std::fs::write(project.join("p.png"), b"\0\x01mine").unwrap();
    let mine = save(&project, "picture");
    std::fs::write(seed.join("p.png"), b"\0\x01theirs").unwrap();
    online(&seed, &project, &up, "picture");
    assert!(!landed(&project, &mine, &up.tracking).unwrap());
}

/// The base and its remote changed the same line: the case that left Update with nowhere to go.
fn clash(name: &str) -> (Temp, PathBuf, PathBuf, Upstream, String, String) {
    let (t, seed, project, up, _push) = behind_by(name);
    write(&project, "a.txt", "fixed here\n");
    write(&project, "here.txt", "only here\n");
    let mine = save(&project, "Merge task T1: a fix (Workroom)");
    write(&seed, "a.txt", "fixed there\n");
    let theirs = online(&seed, &project, &up, "the same fix, another way");
    (t, seed, project, up, mine, theirs)
}

#[test]
fn the_bases_own_work_is_set_aside_whole_when_the_person_chooses_the_remote() {
    let (_t, _seed, project, up, mine, theirs) = clash("aside-chosen");
    assert_eq!(
        bring_up_to_date(&project, "main", &up).unwrap_err(),
        NotMerged::Clash(vec!["a.txt".into()])
    );
    assert_eq!(
        own_work(&project, "main", &up, 5).unwrap(),
        vec!["Merge task T1: a fix (Workroom)"]
    );
    // Only from the commit the person was shown.
    assert!(set_aside(&project, "main", &up, &theirs).is_err());
    assert_eq!(head_of(&project, "main").unwrap(), mine);
    // A change in no commit is never written over, whichever side changed the file; others stay as they are.
    write(&project, "here.txt", "being edited\n");
    let why = set_aside(&project, "main", &up, &mine).unwrap_err();
    assert!(why.contains("here.txt"), "{why}");
    assert_eq!(head_of(&project, "main").unwrap(), mine);
    assert!(!branch_exists(&project, &aside_branch("main", &mine)));
    git(&project, &["checkout", "--", "here.txt"]).unwrap();
    write(&project, "note.txt", "not committed\n");

    let got = set_aside(&project, "main", &up, &mine).unwrap();
    assert!(
        matches!(
            got,
            FastForward::Replaced {
                own: 1,
                count: 1,
                ..
            }
        ),
        "{got:?}"
    );
    assert_eq!(head_of(&project, "main").unwrap(), theirs);
    assert_eq!(read(&project, "a.txt"), "fixed there\n");
    assert_eq!(read(&project, "here.txt"), "(none)");
    assert_eq!(read(&project, "note.txt"), "not committed\n");
    let kept = aside_branch("main", &mine);
    assert_eq!(
        git(&project, &["show", &format!("{kept}:here.txt")]).unwrap(),
        "only here\n"
    );
    // From here on the base moves forward by itself again.
    assert_eq!(
        forward_or_landed(&project, "main", &up).unwrap(),
        FastForward::UpToDate
    );
}

#[test]
fn a_task_started_from_the_old_base_keeps_its_own_change_and_nothing_else_of_it() {
    for changed_before in [false, true] {
        let (t, _seed, project, up, mine, theirs) = clash(&format!("aside-task-{changed_before}"));
        let wt = t.join("wt");
        worktree_add(&project, &wt, "task/t2", "main").unwrap();
        if changed_before {
            write(&wt, "task.txt", "the task's\n");
            save(&wt, "task");
        }
        set_aside(&project, "main", &up, &mine).unwrap();
        // Merged as two histories, the set-aside fix would clash with the remote's here too.
        let got = merge_base_in(&wt, &mine, "main", "Update").unwrap();
        assert!(matches!(got, Updated::Merged(_)), "{got:?}");
        assert_eq!(read(&wt, "a.txt"), "fixed there\n");
        assert_eq!(read(&wt, "here.txt"), "(none)");
        if changed_before {
            assert_eq!(read(&wt, "task.txt"), "the task's\n");
        } else {
            assert_eq!(
                head(&wt).unwrap(),
                theirs,
                "none of the old base's commits go along"
            );
        }
        assert_eq!(
            merge_base_in(&wt, &theirs, "main", "Update").unwrap(),
            Updated::UpToDate
        );
        // And finished, it brings its own change alone.
        write(&wt, "more.txt", "more\n");
        let work = save(&wt, "more");
        merge(&project, "main", &theirs, &work, "Merge task T2").unwrap();
        assert_eq!(read(&project, "more.txt"), "more\n");
        assert_eq!(read(&project, "here.txt"), "(none)");
    }
}

#[test]
fn a_task_with_no_work_yet_starts_over_at_the_base_and_one_with_work_stays() {
    let (temp, dir, wt) = repo("start-over");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let was = head(&wt).unwrap();
    assert_eq!(start_over_at_base(&wt, &was, "main").unwrap(), None);
    write(&dir, "big.mov", "big\n");
    let first = save(&dir, "a film");
    assert_eq!(
        start_over_at_base(&wt, &was, "main").unwrap(),
        Some(first.clone())
    );
    assert_eq!(read(&wt, "big.mov"), "big\n");
    git(&dir, &["rm", "-q", "big.mov"]).unwrap();
    let second = save(&dir, "moved out");
    assert_eq!(
        start_over_at_base(&wt, &first, "main").unwrap(),
        Some(second.clone())
    );
    assert_eq!(read(&wt, "big.mov"), "(none)");
    write(&wt, "task.txt", "the task's\n");
    let work = save(&wt, "work");
    write(&dir, "more.txt", "more\n");
    save(&dir, "more");
    assert_eq!(start_over_at_base(&wt, &second, "main").unwrap(), None);
    assert_eq!(head(&wt).unwrap(), work);
    drop(temp);
}

#[test]
fn a_task_that_clashes_with_the_new_base_is_left_to_resolve_only_its_own_change() {
    let (t, _seed, project, up, mine, _theirs) = clash("aside-task-clash");
    let wt = t.join("wt");
    worktree_add(&project, &wt, "task/t2", "main").unwrap();
    write(&wt, "a.txt", "changed by the task\n");
    save(&wt, "task");
    set_aside(&project, "main", &up, &mine).unwrap();
    assert_eq!(
        merge_base_in(&wt, &mine, "main", "Update").unwrap(),
        Updated::Conflicts(vec!["a.txt".into()])
    );
    assert_eq!(read(&wt, "here.txt"), "(none)");
    // Resolved and committed as a turn's end does it: the task is counted from what came in, and is up to date.
    let came_in = merge_head(&wt).unwrap();
    write(&wt, "a.txt", "both\n");
    save(&wt, "resolved");
    assert_eq!(
        merge_base_in(&wt, &came_in, "main", "Update").unwrap(),
        Updated::UpToDate
    );
    assert_eq!(
        git(&wt, &["diff", "--name-only", &came_in, "HEAD"]).unwrap(),
        "a.txt\n"
    );
}

#[test]
fn a_task_finished_without_an_update_does_not_bring_the_set_aside_work_back() {
    let (t, _seed, project, up, mine, theirs) = clash("aside-finish");
    let wt = t.join("wt");
    worktree_add(&project, &wt, "task/t2", "main").unwrap();
    write(&wt, "task.txt", "the task's\n");
    let work = save(&wt, "task");
    set_aside(&project, "main", &up, &mine).unwrap();
    // What is staged in the project folder is the person's, and never goes into the task's commit.
    write(&project, "staged.txt", "mine\n");
    git(&project, &["add", "staged.txt"]).unwrap();
    let why = merge(&project, "main", &mine, &work, "Merge task T2")
        .unwrap_err()
        .words("the task's branch", "main");
    assert!(why.contains("staged"), "{why}");
    git(&project, &["rm", "-q", "--cached", "staged.txt"]).unwrap();
    let sha = merge(&project, "main", &mine, &work, "Merge task T2").unwrap();
    assert_eq!(
        one_line(&project, &["rev-parse", &format!("{sha}^")]).unwrap(),
        theirs
    );
    assert_eq!(
        git(&project, &["show", "--name-only", "--format=%s", &sha]).unwrap(),
        "Merge task T2\n\ntask.txt\n"
    );
    assert_eq!(read(&project, "a.txt"), "fixed there\n");

    // A task whose own change clashes is taken back whole, and the files are named.
    let wt = t.join("wt3");
    git(
        &project,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "task/t3",
            &wt.display().to_string(),
            &mine,
        ],
    )
    .unwrap();
    write(&wt, "a.txt", "another\n");
    let work = save(&wt, "task");
    let why = merge(&project, "main", &mine, &work, "Merge task T3")
        .unwrap_err()
        .words("the task's branch", "main");
    assert!(why.contains("conflicts with main in: a.txt"), "{why}");
    assert_eq!(head_of(&project, "main").unwrap(), sha);
    assert_eq!(read(&project, "a.txt"), "fixed there\n");
    assert_eq!(read(&project, "staged.txt"), "mine\n");
}

#[test]
fn work_begun_from_an_earlier_commit_of_another_is_counted_from_where_that_one_is() {
    let (t, project, wt) = repo("begun-from");
    let base = head_of(&project, "main").unwrap();
    worktree_add(&project, &wt, "task/one", "main").unwrap();
    write(&wt, "one.txt", "first\n");
    write(&wt, "same.txt", "first\n");
    let early = save(&wt, "one");
    write(&wt, "one.txt", "second\n");
    let late = save(&wt, "two");
    // Its own change starts where the first task's does.
    assert_eq!(counted_from(&project, &early, &base, "main").unwrap(), base);
    // The first one took the project's newer work in after that commit, so its own change is counted from there now.
    write(&project, "newer.txt", "newer\n");
    let newer = save(&project, "newer");
    assert_eq!(
        counted_from(&project, &early, &newer, "main").unwrap(),
        base
    );
    // The first one's work is in the project up to its last commit, under another one: nothing of it is a change any more.
    assert_eq!(
        counted_from(&project, &early, &late, "main").unwrap(),
        early
    );
    let both = loose_commit(&project, &late, &[&newer, &late], "both").unwrap();
    git(&project, &["reset", "-q", "--hard", &both]).unwrap();
    assert_eq!(counted_from(&project, &early, "", "main").unwrap(), early);
    // The project's own commit under it, before and after its history has the task's commits too.
    assert_eq!(stands_on_base(&project, &early, "main").unwrap(), base);
    assert_eq!(stands_on_base(&project, &late, "task/one").unwrap(), late);
    let anew = made_anew(&project, &early, &base).unwrap();
    assert!(!is_ancestor(&project, &early, &anew).unwrap());
    assert!(is_ancestor(&project, &base, &anew).unwrap());
    assert_eq!(files_to(&project, &early, &anew).unwrap().0.len(), 0);
    assert_eq!(made_anew(&project, &base, &base).unwrap(), base);

    // Only what both changed after they parted is changed on both sides.
    let other = t.join("other");
    let at = other.to_str().unwrap();
    git(
        &project,
        &["worktree", "add", "-q", "-b", "task/two", at, &early],
    )
    .unwrap();
    write(&other, "own.txt", "own\n");
    let own = save(&other, "own");
    assert_eq!(changed_on_both(&project, &own, &late).unwrap(), [""; 0]);
    write(&other, "one.txt", "third\n");
    let third = save(&other, "third");
    assert_eq!(
        changed_on_both(&project, &third, &late).unwrap(),
        ["one.txt"]
    );
}
