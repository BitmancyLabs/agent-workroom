//! What a copy holds that no commit of it would, and that nothing an inner repository's settings name is started.

use super::*;

/// Git as a person runs it in a folder of theirs.
fn by_hand(dir: &Path, args: &[&str]) {
    let me = [
        "-c",
        "user.name=p",
        "-c",
        "user.email=p@example.invalid",
        "-c",
        "protocol.file.allow=always",
    ];
    git(dir, &[&me[..], args].concat()).unwrap();
}

fn commit_by_hand(dir: &Path, file: &str) {
    std::fs::write(dir.join(file), format!("{file}\n")).unwrap();
    by_hand(dir, &["add", "-A"]);
    by_hand(dir, &["commit", "-q", "-m", file]);
}

/// A repository of its own with one commit, at `at`.
fn inner(at: &Path) {
    std::fs::create_dir_all(at).unwrap();
    by_hand(at, &["init", "-q", "-b", "main"]);
    commit_by_hand(at, "in.txt");
}

fn named(dir: &Path, project: &Path) -> Vec<(String, String, bool)> {
    let found = held_nowhere(dir, project).unwrap();
    let own = "is a git repository of its own ";
    found
        .into_iter()
        .map(|f| (f.folder, f.why.replace(own, ""), f.link))
        .collect()
}

const COMMITS: &str = "with commits that are nowhere else";
const OPEN: &str = "with work in it that is not committed there";

/// The one repository that is named, and why.
fn why(dir: &Path, project: &Path) -> String {
    let mut found = named(dir, project);
    assert!(found.len() < 2, "{found:?}");
    found.pop().map_or(String::new(), |f| f.1)
}

