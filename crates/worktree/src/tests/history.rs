//! A plain folder whose history Workroom keeps in a repository of its own.

use super::*;
use std::collections::BTreeMap;

/// The names in a folder, sorted: what the person sees in it.
fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    n.sort();
    n
}

/// A plain folder with two files, kept by a repository beside it.
fn kept(name: &str) -> (Temp, PathBuf, PathBuf) {
    let t = temp(name);
    let dir = t.join("Family");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("menu.txt"), "monday: soup\n").unwrap();
    std::fs::write(dir.join("forms.txt"), "field trip\n").unwrap();
    std::fs::write(dir.join("~$menu.docx"), "lock").unwrap();
    let g = t.join("data/history/family.git");
    let repo = start_history(&dir, &g, "Workroom starts keeping this folder").unwrap();
    assert_eq!(repo.branch, "main");
    (t, dir, g)
}

#[test]
fn keeping_a_folders_history_writes_nothing_into_the_folder() {
    let (_t, dir, g) = kept("plain");
    assert_eq!(names(&dir), vec!["forms.txt", "menu.txt", "~$menu.docx"]);
    assert!(
        g.join("HEAD").is_file(),
        "the history is in the data folder"
    );
    assert!(is_kept(&dir) && !in_a_repository(&dir));
    let files = git(&dir, &["ls-files"]).unwrap();
    assert_eq!(
        files.lines().collect::<Vec<_>>(),
        vec!["forms.txt", "menu.txt"],
        "office lock files are left out"
    );
    let config = std::fs::read_to_string(g.join("config")).unwrap();
    assert!(
        !config.contains("worktree"),
        "the folder is never named in the repository's settings: {config}"
    );
}

#[test]
fn a_task_starts_from_the_persons_newest_files_and_its_work_comes_back_without_losing_theirs() {
    let (t, dir, _g) = kept("cycle");
    // The person edits a file and never commits.
    std::fs::write(dir.join("menu.txt"), "monday: soup\ntuesday: tacos\n").unwrap();
    assert!(save_folder(&dir, "Your changes, saved before a task")
        .unwrap()
        .is_some());
    assert!(
        save_folder(&dir, "again").unwrap().is_none(),
        "nothing new, nothing saved"
    );
    let wt = t.join("worktrees/t1");
    worktree_add(&dir, &wt, "workroom/t1-plan", "main").unwrap();
    assert_eq!(
        std::fs::read_to_string(wt.join("menu.txt")).unwrap(),
        "monday: soup\ntuesday: tacos\n"
    );
    assert_eq!(
        one_line(&wt, &["rev-parse", "--show-toplevel"]).unwrap(),
        std::fs::canonicalize(&wt).unwrap().to_string_lossy(),
        "the task's copy is its own work tree, never the person's folder"
    );
    // The agent adds a shopping list in its copy; meanwhile the person changes the forms and takes nothing away.
    std::fs::write(wt.join("shopping.txt"), "beans\n").unwrap();
    let work = commit_all(&wt, "the agent's work", "agent")
        .unwrap()
        .unwrap();
    std::fs::write(dir.join("forms.txt"), "field trip: signed\n").unwrap();
    assert!(
        save_folder(&dir, "Your changes, saved before keeping a task's work")
            .unwrap()
            .is_some()
    );
    merge(&dir, "main", "", &work, "Keep the work").unwrap();
    assert_eq!(
        names(&dir),
        vec!["forms.txt", "menu.txt", "shopping.txt", "~$menu.docx"]
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("forms.txt")).unwrap(),
        "field trip: signed\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("shopping.txt")).unwrap(),
        "beans\n"
    );
    assert_eq!(uncommitted(&dir).unwrap(), 0);
}

#[test]
fn a_file_both_changed_is_not_overwritten() {
    let (t, dir, _g) = kept("both");
    let wt = t.join("worktrees/t2");
    worktree_add(&dir, &wt, "workroom/t2", "main").unwrap();
    std::fs::write(wt.join("menu.txt"), "monday: pasta\n").unwrap();
    let work = commit_all(&wt, "agent", "agent").unwrap().unwrap();
    std::fs::write(dir.join("menu.txt"), "monday: curry\n").unwrap();
    save_folder(&dir, "yours").unwrap().unwrap();
    let why = merge(&dir, "main", "", &work, "Keep")
        .unwrap_err()
        .words("the task's branch", "main");
    assert!(why.contains("menu.txt"), "{why}");
    assert_eq!(
        std::fs::read_to_string(dir.join("menu.txt")).unwrap(),
        "monday: curry\n"
    );
    assert_eq!(names(&dir), vec!["forms.txt", "menu.txt", "~$menu.docx"]);
    assert!(in_progress(&dir).is_none(), "the merge was taken back");
}

