//! Work finished here and the newest version online, joined in a task's worktree and finished: what the base is then.

use super::remote::behind_by;
use super::*;

const WAIT: std::time::Duration = std::time::Duration::from_secs(20);

fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap_or_else(|_| "(none)".into())
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

fn save(dir: &Path, message: &str, by: &str) -> String {
    commit_all(dir, message, by).unwrap().unwrap()
}

/// Two versions of `a.txt`, one finished here and one online, and a task's worktree that joined them.
struct Two {
    temp: Temp,
    seed: PathBuf,
    project: PathBuf,
    up: Upstream,
    mine: String,
    theirs: String,
    work: String,
}

fn push(seed: &Path, project: &Path, up: &Upstream) {
    let origin = one_line(project, &["config", "--get", "remote.origin.url"]).unwrap();
    git(seed, &["push", "-q", &origin, "main"]).unwrap();
    fetch_upstream(project, up, WAIT).unwrap();
}

fn joined(name: &str) -> Two {
    let (temp, seed, project, up, _push) = behind_by(name);
    write(&project, "a.txt", "fixed here\n");
    write(&project, "here.txt", "only here\n");
    let mine = save(&project, "Merge task T1: a fix (Workroom)", "test");
    write(&seed, "a.txt", "fixed there\n");
    write(&seed, "there.txt", "only there\n");
    let theirs = save(&seed, "the same fix, another way", "somebody");
    push(&seed, &project, &up);
    assert_eq!(
        clashes_online(&project, "main", &up).unwrap(),
        ["a.txt"],
        "a file only one side has is no clash"
    );

    let wt = temp.join("wt");
    worktree_add(&project, &wt, "task/t1", "main").unwrap();
    assert_eq!(online_in(&project, "main", &head(&wt).unwrap()), None);
    assert_eq!(
        merge_online_in(&wt, &theirs, "Merge the newest version").unwrap(),
        Updated::Conflicts(vec!["a.txt".into()])
    );
    write(&wt, "a.txt", "fixed both ways\n");
    let work = save(&wt, "Combined", "agent");
    assert_eq!(online_in(&project, "main", &work), Some(theirs.clone()));
    Two {
        temp,
        seed,
        project,
        up,
        mine,
        theirs,
        work,
    }
}

