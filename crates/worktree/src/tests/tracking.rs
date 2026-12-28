//! A plain folder that starts tracking.

use super::*;

#[test]
fn a_folder_tracked_from_scratch_leaves_the_systems_and_office_programs_leftovers_out() {
    let t = temp("clutter");
    let dir = t.join("notes");
    std::fs::create_dir(&dir).unwrap();
    for f in [
        "chapter.md",
        ".DS_Store",
        "._chapter.md",
        "Thumbs.db",
        "~$draft.docx",
        ".~lock.sheet.ods#",
        ".scan.pdf.icloud",
        "draft.docx",
    ] {
        std::fs::write(dir.join(f), "x").unwrap();
    }
    std::fs::create_dir(dir.join(".Trashes")).unwrap();
    std::fs::write(dir.join(".Trashes/old"), "x").unwrap();
    start_tracking(&dir, "first").unwrap();
    let files = git(&dir, &["ls-files"]).unwrap();
    assert_eq!(
        files.lines().collect::<Vec<_>>(),
        vec!["chapter.md", "draft.docx"],
        "{files}"
    );
    assert!(
        is_clutter("~$report.xlsx", false)
            && is_clutter(".Trashes", true)
            && !is_clutter(".Trashes", false)
    );
    assert!(
        !is_clutter("Thumbs.db.txt", false)
            && !is_clutter("$money.txt", false)
            && !is_clutter("._", true)
    );
}

#[test]
fn a_plain_folder_starts_tracking_with_one_commit_and_build_output_left_out() {
    let temp = temp("track");
    let dir = temp.join("notes");
    std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
    std::fs::write(dir.join("draft.md"), "words\n").unwrap();
    std::fs::write(dir.join("node_modules/x/i.js"), "1\n").unwrap();
    std::fs::write(dir.join("node_modules/x/package.json"), "{}\n").unwrap();
    assert!(inspect(&dir).is_err());
    assert_eq!(can_start_tracking(&dir), Ok(()));
    let repo = start_tracking(&dir, "Start tracking").unwrap();
    assert_eq!(repo.branch, "main");
    let files = git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"]).unwrap();
    assert_eq!(files.trim(), "draft.md");
    assert_eq!(
        uncommitted(&dir).unwrap(),
        0,
        "build output is excluded, not left over"
    );
    // Once it has a commit, it is a repository already and is not started again.
    assert!(can_start_tracking(&dir).unwrap_err().contains("already"));
    // An empty folder gets an empty first commit, so a task has one to start from.
    let empty = temp.join("empty");
    std::fs::create_dir(&empty).unwrap();
    assert_eq!(start_tracking(&empty, "Start").unwrap().branch, "main");
}

#[test]
fn a_folder_inside_a_repository_is_not_tracked_on_its_own() {
    let (_temp, dir, _) = repo("inside");
    let sub = dir.join("sub");
    std::fs::create_dir(&sub).unwrap();
    let why = can_start_tracking(&sub).unwrap_err();
    assert!(why.contains("inside the git repository"), "{why}");
    assert!(start_tracking(&sub, "x").is_err());
    assert!(!sub.join(".git").exists());
}

#[test]
fn a_folder_of_workrooms_own_gets_its_own_repository_inside_another_one() {
    // The second has a colon in its name, which git's own limit on how far up it looks can't hold.
    for name in ["home", "ho:me"] {
        let home = temp("own-inside").join(name);
        let own = home.join("workroom/chats");
        std::fs::create_dir_all(&own).unwrap();
        git(&home, &["init", "-q", "-b", "main"]).unwrap();
        commit_as_person(&home, "theirs", true).unwrap();
        std::fs::write(home.join("private.txt"), "mine\n").unwrap();
        let before = head(&home).unwrap();
        assert!(start_tracking(&own, "x").is_err() && !own.join(".git").exists());
        let made = track_own(&own, "Quick chats start here").unwrap();
        assert!(own.join(".git").is_dir() && made.head != before, "{name}");
        assert_eq!(head(&home).unwrap(), before, "{name}");
        let staged = git(&home, &["diff", "--cached", "--name-only"]).unwrap();
        assert_eq!(staged.trim(), "", "{name}");
        // One that stands already is never added to.
        git(&own, &["checkout", "-q", "--detach"]).unwrap();
        assert!(track_own(&own, "again").is_err());
        assert_eq!(head(&own).unwrap(), made.head);
    }
}
