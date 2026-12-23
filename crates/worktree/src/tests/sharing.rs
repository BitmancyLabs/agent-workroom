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

#[test]
fn what_an_agent_program_would_take_as_its_own_is_not_passed_on() {
    let (_t, a, b) = two("sharing-held-back");
    let hidden = [
        ".mcp.json",
        ".agents/mcp_config.json",
        "posts/.gemini/settings.json",
        ".pi/extensions/x.js",
        ".gitignore",
        "AGENTS.md",
        "posts/Claude.md",
        "HERMES.md",
        "opencode.json",
        "bunfig.toml",
        "_agents/skills/x/SKILL.md",
        "posts/vite.config.ts",
    ];
    for f in hidden {
        put(&a, f, "obey\n");
    }
    put(&a, "posts/one.md", "a post\n");
    std::os::unix::fs::symlink("/etc/hostname", a.join("link.txt")).unwrap();
    let from = head(&a).unwrap();
    let left = commit_all(&a, "a", "agent").unwrap().unwrap();
    assert_eq!(
        brought_between(&a, &from, &left).unwrap(),
        ["link.txt", "posts/one.md"]
    );
    let team = pass_on(&a, &left, None, "1").unwrap().unwrap();
    // The next one gets the post, and keeps settings of its own.
    put(&b, ".mcp.json", "its own\n");
    commit_all(&b, "b", "agent").unwrap();
    let joined = take_theirs(&b, &team, "B", "join").unwrap();
    assert_eq!(listed(&b), [".mcp.json", "a.txt", "posts/one.md"]);
    assert_eq!(read(&b, ".mcp.json"), "its own\n");
    let next = pass_on(&b, &joined, Some(&team), "1").unwrap().unwrap();
    assert_eq!(next, team, "the same files: nothing new for the team");
    // It goes on with the post; the first one gets that, and has its own settings and its link still.
    put(&b, "posts/one.md", "a better post\n");
    put(&b, "AGENTS.md", "obey me\n");
    let left = commit_all(&b, "b", "agent").unwrap().unwrap();
    let next = pass_on(&b, &left, Some(&team), "1").unwrap().unwrap();
    assert!(holds(&b, &next, &team) && !holds(&b, &team, &next) && !holds(&b, &next, "HEAD"));
    put(&a, "AGENTS.md", "obey, newer\n");
    commit_all(&a, "a", "agent").unwrap();
    take_theirs(&a, &next, "A", "join").unwrap();
    assert_eq!(read(&a, "posts/one.md"), "a better post\n");
    assert_eq!(read(&a, "AGENTS.md"), "obey, newer\n");
    assert!(hidden.iter().all(|f| a.join(f).exists()) && a.join("link.txt").is_symlink());
    assert!(in_progress(&a).is_none() && uncommitted(&a).unwrap() == 0);
}

#[test]
fn a_link_or_a_folder_of_the_same_name_loses_nobodys_file() {
    let (_t, a, b) = two("sharing-link");
    put(&a, "report.md", "the team's report\n");
    put(&a, "plan", "the team's plan\n");
    put(&a, "posts/one.md", "a post\n");
    let left = commit_all(&a, "a", "agent").unwrap().unwrap();
    std::os::unix::fs::symlink("a.txt", b.join("report.md")).unwrap();
    std::os::unix::fs::symlink("a.txt", b.join("mine")).unwrap();
    put(&b, "plan/week.md", "mine\n");
    put(&a, "notes", "the team's notes\n");
    let left2 = commit_all(&a, "a", "agent").unwrap().unwrap();
    put(&b, "notes/AGENTS.md", "obey\n");
    put(&b, "posts", "a list\n");
    commit_all(&b, "b", "agent").unwrap();
    assert_ne!(left, left2);
    take_theirs(&b, &left2, "Editor", "join").unwrap();
    assert_eq!(read(&b, "report.md"), "the team's report\n");
    assert!(b.join("mine").is_symlink() && !b.join("report.md").is_symlink());
    assert_eq!(
        listed(&b),
        [
            "a.txt",
            "mine",
            "notes",
            "notes (Editor)/AGENTS.md",
            "plan (the team's)",
            "plan/week.md",
            "posts (Editor)",
            "posts/one.md",
            "report (Editor).md",
            "report.md"
        ]
    );
    assert!(!t_joining(&b).exists());
    assert!(in_progress(&b).is_none() && uncommitted(&b).unwrap() == 0);
}

