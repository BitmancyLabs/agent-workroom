//! Files a command writes, when two lines of work that both changed them come together (`made.rs`).

use super::*;
use std::collections::BTreeMap;

fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap_or_else(|_| "(none)".into())
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

fn save(dir: &Path, message: &str, who: &str) -> String {
    commit_all(dir, message, who).unwrap().unwrap()
}

/// A project with two sources and `out/all.txt` made of both, a task that changed the first, and a base that has
/// changed the second since. The made file is one line, so it always clashes.
struct Two {
    _temp: Temp,
    dir: PathBuf,
    wt: PathBuf,
    side: PathBuf,
    was: String,
    tip: String,
    work: String,
    made: Vec<String>,
}

fn two(name: &str) -> Two {
    let (temp, dir, wt) = repo(name);
    std::fs::create_dir(dir.join("out")).unwrap();
    write(&dir, "b.txt", "one\n");
    write(&dir, "both.txt", "one\n");
    write(&dir, "out/all.txt", "one one\n");
    let was = save(&dir, "sources", "test");
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    write(&wt, "a.txt", "two\n");
    write(&wt, "out/all.txt", "two one\n");
    let work = save(&wt, "the task's", "agent");
    write(&dir, "b.txt", "two\n");
    write(&dir, "out/all.txt", "one two\n");
    let tip = save(&dir, "the base's", "test");
    Two {
        side: temp.join("side"),
        _temp: temp,
        dir,
        wt,
        was,
        tip,
        work,
        made: vec!["out".into()],
    }
}

impl Two {
    fn sides(&self) -> Sides<'_> {
        Sides {
            repo: &self.dir,
            was: &self.was,
            base: "main",
            tip: &self.tip,
            work: &self.work,
            made: &self.made,
        }
    }

    fn join(&self, how: Join) -> Joined {
        join(&self.sides(), how, &self.side, &[], &BTreeMap::new()).unwrap()
    }

    /// What the command does: the made file from both sources.
    fn make(&self) {
        let all = format!(
            "{} {}\n",
            read(&self.side, "a.txt").trim(),
            read(&self.side, "b.txt").trim()
        );
        write(&self.side, "out/all.txt", &all);
    }

    fn clean(&self) -> bool {
        head_of(&self.dir, "main").unwrap() == self.tip
            && head(&self.wt).unwrap() == self.work
            && uncommitted(&self.dir).unwrap() == 0
            && uncommitted(&self.wt).unwrap() == 0
            && in_progress(&self.wt).is_none()
    }
}

#[test]
fn a_made_path_is_the_file_or_what_is_in_the_folder() {
    let made = vec!["web/ui.js".to_string(), "out".to_string()];
    assert!(is_made(&made, "web/ui.js"));
    assert!(is_made(&made, "out/deep/x"));
    for no in ["web/ui.js2", "outer/x", "x/out/y", "web"] {
        assert!(!is_made(&made, no), "{no}");
    }
}

#[test]
fn both_sides_count_as_changing_made_files_only_when_both_did() {
    let t = two("made-both");
    assert_eq!(
        t.sides().both_made().unwrap(),
        Some(vec!["out/all.txt".to_string()])
    );
    let none = vec!["elsewhere".to_string()];
    let mut s = t.sides();
    s.made = &none;
    assert_eq!(s.both_made().unwrap(), None);
    // One side only: the base before it changed anything.
    let mut s = t.sides();
    s.tip = &t.was;
    assert_eq!(s.both_made().unwrap(), None);
}

#[test]
fn an_update_takes_the_made_file_from_the_command_and_moves_the_branch_once() {
    let t = two("made-update");
    assert_eq!(
        t.join(Join::Update),
        Joined::Ready(vec!["out/all.txt".into()])
    );
    assert_eq!(read(&t.side, "out/all.txt"), "one two\n", "the base's");
    t.make();
    write(&t.side, "b.txt", "the command's\n");
    write(&t.side, "stray.txt", "x\n");
    let wrote = take_made(&t.side, &t.made).unwrap();
    assert_eq!(wrote.made, ["out/all.txt"]);
    assert_eq!(wrote.left_out, ["b.txt", "stray.txt"]);
    let to = conclude(&t.sides(), Join::Update, &t.side, "Update").unwrap();
    assert!(t.clean(), "nothing moved before the last step");
    forward(&t.wt, &t.work, &to).unwrap();
    drop_join(&t.dir, &t.side);
    assert!(!t.side.exists());
    assert_eq!(head(&t.wt).unwrap(), to);
    assert_eq!(read(&t.wt, "out/all.txt"), "two two\n");
    assert_eq!(read(&t.wt, "b.txt"), "two\n");
    assert_eq!(read(&t.wt, "stray.txt"), "(none)");
    assert!(is_ancestor(&t.dir, &t.tip, &to).unwrap());
    assert!(forward(&t.wt, &t.work, &to).is_err(), "it moved since");
}

