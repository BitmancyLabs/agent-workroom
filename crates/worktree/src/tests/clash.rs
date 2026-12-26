//! Files both sides of a merge changed: which are settled, and that no side's version goes without being settled.

use super::*;
use std::collections::BTreeMap;

/// Not text to git.
const START: &[u8] = b"PK\0start";
const OURS: &[u8] = b"PK\0the task's";
const THEIRS: &[u8] = b"PK\0the project's";

/// A task and its project, which started from the same files.
struct Two {
    _temp: Temp,
    dir: PathBuf,
    wt: PathBuf,
}

fn put(dir: &Path, files: &[(&str, Option<&[u8]>)]) {
    for (name, bytes) in files {
        let at = dir.join(name);
        match bytes {
            Some(b) => {
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                std::fs::write(at, b).unwrap();
            }
            None => std::fs::remove_file(at).unwrap(),
        }
    }
}

type Files<'a> = &'a [(&'a str, Option<&'a [u8]>)];

/// Both changed as told, and the project brought into the task.
fn updated(name: &str, start: Files, task: Files, project: Files) -> (Two, Updated) {
    let (temp, dir, wt) = repo(name);
    put(&dir, start);
    commit_all(&dir, "start", "test").unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, task);
    commit_all(&wt, "task", "agent").unwrap().unwrap();
    put(&dir, project);
    commit_all(&dir, "project", "test").unwrap().unwrap();
    let got = merge_base_in(&wt, "", "main", "Update").unwrap();
    let two = Two {
        _temp: temp,
        dir,
        wt,
    };
    (two, got)
}

impl Two {
    fn has(&self, file: &str) -> Option<Vec<u8>> {
        std::fs::read(self.wt.join(file)).ok()
    }
    fn open(&self) -> Vec<String> {
        let all = unsettled(&self.wt).unwrap();
        all.into_iter().map(|c| c.file).collect()
    }
}

fn changed_by_both(name: &str) -> Two {
    let (t, got) = updated(
        name,
        &[("offer.docx", Some(START))],
        &[("offer.docx", Some(OURS))],
        &[("offer.docx", Some(THEIRS))],
    );
    assert_eq!(got, Updated::Conflicts(vec!["offer.docx".into()]));
    t
}

#[test]
fn a_document_left_alone_is_not_settled_and_no_commit_is_made_of_it() {
    let t = changed_by_both("clash-left");
    let c = &unsettled(&t.wt).unwrap()[0];
    assert!(!c.marks && c.both_have_it());
    for (side, bytes) in [
        (Side::Start, START),
        (Side::Here, OURS),
        (Side::Incoming, THEIRS),
    ] {
        let v = c.side(side).unwrap();
        assert_eq!(super::super::read(&t.wt, v, 100).unwrap().0, bytes);
        assert_eq!(super::super::read(&t.wt, v, 2).unwrap().0, &bytes[..2]);
        let out = t.dir.join("out");
        write_version(&t.wt, v, &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), bytes);
    }
    assert!(!is_combined(&t.wt, c));
    let why = commit_all(&t.wt, "end of the turn", "agent").unwrap_err();
    assert!(why.contains("offer.docx"), "{why}");
    // Neither side's version, nor the one before both, written there again, is the two combined. Nor is none.
    for same in [THEIRS, OURS, START] {
        put(&t.wt, &[("offer.docx", Some(same))]);
        assert!(!is_combined(&t.wt, c));
    }
    put(&t.wt, &[("offer.docx", None)]);
    assert!(!is_combined(&t.wt, c));
    assert!(commit_all(&t.wt, "removed", "agent").is_err());
    assert_eq!(t.open(), ["offer.docx"], "and the versions are there still");
}

#[test]
fn a_document_made_of_both_is_settled_once_it_is_taken() {
    let t = changed_by_both("clash-both");
    put(&t.wt, &[("offer.docx", Some(b"PK\0of both"))]);
    let c = unsettled(&t.wt).unwrap().remove(0);
    assert!(is_combined(&t.wt, &c));
    assert!(
        commit_all(&t.wt, "early", "agent").is_err(),
        "not taken yet"
    );
    accept(&t.wt, "offer.docx").unwrap();
    assert!(t.open().is_empty());
    commit_all(&t.wt, "combined", "agent").unwrap().unwrap();
    assert!(merge_head(&t.wt).is_none());
    assert_eq!(t.has("offer.docx").unwrap(), b"PK\0of both");
}

