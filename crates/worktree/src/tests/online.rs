//! What the remote branch would bring that is not here (`online.rs`).

use super::remote::behind_by;
use super::*;

const WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// One project and its remote, where work is saved here and online.
struct Both {
    _temp: Temp,
    seed: PathBuf,
    here: PathBuf,
    up: Upstream,
}

impl Both {
    fn new(name: &str) -> Both {
        let (_temp, seed, here, up, _push) = behind_by(name);
        Both {
            _temp,
            seed,
            here,
            up,
        }
    }

    fn here(&self, files: &[(&str, &str)]) -> String {
        save(&self.here, files)
    }

    fn online(&self, files: &[(&str, &str)]) -> String {
        let sha = save(&self.seed, files);
        self.push();
        sha
    }

    fn push(&self) {
        let origin = one_line(&self.here, &["config", "--get", "remote.origin.url"]).unwrap();
        git(&self.seed, &["push", "-q", &origin, "main"]).unwrap();
        fetch_upstream(&self.here, &self.up, WAIT).unwrap();
    }

    /// What it answers, and that asking changed nothing of the project: not a file, a branch, the index or an object.
    fn asked(&self) -> Online {
        let state = || {
            let refs = git(&self.here, &["for-each-ref"]).unwrap();
            let status = git(&self.here, &["status", "--porcelain"]).unwrap();
            let index = std::fs::read(self.here.join(".git/index")).unwrap();
            let objects = git(&self.here, &["count-objects"]).unwrap();
            (refs, status, index, objects)
        };
        let before = state();
        let said = online_brings(&self.here, "main", &self.up).unwrap();
        assert_eq!(before, state());
        said
    }
}

/// Write the files and commit them; an empty text removes the file.
fn save(dir: &Path, files: &[(&str, &str)]) -> String {
    for (name, text) in files {
        if text.is_empty() {
            std::fs::remove_file(dir.join(name)).unwrap();
        } else {
            std::fs::write(dir.join(name), text).unwrap();
        }
    }
    // Named after its place: the same work saved here and online within one second would be one and the same commit.
    commit_all(dir, &format!("in {}", dir.display()), "test")
        .unwrap()
        .unwrap()
}

#[test]
fn a_base_with_nothing_of_its_own_lacks_every_change_online() {
    let p = Both::new("online-plain");
    assert_eq!(p.asked(), Online::Nothing);
    p.online(&[("one.txt", "1\n")]);
    p.online(&[("two.txt", "2\n")]);
    assert_eq!(p.asked(), Online::Changes(2));
}

#[test]
fn work_finished_here_that_came_back_as_other_commits_is_nothing_new() {
    let p = Both::new("online-back");
    p.here(&[("one.txt", "1\n")]);
    p.here(&[("two.txt", "2\n")]);
    p.here(&[("not-sent.txt", "3\n")]);
    // As it was.
    p.online(&[("one.txt", "1\n")]);
    assert_eq!(p.asked(), Online::Nothing);
    // In steps nobody took here, one of them taken back on the way.
    p.online(&[("two.txt", "2, first try\n")]);
    p.online(&[("two.txt", "2\n")]);
    assert_eq!(p.asked(), Online::Nothing);
    // Several as one.
    let p = Both::new("online-squashed");
    p.here(&[("one.txt", "1\n")]);
    p.here(&[("two.txt", "2\n")]);
    p.here(&[("not-sent.txt", "3\n")]);
    p.online(&[("one.txt", "1\n"), ("two.txt", "2\n")]);
    assert_eq!(p.asked(), Online::Nothing);
}

/// Merge `branch` into the branch that is checked out.
fn merge_in_seed(dir: &Path, branch: &str, how: &str) {
    let (user, mail) = ("user.name=t", "user.email=t@localhost");
    git(
        dir,
        &[
            "-c", user, "-c", mail, "merge", "-q", "--no-ff", how, branch,
        ],
    )
    .unwrap();
}

/// As a hosting service merges a pull request: a branch, and a commit that joins it to main.
#[test]
fn a_pull_request_merged_online_is_nothing_new_also_when_later_work_here_changed_its_lines() {
    let p = Both::new("online-request");
    p.here(&[("a.txt", "one\nfrom the task\n")]);
    git(&p.seed, &["checkout", "-q", "-b", "request"]).unwrap();
    save(&p.seed, &[("a.txt", "one\nfrom the task\n")]);
    git(&p.seed, &["checkout", "-q", "main"]).unwrap();
    merge_in_seed(&p.seed, "request", "--no-edit");
    p.push();
    assert_eq!(
        behind_upstream(&p.here, "main", &p.up).unwrap(),
        2,
        "two commits, one change"
    );
    assert_eq!(p.asked(), Online::Nothing);
    p.here(&[("a.txt", "one\nfrom the next task\n")]);
    assert_eq!(p.asked(), Online::Nothing);
    // One that is really new: it alone is counted.
    p.online(&[("new.txt", "new\n")]);
    assert_eq!(p.asked(), Online::Changes(1));
}

