//! When a second press of Discard counts, and what is a reason of its own. What is in the folder then, and what is said,
//! is in flow_discard_again.py.

use super::super::finish_line::tests::{place, Place};
use super::*;

/// A git repository of its own with no commits: git can't add it.
fn own_repository(at: &Path) {
    std::fs::create_dir(at).unwrap();
    std::fs::write(at.join("notes.txt"), "mine\n").unwrap();
    let made = Command::new("git").args(["init", "-q"]).arg(at).status();
    assert!(made.unwrap().success());
}

fn copy_of(p: &Place, t: i64) -> PathBuf {
    p.dir.join(format!("home/worktrees/t{t}"))
}

fn refused(p: &Place, t: i64, done: R<Value>) -> String {
    let said = done.unwrap_err().text;
    assert!(said.contains(&*copy_of(p, t).to_string_lossy()), "{said}");
    assert!(copy_of(p, t).is_dir() && p.state(t) == "idle");
    said
}

#[test]
fn a_press_is_the_second_only_after_the_refusal_was_given_and_never_workrooms_own() {
    let p = place("discard-second", false);
    let t = p.task("a.txt", "two\n");
    let wt = copy_of(&p, t);
    own_repository(&wt.join("1"));
    for _ in 0..3 {
        refused(&p, t, p.e.discard_unasked(t));
    }
    // Both presses of a double click came before the first was answered.
    let click = Instant::now();
    refused(&p, t, p.e.discard_pressed(t, Some(click)));
    refused(&p, t, p.e.discard_pressed(t, Some(click)));
    refused(&p, t, p.e.discard_unasked(t));
    // Another thing in the way is told first, also where only a number tells the two apart.
    std::fs::rename(wt.join("1"), wt.join("2")).unwrap();
    assert!(refused(&p, t, p.e.discard(t)).contains("'2/'"));
    p.e.discard(t).unwrap();
    assert!(!wt.exists() && p.state(t) == "discarded");
    let kept = std::fs::read_dir(p.dir.join("home/unreadable-copies")).unwrap();
    let kept: Vec<_> = kept.flatten().map(|e| e.path()).collect();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].join("2/notes.txt").exists());
}

#[test]
fn what_was_told_counts_for_nothing_after_a_save_a_turn_or_the_discard() {
    let p = place("discard-forgets", false);
    let t = p.task("a.txt", "two\n");
    let wt = copy_of(&p, t);
    own_repository(&wt.join("own"));
    refused(&p, t, p.e.discard(t));
    // Saved after all: the same thing in the way again is told again.
    std::fs::rename(wt.join("own"), p.dir.join("away")).unwrap();
    let task = p.e.row("tasks", t).unwrap();
    p.e.save_copies(&task, None).map(drop).unwrap();
    assert!(lock(&p.e.not_saved).is_empty());
    std::fs::rename(p.dir.join("away"), wt.join("own")).unwrap();
    refused(&p, t, p.e.discard(t));
    let turn = "INSERT INTO turns (session_id, prompt, state, started_ts) SELECT id, 'p', 'done', 1 FROM sessions WHERE task_id = ?1";
    p.e.db(|c| db::exec(c, turn, params![t])).unwrap();
    refused(&p, t, p.e.discard(t));
    p.e.discard(t).unwrap();
    assert!(lock(&p.e.not_saved).is_empty() && p.state(t) == "discarded");
}

#[test]
fn a_used_up_quota_is_refused_each_time() {
    let p = place("discard-quota", false);
    let t = p.task("a.txt", "two\n");
    let said = "git add failed: error: unable to write file: Disk quota exceeded";
    let (why, no_room) = why_not(said, Some(1 << 40));
    assert_eq!((&*why, no_room), ("the disk quota is used up", true));
    assert!(why_not("git add failed: No space left on device", None).1);
    assert!(why_not("git add failed: anything", Some(0)).1);
    let copy = p.e.row("tasks", t).unwrap();
    let within = String::new();
    let failed = [(copy, within, why, no_room)];
    for _ in 0..2 {
        let done = p.e.aside_now(t, &failed, Some(Instant::now()));
        let said = refused(&p, t, done.map(|()| Value::Null));
        assert!(
            said.contains("quota is used up")
                && said.ends_with("Make room, then discard the task again."),
            "{said}"
        );
    }
}

