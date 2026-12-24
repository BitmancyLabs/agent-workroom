//! Tests of `left_out.rs`: a plain folder with folders of its own named as build tools name theirs, and one with a real
//! program in it.

use super::*;
use std::time::{Duration, Instant};

fn put(top: &Path, files: &[&str]) {
    for file in files {
        let at = top.join(file);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, format!("{file}\n")).unwrap();
    }
}

/// What a marketing person keeps, under names that build tools use as well.
const THEIRS: [&str; 6] = [
    "__pycache__/poem.txt",
    "bin/voice.wav",
    "build/house.pdf",
    "node_modules/letter.docx",
    "shop/target/plan.key",
    "target/groups.xlsx",
];
/// What cargo and npm write.
const BUILT: [&str; 5] = [
    "target/.rustc_info.json",
    "target/debug/.fingerprint/app-1/dep",
    "target/debug/deps/app-1",
    "node_modules/left/package.json",
    "node_modules/left/index.js",
];

fn plain(name: &str) -> (Temp, PathBuf, PathBuf) {
    let t = temp(name);
    let dir = t.join("Marketing");
    std::fs::create_dir(&dir).unwrap();
    let g = t.join("data/history/marketing.git");
    (t, dir, g)
}

fn saved(dir: &Path) -> Vec<String> {
    split_names(&git(dir, &["ls-tree", "-r", "-z", "--name-only", "HEAD"]).unwrap())
}

fn left(dir: &Path) -> Vec<(String, Why)> {
    let now = left_out_of(dir, Duration::from_secs(60)).unwrap();
    assert!(!now.cut);
    now.left.into_iter().map(|l| (l.path, l.why)).collect()
}

/// The history as it was kept before folders were looked into: every folder of these names left out.
fn as_before(dir: &Path, g: &Path) {
    let old: Vec<String> = [
        "__pycache__/",
        "node_modules/",
        ".pytest_cache/",
        ".mypy_cache/",
        "/target/",
    ]
    .iter()
    .chain(CLUTTER.iter())
    .map(|l| l.to_string())
    .collect();
    keep_history(dir, g);
    std::fs::create_dir_all(g.parent().unwrap()).unwrap();
    git(dir, &["init", "-q", "-b", "main"]).unwrap();
    std::fs::write(g.join("info/exclude"), old.join("\n") + "\n").unwrap();
    git(dir, &["add", "-A"]).unwrap();
    commit_as_person(dir, "before", true).unwrap();
}

#[test]
fn a_persons_folders_are_all_taken_in_whatever_they_are_called() {
    let (t, dir, g) = plain("theirs");
    put(&dir, &THEIRS);
    start_history(&dir, &g, "first").unwrap();
    assert_eq!(saved(&dir), THEIRS);
    assert_eq!(left(&dir), []);
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    assert!(THEIRS.iter().all(|f| wt.join(f).is_file()));
    // An agent's new files there are its work.
    put(
        &wt,
        &[
            "target/more.xlsx",
            "node_modules/second.docx",
            "__pycache__/x.md",
        ],
    );
    let done = commit_work(&wt, "work", "agent").unwrap();
    assert_eq!(done.left_out, NOTHING);
    assert!(saved(&wt).contains(&"node_modules/second.docx".to_string()));
    assert_eq!(uncommitted(&wt).unwrap(), 0);
}

const NOTHING: [&str; 0] = [];