#[test]
fn a_repository_with_commits_of_its_own_is_named_with_and_without_a_link() {
    let (_t, dir, wt) = repo("held-own");
    std::fs::write(dir.join(".gitignore"), "ignored/\n").unwrap();
    commit_all(&dir, "rules", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    assert_eq!(named(&wt, &dir), []);
    inner(&wt.join("deep/own"));
    let one = |link| [("deep/own".to_string(), COMMITS.to_string(), link)];
    assert_eq!(named(&wt, &dir), one(false));
    commit_work(&wt, "work", "agent").unwrap();
    assert_eq!(uncommitted_work(&wt).unwrap(), 0, "git reports nothing");
    assert_eq!(named(&wt, &dir), one(true));
    // Taken out again, it is a change of the link alone.
    std::fs::remove_dir_all(wt.join("deep")).unwrap();
    assert_eq!(named(&wt, &dir), []);
    assert_eq!(uncommitted_work(&wt).unwrap(), 1);
    assert_eq!(links_taken_out(&wt).unwrap(), 1);

    // What the ignore rules or a task's commits leave out is as before, and so is one with no commits.
    git(&wt, &["reset", "-q", "--hard", "main"]).unwrap();
    inner(&wt.join("ignored/x"));
    inner(&wt.join("node_modules/x"));
    std::fs::write(wt.join("node_modules/.package-lock.json"), "{}\n").unwrap();
    std::fs::create_dir(wt.join("none")).unwrap();
    by_hand(&wt.join("none"), &["init", "-q"]);
    std::fs::write(wt.join("none/f"), "f\n").unwrap();
    std::fs::create_dir_all(wt.join("hollow/.git/refs")).unwrap();
    std::fs::write(wt.join("hollow/f"), "f\n").unwrap();
    assert_eq!(named(&wt, &dir), []);
}

#[test]
fn a_repository_around_tracked_files_is_named_though_git_says_nothing_of_it() {
    let (_t, dir, wt) = repo("held-around");
    std::fs::create_dir(dir.join("lib")).unwrap();
    std::fs::write(dir.join("lib/in.txt"), "in.txt\n").unwrap();
    commit_all(&dir, "lib", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    inner(&wt.join("lib"));
    assert_eq!(uncommitted_work(&wt).unwrap(), 0);
    assert_eq!(why(&wt, &dir), COMMITS);
}

#[test]
fn a_submodule_is_named_only_for_what_neither_its_remote_nor_the_projects_checkout_has() {
    let (t, dir, wt) = repo("held-sub");
    let (online, lib) = (t.join("lib.git"), wt.join("lib"));
    inner(&t.join("lib"));
    let clone = ["clone", "-q", "--bare", "lib", "lib.git"];
    by_hand(&t, &clone);
    by_hand(
        &dir,
        &[
            "submodule",
            "--quiet",
            "add",
            &online.to_string_lossy(),
            "lib",
        ],
    );
    by_hand(&dir, &["commit", "-q", "-m", "lib"]);
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    assert_eq!(named(&wt, &dir), [], "its folder is empty");
    by_hand(&wt, &["submodule", "--quiet", "update", "--init"]);
    assert_eq!(named(&wt, &dir), []);

    // On no branch: HEAD alone holds the commit.
    commit_by_hand(&lib, "new.txt");
    assert!(git(&lib, &["symbolic-ref", "-q", "HEAD"]).is_err());
    assert_eq!(why(&wt, &dir), format!("{COMMITS}, and {HISTORY_APART}"));
    // The project's own checkout has it.
    by_hand(
        &dir.join("lib"),
        &["fetch", "-q", &lib.to_string_lossy(), "HEAD:refs/heads/got"],
    );
    assert_eq!(named(&wt, &dir), []);
    by_hand(&dir.join("lib"), &["branch", "-D", "got"]);
    assert_ne!(named(&wt, &dir), []);
    by_hand(&lib, &["push", "-q", "origin", "HEAD:refs/heads/new"]);
    assert_eq!(named(&wt, &dir), []);

    std::fs::write(lib.join("in.txt"), "changed\n").unwrap();
    assert!(why(&wt, &dir).starts_with(OPEN));
    by_hand(&lib, &["stash", "-q"]);
    assert!(why(&wt, &dir).starts_with(COMMITS));
    by_hand(&lib, &["stash", "drop", "-q"]);
    // One level further in.
    inner(&lib.join("further"));
    assert!(why(&wt, &dir).starts_with(OPEN));

    // Where git can't list the copy's files, a submodule's history is still said to be elsewhere.
    let index = one_line(&wt, &["rev-parse", "--git-path", "index"]).unwrap();
    std::fs::write(wt.join(index), "no index").unwrap();
    assert!(held_nowhere(&wt, &dir).unwrap_err().contains(HISTORY_APART));
}

#[test]
fn a_repository_that_cant_be_looked_into_is_named_with_the_reason() {
    let (t, dir, wt) = repo("held-broken");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let own = wt.join("own");
    inner(&own);
    commit_work(&wt, "work", "agent").unwrap();
    let head = own.join(".git/HEAD");
    std::fs::rename(&head, t.join("HEAD")).unwrap();
    assert!(why(&wt, &dir).contains("(fatal: not a git repository"));
    std::fs::rename(t.join("HEAD"), &head).unwrap();
    let tip = own.join(".git/refs/heads/main");
    std::fs::write(&tip, "1111111111111111111111111111111111111111\n").unwrap();
    assert!(why(&wt, &dir).starts_with("that can't be looked into ("));
    std::fs::write(&tip, "nothing\n").unwrap();
    assert!(why(&wt, &dir).starts_with("that can't be looked into ("));

    std::fs::rename(own.join(".git"), t.join("away")).unwrap();
    std::fs::write(own.join(".git"), "gitdir: /nowhere\n").unwrap();
    // In the words of the git at hand: 2.56 says it otherwise than those before.
    let said = git(&own, &["rev-parse", "--show-toplevel"]).unwrap_err();
    let said = &said[said.find("fatal: ").unwrap()..];
    let said = said.lines().next().unwrap();
    assert_eq!(
        why(&wt, &dir),
        format!("that can't be looked into ({said})")
    );
    std::fs::remove_dir_all(&own).unwrap();
    by_hand(
        &dir,
        &["worktree", "add", "-q", "--detach", &own.to_string_lossy()],
    );
    assert_eq!(why(&wt, &dir), "whose history is kept somewhere else");
}

/// A repository linked from the copy, with settings that each name a program, and a changed file for them to be used on.
/// Every program writes `mark`.
fn with_programs(wt: &Path, mark: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let own = wt.join("own");
    inner(&own);
    commit_by_hand(&own, ".gitattributes");
    commit_work(wt, "link", "agent").unwrap();
    let modules = "[submodule \"o=w n\"]\npath = own\nurl = x\nignore = none\n";
    std::fs::write(wt.join(".gitmodules"), modules).unwrap();
    let program = mark.with_extension("sh");
    let text = format!("#!/bin/sh\necho x >> '{}'\ncat\n", mark.display());
    std::fs::write(&program, text).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    for key in ["core.fsmonitor", "filter.x.clean", "filter.x.process"] {
        by_hand(&own, &["config", key, &program.to_string_lossy()]);
    }
    std::fs::write(own.join(".gitattributes"), "* filter=x\n").unwrap();
    std::fs::write(own.join("in.txt"), "IN.txt\n").unwrap();
}

#[test]
fn nothing_an_inner_repositorys_settings_name_is_started() {
    let (t, dir, wt) = repo("held-programs");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    let mark = t.join("mark");
    with_programs(&wt, &mark);
    // So the trap does work: a git that goes in starts it.
    let bare = |args: &[&str]| {
        let mut c = Command::new(GIT);
        c.arg("-C")
            .arg(&wt)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        c.output().unwrap()
    };
    bare(&["status"]);
    assert!(mark.exists(), "the trap is no trap");
    std::fs::remove_file(&mark).unwrap();
    let quiet = |what: &str| assert!(!mark.exists(), "{what} started a program");

    assert!(why(&wt, &dir).starts_with("whose settings name programs"));
    quiet("the question");
    let change = diff(&wt, &base, 100_000).unwrap();
    assert!(change.patch.contains("Subproject"));
    quiet("the list of changes");
    assert_eq!(uncommitted_work(&wt).unwrap(), 1, "the .gitmodules file");
    uncommitted(&wt).unwrap();
    ignored_work(&wt, &[]).unwrap();
    look_of(&wt).unwrap();
    links_taken_out(&wt).unwrap();
    quiet("a look");
    commit_work(&wt, "work", "agent").unwrap().commit.unwrap();
    quiet("a turn's commit");

    // An Update that is no fast forward, by each place git takes the setting from. Before about 2.38 git compares the
    // files only in a merge given two ways to go about it: with such a git (2.34 is one) the Update can't fail here and
    // proves nothing, and the second merge is the proof.
    let modules = wt.join(".gitmodules");
    let newer = |file: &str| {
        std::fs::write(dir.join(file), "x\n").unwrap();
        commit_all(&dir, file, "test").unwrap().unwrap();
    };
    for place in ["folder", "index", "settings"] {
        match place {
            "folder" => {}
            "index" => std::fs::remove_file(&modules).unwrap(),
            _ => {
                std::fs::write(&modules, "[submodule \"o=w n\"]\npath = own\n").unwrap();
                by_hand(&wt, &["config", "submodule.o=w n.ignore", "none"]);
            }
        }
        bare(&["stash", "create"]);
        assert!(mark.exists(), "{place}: the trap is no trap");
        std::fs::remove_file(&mark).unwrap();
        newer(&format!("{place}-1.txt"));
        let updated = merge_commit_in(&wt, "main", "newer").unwrap();
        assert!(matches!(updated, Updated::Merged(_)), "{updated:?}");
        quiet(&format!("an Update, set in the {place}"));
        newer(&format!("{place}-2.txt"));
        // An index that is not up to date is one more thing such a git fails on there.
        let _ = run(&wt, &["update-index", "-q", "--refresh"]);
        let two_ways = ["-s", "ort", "-s", "resolve", "main"];
        by_hand(
            &wt,
            &[&["merge", "--no-ff", "--no-edit"], &two_ways[..]].concat(),
        );
        assert!(wt.join(format!("{place}-2.txt")).exists());
        quiet(&format!("a merge in two ways, set in the {place}"));
    }
    // The last commit alone has it, and the setting for all is given with it.
    by_hand(&wt, &["config", "--unset", "submodule.o=w n.ignore"]);
    git(&wt, &["rm", "-q", "-f", ".gitmodules"]).unwrap();
    let given = link_settings(&wt);
    assert!(given.contains(&"submodule.o=w n.ignore".into()));
    assert!(given.contains(&"diff.ignoreSubmodules".into()));
    git(&wt, &["reset", "-q", "HEAD", "--", ".gitmodules"]).unwrap();
    git(&wt, &["checkout", "-q", "--", ".gitmodules"]).unwrap();

    // Another commit in it is a change, and is taken in; so is its going.
    let at = |dir: &Path| one_line(dir, &["rev-parse", "HEAD"]).unwrap();
    let own = wt.join("own");
    let was = at(&own);
    by_hand(&own, &["commit", "-q", "--allow-empty", "-m", "two"]);
    let _ = std::fs::remove_file(&mark);
    assert_eq!(uncommitted_work(&wt).unwrap(), 1);
    std::fs::write(wt.join("beside.txt"), "x\n").unwrap();
    commit_work(&wt, "more", "agent").unwrap().commit.unwrap();
    quiet("a commit of the link");
    let link = one_line(&wt, &["rev-parse", "HEAD:own"]).unwrap();
    assert!(link == at(&own) && link != was);
    assert!(git(&wt, &["show", "HEAD:beside.txt"]).is_ok());
    std::fs::rename(&own, t.join("out")).unwrap();
    commit_work(&wt, "gone", "agent").unwrap().commit.unwrap();
    assert!(git(&wt, &["rev-parse", "--verify", "-q", "HEAD:own"]).is_err());
    quiet("the rest");
}

/// The linked repository lies in the project's own folder at a Finish, and both sides move the link in an Update. What a
/// Finish does here an older git can't fail, as above.
#[test]
fn a_finish_and_a_link_both_sides_moved_start_nothing_either() {
    let (t, dir, wt) = repo("held-programs-finish");
    let mark = t.join("mark");
    with_programs(&dir, &mark);
    commit_work(&dir, "modules", "person").unwrap();
    let quiet = |what: &str| assert!(!mark.exists(), "{what} started a program");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::write(wt.join("work.txt"), "x\n").unwrap();
    let work = commit_work(&wt, "work", "agent").unwrap().commit.unwrap();
    std::fs::write(dir.join("newer.txt"), "x\n").unwrap();
    commit_work(&dir, "newer", "person").unwrap();
    let _ = std::fs::remove_file(&mark);
    merge(&dir, "main", "", &work, "Finish").unwrap();
    assert!(dir.join("work.txt").exists());
    quiet("a Finish");

    // The project moves the link to one commit, the task to another.
    let link = format!("160000,{},own", "1".repeat(40));
    git(&dir, &["update-index", "--cacheinfo", &link]).unwrap();
    by_hand(&dir, &["commit", "-q", "-m", "moved"]);
    std::fs::remove_dir(wt.join("own")).unwrap();
    std::fs::rename(dir.join("own"), wt.join("own")).unwrap();
    let own = wt.join("own");
    by_hand(&own, &["commit", "-q", "--allow-empty", "-m", "two"]);
    commit_work(&wt, "moved too", "agent").unwrap();
    let _ = std::fs::remove_file(&mark);
    let updated = merge_commit_in(&wt, "main", "newer").unwrap();
    assert!(matches!(&updated, Updated::Conflicts(f) if f == &["own"]));
    quiet("an Update that clashes");
    accept(&wt, "own").unwrap();
    assert!(clashes(&wt).unwrap().is_empty());
    let at = one_line(&own, &["rev-parse", "HEAD"]).unwrap();
    assert_eq!(one_line(&wt, &["rev-parse", ":own"]).unwrap(), at);
    quiet("taking the link as settled");

    // A made file that is a link, moved by the command.
    by_hand(&own, &["commit", "-q", "--allow-empty", "-m", "three"]);
    let _ = std::fs::remove_file(&mark);
    let wrote = take_made(&wt, &["own".to_string()]).unwrap();
    assert_eq!(wrote.made, ["own"]);
    let at = one_line(&own, &["rev-parse", "HEAD"]).unwrap();
    assert_eq!(one_line(&wt, &["rev-parse", ":own"]).unwrap(), at);
    quiet("taking a made link");
}
