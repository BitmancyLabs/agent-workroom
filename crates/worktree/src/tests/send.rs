//! A finished task's work as one commit for a pull request (`send.rs`).

use super::*;

/// A project whose main follows a copy of its own, with a task's worktree.
fn online(name: &str) -> (Temp, PathBuf, PathBuf, Upstream) {
    let (temp, dir, wt) = repo(name);
    let up = temp.join("up.git");
    git(
        &dir,
        &["init", "-q", "--bare", "-b", "main", &up.to_string_lossy()],
    )
    .unwrap();
    git(&dir, &["remote", "add", "origin", &up.to_string_lossy()]).unwrap();
    git(&dir, &["push", "-q", "-u", "origin", "main"]).unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let up = upstream_of(&dir, "main").unwrap();
    (temp, dir, wt, up)
}

fn work(wt: &Path, file: &str, text: &str) -> String {
    std::fs::write(wt.join(file), text).unwrap();
    commit_all(wt, "Turn", "Claude Code").unwrap().unwrap()
}

/// Somebody else's work, online.
fn others(temp: &Temp, branch: &str, file: &str, text: &str) -> String {
    let at = temp.join(format!("other-{}", file.replace('.', "-")));
    let up = temp.join("up.git");
    git(
        temp,
        &[
            "clone",
            "-q",
            "-b",
            branch,
            &up.to_string_lossy(),
            &at.to_string_lossy(),
        ],
    )
    .unwrap();
    let sha = work(&at, file, text);
    git(&at, &["push", "-q", "origin", branch]).unwrap();
    sha
}

fn sent(
    dir: &Path,
    work: &str,
    up: &Upstream,
    was: &str,
    there: Option<&str>,
    beside: &Path,
) -> ForOnline {
    let tip = online_tip(dir, up).unwrap();
    let sides = Sides {
        repo: dir,
        was,
        base: "main",
        tip: &tip,
        work,
        made: &[],
    };
    for_online(&sides, there, beside, "The title").unwrap()
}

fn commit_of(made: ForOnline) -> String {
    match made {
        ForOnline::Commit(sha) => sha,
        ForOnline::Clash(files) => panic!("a clash in {files:?}"),
    }
}

fn long() -> std::time::Duration {
    std::time::Duration::from_secs(60)
}

#[test]
fn what_goes_online_is_one_commit_on_the_newest_version_there_and_never_what_a_turn_took_out_again()
{
    let (temp, dir, wt, up) = online("send-one");
    let was = head(&dir).unwrap();
    let secret = work(&wt, "notes.txt", "not for others\n");
    std::fs::remove_file(wt.join("notes.txt")).unwrap();
    let seen = work(&wt, "b.txt", "two\n");
    let theirs = others(&temp, "main", "c.txt", "three\n");
    fetch_upstream(&dir, &up, long()).unwrap();
    let before = (head(&dir).unwrap(), head(&wt).unwrap());
    let made = commit_of(sent(&dir, &seen, &up, &was, None, &temp.join("beside")));
    assert_eq!(
        git(&dir, &["rev-parse", &format!("{made}^@")])
            .unwrap()
            .trim(),
        theirs,
        "one commit, on theirs"
    );
    let files = git(&dir, &["ls-tree", "--name-only", &made]).unwrap();
    assert_eq!(
        files.split_whitespace().collect::<Vec<_>>(),
        ["a.txt", "b.txt", "c.txt"]
    );
    let all = git(&dir, &["rev-list", "--objects", &made]).unwrap();
    assert!(
        !all.contains(&secret) && !all.contains("notes.txt"),
        "{all}"
    );
    assert_eq!(
        (head(&dir).unwrap(), head(&wt).unwrap()),
        before,
        "nothing here changed"
    );
    assert!(!temp.join("beside").exists());
}

#[test]
fn more_for_the_same_pull_request_follows_what_is_there_and_nothing_new_is_nothing() {
    let (temp, dir, wt, up) = online("send-more");
    let was = head(&dir).unwrap();
    let one = work(&wt, "b.txt", "two\n");
    let first = commit_of(sent(&dir, &one, &up, &was, None, &temp.join("beside")));
    assert_eq!(
        commit_of(sent(
            &dir,
            &one,
            &up,
            &was,
            Some(&first),
            &temp.join("beside")
        )),
        first
    );
    let two = work(&wt, "b.txt", "two\nmore\n");
    let second = commit_of(sent(
        &dir,
        &two,
        &up,
        &was,
        Some(&first),
        &temp.join("beside"),
    ));
    assert_eq!(
        git(&dir, &["rev-parse", &format!("{second}^@")])
            .unwrap()
            .trim(),
        first
    );
    assert_eq!(
        git(&dir, &["show", &format!("{second}:b.txt")]).unwrap(),
        "two\nmore\n"
    );
    // With newer work online the commit holds that too, and both are what it follows.
    let theirs = others(&temp, "main", "c.txt", "three\n");
    fetch_upstream(&dir, &up, long()).unwrap();
    let third = commit_of(sent(
        &dir,
        &two,
        &up,
        &was,
        Some(&second),
        &temp.join("beside"),
    ));
    let on = git(&dir, &["rev-parse", &format!("{third}^@")]).unwrap();
    assert_eq!(
        on.split_whitespace().collect::<Vec<_>>(),
        [second.as_str(), &theirs]
    );
}

