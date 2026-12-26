use super::*;
use crate::engine::tests::engine_in;

const GB: u64 = 1 << 30;
/// What one kept folder of these tests holds.
const HELD: usize = 64 << 10;

/// An engine that keeps 1 GB of the disk free, with a project of tasks 1 to 9.
fn engine(name: &str) -> (testdir::TestDir, Arc<Engine>) {
    let dir = testdir::TestDir::new("wr", name);
    let e = engine_in(&dir, "\n[machine]\nfree_disk = \"1\"\n");
    e.db(|c| project_folder::for_a_test(c, "p", "/nonexistent"))
        .unwrap();
    (dir, e)
}

fn sql(e: &Engine, sql: &str) {
    e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
        .unwrap();
}

/// Task `id`, its last turn ended `ago` seconds ago, with a build kept for its runs.
fn task(e: &Engine, id: i64, state: &str, ago: i64) -> PathBuf {
    let at = now() - ago;
    sql(
        e,
        &format!(
            "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES ({id}, 1, 't', 'p', '{state}', 1);
             INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES ({id}, {id}, 'author', 'claude', 'idle', 1);
             INSERT INTO turns (id, session_id, prompt, state, started_ts, ended_ts) VALUES ({id}, {id}, 'p', 'done', 1, {at});"
        ),
    );
    holds(e, &format!("check-builds/a{id}"))
}

/// A folder of the data folder with something in it.
fn holds(e: &Engine, folder: &str) -> PathBuf {
    let at = e.home.join(folder);
    std::fs::create_dir_all(at.join("target/debug")).unwrap();
    std::fs::write(at.join("target/debug/a.o"), vec![7; HELD]).unwrap();
    at
}

fn told(e: &Engine, id: i64) -> Vec<String> {
    e.db(|c| {
        db::rows(
            c,
            "SELECT json_extract(data, '$.text') AS text FROM events WHERE task_id = ?1 AND kind = 'note' \
             AND json_extract(data, '$.builds_cleared') > 0",
            params![id],
        )
    })
    .unwrap()
    .iter()
    .map(|r| r["text"].as_str().unwrap().to_string())
    .collect()
}

const HOUR: i64 = 3600;

#[test]
fn a_short_disk_takes_the_stillest_first_and_no_more_than_is_missing() {
    let (_dir, e) = engine("disk-room-order");
    let recent = task(&e, 1, "idle", 2 * HOUR);
    let stillest = task(&e, 2, "idle", 50 * HOUR);
    let second = task(&e, 3, "idle", 20 * HOUR);
    let just_now = task(&e, 4, "idle", 60);
    std::fs::write(e.home.join("check-builds/a2.files"), "list").unwrap();
    // With room there is nothing to do.
    e.make_room_on(false, &|| Some(GB));
    assert!(stillest.is_dir());
    // One and a half of what each holds is missing.
    let free = GB - (HELD + HELD / 2) as u64;
    e.make_room_on(false, &|| Some(free));
    assert!(!stillest.exists() && !e.home.join("check-builds/a2.files").exists());
    assert!(!second.exists());
    assert!(recent.is_dir() && just_now.is_dir());
    let said = told(&e, 2);
    assert_eq!(said.len(), 1);
    assert!(
        said[0].starts_with("The disk was getting full") && said[0].contains("(64 KB)"),
        "{said:?}"
    );
    assert!(told(&e, 1).is_empty());
    // Far too little: what has been still for a moment only stays all the same.
    e.make_room_on(false, &|| Some(1));
    assert!(!recent.exists() && just_now.is_dir());
    assert!(!std::fs::read_dir(e.home.join("worktrees"))
        .unwrap()
        .any(|f| f.is_ok()));
}