#[test]
fn what_a_real_program_built_is_still_left_out_and_said_by_name() {
    let (t, dir, g) = plain("program");
    put(
        &dir,
        &[
            "brief.txt",
            "tool/Cargo.toml",
            "tool/src/main.rs",
            "tool/x/__pycache__/m.cpython-312.pyc",
        ],
    );
    let tool = dir.join("tool");
    put(&tool, &BUILT);
    start_history(&dir, &g, "first").unwrap();
    assert_eq!(
        saved(&dir),
        ["brief.txt", "tool/Cargo.toml", "tool/src/main.rs"]
    );
    let made = |p: &str| (p.to_string(), Why::Made);
    assert_eq!(
        left(&dir),
        [
            made("tool/node_modules"),
            made("tool/target"),
            made("tool/x/__pycache__")
        ]
    );
    // Built in a task's copy: left out of its commits, and counted as left out by its ignore rules.
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt.join("tool"), &BUILT);
    put(&wt, &["tool/notes.md"]);
    commit_work(&wt, "work", "agent").unwrap();
    assert_eq!(
        saved(&wt),
        [
            "brief.txt",
            "tool/Cargo.toml",
            "tool/notes.md",
            "tool/src/main.rs"
        ]
    );
    assert_eq!(uncommitted(&wt).unwrap(), 0, "the build is not left over");
}

#[test]
fn a_persons_folder_beside_a_built_one_of_the_same_name_comes_in_and_the_built_one_does_not() {
    let (_t, dir, g) = plain("beside");
    put(
        &dir,
        &[
            "Cargo.toml",
            "shop/target/plan.key",
            "docs/node_modules/a.txt",
            "odd [1]*/target/debug/deps/a",
            "odd [1]*/target/debug/.fingerprint/a",
        ],
    );
    put(&dir, &BUILT);
    start_history(&dir, &g, "first").unwrap();
    assert_eq!(
        saved(&dir),
        [
            "Cargo.toml",
            "docs/node_modules/a.txt",
            "shop/target/plan.key"
        ]
    );
    let paths: Vec<String> = left(&dir).into_iter().map(|(p, _)| p).collect();
    assert_eq!(paths, ["node_modules", "odd [1]*/target", "target"]);
}

#[test]
fn files_left_out_before_come_in_at_the_next_save_and_an_older_task_does_not_remove_them() {
    let (t, dir, g) = plain("before");
    put(&dir, &THEIRS);
    put(&dir, &["brief.txt"]);
    as_before(&dir, &g);
    assert_eq!(
        saved(&dir),
        [
            "bin/voice.wav",
            "brief.txt",
            "build/house.pdf",
            "shop/target/plan.key"
        ]
    );
    // Two tasks from then: one is finished as it is, one is brought up to date first.
    let (one, two) = (t.join("t1"), t.join("t2"));
    worktree_add(&dir, &one, "task/t1", "main").unwrap();
    let base = worktree_add(&dir, &two, "task/t2", "main").unwrap();
    put(&one, &["one.txt", "target/an-agents.txt"]);
    put(&two, &["two.txt"]);
    let work = commit_all(&one, "one", "agent").unwrap().unwrap();
    commit_all(&two, "two", "agent").unwrap().unwrap();
    assert!(!two.join("target").exists());

    save_folder(&dir, "yours").unwrap().unwrap();
    let all = |also: &[&str]| {
        let mut all: Vec<String> = THEIRS.iter().chain(also).map(|f| f.to_string()).collect();
        all.sort();
        all
    };
    assert_eq!(saved(&dir), all(&["brief.txt"]));
    let whole = |also: &[&str]| {
        assert_eq!(saved(&dir), all(also));
        for f in THEIRS {
            assert_eq!(
                std::fs::read_to_string(dir.join(f)).unwrap(),
                format!("{f}\n")
            );
        }
    };
    let none = std::collections::BTreeMap::new();
    keep_work(&dir, "main", &work, "keep", &none).unwrap();
    whole(&["brief.txt", "one.txt", "target/an-agents.txt"]);

    assert!(matches!(
        merge_base_in(&two, &base, "main", "update").unwrap(),
        Updated::Merged(_)
    ));
    assert!(THEIRS.iter().all(|f| two.join(f).is_file()));
    put(&two, &["three.txt"]);
    let work = commit_all(&two, "three", "agent").unwrap().unwrap();
    let keep = keep_work(&dir, "main", &work, "keep", &none).unwrap();
    whole(&[
        "brief.txt",
        "one.txt",
        "target/an-agents.txt",
        "three.txt",
        "two.txt",
    ]);
    undo_keep(&dir, &keep, "undo").unwrap();
    whole(&["brief.txt", "one.txt", "target/an-agents.txt"]);
}

