//! Where a task's work clashes with the newest version of its project, told before the two are brought together
//! (`before_update.rs`), and that an update finds the same.

use super::*;

fn write(dir: &Path, name: &str, text: impl AsRef<[u8]>) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn save(dir: &Path, message: &str) -> String {
    commit_all(dir, message, "test").unwrap().unwrap()
}

/// Ten lines of the file `name`, with the one at `at` as `said`.
fn lines(name: &str, at: usize, said: &str) -> String {
    (0..10)
        .map(|n| match n == at {
            true => format!("{said}\n"),
            false => format!("{name}, line {n}\n"),
        })
        .collect()
}

/// A project, its task's worktree, and the commit the task started from.
struct Two {
    _temp: Temp,
    dir: PathBuf,
    wt: PathBuf,
    was: String,
}

impl Two {
    /// A project with these files, each the ten plain lines.
    fn new(name: &str, files: &[&str]) -> Two {
        let (temp, dir, wt) = repo(name);
        for f in files {
            write(&dir, f, lines(f, 99, ""));
        }
        let was = save(&dir, "the start");
        worktree_add(&dir, &wt, "task/t1", "main").unwrap();
        Two {
            _temp: temp,
            dir,
            wt,
            was,
        }
    }

    fn beside(&self, made: &[String], folder: Option<&Path>) -> Beside {
        let sides = Sides {
            repo: &self.dir,
            was: &self.was,
            base: "main",
            tip: &head_of(&self.dir, "main").unwrap(),
            work: &head(&self.wt).unwrap(),
            made,
        };
        sides.beside(folder).unwrap()
    }

    fn clashing(&self) -> Vec<String> {
        let found = self.beside(&[], None);
        assert_eq!(found.clashes.not_looked, Vec::<String>::new());
        found.clashes.files
    }

    /// What an update really meets.
    fn update(&self) -> Vec<String> {
        match merge_base_in(&self.wt, &self.was, "main", "Update").unwrap() {
            Updated::Conflicts(mut files) => {
                files.sort();
                files
            }
            _ => Vec::new(),
        }
    }
}

#[test]
fn what_is_told_before_an_update_is_what_the_update_meets() {
    let t = Two::new(
        "before-update",
        &[
            "apart.txt",
            "same.txt",
            "clash.txt",
            "mine.txt",
            "theirs.txt",
            "gone.txt",
            "both-gone.txt",
            "gone-there.txt",
            "moved.txt",
            "moved-clash.txt",
            "log.md",
            "stands.txt",
            "runs.txt",
        ],
    );
    write(
        &t.dir,
        ".gitattributes",
        "log.md merge=union\nstands.txt -merge\n",
    );
    write(&t.dir, "plan.docx", b"PK\0one");
    let was = save(&t.dir, "attributes");
    git(&t.wt, &["reset", "-q", "--hard", &was]).unwrap();
    let t = Two { was, ..t };
    assert_eq!(t.beside(&[], None), Beside::default(), "nothing is newer");

    for (dir, at, said) in [(&t.wt, 1, "mine"), (&t.dir, 8, "theirs")] {
        write(dir, "apart.txt", lines("apart.txt", at, said));
        write(dir, "same.txt", lines("same.txt", 5, "both"));
        write(dir, "clash.txt", lines("clash.txt", 5, said));
        write(dir, &format!("{said}.txt"), lines("", 5, said));
        write(dir, "log.md", lines("log.md", 0, said));
        write(dir, "stands.txt", lines("stands.txt", at, said));
        write(dir, "plan.docx", [b"PK\0", said.as_bytes()].concat());
        write(dir, "new.txt", said);
        std::fs::remove_file(dir.join("both-gone.txt")).unwrap();
    }
    std::fs::remove_file(t.wt.join("gone.txt")).unwrap();
    write(&t.dir, "gone.txt", lines("gone.txt", 5, "theirs"));
    std::fs::remove_file(t.dir.join("gone-there.txt")).unwrap();
    write(&t.wt, "gone-there.txt", lines("gone-there.txt", 5, "mine"));
    // Renamed on one side, changed on the other: a merge follows it.
    std::fs::rename(t.wt.join("moved.txt"), t.wt.join("to.txt")).unwrap();
    write(&t.dir, "moved.txt", lines("moved.txt", 5, "theirs"));
    std::fs::remove_file(t.dir.join("moved-clash.txt")).unwrap();
    write(
        &t.dir,
        "elsewhere.txt",
        lines("moved-clash.txt", 5, "theirs"),
    );
    write(
        &t.wt,
        "moved-clash.txt",
        lines("moved-clash.txt", 5, "mine"),
    );
    // Made one that can be run, and changed.
    use std::os::unix::fs::PermissionsExt;
    let runs = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(t.wt.join("runs.txt"), runs).unwrap();
    write(&t.dir, "runs.txt", lines("runs.txt", 5, "theirs"));

    let before = head(&t.wt).unwrap();
    save(&t.dir, "the project's");
    assert_eq!(
        t.clashing(),
        Vec::<String>::new(),
        "the task did nothing yet"
    );
    save(&t.wt, "the task's");
    assert_ne!(before, head(&t.wt).unwrap());

    let told = t.clashing();
    assert_eq!(
        told,
        [
            "clash.txt",
            "gone-there.txt",
            "gone.txt",
            "moved-clash.txt",
            "new.txt",
            "plan.docx",
            "stands.txt"
        ]
    );
    let changed = |dir: &Path| git(dir, &["status", "--porcelain"]).unwrap();
    assert_eq!(
        (changed(&t.dir), changed(&t.wt)),
        Default::default(),
        "nothing was touched"
    );
    // git names a file that clashes and was renamed by its new name.
    let met: Vec<String> = t
        .update()
        .into_iter()
        .map(|f| f.replace("elsewhere.txt", "moved-clash.txt"))
        .collect();
    assert_eq!(
        met.iter().collect::<std::collections::BTreeSet<_>>(),
        told.iter().collect()
    );
}

