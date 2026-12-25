use super::*;

/// Git as an agent's command runs it in the sandbox: the view as `GIT_DIR`, from a folder of the work copy, with none
/// of the person's settings.
fn in_sandbox(view: &View, cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let out = std::process::Command::new(GIT)
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", "/nonexistent")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_DIR", &view.dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Make every file under `dir` read-only, as the sandbox shows the view (a test that runs as root would still write).
fn read_only(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read_only(&path);
        }
        let mut p = std::fs::metadata(&path).unwrap().permissions();
        p.set_mode(p.mode() & !0o222);
        std::fs::set_permissions(&path, p).unwrap();
    }
    let mut p = std::fs::metadata(dir).unwrap().permissions();
    p.set_mode(p.mode() & !0o222);
    std::fs::set_permissions(dir, p).unwrap();
}

fn writable(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut p = std::fs::metadata(dir).unwrap().permissions();
    p.set_mode(p.mode() | 0o700);
    std::fs::set_permissions(dir, p).unwrap();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let mut p = std::fs::metadata(&path).unwrap().permissions();
        p.set_mode(p.mode() | 0o600);
        std::fs::set_permissions(&path, p).unwrap();
        if path.is_dir() {
            writable(&path);
        }
    }
}

/// A copy of a commit's files, as the sandbox's work copy is one.
fn copy_of(repo: &Path, head: &str, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    let files = git(repo, &["ls-tree", "-r", "-z", "--name-only", head]).unwrap();
    for f in files.split('\0').filter(|f| !f.trim().is_empty()) {
        let bytes = command(repo, &["show", &format!("{head}:{f}")])
            .output()
            .unwrap()
            .stdout;
        let path = to.join(f);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
}

/// What a task changed since its base, committed or not, by the files' own bytes whatever their names hold: a renamed
/// file is there by its new name and gone by its old one. What the project ignores and what a build left are not in it.
#[test]
fn the_files_a_task_changed_are_found_whatever_their_names_hold() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let (temp, dir, wt) = repo("changed-in-view");
    std::fs::write(dir.join(".gitignore"), "out/\n").unwrap();
    for name in [
        "same.txt",
        "old name.txt",
        "taken away.txt",
        "Überschrift.txt",
    ] {
        std::fs::write(dir.join(name), format!("the text of {name}\n")).unwrap();
    }
    commit_all(&dir, "second", "test").unwrap().unwrap();
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    // One change the task has committed, the rest not.
    std::fs::write(wt.join("a.txt"), "one\ntwo\n").unwrap();
    let head = commit_all(&wt, "task's work", "test").unwrap().unwrap();
    let work = temp.join("work");
    copy_of(&wt, &head, &work);
    let made = view(&temp.join("view"), &wt, &work, "task/t1", &head, &[]).unwrap();
    std::fs::rename(work.join("old name.txt"), work.join("new name.txt")).unwrap();
    std::fs::remove_file(work.join("taken away.txt")).unwrap();
    std::fs::write(work.join("Überschrift.txt"), "changed\n").unwrap();
    let odd = OsString::from_vec(b"not text \xff.txt".to_vec());
    std::fs::write(work.join("two\nlines.txt"), "x").unwrap();
    std::fs::write(work.join(&odd), "x").unwrap();
    for built in [
        "out/x",
        "web/node_modules/p/i.js",
        "web/node_modules/p/package.json",
        "__pycache__/a.pyc",
    ] {
        std::fs::create_dir_all(work.join(built).parent().unwrap()).unwrap();
        std::fs::write(work.join(built), "x").unwrap();
    }
    // The program that asks may not be able to write the view.
    read_only(&made.dir);
    let found = changed_in_view(&made.dir, &work, &base);
    writable(&made.dir);
    let mut there: Vec<OsString> = ["a.txt", "new name.txt", "two\nlines.txt", "Überschrift.txt"]
        .iter()
        .map(OsString::from)
        .collect();
    there.push(odd);
    there.sort();
    assert_eq!(
        found.unwrap(),
        ChangedFiles {
            there,
            gone: vec!["old name.txt".into(), "taken away.txt".into()],
        }
    );
    // A base that is not known, or would be read as an option, is refused.
    for no in ["", "--output=x"] {
        assert!(changed_in_view(&made.dir, &work, no).is_err());
    }
}

