//! A plain folder whose history Workroom keeps in a repository of its own.

use super::*;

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
    merge(&dir, "main", &work, "Keep the work").unwrap();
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
    let why = merge(&dir, "main", &work, "Keep").unwrap_err();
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