fn parents(repo: &Path, commit: &str) -> Vec<String> {
    git(repo, &["show", "-s", "--format=%P", commit])
        .unwrap()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

#[test]
fn what_joined_the_newest_version_is_finished_with_it_and_never_clashes_with_it_again() {
    let mut t = joined("joins-online");
    // Counted from what is online: the change that is shown is what was finished here.
    let message = Message {
        text: "Merge task T1",
        programs: &["somebody"].map(|a| (a.into(), a.into())).into(),
    };
    let sha = merge(&t.project, "main", &t.theirs, &t.work, message).unwrap();
    assert_eq!(
        parents(&t.project, &sha),
        [t.mine.clone(), t.theirs.clone()]
    );
    assert_eq!(read(&t.project, "a.txt"), "fixed both ways\n");
    assert_eq!(read(&t.project, "here.txt"), "only here\n");
    assert_eq!(read(&t.project, "there.txt"), "only there\n");
    assert_eq!(uncommitted(&t.project).unwrap(), 0);
    assert!(
        merge_head(&t.project).is_none(),
        "nothing is left in progress"
    );
    // Whoever wrote what is online is not named as an author of the combined work.
    let message = git(&t.project, &["show", "-s", "--format=%B", &sha]).unwrap();
    assert!(message.contains("Co-Authored-By: "), "{message}");
    assert!(!message.contains("somebody"), "{message}");

    assert_eq!(behind_upstream(&t.project, "main", &t.up).unwrap(), 0);
    // More on the same lines there comes in by itself: the two are known to have met.
    write(&t.seed, "there.txt", "more there\n");
    save(&t.seed, "more", "somebody");
    push(&t.seed, &t.project, &t.up);
    assert_eq!(
        clashes_online(&t.project, "main", &t.up).unwrap(),
        Vec::<String>::new()
    );
    assert!(matches!(
        bring_up_to_date(&t.project, "main", &t.up).unwrap(),
        FastForward::Merged { count: 1, .. }
    ));
    t.mine.clear();
}

#[test]
fn other_work_that_was_finished_meanwhile_stays_and_what_was_here_does_not_come_twice() {
    let t = joined("joins-online-moved");
    write(&t.project, "later.txt", "later\n");
    let tip = save(&t.project, "Merge task T2: later (Workroom)", "test");
    takes_a_finish(&t.project, "main", &t.theirs, &t.work, "finish again").unwrap();
    let sha = merge(&t.project, "main", &t.theirs, &t.work, "Merge task T1").unwrap();
    assert_eq!(parents(&t.project, &sha), [tip, t.theirs.clone()]);
    for (file, text) in [
        ("a.txt", "fixed both ways\n"),
        ("later.txt", "later\n"),
        ("here.txt", "only here\n"),
        ("there.txt", "only there\n"),
    ] {
        assert_eq!(read(&t.project, file), text);
    }
}

#[test]
fn it_clashes_with_other_work_as_any_task_does_and_is_brought_up_to_date() {
    let t = joined("joins-online-clash");
    write(&t.project, "a.txt", "changed again here\n");
    save(&t.project, "Merge task T2: again (Workroom)", "test");
    assert_eq!(
        merge(&t.project, "main", &t.theirs, &t.work, "Merge task T1"),
        Err(NotMerged::Clash(vec!["a.txt".into()]))
    );
    assert!(merge_head(&t.project).is_none());
    assert_eq!(uncommitted(&t.project).unwrap(), 0);
    let wt = t.temp.join("wt");
    assert_eq!(
        merge_base_in(&wt, &t.theirs, "main", "Merge main").unwrap(),
        Updated::Conflicts(vec!["a.txt".into()])
    );
    write(&wt, "a.txt", "all three\n");
    let work = save(&wt, "Combined again", "agent");
    let tip = head_of(&t.project, "main").unwrap();
    let sha = merge(&t.project, "main", &tip, &work, "Merge task T1").unwrap();
    assert_eq!(parents(&t.project, &sha), [tip, t.theirs.clone()]);
    assert_eq!(read(&t.project, "a.txt"), "all three\n");
}

#[test]
fn a_finish_of_it_that_was_cut_is_known_as_its_own_and_taken_back() {
    let t = joined("joins-online-cut");
    let s = Sides {
        repo: &t.project,
        was: &t.theirs,
        base: "main",
        tip: &t.mine,
        work: &t.work,
        made: &[],
    };
    let look = || half_done(&s, Join::Finish, &t.temp.join("beside")).unwrap();
    git(&t.project, &["merge", "--squash", "--no-commit", &t.work]).unwrap();
    assert_eq!(look(), HalfDone::Ours);
    // Cut right before its commit.
    joins_too(&t.project, &t.theirs).unwrap();
    assert_eq!(look(), HalfDone::Ours);
    take_back(&t.project).unwrap();
    assert!(merge_head(&t.project).is_none());
    assert_eq!(uncommitted(&t.project).unwrap(), 0);
    assert_eq!(read(&t.project, "a.txt"), "fixed here\n");
    // A merge of anything else is the person's.
    joins_too(&t.project, &t.work).unwrap();
    assert!(matches!(look(), HalfDone::Unsure(_)));
}

#[test]
fn a_finish_of_it_that_git_refuses_at_its_commit_leaves_the_project_as_it_was() {
    let t = joined("joins-online-refused");
    // The person's own edit, not committed, of a file none of it touches.
    write(&t.project, "mine.txt", "not saved yet\n");
    let lock = t.project.join(".git/refs/heads/main.lock");
    std::fs::write(&lock, "").unwrap();
    let refused = merge(&t.project, "main", &t.theirs, &t.work, "Merge task T1");
    assert!(
        matches!(refused, Err(NotMerged::Other(_))),
        "{refused:?} is not a clash"
    );
    std::fs::remove_file(&lock).unwrap();
    assert!(merge_head(&t.project).is_none(), "nothing is in progress");
    assert_eq!(head(&t.project).unwrap(), t.mine);
    assert_eq!(read(&t.project, "a.txt"), "fixed here\n");
    assert!(!t.project.join("there.txt").exists());
    assert_eq!(read(&t.project, "mine.txt"), "not saved yet\n");
    merge(&t.project, "main", &t.theirs, &t.work, "Merge task T1").unwrap();
}

#[test]
fn what_a_command_wrote_again_goes_in_with_the_newest_version_too() {
    let t = joined("joins-online-made");
    let made = ["here.txt".to_string()];
    let s = Sides {
        repo: &t.project,
        was: &t.theirs,
        base: "main",
        tip: &t.mine,
        work: &t.work,
        made: &made,
    };
    let dir = t.temp.join("join");
    let files = join(&s, Join::Finish, &dir, &made, &Default::default()).unwrap();
    assert_eq!(files, Joined::Ready(made.to_vec()));
    write(&dir, "here.txt", "written again\n");
    take_made(&dir, &made).unwrap();
    let sha = conclude(&s, Join::Finish, &dir, "Merge task T1").unwrap();
    drop_join(&t.project, &dir);
    assert_eq!(
        parents(&t.project, &sha),
        [t.mine.clone(), t.theirs.clone()]
    );
    finish_forward(&t.project, "main", &t.mine, &sha, "finish again").unwrap();
    assert_eq!(read(&t.project, "here.txt"), "written again\n");
    assert_eq!(read(&t.project, "a.txt"), "fixed both ways\n");
}

#[test]
fn which_finished_work_changed_a_file_is_found_by_its_name() {
    let t = joined("joins-online-own");
    let on = |f: &str| own_work_on(&t.project, "main", &t.up, &[f.to_string()]).unwrap();
    let message = "Merge task T1: a fix (Workroom)".to_string();
    assert_eq!(on("a.txt"), [(t.mine.clone(), message)]);
    assert_eq!(online_tip(&t.project, &t.up).unwrap(), t.theirs);
    assert_eq!(on("*.txt"), [], "a name, not a pattern");
}

/// The project took the newest version in place of its own work, and a task that had joined the two was brought up to
/// date with the project before that. What is shown of it is counted from the project as it was, so none of the work
/// that was set aside is in there, and none comes back unseen.
#[test]
fn work_that_was_set_aside_does_not_come_back_with_it() {
    for moves_on in [false, true] {
        let t = joined(&format!("joins-online-aside-{moves_on}"));
        let wt = t.temp.join("wt");
        write(&t.project, "later.txt", "later\n");
        let was = save(&t.project, "Merge task T2: later (Workroom)", "test");
        assert!(matches!(
            merge_base_in(&wt, &t.theirs, "main", "Merge main").unwrap(),
            Updated::Merged(_)
        ));
        let work = head(&wt).unwrap();
        if moves_on {
            write(&t.seed, "more.txt", "more there\n");
            save(&t.seed, "more", "somebody");
            push(&t.seed, &t.project, &t.up);
        }
        set_aside(&t.project, "main", &t.up, &was).unwrap();
        assert_eq!(
            merge(&t.project, "main", &was, &work, "Merge task T1"),
            Err(NotMerged::Clash(vec!["a.txt".into()])),
            "the version it was combined with is not there any more"
        );
        assert_eq!(
            merge_base_in(&wt, &was, "main", "Merge main").unwrap(),
            Updated::Conflicts(vec!["a.txt".into()])
        );
        write(&wt, "a.txt", "fixed both ways\n");
        let work = save(&wt, "Combined again", "agent");
        // Also where Workroom was stopped before it kept what the work is counted from now.
        for was in [was, head_of(&t.project, "main").unwrap()] {
            takes_a_finish(&t.project, "main", &was, &work, "finish again").unwrap();
            merge(&t.project, "main", &was, &work, "Merge task T1").unwrap();
            assert_eq!(read(&t.project, "a.txt"), "fixed both ways\n");
            assert_eq!(read(&t.project, "there.txt"), "only there\n");
            for gone in ["here.txt", "later.txt"] {
                assert_eq!(read(&t.project, gone), "(none)", "{gone}");
            }
            git(&t.project, &["reset", "--hard", "HEAD^"]).unwrap();
        }
    }
}