#[test]
fn a_clash_with_newer_work_online_names_the_files_and_leaves_nothing() {
    let (temp, dir, wt, up) = online("send-clash");
    let was = head(&dir).unwrap();
    let seen = work(&wt, "a.txt", "ours\n");
    others(&temp, "main", "a.txt", "theirs\n");
    fetch_upstream(&dir, &up, long()).unwrap();
    let made = sent(&dir, &seen, &up, &was, None, &temp.join("beside"));
    assert_eq!(made, ForOnline::Clash(vec!["a.txt".into()]));
    assert!(!temp.join("beside").exists());
}

#[test]
fn work_that_stands_on_what_is_not_online_names_that_until_it_is_there() {
    let (temp, dir, _, up) = online("send-own");
    std::fs::write(dir.join("own.txt"), "mine\n").unwrap();
    commit_all(&dir, "My own change", "test").unwrap().unwrap();
    assert_eq!(unsent(&dir, "main", &up).unwrap(), ["My own change"]);
    let wt = temp.join("t2");
    let was = worktree_add(&dir, &wt, "task/t2", "main").unwrap();
    let seen = work(&wt, "b.txt", "two\n");
    let on = || stands_on_unsent(&dir, "main", &was, &seen, &up).unwrap();
    assert_eq!(on(), ["My own change"]);
    // Squashed there by somebody, it is online under another commit.
    others(&temp, "main", "own.txt", "mine\n");
    fetch_upstream(&dir, &up, long()).unwrap();
    assert_eq!(on(), Vec::<String>::new());
    assert_eq!(unsent(&dir, "main", &up).unwrap(), Vec::<String>::new());
}

#[test]
fn a_task_that_went_on_keeps_only_its_newer_work_once_the_first_part_is_in() {
    let (temp, dir, wt, up) = online("send-part");
    let was = head(&dir).unwrap();
    let seen = work(&wt, "a.txt", "one\nfirst part\n");
    let first = commit_of(sent(&dir, &seen, &up, &was, None, &temp.join("beside")));
    work(&wt, "a.txt", "one\nfirst part, better\n");
    // Squashed online, beside somebody else's work.
    let theirs = others(&temp, "main", "c.txt", "three\n");
    fetch_upstream(&dir, &up, long()).unwrap();
    let tree = commit_of(sent(&dir, &seen, &up, &was, None, &temp.join("beside")));
    assert_ne!(tree, first);
    let landed = loose_commit(&dir, &tree, &[&theirs], "The title (#7)").unwrap();
    let now = bring_landed_in(&wt, &seen, &landed, "Merge")
        .unwrap()
        .unwrap();
    assert_eq!(now, head(&wt).unwrap());
    let own = diff(&wt, &landed, 10_000).unwrap();
    assert_eq!(own.files.len(), 1, "{:?}", own.files);
    assert!(
        own.patch.contains("-first part\n+first part, better"),
        "{}",
        own.patch
    );
    // Without that, git finds the same place changed on both sides.
    assert!(!has_commit(&wt, &seen, &landed));
}

#[test]
fn what_others_added_is_told_from_the_base_brought_in_with_githubs_button() {
    let (temp, dir, wt, up) = online("send-added");
    let was = head(&dir).unwrap();
    let seen = work(&wt, "b.txt", "two\n");
    let first = commit_of(sent(&dir, &seen, &up, &was, None, &temp.join("beside")));
    git(
        &dir,
        &[
            "push",
            "-q",
            "origin",
            &format!("{first}:refs/heads/task/t1"),
        ],
    )
    .unwrap();
    let theirs = others(&temp, "main", "c.txt", "three\n");
    fetch_upstream(&dir, &up, long()).unwrap();
    let button = loose_commit(&dir, &theirs, &[&first, &theirs], "Merge branch 'main'").unwrap();
    let merged = loose_commit(&dir, &button, &[&theirs, &button], "Merge pull request #7").unwrap();
    assert!(!has_more_than(&dir, &button, &first, &merged).unwrap());
    let added = others(&temp, "task/t1", "d.txt", "four\n");
    let beside = beside_upstream(&up, "task/t1");
    fetch_upstream(&dir, &beside, long()).unwrap();
    assert_eq!(online_tip(&dir, &beside).unwrap(), added);
    let merged = loose_commit(&dir, &added, &[&theirs, &added], "Merge pull request #7").unwrap();
    assert!(has_more_than(&dir, &added, &first, &merged).unwrap());
    // Brought into the task, it is read there with the rest.
    let now = bring_landed_in(&wt, &seen, &added, "Merge")
        .unwrap()
        .unwrap();
    assert!(has_commit(&wt, &now, &added) && wt.join("d.txt").exists());
}
