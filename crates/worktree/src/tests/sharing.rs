//! Files that go between the folders of a team chat's agents, and from a chat into a plain folder.

use super::*;

fn put(top: &Path, file: &str, text: impl AsRef<[u8]>) {
    let at = top.join(file);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, text).unwrap();
}

fn read(top: &Path, file: &str) -> String {
    std::fs::read_to_string(top.join(file)).unwrap_or_else(|_| "(none)".into())
}

fn listed(top: &Path) -> Vec<String> {
    files(top, 100).unwrap()
}

/// Two agents' folders, branches of one repository.
fn two(name: &str) -> (Temp, PathBuf, PathBuf) {
    let (t, dir, a) = repo(name);
    let b = t.join("t2");
    worktree_add(&dir, &a, "workroom/t1", "main").unwrap();
    worktree_add(&dir, &b, "workroom/t2", "main").unwrap();
    (t, a, b)
}

#[test]
fn what_one_agent_leaves_the_next_one_finds() {
    let (_t, a, b) = two("sharing-hand-on");
    put(&a, "plan/launch.md", "the plan\n");
    put(&a, "budget.xlsx", [0u8, 1, 2]);
    let left = commit_all(&a, "a", "agent").unwrap().unwrap();
    assert_eq!(take_theirs(&b, &left, "B", "join").unwrap(), left);
    assert_eq!(read(&b, "plan/launch.md"), "the plan\n");
    // Nothing new: it stays where it is.
    assert_eq!(take_theirs(&b, &left, "B", "join").unwrap(), left);
    // It goes on from there, and the first one gets that.
    put(&b, "plan/launch.md", "the better plan\n");
    std::fs::remove_file(b.join("budget.xlsx")).unwrap();
    let next = commit_all(&b, "b", "agent").unwrap().unwrap();
    assert_eq!(
        brought_between(&b, &left, &next).unwrap(),
        ["plan/launch.md"]
    );
    assert_eq!(take_theirs(&a, &next, "A", "join").unwrap(), next);
    assert_eq!(read(&a, "plan/launch.md"), "the better plan\n");
    assert!(!a.join("budget.xlsx").exists());
    let (held, more) = held_at(&a, &next, 1).unwrap();
    assert_eq!(
        (held[0].path.as_str(), held[0].bytes, more),
        ("a.txt", 4, 1)
    );
}

#[test]
fn a_file_both_changed_is_kept_twice_and_the_team_goes_on_with_its_own() {
    let (_t, a, b) = two("sharing-both");
    put(&a, "copy.docx", [0u8, 1]);
    put(&a, "notes.md", "the team's\n");
    let left = commit_all(&a, "a", "agent").unwrap().unwrap();
    put(&b, "copy.docx", [0u8, 2]);
    put(&b, "own.md", "mine\n");
    commit_all(&b, "b", "agent").unwrap().unwrap();
    let joined = take_theirs(&b, &left, "Editor", "join").unwrap();
    assert_eq!(head(&b).unwrap(), joined);
    assert_eq!(std::fs::read(b.join("copy.docx")).unwrap(), [0u8, 1]);
    assert_eq!(
        std::fs::read(b.join("copy (Editor).docx")).unwrap(),
        [0u8, 2]
    );
    assert_eq!(read(&b, "own.md"), "mine\n");
    assert_eq!(read(&b, "notes.md"), "the team's\n");
    assert!(in_progress(&b).is_none() && uncommitted(&b).unwrap() == 0);
    // The other one goes on from that without a merge of its own.
    assert_eq!(take_theirs(&a, &joined, "Writer", "join").unwrap(), joined);
}

/// A plain folder with a plan, and what an ignore rule leaves out of its saves.
fn folder(name: &str) -> (Temp, PathBuf, String) {
    let t = temp(name);
    let dir = t.join("Refill launch");
    put(&dir, ".gitignore", "private/\n");
    put(&dir, "plan.md", "old plan\n");
    put(&dir, "private/list.txt", "the only copy\n");
    let base = start_history(&dir, &t.join("history/launch.git"), "first")
        .unwrap()
        .branch;
    (t, dir, base)
}