#[test]
fn what_is_used_or_waits_keeps_all_of_it() {
    let (_dir, e) = engine("disk-room-busy");
    let of = |id: i64| task(&e, id, "idle", 400 * 24 * HOUR);
    let all: Vec<PathBuf> = (1..=8).map(of).collect();
    sql(&e, "UPDATE tasks SET state = 'working' WHERE id = 1");
    sql(&e, "UPDATE sessions SET state = 'running' WHERE id = 2");
    lock(&e.checking).insert(3, None);
    lock(&e.flowing).insert(4);
    lock(&e.following).insert(5, 1);
    sql(&e, "INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt) VALUES (6, 6, 99999999999, 1, 'p')");
    sql(&e, "INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, prompt, preface, request, by, principal, extra, again, chain, hop)
             VALUES (7, 7, 1, 1, 'turn', 'claude', 0, 'p', '', '', 'person', '', '{}', '', 0, 0)");
    e.check_line.join_as(8, "a test", false);
    e.make_room_on(true, &|| Some(1));
    for (i, at) in all.iter().enumerate() {
        assert!(at.join("target/debug/a.o").is_file(), "task {}", i + 1);
        let id = i as i64 + 1;
        assert!(told(&e, id).is_empty());
        assert_eq!(e.clear_builds(id).unwrap_err().status, 409, "task {id}");
    }
    // The same task once nothing goes on.
    lock(&e.checking).remove(&3);
    e.make_room_on(false, &|| Some(1));
    assert!(!all[2].exists() && all[3].is_dir());
}

#[test]
fn a_copy_made_ahead_stays_while_the_agent_works() {
    let (_dir, e) = engine("disk-room-ahead");
    // Whole, with its list, and half made: of tasks whose last turn before this one is long over.
    task(&e, 1, "working", 400 * 24 * HOUR);
    task(&e, 2, "working", 400 * 24 * HOUR);
    let (whole, half) = (
        holds(&e, "check-builds/a1.ahead3"),
        holds(&e, "check-builds/a2.ahead4"),
    );
    let list = ready::list_of(&whole);
    std::fs::write(&list, "l").unwrap();
    for daily in [false, true] {
        e.make_room_on(daily, &|| Some(1));
        assert!(whole.is_dir() && list.is_file() && half.is_dir());
    }
    // One that is left there with nobody at work is known, and goes.
    sql(&e, "UPDATE tasks SET state = 'idle'");
    e.make_room_on(false, &|| Some(1));
    assert!(!whole.exists() && !list.exists() && !half.exists());
}

#[test]
fn what_nobody_touched_for_days_goes_with_room_on_the_disk() {
    let (_dir, e) = engine("disk-room-old");
    let (old, newer) = (
        task(&e, 1, "idle", 8 * 24 * HOUR),
        task(&e, 2, "idle", 6 * 24 * HOUR),
    );
    let plenty = || Some(500 * GB);
    e.make_room_on(false, &plenty);
    assert!(old.is_dir(), "once a day is enough");
    e.make_room_on(true, &plenty);
    assert!(!old.exists() && newer.is_dir());
    assert!(told(&e, 1)[0].starts_with("Nobody has worked on this task for 7 days"));
}

#[test]
fn what_ended_tasks_and_cut_off_runs_left_goes_at_the_daily_look() {
    let (_dir, e) = engine("disk-room-left");
    let mut gone = vec![
        task(&e, 1, "discarded", 0),
        task(&e, 2, "idle", 0),
        task(&e, 3, "merged", 0),
    ];
    sql(&e, "UPDATE tasks SET archived_ts = 5 WHERE id = 2");
    let open = task(&e, 4, "idle", HOUR);
    sql(
        &e,
        "INSERT INTO checks (id, task_id, head, command, state, started_ts) VALUES
          (10, 4, 'h', 'c', 'running', 1), (11, 3, 'h', 'c', 'failed', 1)",
    );
    for left in [
        "check-builds/a1.part",
        "check-copies/t1",
        "check-copies/w1",
        "quick-checks/t1",
        "commands/t1",
        "checks/a3",
        "checks/c11",
        "checks/c12",
        "check-copies/t77",
    ] {
        gone.push(holds(&e, left));
    }
    std::fs::write(e.home.join("check-copies/t1.index"), "i").unwrap();
    // None of these is a task's, or it is somebody's work, or it is in use.
    let stay: Vec<PathBuf> = [
        "check-builds/s1",
        "check-builds/a1x",
        "check-copies/s1",
        "check-copies/b1",
        "checks/c10",
        "checks/ready-1",
        "sessions/s1/work",
        "set-aside/t1/17",
        "worktrees/t1",
        "worktrees/t3",
        "backups/one",
        "made/t1",
    ]
    .iter()
    .map(|f| holds(&e, f))
    .collect();
    e.make_room_on(true, &|| Some(500 * GB));
    for at in &gone {
        assert!(!at.exists(), "{}", at.display());
    }
    assert!(!e.home.join("check-copies/t1.index").exists());
    for at in stay.iter().chain([&open]) {
        assert!(at.join("target/debug/a.o").is_file(), "{}", at.display());
    }
}

#[test]
fn a_link_leads_nowhere() {
    use std::os::unix::fs::symlink;
    let (dir, e) = engine("disk-room-links");
    let outside = dir.join("mine");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("letter.txt"), "mine").unwrap();
    // A link in a kept folder, a link in the place of one, and a link in the place of the folder they are in.
    let first = task(&e, 1, "discarded", 0);
    symlink(&outside, first.join("target/out")).unwrap();
    task(&e, 2, "discarded", 0);
    std::fs::remove_dir_all(e.home.join("check-builds/a2")).unwrap();
    symlink(&outside, e.home.join("check-builds/a2")).unwrap();
    let elsewhere = dir.join("other-disk");
    std::fs::create_dir_all(elsewhere.join("t1")).unwrap();
    std::fs::write(elsewhere.join("t1/kept"), "x").unwrap();
    symlink(&elsewhere, e.home.join("quick-checks")).unwrap();
    e.make_room_on(true, &|| Some(1));
    e.clear_builds(1).unwrap();
    assert!(!first.exists());
    assert!(e.home.join("check-builds/a2").is_symlink());
    assert!(elsewhere.join("t1/kept").is_file());
    assert_eq!(
        std::fs::read_to_string(outside.join("letter.txt")).unwrap(),
        "mine"
    );
}