/// Git says what is there and what is gone, and no path is looked at through a link: a file that became a folder of
/// the same name is gone and what the folder holds is new, and a folder that became a link out of the work copy has
/// lost its files, also when the link leads to files of the same names.
#[test]
fn a_file_that_became_a_folder_is_gone_and_a_link_is_never_followed_to_a_changed_file() {
    let (temp, dir, wt) = repo("changed-kinds");
    std::fs::create_dir_all(dir.join("d")).unwrap();
    std::fs::write(dir.join("d/passwd"), "ours\n").unwrap();
    std::fs::write(dir.join("notes"), "one file\n").unwrap();
    std::fs::write(dir.join("plain"), "a file\n").unwrap();
    commit_all(&dir, "second", "test").unwrap().unwrap();
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let work = temp.join("work");
    copy_of(&wt, &base, &work);
    let made = view(&temp.join("view"), &wt, &work, "task/t1", &base, &[]).unwrap();
    std::fs::remove_file(work.join("notes")).unwrap();
    std::fs::create_dir_all(work.join("notes")).unwrap();
    std::fs::write(work.join("notes/monday"), "x").unwrap();
    std::fs::remove_dir_all(work.join("d")).unwrap();
    std::os::unix::fs::symlink("/etc", work.join("d")).unwrap();
    std::fs::remove_file(work.join("plain")).unwrap();
    std::os::unix::fs::symlink("/no/such/place", work.join("plain")).unwrap();
    assert_eq!(
        changed_in_view(&made.dir, &work, &base).unwrap(),
        ChangedFiles {
            // The links themselves, wherever they lead.
            there: vec!["d".into(), "notes/monday".into(), "plain".into()],
            gone: vec!["d/passwd".into(), "notes".into()],
        }
    );
}

/// The names the agent program's command sandbox covers are left out of `git status`, but a file the agent wrote
/// under one of them is a change like any other. Only an empty file that cannot be written, which is what the
/// program puts there itself, is not; nor is one the repository's own exclude file leaves out, or one in a folder a
/// build leaves.
#[test]
fn a_new_file_under_a_name_the_agent_program_covers_is_listed_and_its_placeholder_is_not() {
    use std::os::unix::fs::PermissionsExt;
    let (temp, dir, wt) = repo("changed-covered");
    std::fs::create_dir_all(dir.join(".git/info")).unwrap();
    std::fs::write(dir.join(".git/info/exclude"), ".idea/mine.xml\n").unwrap();
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let work = temp.join("work");
    copy_of(&wt, &base, &work);
    let made = view(&temp.join("view"), &wt, &work, "task/t1", &base, &[]).unwrap();
    for name in [
        ".claude/skills/a/SKILL.md",
        ".claude/skills/a/__pycache__/look.pyc",
        ".claude/skills/a/node_modules/p/index.js",
        ".claude/skills/a/node_modules/p/package.json",
        ".vscode/tasks.json",
        ".idea/x.xml",
        ".idea/mine.xml",
        ".mcp.json",
    ] {
        std::fs::create_dir_all(work.join(name).parent().unwrap()).unwrap();
        std::fs::write(work.join(name), "x").unwrap();
    }
    for name in [".bashrc", ".claude/settings.json"] {
        std::fs::write(work.join(name), "").unwrap();
        std::fs::set_permissions(work.join(name), std::fs::Permissions::from_mode(0o444)).unwrap();
    }
    assert_eq!(
        changed_in_view(&made.dir, &work, &base).unwrap().there,
        [
            ".claude/skills/a/SKILL.md",
            ".idea/x.xml",
            ".mcp.json",
            ".vscode/tasks.json",
        ]
    );
}

/// At a folder's name that the agent program covers, in a project without that folder, its placeholder is a file:
/// it is no change of the task. A file with something in it at such a name is.
#[test]
fn a_placeholder_at_a_folders_name_is_no_change_and_a_file_with_words_there_is() {
    use std::os::unix::fs::PermissionsExt;
    let (temp, dir, wt) = repo("changed-at-a-folders-name");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let work = temp.join("work");
    copy_of(&wt, &base, &work);
    let made = view(&temp.join("view"), &wt, &work, "task/t1", &base, &[]).unwrap();
    std::fs::write(work.join(".idea"), "").unwrap();
    std::fs::set_permissions(work.join(".idea"), std::fs::Permissions::from_mode(0o444)).unwrap();
    std::fs::write(work.join(".vscode"), "mine").unwrap();
    assert_eq!(
        changed_in_view(&made.dir, &work, &base).unwrap().there,
        [".vscode"]
    );
}