#[test]
fn a_file_both_the_person_and_an_older_task_made_there_is_not_written_over() {
    let (t, dir, g) = plain("both-made");
    put(&dir, &["target/groups.xlsx"]);
    as_before(&dir, &g);
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    // Left out of the task's commits until now, so git would write over it without a word.
    std::fs::create_dir(wt.join("target")).unwrap();
    std::fs::write(wt.join("target/groups.xlsx"), "the agent's").unwrap();
    let work = commit_all(&wt, "work", "agent").unwrap().unwrap();
    save_folder(&dir, "yours").unwrap().unwrap();
    let none = std::collections::BTreeMap::new();
    let Err(KeepRefused::BothChanged(files)) = keep_work(&dir, "main", &work, "keep", &none) else {
        panic!("taken without asking");
    };
    assert_eq!(files[0].file, "target/groups.xlsx");
    assert_eq!(
        std::fs::read_to_string(dir.join("target/groups.xlsx")).unwrap(),
        "target/groups.xlsx\n"
    );
}

#[test]
fn a_folder_of_theirs_made_later_comes_in_and_a_later_build_stays_out() {
    let (_t, dir, g) = plain("later");
    put(&dir, &["Cargo.toml"]);
    start_history(&dir, &g, "first").unwrap();
    put(&dir, &THEIRS);
    save_folder(&dir, "theirs").unwrap().unwrap();
    assert_eq!(saved(&dir).len(), THEIRS.len() + 1);
    // Packages installed elsewhere, now that a folder of that name is theirs.
    put(&dir.join("web"), &BUILT);
    assert_eq!(save_folder(&dir, "nothing new").unwrap(), None);
    let paths: Vec<String> = left(&dir).into_iter().map(|(p, _)| p).collect();
    assert_eq!(paths, ["web/node_modules", "web/target"]);
    let lines = std::fs::read_to_string(g.join("info/exclude")).unwrap();
    save_folder(&dir, "again").unwrap();
    assert_eq!(
        std::fs::read_to_string(g.join("info/exclude")).unwrap(),
        lines,
        "the lines do not grow"
    );
}

/// A real build folder with a file of the person's own in it, which is in no history. A task's copy has no such folder,
/// so what its agent writes under that name is work, and keeping it must not take the place of the person's file
/// without asking them, nor may an undo take theirs away.
#[test]
fn keeping_work_never_writes_over_a_file_of_theirs_in_a_build_folder() {
    let (t, dir, g) = plain("in-a-build");
    put(&dir, &["Cargo.toml", "target/report.md"]);
    put(&dir, &BUILT);
    start_history(&dir, &g, "first").unwrap();
    assert_eq!(saved(&dir), ["Cargo.toml"]);
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    std::fs::create_dir(wt.join("target")).unwrap();
    std::fs::write(wt.join("target/report.md"), "the agent's").unwrap();
    let work = commit_all(&wt, "work", "agent").unwrap().unwrap();
    assert_eq!(saved(&wt), ["Cargo.toml", "target/report.md"]);
    save_folder(&dir, "yours").unwrap();
    let theirs = |when: &str| {
        assert_eq!(
            std::fs::read_to_string(dir.join("target/report.md")).ok(),
            Some("target/report.md\n".to_string()),
            "the person's own file, {when}"
        );
        assert!(BUILT.iter().all(|f| dir.join(f).is_file()), "{when}");
    };
    let none = std::collections::BTreeMap::new();
    // Refused, or kept with theirs in its place: either way their file is as they left it.
    let kept = keep_work(&dir, "main", &work, "keep", &none);
    theirs("after the keep");
    if let Ok(keep) = kept {
        undo_keep(&dir, &keep, "undo").unwrap();
        theirs("after the undo");
    }
}