#[test]
fn a_file_a_command_writes_does_not_count() {
    let t = Two::new("before-update-made", &["out/page.js", "a.txt"]);
    for (dir, said) in [(&t.wt, "mine"), (&t.dir, "theirs")] {
        write(dir, "out/page.js", said);
        save(dir, said);
    }
    assert_eq!(t.clashing(), ["out/page.js"]);
    let found = t.beside(&["out".into()], None);
    assert_eq!(found.clashes, Clashes::default());
    assert!(found.newer);
}

#[test]
fn after_an_update_only_what_came_since_counts() {
    let t = Two::new("before-update-after", &["a.txt"]);
    write(&t.wt, "a.txt", lines("a.txt", 1, "mine"));
    save(&t.wt, "the task's");
    write(&t.dir, "a.txt", lines("a.txt", 8, "theirs"));
    save(&t.dir, "the project's");
    assert!(t.beside(&[], None).newer);
    assert_eq!(t.update(), Vec::<String>::new());
    assert_eq!(t.beside(&[], None), Beside::default());
    write(&t.dir, "a.txt", lines("a.txt", 1, "theirs, later"));
    save(&t.dir, "more of the project's");
    assert_eq!(t.clashing(), ["a.txt"]);
}

#[test]
fn past_as_many_as_are_looked_at_the_rest_is_named_apart() {
    let names: Vec<String> = (0..103).map(|n| format!("f{n:03}.txt")).collect();
    let t = Two::new(
        "before-update-many",
        &names.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    for (dir, said) in [(&t.wt, "mine"), (&t.dir, "theirs")] {
        for f in &names {
            write(dir, f, lines(f, 5, said));
        }
        save(dir, said);
    }
    let found = t.beside(&[], None).clashes;
    assert_eq!(
        (found.files.len(), &found.not_looked[..]),
        (100, &names[100..])
    );
}

#[test]
fn in_a_plain_folder_what_the_person_changed_counts_before_it_is_saved() {
    let temp = temp("before-update-kept");
    let dir = temp.join("Family");
    for (name, text) in [
        ("menu.txt", lines("menu.txt", 99, "")),
        ("plan.docx", "PK\0one".into()),
        ("todo.txt", lines("todo.txt", 99, "")),
    ] {
        write(&dir, name, text);
    }
    start_history(&dir, &temp.join("data/history/family.git"), "kept").unwrap();
    let was = head_of(&dir, "main").unwrap();
    let wt = temp.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let t = Two {
        _temp: temp,
        dir,
        wt,
        was,
    };
    write(&t.wt, "menu.txt", lines("menu.txt", 1, "mine"));
    write(&t.wt, "plan.docx", "PK\0mine");
    write(&t.wt, "todo.txt", lines("todo.txt", 5, "mine"));
    write(&t.wt, "list.txt", "mine\n");
    save(&t.wt, "the task's");
    let now = || t.beside(&[], Some(&t.dir));
    assert_eq!(now(), Beside::default());

    write(&t.dir, "menu.txt", lines("menu.txt", 8, "the person's"));
    let found = now();
    assert_eq!((found.newer, found.clashes.files.len()), (true, 0));
    write(&t.dir, "plan.docx", "PK\0the person's");
    write(&t.dir, "list.txt", "the person's\n");
    std::fs::remove_file(t.dir.join("todo.txt")).unwrap();
    let told = now().clashes.files;
    assert_eq!(told, ["list.txt", "plan.docx", "todo.txt"]);
    // Nothing was saved for it, and an update, which saves first, meets the same.
    assert_eq!(head_of(&t.dir, "main").unwrap(), t.was);
    save_folder(&t.dir, "saved").unwrap().unwrap();
    assert_eq!(now().clashes.files, told);
    assert_eq!(t.update(), told);
}

/// A plain folder with these files, whose history is kept, and a task's worktree in which each is changed in line 1.
fn kept(name: &str, files: &[&str]) -> Two {
    let temp = temp(name);
    let dir = temp.join("Family");
    for f in files {
        write(&dir, f, lines(f, 99, ""));
    }
    start_history(&dir, &temp.join("data/history/family.git"), "kept").unwrap();
    let was = head_of(&dir, "main").unwrap();
    let wt = temp.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    for f in files {
        write(&wt, f, lines(f, 1, "mine"));
    }
    save(&wt, "the task's");
    Two {
        _temp: temp,
        dir,
        wt,
        was,
    }
}

#[test]
fn a_file_the_person_only_renamed_is_found_again_before_it_is_saved() {
    let t = kept("before-update-renamed", &["offer.txt", "old/\"a\" b.txt"]);
    std::fs::rename(t.dir.join("offer.txt"), t.dir.join("offer 2.txt")).unwrap();
    std::fs::rename(t.dir.join("old"), t.dir.join("new")).unwrap();
    let found = t.beside(&[], Some(&t.dir));
    assert_eq!((found.newer, found.clashes), (true, Clashes::default()));
    save_folder(&t.dir, "saved").unwrap().unwrap();
    assert_eq!(t.update(), Vec::<String>::new());
}

#[test]
fn no_file_is_read_through_a_folder_that_is_a_link_now() {
    let t = kept("before-update-link", &["sub/a.txt", "b.txt"]);
    // One of the same name elsewhere, which would fit.
    let outside = t.dir.with_file_name("outside");
    write(&outside, "a.txt", lines("sub/a.txt", 8, "elsewhere"));
    std::fs::remove_dir_all(t.dir.join("sub")).unwrap();
    std::os::unix::fs::symlink(&outside, t.dir.join("sub")).unwrap();
    let told = t.beside(&[], Some(&t.dir)).clashes.files;
    assert_eq!(told, ["sub/a.txt"]);
    save_folder(&t.dir, "saved").unwrap().unwrap();
    assert_eq!(t.update(), told);
}

#[test]
fn a_file_whose_lines_are_all_kept_clashes_once_it_is_no_text() {
    let t = Two::new("before-update-union", &["log.md", "list.md"]);
    write(&t.dir, ".gitattributes", "*.md merge=union\n");
    let was = save(&t.dir, "attributes");
    git(&t.wt, &["reset", "-q", "--hard", &was]).unwrap();
    let t = Two { was, ..t };
    for (dir, said) in [(&t.wt, "mine"), (&t.dir, "theirs")] {
        write(dir, "log.md", format!("\0{said}"));
        write(dir, "list.md", lines("list.md", 5, said));
        write(dir, "new.md", said);
        save(dir, said);
    }
    assert_eq!(t.clashing(), ["log.md"]);
    assert_eq!(t.update(), ["log.md"]);
}