#[test]
fn a_person_settles_a_document_of_an_update() {
    let label = "from Winter prices";
    for (choice, stays, beside) in [
        (Choice::Mine, THEIRS, None),
        (Choice::Agents, OURS, None),
        (Choice::Both(label.into()), THEIRS, Some(OURS)),
    ] {
        let t = changed_by_both(&format!("clash-chosen-{}", beside.is_some()));
        // What a turn that was cut left there does not count.
        put(&t.wt, &[("offer.docx", Some(b"PK\0half"))]);
        let name = settle_update(&t.wt, "offer.docx", &choice).unwrap();
        assert_eq!(t.has("offer.docx").unwrap(), stays, "{choice:?}");
        let copy = "offer (from Winter prices).docx";
        assert_eq!(name.as_deref(), beside.map(|_| copy));
        assert_eq!(t.has(copy).as_deref(), beside);
        assert!(settle_update(&t.wt, "offer.docx", &choice).is_err());
        commit_all(&t.wt, "chosen", "agent").unwrap().unwrap();
        assert_eq!(uncommitted(&t.wt).unwrap(), 0);
    }
}

#[test]
fn one_side_removed_what_the_other_changed() {
    // Text too: git leaves the changed version there, with no marks.
    for task_removed in [true, false] {
        let gone: Files = &[("a.txt", None)];
        let changed: Files = &[("a.txt", Some(b"changed\n"))];
        let (task, project) = if task_removed {
            (gone, changed)
        } else {
            (changed, gone)
        };
        for (choice, there) in [
            (Choice::Mine, task_removed),
            (Choice::Agents, !task_removed),
            (Choice::Both("x".into()), true),
        ] {
            let (t, _) = updated("clash-removed", &[], task, project);
            let c = unsettled(&t.wt).unwrap().remove(0);
            assert!(!c.both_have_it() && !c.marks);
            assert_eq!(c.here.is_none(), task_removed);
            assert!(commit_all(&t.wt, "left", "agent").is_err());
            assert_eq!(settle_update(&t.wt, "a.txt", &choice).unwrap(), None);
            assert_eq!(t.has("a.txt").is_some(), there, "{choice:?} {task_removed}");
            commit_all(&t.wt, "chosen", "agent").unwrap().unwrap();
        }
    }
}

#[test]
fn both_added_a_picture_of_one_name() {
    let (t, _) = updated(
        "clash-added",
        &[],
        &[("logo.png", Some(OURS))],
        &[("logo.png", Some(THEIRS))],
    );
    let c = unsettled(&t.wt).unwrap().remove(0);
    assert!(c.start.is_none() && c.both_have_it());
}

#[test]
fn text_and_a_document_clash_in_one_update() {
    let (t, got) = updated(
        "clash-mixed",
        &[("offer.docx", Some(START))],
        &[("offer.docx", Some(OURS)), ("a.txt", Some(b"task\n"))],
        &[("offer.docx", Some(THEIRS)), ("a.txt", Some(b"project\n"))],
    );
    assert_eq!(
        got,
        Updated::Conflicts(vec!["a.txt".into(), "offer.docx".into()])
    );
    assert_eq!(t.open(), ["offer.docx"]);
    assert!(has_marks(&t.wt.join("a.txt")));
    assert!(clashes(&t.wt).unwrap()[0].marks);
}

/// An agent may take out most of the marks and forget one line.
#[test]
fn one_line_of_the_marks_left_is_seen_and_a_files_own_line_is_not_one() {
    let own = |s: &str| format!("Heading\n=======\n{s}\n").into_bytes();
    let (start, task, project) = (own("start"), own("task"), own("project"));
    let (t, _) = updated(
        "clash-one-mark",
        &[("a.txt", Some(b"start\n")), ("b.md", Some(&start))],
        &[("a.txt", Some(b"task\n")), ("b.md", Some(&task))],
        &[("a.txt", Some(b"project\n")), ("b.md", Some(&project))],
    );
    assert_eq!(still_marked(&t.wt).unwrap(), ["a.txt", "b.md"]);
    put(&t.wt, &[("b.md", Some(&own("task and project")))]);
    for line in ["<<<<<<< HEAD", "=======", ">>>>>>> main"] {
        put(
            &t.wt,
            &[("a.txt", Some(format!("both\n{line}\n").as_bytes()))],
        );
        assert_eq!(still_marked(&t.wt).unwrap(), ["a.txt"], "{line}");
    }
    put(&t.wt, &[("a.txt", Some(b"both\n"))]);
    assert!(still_marked(&t.wt).unwrap().is_empty());
    // Taken, it is not among the open ones any more, and the merge goes on for the other.
    accept(&t.wt, "a.txt").unwrap();
    let left = marked_by_git(&t.wt).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].file, "b.md");
}

/// The project may say a text file is not joined by its lines.
#[test]
fn text_the_project_does_not_let_git_join_counts_as_a_document() {
    let (t, _) = updated(
        "clash-attr",
        &[(".gitattributes", Some(b"*.lock -merge\n"))],
        &[("x.lock", Some(b"task\n"))],
        &[("x.lock", Some(b"project\n"))],
    );
    assert_eq!(t.open(), ["x.lock"]);
}