#[test]
fn a_program_built_in_a_folder_of_the_persons_own_is_judged_by_itself() {
    let (t, dir, g) = plain("inner");
    put(
        &dir,
        &[
            "target/report.md",
            "target/app/Cargo.toml",
            "target/app/target/debug/.fingerprint/a",
            "target/app/target/debug/deps/a",
            // Where cargo was told to build, under a name of its own.
            "target/mt/.rustc_info.json",
            "target/mt/debug/deps/a",
        ],
    );
    start_history(&dir, &g, "first").unwrap();
    let theirs = ["target/app/Cargo.toml", "target/report.md"];
    assert_eq!(saved(&dir), theirs);
    let made = |p: &str| (p.to_string(), Why::Made);
    assert_eq!(left(&dir), [made("target/app/target"), made("target/mt")]);
    // The same in a git project with no ignore rules, for a task's commit.
    let (_t, repo, wt) = repo("inner-git");
    worktree_add(&repo, &wt, "task/t1", "main").unwrap();
    put(&wt, &theirs);
    put(
        &wt.join("target/app"),
        &["target/debug/.fingerprint/a", "target/debug/deps/a"],
    );
    let done = commit_work(&wt, "work", "agent").unwrap();
    assert_eq!(done.left_out, ["target/app/target"]);
    assert_eq!(saved(&wt), ["a.txt", theirs[0], theirs[1]]);
    drop(t);
}

#[test]
fn what_the_system_leaves_in_a_folder_does_not_change_what_it_is_taken_for() {
    let (_t, dir, _) = plain("system");
    let is = |folder: &str| {
        let before = made_by_a_tool(&dir.join(folder));
        put(&dir.join(folder), &[".DS_Store", "._x", "desktop.ini"]);
        assert_eq!(made_by_a_tool(&dir.join(folder)), before, "{folder}");
        before
    };
    put(
        &dir,
        &[
            "py/__pycache__/m.cpython-312.pyc",
            "py/.pytest_cache/v/x",
            "a/target/mt/debug/deps/a",
            "a/target/mt/debug/.fingerprint/a",
            "web/package.json",
            "web/dist/app.js",
            "b/target/plan.key",
            "c/__pycache__/poem.txt",
        ],
    );
    std::fs::create_dir_all(dir.join("d/node_modules")).unwrap();
    for made in ["py/__pycache__", "py/.pytest_cache", "a/target", "web/dist"] {
        assert!(is(made), "{made}");
    }
    for theirs in ["b/target", "c/__pycache__", "d/node_modules"] {
        assert!(!is(theirs), "{theirs}");
    }
}

#[test]
fn a_task_starts_and_the_folder_is_saved_while_what_is_left_out_is_looked_for() {
    let (t, dir, g) = plain("meanwhile");
    put(&dir, &["Cargo.toml", "notes/a.txt"]);
    put(&dir, &BUILT);
    start_history(&dir, &g, "first").unwrap();
    // Lines that a save would write anew: the look leaves them as they are.
    let exclude = g.join("info/exclude");
    std::fs::write(&exclude, "as it was\n").unwrap();
    let wt = t.join("t1");
    let mut asked = 0;
    let now = left_now(&dir, Instant::now() + Duration::from_secs(60), &mut || {
        asked += 1;
        if asked == 2 {
            assert_eq!(std::fs::read_to_string(&exclude).unwrap(), "as it was\n");
            // On a thread of its own, so that waiting for a lock is a failure here and not a test that never ends.
            let (done, over) = std::sync::mpsc::channel();
            let (dir, wt) = (dir.clone(), wt.clone());
            std::thread::spawn(move || {
                put(&dir, &["notes/b.txt"]);
                save_folder(&dir, "yours").unwrap().unwrap();
                worktree_add(&dir, &wt, "task/t1", "main").unwrap();
                let _ = done.send(());
            });
            over.recv_timeout(Duration::from_secs(30))
                .expect("the task's start waited for the look");
        }
        true
    })
    .unwrap();
    assert!(wt.join("notes/b.txt").is_file());
    let paths: Vec<&str> = now.left.iter().map(|l| l.path.as_str()).collect();
    assert_eq!((paths, now.cut), (vec!["node_modules", "target"], false));
    std::fs::write(&exclude, "as it was\n").unwrap();
    left(&dir);
    assert_eq!(std::fs::read_to_string(&exclude).unwrap(), "as it was\n");
}