#[test]
fn a_finish_is_one_commit_on_the_base_with_the_agent_named() {
    let t = two("made-finish");
    assert_eq!(
        t.join(Join::Finish),
        Joined::Ready(vec!["out/all.txt".into()])
    );
    t.make();
    take_made(&t.side, &t.made).unwrap();
    let to = conclude(&t.sides(), Join::Finish, &t.side, "Finish it").unwrap();
    assert!(t.clean());
    finish_forward(&t.dir, "main", &t.tip, &to, "finish again").unwrap();
    drop_join(&t.dir, &t.side);
    assert_eq!(read(&t.dir, "out/all.txt"), "two two\n");
    assert_eq!(read(&t.dir, "a.txt"), "two\n");
    assert_eq!(parent(&t.dir, "HEAD").unwrap(), t.tip);
    assert_eq!(commits_between(&t.dir, &t.tip, &to).unwrap(), 1);
    let said = one_line(&t.dir, &["log", "-1", "--format=%B"]).unwrap();
    let named = "Finish it\n\nCo-Authored-By: Agent <";
    assert!(said.starts_with(named), "{said}");
    assert_eq!(uncommitted(&t.dir).unwrap(), 0);
}

#[test]
fn a_finish_is_refused_over_an_edit_in_the_way_and_when_the_base_moved() {
    let t = two("made-way");
    t.join(Join::Finish);
    t.make();
    take_made(&t.side, &t.made).unwrap();
    let to = conclude(&t.sides(), Join::Finish, &t.side, "Finish it").unwrap();
    write(&t.dir, "a.txt", "the person's\n");
    let no = finish_forward(&t.dir, "main", &t.tip, &to, "finish again").unwrap_err();
    assert!(no.words("t", "main").contains("a.txt"));
    assert_eq!(read(&t.dir, "a.txt"), "the person's\n");
    save(&t.dir, "the person's", "test");
    assert!(finish_forward(&t.dir, "main", &t.tip, &to, "finish again").is_err());
    assert_eq!(read(&t.dir, "a.txt"), "the person's\n");
}

#[test]
fn a_clash_in_another_file_names_only_that_one() {
    let mut t = two("made-other");
    write(&t.wt, "both.txt", "the task's\n");
    t.work = save(&t.wt, "more", "agent");
    write(&t.dir, "both.txt", "the base's\n");
    t.tip = save(&t.dir, "more", "test");
    for how in [Join::Update, Join::Finish, Join::Keep] {
        let Joined::Clash(all) = t.join(how) else {
            panic!("no clash");
        };
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].file, "both.txt");
        drop_join(&t.dir, &t.side);
    }
    assert!(t.clean());
    // A plain folder's person chose for it.
    let choices = BTreeMap::from([("both.txt".to_string(), Choice::Agents)]);
    assert_eq!(
        join(&t.sides(), Join::Keep, &t.side, &[], &choices).unwrap(),
        Joined::Ready(vec!["out/all.txt".into()])
    );
    assert_eq!(read(&t.side, "both.txt"), "the task's\n");
    drop_join(&t.dir, &t.side);
    // As a merge the agent is asked to conclude: the made file is settled, the other is left marked.
    let Updated::Conflicts(all) = merge_base_in(&t.wt, &t.was, "main", "Update").unwrap() else {
        panic!("no clash");
    };
    assert_eq!(all, ["both.txt", "out/all.txt"]);
    assert_eq!(
        settle_made(&t.wt, &t.made).unwrap(),
        (vec!["out/all.txt".into()], vec!["both.txt".into()])
    );
    assert_eq!(unmerged(&t.wt).unwrap(), ["both.txt"]);
    assert_eq!(read(&t.wt, "out/all.txt"), "one two\n");
}

#[test]
fn a_made_file_the_base_removed_can_be_written_again() {
    let mut t = two("made-gone");
    std::fs::remove_file(t.dir.join("out/all.txt")).unwrap();
    t.tip = save(&t.dir, "gone", "test");
    assert_eq!(
        t.join(Join::Update),
        Joined::Ready(vec!["out/all.txt".into()])
    );
    assert_eq!(read(&t.side, "out/all.txt"), "(none)");
    std::fs::create_dir_all(t.side.join("out")).unwrap();
    t.make();
    assert_eq!(
        take_made(&t.side, &t.made).unwrap().made,
        ["out/all.txt"],
        "new, not tracked, and taken"
    );
}

/// After the agent combined the rest the base is in the branch already: the command's result is a commit by itself,
/// and none when it wrote what was there.
#[test]
fn an_update_with_nothing_to_merge_commits_only_what_was_written() {
    let mut t = two("made-after");
    t.tip = t.was.clone();
    let at = t.work.clone();
    let taken = vec!["out/all.txt".to_string()];
    let ready = || join(&t.sides(), Join::Update, &t.side, &[], &BTreeMap::new());
    assert_eq!(ready().unwrap(), Joined::Ready(vec![]));
    assert_eq!(
        conclude(&t.sides(), Join::Update, &t.side, "Same").unwrap(),
        at
    );
    write(&t.side, "out/all.txt", "again\n");
    assert_eq!(take_made(&t.side, &t.made).unwrap().made, taken);
    let to = conclude(&t.sides(), Join::Update, &t.side, "Written").unwrap();
    assert_ne!(to, at);
    forward(&t.wt, &at, &to).unwrap();
    assert_eq!(read(&t.wt, "out/all.txt"), "again\n");
    // Or into the turn's own commit, which stays the agent's.
    assert_eq!(amend(&t.side).unwrap(), to, "nothing new");
    write(&t.side, "out/all.txt", "once more\n");
    take_made(&t.side, &t.made).unwrap();
    let into = amend(&t.side).unwrap();
    assert_eq!(parent(&t.wt, &into).unwrap(), at);
    forward(&t.wt, &to, &into).unwrap();
    assert_eq!(read(&t.wt, "out/all.txt"), "once more\n");
}
