use super::*;

pub(in crate::engine) fn engine(name: &str, settings: &str) -> (testdir::TestDir, Arc<Engine>) {
    let dir = testdir::TestDir::new("wr", name);
    let file = dir.join("settings.toml");
    std::fs::write(
        &file,
        format!("[agent]\nprogram = \"/bin/true\"\n{settings}"),
    )
    .unwrap();
    let settings = crate::settings::Settings::load_from(Some(file)).unwrap();
    let home = dir.join("home");
    let agents = crate::settings::Agents::of(&settings, None, &home).unwrap();
    let engine = Engine::open(
        home,
        Config {
            fence_bin: PathBuf::from("/bin/true"),
            program_bin: PathBuf::from("/bin/true"),
            agents,
            settings_seen: Seen::of_settings(),
            flags: Vec::new(),
            settings_at_start: Vec::new(),
            page_port: None,
        },
    )
    .unwrap();
    (dir, engine)
}

pub(in crate::engine) fn sql(e: &Engine, text: &str, id: i64) {
    e.db(|c| db::exec(c, text, params![id])).unwrap();
}

pub(in crate::engine) fn project(e: &Engine) -> i64 {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = format!("/nonexistent/{}", NEXT.fetch_add(1, Ordering::SeqCst));
    e.db(|c| crate::project_folder::for_a_test(c, "p", &folder))
        .unwrap()
}

/// A task at rest just now, its last turn done; `more` sets columns of its row.
pub(in crate::engine) fn at_rest(e: &Engine, project: i64, more: &str) -> i64 {
    let id = e
        .db(|c| {
            let t = db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', ?2)",
                params![project, now()],
            )?;
            let s = db::insert(
                c,
                "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, 'author', 'claude', 'idle', 1)",
                params![t],
            )?;
            db::insert(
                c,
                "INSERT INTO turns (session_id, prompt, state, started_ts, ended_ts) VALUES (?1, 'p', 'done', ?2, ?2)",
                params![s, now()],
            )?;
            Ok(t)
        })
        .unwrap();
    if !more.is_empty() {
        sql(e, &format!("UPDATE tasks SET {more} WHERE id = ?1"), id);
    }
    id
}

/// Whose move it is, read for the task alone, and the same read for all tasks in one go, as the state is.
pub(in crate::engine) fn said(e: &Engine, id: i64) -> Value {
    let holds = waits::HoldsAll::default();
    let mut row = e.row("tasks", id).unwrap();
    row["pending"] = json!(0);
    let alone = e.move_of(&row, &holds, None);
    let (_, rows) = e.at_once(None, |_| Ok(())).unwrap();
    assert_eq!(e.move_of(&row, &holds, Some(&rows)), alone);
    alone
}

/// [`Engine::add_moves`] with the rows as they are now.
pub(in crate::engine) fn moves(
    e: &Engine,
    tasks: &mut [Value],
    besides: usize,
    shares: &[Value],
) -> Value {
    let (_, rows) = e.at_once(None, |_| Ok(())).unwrap();
    e.add_moves(tasks, besides, shares, &rows).0
}

fn who(e: &Engine, id: i64) -> String {
    said(e, id)["who"].as_str().unwrap().to_string()
}

/// A coordinator of the project, on, with news it was not told yet.
fn coordinator(e: &Engine, project: i64) -> i64 {
    let lead = at_rest(e, project, &format!("lead_of = {project}"));
    sql(
        e,
        &format!("UPDATE projects SET lead_on = 1, lead_task = {lead} WHERE id = ?1"),
        project,
    );
    let row = json!({"from_task": lead, "from_turn": 0, "from_actor": leads::NEWS, "from_name": "Workroom",
        "to_task": lead, "text": "news", "needs_reply": 0, "reply_to": 0, "chain": 0, "hop": 0, "state": "waiting", "why": ""});
    e.db(|c| messages::write_message(c, &row)).unwrap();
    lead
}