/// What a save leaves out is what the card says: every file git does not hold is in something named, and each thing
/// named has such a file.
fn said_is_left_out(dir: &Path, want: &[&str]) {
    let said: Vec<String> = left(dir).into_iter().map(|(p, _)| p).collect();
    assert_eq!(said, want);
    let others = split_names(&git(dir, &["ls-files", "-z", "--others"]).unwrap());
    let in_it = |file: &String, p: &String| file == p || file.starts_with(&format!("{p}/"));
    for file in &others {
        assert!(said.iter().any(|p| in_it(file, p)), "{file} is not named");
    }
    for p in &said {
        assert!(others.iter().any(|f| in_it(f, p)), "nothing of {p} is out");
    }
}

/// A folder a tool made in which the history holds a file, with a task's commit in between that takes the folder's line
/// away, since in that task's copy it is no tool's.
#[test]
fn a_tools_folder_the_history_holds_a_file_of_is_left_out_but_for_that_file() {
    for (name, folder) in [("t", "target"), ("n", "node_modules")] {
        let (t, dir, g) = plain(&format!("held-{name}"));
        let (report, mine) = (format!("{folder}/report.md"), format!("{folder}/mine.md"));
        put(&dir, &["Cargo.toml"]);
        put(&dir, &BUILT);
        // A folder of theirs of each name, so that no general line covers the built ones.
        put(&dir, &["own/node_modules/a.txt", "own/target/a.txt"]);
        start_history(&dir, &g, "first").unwrap();
        let mut held = vec![
            "Cargo.toml",
            "own/node_modules/a.txt",
            "own/target/a.txt",
            &report,
        ];
        held.sort();
        let none = std::collections::BTreeMap::new();
        let task = |n: &str| {
            let wt = t.join(n);
            worktree_add(&dir, &wt, &format!("task/{n}"), "main").unwrap();
            wt
        };
        let one = task("t1");
        put(&one, &[&report]);
        let work = commit_all(&one, "one", "agent").unwrap().unwrap();
        save_folder(&dir, "yours").unwrap();
        keep_work(&dir, "main", &work, "keep", &none).unwrap();
        assert_eq!(saved(&dir), held);
        // The person's new file there is left out, and that is said.
        put(&dir, &[&mine]);
        said_is_left_out(&dir, &["node_modules", "target"]);

        let two = task("t2");
        put(&two, &["two.txt"]);
        commit_all(&two, "two", "agent").unwrap().unwrap();
        let line = format!("/{folder}/");
        let lines = || std::fs::read_to_string(g.join("info/exclude")).unwrap();
        assert!(!lines().lines().any(|l| l == line), "gone, as a premise");
        said_is_left_out(&dir, &["node_modules", "target"]);
        std::fs::write(dir.join(&report), "changed by the person").unwrap();
        save_folder(&dir, "yours").unwrap().unwrap();
        assert!(lines().lines().any(|l| l == line));
        assert_eq!(saved(&dir), held, "nothing a tool made came in");
        let of = |at: &Path| git(at, &["show", &format!("HEAD:{report}")]).unwrap();
        assert_eq!(of(&dir), "changed by the person");
        said_is_left_out(&dir, &["node_modules", "target"]);
        assert_eq!(save_folder(&dir, "again").unwrap(), None);

        // Built in a task's copy as well: the same there, and the task is told of the folder.
        let three = task("t3");
        put(&three, &BUILT);
        put(&three, &[&mine]);
        std::fs::write(three.join(&report), "changed by the agent").unwrap();
        commit_all(&two, "nothing new", "agent").unwrap();
        // The other task's commit took the line away: what is there is still no work left over, and only what the
        // history does not hold may be deleted.
        assert_eq!(uncommitted_work(&three).unwrap(), 1, "the report alone");
        let tree = crate::made_again::Tree {
            worktree: &three,
            copy: None,
        };
        let apart = tree.build_output_without_a_rule().unwrap();
        assert!(!apart.iter().any(|l| l.path == folder), "{apart:?}");
        assert!(apart.iter().any(|l| l.path == mine), "{apart:?}");
        let mut seen = Seen::default();
        assert_eq!(
            build_output_of(&three, &mine, &mut seen).as_deref(),
            Some(folder)
        );
        assert_eq!(build_output_of(&three, &report, &mut seen), None);
        let done = commit_work(&three, "three", "agent").unwrap();
        assert_eq!(done.left_out, ["node_modules", "target"]);
        assert_eq!(saved(&three), held);
        assert_eq!(of(&three), "changed by the agent");
        // Taken away by the person, it goes from the history as any file does.
        std::fs::remove_file(dir.join(&report)).unwrap();
        save_folder(&dir, "yours").unwrap().unwrap();
        assert!(!saved(&dir).contains(&report));
    }
}