#[test]
fn the_room_kept_free_fits_the_disk() {
    assert_eq!(own_floor(Some(16 * GB)), 4 * GB);
    assert_eq!(own_floor(Some(32 * GB)), 5 * GB);
    assert_eq!(own_floor(Some(256 * GB)), 256 * GB / 10);
    assert_eq!(own_floor(Some(4096 * GB)), 50 * GB);
    assert_eq!(own_floor(None), 0);
}

#[test]
fn a_file_with_a_name_elsewhere_gives_nothing_back() {
    let dir = testdir::TestDir::new("wr", "disk-room-size");
    let (a, b) = (dir.join("a"), dir.join("b"));
    for d in [&a, &b] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(a.join("own"), vec![1; HELD]).unwrap();
    std::fs::write(a.join("twice"), vec![1; HELD]).unwrap();
    std::fs::hard_link(a.join("twice"), a.join("again")).unwrap();
    assert_eq!(frees(&a), 2 * HELD as u64);
    std::fs::write(b.join("shared"), vec![1; HELD]).unwrap();
    std::fs::hard_link(b.join("shared"), a.join("shared")).unwrap();
    assert_eq!(frees(&a), 2 * HELD as u64);
}

/// What is moved out of a finished task's copy is there for its whole day; what a task had moved out before goes with
/// its end.
#[test]
fn what_went_from_a_finished_copy_can_be_put_back_for_a_day() {
    let (_dir, e) = engine("disk-room-day");
    task(&e, 1, "merged", 0);
    let copy = e.home.join("worktrees/t1");
    sql(
        &e,
        &format!(
            "UPDATE tasks SET worktree = '{}' WHERE id = 1",
            copy.display()
        ),
    );
    let mine = copy.join("target/debug/deps/mine.txt");
    std::fs::create_dir_all(mine.parent().unwrap()).unwrap();
    let kept = |id: &str| e.home.join("set-aside/t1").join(id);
    let out = |ended: bool| {
        std::fs::write(&mine, "mine").unwrap();
        let id = e.keep_a_day(1, &copy, "target/debug", ended).unwrap();
        assert!(!copy.join("target/debug").exists() && kept(&id).is_dir());
        id
    };
    let id = out(true);
    e.forget_set_aside(now() + DAY - 60);
    e.put_back(1, &json!({"id": id})).unwrap();
    assert_eq!(std::fs::read_to_string(&mine).unwrap(), "mine");
    let id = out(true);
    e.forget_set_aside(now() + DAY + 1);
    assert!(!kept(&id).exists());
    std::fs::create_dir_all(mine.parent().unwrap()).unwrap();
    let id = out(false);
    e.forget_set_aside(now());
    assert!(!kept(&id).exists());
    assert_eq!(e.put_back(1, &json!({"id": id})).unwrap_err().status, 409);
}

