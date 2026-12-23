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

    /// What it answers, and that asking changed nothing of the project: not a file, a branch or the index.
    fn asked(&self) -> Online {
        let state = || {
            let refs = git(&self.here, &["for-each-ref"]).unwrap();
            let status = git(&self.here, &["status", "--porcelain"]).unwrap();
            let index = std::fs::read(self.here.join(".git/index")).unwrap();
            (refs, status, index)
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