#[test]
fn a_change_that_was_taken_back_here_is_missing_here() {
    let p = Both::new("online-taken-back");
    p.here(&[("one.txt", "1\n"), ("two.txt", "2\n")]);
    p.online(&[("one.txt", "1\n"), ("two.txt", "2\n")]);
    assert_eq!(p.asked(), Online::Nothing);
    p.here(&[("one.txt", "")]);
    assert_eq!(p.asked(), Online::Changes(1));
    // Also when what stands beside it was changed further.
    p.here(&[("two.txt", "2, and more\n")]);
    assert_eq!(p.asked(), Online::Changes(1));
}

#[test]
fn the_same_lines_changed_in_two_ways_are_something_new_without_a_number() {
    let p = Both::new("online-clash");
    p.here(&[("a.txt", "mine\n")]);
    p.online(&[("a.txt", "theirs\n")]);
    p.online(&[("new.txt", "new\n")]);
    assert_eq!(p.asked(), Online::Something);
}

/// Other lines of the same file: what is here of it already is told apart from what is not.
#[test]
fn a_file_that_both_changed_is_compared_line_by_line() {
    let p = Both::new("online-lines");
    let text = |first: &str, last: &str| format!("{first}\n\n\n\n\n\n\n\n{last}\n");
    p.online(&[("list.txt", &text("a", "z"))]);
    fast_forward(&p.here, "main", &p.up).unwrap();
    p.here(&[("list.txt", &text("A", "z"))]);
    p.here(&[("list.txt", &text("A", "Z"))]);
    p.online(&[("list.txt", &text("A", "z"))]);
    assert_eq!(p.asked(), Online::Nothing);
    p.online(&[("list.txt", &text("A", "zz"))]);
    assert_eq!(p.asked(), Online::Something);
    p.online(&[("list.txt", &text("A", "Z"))]);
    assert_eq!(p.asked(), Online::Nothing);
}

/// Two requests that change one file, joined online: the merge has a text neither side has, and nothing of its own.
#[test]
fn a_file_that_two_requests_changed_is_joined_online_without_a_change_of_its_own() {
    let p = Both::new("online-joined");
    let text = |a: &str, b: &str| format!("{a}\n\n\n\n\n\n\n\n{b}\n");
    p.online(&[("list.txt", &text("a", "z"))]);
    fast_forward(&p.here, "main", &p.up).unwrap();
    p.here(&[("list.txt", &text("A", "z"))]);
    p.here(&[("list.txt", &text("A", "Z"))]);
    p.here(&[("list.txt", &text("A, and more", "Z"))]);
    git(&p.seed, &["checkout", "-q", "-b", "request"]).unwrap();
    save(&p.seed, &[("list.txt", &text("a", "Z"))]);
    git(&p.seed, &["checkout", "-q", "main"]).unwrap();
    save(&p.seed, &[("list.txt", &text("A", "z"))]);
    merge_in_seed(&p.seed, "request", "--no-edit");
    p.push();
    assert_eq!(p.asked(), Online::Nothing);
}

/// No line of it can be compared: the same file is the same, another one is told, and a later one here is not missed.
#[test]
fn a_picture_is_compared_as_a_whole() {
    let p = Both::new("online-picture");
    p.online(&[("logo.png", "\0first")]);
    fast_forward(&p.here, "main", &p.up).unwrap();
    p.here(&[("logo.png", "\0second")]);
    p.online(&[("logo.png", "\0second")]);
    assert_eq!(p.asked(), Online::Nothing);
    p.here(&[("logo.png", "\0third")]);
    assert_eq!(p.asked(), Online::Nothing);
    p.online(&[("logo.png", "\0another")]);
    assert_eq!(p.asked(), Online::Something);
}

#[test]
fn a_change_made_in_a_merge_itself_is_not_passed_over() {
    let p = Both::new("online-evil");
    p.here(&[("one.txt", "1\n")]);
    p.here(&[("one.txt", "1, and more\n")]);
    git(&p.seed, &["checkout", "-q", "-b", "side"]).unwrap();
    save(&p.seed, &[("one.txt", "1\n")]);
    git(&p.seed, &["checkout", "-q", "main"]).unwrap();
    merge_in_seed(&p.seed, "side", "--no-commit");
    p.online(&[("only-in-the-merge.txt", "3\n")]);
    assert_eq!(p.asked(), Online::Something);
}

