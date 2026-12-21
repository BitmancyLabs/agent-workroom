//! A task's commits in the person's name, for sending them.

use super::*;

fn field(dir: &Path, sha: &str, format: &str) -> String {
    git(dir, &["log", "-1", &format!("--format={format}"), sha])
        .unwrap()
        .trim()
        .to_string()
}

#[test]
fn the_agents_commits_go_out_in_the_persons_name_with_the_same_files_dates_and_shape() {
    let (_temp, dir, wt) = repo("in-name");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("b.txt"), "two\n").unwrap();
    let one = commit_all(&wt, "Turn 1", "Claude Code").unwrap().unwrap();
    std::fs::write(wt.join("c.txt"), "three\n").unwrap();
    let two = commit_all(&wt, "Turn 2", "Claude Code").unwrap().unwrap();
    let not = vec![
        "refs/heads/main".to_string(),
        "refs/remotes/origin/main".to_string(),
    ];
    let out = in_name_of(&dir, &two, &not, ("Pat Person", "pat@example.invalid")).unwrap();
    assert_ne!(out, two);
    for sha in [out.clone(), field(&dir, &out, "%P")] {
        assert_eq!(
            field(&dir, &sha, "%an <%ae>|%cn <%ce>"),
            "Pat Person <pat@example.invalid>|Pat Person <pat@example.invalid>"
        );
        assert!(
            field(&dir, &sha, "%B").ends_with("Assisted-by: Claude Code (Workroom)"),
            "{}",
            field(&dir, &sha, "%B")
        );
    }
    assert_eq!(
        field(&dir, &out, "%T"),
        field(&dir, &two, "%T"),
        "the same files"
    );
    assert_eq!(
        field(&dir, &out, "%ad %cd"),
        field(&dir, &two, "%ad %cd"),
        "the same dates"
    );
    assert_eq!(
        field(&dir, &field(&dir, &out, "%P"), "%P"),
        field(&dir, &one, "%P"),
        "on the same base commit"
    );
    // The same every time; more work goes on top of what was sent; the branch is as it was.
    assert_eq!(
        in_name_of(&dir, &two, &not, ("Pat Person", "pat@example.invalid")).unwrap(),
        out
    );
    std::fs::write(wt.join("d.txt"), "four\n").unwrap();
    let three = commit_all(&wt, "Turn 3", "Claude Code").unwrap().unwrap();
    let later = in_name_of(&dir, &three, &not, ("Pat Person", "pat@example.invalid")).unwrap();
    assert_eq!(
        field(&dir, &later, "%P"),
        out,
        "the next push is a fast-forward of the last"
    );
    assert_eq!(head(&wt).unwrap(), three);
}

#[test]
fn the_persons_own_commits_and_the_base_stay_as_they_are() {
    let (_temp, dir, wt) = repo("in-name-own");
    let base = head(&dir).unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("b.txt"), "two\n").unwrap();
    git(&wt, &["add", "-A"]).unwrap();
    git(
        &wt,
        &[
            "-c",
            "user.name=Pat",
            "-c",
            "user.email=pat@example.invalid",
            "commit",
            "-q",
            "-m",
            "mine",
        ],
    )
    .unwrap();
    let mine = head(&wt).unwrap();
    let not = vec!["refs/heads/main".to_string()];
    assert_eq!(
        in_name_of(&dir, &mine, &not, ("Pat", "pat@example.invalid")).unwrap(),
        mine,
        "nothing of this program's: sent as it is"
    );
    assert_eq!(
        in_name_of(&dir, &base, &not, ("Pat", "pat@example.invalid")).unwrap(),
        base
    );
    // With no name of the person's own, nothing is made again.
    std::fs::write(wt.join("c.txt"), "x\n").unwrap();
    let agent = commit_all(&wt, "Turn", "Claude Code").unwrap().unwrap();
    assert_eq!(
        in_name_of(&dir, &agent, &not, (NAME, EMAIL)).unwrap(),
        agent
    );
}