#[test]
fn a_deleted_file_is_saved_as_deleted() {
    let (_t, dir, _g) = kept("deleted");
    std::fs::remove_file(dir.join("forms.txt")).unwrap();
    save_folder(&dir, "yours").unwrap().unwrap();
    let files = git(&dir, &["ls-files"]).unwrap();
    assert_eq!(files.trim(), "menu.txt");
}

#[test]
fn a_folder_in_a_repository_is_not_kept_a_second_way() {
    let (temp, dir, _wt) = repo("in-repo");
    let sub = dir.join("notes");
    std::fs::create_dir(&sub).unwrap();
    let g = temp.join("data/x.git");
    assert!(start_history(&dir, &g, "x")
        .unwrap_err()
        .contains("git repository already"));
    assert!(start_history(&sub, &g, "x").is_err());
    assert!(!g.exists() && !is_kept(&sub) && !is_kept(&dir));
}

#[test]
fn only_a_kept_folder_is_saved() {
    let t = temp("not-kept");
    let dir = t.join("plain");
    std::fs::create_dir(&dir).unwrap();
    assert!(save_folder(&dir, "x").is_err());
    let (_t, kept_dir, _g) = kept("forget");
    forget_history(&kept_dir);
    assert!(!is_kept(&kept_dir) && inspect(&kept_dir).is_err());
}

/// A kept folder where the person and a task's agent both changed `menu.txt` (and the agent also added a file): the
/// folder, the task's work commit, and the temp holding them.
fn both_changed(name: &str) -> (Temp, PathBuf, String) {
    let (t, dir, _g) = kept(name);
    let wt = t.join("worktrees/t1");
    worktree_add(&dir, &wt, "workroom/t1-menu", "main").unwrap();
    std::fs::write(wt.join("menu.txt"), "monday: pasta\n").unwrap();
    std::fs::write(wt.join("shopping.txt"), "beans\n").unwrap();
    let work = commit_all(&wt, "the agent's work", "agent")
        .unwrap()
        .unwrap();
    std::fs::write(dir.join("menu.txt"), "monday: salad\n").unwrap();
    save_folder(&dir, "yours").unwrap().unwrap();
    (t, dir, work)
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap()
}

#[test]
fn keeping_work_both_changed_names_the_files_and_changes_nothing_until_chosen() {
    let (_t, dir, work) = both_changed("unchosen");
    let before = one_line(&dir, &["rev-parse", "HEAD"]).unwrap();
    let got = keep_work(&dir, "main", &work, "keep", &BTreeMap::new());
    let Err(KeepRefused::BothChanged(files)) = got else {
        panic!("{got:?}");
    };
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file, "menu.txt");
    let theirs = files[0].side(Side::Incoming).unwrap();
    assert_eq!(
        super::super::read(&dir, theirs, 100).unwrap().0,
        b"monday: pasta\n"
    );
    assert_eq!(read(&dir, "menu.txt"), "monday: salad\n");
    assert!(!dir.join("shopping.txt").exists() && in_progress(&dir).is_none());
    assert_eq!(one_line(&dir, &["rev-parse", "HEAD"]).unwrap(), before);
}

#[test]
fn keeping_work_settles_each_file_as_the_person_chose() {
    for (word, menu, copy) in [
        ("mine", "monday: salad\n", None),
        ("agent", "monday: pasta\n", None),
        ("both", "monday: salad\n", Some("monday: pasta\n")),
    ] {
        let (_t, dir, work) = both_changed(&format!("chose-{word}"));
        let choice = Choice::parse(word, "agent's version").unwrap();
        let choices = BTreeMap::from([("menu.txt".to_string(), choice.clone())]);
        keep_work(&dir, "main", &work, "keep", &choices).unwrap();
        assert_eq!(read(&dir, "menu.txt"), menu, "{choice:?}");
        assert_eq!(
            read(&dir, "shopping.txt"),
            "beans\n",
            "the rest of the work comes in"
        );
        assert_eq!(
            dir.join("menu (agent's version).txt").exists(),
            copy.is_some(),
            "{choice:?}"
        );
        if let Some(copy) = copy {
            assert_eq!(read(&dir, "menu (agent's version).txt"), copy);
        }
        assert!(
            save_folder(&dir, "after").unwrap().is_none(),
            "all of it is in the history"
        );
    }
}

#[test]
fn a_keep_is_undone_and_what_the_person_changed_after_it_stays() {
    let (_t, dir, work) = both_changed("undo");
    let both = Choice::Both("agent's version".into());
    let choices = BTreeMap::from([("menu.txt".to_string(), both)]);
    let keep = keep_work(&dir, "main", &work, "keep", &choices).unwrap();
    std::fs::write(dir.join("forms.txt"), "field trip: signed\n").unwrap();
    save_folder(&dir, "later").unwrap().unwrap();
    undo_keep(&dir, &keep, "undo").unwrap();
    assert_eq!(read(&dir, "menu.txt"), "monday: salad\n");
    assert!(!dir.join("shopping.txt").exists() && !dir.join("menu (agent's version).txt").exists());
    assert_eq!(
        read(&dir, "forms.txt"),
        "field trip: signed\n",
        "a later change of theirs stays"
    );
    assert!(undo_keep(&dir, "0".repeat(40).as_str(), "x").is_err());
}

