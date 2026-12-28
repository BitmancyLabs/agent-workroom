use super::*;

mod aside;
mod before_update;
mod changes;
mod clash;
mod clone;
mod commit;
mod cut;
mod cut_off;
mod held_nowhere;
mod history;
mod in_name;
mod joins_online;
mod left_out;
mod made;
mod made_again;
mod merge;
mod never_saved;
mod online;
mod remote;
mod send;
mod sharing;
mod since;
mod tracking;
mod view;
mod worktrees;

use std::path::PathBuf;

use testdir::TestDir as Temp;

fn temp(name: &str) -> Temp {
    Temp::new("workroom-worktree", name)
}

/// A repository with one commit, and the place for a task's worktree beside it.
fn repo(name: &str) -> (Temp, PathBuf, PathBuf) {
    let temp = temp(name);
    let dir = temp.join("project");
    std::fs::create_dir(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]).unwrap();
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "first", "test").unwrap().unwrap();
    let wt = temp.join("t1");
    (temp, dir, wt)
}

/// Ignored files are in no commit: one a person copied in (`.env`) is named, build output and the folders the
/// check carries in are not.
#[test]
fn ignored_work_names_what_no_commit_holds_but_build_output_and_carried_folders() {
    let (_temp, dir, wt) = repo("ignored");
    std::fs::write(dir.join(".gitignore"), ".env\nvendor/\n*.log\n").unwrap();
    commit_all(&dir, "ignore", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    assert_eq!(ignored_work(&wt, &[]).unwrap(), Vec::<String>::new());
    for f in [
        "__pycache__/a.pyc",
        "web/node_modules/p/i.js",
        "vendor/lib/a.rb",
        "logs/run.log",
    ] {
        let path = wt.join(f);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }
    assert_eq!(
        ignored_work(&wt, &["vendor".to_string()]).unwrap(),
        vec!["logs/run.log".to_string()]
    );
    std::fs::write(wt.join(".env"), "KEY=1").unwrap();
    assert_eq!(
        ignored_work(&wt, &["vendor".to_string()]).unwrap(),
        vec![".env".to_string(), "logs/run.log".to_string()]
    );
    assert_eq!(
        ignored_work(&wt, &[]).unwrap(),
        vec![
            ".env".to_string(),
            "logs/run.log".to_string(),
            "vendor/".to_string()
        ]
    );
}

/// A folder the ignore rules leave out that has no file in it, however deep its empty folders go, is nobody's work. One
/// with a file far down, a link, or a folder that cannot be read is named.
#[test]
fn ignored_work_passes_over_folders_with_no_file_in_them() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    let (_temp, dir, wt) = repo("ignored-empty");
    std::fs::write(dir.join(".gitignore"), "cache/\nnotes/\nlinks/\nshut/\n").unwrap();
    commit_all(&dir, "ignore", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::create_dir_all(wt.join("app/cache")).unwrap();
    std::fs::create_dir_all(wt.join("notes/a/b")).unwrap();
    std::fs::create_dir_all(wt.join("notes/c")).unwrap();
    assert_eq!(ignored_work(&wt, &[]).unwrap(), Vec::<String>::new());

    std::fs::write(wt.join("notes/a/b/mine.txt"), "").unwrap();
    assert_eq!(ignored_work(&wt, &[]).unwrap(), ["notes/"]);
    std::fs::remove_file(wt.join("notes/a/b/mine.txt")).unwrap();

    std::fs::create_dir(wt.join("links")).unwrap();
    std::os::unix::fs::symlink(wt.join("notes"), wt.join("links/to")).unwrap();
    assert_eq!(ignored_work(&wt, &[]).unwrap(), ["links/"]);
    std::fs::remove_dir_all(wt.join("links")).unwrap();

    let shut = wt.join("shut/inner");
    std::fs::create_dir_all(&shut).unwrap();
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads it all the same.
    let readable = std::fs::read_dir(&shut).is_ok();
    let named = ignored_work(&wt, &[]).unwrap();
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
    let expected: &[&str] = if readable { &[] } else { &["shut/"] };
    assert_eq!(named, expected);

    // Two folders whose names read the same once what is not UTF-8 is replaced: the empty one does not speak for both.
    let odd = wt.join(std::ffi::OsStr::from_bytes(b"odd\xff/cache"));
    std::fs::create_dir_all(&odd).unwrap();
    std::fs::write(odd.join("mine.txt"), "x").unwrap();
    std::fs::create_dir_all(wt.join("odd\u{fffd}/cache")).unwrap();
    let both = ["odd\u{fffd}/cache/", "odd\u{fffd}/cache/"];
    assert_eq!(ignored_work(&wt, &[]).unwrap(), both);
    std::fs::remove_dir_all(odd.parent().unwrap()).unwrap();
    std::fs::remove_dir_all(wt.join("odd\u{fffd}")).unwrap();

    // More empty folders than are looked at: it may hold something further on.
    for i in 0..MOST_LOOKED_AT {
        std::fs::create_dir(wt.join(format!("app/cache/{i}"))).unwrap();
    }
    assert_eq!(ignored_work(&wt, &[]).unwrap(), Vec::<String>::new());
    std::fs::create_dir(wt.join("app/cache/more")).unwrap();
    assert_eq!(ignored_work(&wt, &[]).unwrap(), ["app/cache/"]);
}

#[test]
fn a_hook_in_the_repository_does_not_run() {
    let (_temp, dir, _) = repo("hook");
    let marker = dir.join("hook-ran");
    // not pre-commit, which the commit skips anyway
    let hook = dir.join(".git/hooks/post-commit");
    std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", marker.display())).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("c.txt"), "three\n").unwrap();
    commit_all(&dir, "with a hook present", "agent")
        .unwrap()
        .unwrap();
    assert!(!marker.exists(), "the post-commit hook ran");
}

#[test]
fn a_folder_that_is_no_repository_is_refused() {
    let temp = temp("none");
    assert!(inspect(temp.path())
        .unwrap_err()
        .contains("not a git repository"));
}

#[test]
fn what_a_first_project_check_reads_uncommitted_size_and_ignores() {
    let (_temp, dir, _wt) = repo("first");
    assert_eq!(committed_size(&dir).unwrap(), (1, 4));
    assert_eq!(uncommitted(&dir).unwrap(), 0);
    std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
    std::fs::write(dir.join("new.txt"), "x").unwrap();
    assert_eq!(uncommitted(&dir).unwrap(), 2);
    // What is not committed is not counted in the size: the copy starts from the commit.
    assert_eq!(committed_size(&dir).unwrap(), (1, 4));
    assert!(!ignores(&dir, "__pycache__/m.pyc"));
    std::fs::write(dir.join(".gitignore"), "__pycache__/\n").unwrap();
    assert!(ignores(&dir, "__pycache__/m.pyc"));
    assert!(ignores(&dir, "pkg/__pycache__/m.pyc"));
    assert!(!ignores(&dir, "target/debug/x"));
}
