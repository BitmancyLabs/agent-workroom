use super::*;

fn engine(name: &str, settings: &str) -> (testdir::TestDir, Arc<Engine>) {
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
            flags: Vec::new(),
            settings_at_start: Vec::new(),
            page_port: None,
        },
    )
    .unwrap();
    (dir, engine)
}

fn sql(e: &Engine, text: &str, id: i64) {
    e.db(|c| db::exec(c, text, params![id])).unwrap();
}

fn project(e: &Engine) -> i64 {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = format!("/nonexistent/{}", NEXT.fetch_add(1, Ordering::SeqCst));
    e.db(|c| crate::project_folder::for_a_test(c, "p", &folder))
        .unwrap()
}

/// A task at rest just now, its last turn done; `more` sets columns of its row.
fn at_rest(e: &Engine, project: i64, more: &str) -> i64 {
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

fn said(e: &Engine, id: i64) -> Value {
    let mut row = e.row("tasks", id).unwrap();
    row["pending"] = json!(0);
    e.move_of(&row, &waits::HoldsAll::default())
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
    let all = e.add_moves(&mut rows, 0, &[]);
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
    assert_eq!(e.add_moves(&mut rows, 3, &shares)["count"], 5);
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
    // Two versions to choose from stop work, whoever drives the task.
    let choice = at_rest(&e, p, &format!("driver = 'script', driver_ts = {}", now()));
    sql(&e, &format!("UPDATE turns SET state = 'failed', outcome = '{}: a.txt' WHERE session_id IN (SELECT id FROM sessions WHERE task_id = ?1)", versions::WAITS), choice);
    assert_eq!(
        (
            said(&e, choice)["why"].clone(),
            said(&e, choice)["level"].clone()
        ),
        (json!("choice"), json!("stops"))
    );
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
    let bell = e.notices_view().unwrap();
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
    assert_eq!(e.notices_view().unwrap()["unread"], 0);
    e.moves_tick();
    assert_eq!(e.notices_view().unwrap()["unread"], 0);
    lock(&e.lead_settling).remove(&p);
    sql(
        &e,
        "UPDATE messages SET state = 'delivered', delivered_turn = 3, delivered_ts = 1 WHERE to_task = ?1",
        lead,
    );
    assert_eq!(who(&e, id), "you");
    assert_eq!(said(&e, id)["words"], "");
    e.moves_tick();
    assert_eq!(e.notices_view().unwrap()["unread"], 1);
    // The next one is news to the coordinator again. When it has looked before the clock does, the clock tells it, once.
    e.notice(Notice {
        key: "ready-2".into(),
        ..ready()
    });
    assert_eq!(e.notices_view().unwrap()["unread"], 1);
    // "Mark all read" is of what the person saw: not of this one, which they are told after.
    let marked = e.notices_mark(&json!({"all": true}), "read").unwrap();
    assert_eq!(marked["unread"], 0);
    lock(&e.lead_settling).remove(&p);
    sql(
        &e,
        "UPDATE messages SET state = 'delivered', delivered_turn = 3, delivered_ts = 1 WHERE to_task = ?1",
        lead,
    );
    e.moves_tick();
    e.moves_tick();
    assert_eq!(e.notices_view().unwrap()["unread"], 1);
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
        e.notices_view().unwrap()["notices"]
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
    ] {
        assert!(Driver::read(bad).is_err(), "{bad:?}");
    }
}
