//! Reading what changed, the diff, and a path put back.

use super::*;

#[test]
fn a_files_bytes_are_read_from_a_commit_and_only_a_plain_file_s() {
    let (_temp, dir, _wt) = repo("blobat");
    std::fs::create_dir(dir.join("pics")).unwrap();
    std::fs::write(
        dir.join("pics/dot.png"),
        [0x89u8, b'P', b'N', b'G', 0, 1, 2],
    )
    .unwrap();
    let head = commit_all(&dir, "pic", "test").unwrap().unwrap();
    assert_eq!(
        blob_at(&dir, &head, "pics/dot.png", 100),
        Some((vec![0x89, b'P', b'N', b'G', 0, 1, 2], false))
    );
    assert_eq!(
        blob_at(&dir, &head, "pics/dot.png", 3),
        Some((vec![0x89, b'P', b'N'], true))
    );
    assert_eq!(
        blob_at(&dir, &head, "pics", 100),
        None,
        "a folder is no file"
    );
    assert_eq!(blob_at(&dir, &head, "gone.txt", 100), None);
    assert_eq!(blob_at(&dir, &head, "../a.txt", 100), None);
    assert_eq!(
        blob_at(&dir, &head, "a.txt", 100),
        Some((b"one\n".to_vec(), false))
    );
}

#[test]
fn a_folder_is_a_tree_only_when_every_byte_and_every_name_is() {
    let (_temp, dir, _wt) = repo("folderis");
    let at = dir.join("look");
    std::fs::create_dir_all(at.join("deep")).unwrap();
    std::fs::write(at.join("a.py"), "a\n").unwrap();
    std::fs::write(at.join("deep/b.py"), "b\n").unwrap();
    let head = commit_all(&dir, "look", "test").unwrap().unwrap();
    let tree = version_at(&dir, &head, "look").unwrap().object;
    let against = || folder_against(&dir, &tree, &at).unwrap();
    let is = || against() == Against::Same;
    assert!(is());
    // What Python leaves behind is no change.
    std::fs::create_dir(at.join("__pycache__")).unwrap();
    std::fs::write(at.join("__pycache__/a.pyc"), "x").unwrap();
    assert!(is());
    std::fs::write(at.join("deep/b.py"), "B\n").unwrap();
    assert!(!is(), "a changed file");
    // The line ends git writes where .gitattributes asks for them are no change; any other CR is one.
    std::fs::write(at.join("deep/b.py"), "b\r\n").unwrap();
    assert!(is(), "other line ends");
    for other in ["b\r\r\n", "b\n\r", "\rb\n", "b\r", "B\r\n", "b\r\n\r\n"] {
        std::fs::write(at.join("deep/b.py"), other).unwrap();
        assert_eq!(against(), Against::Other, "{other:?}");
    }
    std::fs::write(at.join("deep/b.py"), "b\n").unwrap();
    std::fs::write(at.join("csv.py"), "").unwrap();
    // One more file, which another would import, is no longer the same; it is named.
    assert_eq!(against(), Against::More("csv.py".into()));
    std::fs::write(at.join("a.py"), "A\n").unwrap();
    assert_eq!(against(), Against::Other, "one more and one changed");
    std::fs::write(at.join("a.py"), "a\n").unwrap();
    std::fs::remove_file(at.join("csv.py")).unwrap();
    std::fs::rename(at.join("a.py"), dir.join("a.py")).unwrap();
    assert!(!is(), "a missing file");
    std::os::unix::fs::symlink(dir.join("a.py"), at.join("a.py")).unwrap();
    assert!(!is(), "a link to the same words");
    for no_tree in ["", "main", &"0".repeat(39)] {
        assert_eq!(folder_against(&dir, no_tree, &at).unwrap(), Against::Other);
    }
    let gone = folder_against(&dir, &tree, &dir.join("gone")).unwrap();
    assert_eq!(gone, Against::Other);
}

#[test]
fn a_long_diff_is_cut_on_a_line_and_an_error_names_the_git_word() {
    let (_temp, dir, wt) = repo("capped");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let big: String = (0..20_000).map(|i| format!("line {i}\n")).collect();
    std::fs::write(wt.join("big.txt"), big).unwrap();
    commit_all(&wt, "big", "agent").unwrap().unwrap();
    let d = diff(&wt, &base, 5_000).unwrap();
    assert!(d.cut && d.patch.len() <= 5_000 && d.patch.ends_with('\n'));
    assert_eq!(d.files.len(), 1);
    let why = git(&dir, &["-c", "user.name=x", "merge", "no-such-branch"]).unwrap_err();
    assert!(why.starts_with("git merge failed"), "{why}");
    assert!(branch_exists(&dir, "task/t1") && !branch_exists(&dir, "task/t2"));
}

#[test]
fn a_path_is_put_back_by_its_name_and_not_as_a_pattern() {
    let (_temp, dir, _) = repo("restore");
    // To git, the second name is a pattern that means the file a.txt, unless it is told to take names as they are.
    for name in ["b.txt", ":(top)a.txt"] {
        std::fs::write(dir.join(name), "from the agent\n").unwrap();
    }
    std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
    restore_path(&dir, ":(top)a.txt").unwrap();
    let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
    assert_eq!(text, "changed\n", "another file was put back");
    assert!(!dir.join(":(top)a.txt").exists(), "the new file was kept");
    restore_path(&dir, "a.txt").unwrap();
    let text = std::fs::read_to_string(dir.join("a.txt")).unwrap();
    assert_eq!(text, "one\n");
    assert!(dir.join("b.txt").exists());
}

