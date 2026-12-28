//! A folder set aside is cut off its project, whatever is there already. What a person meets, and the histories of
//! submodules, are in flow_cut_off.py.

use super::*;
use std::fs;

/// A task's folder set aside, still with its link, and the new copy of the task, which has the entry the link names.
fn aside_and_again(name: &str) -> (Temp, PathBuf, PathBuf, PathBuf) {
    let (temp, dir, wt) = repo(name);
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let aside = temp.join("t1-5");
    worktree_set_aside(&dir, &wt, &aside).unwrap();
    worktree_readd(&dir, &wt, "task/t1", "main").unwrap();
    (temp, dir, wt, aside)
}

fn read(folder: &Path, name: &str) -> String {
    fs::read_to_string(folder.join(name)).unwrap()
}

#[test]
fn a_folder_that_is_cut_off_stays_so_and_nothing_beside_it_is_overwritten() {
    let (temp, dir, wt, aside) = aside_and_again("cut-off");
    let new = temp.join(".new");
    let link = read(&aside, ".git");
    // So there is something to cut: git there works on the new copy.
    std::fs::write(aside.join("b.txt"), "b\n").unwrap();
    git(&aside, &["add", "b.txt"]).unwrap();
    assert!(git(&wt, &["ls-files"]).unwrap().contains("b.txt"));
    git(&wt, &["reset", "-q"]).unwrap();

    fs::write(aside.join(LINK_WAS), "somebody's own\n").unwrap();
    for _ in 0..2 {
        cut_off(&aside, &new).unwrap();
        assert!(is_cut_off(&aside) && !new.exists());
        assert_eq!(read(&aside, LINK_WAS), "somebody's own\n");
        assert_eq!(read(&aside, ".git-was-2"), link);
        assert!(!aside.join(".git-was-3").exists());
    }
    // By git's code and by what is there after it: its words differ from one version to the next.
    let look = || {
        let of_new = ["for-each-ref", "ls-files"].map(|a| git(&wt, &[a]).unwrap());
        (of_new, read(&aside, "b.txt"), is_cut_off(&aside))
    };
    let was = look();
    for args in [&["status"][..], &["add", "-A"], &["init"]] {
        let (code, _, said) = run(&aside, args).unwrap();
        assert_eq!(code, 128, "git {args:?}: {said}");
        assert_eq!(look(), was, "git {args:?}");
    }
    // Typed in the project, by git's own way to join a folder that was moved.
    let _ = run(&dir, &["worktree", "repair", &aside.to_string_lossy()]);
    assert!(is_cut_off(&aside));
    assert_eq!(uncommitted_work(&wt).unwrap(), 0);
}

#[test]
fn a_cut_that_was_stopped_is_gone_on_with_and_one_with_no_link_gets_the_same_file() {
    let (temp, _dir, _wt, aside) = aside_and_again("cut-off-stopped");
    let new = temp.join(".new");
    let link = read(&aside, ".git");
    // Stopped before the new file was in its place.
    fs::hard_link(aside.join(".git"), aside.join(LINK_WAS)).unwrap();
    fs::write(&new, "half").unwrap();
    cut_off(&aside, &new).unwrap();
    assert!(is_cut_off(&aside) && read(&aside, LINK_WAS) == link);
    assert!(!aside.join(".git-was-2").exists());

    let bare = temp.join("bare");
    fs::create_dir(&bare).unwrap();
    cut_off(&bare, &new).unwrap();
    assert!(is_cut_off(&bare) && !bare.join(LINK_WAS).exists());

    // A repository of its own is no link to the project.
    let own = temp.join("own");
    git(&temp, &["init", "-q", "own"]).unwrap();
    cut_off(&own, &new).unwrap();
    assert!(own.join(".git/HEAD").is_file() && !is_cut_off(&own));
}