/// Git gives both new names one side's content: each has to have its own side's.
#[test]
fn a_document_each_side_gave_another_name_keeps_both() {
    let long = |s: &str| [START, &[b'x'; 4000], s.as_bytes()].concat();
    let (start, ours, theirs) = (long("0"), long("task"), long("project"));
    let (t, got) = updated(
        "clash-renamed",
        &[("offer.docx", Some(&start))],
        &[("offer.docx", None), ("winter.docx", Some(&ours))],
        &[("offer.docx", None), ("spring.docx", Some(&theirs))],
    );
    assert!(matches!(got, Updated::Merged(_)), "{got:?}");
    assert_eq!(t.has("winter.docx").unwrap(), ours);
    assert_eq!(t.has("spring.docx").unwrap(), theirs);
    assert!(t.has("offer.docx").is_none() && uncommitted(&t.wt).unwrap() == 0);
}

/// A file put back for a sign-in token in it is put back as the merge has it, never as this side alone has it.
#[test]
fn a_file_put_back_in_a_merge_stays_unsettled() {
    let (t, _) = updated(
        "clash-put-back",
        &[("offer.docx", Some(START)), ("b.txt", Some(b"1\n2\n3\n"))],
        &[
            ("offer.docx", Some(OURS)),
            ("a.txt", Some(b"task\n")),
            ("b.txt", Some(b"1\n2\ntask\n")),
        ],
        &[
            ("offer.docx", Some(THEIRS)),
            ("a.txt", Some(b"project\n")),
            ("b.txt", Some(b"project\n2\n3\n")),
        ],
    );
    let joined = t.has("b.txt").unwrap();
    for f in ["offer.docx", "a.txt", "b.txt", "new.txt"] {
        put(&t.wt, &[(f, Some(b"a token"))]);
        restore_path(&t.wt, f).unwrap();
    }
    assert_eq!(t.open(), ["offer.docx"]);
    assert_eq!(t.has("offer.docx").unwrap(), OURS);
    assert!(has_marks(&t.wt.join("a.txt")));
    assert_eq!(t.has("b.txt").unwrap(), joined, "both sides' lines");
    assert!(t.has("new.txt").is_none());
}

#[test]
fn the_changes_to_a_file_name_their_commits() {
    let t = changed_by_both("clash-who");
    let tip = head_of(&t.dir, "main").unwrap();
    let start = parted_at(&t.wt, "HEAD", "MERGE_HEAD").unwrap();
    let got = changes_to(&t.dir, &start, &tip, "offer.docx").unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(
        (got[0].commit.as_str(), got[0].message.as_str()),
        (tip.as_str(), "project")
    );
    assert!(!got[0].joined && got[0].email.contains('@'));
    assert!(changes_to(&t.dir, &start, &tip, "a.txt")
        .unwrap()
        .is_empty());
    let v = version_at(&t.dir, &tip, "offer.docx").unwrap();
    assert_eq!(super::super::read(&t.dir, &v, 100).unwrap().0, THEIRS);
    assert!(version_at(&t.dir, &tip, "none.docx").is_none());
}

/// The same choices in a made file's join, where a plain folder's person chose for a document.
#[test]
fn a_join_for_a_plain_folder_names_the_versions() {
    let t = changed_by_both("clash-join");
    let (tip, work) = (head_of(&t.dir, "main").unwrap(), head(&t.wt).unwrap());
    let sides = Sides {
        repo: &t.dir,
        was: "",
        base: "main",
        tip: &tip,
        work: &work,
        made: &[],
    };
    let side = t.dir.with_file_name("side");
    let got = join(&sides, Join::Keep, &side, &[], &BTreeMap::new()).unwrap();
    let Joined::Clash(all) = got else {
        panic!("{got:?}");
    };
    let here = all[0].side(Side::Here).unwrap();
    assert_eq!(super::super::read(&t.dir, here, 100).unwrap().0, THEIRS);
    drop_join(&t.dir, &side);
}