/// What was seen once: ten tasks at rest, all said to wait for the person, who had two of them to look at.
#[test]
fn of_ten_tasks_at_rest_two_are_the_persons() {
    let (_dir, e) = engine("moves-ten", "");
    let p = project(&e);
    let lead = coordinator(&e, p);
    let parent = at_rest(&e, p, "state = 'working'");
    let named = format!("driver = 'name:night-build', driver_ts = {}", now());
    let script = format!("driver = 'script', driver_ts = {}", now());
    let of_lead = format!("source = 'lead:{lead}'");
    let of_parent = format!("parent_id = {parent}");
    let mine = [at_rest(&e, p, ""), at_rest(&e, p, "")];
    let others: Vec<i64> = [
        &named, &named, &named, &script, &script, &of_lead, &of_lead, &of_parent,
    ]
    .iter()
    .map(|m| at_rest(&e, p, m))
    .collect();
    // One of the two asks for something, whoever made it.
    sql(&e, "INSERT INTO permissions (task_id, session_id, turn_id, request_id, tool, input, state, asked_ts) VALUES (?1, 1, 1, 'r', 'Bash', '{}', 'pending', 1)", mine[1]);
    sql(
        &e,
        "UPDATE tasks SET driver = 'script' WHERE id = ?1",
        mine[1],
    );
    let mut rows = e
        .db(|c| db::rows(c, "SELECT * FROM tasks WHERE lead_of = 0 ORDER BY id", []))
        .unwrap();
    let all = moves(&e, &mut rows, 0, &[]);
    assert_eq!(all["count"], 2, "{all}");
    assert_eq!(all["tasks"], json!(mine));
    assert_eq!(all["others"], json!(others));
    // The list of `workroom task` says the same of each.
    let list = e.tasks_standing(Some(p), false).unwrap();
    let yours: Vec<i64> = list["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["needs_you"] == true && t["id"] != json!(lead))
        .map(|t| t["id"].as_i64().unwrap())
        .collect();
    assert_eq!(yours, [mine[1], mine[0]]);
    assert_eq!(said(&e, mine[1])["level"], "stops");
    assert_eq!(said(&e, others[0])["words"], "waiting for night-build");
    assert_eq!(said(&e, others[3])["words"], "waiting for a script");
    // What is held or proposed counts too; a folder asked for stands for its task, which is not counted twice.
    let shares = [json!({"task_id": mine[0]})];
    sql(&e, "INSERT INTO shares (project_id, task_id, what, state, by, ts) VALUES (1, ?1, 'x', 'asked', 'agent', 1)", mine[0]);
    for r in rows.iter_mut() {
        r["pending"] = json!(i64::from(r["id"] == json!(mine[1])));
    }
    assert_eq!(moves(&e, &mut rows, 3, &shares)["count"], 5);
}

/// In the line of finished work a task goes by itself. Where the line stands still, something in the person's own folder
/// is in the way, whoever drives the task; one that was sent back is for whoever drives it.
#[test]
fn a_task_in_the_line_of_finished_work_is_nobodys_until_the_line_stands_still() {
    let (_dir, e) = engine("moves-line", "");
    let p = project(&e);
    let id = at_rest(&e, p, &format!("driver = 'name:ci', driver_ts = {}", now()));
    sql(&e, &format!("INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen) VALUES (?1, {p}, 1, 1, 1, 'waits', 'aa')"), id);
    assert_eq!(who(&e, id), "");
    sql(
        &e,
        "UPDATE finish_line SET still = 'an edit of yours is in the way' WHERE task_id = ?1",
        id,
    );
    assert_eq!(
        (who(&e, id), &said(&e, id)["level"]),
        ("you".into(), &json!("stops"))
    );
    sql(
        &e,
        "UPDATE finish_line SET state = 'left', still = '' WHERE task_id = ?1",
        id,
    );
    assert_eq!(
        (who(&e, id), &said(&e, id)["why"]),
        ("maker".into(), &json!("sent_back"))
    );
    e.driven_by(id, &Driver::Person);
    assert_eq!(
        (who(&e, id), &said(&e, id)["level"]),
        ("you".into(), &json!("turn"))
    );
}

#[test]
fn an_answer_is_read_below_the_things_that_stop_work() {
    let (_dir, e) = engine("moves-levels", "");
    let p = project(&e);
    let same = at_rest(&e, p, "base_sha = 'aa', head_sha = 'aa'");
    assert_eq!(
        (
            said(&e, same)["why"].clone(),
            said(&e, same)["level"].clone()
        ),
        (json!("answer"), json!("read"))
    );
    // Commits that cannot be read are never said to have changed nothing.
    let other = at_rest(&e, p, "base_sha = 'aa', head_sha = 'bb'");
    assert_eq!(said(&e, other)["why"], "ready");
    // Nor is a task whose work is still in its sandbox.
    sql(
        &e,
        "UPDATE sessions SET work_pending = 'x' WHERE task_id = ?1",
        same,
    );
    assert_eq!(said(&e, same)["why"], "ready");
    // Put away by the person: nobody's, until something happens on it.
    sql(
        &e,
        "UPDATE tasks SET archived_ts = created_ts + 5 WHERE id = ?1",
        other,
    );
    assert_eq!(who(&e, other), "");
    for state in ["new", "working", "merged", "done"] {
        let t = at_rest(&e, p, &format!("state = '{state}'"));
        assert_eq!(who(&e, t), "", "{state}");
    }
}

/// Whose move an archived task is, and its unread notices, where it comes to rest at `rest` and its archive was at 100.
fn rested(e: &Engine, id: i64, rest: i64) -> (String, i64) {
    for text in [
        "UPDATE tasks SET state = 'idle', archived_ts = 100 WHERE id = ?1".to_string(),
        format!("INSERT INTO events (ts, task_id, session_id, kind, data) VALUES ({rest}, ?1, 0, 'state', '{{}}')"),
        format!("INSERT OR REPLACE INTO notices (key, kind, task_id, title, ts) VALUES ('turn-' || ?1, 'ready', ?1, 't', {rest})"),
    ] {
        sql(e, &text, id);
    }
    e.read_settled_notices(id);
    let unread = "SELECT COUNT(*) AS n FROM notices WHERE task_id = ?1 AND read_ts = 0";
    let unread = e.db(|c| db::one(c, unread, params![id])).unwrap().unwrap();
    (who(e, id), unread["n"].as_i64().unwrap())
}

#[test]
fn within_the_second_of_the_archive_only_what_worked_then_ended_after_it() {
    let (_dir, e) = engine("moves-archive-second", "");
    let p = project(&e);
    let (away, shows) = ((String::new(), 0), ("you".to_string(), 1));
    let works = at_rest(&e, p, "state = 'working'");
    e.archive(works, &json!({})).unwrap();
    assert_eq!(rested(&e, works, 100), shows);
    // At rest when it was archived: also where its rest writes another row after that.
    let rests = at_rest(&e, p, "");
    e.archive(rests, &json!({})).unwrap();
    for _ in 0..2 {
        assert_eq!(rested(&e, rests, 100), away);
    }
    assert_eq!(rested(&e, rests, 101), shows);
    // Brought back and archived again at rest: what it did at the first archive counts no more.
    for archived in [false, true] {
        e.archive(works, &json!({"archived": archived})).unwrap();
    }
    assert_eq!(rested(&e, works, 100), away);
    // Archived before Workroom kept whether it worked then.
    let before = at_rest(&e, p, "state = 'working', archived_ts = 100");
    assert_eq!(rested(&e, before, 100), away);
    assert_eq!(rested(&e, before, 101), shows);
}

#[test]
fn a_task_stopped_as_its_project_is_archived_stays_away() {
    let (_dir, e) = engine("moves-archive-project", "");
    let p = project(&e);
    // Its stop has not ended yet when the tasks are archived.
    let id = at_rest(&e, p, "state = 'working'");
    let said = e.archive_project(p, &json!({})).unwrap();
    assert_eq!(said["tasks"], json!([id]));
    assert_eq!(e.row("tasks", id).unwrap()["state"], "working");
    assert_eq!(rested(&e, id, 100), (String::new(), 0));
}

#[test]
fn a_task_becomes_the_persons_when_its_maker_is_quiet_and_says_since_when() {
    let (_dir, e) = engine("moves-quiet", "");
    let p = project(&e);
    let old = now() - 5 * 3600;
    let id = at_rest(
        &e,
        p,
        &format!("created_ts = {old}, driver = 'name:night-build', driver_ts = {old}"),
    );
    let s = said(&e, id);
    assert_eq!(
        (&s["who"], &s["quiet"]),
        (&json!("you"), &json!(true)),
        "{s}"
    );
    assert_eq!(s["words"], "night-build has not looked since");
    assert_eq!(s["seen"], json!(old));
    // The bell says so once, and any command under the name takes the task back.
    e.moves_tick();
    e.moves_tick();
    let bell = e.notices_view(None).unwrap();
    assert_eq!(bell["unread"], 1, "{bell}");
    assert!(bell["notices"][0]["body"]
        .as_str()
        .unwrap()
        .contains("night-build has not looked"));
    e.heard_from(&Driver::Named("someone-else".into()), Some(id));
    assert_eq!(who(&e, id), "you");
    e.heard_from(&Driver::Named("night-build".into()), None);
    assert_eq!(who(&e, id), "maker");
    // Quiet is counted from when there was something to look at.
    let fresh = at_rest(&e, p, &format!("driver = 'script', driver_ts = {old}"));
    assert_eq!(who(&e, fresh), "maker");
    // The setting: five hours are not too long, and 0 is for as long as it likes.
    for hours in ["6", "0"] {
        let (_dir, e) = engine(
            &format!("moves-quiet-{hours}"),
            &format!("[tasks]\nmaker_quiet_hours = {hours}\n"),
        );
        let p = project(&e);
        let id = at_rest(
            &e,
            p,
            &format!("created_ts = {old}, driver = 'script', driver_ts = {old}"),
        );
        assert_eq!(who(&e, id), "maker", "{hours}");
    }
}

#[test]
fn a_coordinator_has_the_next_move_while_news_waits_for_it() {
    let (_dir, e) = engine("moves-lead", "");
    let p = project(&e);
    let lead = coordinator(&e, p);
    let id = at_rest(&e, p, &format!("source = 'lead:{lead}'"));
    assert_eq!(
        said(&e, id)["words"],
        "waiting for the project's coordinator"
    );
    // The bell keeps still for it, and speaks once it has looked and left the task.
    let ready = || Notice {
        key: "ready-1".into(),
        kind: "ready",
        task_id: id,
        room_id: 0,
        title: "t is ready for you".into(),
        body: String::new(),
    };
    lock(&e.lead_settling).insert(p);
    e.notice(ready());
    assert_eq!(e.notices_view(None).unwrap()["unread"], 0);
    e.moves_tick();
    assert_eq!(e.notices_view(None).unwrap()["unread"], 0);
    lock(&e.lead_settling).remove(&p);
    sql(
        &e,
        "UPDATE messages SET state = 'delivered', delivered_turn = 3, delivered_ts = 1 WHERE to_task = ?1",
        lead,
    );
    assert_eq!(who(&e, id), "you");
    assert_eq!(said(&e, id)["words"], "");
    e.moves_tick();
    assert_eq!(e.notices_view(None).unwrap()["unread"], 1);
    // The next one is news to the coordinator again. When it has looked before the clock does, the clock tells it, once.
    e.notice(Notice {
        key: "ready-2".into(),
        ..ready()
    });
    assert_eq!(e.notices_view(None).unwrap()["unread"], 1);
    // "Mark all read" is of what the person saw: not of this one, which they are told after.
    let marked = e.notices_mark(None, &json!({"all": true}), "read").unwrap();
    assert_eq!(marked["unread"], 0);
    lock(&e.lead_settling).remove(&p);
    sql(
        &e,
        "UPDATE messages SET state = 'delivered', delivered_turn = 3, delivered_ts = 1 WHERE to_task = ?1",
        lead,
    );
    e.moves_tick();
    e.moves_tick();
    assert_eq!(e.notices_view(None).unwrap()["unread"], 1);
    // While it works it may still look; in a paused project it never will.
    sql(&e, "UPDATE tasks SET state = 'working' WHERE id = ?1", lead);
    assert_eq!(who(&e, id), "maker");
    sql(&e, "UPDATE projects SET paused_ts = 1 WHERE id = ?1", p);
    assert_eq!(who(&e, id), "you");
}

#[test]
fn the_bell_of_a_task_its_coordinator_drives_waits_and_rings_once() {
    let (_dir, e) = engine("moves-bell-waits", "");
    let p = project(&e);
    let lead = coordinator(&e, p);
    let id = at_rest(&e, p, &format!("source = 'lead:{lead}'"));
    let tell = || {
        e.notice(Notice {
            key: "ready-1".into(),
            kind: "ready",
            task_id: id,
            room_id: 0,
            title: "t is ready for you".into(),
            body: String::new(),
        });
    };
    let rung = || {
        e.notices_view(None).unwrap()["notices"]
            .as_array()
            .unwrap()
            .len()
    };
    // The coordinator has it to look at. Told twice, one is put aside, and the bell is still.
    lock(&e.lead_settling).insert(p);
    tell();
    tell();
    assert_eq!((rung(), e.notices_put_aside().len()), (0, 1));
    // It looked and left it: the bell rings, once, however often the clock looks and it is told again.
    lock(&e.lead_settling).remove(&p);
    sql(
        &e,
        "UPDATE messages SET state = 'delivered', delivered_turn = 3, delivered_ts = 1 WHERE to_task = ?1",
        lead,
    );
    for _ in 0..2 {
        e.moves_tick();
        tell();
        assert_eq!((rung(), e.notices_put_aside().len()), (1, 0));
    }
}

#[test]
fn a_maker_its_workflow_is_moving_still_has_its_task_to_look_at() {
    let (_dir, e) = engine("moves-parent-moved", "");
    let p = project(&e);
    // Between a move and what its new step does on entering, the maker's row reads as at rest.
    let parent = at_rest(&e, p, "");
    let made = at_rest(&e, p, &format!("parent_id = {parent}"));
    assert_eq!(who(&e, made), "you");
    let claim = e.flow_claim(parent).ok().unwrap();
    assert_eq!(who(&e, made), "maker");
    drop(claim);
    assert_eq!(who(&e, made), "you");
}

#[test]
fn a_task_read_in_the_middle_of_a_move_is_nobodys_also_when_the_move_has_ended_since() {
    let (_dir, e) = engine("moves-read-moved", "");
    let p = project(&e);
    let id = at_rest(&e, p, "");
    let claim = e.flow_claim(id).ok().unwrap();
    assert_eq!(said(&e, id)["why"], "working");
    let view = e.task_view(id).unwrap();
    drop(claim);
    assert_eq!(who(&e, id), "you");
    let view = e.with_move(view);
    assert_eq!(
        (&view["task"]["move"]["who"], &view["task"]["move"]["why"]),
        (&json!(""), &json!("working"))
    );
    assert!(view["task"].get("acted_on").is_none());
    assert_eq!(
        e.with_move(e.task_view(id).unwrap())["task"]["move"]["who"],
        "you"
    );
}

/// A task at rest whose copy is in the middle of an update: the project removed `gone`, which the task changed.
fn updated(e: &Engine, p: i64, wt: &Path) -> i64 {
    std::fs::create_dir(wt).unwrap();
    git_in(
        wt,
        "git init -q -b main . && echo a > gone && git add . && git commit -qm a && git checkout -qb task \
         && echo b > gone && git commit -qam b && git checkout -q main && git rm -q gone && git commit -qm c \
         && git checkout -q task; git merge -q main",
    );
    at_rest(e, p, &format!("worktree = '{}'", wt.display()))
}

fn git_in(wt: &Path, script: &str) {
    let who = "git() { command git -c user.name=a -c user.email=a@example.invalid \"$@\"; }";
    let mut sh = std::process::Command::new("sh");
    let sh = sh.args(["-c", &format!("{who}\n{script}")]);
    sh.current_dir(wt).output().unwrap();
}

#[test]
fn a_choice_between_two_versions_is_the_persons_however_the_question_came() {
    let (dir, e) = engine("moves-choice", "");
    let p = project(&e);
    let wt = dir.join("copy");
    let id = updated(&e, p, &wt);
    let choice = |e: &Engine| {
        let said = said(e, id);
        assert_eq!(said["why"] == "choice", !said["choice"].is_null(), "{said}");
        said["choice"].as_str().map(str::to_string)
    };
    let waits = Some("Two versions wait for your choice: gone".to_string());
    assert_eq!(choice(&e), None, "an update is under way, and nobody asked");
    // Put aside before: the question is news.
    e.put_later(id, &json!({})).ok().unwrap();
    assert!(said(&e, id)["later"].is_object());
    let asked = json!({"text": "x", "ask_versions": ["gone"]});
    e.emit(id, 0, "note", asked);
    assert_eq!(choice(&e), waits, "with no turn");
    let now_said = said(&e, id);
    assert_eq!(
        (&now_said["who"], &now_said["level"]),
        (&json!("you"), &json!("stops"))
    );
    // Whoever drives the task: only the person can choose.
    sql(&e, "UPDATE tasks SET driver = 'script' WHERE id = ?1", id);
    assert_eq!(who(&e, id), "you");
    let turn = |state: &str, outcome: &str| {
        let set = format!("UPDATE turns SET state = '{state}', outcome = '{outcome}' WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1)");
        sql(&e, &set, id);
    };
    for (state, outcome) in [
        ("stopped", ""),
        ("failed", "other"),
        ("failed", versions::WAITS),
    ] {
        turn(state, outcome);
        assert_eq!(choice(&e), waits, "after a turn that ended {state}");
    }
    // A check that runs, or that its step waits for, keeps nobody from choosing: the page says what the command does.
    let same_as_the_command = |when: &str| {
        let (page, command) = (said(&e, id), e.task_status(id, 0).unwrap()["move"].take());
        assert_eq!(page["choice"].as_str(), waits.as_deref(), "{when}");
        for of in ["who", "why", "level", "choice"] {
            assert_eq!(page[of], command[of], "{when}: {of}");
        }
    };
    for (state, outcome) in [("done", ""), ("failed", versions::WAITS)] {
        turn(state, outcome);
        lock(&e.checking).insert(id, None);
        same_as_the_command("a check runs");
        lock(&e.checking).remove(&id);
        let waits_for_it = r#"flow = '{"running": {"action": "run_check"}}'"#;
        for (flow, when) in [
            (waits_for_it, "its step waits for it"),
            ("flow = ''", "after"),
        ] {
            sql(&e, &format!("UPDATE tasks SET {flow} WHERE id = ?1"), id);
            same_as_the_command(when);
        }
    }
    let follows = e.following(id);
    assert_eq!(choice(&e), None, "what follows its turn is not over");
    drop(follows);
    let claim = e.flow_claim(id).ok().unwrap();
    assert_eq!(choice(&e), None, "its workflow acts on it");
    let view = e.task_view(id).unwrap();
    drop(claim);
    let view = e.with_move(view);
    assert_eq!(view["task"]["move"]["why"], "working", "read meanwhile");
    sql(&e, "UPDATE tasks SET state = 'working' WHERE id = ?1", id);
    assert_eq!(choice(&e), None, "its agent works");
    sql(&e, "UPDATE tasks SET state = 'idle' WHERE id = ?1", id);
    sql(&e, "INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, prompt, preface, request, by, principal, extra, again, chain, hop) VALUES (?1, 1, 1, 1, 'turn', '', 0, 'p', '', '', '', '', '', '', 0, 0)", id);
    assert_eq!(choice(&e), None, "a turn of it stands in the line");
    sql(&e, "DELETE FROM turn_line WHERE task_id = ?1", id);
    assert_eq!(choice(&e), waits);
    // The question of an update before this one.
    let set = "UPDATE events SET ts = ts - 100000 WHERE task_id = ?1";
    sql(&e, set, id);
    assert_eq!(choice(&e), None);
    sql(&e, &set.replace('-', "+"), id);
    assert_eq!(choice(&e), waits);
    // Settled, while the last turn still says the old words and the update is under way.
    git_in(&wt, "git rm -q gone");
    assert!(worktree::merging(&wt));
    assert_eq!(choice(&e), None);
    assert_ne!(said(&e, id)["level"], "stops");
}

/// A task that made items waits for them only where its step says what follows their end.
#[test]
fn items_whose_end_does_nothing_hide_no_failed_turn() {
    let (_dir, e) = engine("moves-items", "");
    let p = project(&e);
    let parsed = json!({"steps": [{"id": "listens", "on": {"children_done": ["start_agent"]}}, {"id": "not", "on": {}}]});
    let add = "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('v', 'own', '', ?1, 1)";
    e.db(|c| db::exec(c, add, params![parsed.to_string()]))
        .unwrap();
    for (step, last, why, whose) in [
        ("listens", "failed", "waits_for_items", ""),
        ("not", "failed", "failed", "you"),
        ("not", "done", "ready", "you"),
    ] {
        let id = at_rest(&e, p, &format!("workflow = 'own', workflow_sha = 'v', step = '{step}', flow = '{{\"kids\": \"waiting\"}}', base_sha = 'aa', head_sha = 'bb'"));
        sql(&e, &format!("UPDATE turns SET state = '{last}' WHERE session_id = (SELECT id FROM sessions WHERE task_id = ?1)"), id);
        let of = said(&e, id);
        assert_eq!(
            (&of["why"], &of["who"]),
            (&json!(why), &json!(whose)),
            "{step} {last}"
        );
    }
}

#[test]
fn whoever_writes_to_a_task_has_its_next_move() {
    let (_dir, e) = engine("moves-write", "");
    let p = project(&e);
    let lead = coordinator(&e, p);
    let id = at_rest(&e, p, &format!("source = 'lead:{lead}'"));
    let driver = || e.row("tasks", id).unwrap()["driver"].clone();
    e.driven_by(id, &Driver::Person);
    assert_eq!((driver(), who(&e, id)), (json!("person"), "you".into()));
    // Another task's message changes nothing; the coordinator's takes the task back.
    e.maker_wrote(id + 1, id);
    assert_eq!(driver(), "person");
    e.maker_wrote(lead, id);
    assert_eq!((driver(), who(&e, id)), (json!(""), "maker".into()));
    // A task the person made is theirs with nothing written, until a script writes to it.
    let own = at_rest(&e, p, "");
    e.driven_by(own, &Driver::Person);
    assert_eq!(e.row("tasks", own).unwrap()["driver"], "");
    e.driven_by(own, &Driver::Named("ci".into()));
    assert_eq!(said(&e, own)["maker"]["name"], "ci");
    // Given to the person, with a reason, however lately its driver called.
    e.hand_over(own, &Driver::Named("ci".into()), "look at the colours")
        .unwrap();
    let s = said(&e, own);
    assert_eq!(s["who"], "you");
    assert_eq!(s["words"], "ci gave it to you: look at the colours");
    e.driven_by(own, &Driver::Person);
    assert_eq!(said(&e, own)["words"], "");
}

#[test]
fn a_driver_is_a_person_a_script_or_a_name() {
    assert_eq!(Driver::read(""), Ok(Driver::Person));
    assert_eq!(Driver::read("script"), Ok(Driver::Script));
    let named = Driver::read("name: nächtlicher Bau ").unwrap();
    assert_eq!(named, Driver::Named("nächtlicher Bau".into()));
    assert_eq!(Driver::read(&named.kept()), Ok(named));
    for bad in [
        "root",
        "name:",
        "name:a\nb",
        &format!("name:{}", "x".repeat(61)),
        // Workroom's own words for the person and for its kinds of maker.
        "name:you",
        "name: You ",
        "name:PERSON",
        "name:Script",
        "name:coordinator",
        "name:Workroom",
        // And as it says them in a sentence, however they are written.
        "name:a script",
        "name:A  Script",
        "name:the person",
        "name:the project's coordinator",
        "name:The project’s Coordinator",
        "name:project's coordinator",
        "name:the task that made it, “Plan”",
    ] {
        assert!(Driver::read(bad).is_err(), "{bad:?}");
    }
    for good in [
        "scripts",
        "a scripted run",
        "the night build",
        "coordinator 2",
    ] {
        assert!(Driver::read(&format!("name:{good}")).is_ok(), "{good:?}");
    }
    // What this file itself says of a maker cannot be a name.
    let none = AtOnce::default();
    for maker in [
        Maker::Person,
        Maker::Command(Driver::Script),
        Maker::Coordinator(1),
        Maker::Task(1),
    ] {
        let said = maker_said(&maker, &none).2;
        for said in [capital(&said), said] {
            assert!(Driver::read(&format!("name:{said}")).is_err(), "{said:?}");
        }
    }
    // Characters that are not seen: alone they are a blank name, and in "you" they read as the person.
    for c in [
        '\u{200c}',
        '\u{200d}',
        '\u{ad}',
        '\u{34f}',
        '\u{fe00}',
        '\u{fe0f}',
        '\u{e0100}',
        '\u{e01ef}',
        '\u{e0001}',
        '\u{e0020}',
        '\u{e007f}',
        '\u{115f}',
        '\u{1160}',
        '\u{3164}',
        '\u{ffa0}',
        '\u{180b}',
        '\u{180e}',
        '\u{2061}',
        '\u{206f}',
        '\u{fff9}',
        '\u{1d173}',
        '\u{2800}',
        '\u{7}',
        '\u{9f}',
    ] {
        for name in [format!("{c}"), format!("y{c}ou"), format!("ci{c}")] {
            assert!(Driver::read(&format!("name:{name}")).is_err(), "{name:?}");
        }
    }
    // Characters that end a line, turn it round or hide in it, in a name and in why a task is given over.
    let (_dir, e) = engine("moves-one-line", "");
    let p = project(&e);
    let id = at_rest(&e, p, "driver = 'name:ci'");
    let ci = Driver::Named("ci".into());
    for c in [
        '\n', '\u{85}', '\u{2028}', '\u{2029}', '\u{200b}', '\u{200e}', '\u{202e}', '\u{2066}',
        '\u{61c}', '\u{feff}',
    ] {
        let text = format!("look{c}here");
        assert!(Driver::read(&format!("name:{text}")).is_err(), "{text:?}");
        let no = e.hand_over(id, &ci, &text).unwrap_err();
        assert_eq!((no.status, who(&e, id)), (400, "maker".into()), "{text:?}");
    }
    e.hand_over(id, &ci, "look at the colours – please")
        .unwrap();
    assert_eq!(who(&e, id), "you");
}

/// What a script's try left is told of once it is the person's. A try that was followed by another one is not: only what
/// the last one came to is news then.
#[test]
fn a_failure_put_aside_is_never_told_once_the_task_worked_again() {
    let (_dir, e) = engine("moves-bell-again", "");
    let p = project(&e);
    let id = at_rest(&e, p, &format!("driver = 'script', driver_ts = {}", now()));
    let fails = |turn: i64| {
        e.notice(Notice {
            key: format!("failed-{turn}"),
            kind: "failed",
            task_id: id,
            room_id: 0,
            title: format!("t: turn {turn} failed"),
            body: String::new(),
        })
    };
    fails(1);
    assert_eq!(e.notices_put_aside().len(), 1);
    // The script tries again before the clock looks, and that fails too.
    e.set_task(id, TaskState::Working, "");
    assert_eq!(e.notices_put_aside().len(), 0);
    e.set_task(id, TaskState::Idle, "");
    fails(2);
    // Then the task becomes the person's.
    sql(&e, "UPDATE tasks SET driver = 'person' WHERE id = ?1", id);
    e.moves_tick();
    let bell = e.notices_view(None).unwrap();
    let told: Vec<&Value> = bell["notices"].as_array().unwrap().iter().collect();
    assert_eq!(told.len(), 1, "{bell}");
    assert_eq!(told[0]["title"], "t: turn 2 failed");
}

/// News that only waits because the coordinator was started as often as it may be in a day starts nobody.
#[test]
fn a_coordinator_that_cannot_be_started_any_more_holds_no_task() {
    let (_dir, e) = engine("moves-lead-cap", "");
    let p = project(&e);
    let lead = coordinator(&e, p);
    let id = at_rest(&e, p, &format!("source = 'lead:{lead}'"));
    sql(&e, "UPDATE turns SET by = 'workroom' WHERE id = ?1", 1);
    sql(&e, "UPDATE projects SET lead_wakes = 1 WHERE id = ?1", p);
    assert_eq!(who(&e, id), "maker");
    // The one start of the day was yesterday's: it may be started.
    let started = |ago: i64| {
        let row = json!({"from_task": lead, "from_turn": 0, "from_actor": leads::NEWS, "from_name": "Workroom",
            "to_task": lead, "text": "old", "needs_reply": 0, "reply_to": 0, "chain": 0, "hop": 0, "state": "delivered", "why": ""});
        let (m, _) = e.db(|c| messages::write_message(c, &row)).unwrap();
        let at = now() - ago;
        sql(
            &e,
            &format!("UPDATE messages SET delivered_turn = 1, delivered_ts = {at} WHERE id = ?1"),
            m,
        );
        sql(
            &e,
            "UPDATE turns SET principal = 'message:' || ?1 WHERE id = 1",
            m,
        );
    };
    started(90_000);
    assert_eq!(who(&e, id), "maker");
    // It was today's: what waits, or settles, waits for its next turn, whoever starts that.
    started(60);
    assert_eq!(who(&e, id), "you");
    lock(&e.lead_settling).insert(p);
    assert_eq!(who(&e, id), "you");
    lock(&e.lead_settling).remove(&p);
    sql(
        &e,
        &format!(
            "UPDATE messages SET from_actor = '{}' WHERE to_task = ?1 AND state = 'waiting'",
            leads::NEWS_WAITS
        ),
        lead,
    );
    assert_eq!(who(&e, id), "you");
    // At work, it reads all that waits.
    sql(&e, "UPDATE tasks SET state = 'working' WHERE id = ?1", lead);
    assert_eq!(who(&e, id), "maker");
}

/// What the quick check after a turn found is a next move as a failed check is: its maker's first. Not once a check of all
/// the work has looked at the same commit, and nobody's while that quick check still runs.
#[test]
fn what_a_quick_check_found_is_its_makers_to_look_at() {
    let (_dir, e) = engine("moves-quick", "");
    let p = project(&e);
    let columns = "check_command = 'x', quick_check = 'q', check_when = 'finish'";
    sql(&e, &crate::project_folder::set(columns, 1), p);
    let found = |more: &str| {
        let id = at_rest(&e, p, &format!("head_sha = 'a'{more}"));
        sql(&e, "INSERT INTO quick_checks (task_id, head, command, state, started_ts) VALUES (?1, 'a', 'q', 'found', 1)", id);
        id
    };
    let script = format!(", driver = 'script', driver_ts = {}", now());
    let (own, scripts) = (found(""), found(&script));
    for (id, whose) in [(own, "you"), (scripts, "maker")] {
        let said = said(&e, id);
        assert_eq!(
            (&said["who"], &said["why"]),
            (&json!(whose), &json!("quick_check_found"))
        );
    }
    lock(&e.quick_after).insert(own, quick_after::Runs { n: 1, row: 1 });
    assert_eq!(said(&e, own)["why"], "working");
    lock(&e.quick_after).remove(&own);
    sql(&e, &format!("INSERT INTO checks (task_id, project_id, head, command, by, state, started_ts) VALUES (?1, {p}, 'a', 'x', 'workroom', 'passed', 1)"), own);
    assert_ne!(said(&e, own)["why"], "quick_check_found");
}

/// The page asks for the state often: what it takes to say whose move each task waits for is read for all of them at
/// once, and git is asked once for two commits, also over a restart.
#[test]
fn the_state_asks_no_more_for_more_tasks_at_rest() {
    let dir = testdir::TestDir::new("wr", "moves-count");
    let repo = dir.join("repo");
    std::fs::create_dir(&repo).unwrap();
    let ran = std::process::Command::new("git")
        .current_dir(&repo)
        .args(["init", "-q", "-b", "main"])
        .status();
    assert!(ran.unwrap().success());
    let commit = |text: &str| {
        std::fs::write(repo.join("a.txt"), text).unwrap();
        worktree::commit_all(&repo, text, "test").unwrap();
        worktree::head(&repo).unwrap()
    };
    // The same files as at first, by way of others.
    let (first, second, back) = (commit("one"), commit("two"), commit("one"));

    let e = crate::engine::tests::engine_in(&dir, "");
    let p = e
        .db(|c| crate::project_folder::for_a_test(c, "p", &repo.to_string_lossy()))
        .unwrap();
    let lead = coordinator(&e, p);
    let parent = at_rest(&e, p, "state = 'working'");
    let ten_more = || {
        for n in 0..10 {
            let maker = match n {
                0 | 1 => "driver = ''".to_string(),
                2 | 3 => format!("driver = 'script', driver_ts = {}", now()),
                4 | 5 => format!("driver = 'name:ci', driver_ts = {}", now()),
                6 | 7 => format!("source = 'lead:{lead}'"),
                _ => format!("parent_id = {parent}"),
            };
            let head = if n % 2 == 0 { &back } else { &second };
            let id = at_rest(
                &e,
                p,
                &format!("{maker}, base_sha = '{first}', head_sha = '{head}'"),
            );
            // On its workflow, as every task is; one in two with a failed check, on the commit it is at.
            sql(&e, &format!("UPDATE tasks SET workflow = w.workflow, workflow_sha = w.sha, step = 'doing' FROM workflow_versions w WHERE w.workflow = '{}' AND tasks.id = ?1", crate::workflows::BUILTIN), id);
            if n % 2 == 1 {
                sql(&e, &format!("INSERT INTO checks (task_id, project_id, head, command, by, state, started_ts) VALUES (?1, {p}, '{head}', 'x', 'workroom', 'failed', 1)"), id);
            }
        }
    };
    let read = |e: &Engine| {
        let state = e.state().unwrap();
        let before = db::RUN.get();
        assert_eq!(e.state().unwrap()["needs_you"], state["needs_you"]);
        (db::RUN.get() - before, state)
    };
    ten_more();
    let (few, state) = read(&e);
    let whys: BTreeSet<&str> = state["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["move"]["why"].as_str())
        .collect();
    assert!(
        whys.contains("answer") && whys.contains("check_failed"),
        "{whys:?}"
    );
    for _ in 0..5 {
        ten_more();
    }
    let (many, state) = read(&e);
    assert_eq!(state["tasks"].as_array().unwrap().len(), 62);
    assert_eq!(
        many, few,
        "queries of one reading: 60 tasks at rest, and 10"
    );
    // Thirty of the tasks are at one pair of commits; the others are known by their failed check.
    let asked = |e: &Engine| e.moves.git_asked.load(Ordering::SeqCst);
    assert_eq!(asked(&e), 1);
    e.moves_tick();
    let needs = state["needs_you"].clone();
    drop(e);
    let e = crate::engine::tests::engine_in(&dir, "");
    // It only says that it works, and a start puts such a task at rest: it is at work again.
    sql(
        &e,
        "UPDATE tasks SET state = 'working' WHERE id = ?1",
        parent,
    );
    let (_, state) = read(&e);
    assert_eq!(
        (asked(&e), &state["needs_you"]["count"]),
        (0, &needs["count"])
    );
}
