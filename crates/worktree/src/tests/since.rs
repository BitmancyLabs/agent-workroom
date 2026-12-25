//! What a task changed since an earlier commit of its own work, without the newer work of the project that came in.

use super::*;

const MAX: usize = 60_000;

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

fn save(dir: &Path, files: &[(&str, &str)]) -> String {
    for (name, text) in files {
        write(dir, name, text);
    }
    commit_all(dir, "work", "test").unwrap().unwrap()
}

/// Bring the base into the task as Update does; give the base's tip, which is the task's base from then on.
fn update(dir: &Path, wt: &Path) -> String {
    let tip = head(dir).unwrap();
    let done = merge_base_in(wt, "", "main", "Update").unwrap();
    assert!(matches!(done, Updated::Merged(_)));
    tip
}

fn names(s: &Diff) -> Vec<&str> {
    s.files.iter().map(|f| f.1.as_str()).collect()
}

#[test]
fn only_what_changed_after_the_commit_is_in_the_change() {
    let (_temp, dir, wt) = repo("since-plain");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let base = head(&wt).unwrap();
    let seen = save(&wt, &[("before.txt", "before\n")]);
    let (none, ..) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert!(none.files.is_empty() && none.patch.is_empty());
    save(&wt, &[("after.txt", "after\n")]);
    // The project went on, but nothing of it was brought in.
    save(&dir, &[("theirs.txt", "theirs\n")]);
    let (s, newer, _) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert_eq!((names(&s), newer), (vec!["after.txt"], Newer::None));
    assert!(s.patch.contains("+after") && !s.patch.contains("before"));
    assert!(since(&wt, &seen, &base, "HEAD", 20).unwrap().0.cut);
    let gone = since(&wt, &"0".repeat(40), &base, "HEAD", MAX)
        .err()
        .unwrap();
    assert!(gone.contains("not there any more"), "{gone}");
}

#[test]
fn newer_work_of_the_project_is_left_out_and_a_file_both_changed_is_named() {
    let (_temp, dir, wt) = repo("since-update");
    let both = |first: &str, last: &str| format!("{first}\n2\n3\n4\n5\n6\n7\n8\n{last}\n");
    save(&dir, &[("both.txt", &both("1", "9"))]);
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let seen = save(&wt, &[("both.txt", &both("item", "9"))]);
    save(
        &dir,
        &[("both.txt", &both("1", "project")), ("theirs.txt", "x\n")],
    );
    let base = update(&dir, &wt);
    save(&wt, &[("own.txt", "own\n")]);
    let (s, newer, _) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert_eq!(names(&s), ["both.txt", "own.txt"]);
    assert_eq!(newer, Newer::LeftOut(vec!["both.txt".into()]));
    assert!(s.patch.contains("+own") && !s.patch.contains("theirs.txt"));
}

#[test]
fn an_item_with_no_work_of_its_own_shows_nothing_of_the_newer_work() {
    let (_temp, dir, wt) = repo("since-none");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let seen = head(&wt).unwrap();
    let base = save(&dir, &[("theirs.txt", "x\n")]);
    git(&wt, &["merge", "-q", "--ff-only", "main"]).unwrap();
    let (s, newer, _) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert!(s.files.is_empty() && s.patch.is_empty(), "{}", s.patch);
    assert_eq!(newer, Newer::LeftOut(vec![]));
}

#[test]
fn an_update_that_ended_in_a_conflict_shows_what_the_item_made_of_it() {
    let (_temp, dir, wt) = repo("since-conflict");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let seen = save(&wt, &[("a.txt", "item\n")]);
    let base = save(&dir, &[("a.txt", "project\n"), ("theirs.txt", "x\n")]);
    let done = merge_base_in(&wt, "", "main", "Update").unwrap();
    assert_eq!(done, Updated::Conflicts(vec!["a.txt".into()]));
    save(&wt, &[("a.txt", "combined\n")]);
    let (s, newer, undone) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert_eq!(names(&s), ["a.txt"]);
    assert_eq!(newer, Newer::LeftOut(vec!["a.txt".into()]));
    assert!(s.patch.contains("+combined") && undone.is_empty());
}

#[test]
fn a_conflict_settled_with_the_items_old_text_names_the_file() {
    let (_temp, dir, wt) = repo("since-old-text");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let seen = save(&wt, &[("a.txt", "item\n")]);
    let base = save(&dir, &[("a.txt", "project\n"), ("theirs.txt", "x\n")]);
    let done = merge_base_in(&wt, "", "main", "Update").unwrap();
    assert_eq!(done, Updated::Conflicts(vec!["a.txt".into()]));
    save(&wt, &[("a.txt", "item\n")]);
    let (s, newer, undone) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert!(s.files.is_empty() && newer == Newer::LeftOut(vec![]));
    assert_eq!(undone, ["a.txt"]);
}