#[test]
fn a_change_taken_back_here_is_missing_also_with_other_work_in_its_place() {
    let p = Both::new("online-replaced");
    p.here(&[("a.py", "top\n")]);
    p.online(&[("a.py", "top\n")]);
    p.here(&[("a.py", "top\ndef f(): pass\n")]);
    p.online(&[("a.py", "top\ndef f(): pass\n")]);
    p.here(&[("a.py", "top\n")]);
    assert_eq!(p.asked(), Online::Changes(1));
    p.here(&[("a.py", "top\ndef g(): pass\n")]);
    assert_eq!(p.asked(), Online::Something);
}

#[test]
fn a_change_of_which_half_was_taken_back_in_the_same_file_is_missing() {
    let p = Both::new("online-half");
    let text = |a: &str, b: &str| format!("{a}\n1\n2\n3\n4\n5\n6\n7\n8\n9\n{b}\n");
    p.here(&[("a.txt", &text("x", "y"))]);
    p.online(&[("a.txt", &text("x", "y"))]);
    p.here(&[("a.txt", &text("x1", "y1"))]);
    p.online(&[("a.txt", &text("x1", "y1"))]);
    p.here(&[("a.txt", &text("x2", "y"))]);
    assert_eq!(p.asked(), Online::Changes(1));
}

/// White space counts: in some languages another indent is another program.
#[test]
fn a_line_that_differs_only_in_its_indent_is_another_line() {
    let p = Both::new("online-indent");
    let start = "for x in y:\n    a()\n";
    p.here(&[("a.py", start)]);
    p.online(&[("a.py", start)]);
    p.here(&[("a.py", &format!("{start}save()\n"))]);
    p.online(&[("a.py", &format!("{start}    save()\n"))]);
    assert_eq!(p.asked(), Online::Something);
}

#[test]
fn a_file_made_runnable_online_is_something_new() {
    use std::os::unix::fs::PermissionsExt;
    let p = Both::new("online-runnable");
    p.here(&[("a.sh", "one\n")]);
    p.online(&[("a.sh", "one\n")]);
    p.here(&[("a.sh", "two\n")]);
    let run = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(p.seed.join("a.sh"), run).unwrap();
    p.online(&[("a.sh", "two\n")]);
    assert_eq!(p.asked(), Online::Something);
    p.here(&[("a.sh", "three\n")]);
    assert_eq!(p.asked(), Online::Something);
}

/// Each file that both sides changed costs git a few starts: past a number of them it is not told any more, and never
/// taken for nothing.
#[test]
fn more_files_than_are_merged_are_something() {
    for (files, said) in [(20, Online::Nothing), (120, Online::Something)] {
        let p = Both::new(&format!("online-many-{files}"));
        // The first line of every file is another one here all along, so each has to be merged to tell.
        for (online, first, last) in [
            (false, "a", "b"),
            (true, "a", "b"),
            (false, "mine", "b"),
            (false, "mine", "b2"),
            (true, "a", "b2"),
            (false, "mine", "b3"),
        ] {
            let text = format!("{first}\n1\n2\n3\n4\n5\n6\n{last}\n");
            let names: Vec<String> = (0..files).map(|n| format!("{n}.txt")).collect();
            let all: Vec<(&str, &str)> = names.iter().map(|n| (&n[..], &text[..])).collect();
            if online {
                p.online(&all);
            } else {
                p.here(&all);
            }
        }
        assert_eq!(p.asked(), said);
    }
}

/// A change that was here and was taken back is new again, also among more files than are merged.
#[test]
fn one_taken_back_among_more_files_than_are_merged_is_new() {
    let p = Both::new("online-back-many");
    let text = |first: &str, last: &str| format!("{first}\n1\n2\n3\n4\n5\n6\n{last}\n");
    let names: Vec<String> = (0..300).map(|n| format!("{n}.txt")).collect();
    let all = |t: &str, g: &str, online: bool| {
        let mut v: Vec<(&str, &str)> = names.iter().map(|n| (&n[..], t)).collect();
        v.push(("g.txt", g));
        if online {
            p.online(&v);
        } else {
            p.here(&v);
        }
    };
    let (start, taken) = (text("a", "b"), text("a", "b2"));
    all(&start, &start, false);
    all(&start, &start, true);
    all(&taken, &taken, false);
    all(&taken, &taken, true);
    // The other files get work of their own here; in g.txt the change is taken back, and it gets work of its own too.
    let own = text("mine", "b2");
    let back = text("mine", "b");
    all(&own, &back, false);
    assert_ne!(p.asked(), Online::Nothing);
}
