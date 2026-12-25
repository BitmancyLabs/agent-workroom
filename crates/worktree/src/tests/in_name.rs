//! A task's work as the one commit that is sent somewhere, in the person's name.

use super::*;

const PAT: (&str, &str) = ("Pat Person", "pat@example.invalid");

fn field(dir: &Path, sha: &str, format: &str) -> String {
    git(dir, &["log", "-1", &format!("--format={format}"), sha])
        .unwrap()
        .trim()
        .to_string()
}

/// git as somebody with a name, for what this program doesn't do itself.
fn named(dir: &Path, args: &[&str]) -> String {
    let who = [
        "-c",
        "user.name=Sam",
        "-c",
        "user.email=sam@example.invalid",
    ];
    let out = git(dir, &[&who[..], args].concat()).unwrap();
    out.trim().to_string()
}

fn main_only() -> Vec<String> {
    vec!["refs/heads/main".to_string()]
}

/// A turn of the agent: `text` in `file`, committed.
fn turn(wt: &Path, file: &str, text: &str) -> String {
    std::fs::write(wt.join(file), text).unwrap();
    commit_all(wt, "Turn", "Claude Code").unwrap().unwrap()
}

/// Something git saw at the remote, without one there.
fn seen_online(dir: &Path, branch: &str, commit: &str) {
    let name = format!("refs/remotes/origin/{branch}");
    git(dir, &["update-ref", &name, commit]).unwrap();
}

#[test]
fn the_turns_go_out_as_one_commit_by_the_person_the_same_every_time() {
    let (_temp, dir, wt) = repo("one-commit");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    turn(&wt, "notes.txt", "never to leave\n");
    turn(&wt, "b.txt", "two\n");
    std::fs::remove_file(wt.join("notes.txt")).unwrap();
    let tip = commit_all(&wt, "Turn 3", "Codex").unwrap().unwrap();
    let on = stands_on(&dir, &tip, &base, &main_only()).unwrap();
    assert_eq!(on, std::slice::from_ref(&base));
    let sent = one_commit_by(&dir, &tip, &on, None, "Add b\n\nWorkroom item T1.", PAT).unwrap();
    assert_eq!(field(&dir, &sent, "%P"), base, "one commit on the base");
    assert_eq!(field(&dir, &sent, "%T"), field(&dir, &tip, "%T"));
    assert_eq!(
        field(&dir, &sent, "%an <%ae>|%cn <%ce>"),
        "Pat Person <pat@example.invalid>|Pat Person <pat@example.invalid>"
    );
    assert_eq!(field(&dir, &sent, "%ai|%ci"), field(&dir, &tip, "%ci|%ci"));
    assert_eq!(
        field(&dir, &sent, "%B"),
        "Add b\n\nWorkroom item T1.\n\nAssisted-by: Claude Code (Workroom)\nAssisted-by: Codex (Workroom)"
    );
    let again = one_commit_by(&dir, &tip, &on, None, "Add b\n\nWorkroom item T1.", PAT).unwrap();
    assert_eq!(again, sent);
    assert_eq!(head(&wt).unwrap(), tip, "the task's branch is as it was");
}

#[test]
fn more_work_goes_on_top_of_what_was_sent_with_the_newer_base_it_took_in() {
    let (_temp, dir, wt) = repo("one-commit-more");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let first = turn(&wt, "b.txt", "two\n");
    let on = stands_on(&dir, &first, &base, &main_only()).unwrap();
    let sent = one_commit_by(&dir, &first, &on, None, "Add", PAT).unwrap();
    keep_sent(&dir, "here", "task/t1", &sent).unwrap();
    let last = last_sent(&dir, "here", "task/t1");
    assert_eq!(last.as_deref(), Some(sent.as_str()));
    let same = one_commit_by(&dir, &first, &on, last.as_deref(), "Another title", PAT).unwrap();
    assert_eq!(same, sent, "nothing new: the one sent already");

    let second = turn(&wt, "b.txt", "three\n");
    let more = one_commit_by(&dir, &second, &on, last.as_deref(), "Add", PAT).unwrap();
    assert_eq!(field(&dir, &more, "%P"), sent, "no force is needed");

    // The task takes in a newer main: both go before the new commit, and main's own files are not its change.
    std::fs::write(dir.join("m.txt"), "main\n").unwrap();
    let newer = commit_all(&dir, "On main", "somebody").unwrap().unwrap();
    named(&wt, &["merge", "-q", "--no-edit", "main"]);
    let tip = head(&wt).unwrap();
    let on = stands_on(&dir, &tip, &base, &main_only()).unwrap();
    assert_eq!(on, std::slice::from_ref(&newer));
    let third = one_commit_by(&dir, &tip, &on, Some(&more), "Add", PAT).unwrap();
    assert_eq!(field(&dir, &third, "%P"), format!("{more} {newer}"));
    let changed = git(&dir, &["diff", "--name-only", &newer, &third]).unwrap();
    assert_eq!(changed.trim(), "b.txt");
}