fn some(files: &[(&str, &str)]) -> Vec<(String, Vec<u8>)> {
    files
        .iter()
        .map(|(p, c)| (p.to_string(), c.as_bytes().to_vec()))
        .collect()
}

#[test]
fn files_go_into_a_plain_folder_and_out_again() {
    let (_t, dir, base) = folder("sharing-put");
    let sent = some(&[("emails/one.md", "hello\n"), ("budget.csv", "1,2\n")]);
    let did = put_files(&dir, &base, &sent, None, "Files from a chat").unwrap();
    assert_eq!(did.at, ["emails/one.md", "budget.csv"]);
    assert_eq!(read(&dir, "emails/one.md"), "hello\n");
    assert_eq!(uncommitted(&dir).unwrap(), 0);
    // A second time there is nothing to do.
    assert_eq!(
        put_files(&dir, &base, &sent, None, "again").unwrap(),
        Put::default()
    );
    put(&dir, "plan.md", "the person's newer plan\n");
    let saved = save_folder(&dir, "saved").unwrap().unwrap();
    assert!(take_out(&dir, &saved).is_err());
    take_out(&dir, &did.commit.unwrap()).unwrap();
    assert_eq!(listed(&dir), [".gitignore", "plan.md"]);
    assert_eq!(read(&dir, "plan.md"), "the person's newer plan\n");
}

#[test]
fn a_file_of_the_same_name_is_only_replaced_when_the_person_says_so() {
    let (_t, dir, base) = folder("sharing-taken");
    let sent = some(&[("plan.md", "new plan\n"), ("extra.md", "more\n")]);
    assert_eq!(
        put_files(&dir, &base, &sent, None, "m"),
        Err(NotPut::Taken(vec!["plan.md".into()]))
    );
    assert_eq!(listed(&dir), [".gitignore", "plan.md"]);
    let beside = Taken::Beside("from the chat".into());
    let did = put_files(&dir, &base, &sent, Some(&beside), "m").unwrap();
    assert_eq!(did.at, ["plan (from the chat).md", "extra.md"]);
    assert_eq!(read(&dir, "plan.md"), "old plan\n");
    let did = put_files(&dir, &base, &sent, Some(&Taken::Replace), "m").unwrap();
    assert_eq!(did.at, ["plan.md"]);
    assert_eq!(read(&dir, "plan.md"), "new plan\n");
    take_out(&dir, &did.commit.unwrap()).unwrap();
    assert_eq!(read(&dir, "plan.md"), "old plan\n");
}

#[test]
fn nothing_is_put_outside_the_folder_or_over_a_file_no_save_holds() {
    let (t, dir, base) = folder("sharing-outside");
    std::fs::create_dir(t.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(t.join("elsewhere"), dir.join("link")).unwrap();
    save_folder(&dir, "saved").unwrap();
    for bad in [
        "../out.md",
        "/tmp/out.md",
        ".git/config",
        "a/../../out.md",
        "link/out.md",
        "plan.md/out.md",
        "private/list.txt",
        "",
    ] {
        let sent = some(&[(bad, "x\n"), ("fine.md", "y\n")]);
        let got = put_files(&dir, &base, &sent, Some(&Taken::Replace), "m");
        assert!(matches!(got, Err(NotPut::Other(_))), "{bad:?}: {got:?}");
        assert!(!dir.join("fine.md").exists(), "{bad:?}");
    }
    assert_eq!(read(&dir, "private/list.txt"), "the only copy\n");
    assert_eq!(std::fs::read_dir(t.join("elsewhere")).unwrap().count(), 0);
    assert!(!t.join("out.md").exists());
    assert!(dir.join("link").is_symlink());
}
