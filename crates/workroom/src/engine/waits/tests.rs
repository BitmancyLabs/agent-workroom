use super::*;

fn engine(name: &str) -> (testdir::TestDir, Arc<Engine>) {
    let dir = testdir::TestDir::new("wr", name);
    let file = dir.join("settings.toml");
    std::fs::write(&file, "[agent]\nprogram = \"/bin/true\"\n").unwrap();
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

fn accept(e: &Engine) {
    let hash = e.consent_view().unwrap()["hash"].clone();
    e.accept_consent(hash.as_str().unwrap()).unwrap();
}

fn sql(e: &Engine, sql: &str) {
    e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
        .unwrap();
}

/// Task `id` in a project of its own, its last turn ended as `turn` says and cut for `cut_why`.
fn task(e: &Engine, id: i64, state: &str, turn: &str, cut_why: &str) {
    sql(
        e,
        &format!(
            "INSERT INTO folders (id, name, path, base_branch) VALUES ({id}, 'p', '/nonexistent/{id}', 'main');
             INSERT INTO projects (id, name, main_folder, created_ts) VALUES ({id}, 'p', {id}, 1);
             INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES ({id}, {id}, 't', 'p', '{state}', 1);
             INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES ({id}, {id}, 'author', 'claude', 'idle', 1);"
        ),
    );
    if !turn.is_empty() {
        sql(
            e,
            &format!(
                "INSERT INTO turns (id, session_id, prompt, state, started_ts, cut_why) VALUES ({id}, {id}, 'p', '{turn}', 1, '{cut_why}')"
            ),
        );
    }
}

/// The task's turn is kept to start by itself: cut by `why` (empty for the limit), or held back for a restart.
fn kept(e: &Engine, id: i64, why: &str, held: i64, since: i64) {
    sql(
        e,
        &format!(
            "INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt, why, held, cut_turn)
             VALUES ({id}, {id}, {since}, {since}, 'p', '{why}', {held}, {id})"
        ),
    );
}

fn message(e: &Engine, id: i64, rest: i64, since: i64) {
    sql(e, &format!("INSERT INTO queued (task_id, text, created_ts, rest) VALUES ({id}, 'm', {since}, {rest})"));
}

fn rests(e: &Engine, id: i64, until: i64) {
    let account = e.agent_id(id);
    e.db(|c| rest::keep_rest(c, &account, until, "five_hour", now()))
        .unwrap();
}

/// What a task says it waits for: the same in its own view, in the state's list and for `workroom task`.
fn said(e: &Engine, id: i64) -> (String, String, String) {
    let view = e.task_view(id).unwrap()["task"]["waits"].clone();
    let state = e.state().unwrap();
    let listed = state["tasks"].as_array().unwrap().iter();
    let listed = listed.clone().find(|t| t["id"] == id).unwrap()["waits"].clone();
    let status = e.task_status(id, 0).unwrap();
    assert_eq!(view, listed);
    assert_eq!(view, status["waits"]);
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    (
        text(&view["for"]),
        text(&status["standing"]),
        text(&view["why"]),
    )
}

fn is_restart(said: (String, String, String), why: &str) {
    assert_eq!(said, ("restart".into(), "restarting".into(), why.into()));
    for word in ["limit", "resting", "process", "service"] {
        assert!(!said.2.contains(word), "{}", said.2);
    }
}

#[test]
fn a_turn_a_restart_cut_or_held_back_says_so_and_no_usage_limit() {
    let (_dir, e) = engine("waits-restart");
    accept(&e);
    let update = restart::cut_words(true, false);
    task(&e, 1, "idle", "interrupted", &update);
    task(
        &e,
        2,
        "idle",
        "interrupted",
        &restart::cut_words(false, true),
    );
    task(&e, 3, "new", "", "");
    for id in [1, 2] {
        kept(&e, id, "restart", 0, now());
    }
    kept(&e, 3, "restart", 1, 1);
    is_restart(
        said(&e, 1),
        "Workroom was restarted for an update. This task goes on by itself.",
    );
    is_restart(
        said(&e, 2),
        "Workroom was restarted. This task goes on by itself.",
    );
    is_restart(
        said(&e, 3),
        "Workroom was restarted. This task goes on by itself.",
    );
    // A restart waits: so says every one of them, and a task that has only a message for its agent.
    task(&e, 4, "idle", "failed", "");
    message(&e, 4, 1, now() + 5);
    task(&e, 5, "idle", "done", "");
    e.restart_ask(restart::Ask::default(), restart::How::InPlace, 0)
        .unwrap();
    for id in 1..5 {
        is_restart(
            said(&e, id),
            "Workroom is restarting. This task goes on by itself afterwards.",
        );
    }
    assert_eq!(said(&e, 5).1, "ready");
    // The wait for it goes on.
    let asked = std::time::Instant::now();
    assert_eq!(e.task_status(4, 1).unwrap()["standing"], "restarting");
    assert!(asked.elapsed() >= Duration::from_secs(1));
}

#[test]
fn a_message_from_before_the_restart_waits_for_nothing_but_its_start() {
    let (_dir, e) = engine("waits-message");
    accept(&e);
    task(&e, 1, "idle", "done", "");
    message(&e, 1, 1, 1);
    is_restart(
        said(&e, 1),
        "Workroom was restarted. This task goes on by itself.",
    );
    // A message held back after a failed turn does not go by itself, nor does one of a paused project.
    task(&e, 2, "idle", "failed", "");
    message(&e, 2, 0, 1);
    assert_eq!(said(&e, 2).1, "failed");
    sql(&e, "UPDATE projects SET paused_ts = 1 WHERE id = 1");
    assert_eq!(said(&e, 1).1, "ready");
}

/// A message held back after a failed turn does not hold one behind it that waited for the restart: that one goes by
/// itself, and the task says so.
#[test]
fn a_message_that_goes_by_itself_is_told_behind_one_that_is_held_back() {
    let (_dir, e) = engine("waits-behind");
    accept(&e);
    task(&e, 1, "idle", "failed", "");
    message(&e, 1, 0, 1);
    assert_eq!(said(&e, 1).1, "failed");
    message(&e, 1, 1, 1);
    let goes = |why: &str| is_restart(said(&e, 1), why);
    let restarted = "Workroom was restarted. This task goes on by itself.";
    goes(restarted);
    // Wherever it stands in the line, and also when the person sends it now.
    sql(&e, "UPDATE queued SET pos = 1 WHERE rest = 0");
    goes(restarted);
    sql(&e, "UPDATE queued SET pos = rest, now = rest");
    goes(restarted);
    // Held for the person, it starts nothing, and neither does the one before it.
    sql(&e, "UPDATE queued SET now = 0, held = rest");
    assert_eq!(said(&e, 1).1, "failed");
    sql(&e, "UPDATE queued SET held = 0");
    // While a restart waits too.
    e.restart_ask(restart::Ask::default(), restart::How::InPlace, 0)
        .unwrap();
    goes("Workroom is restarting. This task goes on by itself afterwards.");
}

/// An item that waits for the person goes on by itself by a message that was promised to go, and by no other; one that was
/// not let in does not.
#[test]
fn a_promised_message_is_told_in_an_item_that_waits_for_the_person() {
    let (_dir, e) = engine("waits-promised-answer");
    accept(&e);
    task(&e, 1, "idle", "done", "");
    let flow = |waiting: &str| {
        let flow = json!({ "waiting": waiting });
        sql(&e, &format!("UPDATE tasks SET flow = '{flow}'"));
    };
    flow("asked");
    message(&e, 1, 0, 1);
    assert_eq!(said(&e, 1).0, "");
    assert_eq!(said(&e, 1).1, "decide");
    message(&e, 1, 1, 1);
    for waiting in ["asked", "flagged"] {
        flow(waiting);
        let restarted = "Workroom was restarted. This task goes on by itself.";
        is_restart(said(&e, 1), restarted);
    }
    flow("held");
    assert_eq!(said(&e, 1).0, "");
}

/// The row of a turn that a restart cut is written while its task says still that it works. A look that read it then and
/// comes to it once that is over leaves it to the next one.
#[test]
fn a_cut_turn_whose_task_still_says_that_it_works_is_left_to_the_next_look() {
    let (_dir, e) = engine("waits-settled");
    accept(&e);
    task(&e, 1, "working", "interrupted", "");
    kept(&e, 1, "restart", 0, 1);
    sql(&e, "UPDATE projects SET paused_ts = 1");
    let tries = || {
        let row = e.db(|c| db::one(c, "SELECT tries FROM resume_after_limit", []));
        row.unwrap().map(|r| r["tries"].as_i64())
    };
    e.resume_tick(now());
    assert_eq!(tries(), Some(Some(0)));
    sql(&e, "UPDATE tasks SET state = 'idle'");
    e.resume_tick(now());
    assert_eq!(tries(), Some(Some(1)), "the next look starts it");
}

/// The words kept with a cut turn say that it goes on by itself only while it does.
#[test]
fn a_cut_turn_says_it_goes_on_by_itself_only_while_it_does() {
    let (_dir, e) = engine("waits-given-up");
    accept(&e);
    let goes = "A restart of Workroom cut this turn; it goes on by itself";
    let stays = "A restart of Workroom cut this turn; it did not go on by itself";
    let cut = |id: i64| {
        task(&e, id, "idle", "interrupted", "");
        sql(
            &e,
            &format!("UPDATE turns SET outcome = '{goes}' WHERE id = {id}"),
        );
    };
    let says = |id: i64| {
        let status = e.task_status(id, 0).unwrap();
        let view = e.task_view(id).unwrap();
        assert_eq!(
            view["task"]["last_turn"]["outcome"],
            status["last_turn"]["outcome"]
        );
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        (
            text(&status["standing"]),
            text(&status["last_turn"]["outcome"]),
        )
    };
    let needs_you = ("interrupted".to_string(), stays.to_string());
    // Refused once more (its project is paused), it is tried again; refused for the last time, it is given up.
    cut(1);
    sql(&e, "UPDATE projects SET paused_ts = 1");
    kept(&e, 1, "restart", 0, 1);
    sql(&e, "UPDATE resume_after_limit SET tries = 4");
    e.resume_tick(now());
    assert_eq!(says(1).1, goes);
    sql(&e, "UPDATE resume_after_limit SET at = 1");
    e.resume_tick(now());
    assert_eq!(says(1), needs_you);
    // Its task was closed before the start came.
    cut(2);
    kept(&e, 2, "restart", 0, 1);
    sql(&e, "UPDATE tasks SET state = 'discarded' WHERE id = 2");
    e.resume_tick(now());
    assert_eq!(says(2).1, stays);
    // It waited in line for room, and the person took it out.
    let line = |id: i64| {
        sql(&e, &format!("INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, prompt, preface, request, by, principal, extra, again, chain, hop)
             VALUES ({id}, {id}, 1, 1, 'turn', 'claude', 0, 'p', '', '', 'person', '', '{{}}', 'restart', 0, 0)"));
    };
    cut(3);
    line(3);
    assert_eq!(says(3).1, goes);
    e.line_out(3).unwrap();
    assert_eq!(says(3), needs_you);
    // What Workroom asked for in between was taken out of the line: the cut turn itself still starts again.
    cut(4);
    kept(&e, 4, "restart", 0, now() + 3600);
    line(4);
    e.line_out(4).unwrap();
    assert_eq!(says(4).1, goes);
}

#[test]
fn a_real_limit_says_so_whatever_cut_the_turn() {
    let (_dir, e) = engine("waits-limit");
    accept(&e);
    task(&e, 1, "idle", "failed", "");
    kept(&e, 1, "", 0, now());
    let limit = |id: i64| {
        let (what, standing, why) = said(&e, id);
        assert_eq!((what.as_str(), standing.as_str()), ("limit", "resting"));
        assert!(why.contains("usage limit"), "{why}");
    };
    limit(1);
    let until = now() + 3600;
    task(&e, 2, "idle", "interrupted", "");
    kept(&e, 2, "restart", 0, now());
    task(&e, 3, "new", "", "");
    kept(&e, 3, "restart", 1, 1);
    rests(&e, 1, until);
    e.restart_ask(restart::Ask::default(), restart::How::InPlace, 0)
        .unwrap();
    for id in 1..4 {
        limit(id);
        assert_eq!(
            e.task_view(id).unwrap()["task"]["waits"]["at"],
            until + rest::AFTER_RESET_SECS
        );
    }
}

#[test]
fn before_you_start_is_named_and_needs_a_person() {
    let (_dir, e) = engine("waits-consent");
    task(&e, 1, "idle", "interrupted", "");
    kept(&e, 1, "restart", 0, now());
    let (what, standing, why) = said(&e, 1);
    assert_eq!(
        (what.as_str(), standing.as_str()),
        ("consent", "before_you_start")
    );
    assert!(
        why.contains("Before you start") && !why.contains("limit") && !why.contains(" room"),
        "{why}"
    );
    assert_eq!(e.task_status(1, 5).unwrap()["needs_you"], true);
    // In line too, whatever room there is; what holds the task alone is said first.
    task(&e, 2, "idle", "done", "");
    sql(&e, "INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, prompt, preface, request, by, principal, extra, again, chain, hop)
             VALUES (2, 2, 1, 1, 'turn', 'claude', 0, 'p', '', '', 'person', '', '{}', '', 0, 0)");
    let line = |id: i64| {
        let of_view = e.task_view(id).unwrap()["task"]["line"].clone();
        let status = e.task_status(id, 0).unwrap();
        assert_eq!(of_view, status["line"]);
        (
            of_view["for"].as_str().unwrap().to_string(),
            of_view["why"].as_str().unwrap().to_string(),
            status["standing"].as_str().unwrap().to_string(),
        )
    };
    let (what, why, standing) = line(2);
    assert_eq!(
        (what.as_str(), standing.as_str()),
        ("consent", "before_you_start")
    );
    assert!(
        why.contains("Before you start") && !why.contains(" room"),
        "{why}"
    );
    sql(&e, "UPDATE projects SET paused_ts = 1 WHERE id = 2");
    let (what, why, standing) = line(2);
    assert_eq!((what.as_str(), standing.as_str()), ("held", "in_line"));
    assert!(why.contains("is paused"), "{why}");
    sql(&e, "UPDATE projects SET paused_ts = 0 WHERE id = 2");
    accept(&e);
    assert_eq!(line(2).2, "in_line");
    e.restart_ask(restart::Ask::default(), restart::How::InPlace, 0)
        .unwrap();
    let (what, why, standing) = line(2);
    assert_eq!(
        (what.as_str(), standing.as_str()),
        ("restart", "restarting")
    );
    assert!(why.starts_with("Workroom is restarting."), "{why}");
}

#[test]
fn a_refused_start_names_what_refused_it_and_when_it_is_tried_again() {
    let (_dir, e) = engine("waits-refused");
    accept(&e);
    task(&e, 1, "idle", "interrupted", "");
    kept(&e, 1, "restart", 1, 1);
    sql(&e, "UPDATE projects SET paused_ts = 1");
    let at = now();
    e.resume_tick(at);
    let refused = || {
        let (what, standing, why) = said(&e, 1);
        assert_eq!(
            (what.as_str(), standing.as_str()),
            ("refused", "starts_later")
        );
        assert!(!why.contains("limit"), "{why}");
        why
    };
    let why = refused();
    assert!(
        why.contains("the project \"p\" is paused") && why.contains(&rest::when(at + 600)),
        "{why}"
    );
    // The same reason at the next try is not said again; another one is, and takes its place.
    let notes = || {
        let events = e.task_view(1).unwrap()["events"].clone();
        let events = events.as_array().unwrap().clone();
        events
            .iter()
            .filter(|x| x["data"]["start_refused"].is_string())
            .count()
    };
    assert_eq!(notes(), 1);
    e.resume_tick(at + 600);
    assert_eq!(notes(), 1);
    sql(&e, "UPDATE projects SET paused_ts = 0, archived_ts = 1");
    e.resume_tick(at + 1200);
    assert_eq!(notes(), 2);
    assert!(refused().contains("is archived"));
    // One from before the reason was kept says that it was refused, and no more.
    sql(&e, "DELETE FROM events");
    assert!(refused().starts_with("Its next turn could not start at the last try."));
    // While a restart waits nothing is tried again, so that is what it waits for.
    e.restart_ask(restart::Ask::default(), restart::How::InPlace, 0)
        .unwrap();
    is_restart(
        said(&e, 1),
        "Workroom is restarting. This task goes on by itself afterwards.",
    );
}

/// The notes in a task's conversation, each a plain one: no error, nothing else that asks for the person.
fn notes(e: &Engine, id: i64) -> Vec<String> {
    let events = e.task_view(id).unwrap()["events"].clone();
    let events = events.as_array().unwrap().iter();
    events
        .filter(|x| x["kind"] == "note")
        .map(|x| {
            let data = x["data"].as_object().unwrap();
            assert!(data.keys().all(|k| k == "text" || k == "put_off"), "{x}");
            data["text"].as_str().unwrap().to_string()
        })
        .collect()
}

/// What each look at the clock does with the kept turns, a few times over.
fn looks(e: &Arc<Engine>, at: i64) {
    for look in 0..4 {
        e.say_not_started(e.resume_tick(at + look * 5));
        e.say_put_off(at + look * 5);
    }
}

/// With its agent paused too, the reset alone starts nothing: no line may promise a start at that time.
#[test]
fn a_paused_agents_turn_whose_account_rests_is_promised_no_start_at_the_reset() {
    let (_dir, e) = engine("waits-said-paused");
    accept(&e);
    task(&e, 1, "idle", "interrupted", "");
    kept(&e, 1, "restart", 0, now());
    sql(
        &e,
        "UPDATE tasks SET named_agent = 'nia' WHERE id = 1;
         INSERT INTO agent_pauses (org, agent, life, name, since, person_id) VALUES ('default', 'nia', 0, 'Nia', 1, '')",
    );
    let until = now() + 7200;
    rests(&e, 1, until);
    looks(&e, now());
    let (what, _, why) = said(&e, 1);
    assert_eq!(what, "paused");
    let paused = why.split_once(". ").unwrap().0;
    let at = rest::when(until + rest::AFTER_RESET_SECS);
    let told = format!("{paused}, and its account reached its usage limit. This task goes on once you start that agent again, but not before {at}.");
    assert_eq!(notes(&e, 1), std::slice::from_ref(&told));
    // Started again while the account rests still: what was said holds, and nothing more is.
    sql(&e, "DELETE FROM agent_pauses");
    looks(&e, now());
    assert_eq!(said(&e, 1).0, "limit");
    assert_eq!(notes(&e, 1), [told]);
}

#[test]
fn a_turn_put_off_by_its_accounts_rest_says_so_once_whatever_kept_it() {
    let (_dir, e) = engine("waits-said-limit");
    accept(&e);
    // Cut by a restart, held back for one, and cut by the limit, which has moved since.
    for (id, why, held) in [(1, "restart", 0), (2, "restart", 1), (3, "", 0)] {
        task(&e, id, "idle", "interrupted", "");
        kept(&e, id, why, held, now());
    }
    let until = now() + 7200;
    rests(&e, 1, until);
    looks(&e, now());
    for id in 1..4 {
        let why = said(&e, id).2;
        assert!(why.contains(&rest::when(until + rest::AFTER_RESET_SECS)));
        assert_eq!(notes(&e, id), [why]);
    }
    // The reset moves by a few seconds: no news. By more than a minute: one more line, with the new time.
    let due = until + rest::AFTER_RESET_SECS;
    rests(&e, 1, until + 40);
    looks(&e, due);
    assert_eq!(notes(&e, 1).len(), 1);
    rests(&e, 1, until + 7200);
    looks(&e, due + 40);
    let told = notes(&e, 1);
    assert_eq!(told.len(), 2);
    assert_eq!(told[1], said(&e, 1).2);
    assert_ne!(told[0], told[1]);
}

#[test]
fn before_you_start_is_said_once_and_promises_nothing_while_the_account_rests_too() {
    let (_dir, e) = engine("waits-said-consent");
    task(&e, 1, "idle", "interrupted", "");
    let at = now();
    kept(&e, 1, "restart", 0, at);
    looks(&e, at + 30);
    assert!(notes(&e, 1).is_empty(), "not for less than a minute");
    looks(&e, at + 90);
    assert_eq!(notes(&e, 1), [said(&e, 1).2]);
    // The account rests too: only what the person is to do now, and the limit's line once they did.
    task(&e, 2, "idle", "interrupted", "");
    kept(&e, 2, "restart", 0, at);
    rests(&e, 2, at + 7200);
    looks(&e, at + 90);
    let first = "“Before you start” waits for you to read and accept it on Workroom's page.";
    assert_eq!(notes(&e, 2), [first]);
    accept(&e);
    looks(&e, at + 120);
    assert_eq!(notes(&e, 2), [first.to_string(), said(&e, 2).2]);
}

#[test]
fn a_restart_that_is_waited_for_is_said_once_and_not_to_a_turn_held_back_for_it() {
    let (_dir, e) = engine("waits-said-restart");
    accept(&e);
    let at = now();
    for (id, held) in [(1, 0), (2, 1), (3, 0)] {
        task(&e, id, "idle", "interrupted", "");
        kept(&e, id, "restart", held, at);
    }
    // One whose task is finished goes on no more.
    sql(&e, "UPDATE tasks SET state = 'discarded' WHERE id = 3");
    e.restart_ask(restart::Ask::default(), restart::How::InPlace, 0)
        .unwrap();
    looks(&e, at + 90);
    assert_eq!(notes(&e, 1), [said(&e, 1).2]);
    assert!(notes(&e, 1)[0].starts_with("Workroom is restarting."));
    assert!(notes(&e, 2).is_empty() && notes(&e, 3).is_empty());
}

#[test]
fn nothing_is_tried_or_given_up_until_before_you_start_is_accepted() {
    let (_dir, e) = engine("waits-untried");
    task(&e, 1, "idle", "interrupted", "");
    kept(&e, 1, "restart", 0, 1);
    message(&e, 1, 0, now());
    let at = now();
    // Six looks, ten minutes apart, is what a start that is refused for another reason gets.
    for look in 0..8 {
        e.resume_tick(at + look * 600);
    }
    let row = |what: &str| e.db(|c| db::one(c, what, params![])).unwrap();
    let kept = row("SELECT tries, at FROM resume_after_limit").expect("the cut turn is still kept");
    assert_eq!(kept, json!({"tries": 0, "at": 1}));
    assert!(row("SELECT id FROM queued").is_some(), "the message waits");
    assert!(
        row("SELECT id FROM events WHERE kind = 'note'").is_none(),
        "nothing was refused"
    );
    let (what, standing, why) = said(&e, 1);
    assert_eq!(
        (what.as_str(), standing.as_str()),
        ("consent", "before_you_start")
    );
    assert_eq!(why, "“Before you start” waits for you to read and accept it on Workroom's page. This task then goes on by itself.");
    accept(&e);
    is_restart(
        said(&e, 1),
        "Workroom was restarted. This task goes on by itself.",
    );
}

#[test]
fn what_waited_goes_on_however_soon_before_you_start_is_accepted_again() {
    goes_on_with_no_look_between(false);
}

#[test]
fn what_waited_goes_on_however_soon_the_setting_is_put_back() {
    goes_on_with_no_look_between(true);
}

/// The machine's one place is taken, so an agent that is started stands in the line, where it can be counted.
fn goes_on_with_no_look_between(put_back: bool) {
    let dir = testdir::TestDir::new("wr", &format!("waits-at-once-{put_back}"));
    let one = "[machine]\nturns = \"1\"\n";
    let e = crate::engine::tests::engine_in(&dir, one);
    let git = Command::new("git").args(["init", "-q"]).arg(&*dir).status();
    assert!(git.unwrap().success());
    accept(&e);
    task(&e, 1, "idle", "done", "");
    task(&e, 2, "idle", "done", "");
    sql(
            &e,
            &format!(
                "UPDATE tasks SET worktree = '{}';
                 INSERT INTO rooms (id, name, org, created_ts, queue, turns_left) VALUES (1, 'r', 'default', 1, '[2]', 9);
                 INSERT INTO room_members (room_id, task_id, agent, name, pos) VALUES (1, 2, 'nia', 'Nia', 0);",
                dir.display()
            ),
        );
    let _taken = e.place(9, "claude", true, &Default::default()).unwrap();
    let set = |rules: &str| {
        let file = dir.join("settings.toml");
        let text = format!("[agent]\nprogram = \"/bin/true\"\n{one}{rules}");
        std::fs::write(&file, text).unwrap();
        let settings = crate::settings::Settings::load_from(Some(file)).unwrap();
        let agents = crate::settings::Agents::of(&settings, None, &e.home).unwrap();
        lock(&e.agents).1 = Arc::new(agents);
    };
    // What a look at the clock does with it, and then whether each task's agent was started.
    let look = || {
        if e.consent_again() {
            e.rooms_in_line();
            e.flow_recover_waiting(None);
        }
        [1, 2].map(|task_id| e.in_line(task_id))
    };
    look();
    set("[rules]\nother_tools = \"allow\"\n");
    sql(&e, "INSERT INTO messages (id, from_task, from_turn, from_actor, from_name, to_task, text, needs_reply, state, created_ts)
                 VALUES (1, 2, 2, 'agent', 'Nia', 1, 'q', 1, 'waiting', 1)");
    assert!(e.deliver(1).contains(crate::consent::REFUSAL));
    e.room_next(1);
    // No look since the change.
    if put_back {
        set("");
    } else {
        accept(&e);
    }
    assert_eq!(look(), [true, true]);
    sql(&e, "DELETE FROM turn_line");
    assert_eq!(look(), [false, false], "it is done once");
    // A look between the refusal, when its start has the message, and the message's being back, which a write holds up.
    let until = |there: &dyn Fn() -> bool| {
        let mut looks = (0..2000).map(|_| std::thread::sleep(Duration::from_millis(10)));
        assert!(looks.any(|()| there()), "it never comes");
    };
    set("[rules]\nother_tools = \"allow\"\ncommands = \"allow\"\n");
    std::thread::scope(|s| {
        let asks = lock(&e.consent_word);
        let wakes = s.spawn(|| e.deliver(1));
        until(&|| e.row("messages", 1).unwrap()["state"] == "delivered");
        let other = rusqlite::Connection::open(crate::paths::db_file(&e.home)).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        drop(asks);
        until(&|| e.consent_refused.load(Ordering::SeqCst));
        set("");
        assert!(e.consent_again(), "that look finds no message that waits");
        other.execute_batch("COMMIT").unwrap();
        assert!(wakes.join().unwrap().contains(crate::consent::REFUSAL));
    });
    assert_eq!(look(), [true, false]);
    sql(&e, "DELETE FROM turn_line");
    // Looks while it is not accepted start nothing, and the first one after that does.
    set("[rules]\nother_tools = \"allow\"\ncommands = \"allow\"\n");
    assert!(e.deliver(1).contains(crate::consent::REFUSAL));
    assert_eq!([look(), look()], [[false, false]; 2]);
    accept(&e);
    assert_eq!(look(), [true, false]);
}