#[test]
fn many_versions_are_read_in_one_go_each_whole_or_not_at_all() {
    let (_temp, dir, _wt) = repo("clash-read-each");
    let long = vec![b'x'; 200_000];
    let mut files: Vec<(String, Vec<u8>)> = (0..2000)
        .map(|n| (format!("{n}.md"), format!("file {n}\nmore").into_bytes()))
        .collect();
    files.push(("empty.md".into(), Vec::new()));
    files.push(("binary.docx".into(), START.to_vec()));
    files.push(("long.md".into(), long.clone()));
    for (name, bytes) in &files {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    let before = git(&dir, &["rev-parse", "HEAD"]).unwrap();
    commit_all(&dir, "many", "test").unwrap();
    let mut came = came(&dir, before.trim(), "HEAD").unwrap();
    came.sort_by_key(|c| files.iter().position(|(f, _)| *f == c.file));
    assert_eq!(came.len(), files.len());
    let none = Version::kept_as(&"1".repeat(came[0].now.object.len())).unwrap();
    let mut versions: Vec<&Version> = came.iter().map(|c| &c.now).collect();
    versions.insert(1, &none);
    let read = |max: usize| {
        let mut got: Vec<Option<Vec<u8>>> = Vec::new();
        read_each(&dir, &versions, max, |n, bytes| {
            assert_eq!(n, got.len());
            got.push(bytes.map(<[u8]>::to_vec));
        })
        .unwrap();
        assert_eq!(got.len(), versions.len());
        assert_eq!(got.remove(1), None);
        got
    };
    for ((_, bytes), got) in files.iter().zip(read(1 << 20)) {
        assert_eq!(got.as_ref(), Some(bytes));
    }
    // One that is too long is passed over, and the ones after it are still right.
    versions.push(versions[0]);
    let read = |max: usize| {
        let mut got = Vec::new();
        read_each(&dir, &versions, max, |_, b| got.push(b.map(<[u8]>::to_vec))).unwrap();
        got
    };
    let got = read(1000);
    assert_eq!(got[got.len() - 2], None);
    assert_eq!(got[got.len() - 1].as_ref(), Some(&files[0].1));
}

/// Work of a merge that is not combined is saved on a branch beside the task's: what it holds, and that nothing of the
/// copy, its index, its merge and its branch is another after.
#[test]
fn what_is_not_combined_is_saved_beside_the_branch_and_the_merge_stays_as_it_was() {
    let start: Files = &[
        ("a.txt", Some(b"one\n")),
        ("gone.txt", Some(b"x\n")),
        ("offer.docx", Some(START)),
    ];
    let (t, _) = updated(
        "beside",
        start,
        &[("a.txt", Some(b"task\n")), ("offer.docx", Some(OURS))],
        &[
            ("a.txt", Some(b"project\n")),
            ("offer.docx", Some(THEIRS)),
            ("new.txt", Some(b"theirs alone\n")),
        ],
    );
    let built = "__pycache__/m.cpython-311.pyc";
    put(
        &t.wt,
        &[
            ("o.txt", Some(b"more\n")),
            ("gone.txt", None),
            (built, Some(b"b")),
        ],
    );
    let look = || {
        (
            git(&t.wt, &["ls-files", "--stage"]),
            merge_head(&t.wt),
            unmerged(&t.wt),
            head(&t.wt),
            t.has("a.txt"),
        )
    };
    let was = look();
    let saved = save_beside(&t.wt, "t1-offer", "T1: at discard")
        .unwrap()
        .unwrap();
    assert!(look() == was);
    assert_eq!(saved.open, ["a.txt", "offer.docx"]);
    let files: Vec<_> = saved
        .files
        .iter()
        .map(|(there, f)| (*there, &**f))
        .collect();
    assert_eq!(
        files,
        [
            (true, "a.txt"),
            (false, "gone.txt"),
            (true, "o.txt"),
            (true, "offer.docx")
        ]
    );
    let at = |file: &str| blob_at(&t.dir, &saved.branch, file, 1000).map(|b| b.0);
    for file in ["a.txt", "o.txt", "offer.docx", "new.txt", "gone.txt"] {
        assert_eq!(at(file), t.has(file), "{file}");
    }
    assert_eq!(at(built), None);
    assert_eq!(parent(&t.dir, &saved.branch), was.3.clone().ok());
    let said = message_of(&t.dir, &saved.branch).unwrap();
    assert_eq!(
        said.trim(),
        "T1: at discard\n\nNot combined yet: a.txt, offer.docx"
    );
    // The same once more is there once. A branch of that name with something else is never written over.
    let again = save_beside(&t.wt, "t1-offer", "T1: at discard")
        .unwrap()
        .unwrap();
    assert_eq!(again.branch, saved.branch);
    git(&t.dir, &["branch", "-f", &saved.branch, "main"]).unwrap();
    save_beside(&t.wt, "t1-offer", "T1: at discard").unwrap_err();
}

/// Where all that lies there is on the branch already, nothing is saved.
#[test]
fn a_copy_as_its_branch_has_it_is_not_saved_beside_it() {
    let (t, _) = updated(
        "beside-same",
        &[("offer.docx", Some(START))],
        &[("offer.docx", Some(OURS))],
        &[("offer.docx", Some(THEIRS))],
    );
    assert_eq!(t.open(), ["offer.docx"]);
    assert!(save_beside(&t.wt, "t1", "x").unwrap().is_none());
}