/// In the view, git tells the agent's change from the commit it started on, the history and the base branch are
/// there, and nothing of the repository's own settings is.
#[test]
fn a_view_shows_status_diff_log_and_branches_of_the_work_copy() {
    let (temp, dir, wt) = repo("view");
    git(
        &dir,
        &[
            "config",
            "remote.origin.url",
            "https://x:secret@example.invalid/r.git",
        ],
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/b.txt"), "b\n").unwrap();
    std::fs::write(dir.join(".gitignore"), "out/\n").unwrap();
    commit_all(&dir, "second", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("a.txt"), "one\ntwo\n").unwrap();
    let head = commit_all(&wt, "task's work", "test").unwrap().unwrap();

    let work = temp.join("work");
    copy_of(&wt, &head, &work);
    let made = view(&temp.join("view"), &wt, &work, "task/t1", &head, &[]).unwrap();
    assert_eq!(
        made.objects,
        dir.join(".git/objects").canonicalize().unwrap()
    );
    assert_eq!(made.binds().len(), 2);

    // The agent changes a file and adds one, and builds something the project ignores.
    std::fs::write(work.join("src/b.txt"), "b\nmore\n").unwrap();
    std::fs::write(work.join("new.txt"), "new\n").unwrap();
    std::fs::create_dir_all(work.join("out")).unwrap();
    std::fs::write(work.join("out/x"), "x").unwrap();
    // What the agent program's command sandbox puts over names in the folder a command runs in: not the agent's.
    // `.idea` and `.vscode` are folders' names, and this project has no such folder: what stands there is a file.
    for name in [".bashrc", ".gitconfig", ".mcp.json", ".idea", ".vscode"] {
        std::fs::write(work.join(name), "").unwrap();
    }
    std::fs::create_dir_all(work.join(".claude")).unwrap();
    std::fs::write(work.join(".claude/settings.json"), "").unwrap();
    std::fs::write(work.join("src/.bashrc"), "").unwrap();
    read_only(&made.dir);

    let sub = work.join("src");
    let (code, out, err) = in_sandbox(&made, &sub, &["status", "--short"]);
    assert_eq!(code, 0, "{err}");
    // Only at the top: a `.bashrc` below it is the project's, as git shows it.
    assert_eq!(out, " M b.txt\n?? ../new.txt\n?? .bashrc\n");
    std::fs::remove_file(work.join("src/.bashrc")).unwrap();
    let (_, out, _) = in_sandbox(&made, &work, &["diff", "--stat"]);
    assert!(out.contains("src/b.txt | 1 +"), "{out}");
    let (_, out, _) = in_sandbox(&made, &work, &["log", "--format=%s"]);
    assert_eq!(out, "task's work\nsecond\nfirst\n");
    let (_, out, _) = in_sandbox(&made, &work, &["rev-parse", "--abbrev-ref", "HEAD"]);
    assert_eq!(out.trim(), "task/t1");
    let (code, out, _) = in_sandbox(&made, &work, &["diff", "--name-only", "main"]);
    assert_eq!((code, out.as_str()), (0, "a.txt\nsrc/b.txt\n"));
    let (_, out, _) = in_sandbox(&made, &work, &["ls-files"]);
    assert_eq!(out, ".gitignore\na.txt\nsrc/b.txt\n");
    let (_, out, _) = in_sandbox(&made, &work, &["rev-parse", "--show-toplevel"]);
    assert_eq!(Path::new(out.trim()), work.canonicalize().unwrap());
    // The repository's remote, and the sign-in written in it, are not in the view's settings.
    let (code, out, _) = in_sandbox(&made, &work, &["config", "--get", "remote.origin.url"]);
    assert_eq!((code, out.as_str()), (1, ""));
    let config = std::fs::read_to_string(made.dir.join("config")).unwrap();
    assert!(
        !config.contains("secret") && !config.contains("remote"),
        "{config}"
    );
    assert!(!made.dir.join("hooks").exists());

    // The repository is as it was: the agent's change is in no commit, the branch did not move.
    assert_eq!(super::head(&wt).unwrap(), head);
    writable(&made.dir);
}

/// Brought up to date after the task's next commit, the view moves its branch and index in place: the same folder,
/// the new commit, and nothing left of the change that is now committed.
#[test]
fn a_view_brought_up_to_date_follows_the_next_commit_in_the_same_folder() {
    let (temp, dir, wt) = repo("view-next");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("a.txt"), "two\n").unwrap();
    let first = commit_all(&wt, "turn one", "test").unwrap().unwrap();
    let work = temp.join("work");
    copy_of(&wt, &first, &work);
    let at = temp.join("view");
    let made = view(&at, &wt, &work, "task/t1", &first, &[]).unwrap();
    use std::os::unix::fs::MetadataExt;
    let inode = std::fs::metadata(&at).unwrap().ino();

    // The next turn writes a file, Workroom commits it on the host, and the view follows.
    std::fs::write(work.join("c.txt"), "c\n").unwrap();
    std::fs::write(wt.join("c.txt"), "c\n").unwrap();
    let second = commit_all(&wt, "turn two", "test").unwrap().unwrap();
    // A branch the repository dropped goes from the view too.
    git(&dir, &["branch", "gone", "main"]).unwrap();
    view(&at, &wt, &work, "task/t1", &first, &[]).unwrap();
    assert!(
        in_sandbox(
            &made,
            &work,
            &["rev-parse", "--verify", "-q", "refs/heads/gone"]
        )
        .0 == 0
    );
    git(&dir, &["branch", "-D", "gone"]).unwrap();
    let again = view(&at, &wt, &work, "task/t1", &second, &[]).unwrap();
    assert_eq!(again, made);
    assert_eq!(std::fs::metadata(&at).unwrap().ino(), inode);
    let (_, out, _) = in_sandbox(&made, &work, &["status", "--porcelain"]);
    assert_eq!(out, "");
    let (_, out, _) = in_sandbox(&made, &work, &["rev-parse", "HEAD"]);
    assert_eq!(out.trim(), second);
    assert!(
        in_sandbox(
            &made,
            &work,
            &["rev-parse", "--verify", "-q", "refs/heads/gone"]
        )
        .0 != 0
    );
}