#[test]
fn newer_work_the_item_writes_over_with_the_text_from_before_names_the_file() {
    let (_temp, dir, wt) = repo("since-put-back");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let seen = save(&wt, &[("own.txt", "own\n")]);
    save(&dir, &[("a.txt", "new price\n"), ("theirs.txt", "x\n")]);
    let base = update(&dir, &wt);
    save(&wt, &[("a.txt", "one\n")]);
    let (s, newer, undone) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert!(s.files.is_empty() && newer == Newer::LeftOut(vec![]));
    assert_eq!(undone, ["a.txt"]);
}

#[test]
fn with_no_common_commit_the_whole_change_is_given_as_not_told_apart() {
    let (_temp, dir, wt) = repo("since-unrelated");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let seen = save(&wt, &[("own.txt", "own\n")]);
    git(&dir, &["checkout", "-q", "--orphan", "other"]).unwrap();
    let base = save(&dir, &[("theirs.txt", "x\n")]);
    save(&wt, &[("own.txt", "own again\n")]);
    let (s, newer, _) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert_eq!((names(&s), newer), (vec!["own.txt"], Newer::Unknown));
    assert!(s.patch.contains("+own again"));
}

#[test]
fn work_joined_from_online_is_left_out() {
    let (temp, seed, project, up, _push) = super::remote::behind_by("since-online");
    let wt = temp.join("wt");
    worktree_add(&project, &wt, "task/t1", "main").unwrap();
    let seen = save(&wt, &[("own.txt", "own\n")]);
    let online = save(&seed, &[("there.txt", "there\n")]);
    let origin = one_line(&project, &["config", "--get", "remote.origin.url"]).unwrap();
    git(&seed, &["push", "-q", &origin, "main"]).unwrap();
    fetch_upstream(&project, &up, std::time::Duration::from_secs(20)).unwrap();
    let done = merge_online_in(&wt, &online, "Join").unwrap();
    assert!(matches!(done, Updated::Merged(_)));
    save(&wt, &[("own.txt", "own again\n")]);
    let (s, newer, _) = since(&wt, &seen, &online, "HEAD", MAX).unwrap();
    assert_eq!(names(&s), ["own.txt"]);
    assert_eq!(newer, Newer::LeftOut(vec![]));
}

#[test]
fn a_rewritten_base_is_left_out_too() {
    let (_temp, dir, wt) = repo("since-rewritten");
    let first = head(&dir).unwrap();
    save(&dir, &[("dropped.txt", "x\n")]);
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let seen = save(&wt, &[("own.txt", "own\n")]);
    git(&dir, &["reset", "-q", "--hard", &first]).unwrap();
    save(&dir, &[("theirs.txt", "x\n")]);
    let base = update(&dir, &wt);
    save(&wt, &[("own.txt", "own again\n")]);
    let (s, newer, _) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert_eq!(names(&s), ["own.txt"]);
    assert_eq!(newer, Newer::LeftOut(vec![]));
    assert!(!s.patch.contains("theirs.txt"));
}

/// Git reads `*` and `:(top)` in a name as a pattern where it is not told otherwise.
#[test]
fn a_file_name_that_reads_as_a_pattern_stands_for_itself() {
    let (_temp, dir, wt) = repo("since-literal");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let seen = save(&wt, &[("own.txt", "own\n")]);
    save(&dir, &[("ab.txt", "theirs\n"), ("x", "theirs\n")]);
    let base = update(&dir, &wt);
    save(&wt, &[("a*.txt", "star\n"), (":(top)x", "top\n")]);
    let (s, newer, _) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert_eq!(names(&s), [":(top)x", "a*.txt"]);
    assert_eq!(newer, Newer::LeftOut(vec![]));
    assert!(s.patch.contains("+star") && s.patch.contains("+top"));
    assert!(!s.patch.contains("theirs"), "{}", s.patch);
}

#[test]
fn more_file_names_than_a_command_line_takes_give_the_whole_change() {
    let (_temp, dir, wt) = repo("since-many");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let seen = save(&wt, &[("own.txt", "own\n")]);
    save(&dir, &[("a-theirs.txt", "theirs\n")]);
    let base = update(&dir, &wt);
    let long = "n".repeat(200);
    for n in 0..600 {
        write(&wt, &format!("{long}{n}"), "x\n");
    }
    save(&wt, &[]);
    let (s, newer, _) = since(&wt, &seen, &base, "HEAD", MAX).unwrap();
    assert_eq!(newer, Newer::Within);
    assert_eq!(s.files.len(), 601);
    assert!(s.patch.contains("a-theirs.txt"));
}