#[test]
fn a_keep_is_not_undone_over_a_later_change_to_the_agents_work() {
    let (_t, dir, work) = both_changed("undo-refused");
    let keep = keep_work(
        &dir,
        "main",
        &work,
        "keep",
        &BTreeMap::from([("menu.txt".to_string(), Choice::Agents)]),
    )
    .unwrap();
    std::fs::write(dir.join("shopping.txt"), "beans\nrice\n").unwrap();
    save_folder(&dir, "later").unwrap().unwrap();
    let e = undo_keep(&dir, &keep, "undo").unwrap_err();
    assert!(e.contains("shopping.txt"), "{e}");
    assert_eq!(read(&dir, "shopping.txt"), "beans\nrice\n");
    assert!(in_progress(&dir).is_none());
}

#[test]
fn the_agents_copy_beside_a_file_takes_a_free_name() {
    let t = temp("beside");
    std::fs::write(t.join("menu (agent's version).txt"), "x").unwrap();
    let of = |file: &str| beside(&t, file, "agent's version");
    assert_eq!(of("menu.txt"), "menu (agent's version 2).txt");
    assert_eq!(of("a/.env"), "a/.env (agent's version)");
    assert_eq!(of("notes"), "notes (agent's version)");
    let long = of(&format!("{}.docx", "\u{e9}".repeat(120)));
    assert!(
        long.len() <= 250 && long.ends_with(" (agent's version).docx"),
        "{long}"
    );
}

/// An empty folder where files were at the last save may be the place of a disk that is away. One that never had any is
/// empty, and where it is not known that it is still the same folder, whoever emptied theirs goes on with any file in it.
#[test]
fn an_empty_folder_that_had_files_is_not_saved_as_the_persons_deleting() {
    let t = temp("disk-away");
    let dir = t.join("Share");
    std::fs::create_dir(&dir).unwrap();
    start_history(&dir, &t.join("history/share.git"), "first").unwrap();
    assert_eq!(save_folder(&dir, "nothing yet"), Ok(None));
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    let last = save_folder(&dir, "a file").unwrap().unwrap();
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("new.txt"), "work\n").unwrap();
    let work = commit_all(&wt, "work", "agent").unwrap().unwrap();
    std::fs::rename(&dir, t.join("disk")).unwrap();
    std::fs::create_dir(&dir).unwrap();
    // Folders with nothing in them are no files of the person's.
    std::fs::create_dir(dir.join("left")).unwrap();
    let why = save_folder(&dir, "gone").unwrap_err();
    assert!(why.contains("Share is empty now, and had files"), "{why}");
    let why = takes_a_keep(&dir, "main", &work, "finish again").unwrap_err();
    assert!(
        why.ends_with("put any file into it first, then finish again"),
        "{why}"
    );
    let kept = keep_work(&dir, "main", &work, "keep", &Default::default());
    assert!(matches!(kept, Err(KeepRefused::Other(w)) if w.contains("is empty now")));
    assert!(!dir.join("new.txt").exists());
    assert_eq!(head(&dir).unwrap(), last);
    std::fs::write(dir.join("b.txt"), "a new beginning\n").unwrap();
    assert!(save_folder(&dir, "emptied").unwrap().is_some());
    keep_work(&dir, "main", &work, "keep", &Default::default()).unwrap();
    assert!(dir.join("new.txt").exists() && !dir.join("a.txt").exists());
    forget_history(&dir);
}

/// Who deletes the only file of their folder has an empty folder, which is still the same one: that is saved, and work goes
/// into it, without a question about a disk.
#[test]
fn a_folder_whose_files_the_person_deleted_is_saved_empty() {
    let t = temp("emptied");
    let dir = t.join("Notes");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    let repo = t.join("history/notes.git");
    start_history(&dir, &repo, "first").unwrap();
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("new.txt"), "work\n").unwrap();
    let work = commit_all(&wt, "work", "agent").unwrap().unwrap();
    std::fs::remove_file(dir.join("a.txt")).unwrap();
    takes_a_keep(&dir, "main", &work, "finish again").unwrap();
    assert!(save_folder(&dir, "emptied").unwrap().is_some());
    keep_work(&dir, "main", &work, "keep", &Default::default()).unwrap();
    assert!(dir.join("new.txt").exists() && !dir.join("a.txt").exists());
    // A history of before this was written down asks.
    std::fs::remove_file(dir.join("new.txt")).unwrap();
    std::fs::remove_file(repo.join("workroom-folder")).unwrap();
    let why = save_folder(&dir, "emptied again").unwrap_err();
    assert!(why.contains("is empty now"), "{why}");
    forget_history(&dir);
}