/// Branches to be kept apart are not in the view, nor a remote's of the same name: not in a new one, and gone from one
/// that had them when it is next brought up to date. No name leads to their commits then. A branch whose name only
/// begins or ends as theirs does stays, and the task's own is there whatever is named.
#[test]
fn a_view_leaves_out_the_branches_kept_apart_and_loses_them_at_the_next_update() {
    let (temp, dir, wt) = repo("view-apart");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let other = temp.join("t2");
    worktree_add(&dir, &other, "task/t2", "main").unwrap();
    std::fs::write(other.join("answer.txt"), "found\n").unwrap();
    let theirs = commit_all(&other, "the other's work", "test")
        .unwrap()
        .unwrap();
    for (name, at) in [
        ("refs/heads/task/t22", &base),
        ("refs/heads/my/task/t2", &base),
        ("refs/remotes/origin/task/t22", &base),
        ("refs/remotes/origin/task/t2", &theirs),
        ("refs/remotes/some/where/task/t2", &theirs),
    ] {
        git(&dir, &["update-ref", name, at]).unwrap();
    }
    let work = temp.join("work");
    copy_of(&wt, &base, &work);
    let names = |view: &View| {
        let (code, out, err) = in_sandbox(view, &work, &["for-each-ref", "--format=%(refname)"]);
        assert_eq!(code, 0, "{err}");
        out.lines().map(str::to_string).collect::<Vec<_>>()
    };
    let shown = [
        "refs/heads/main",
        "refs/heads/my/task/t2",
        "refs/heads/task/t1",
        "refs/heads/task/t22",
        "refs/remotes/origin/task/t22",
    ];
    let apart = ["task/t1".to_string(), "task/t2".to_string()];

    let new = view(&temp.join("new"), &wt, &work, "task/t1", &base, &apart).unwrap();
    assert_eq!(names(&new), shown);

    let at = temp.join("old");
    let old = view(&at, &wt, &work, "task/t1", &base, &[]).unwrap();
    assert_eq!(names(&old).len(), shown.len() + 3);
    let log = ["log", "--all", "--format=%H"];
    assert!(in_sandbox(&old, &work, &log).1.contains(&theirs));
    view(&at, &wt, &work, "task/t1", &base, &apart).unwrap();
    assert_eq!(names(&old), shown);
    assert!(!in_sandbox(&old, &work, &log).1.contains(&theirs));

    // Once nothing is kept apart any more, they are seen like any other.
    view(&at, &wt, &work, "task/t1", &base, &[]).unwrap();
    assert!(in_sandbox(&old, &work, &log).1.contains(&theirs));
}

/// Odd names are refused before git is asked anything.
#[test]
fn a_view_needs_a_branch_and_a_commit_that_are_no_options() {
    let (temp, dir, _) = repo("view-names");
    let work = temp.join("work");
    for (branch, head) in [("", "abc"), ("-x", "abc"), ("main", ""), ("main", "--all")] {
        assert!(view(&temp.join("v"), &dir, &work, branch, head, &[]).is_err());
    }
    assert!(!temp.join("v").exists());
}