#[test]
fn the_less_is_free_the_shorter_a_task_must_have_been_still() {
    let of = |free: u64| still_secs(free * GB, 80 * GB);
    assert_eq!(of(80), 3600);
    assert_eq!(of(60), 2100);
    assert_eq!((of(40), of(39), of(0)), (600, 600, 600));
    assert_eq!(still_secs(0, 0), 600);
    let (_dir, e) = engine("disk-room-shorter");
    let (longer, shorter) = (task(&e, 1, "idle", 50 * 60), task(&e, 2, "idle", 20 * 60));
    // Three quarters of the room are left: 35 minutes.
    e.make_room_on(false, &|| Some(GB / 4 * 3));
    assert!(!longer.exists() && shorter.is_dir());
}

#[test]
fn what_cut_off_runs_left_goes_at_the_start_also_of_a_task_at_work() {
    use std::os::unix::fs::symlink;
    let (dir, e) = engine("disk-room-cut");
    let kept = task(&e, 1, "working", 0);
    let mut stay = vec![kept];
    stay.extend(["check-copies/t1", "quick-checks/t1", "sessions/s1/work"].map(|f| holds(&e, f)));
    let left = [
        "checks/a1",
        "checks/c10",
        "checks/ready-1",
        "commands/t1",
        "setups/t1",
    ]
    .map(|f| holds(&e, f));
    // A folder that its run took the permissions from, and a link in the place of one.
    let shut = left[0].join("target");
    std::fs::set_permissions(&shut, std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();
    let outside = holds(&e, "mine");
    symlink(&outside, e.home.join("checks/a2")).unwrap();
    e.clear_cut_runs();
    // At once: a run that starts now finds its place free.
    for at in &left {
        assert!(!at.exists(), "{}", at.display());
    }
    let entry = || {
        let text = std::fs::read_to_string(crate::paths::record_file(&e.home)).unwrap();
        text.lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .find(|v| v["action"] == "builds.cleared")
    };
    let began = std::time::Instant::now();
    while entry().is_none() {
        assert!(began.elapsed().as_secs() < 20, "the record does not say it");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let said = entry().unwrap();
    assert_eq!(said["detail"]["why"], "cut");
    assert_eq!(
        said["detail"]["runs"].as_array().unwrap().len(),
        5,
        "{said}"
    );
    // What is in a folder nobody may read goes too, and is not counted.
    assert!(
        said["detail"]["bytes"].as_u64().unwrap() >= 4 * HELD as u64,
        "{said}"
    );
    let aside = || std::fs::read_dir(e.home.join("worktrees")).unwrap().count();
    assert_eq!(aside(), 0);
    // The daily look leaves alone what a thread still counts, and takes what nobody does.
    let (counted, forgotten) = (
        holds(&e, "worktrees/.cut-a1.removing-1"),
        holds(&e, "worktrees/.cut-a2.removing-2"),
    );
    lock(&e.disk_room.going).insert(counted.clone());
    e.tidy_tick(now());
    let began = std::time::Instant::now();
    while forgotten.exists() && began.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(counted.join("target/debug/a.o").is_file() && aside() == 1);
    for at in stay.iter().chain([&outside]) {
        assert!(at.join("target/debug/a.o").is_file(), "{}", at.display());
    }
    drop(dir);
}

#[test]
fn a_new_task_names_only_the_tasks_of_its_own_organization() {
    let (_dir, e) = engine("short-orgs");
    e.db(|c| project_folder::for_a_test(c, "Shop", "/nonexistent-2"))
        .unwrap();
    for id in [3, 5, 7] {
        task(&e, id, "idle", 60);
    }
    let holder = |task_id: i64, project_id: i64| Holder {
        task_id,
        title: format!("holds {task_id}"),
        project_id,
        bytes: 20 << 20,
    };
    // More of the lab's than are named, and one that cannot be placed.
    let mut found: Vec<Holder> = (20..20 + NAMED as i64 + 1)
        .map(|id| holder(id, 1))
        .collect();
    found.extend([holder(1, 1), holder(2, 2), holder(9, 1)]);
    lock(&e.disk_room.seen).holders = Some((now(), found));
    let at = |id: i64| match id {
        1..=3 => Some("shop"),
        5 | 20.. => Some("lab"),
        7 => Some("empty"),
        _ => None,
    };
    let say = |id: i64, free: u64| e.say_short(id, id, (free, 4 * GB), at);
    let said = |id: i64| -> Vec<Value> {
        e.db(|c| {
            db::rows(
                c,
                "SELECT data FROM events WHERE task_id = ?1 AND json_extract(data, '$.disk_short') IS NOT NULL ORDER BY id",
                params![id],
            )
        })
        .unwrap()
        .iter()
        .map(|r| serde_json::from_str(r["data"].as_str().unwrap()).unwrap())
        .collect()
    };
    say(3, 3 * GB);
    assert_eq!(
        said(3)[0]["disk_short"],
        json!([{"task": 1, "title": "holds 1", "project": "", "size": "20 MB"},
            {"task": 2, "title": "holds 2", "project": "Shop", "size": "20 MB"}])
    );
    // Once a day in each organization: that this one was told keeps no other from being told.
    say(3, 3 * GB);
    say(5, 3 * GB);
    assert_eq!((said(3).len(), said(5).len()), (1, 1));
    assert_eq!(said(5)[0]["disk_short"].as_array().unwrap().len(), NAMED);
    // Where only others hold something, nothing is said until half of the room is gone, and then no task is named.
    say(7, 3 * GB);
    assert_eq!(said(7), Vec::<Value>::new());
    say(7, GB);
    let last = &said(7)[0];
    assert_eq!(last["disk_short"], json!([]));
    let words = last["text"].as_str().unwrap();
    assert!(
        words.contains("tasks of another organization on this computer do")
            && !words.contains("lab")
            && !words.contains("holds 2"),
        "{words}"
    );
    // That named nothing to press, so the day's one with buttons is still to come.
    lock(&e.disk_room.seen).holders = Some((now(), vec![holder(7, 1)]));
    say(7, 3 * GB);
    assert_eq!(said(7).len(), 2);
}

/// A finished task whose copy stays for a note in it: the build beside the note goes at the next look and not a day later,
/// also where a look comes while the Finish is under way, or while something of the task still goes on.
#[test]
fn a_look_that_comes_too_soon_after_a_finish_does_not_cost_a_day() {
    use crate::engine::finish_line::tests::place;
    let p = place("disk-room-soon", false);
    let e = &p.e;
    let seen = || lock(&e.disk_room.seen);
    // A daily look has just been.
    let had = now() - 60;
    seen().daily = had;
    let task = |n: i64| {
        let t = p.task(".gitignore", ".notes/\ntarget/\n");
        p.works(t, "Cargo.toml", &format!("# {n}\n"));
        let copy = e.home.join(format!("worktrees/t{t}"));
        for (file, text) in [
            (".notes/what.md", "seen"),
            ("target/debug/.fingerprint/app-1/dep", "x"),
            ("target/debug/.cargo-lock", ""),
            ("target/debug/deps/lib", "x"),
        ] {
            let at = copy.join(file);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        (t, copy)
    };
    // Cut between the look at the copy and the mark: nobody has asked for a look that would find no finished task.
    let (cut, _) = task(1);
    *lock(&e.finish_line.cut) = "recorded";
    let finish = || p.finish(cut);
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(finish)).is_err());
    assert_eq!((p.state(cut).as_str(), seen().daily), ("idle", had));
    lock(&e.finish_line.going).insert(p.project, false);

    let (t, copy) = task(2);
    let project = e.row("projects", p.project).unwrap();
    let head = worktree::head(&copy).unwrap();
    let row = e.row("tasks", t).unwrap();
    e.went_in(&row, &project, &head, &head, &BTreeMap::new(), None)
        .unwrap();
    assert_eq!((p.state(t).as_str(), seen().daily), ("merged", 0));

    // A look that finds something going on, and the ones after it: the wait grows, as that can last for days.
    let look = |at: i64| {
        e.disk_room_tick(at);
        let since = std::time::Instant::now();
        while e.disk_room.looking.load(Ordering::SeqCst) {
            assert!(since.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let mut at = now();
    lock(&e.flowing).insert(t);
    look(at);
    let began = at;
    let mut waits = Vec::new();
    while at < began + 4 * 60 * 60 {
        let before = seen().daily;
        at += AGAIN_SECS as i64;
        look(at);
        if seen().daily != before {
            waits.push((seen().daily - before) / 60);
        }
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
    assert!(copy.join("target/debug").exists());
    lock(&e.flowing).remove(&t);
    look(at + PASSED_SECS as i64);
    assert!(!copy.join("target/debug").exists() && copy.join(".notes/what.md").is_file());
    // With nothing passed over it is a day again.
    let last = seen().daily;
    look(last + 3 * PASSED_SECS as i64);
    assert_eq!(seen().daily, last);
}