#[test]
fn only_what_was_sent_to_the_same_address_from_here_counts_as_sent() {
    let (_temp, dir, wt) = repo("one-commit-last");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let first = turn(&wt, "b.txt", "two\n");
    // On a remote as git last saw it: the turns an earlier version sent, or somebody's revert to them.
    seen_online(&dir, "task/t1", &first);
    assert_eq!(last_sent(&dir, "here", "task/t1"), None);
    let on = std::slice::from_ref(&base);
    let sent = one_commit_by(&dir, &first, on, None, "Add", PAT).unwrap();
    keep_sent(&dir, "here", "task/t1", &sent).unwrap();
    keep_sent(&dir, "there", "task/t1", &base).unwrap();
    keep_sent(&dir, "here", "task/t10", &base).unwrap();
    assert_eq!(last_sent(&dir, "here", "task/t1"), Some(sent.clone()));
    assert_eq!(last_sent(&dir, "elsewhere", "task/t1"), None);

    forget_sent(&dir, Some("there"), "task/t1").unwrap();
    assert_eq!(last_sent(&dir, "there", "task/t1"), None);
    assert_eq!(last_sent(&dir, "here", "task/t1"), Some(sent));
    forget_sent(&dir, None, "task/t1").unwrap();
    assert_eq!(last_sent(&dir, "here", "task/t1"), None);
    assert_eq!(last_sent(&dir, "here", "task/t10"), Some(base.clone()));

    // Other work that gets the name later does not follow what this one sent.
    let other = wt.with_file_name("other");
    worktree_add_at(&dir, &other, "task/t10", &base).unwrap();
    assert_eq!(last_sent(&dir, "here", "task/t10"), None);
}

#[test]
fn the_bases_own_commits_go_along_as_they_are_and_are_named() {
    let (_temp, dir, wt) = repo("one-commit-along");
    let online = head(&dir).unwrap();
    std::fs::write(dir.join("m.txt"), "main\n").unwrap();
    let ahead = commit_all(&dir, "Not online yet", "somebody")
        .unwrap()
        .unwrap();
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let tip = turn(&wt, "b.txt", "two\n");
    let from = [main_only(), vec!["refs/remotes/origin/main".into()]].concat();
    assert_eq!(
        goes_along(&dir, "origin", std::slice::from_ref(&base), None),
        None
    );
    seen_online(&dir, "main", &online);
    let on = stands_on(&dir, &tip, &base, &from).unwrap();
    assert_eq!(on, [ahead], "the newest of them");
    let along = goes_along(&dir, "origin", &on, None).unwrap();
    assert_eq!(along, ["Not online yet"]);
    let sent = one_commit_by(&dir, &tip, &on, None, "Add", PAT).unwrap();
    let along = goes_along(&dir, "origin", &on, Some(&sent)).unwrap();
    assert!(along.is_empty(), "they are there since the last push");
}

#[test]
fn others_are_named_and_a_base_the_work_does_not_have_is_refused() {
    let (_temp, dir, wt) = repo("one-commit-others");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let on = [base.clone()];
    assert_eq!(
        one_commit_by(&dir, &base, &on, None, "Add", PAT).unwrap(),
        base,
        "nothing of the task's: sent as it is"
    );
    for (name, mail) in [PAT, ("Sam Else", "sam@example.invalid")] {
        std::fs::write(wt.join("b.txt"), name).unwrap();
        git(&wt, &["add", "-A"]).unwrap();
        let (name, mail) = (format!("user.name={name}"), format!("user.email={mail}"));
        let by = ["-c", &name, "-c", &mail, "commit", "-q", "-m", "mine"];
        git(&wt, &by).unwrap();
    }
    let tip = head(&wt).unwrap();
    let sent = one_commit_by(&dir, &tip, &on, None, "Add", PAT).unwrap();
    assert_eq!(
        field(&dir, &sent, "%B"),
        "Add\n\nCo-Authored-By: Sam Else <sam@example.invalid>"
    );
    std::fs::write(dir.join("m.txt"), "main\n").unwrap();
    let newer = commit_all(&dir, "On main", "somebody").unwrap().unwrap();
    let refused = one_commit_by(&dir, &tip, &[newer], None, "Add", PAT);
    assert!(refused.is_err(), "it would undo what main has: {refused:?}");
}