#[test]
fn a_reason_is_the_same_but_for_a_temporary_name_or_a_process() {
    let same = [
        (
            "unable to write /r/.git/objects/ab/tmp_obj_x1Yz: Permission denied",
            "unable to write /r/.git/objects/cd/tmp_obj_Q9aa: Permission denied",
        ),
        (
            "the lock is held by process 41, since today",
            "the lock is held by process 7, since today",
        ),
        ("gc is running (pid 41)", "gc is running (pid 7)"),
    ];
    for (one, two) in same {
        assert_eq!(steady(one), steady(two));
    }
    let others = [
        ("'1/' does not have a commit", "'2/' does not have a commit"),
        ("'Year 2025 notes/' does not", "'Year 2026 notes/' does not"),
        ("open(\"tmp_a\"): denied", "open(\"tmp_b\"): denied"),
        (
            "open(\"objects/ab/tmp_obj_a\"): denied",
            "open(\"objects/ab/tmp_obj_b\"): denied",
        ),
        ("'my process 1 x/' does not", "'my process 2 x/' does not"),
        (
            "open(\"a\"): Permission denied",
            "open(\"a\"): Is a directory",
        ),
    ];
    for (one, two) in others {
        assert_ne!(steady(one), steady(two));
    }
    let lock = "git add failed: fatal: Unable to create 'x.lock': File exists.\n\nremove the file manually to continue.\n";
    let (why, _) = why_not(lock, None);
    assert!(why.starts_with("fatal: ") && why.ends_with("to continue"));
    assert!(
        !why.contains('\n'),
        "the page shows the first line of a note"
    );
}

#[test]
fn a_folder_set_aside_before_its_task_was_made_is_another_tasks() {
    let p = place("aside-older", false);
    let t = p.task("a.txt", "two\n");
    let made = p.e.row("tasks", t).unwrap()["created_ts"].as_i64();
    let made = made.unwrap();
    let kept = p.dir.join("home/unreadable-copies");
    let names = [
        format!("t{t}-{}", made - 1),
        format!("t{t}-{made}"),
        format!("t{t}-{made}-2"),
        format!("t{t}"),
        format!("t{}-{made}", t + 1000),
        "own".to_string(),
    ];
    for name in &names {
        std::fs::create_dir_all(kept.join(name)).unwrap();
    }
    let told = || {
        let sql = "SELECT json_extract(data, '$.set_aside') AS at FROM events WHERE json_extract(data, '$.set_aside') IS NOT NULL ORDER BY at";
        let rows = p.e.db(|c| db::rows(c, sql, [])).unwrap();
        let at = rows.iter().map(|r| r["at"].as_str().unwrap().to_string());
        at.collect::<Vec<_>>()
    };
    // Twice: each is told once.
    for _ in 0..2 {
        p.e.tell_untold_aside();
        let expected = [&names[1], &names[2]].map(|n| kept.join(n).to_string_lossy().into_owned());
        assert_eq!(told(), expected);
    }
}

#[test]
fn telling_of_a_folder_forgets_no_worktree_of_the_persons_own() {
    let p = place("aside-own-worktree", false);
    let t = p.task("a.txt", "two\n");
    let repo = p.e.row("projects", 1).unwrap().folder().to_string();
    let own = p.dir.join("not-plugged-in");
    let git = |args: &[&str]| {
        let done = Command::new("git").arg("-C").arg(&repo).args(args).output();
        String::from_utf8(done.unwrap().stdout).unwrap()
    };
    git(&["worktree", "add", "-q", "--detach", &own.to_string_lossy()]);
    std::fs::rename(&own, p.dir.join("away")).unwrap();
    // A task that has no copy yet.
    let none = "UPDATE tasks SET worktree = '' WHERE id = ?1";
    p.e.db(|c| db::exec(c, none, params![t])).unwrap();
    let kept = p.dir.join(format!("home/unreadable-copies/t{t}-{}", now()));
    std::fs::create_dir_all(&kept).unwrap();
    p.e.tell_untold_aside();
    assert!(git(&["worktree", "list"]).contains("not-plugged-in"));
}

#[test]
fn a_check_ends_with_its_task_and_says_who_ended_it() {
    for pressed in [true, false] {
        let p = place(
            if pressed {
                "discard-check"
            } else {
                "discard-check-own"
            },
            false,
        );
        let t = p.task("a.txt", "two\n");
        let stop = check::Stop::default();
        lock(&p.e.check_stops).insert(t, stop.clone());
        let done = if pressed {
            p.e.discard(t)
        } else {
            p.e.discard_unasked(t)
        };
        done.unwrap();
        let says = if pressed {
            ("error", check::STOPPED)
        } else {
            (check::NOT_NEEDED, "the task was discarded")
        };
        assert!(stop.asked());
        assert_eq!(stop.end(), says);
    }
}