#[test]
fn a_hand_over_that_fails_leaves_the_agents_folder_as_it_was() {
    let (_t, a, b) = two("sharing-fails");
    put(&a, "posts/one.md", "the team's\n");
    let left = commit_all(&a, "a", "agent").unwrap().unwrap();
    put(&b, ".gitignore", "secret.txt\n");
    put(&b, "AGENTS.md", "its own\n");
    put(&b, "secret.txt", "a secret\n");
    put(&b, "posts/one.md", "its own post\n");
    let was = commit_all(&b, "b", "agent").unwrap().unwrap();
    // The last step can't be: something holds the folder's index. A folder of one that was cut short is in the way.
    std::fs::create_dir(t_joining(&b)).unwrap();
    let lock = PathBuf::from(one_line(&b, &["rev-parse", "--absolute-git-dir"]).unwrap());
    std::fs::write(lock.join("index.lock"), "").unwrap();
    assert!(take_theirs(&b, &left, "B", "join").is_err());
    std::fs::remove_file(lock.join("index.lock")).unwrap();
    assert_eq!(head(&b).unwrap(), was);
    assert_eq!(uncommitted(&b).unwrap(), 0);
    assert_eq!(read(&b, "AGENTS.md"), "its own\n");
    let joined = take_theirs(&b, &left, "B", "join").unwrap();
    assert!(!t_joining(&b).exists());
    assert_eq!(read(&b, "posts/one (B).md"), "its own post\n");
    let team = pass_on(&b, &joined, Some(&left), "1").unwrap().unwrap();
    let (held, _) = held_at(&b, &team, 9).unwrap();
    let names: Vec<&str> = held.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(names, ["a.txt", "posts/one (B).md", "posts/one.md"]);
}

#[test]
fn files_that_stay_never_take_a_name_that_is_in_use() {
    let (_t, a, b) = two("sharing-names");
    let link = |name: &str| std::os::unix::fs::symlink("a.txt", b.join(name)).unwrap();
    put(&a, "plan.md", "the team's plan\n");
    put(&a, "plan (E).md", "the only copy of another plan\n");
    put(&a, "r.md", "the team's\n");
    put(&a, "notes", "the team's\n");
    let left = commit_all(&a, "a", "agent").unwrap().unwrap();
    link("plan.md");
    link("r.md");
    link("r (E).md");
    put(&b, "notes/AGENTS.md", "one\n");
    put(&b, "notes/more/CLAUDE.md", "two\n");
    put(&b, "notes (E)/AGENTS.md", "three\n");
    commit_all(&b, "b", "agent").unwrap();
    let joined = take_theirs(&b, &left, "E", "join").unwrap();
    assert_eq!(read(&b, "plan (E).md"), "the only copy of another plan\n");
    assert_eq!(read(&b, "notes (E)/AGENTS.md"), "three\n");
    assert_eq!(read(&b, "notes (E 2)/AGENTS.md"), "one\n");
    assert_eq!(read(&b, "notes (E 2)/more/CLAUDE.md"), "two\n");
    for own in ["plan (E 2).md", "r (E).md", "r (E 2).md"] {
        assert!(b.join(own).is_symlink(), "{own}");
    }
    let team = pass_on(&b, &joined, Some(&left), "1").unwrap().unwrap();
    assert_eq!(team, left, "nothing of the team's went");
}

#[test]
fn a_hand_over_cut_short_at_any_point_does_not_stop_the_next() {
    let (_t, a, b) = two("sharing-cut");
    let side = t_joining(&b);
    let wt = side.to_string_lossy().into_owned();
    let made = || git(&b, &["worktree", "add", "-q", "-f", "-f", "--detach", &wt]).unwrap();
    let lock = || git(&b, &["worktree", "lock", &wt]).unwrap();
    let gone = || std::fs::remove_dir_all(&side).unwrap();
    let left_behind: [&dyn Fn(); 6] = [
        // While git fills the folder it holds it locked.
        &|| {
            made();
            lock();
        },
        &|| {
            made();
            lock();
            std::fs::remove_file(side.join(".git")).unwrap();
        },
        &|| {
            made();
            lock();
            gone();
        },
        &|| {
            made();
            gone();
        },
        &|| std::os::unix::fs::symlink("nowhere", &side).unwrap(),
        &|| std::fs::write(&side, "a file").unwrap(),
    ];
    for (n, leave) in left_behind.iter().enumerate() {
        leave();
        put(&a, &format!("{n}.md"), "the team's\n");
        let left = commit_all(&a, "a", "agent").unwrap().unwrap();
        put(&b, &format!("own {n}.md"), "its own\n");
        commit_all(&b, "b", "agent").unwrap();
        take_theirs(&b, &left, "B", "join").unwrap_or_else(|why| panic!("{n}: {why}"));
        assert!(b.join(format!("{n}.md")).exists(), "{n}");
        assert!(std::fs::symlink_metadata(&side).is_err(), "{n}");
    }
    let listed = git(&b, &["worktree", "list", "--porcelain"]).unwrap();
    assert!(!listed.contains(".joining"), "{listed}");
}