#[test]
fn a_path_that_leaves_the_worktree_is_not_removed() {
    let (temp, dir, _) = repo("leave");
    let outside = temp.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("mine.txt"), "mine\n").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();
    let full = outside.join("mine.txt");
    let up = format!(
        "../{}/mine.txt",
        outside.file_name().unwrap().to_string_lossy()
    );
    for path in ["link/mine.txt", &up, full.to_str().unwrap(), ""] {
        assert!(restore_path(&dir, path).is_err(), "{path:?} was taken");
    }
    assert!(full.exists());
}

#[test]
fn names_git_would_quote_come_as_they_are() {
    let (_temp, dir, wt) = repo("names");
    let odd = "caf\u{e9} \"one\"\ttwo.txt";
    std::fs::write(dir.join(odd), "first\n").unwrap();
    commit_all(&dir, "odd", "person").unwrap().unwrap();
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join(odd), "task\n").unwrap();
    std::fs::rename(wt.join("a.txt"), wt.join("moved.txt")).unwrap();
    commit_all(&wt, "task", "agent").unwrap().unwrap();
    let mut files = diff(&wt, &base, 1 << 20).unwrap().files;
    files.sort();
    let want = [("A", "moved.txt"), ("D", "a.txt"), ("M", odd)];
    assert_eq!(files, want.map(|(s, f)| (s.to_string(), f.to_string())));
    std::fs::write(dir.join(odd), "main\n").unwrap();
    commit_all(&dir, "main", "person").unwrap().unwrap();
    assert_eq!(
        merge_base_in(&wt, "", "main", "Update").unwrap(),
        Updated::Conflicts(vec![odd.to_string()])
    );
}

#[test]
fn new_content_is_listed_and_what_a_merge_brought_is_not() {
    let (_temp, dir, wt) = repo("changed");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    assert!(changed(&wt).unwrap().is_empty());
    std::fs::write(wt.join("a.txt"), "task\n").unwrap();
    commit_all(&wt, "task", "agent").unwrap().unwrap();
    for (name, text) in [("a.txt", "main\n"), ("main.txt", "from main\n")] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    commit_all(&dir, "main", "person").unwrap().unwrap();
    assert!(matches!(
        merge_base_in(&wt, "", "main", "Update").unwrap(),
        Updated::Conflicts(_)
    ));
    std::fs::write(wt.join("a.txt"), "both\n").unwrap();
    std::fs::write(wt.join("caf\u{e9}.txt"), "new\n").unwrap();
    assert_eq!(changed(&wt).unwrap(), ["a.txt", "caf\u{e9}.txt"]);
}

#[test]
fn a_file_is_read_as_it_was_in_a_commit() {
    let (_temp, dir, _) = repo("at");
    std::os::unix::fs::symlink("a.txt", dir.join("link")).unwrap();
    let first = commit_all(&dir, "link", "person").unwrap().unwrap();
    std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    commit_all(&dir, "two", "person").unwrap().unwrap();
    assert_eq!(file_at(&dir, &first, "a.txt", 100).unwrap(), "one\n");
    assert_eq!(file_at(&dir, &first, "link", 100), None);
    assert_eq!(file_at(&dir, &first, "gone", 100), None);
}

#[test]
fn reading_what_changed_takes_no_lock_a_commit_at_the_same_time_needs() {
    // `git status` refreshes the index when it finds a file touched since, and takes the index's lock to write it: a
    // commit at that moment (a turn's end, while the page reads the task's changes) fails with "index.lock: File
    // exists". Reads are made with GIT_OPTIONAL_LOCKS=0, so they leave the index alone and take no lock.
    let (_temp, dir, _wt) = repo("nolock");
    let index = dir.join(".git/index");
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    let before = std::fs::read(&index).unwrap();
    let when = std::fs::metadata(&index).unwrap().modified().unwrap();
    assert_eq!(uncommitted_work(&dir).unwrap(), 0);
    assert!(diff(&dir, "HEAD", 1000).is_ok());
    assert_eq!(
        std::fs::read(&index).unwrap(),
        before,
        "the index was written"
    );
    assert_eq!(std::fs::metadata(&index).unwrap().modified().unwrap(), when);
}

#[test]
fn the_files_two_commits_do_not_have_alike_say_what_is_gone_and_what_is_a_link() {
    let (_temp, dir, _wt) = repo("between");
    std::fs::write(dir.join("old name.txt"), "a text to move\n").unwrap();
    std::fs::write(dir.join("turned"), "a file\n").unwrap();
    let from = commit_all(&dir, "first", "test").unwrap().unwrap();
    std::fs::create_dir(dir.join("deep")).unwrap();
    std::fs::rename(dir.join("old name.txt"), dir.join("deep/new name.txt")).unwrap();
    std::fs::write(dir.join("a.txt"), "two\n").unwrap();
    std::fs::remove_file(dir.join("turned")).unwrap();
    std::os::unix::fs::symlink("a.txt", dir.join("turned")).unwrap();
    let to = commit_all(&dir, "second", "test").unwrap().unwrap();
    let said = |a: &str, b: &str| -> Vec<(String, bool, bool)> {
        let all = files_between(&dir, a, b).unwrap();
        all.into_iter().map(|c| (c.path, c.gone, c.link)).collect()
    };
    let of = |path: &str, gone, link| (path.to_string(), gone, link);
    assert_eq!(
        said(&from, &to),
        [
            of("a.txt", false, false),
            of("deep/new name.txt", false, false),
            of("old name.txt", true, false),
            of("turned", false, true)
        ]
    );
    assert!(said(&to, &from).contains(&of("deep/new name.txt", true, false)));
    assert!(said(&to, &to).is_empty());
    assert!(files_between(&dir, &"0".repeat(from.len()), &to).is_err());
}