#[test]
fn a_program_built_at_the_top_of_a_folder_of_theirs_in_the_history_stays_out() {
    let (t, dir, g) = plain("built-later");
    put(&dir, &["Cargo.toml", "target/plan.key"]);
    start_history(&dir, &g, "first").unwrap();
    let held = ["Cargo.toml", "target/plan.key"];
    assert_eq!(saved(&dir), held);
    put(&dir, &BUILT[..3]);
    let wt = t.join("t1");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, &["one.txt"]);
    commit_all(&wt, "one", "agent").unwrap().unwrap();
    std::fs::write(dir.join("target/plan.key"), "a new plan").unwrap();
    put(&dir, &["target/mine.md"]);
    said_is_left_out(&dir, &["target"]);
    save_folder(&dir, "yours").unwrap().unwrap();
    assert_eq!(saved(&dir), held);
    let plan = git(&dir, &["show", "HEAD:target/plan.key"]).unwrap();
    assert_eq!(plan, "a new plan");
    said_is_left_out(&dir, &["target"]);
    // With rules of the folder's own, the folder is named and not each piece of it.
    put(&dir, &["drafts/node_modules/p/package.json"]);
    std::fs::write(dir.join(".gitignore"), "drafts/\n").unwrap();
    assert_eq!(
        left(&dir),
        [
            ("target".to_string(), Why::Made),
            ("drafts".to_string(), Why::Rule)
        ]
    );
}

#[test]
fn a_tools_folder_the_history_holds_all_of_is_not_said_to_be_left_out() {
    let (_t, dir, g) = plain("all-held");
    put(&dir, &["__pycache__/poem.txt", "__pycache__/m.pyc"]);
    start_history(&dir, &g, "first").unwrap();
    std::fs::remove_file(dir.join("__pycache__/poem.txt")).unwrap();
    put(&dir, &["__pycache__/.DS_Store"]);
    assert_eq!(left(&dir), []);
    save_folder(&dir, "yours").unwrap().unwrap();
    assert_eq!(saved(&dir), ["__pycache__/m.pyc"]);
    put(&dir, &["__pycache__/n.pyc"]);
    assert_eq!(left(&dir), [("__pycache__".to_string(), Why::Made)]);
}