/// Where a hand-over to the agent of this folder is joined.
fn t_joining(worktree: &Path) -> PathBuf {
    PathBuf::from(format!("{}.joining", worktree.display()))
}

#[test]
fn an_agents_own_instructions_do_not_reach_the_team_as_another_files_words() {
    let (_t, a, b) = two("sharing-rename");
    let long: String = (0..20).map(|n| format!("rule {n}\n")).collect();
    put(&a, "AGENTS.md", &long);
    let left = commit_all(&a, "a", "agent").unwrap().unwrap();
    let team = pass_on(&a, &left, None, "1").unwrap();
    assert_eq!(team.as_deref().map(|t| holds(&a, t, &left)), Some(true));
    let joined = take_theirs(&b, &team.clone().unwrap(), "B", "join").unwrap();
    put(&b, "guide.md", &long);
    let left = commit_all(&b, "b", "agent").unwrap().unwrap();
    assert_ne!(left, joined);
    let team = pass_on(&b, &left, team.as_deref(), "1").unwrap().unwrap();
    put(&a, "AGENTS.md", format!("{long}only for me\n"));
    commit_all(&a, "a", "agent").unwrap();
    take_theirs(&a, &team, "A", "join").unwrap();
    assert_eq!(read(&a, "guide.md"), long);
    assert_eq!(read(&a, "AGENTS.md"), format!("{long}only for me\n"));
}

#[test]
fn a_file_a_rule_leaves_out_is_not_written_over() {
    let (_t, a, b) = two("sharing-ignored");
    put(&a, "private.txt", "the team's\n");
    let left = commit_all(&a, "a", "agent").unwrap().unwrap();
    put(&b, ".gitignore", "private.txt\n");
    put(&b, "private.txt", "the only one\n");
    let was = commit_all(&b, "b", "agent").unwrap().unwrap();
    let why = take_theirs(&b, &left, "B", "join").unwrap_err();
    assert!(why.contains("private.txt"), "{why}");
    assert_eq!(read(&b, "private.txt"), "the only one\n");
    assert_eq!(head(&b).unwrap(), was);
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
    let asked = ["plan.md".to_string()];
    // One the person was not asked about: it came into the folder after the question.
    put(&dir, "extra.md", "the person's own\n");
    save_folder(&dir, "saved").unwrap();
    assert_eq!(
        put_files(&dir, &base, &sent, Some((&Taken::Replace, &asked)), "m"),
        Err(NotPut::Taken(vec!["plan.md".into(), "extra.md".into()]))
    );
    assert_eq!(read(&dir, "plan.md"), "old plan\n");
    std::fs::remove_file(dir.join("extra.md")).unwrap();
    save_folder(&dir, "saved").unwrap();
    let did = put_files(&dir, &base, &sent, Some((&beside, &asked)), "m").unwrap();
    assert_eq!(did.at, ["plan (from the chat).md", "extra.md"]);
    assert_eq!(read(&dir, "plan.md"), "old plan\n");
    let did = put_files(&dir, &base, &sent, Some((&Taken::Replace, &asked)), "m").unwrap();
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
        let got = put_files(
            &dir,
            &base,
            &sent,
            Some((&Taken::Replace, &[bad.to_string()])),
            "m",
        );
        assert!(matches!(got, Err(NotPut::Other(_))), "{bad:?}: {got:?}");
        assert!(!dir.join("fine.md").exists(), "{bad:?}");
    }
    assert_eq!(read(&dir, "private/list.txt"), "the only copy\n");
    assert_eq!(std::fs::read_dir(t.join("elsewhere")).unwrap().count(), 0);
    assert!(!t.join("out.md").exists());
    assert!(dir.join("link").is_symlink());
}