/// An update that stops for two versions of a file, in a copy with a build: what it brings into the built folder from
/// the history is in the commit that concludes it, or keeping the work would take it away.
#[test]
fn a_merge_that_brings_a_file_into_a_built_folder_keeps_it() {
    let (t, dir, g) = plain("merge-brings");
    put(&dir, &["Cargo.toml", "menu.txt"]);
    start_history(&dir, &g, "first").unwrap();
    let wt = t.join("t1");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&dir, &["target/report.md"]);
    std::fs::write(dir.join("menu.txt"), "the person's").unwrap();
    save_folder(&dir, "yours").unwrap().unwrap();
    put(&wt, &BUILT);
    std::fs::write(wt.join("menu.txt"), "the agent's").unwrap();
    commit_all(&wt, "work", "agent").unwrap().unwrap();
    assert!(!matches!(
        merge_base_in(&wt, &base, "main", "update").unwrap(),
        Updated::Merged(_)
    ));
    std::fs::write(wt.join("menu.txt"), "both").unwrap();
    commit_work(&wt, "combined", "agent").unwrap();
    assert_eq!(saved(&wt), ["Cargo.toml", "menu.txt", "target/report.md"]);
}

/// The same for the list of what a task changed that a quick check is given.
#[test]
fn a_build_in_a_folder_the_history_holds_a_file_of_is_no_change_of_the_tasks() {
    let (t, dir, g) = plain("view-held");
    put(&dir, &["Cargo.toml", "target/plan.key"]);
    start_history(&dir, &g, "first").unwrap();
    let wt = t.join("t1");
    let base = worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    // Another copy's commit has no line for it.
    commit_work(&wt, "nothing", "agent").unwrap();
    let made = view(&t.join("view"), &wt, &wt, "task/t1", &base, &[]).unwrap();
    put(&wt, &BUILT[..3]);
    put(&wt, &["new.txt"]);
    std::fs::write(wt.join("target/plan.key"), "changed").unwrap();
    let changed = changed_in_view(&made.dir, &wt, &base).unwrap();
    assert_eq!(changed.there, ["new.txt", "target/plan.key"]);
}

#[test]
fn a_look_that_stops_early_says_so() {
    let (_t, dir, g) = plain("early");
    put(&dir, &["a/b/c.txt", "d/e.txt"]);
    start_history(&dir, &g, "first").unwrap();
    let none = left_out_of(&dir, Duration::ZERO).unwrap();
    assert_eq!((none.left, none.cut), (vec![], true));
    let mut more = 3;
    let some = left_now(&dir, Instant::now() + Duration::from_secs(60), &mut || {
        more -= 1;
        more >= 0
    });
    assert!(some.unwrap().cut);
    assert_eq!(left(&dir), []);
    // Git, which is asked where the folder has rules of its own, runs out of time as well.
    put(&dir, &["drafts/old.txt"]);
    std::fs::write(dir.join(".gitignore"), "drafts/\n").unwrap();
    assert!(left_now(&dir, Instant::now(), &mut || true).unwrap().cut);
    assert_eq!(left(&dir), [("drafts".to_string(), Why::Rule)]);
}

#[test]
fn a_rule_of_the_folders_own_and_a_project_inside_it_are_said_too() {
    let (_t, dir, g) = plain("rules");
    put(
        &dir,
        &[
            "brief.txt",
            "drafts/old.txt",
            "keys.txt",
            "~$open.docx",
            "site/index.html",
        ],
    );
    std::fs::write(dir.join(".gitignore"), "drafts/\nkeys.txt\n").unwrap();
    let site = dir.join("site");
    git(&site, &["init", "-q", "-b", "main"]).unwrap();
    commit_all(&site, "site", "test").unwrap().unwrap();
    start_history(&dir, &g, "first").unwrap();
    assert_eq!(
        left(&dir),
        [
            ("drafts".to_string(), Why::Rule),
            ("keys.txt".to_string(), Why::Rule),
            ("site".to_string(), Why::Repository)
        ]
    );
}
