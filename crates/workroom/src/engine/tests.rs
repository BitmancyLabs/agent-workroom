use super::*;

/// An engine of its own for a test: its data in `dir`, its settings file there too, with an agent program that does
/// nothing and `more` below its `[agent]`.
pub(crate) fn engine_in(dir: &Path, more: &str) -> Arc<Engine> {
    let file = dir.join("settings.toml");
    std::fs::write(&file, format!("[agent]\nprogram = \"/bin/true\"\n{more}")).unwrap();
    let settings = crate::settings::Settings::load_from(Some(file)).unwrap();
    engine_with(dir, &settings, None)
}

/// As [`engine_in`], with `dir` as the person's home folder, where the login folders of accounts are.
pub(super) fn engine_at_home(dir: &Path, more: &str) -> Arc<Engine> {
    let file = dir.join("settings.toml");
    std::fs::write(&file, format!("[agent]\nprogram = \"/bin/true\"\n{more}")).unwrap();
    let settings = crate::settings::Settings::load_from(Some(file)).unwrap();
    engine_with(dir, &settings, Some(dir))
}

/// The same with settings read before, and `me` as the person's home folder.
pub(super) fn engine_with(
    dir: &Path,
    settings: &crate::settings::Settings,
    me: Option<&Path>,
) -> Arc<Engine> {
    let home = dir.join("home");
    let agents = crate::settings::Agents::of(settings, me, &home).unwrap();
    Engine::open(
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
    .unwrap()
}

/// Run `f` while a write has the connection for everything, which whoever wants it waits for until `f` is done.
pub(crate) fn during_a_write<T>(e: &Engine, f: impl FnOnce() -> T) -> T {
    let conn = lock(&e.db);
    let _held = db::write_tx(&conn).unwrap();
    f()
}

/// Until `done`. It is asked again and again, so it must go on being so.
pub(super) fn wait(what: &str, done: &dyn Fn() -> bool) {
    let by = std::time::Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(std::time::Instant::now() < by, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn sql(e: &Engine, all: &str) {
    let done = e.db(|c| c.execute_batch(all).map_err(|e| e.to_string()));
    done.unwrap();
}

/// The tasks with their workflows can't be read until what this gives is run.
pub(super) fn hide_flows(e: &Engine) -> String {
    let view = "SELECT sql FROM sqlite_master WHERE name = 'seen_tasks'";
    let view = e.db(|c| db::one(c, view, [])).unwrap().unwrap();
    sql(e, "DROP VIEW seen_tasks");
    view["sql"].as_str().unwrap().into()
}

/// Run `f`: a failure, and no wait without end, where it stands still.
fn comes_back<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) {
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || tell.send(f()));
    told.recv_timeout(Duration::from_secs(20))
        .expect("it panicked, or waits for itself");
}

#[test]
fn a_database_call_inside_another_is_refused_and_says_where() {
    comes_back(|| {
        page_reads::tests::ON_PURPOSE.set(true);
        let dir = testdir::TestDir::new("wr", "db-in-db");
        let eng = engine_in(&dir, "");
        let one = |_: &Connection| Ok(1);
        let place = format!("{}:{}", file!(), line!() + 1);
        let twice = || eng.db(|_| Ok(eng.db(one).unwrap_err())).unwrap();
        for refused in [twice(), page_reads::reading(twice)] {
            assert_eq!(refused.text.matches(&place).count(), 2, "{}", refused.text);
            assert!(lock(&page_reads::SAID).contains(&refused.text), "not said");
        }
        // Tried again after another error, but not after a refusal.
        let busy = std::cell::Cell::new(true);
        eng.save("a call in a save", |_| match busy.replace(false) {
            true => Err("busy".into()),
            false => eng.db(one).map(drop).map_err(|e| e.text),
        });
        let saves = |_: &Connection| {
            eng.save("a save in a call", |_| Ok(()));
            Ok(())
        };
        eng.db(saves).unwrap();
        assert_eq!(eng.unsaved.check(now()).1, 2, "what was not saved is said");
        let panics = || eng.db(|_| -> Result<(), String> { panic!("on purpose") });
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(panics)).is_err());
        assert_eq!(eng.db(one).unwrap(), 1, "the lock is free after it all");
    });
}

/// A refused call answers with an error that its caller may pass over, so a run must fail by itself, on any thread.
#[test]
fn a_refused_database_call_fails_the_test_run() {
    let dir = testdir::TestDir::new("wr", "db-in-db-fails");
    let eng = engine_in(&dir, "");
    let passed_over = || eng.db(|_| Ok(eng.db(|_| Ok(1)).unwrap_or(0)));
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(passed_over));
    assert!(failed.is_err(), "the caller went on with nothing");
    assert_eq!(eng.db(|_| Ok(1)).unwrap(), 1, "the lock is free after it");
}

#[test]
fn an_entry_written_inside_a_database_call_loses_nothing() {
    comes_back(|| {
        page_reads::tests::ON_PURPOSE.set(true);
        let dir = testdir::TestDir::new("wr", "entry-in-db");
        let (eng, id, _) = engine_with_two_projects(&dir);
        let one = |_: &Connection| Ok(1);
        let about = format!("project/{id}");
        let write = || eng.entry("person", "project.after_finish", &about, json!({}));
        let nested = |_: &Connection| {
            assert_eq!(page_reads::reading(|| eng.db(one)).unwrap(), 1);
            assert!(eng.db(one).is_err(), "the call around the read goes on");
            Ok(write().detail)
        };
        let inside = eng.db(nested).unwrap();
        assert!(inside.contains_key("org") && inside.contains_key(uid::FIELD));
        assert_eq!(inside, write().detail);
        // The locks the other way round: beside such an entry, two threads could wait for each other.
        let turned = || eng.db(|_| Ok(page_reads::writing(|| eng.db(one)).is_err()));
        assert!(page_reads::reading(turned).unwrap());
    });
}

#[test]
fn an_agents_lines_are_read_up_to_the_bound_and_a_longer_one_is_said() {
    let mut r = BufReader::new(&b"one\ntwo is long\nend"[..]);
    let mut buf = Vec::new();
    assert!(matches!(read_line(&mut r, &mut buf, 8), Line::Read));
    assert_eq!(buf, b"one\n");
    assert!(matches!(read_line(&mut r, &mut buf, 8), Line::TooLong));
    let mut r = BufReader::new(&b"last"[..]);
    assert!(matches!(read_line(&mut r, &mut buf, 8), Line::Read));
    assert_eq!(buf, b"last", "a last line without its end is still a line");
    assert!(matches!(read_line(&mut r, &mut buf, 8), Line::End));
}

#[test]
fn refusals_say_what_is_missing_one_way_and_by_where_it_was_named() {
    let task = not_found("task", 5);
    assert_eq!(
        (task.status, task.text.as_str()),
        (404, "there is no task 5")
    );
    let org = not_found("organization", "news");
    assert_eq!(
        (org.status, org.text.as_str()),
        (404, "there is no organization \"news\"")
    );
    // Named in the body, not the path: a wrong request.
    let in_body = named_in_body(not_found("project", 9));
    assert_eq!(
        (in_body.status, in_body.text.as_str()),
        (400, "there is no project 9")
    );
    assert_eq!(named_in_body(conflict("in use")).status, 409);
    assert_eq!(bad_input("x").status, 400);
}

#[test]
fn say_limit_keeps_long_replies_without_clipping() {
    let long = "a".repeat(30_000);
    assert_eq!(clip(&long, MAX_SAY_BYTES), long);
    let over = "b".repeat(MAX_SAY_BYTES + 10);
    assert!(clip(&over, MAX_SAY_BYTES).contains("10 more bytes not shown"));
}

#[test]
fn state_omits_task_agent_report_and_uses_grouped_queries() {
    let dir = testdir::TestDir::new("wr", "state-snapshot");
    let eng = engine_in(&dir, "");
    let pid = eng
        .db(|c| project_folder::for_a_test(c, "p", "/tmp/no-such-proj"))
        .unwrap();
    let tid = eng
        .db(|c| {
            db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, agent_report, flow, created_ts) \
                 VALUES (?1, 't', 'p', 'idle', '{\"models\":[]}', '{ \"kids\" : \"waiting\" }', 10)",
                params![pid],
            )
        })
        .unwrap();
    eng.db(|c| {
        db::insert(
            c,
            "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (42, ?1, 0, 'state', '{}')",
            params![tid],
        )?;
        db::insert(
            c,
            "INSERT INTO events (ts, task_id, session_id, kind, data) VALUES (55, ?1, 0, 'say', '{\"text\":\"hi\"}')",
            params![tid],
        )
    })
    .unwrap();
    let st = eng.state().unwrap();
    let task = st["tasks"].as_array().unwrap().first().unwrap();
    assert!(
        task.get("agent_report").is_none(),
        "agent_report omitted from /api/state tasks"
    );
    assert_eq!(task["state_ts"], 42);
    assert_eq!(task["activity"]["kind"], "say");
    assert_eq!(task["activity"]["ts"], 55);
    let view = eng.task_view(tid).unwrap();
    assert_eq!(view["task"]["agent_report"], "{\"models\":[]}");
    // A task no workflow ever ran on keeps `flow` empty, which is not JSON: the query still answers.
    eng.db(|c| {
        db::insert(
            c,
            "INSERT INTO tasks (project_id, title, prompt, state, flow, created_ts) VALUES (?1, 'plain', 'p', 'idle', '', 11)",
            params![pid],
        )
    })
    .unwrap();
    let waiting_kids = eng
        .db(|c| db::rows(c, super::actions::status::WAITING_FOR_ITEMS, []))
        .unwrap();
    assert_eq!(waiting_kids.len(), 1);
    assert_eq!(waiting_kids[0]["id"], tid);
}

#[test]
fn the_walls_settings_are_private_and_written_beside_their_folder() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let home = std::env::temp_dir().join(format!("wr-wall-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("wall")).unwrap();
    let file = home.join("wall").join("managed-settings.json");
    // One that is wrong and open to others is replaced by one for this user alone.
    std::fs::write(&file, "{}").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    write_wall(&home).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
    assert!(std::fs::read_to_string(&file).unwrap().contains("deny"));
    // Nothing is left beside it, in its folder or in the data folder.
    for dir in [home.join("wall"), home.clone()] {
        let new: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".new"))
            .collect();
        assert!(new.is_empty(), "{new:?}");
    }
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_name_whose_address_is_this_machine_is_the_page() {
    for host in [
        "localhost",
        "models.localhost",
        "127.0.0.1",
        "127.0.0.2",
        "0.0.0.0",
        "[::1]",
        "::ffff:127.0.0.1",
    ] {
        assert!(names_the_page(host, 7480, None), "{host}");
    }
    // `127.1` is no address as written here, but the resolver (and so the proxy) takes it for 127.0.0.1: a name
    // whose DNS answer is this machine.
    assert!(names_the_page("127.1", 7480, None));
    // The host the page was started on, by its name or by a name of that address.
    let lan = [192, 168, 1, 20].map(|b: u8| b.to_string()).join(".");
    assert!(names_the_page("Desk", 7480, Some("desk")));
    assert!(names_the_page(&lan, 7480, Some(&lan)));
    // Another machine's address, and a name that is no machine's, are not.
    assert!(!names_the_page(&lan, 7480, None));
    assert!(!names_the_page("nowhere.invalid", 7480, None));
}

/// A page started on every address (`0.0.0.0`, `[::]`) is reached on each address of this machine, its address
/// on the network among them: that address, or a name that resolves to it, is the page too. And the host it was
/// started with is read as the start reads it, brackets and all.
#[test]
fn a_page_on_every_address_is_reached_on_this_machines_network_address() {
    let probe = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    if probe.connect("192.0.2.1:9").is_ok() {
        let own = probe.local_addr().unwrap().ip();
        if !own.is_unspecified() && !own.is_loopback() {
            let own = own.to_string();
            for every in ["0.0.0.0", "[::]", "::"] {
                assert!(names_the_page(&own, 7480, Some(every)), "{own} on {every}");
            }
            assert!(!names_the_page(&own, 7480, Some("127.0.0.1")), "{own}");
            assert!(!names_the_page(&own, 7480, None), "{own}");
        }
    }
    // An address of no interface here is not the page, however the page was started.
    assert!(!names_the_page("93.184.216.34", 7480, Some("0.0.0.0")));
    let v6 = "2001:db8::5";
    assert!(names_the_page(v6, 7480, Some(&format!("[{v6}]"))));
    assert!(names_the_page(
        &format!("[{v6}]"),
        7480,
        Some(&format!("[{v6}]"))
    ));
}

#[test]
fn a_subject_is_cut_between_words() {
    assert_eq!(subject_line("Fix the board", 60), "Fix the board");
    assert_eq!(subject_line("  Fix the board  \nmore", 60), "Fix the board");
    assert_eq!(
        subject_line("Make the reply box grow with its text", 20),
        "Make the reply box…"
    );
    // Ending on a whole word already: nothing more is taken off.
    assert_eq!(
        subject_line("Make the reply box grow", 18),
        "Make the reply box…"
    );
    // A comma or dash left at the end goes with the cut.
    assert_eq!(
        subject_line("Mend it, then check the rest of it", 10),
        "Mend it…"
    );
    // One long word is cut where it must be, on a character.
    assert_eq!(
        subject_line(&"é".repeat(40), 11),
        format!("{}…", "é".repeat(5))
    );
    // A space too early would lose most of the line: the cut stays on the character.
    assert_eq!(
        subject_line("A verylongwordthatgoeson", 12),
        "A verylongwo…"
    );
}

#[test]
fn a_long_text_is_cut_on_a_character_and_says_so() {
    assert_eq!(clip("short", 10), "short");
    let cut = clip("ééééé", 3);
    assert!(
        cut.starts_with('é') && cut.contains("more bytes not shown"),
        "{cut}"
    );
}

#[test]
fn a_long_error_keeps_its_start_and_its_end() {
    assert_eq!(clip_ends("short", 10), "short");
    let said = format!(
        "API Error: 500 {} Jinja Exception: tool_reference is not a known part",
        "x".repeat(700)
    );
    let cut = clip_ends(&said, 120);
    assert!(cut.starts_with("API Error: 500"), "{cut}");
    assert!(cut.ends_with("tool_reference is not a known part"), "{cut}");
    assert!(cut.contains("bytes not shown"), "{cut}");
    assert!(cut.len() < 160, "{cut}");
    let cut = clip_ends(&"é".repeat(100), 51);
    assert!(cut.starts_with('é') && cut.ends_with('é'), "{cut}");
}

#[test]
fn a_title_becomes_a_branch_name_part() {
    assert_eq!(slug("Add a README, please!"), "add-a-readme-please");
    assert_eq!(slug("***"), "");
    assert!(slug(&"x".repeat(100)).len() <= 32);
}

#[test]
fn no_token_goes_into_the_record() {
    let fake = format!("sk-ant-api03-{}", "Ab1_Cd2-Ef".repeat(4));
    let v = to_ledger(&json!({"text": format!("here: {fake}"), "deep": [{"x": fake.clone()}]}));
    let line = ledger::json::canonical(&v).unwrap();
    assert!(!line.contains(&fake), "{line}");
    assert!(line.contains(agent::guards::TOKEN_REMOVED));
}

#[test]
fn numbers_keep_their_kind_on_the_way_to_the_record() {
    let v = to_ledger(&json!({"n": 3, "f": 0.5, "s": "x", "l": [true, null]}));
    let LValue::Object(m) = v else {
        panic!("not an object")
    };
    assert_eq!(m["n"], LValue::Int("3".into()));
    assert_eq!(m["f"], LValue::Float(0.5));
    assert_eq!(
        m["l"],
        LValue::Array(vec![LValue::Bool(true), LValue::Null])
    );
}

#[test]
fn a_tool_call_is_summed_up_in_one_line() {
    assert_eq!(summarize("Bash", &json!({"command": "ls"})), "ls");
    assert_eq!(
        summarize("Write", &json!({"file_path": "/w/a.txt", "content": "x"})),
        "/w/a.txt"
    );
    let cell = json!({"notebook_path": "/w/sums.ipynb", "new_source": "a = 1"});
    assert_eq!(summarize("NotebookEdit", &cell), "/w/sums.ipynb");
    assert!(summarize("Other", &json!({"k": 1})).contains("\"k\""));
}

#[test]
fn the_agent_is_told_git_reads_and_what_finish_does_so_it_does_not_guess() {
    // Since the read-only git view, telling the agent "do not run git" kept it from the history it can read; and an
    // agent that was not told what Finish does told the person Finish would run the whole check.
    for note in [AUTHOR_NOTE, AUTHOR_NOTE_ACP] {
        assert!(!note.contains("do not run git"), "{note}");
        assert!(
            note.contains("Git there reads the project's history read-only"),
            "{note}"
        );
        assert!(note.contains("Do not commit, branch or push"), "{note}");
        // Nothing names the view in the environment, so the agent is not told to work around a variable.
        assert!(!note.contains("GIT_DIR"), "{note}");
        assert!(
            note.contains("Finish merges the task's branch into the project's base branch")
                && note.contains("command for after Finish")
                && note.contains("Finish runs no check of its own"),
            "{note}"
        );
    }
}

#[test]
fn a_plain_folders_agent_is_told_of_no_branch_merge_or_diff() {
    // A plain folder's person may never have used git; an agent told of worktrees, branches and merges told them so.
    for note in [AUTHOR_NOTE, AUTHOR_NOTE_ACP] {
        assert!(
            note.contains(GIT_PLACE),
            "the git sentences are where they are swapped: {note}"
        );
        assert_eq!(for_folder(note, false), note);
        let plain = for_folder(note, true);
        assert!(plain.contains(KEPT_PLACE), "{plain}");
        for word in [
            "git worktree",
            "task's branch",
            "base branch",
            "Finish merges",
            "shows the person the diff",
            "push",
        ] {
            assert!(!plain.contains(word), "{word:?} in {plain}");
        }
        // The rest is as it was: how to ask the person, the network, the file tools.
        let (before, after) = note.split_once(GIT_PLACE).unwrap();
        assert!(plain.starts_with(before) && plain.ends_with(after));
    }
}

#[test]
fn an_agent_with_the_question_tool_is_told_to_ask_with_it() {
    let with = with_decide(AUTHOR_NOTE_ACP, true);
    assert!(
        with.contains("ask with Workroom's ask_user tool."),
        "{with}"
    );
    let without = with_decide(AUTHOR_NOTE_ACP, false);
    assert!(
        without.contains("say so in your reply and end your turn.")
            && !without.contains("{decide}"),
        "{without}"
    );
}

#[test]
fn the_agent_is_told_the_network_its_sandbox_reaches() {
    // A note that said "closed except for your own model" while the list held GitHub made an agent tell the person
    // it could not reach GitHub, without trying.
    let places = vec![
        "api.anthropic.com:443".to_string(),
        "github.com:443".to_string(),
    ];
    // Every place open to commands too, as on a model server of the person's own.
    let open = ToldNetwork {
        reaches: places.clone(),
        opened: places.clone(),
        ..ToldNetwork::default()
    };
    let nothing = ToldNetwork::default();
    for note in [AUTHOR_NOTE, AUTHOR_NOTE_ACP] {
        assert!(
            note.contains(NETWORK_MARK) && !note.contains("your own model"),
            "{note}"
        );
        let told = with_network(note, &open, None);
        assert!(
            told.contains("except for these places, which you can reach: api.anthropic.com:443, github.com:443.")
                && told.contains("try it before you say it cannot")
                && !told.contains("for you yourself")
                && !told.contains(NETWORK_MARK),
            "{told}"
        );
        // A place that is the agent program's alone: what a command reaches is said, so it does not try one there.
        for (opened, commands_closed, says) in [
            (0, false, "a command you run, or a tool that is a program, reaches none of them, and is refused elsewhere"),
            (1, false, "a command you run, or a tool that is a program, reaches only api.anthropic.com:443, and"),
            (1, true, "a command you run reaches none of them, and a tool that is a program only api.anthropic.com:443"),
        ] {
            let told = ToldNetwork {
                reaches: places.clone(),
                alone: places[opened..].to_vec(),
                opened: places[..opened].to_vec(),
                commands_closed,
            };
            let told = with_network(note, &told, None);
            assert!(
                told.contains(says) && told.contains("agent.commands_egress"),
                "{told}"
            );
        }
        let none = with_network(note, &nothing, None);
        assert!(
            none.contains("no place outside the sandbox can be reached")
                && !none.contains(NETWORK_MARK)
                && !none.contains("read_web_page"),
            "{none}"
        );
        // The network stays closed; what it has instead is said beside it.
        let web = web::WebTools {
            searches: None,
            own: web::Own::Nothing,
        };
        let with_web = with_network(note, &nothing, Some(&web));
        assert!(
            with_web.contains("no place outside the sandbox can be reached")
                && with_web.contains("Workroom's read_web_page"),
            "{with_web}"
        );
    }
}

#[test]
fn drop_task_copies_keeps_copy_while_check_runs() {
    let dir = testdir::TestDir::new("wr", "drop-copy-busy");
    let home = dir.join("home");
    let eng = engine_in(&dir, "");
    let copy = home.join("check-copies/t7");
    let index = home.join("check-copies/t7.index");
    let artifact = copy.join("target/debug/incremental/a.o");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, "obj").unwrap();
    std::fs::write(&index, "idx").unwrap();

    // While a check is running for task 7, dropping task copies leaves its check copy intact.
    lock(&eng.checking).insert(7, None);
    eng.drop_task_copies(7);
    assert!(artifact.is_file(), "running check copy must not be removed");
    assert!(index.is_file(), "running check index must not be removed");

    // Once the check finishes, dropping task copies removes both.
    lock(&eng.checking).remove(&7);
    eng.drop_task_copies(7);
    assert!(!copy.exists(), "idle check copy should be removed");
    assert!(!index.exists(), "idle check index should be removed");
}

/// The folder a task's quick checks keep is passed over when the task ends while one runs, so the look after a start
/// takes the folders of tasks that were merged or discarded, or that are not there, and leaves those of open ones.
#[test]
fn a_quick_checks_folder_left_by_a_task_that_ended_is_taken_away_at_a_start() {
    let dir = testdir::TestDir::new("wr", "quick-left");
    let (eng, one, _) = engine_with_two_projects(&dir);
    let kept = |id: i64| dir.join(format!("home/quick-checks/t{id}/kept/target/a.o"));
    let make = |id: i64| {
        std::fs::create_dir_all(kept(id).parent().unwrap()).unwrap();
        std::fs::write(kept(id), "x").unwrap();
    };
    let task = |state: &str| {
        let id = eng
            .db(|c| {
                db::insert(
                    c,
                    "INSERT INTO tasks (project_id, title, prompt, state, created_ts) \
                     VALUES (?1, 't', 'p', ?2, 1)",
                    params![one, state],
                )
            })
            .unwrap();
        make(id);
        id
    };
    let (open, merged, discarded) = (task("idle"), task("merged"), task("discarded"));
    make(987);
    eng.tidy_tick(now());
    assert!(kept(open).is_file(), "an open task keeps its folder");
    for id in [merged, discarded, 987] {
        assert!(
            !dir.join(format!("home/quick-checks/t{id}")).exists(),
            "{id}"
        );
    }
}

/// The line of a task's runs is empty after a restart, and the conversation still has the runs from before it: a new
/// run takes the next number, whichever kind the last one was, and another task's numbers do not count.
#[test]
fn a_tasks_runs_go_on_counting_after_a_restart() {
    let dir = testdir::TestDir::new("wr", "run-numbers");
    let (eng, _, _) = engine_with_two_projects(&dir);
    let note = |task: i64, data: Value| eng.emit(task, 0, "note", data);
    note(7, json!({"check_try": "passed", "run": 2, "text": "a"}));
    note(7, json!({"check_quick": "running", "run": 3, "text": "b"}));
    note(7, json!({"text": "of another kind", "run": 50}));
    note(8, json!({"check_try": "running", "run": 11, "text": "c"}));
    let join = |task, quick| eng.join_run(task, "x", quick).map_err(|e| e.text);
    assert_eq!(join(7, false), Ok(4));
    assert_eq!(join(7, true), Ok(5));
    assert_eq!(join(8, true), Ok(12));
    assert_eq!(join(9, false), Ok(1));
}

/// A restart writes the order of the line for heavy commands down, and the start that follows puts it back once; an
/// order that is old, or of a restart that was not made, is not used.
#[test]
fn a_restart_writes_the_line_down_and_the_next_start_puts_it_back_once() {
    let dir = testdir::TestDir::new("wr", "kept-places");
    let (eng, _, _) = engine_with_two_projects(&dir);
    let row = || {
        eng.db(|c| {
            db::one(
                c,
                "SELECT stage, lines FROM upkeep WHERE name = 'kept_places'",
                [],
            )
        })
        .unwrap()
    };
    let written = |stage: &str, ts: i64| {
        eng.db(|c| {
            db::exec(
                c,
                "INSERT INTO upkeep (name, stage, ts) VALUES ('kept_places', ?1, ?2)",
                params![stage, ts],
            )
        })
        .unwrap();
    };
    // With nobody in line an empty order is written, and the start that reads it keeps nothing.
    eng.keep_places();
    assert_eq!(row().unwrap()["stage"], "[]");
    eng.places_kept();
    assert!(row().is_none() && eng.check_line.order().is_empty());
    // An order from long ago is of a restart that did not come to a start: taken away, not used.
    let two = r#"[[7,100,"The agent's check"],[3,140,"The project's check"]]"#;
    let kept = [
        (7, 100, "The agent's check".to_string()),
        (3, 140, "The project's check".to_string()),
    ];
    written(two, now() - 3600);
    eng.places_kept();
    assert!(row().is_none() && eng.check_line.order().is_empty());
    // The order a restart wrote a moment ago stands in the line again, and is read once.
    written(two, now());
    eng.places_kept();
    assert_eq!(eng.check_line.order(), kept);
    assert!(row().is_none());
    eng.places_kept();
    assert_eq!(eng.check_line.order(), kept);
    // Nothing waits for a place that no command has taken: no page shows it, and a restart counts nobody for it.
    assert!(eng.heavy_view().is_empty());
    assert_eq!(
        eng.check_line.tasks(),
        (HashMap::new(), std::collections::HashSet::new())
    );
    // A restart asked for now writes the order as it stands, kept places too; one that cannot be made takes it away.
    eng.keep_places();
    assert_eq!(
        (
            row().unwrap()["stage"].clone(),
            row().unwrap()["lines"].clone()
        ),
        (json!(two), json!(2))
    );
    eng.restart_failed("on purpose");
    assert!(row().is_none());
}

/// A restart writes down which commands it cuts, the start that follows knows them, once, and waits longer for the
/// task's next command of that kind; what a restart that was not made wrote is used by no start.
#[test]
fn a_restart_writes_down_what_it_cuts_and_the_start_after_it_knows_it() {
    let dir = testdir::TestDir::new("wr", "cut-before");
    let (eng, _, _) = engine_with_two_projects(&dir);
    let row = || {
        eng.db(|c| {
            db::one(
                c,
                "SELECT stage, lines FROM upkeep WHERE name = 'cut_before'",
                [],
            )
        })
        .unwrap()
    };
    let room = || check_line::Has {
        most: 4,
        ..check_line::Has::default()
    };
    let check = "The agent's check";
    let runs = || {
        eng.check_line
            .place(7, check, &room, &|| false, &|| {})
            .unwrap()
    };
    let longer = || eng.check_line.tasks().0[&7].longer;
    // 7's check runs when the restart is made: it is written down, and so is that nothing else was cut.
    let place = runs();
    assert_eq!(longer(), None);
    let at = now();
    eng.keep_cut(&eng.check_line.cut_now(at));
    // (With how long it had run, in whole seconds: a moment, none or one.)
    let written = row().unwrap();
    let stage: Vec<check_line::Cut> =
        serde_json::from_str(written["stage"].as_str().unwrap()).unwrap();
    let of = |cut: &[check_line::Cut]| -> Vec<(i64, String, i64)> {
        cut.iter().map(|c| (c.0, c.1.clone(), c.2)).collect()
    };
    assert_eq!(of(&stage), [(7, check.to_string(), at)]);
    assert!(stage[0].3 <= 60);
    assert_eq!(written["lines"], 1);
    // A restart that cannot be made takes it away, and this run goes on knowing what it knew: nothing.
    eng.restart_failed("on purpose");
    assert!(row().is_none());
    assert_eq!(longer(), None);
    // The restart is made: the start that follows reads the row once, and waits longer for 7's next check.
    eng.keep_cut(&eng.check_line.cut_now(at));
    drop(place);
    eng.places_kept();
    assert!(row().is_none());
    let place = runs();
    assert!(longer().is_some());
    // A second look finds no row, and leaves what is known as it is.
    eng.places_kept();
    assert!(longer().is_some());
    // A restart asked for with a time of its own that is longer than a check may run does not wait longer for
    // it, and does not say so.
    let ask = restart::Ask {
        wait: Some(120),
        ..restart::Ask::default()
    };
    assert!(eng.restart_ask(ask, restart::How::InPlace, 0).unwrap());
    let view = eng.restart_view()["waiting"].clone();
    let own = view["at_work"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["task"] == 7);
    assert_eq!(view["until"], view["usual"], "{view}");
    assert_eq!(
        own.map(|o| (o["waited"] == true, o["cut_before"] == true)),
        Some((true, false)),
        "{view}"
    );
    eng.restart_call_off().unwrap();
    // The restart after it would cut the check again and writes it again; once the check has ended by itself, a
    // restart knows nothing of it any more.
    assert_eq!(
        of(&eng.check_line.cut_now(at + 5)),
        [(7, check.to_string(), at + 5)]
    );
    // (The one that was cut is set to have run no time at all, so that any check that ends is as long.)
    eng.check_line
        .cut_before(vec![(7, check.to_string(), at, 0)]);
    drop(place);
    assert!(eng.check_line.cut_now(at + 5).is_empty());
    let _place = runs();
    assert_eq!(longer(), None);
}

/// A start closes the runs that the conversations still show as waiting or going, once, and keeps how far it looked.
/// At the first look they may be of any earlier life: closed with no time, and no turn that goes on is told of them.
#[test]
fn a_start_closes_the_runs_a_stop_ended_once_and_marks_how_far_it_looked() {
    let dir = testdir::TestDir::new("wr", "runs-cut");
    let (eng, _, _) = engine_with_two_projects(&dir);
    let note = |task: i64, data: Value| eng.emit(task, 0, "note", data);
    let cut = |task: i64| -> Vec<(i64, bool, bool)> {
        eng.db(|c| {
            db::rows(
                c,
                "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%\"cut\"%' ORDER BY id",
                params![task],
            )
        })
        .unwrap()
        .iter()
        .map(|r| serde_json::from_str::<Value>(r["data"].as_str().unwrap()).unwrap())
        .map(|d| (d["run"].as_i64().unwrap(), d["began"] == true, d["earlier"] == true))
        .collect()
    };
    let mark = || {
        eng.db(|c| db::one(c, "SELECT lines FROM upkeep WHERE name = 'cut_runs'", []))
            .unwrap()
            .and_then(|r| r["lines"].as_i64())
    };
    let last = || {
        eng.db(|c| db::one(c, "SELECT MAX(id) AS n FROM events", []))
            .unwrap()
            .and_then(|r| r["n"].as_i64())
    };
    // A new Workroom has its mark from its first start on, so its first stop is no first look.
    assert!(mark().is_some());
    // A database from before there was a mark: what stands open may have ended at any earlier stop.
    eng.db(|c| db::exec(c, "DELETE FROM upkeep WHERE name = 'cut_runs'", []))
        .unwrap();
    note(
        7,
        json!({"check_try": "running", "run": 1, "command": "make a"}),
    );
    note(
        7,
        json!({"check_try": "waiting", "run": 2, "command": "make b"}),
    );
    note(
        8,
        json!({"check_try": "passed", "run": 1, "command": "make"}),
    );
    eng.close_open_runs();
    assert_eq!(cut(7), vec![(1, true, true), (2, false, true)]);
    assert_eq!(cut(8), vec![]);
    assert_eq!(mark(), last());
    assert!(
        eng.runs_cut(7).is_empty(),
        "no turn is told of a run of an earlier life"
    );
    let said = eng.run_cut(7, 1).unwrap();
    assert!(
        said.contains("run 1 (`make a`) had begun and was ended with it")
            && !said.contains("minute"),
        "{said}"
    );
    assert!(eng
        .run_cut(7, 2)
        .unwrap()
        .contains("had not begun and was not made"));
    assert!(eng.run_cut(8, 1).is_none() && eng.run_cut(7, 9).is_none());

    // The next life: two more of the same task, and a quick check of another.
    note(
        7,
        json!({"check_try": "running", "run": 3, "command": "make c"}),
    );
    note(
        7,
        json!({"check_try": "waiting", "run": 4, "command": "make d"}),
    );
    note(
        8,
        json!({"check_quick": "running", "run": 2, "command": "lint"}),
    );
    let before = mark();
    eng.close_open_runs();
    assert_eq!(cut(7)[2..], [(3, true, false), (4, false, false)]);
    assert_eq!(cut(8), vec![(2, true, false)]);
    assert!(mark() > before && mark() == last());
    let told: Vec<String> = eng.runs_cut(7).iter().map(|r| r.said()).collect();
    assert_eq!(
        told,
        [
            "run 3 (`make c`) had begun and was ended with it",
            "run 4 (`make d`) had not begun and was not made"
        ]
    );
    assert_eq!(eng.runs_cut(8).len(), 1);
    // A start with nothing open closes nothing again, and what the agent was told once is not told again.
    eng.close_open_runs();
    eng.close_open_runs();
    assert_eq!(cut(7).len(), 4);
    eng.emit(7, 0, "prompt", json!({"text": "go on"}));
    assert!(eng.runs_cut(7).is_empty());
    // A result that was kept is the answer, not the stop.
    note(
        7,
        json!({"check_try": "passed", "run": 5, "text": "passed", "output": "ok"}),
    );
    assert_eq!(eng.run_cut(7, 5), None);
}

/// A run that ended just before a restart still gives its result afterwards, from what the conversation kept of it;
/// one that the restart cut, or that never was, gives none.
#[test]
fn a_run_that_ended_before_a_restart_still_gives_its_result() {
    let dir = testdir::TestDir::new("wr", "run-kept");
    let (eng, _, _) = engine_with_two_projects(&dir);
    let note = |task: i64, data: Value| eng.emit(task, 0, "note", data);
    note(
        7,
        json!({"check_try": "running", "run": 2, "text": "The agent runs a check"}),
    );
    note(
        7,
        json!({"check_try": "failed", "run": 2, "text": "The agent's check `make test` failed: it ended with 1 · 61.0 s",
        "failing": ["a::b", "c::d"], "output": "first line\ntest a::b ... FAILED"}),
    );
    note(
        7,
        json!({"check_try": "running", "run": 3, "text": "The agent runs a check"}),
    );
    note(
        8,
        json!({"check_try": "passed", "run": 3, "text": "another task's"}),
    );
    let (text, state) = eng.run_kept(7, 2).unwrap();
    assert_eq!(state, "failed");
    assert!(
        text.starts_with("Run 2 ended a while ago, or before Workroom was started again, so only this was kept of it. The agent's check `make test` failed: it ended with 1")
            && text.contains("Tests it named as failed: a::b, c::d.")
            && text.contains("test a::b ... FAILED"),
        "{text}"
    );
    assert!(
        eng.run_kept(7, 3).is_none(),
        "a run that was cut has no result"
    );
    assert!(eng.run_kept(7, 4).is_none() && eng.run_kept(9, 2).is_none());

    // A quick check ends in words of its own, and is kept the same way.
    note(
        7,
        json!({"check_quick": "running", "run": 5, "text": "The quick check runs"}),
    );
    assert!(eng.run_kept(7, 5).is_none());
    note(
        7,
        json!({"text": "The quick check found something", "check_quick": "found", "run": 5,
            "why": "src/a.rs is not formatted", "output": "Diff in src/a.rs", "command": "make quick"}),
    );
    let (text, state) = eng.run_kept(7, 5).unwrap();
    assert_eq!(state, "found");
    assert!(
        text.contains("The quick check found something.")
            && text.contains("What it found: src/a.rs is not formatted")
            && text.contains("Diff in src/a.rs"),
        "{text}"
    );
    note(
        7,
        json!({"text": "The quick check found nothing in what it looked at", "check_quick": "nothing", "run": 6, "why": "", "output": ""}),
    );
    let (text, state) = eng.run_kept(7, 6).unwrap();
    assert!(
        state == "nothing" && !text.contains("What it found"),
        "{text}"
    );
    note(
        7,
        json!({"text": "The quick check is not known to have looked at everything: a part was skipped", "check_quick": "unsure",
            "run": 8, "why": "a part was skipped", "output": ""}),
    );
    assert_eq!(eng.run_kept(7, 8).unwrap().1, "unsure");

    // One of files that were tried in a copy is not taken for one of the item's work, however late it is asked for.
    let of_a_copy = |n: i64| {
        let (text, _) = eng.run_kept(7, n).unwrap();
        text.contains("not of the item's work")
    };
    for (n, mark, word) in [(9, "check_try", "passed"), (10, "check_quick", "nothing")] {
        note(
            7,
            json!({"text": "It ended", mark: word, "run": n, "tried": true, "output": ""}),
        );
        note(
            7,
            json!({"text": "It ended", mark: word, "run": n + 10, "tried": false, "output": ""}),
        );
        assert!(of_a_copy(n) && !of_a_copy(n + 10), "{mark}");
    }
    assert!(!of_a_copy(2));
}

/// Asked what the turn that runs may do, a task where none runs answers with the least, and never "writes".
#[test]
fn where_no_turn_runs_an_agent_may_do_the_least() {
    let dir = testdir::TestDir::new("wr", "access-now");
    let (eng, _, _) = engine_with_two_projects(&dir);
    let sql = |sql: &str| {
        eng.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
            .unwrap()
    };
    sql("INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (7, 1, 't', 'p', 'working', 1);
         INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, 7, 'author', 'claude', 'idle', 1);
         INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (7, 7, 'p', 'running', 1);");
    assert_eq!(eng.access_now(7), Access::Writes);
    sql("UPDATE turns SET state = 'done'");
    assert_eq!(eng.access_now(7), Access::Reads);
}

/// A stop ends the quick check that goes, and what waits behind it does not begin in its place.
#[test]
fn what_waits_behind_a_quick_check_does_not_begin_when_a_stop_ends_it() {
    use check_line::{End, Seen};
    let dir = testdir::TestDir::new("wr", "stop-runs");
    let (eng, _, _) = engine_with_two_projects(&dir);
    let quick = eng.join_run(7, "quick", true).ok().unwrap();
    assert!(eng.check_line.room(7, quick, false));
    let behind = eng.join_run(7, "make", false).ok().unwrap();
    eng.end_runs(7);
    assert!(eng.check_line.stop_of(7, quick).load(Ordering::SeqCst));
    let end = |state| End {
        text: String::new(),
        short: None,
        state,
    };
    eng.check_line.end(7, quick, end("error"));
    assert!(
        matches!(eng.check_line.seen(7, behind), Seen::Ended(e) if e.state == "dropped"),
        "it was dropped before the quick check ended"
    );
    assert!(!eng.check_line.busy(7));
}

/// A quick check that went past what it is held to waits for its place again. The end of the turn ends it there, whether
/// it finds it waiting or comes just before it does.
#[test]
fn a_quick_check_that_waits_to_begin_again_ends_with_the_turn() {
    use check_line::Seen;
    let dir = testdir::TestDir::new("wr", "begin-again");
    let eng = engine_in(&dir, "[machine]\ncommands = \"1\"\n");
    let never = || false;
    let long = eng.heavy_place(1, "Long", &never, &|| {});
    assert!(long.is_some());
    let clock = std::time::Instant::now();
    for waits_first in [true, false] {
        let n = eng.join_run(7, "look", true).ok().unwrap();
        assert!(eng.check_line.room(7, n, false));
        let whose = (7, if waits_first { "one" } else { "other" });
        let place = eng.heavy_place_within(7, whose, ("look", 1 << 20), &never, &|| {});
        let gone = || {
            assert!(clock.elapsed() < Duration::from_secs(30), "it waits on");
            matches!(eng.check_line.seen(7, n), Seen::Ended(_))
                || eng.check_line.stop_of(7, n).load(Ordering::SeqCst)
        };
        let waits = || {
            if waits_first {
                assert!(eng.check_line.room(7, n, true));
                assert_eq!(eng.check_line.seen(7, n), Seen::Room);
                eng.end_runs(7);
            } else {
                // The turn's end looked for what waits, then it came to wait, then what goes was told to stop.
                assert!(eng.check_line.drop_waiting(7).is_empty());
                assert!(eng.check_line.room(7, n, true));
                eng.check_line.stop_quick(7);
            }
        };
        let mut runs = 0;
        let came = eng.run_in_place(7, place.unwrap(), &gone, &waits, |ceiling| {
            runs += 1;
            ceiling.unwrap().went_past();
        });
        assert_eq!((came, runs), (None, 1), "{waits_first}");
        let end = check_line::End {
            text: String::new(),
            short: None,
            state: "error",
        };
        eng.check_line.end(7, n, end);
    }
}

/// A restart waits for the command that takes long and runs when it is asked, not for one that only stands in line,
/// and lets no new one start, a workflow's neither. Called off, the one in line goes.
#[test]
fn a_restart_waits_for_the_command_that_runs_and_starts_no_new_one() {
    use restart::{Ask, Due, How};
    let dir = testdir::TestDir::new("wr", "restart-waits-for-commands");
    // Three at once, whatever memory the machine that tests has.
    let eng = engine_in(
        &dir,
        "[machine]\ncommands = \"3\"\ncommand_memory = \"0\"\n",
    );
    let never = || false;
    // A project's ready-made build runs the whole time. It is no task's and gives up by itself: never waited for.
    let build = eng.last_heavy_place("The project's ready-made build", &never);
    assert!(build.is_some());
    let waited = |e: &Engine| -> Vec<(i64, String, bool)> {
        e.still_at_work()
            .0
            .iter()
            .map(|w| {
                let runs = w["runs"].as_str().unwrap_or("").to_string();
                (w["task"].as_i64().unwrap(), runs, w["waited"] == true)
            })
            .collect()
    };
    let until = |what: &str, there: &dyn Fn() -> bool| {
        let clock = std::time::Instant::now();
        while !there() {
            assert!(clock.elapsed() < Duration::from_secs(30), "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // One that asks for a place on a thread of its own: whether it had to wait, and whether it has gone.
    let asks = |task: i64, what: &'static str| {
        let (waits, went) = (
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
        );
        let (eng, w, g) = (eng.clone(), waits.clone(), went.clone());
        let thread = std::thread::spawn(move || {
            let told = || w.store(true, Ordering::SeqCst);
            let place = eng.heavy_place(task, what, &|| false, &told);
            g.store(true, Ordering::SeqCst);
            drop(place);
        });
        (thread, waits, went)
    };
    let runs = eng.heavy_place(1, "The project's check", &never, &|| {});
    assert!(runs.is_some());
    let ask = Ask {
        wait: Some(10),
        ..Ask::default()
    };
    assert!(eng.restart_ask(ask, How::InPlace, 0).unwrap());
    assert!(eng.restart_closes() && eng.starts_no_turns());
    assert_eq!(waited(&eng), [(1, "The project's check".to_string(), true)]);
    assert!(
        matches!(eng.restart_due(), Due::Wait),
        "it waits for the check"
    );

    // There is room for a second command, yet it does not start: it stands in line, and is not waited for.
    let (in_line, held, went) = asks(2, "The agent's check");
    // As a task at work is known, before its command has its place.
    lock(&eng.commands).insert(2, Arc::new(AtomicBool::new(false)));
    until("the second is in line", &|| {
        held.load(Ordering::SeqCst) && eng.check_line.tasks().1.contains(&2)
    });
    assert_eq!(waited(&eng)[1], (2, String::new(), false));
    assert!(!went.load(Ordering::SeqCst));
    let words = eng.heavy_view();
    assert!(
        words[&2]["words"]
            .as_str()
            .unwrap()
            .contains("does not start now: Workroom is about to restart"),
        "{words:?}"
    );

    // Nor does a workflow's command, which waits in its item's row and goes on after the restart.
    let (flow, flow_held, flow_went) = asks(4, "The workflow's command");
    until("the workflow's command is in line", &|| {
        flow_held.load(Ordering::SeqCst) && eng.check_line.tasks().1.contains(&4)
    });
    assert!(waited(&eng).iter().all(|w| w.0 != 4));
    drop(runs);

    // Workroom's own work between two things (here: a workflow that acts) is waited for, while its time lasts.
    lock(&eng.flowing).insert(3);
    assert_eq!(waited(&eng).last(), Some(&(3, String::new(), true)));
    assert!(matches!(eng.restart_due(), Due::Wait));
    lock(&eng.flowing).remove(&3);

    // Nothing is waited for any more, whatever stands in line: the restart is due.
    let going = match eng.restart_due() {
        Due::Go(How::InPlace, guard) => guard,
        _ => panic!("with only commands in line left, the restart is not due"),
    };
    // Asked for once more meanwhile, it is the same restart, and it is still being made.
    assert!(!eng.restart_ask(ask, How::InPlace, 0).unwrap());
    assert!(eng.check_line.holds_all());
    assert!(!flow_went.load(Ordering::SeqCst) && !went.load(Ordering::SeqCst));
    drop(going);

    // Called off, those in line go by themselves.
    eng.restart_call_off().unwrap();
    in_line.join().unwrap();
    flow.join().unwrap();
    lock(&eng.commands).remove(&2);
    assert!(
        went.load(Ordering::SeqCst) && flow_went.load(Ordering::SeqCst) && !eng.restart_closes()
    );
    assert!(matches!(eng.restart_due(), Due::CalledOff));

    // One that cannot be made opens the line again too, and says why: also one that was already due.
    assert!(eng.restart_ask(ask, How::InPlace, 0).unwrap());
    assert!(eng.check_line.is_shut());
    assert!(matches!(eng.restart_due(), Due::Go(..)));
    eng.restart_failed("the settings cannot be read");
    assert!(!eng.check_line.is_shut() && !eng.restart_closes());
    assert_eq!(eng.restart_view()["failed"], "the settings cannot be read");
    let after = eng.heavy_place(4, "The workflow's command", &never, &|| {});
    assert!(after.is_some());
    drop(build);
}

/// A restart waits for a check on this machine also when a turn of the same task runs beside it. A turn alone is not
/// waited for, and neither is a check that the project's CI runs: a cut costs that one nothing.
#[test]
fn a_restart_waits_for_a_check_beside_a_turn_of_the_same_task() {
    use restart::{Ask, Due, How};
    let dir = testdir::TestDir::new("wr", "restart-check-beside-turn");
    let (eng, _, _) = engine_with_two_projects(&dir);
    eng.db(|c| {
        c.execute_batch(
            "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (7, 1, 't', 'p', 'working', 1), (8, 1, 'u', 'p', 'working', 1);
             INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (7, 7, 'author', 'claude', 'idle', 1), (8, 8, 'author', 'claude', 'idle', 1);
             INSERT INTO turns (id, session_id, prompt, state, started_ts) VALUES (7, 7, 'p', 'running', 1), (8, 8, 'p', 'running', 1);",
        )
        .map_err(|e| e.to_string())
    })
    .unwrap();
    let ask = Ask {
        wait: Some(10),
        ..Ask::default()
    };
    assert!(eng.restart_ask(ask, How::InPlace, 0).unwrap());
    let waited = |task: i64| {
        let (all, _) = eng.still_at_work();
        let own = all.into_iter().find(|w| w["task"] == task).unwrap();
        (
            own["what"].as_str().unwrap().to_string(),
            own["waited"] == true,
        )
    };
    assert_eq!(waited(7), ("turn".to_string(), false));
    assert!(
        !matches!(eng.restart_due(), Due::Wait),
        "two turns alone are not waited for"
    );
    eng.restart_call_off().unwrap();
    assert!(eng.restart_ask(ask, How::InPlace, 0).unwrap());
    // A check on this machine that has no place yet (its work is being copied) is waited for, beside the turn too.
    lock(&eng.checking).insert(7, None);
    assert_eq!(waited(7), ("turn".to_string(), true));
    assert_eq!(waited(8), ("turn".to_string(), false));
    assert!(matches!(eng.restart_due(), Due::Wait));
    // One that runs in the project's CI is not: its runs go on there, and are read after the restart.
    eng.db(|c| {
        c.execute_batch("UPDATE folders SET check_ci = 'github' WHERE id = (SELECT main_folder FROM projects WHERE id = 1)")
            .map_err(|e| e.to_string())
    })
    .unwrap();
    assert_eq!(waited(7), ("turn".to_string(), false));
    assert!(!matches!(eng.restart_due(), Due::Wait));
    lock(&eng.checking).remove(&7);
    eng.restart_call_off().unwrap();
}

/// An engine of its own in `dir`, with two projects, by their ids.
fn engine_with_two_projects(dir: &std::path::Path) -> (Arc<Engine>, i64, i64) {
    let eng = engine_in(dir, "");
    let project = |name: &str| {
        eng.db(|c| project_folder::for_a_test(c, name, &format!("/tmp/no-such-{name}")))
            .unwrap()
    };
    let (one, two) = (project("one"), project("two"));
    (eng, one, two)
}

#[test]
fn a_projects_setting_is_saved_recorded_and_told_to_the_pages_once() {
    let dir = testdir::TestDir::new("wr", "project-setting");
    let (eng, one, two) = engine_with_two_projects(&dir);
    let pages = eng.subscribe();
    let save = || {
        eng.set_after_finish(one, &json!({"command": " make deploy "}))
            .unwrap()
    };
    let row = save();
    assert_eq!(
        (row["id"].as_i64(), row["after_finish"].as_str()),
        (Some(one), Some("make deploy")),
        "the project's new row is given back"
    );
    assert_eq!(eng.project(two).unwrap().after_finish, "");
    let recorded = || {
        eng.record_entries(None, Some("project."), usize::MAX)
            .unwrap()["entries"]
            .as_array()
            .unwrap()
            .clone()
    };
    let entries = recorded();
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e["actor"], "person");
    assert_eq!(e["action"], "project.after_finish");
    assert_eq!(e["subject"], format!("project/{one}"));
    assert_eq!(e["detail"]["project"], one);
    assert_eq!(e["detail"]["command"], "make deploy");
    let told: Value = serde_json::from_str(&pages.try_recv().unwrap().1).unwrap();
    assert_eq!(
        (&told["task_id"], &told["kind"], &told["data"]),
        (&json!(0), &json!("state"), &json!({"project": one}))
    );
    // The same again changes nothing: no entry, and nothing told.
    save();
    assert_eq!(recorded().len(), 1);
    assert!(pages.try_recv().is_err());
}

#[test]
fn a_note_said_in_one_task_counts_as_said_for_its_project_only() {
    let dir = testdir::TestDir::new("wr", "told-in-project");
    let (eng, one, two) = engine_with_two_projects(&dir);
    let task = eng
        .db(|c| {
            db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)",
                params![one],
            )
        })
        .unwrap();
    let no_check = "\"no_check\":true";
    assert!(!eng.told_in_project(one, no_check));
    // The same words in something that is not a note do not count.
    eng.emit(task, 0, "say", json!({"no_check": true}));
    assert!(!eng.told_in_project(one, no_check));
    eng.emit(task, 0, "note", json!({"text": "x", "no_check": true}));
    assert!(eng.told_in_project(one, no_check));
    assert!(!eng.told_in_project(two, no_check), "another project");
    // Each language is said on its own.
    eng.emit(task, 0, "note", json!({"text": "x", "runtime": "Python"}));
    assert!(eng.told_in_project(one, "\"runtime\":\"Python\""));
    assert!(!eng.told_in_project(one, "\"runtime\":\"Node.js\""));
}

/// The project's coordinator, on, and a task the coordinator started.
pub(crate) fn lead_and_its_task(eng: &Engine, one: i64) -> (i64, i64) {
    let lead = eng
        .db(|c| {
            db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, lead_of, created_ts) \
                 VALUES (?1, 'lead', 'p', 'idle', ?1, 1)",
                params![one],
            )
        })
        .unwrap();
    eng.db(|c| {
        db::exec(
            c,
            "UPDATE projects SET lead_on = 1, lead_task = ?1 WHERE id = ?2",
            params![lead, one],
        )
    })
    .unwrap();
    let task = eng
        .db(|c| {
            db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, source, created_ts) \
                 VALUES (?1, 'build', 'p', 'idle', ?2, 1)",
                params![one, format!("lead:{lead}")],
            )
        })
        .unwrap();
    (lead, task)
}

/// What the coordinator `lead` has been told.
fn news_of(eng: &Engine, lead: i64) -> Vec<Value> {
    eng.db(|c| {
        db::rows(
            c,
            "SELECT text FROM messages WHERE to_task = ?1 AND from_actor = ?2",
            params![lead, leads::NEWS],
        )
    })
    .unwrap()
}

#[test]
fn a_check_that_could_not_run_at_all_wakes_the_coordinator() {
    let dir = testdir::TestDir::new("wr", "check-error-wakes-lead");
    let (eng, one, _two) = engine_with_two_projects(&dir);
    let (lead, task) = lead_and_its_task(&eng, one);
    // A check that could not run (state `error`) is news for the coordinator, as a failed one left to it is.
    eng.after_failed_check(
        (task, check_fix::Which::Full),
        ("workroom", "abc"),
        ("error", "the sandbox would not build"),
        "make test",
        "",
    );
    let news = news_of(&eng, lead);
    assert_eq!(news.len(), 1, "the coordinator hears of it once");
    let text = news[0]["text"].as_str().unwrap_or("");
    assert!(
        text.contains(&format!("Task {task} \u{201c}build\u{201d}: its check could not run: the sandbox would not build")),
        "the news says which task and why: {text}"
    );
}

/// An item on a workflow of the person's own that is over: Workroom starts no turn on it for a check that fails then,
/// but where the project's check waits for Finish; and there not on one that was ended as stopped, unless the person
/// finished it.
#[test]
fn what_a_check_finds_in_an_item_whose_workflow_is_over_goes_to_its_agent_only_at_finish() {
    let dir = testdir::TestDir::new("wr", "check-after-own-flow");
    let (eng, one, _two) = engine_with_two_projects(&dir);
    let (_lead, task) = lead_and_its_task(&eng, one);
    let parsed = json!({"steps": [{"id": "doing"}, {"id": "done", "final": true, "category": "done"},
        {"id": "given-up", "final": true, "category": "stopped"}]});
    let run = |sql: &str, with: &[&dyn rusqlite::ToSql]| {
        eng.db(|c| db::exec(c, sql, with)).unwrap();
    };
    run(
        "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'own', '', ?1, 1)",
        &[&parsed.to_string()],
    );
    let old = Some("the item's workflow says what comes next");
    for (when, step, finished, held) in [
        ("turn", "doing", false, old),
        ("turn", "done", false, old),
        ("turn", "given-up", true, old),
        ("asked", "done", false, old),
        (
            "finish",
            "doing",
            false,
            Some("the item's workflow is not over, and says what comes next"),
        ),
        ("finish", "done", false, None),
        (
            "finish",
            "given-up",
            false,
            Some("the item's workflow ended it as stopped"),
        ),
        ("finish", "given-up", true, None),
    ] {
        run(
            &project_folder::set("check_command = 'x', check_when = ?1", 2),
            &[&when, &one],
        );
        run(
            "UPDATE tasks SET workflow = 'own', workflow_sha = 'w1', step = ?1 WHERE id = ?2",
            &[&step, &task],
        );
        run("DELETE FROM finish_line", &[]);
        if finished {
            run(
                "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, choices, checked, rounds) \
                 VALUES (?1, ?2, 1, 1, 1, 'left', 'abc', '', 0, 0)",
                &[&task, &one],
            );
        }
        run("DELETE FROM events", &[]);
        // One that failed online was finished by the person, whenever the project's own check runs.
        let (item, project) = (eng.row("tasks", task), eng.row("projects", one));
        let online = eng.held_by_its_workflow(&item.unwrap(), &project.unwrap(), true);
        assert_eq!(online.is_some(), step == "doing", "{when} {step} online");
        // Its work copy is not there, so what is not held by its workflow is by the next thing asked (`moved`).
        eng.after_failed_check(
            (task, check_fix::Which::Full),
            ("workroom", "abc"),
            ("failed", "it ended with 1"),
            "x",
            "",
        );
        let said = eng
            .db(|c| {
                db::one(
                    c,
                    "SELECT json_extract(data, '$.check_held') AS held, json_extract(data, '$.text') AS text, \
                     json_extract(data, '$.send') AS send FROM events WHERE kind = 'note' AND task_id = ?1",
                    params![task],
                )
            })
            .unwrap()
            .unwrap_or_default();
        let case = format!("{when} {step} {finished}: {said}");
        match held {
            Some(why) => {
                assert_eq!(said["held"], "workflow", "{case}");
                assert_eq!(
                    said["text"],
                    format!("Not sent to the agent: {why}."),
                    "{case}"
                );
                assert_eq!(said["send"], 1, "{case}");
            }
            None => assert_eq!(said["held"], "moved", "{case}"),
        }
    }
}

#[test]
fn a_check_that_ends_before_its_item_waits_for_it_is_followed_all_the_same() {
    let dir = testdir::TestDir::new("wr", "check-before-its-wait");
    let (eng, one, _two) = engine_with_two_projects(&dir);
    let (_lead, task) = lead_and_its_task(&eng, one);
    let at_once = |why: &str| {
        let begun = std::time::Instant::now();
        assert!(!eng.check_is_followed(task, false), "{why}");
        assert!(
            begun.elapsed() < super::check::LIST_WAIT,
            "said without a wait: {why}"
        );
    };
    super::lock(&eng.flowing).insert(task);
    at_once("it is on no workflow of the person's own");
    super::lock(&eng.flowing).remove(&task);
    eng.db(|c| {
        db::exec(
            c,
            "UPDATE tasks SET workflow = 'own' WHERE id = ?1",
            params![task],
        )
    })
    .unwrap();
    at_once("no workflow acts on it");
    // Its turn has just ended, then the workflow acts on it, and brings it into the step that waits only then.
    let follows = eng.following(task);
    let eng = &eng;
    std::thread::scope(|s| {
        s.spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            super::lock(&eng.flowing).insert(task);
            drop(follows);
            std::thread::sleep(std::time::Duration::from_millis(150));
            eng.db(|c| {
                db::exec(
                    c,
                    "UPDATE tasks SET flow = ?1 WHERE id = ?2",
                    params![r#"{"running": {"action": "run_check"}}"#, task],
                )
            })
            .unwrap();
            super::lock(&eng.flowing).remove(&task);
        });
        assert!(eng.check_is_followed(task, false), "it gets there");
    });
    assert!(
        !eng.check_is_followed(task, true),
        "its step waits for the full check, not for the quick one"
    );
}

#[test]
fn a_notice_told_twice_rings_and_reaches_the_coordinator_once() {
    let dir = testdir::TestDir::new("wr", "notice-told-once");
    let (eng, one, _two) = engine_with_two_projects(&dir);
    let (lead, task) = lead_and_its_task(&eng, one);
    // The person has taken it up, so nobody else drives it and the bell rings at once. For one that the coordinator
    // drives: `whose_move::tests::the_bell_of_a_task_its_coordinator_drives_waits_and_rings_once`.
    eng.driven_by(task, &whose_move::Driver::Person);
    let tell = |key: &str| {
        eng.notice(notices::Notice {
            key: key.to_string(),
            kind: "ready",
            task_id: task,
            room_id: 0,
            title: "build is ready for you".to_string(),
            body: String::new(),
        });
        let told = news_of(&eng, lead)
            .iter()
            .map(|n| {
                n["text"]
                    .as_str()
                    .unwrap_or("")
                    .matches("ready for you")
                    .count()
            })
            .sum::<usize>();
        let rung = eng.notices_view(None).unwrap()["notices"]
            .as_array()
            .unwrap()
            .len();
        (rung, told)
    };
    assert_eq!(tell("ready-1"), (1, 1));
    assert_eq!(tell("ready-1"), (1, 1), "the same again tells nobody");
    assert_eq!(tell("ready-2"), (2, 2));
}

#[test]
fn rows_are_read_with_the_tasks_a_workflow_acts_on_as_one_moment() {
    let dir = testdir::TestDir::new("workroom-acted-on", "moment");
    let e = engine_in(&dir, "");
    let task = |id: i64| json!({"id": id});
    // Nothing begins or ends meanwhile: one read, with what was held then.
    let held = e.flow_claim(7).ok().unwrap();
    let mut reads = 0;
    let (_, acted) = e
        .with_acted_on(|| {
            reads += 1;
            Ok(())
        })
        .ok()
        .unwrap();
    assert_eq!(reads, 1);
    assert!(acted.has(&task(7)) && !acted.has(&task(8)));
    // A run of actions ends while the rows are read, so they may be from its middle: they are read again, and
    // the task is at rest in what is read then.
    let (mut held, mut reads) = (Some(held), 0);
    let (_, acted) = e
        .with_acted_on(|| {
            reads += 1;
            held.take();
            Ok(())
        })
        .ok()
        .unwrap();
    assert_eq!(reads, 2);
    assert!(!acted.has(&task(7)));
    // A run begins while the rows are read and goes on, so the rows may hold its first write: they are read again,
    // and the task is acted on in what is read then. (Without this a task not held at the first look would be
    // shown at rest with the row of its run's middle.)
    let (mut kept, mut reads) = (None, 0);
    let (_, acted) = e
        .with_acted_on(|| {
            reads += 1;
            if reads == 1 {
                kept = Some(e.flow_claim(5).ok().unwrap());
            }
            Ok(())
        })
        .ok()
        .unwrap();
    assert_eq!(reads, 2);
    assert!(acted.has(&task(5)) && !acted.has(&task(9)));
    drop(kept);
    // One that begins and ends within the read is in `flowing` neither before nor after: read again all the same.
    let mut reads = 0;
    let (_, acted) = e
        .with_acted_on(|| {
            reads += 1;
            if reads == 1 {
                drop(e.flow_claim(9).ok().unwrap());
            }
            Ok(())
        })
        .ok()
        .unwrap();
    assert_eq!(reads, 2);
    assert!(!acted.has(&task(9)));
    // Runs begin and end at every read: after the tries every task counts as acted on, rather than one of them
    // being shown at rest in the middle of its move.
    let mut reads = 0;
    let (_, acted) = e
        .with_acted_on(|| {
            reads += 1;
            drop(e.flow_claim(9).ok().unwrap());
            Ok(())
        })
        .ok()
        .unwrap();
    assert_eq!(reads, STEADY_TRIES);
    assert!(acted.has(&task(9)) && acted.has(&task(1)));
    // A read that fails is the answer, and is not tried again.
    let mut reads = 0;
    let failed = e.with_acted_on(|| -> R<()> {
        reads += 1;
        Err(no(500, "the rows could not be read"))
    });
    assert!(failed.is_err() && reads == 1);
    // A task that is held a second time is refused, and that changes nothing a reader waits for.
    let _held = e.flow_claim(3).ok().unwrap();
    let mut reads = 0;
    let (_, acted) = e
        .with_acted_on(|| {
            reads += 1;
            assert!(e.flow_claim(3).is_err());
            Ok(())
        })
        .ok()
        .unwrap();
    assert_eq!(reads, 1);
    assert!(acted.has(&task(3)));
}

/// A reading of the record goes a line at a time and keeps only what was asked for. It gives what the reading it
/// replaces gave, which held every entry of the record at once: that one is written out here to compare with.
#[test]
fn a_reading_of_the_record_line_by_line_gives_what_reading_it_whole_gave() {
    let dir = testdir::TestDir::new("wr", "record-readings");
    let eng = engine_in(&dir, "");
    for n in 0..60 {
        let (action, about) = match n % 5 {
            0 => ("task.merge", subject(1)),
            1 => ("settings.set", "settings".to_string()),
            2 => ("task.update", subject(2)),
            3 => ("decision", "area/record".to_string()),
            _ => ("org.change", "org/other".to_string()),
        };
        let org = if n % 3 == 0 { "other" } else { "default" };
        eng.rec(
            "person",
            action,
            &about,
            json!({"n": n, "task": n % 3, "org": org}),
        )
        .unwrap();
    }
    // A line that is no entry, as one cut short is, and one that ends without a line end.
    let file = crate::paths::record_file(&eng.home);
    let mut text = std::fs::read_to_string(&file).unwrap();
    text.push_str("{\"action\":\"task.merge\",\"subject\":\"task/1\"\n{\"action\":\"task.merge\",\"subject\":\"task/1\",\"detail\":{\"n\":99}}");
    std::fs::write(&file, &text).unwrap();
    let whole: Vec<Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    assert!(whole.len() >= 61, "{}", whole.len());

    let was = |task: Option<i64>, actions: Option<&str>, limit: usize| {
        let want = task.map(subject);
        let mut entries: Vec<Value> = whole
            .iter()
            .filter(|e| {
                want.as_deref().is_none_or(|s| {
                    e["subject"] == s
                        || (e["action"] == "decision" && e["detail"]["task"].as_i64() == task)
                })
            })
            .filter(|e| {
                actions.is_none_or(|a| e["action"].as_str().is_some_and(|n| n.starts_with(a)))
            })
            .cloned()
            .collect();
        let total = entries.len();
        if entries.len() > limit {
            entries.drain(..entries.len() - limit);
        }
        json!({"total": total, "entries": entries})
    };
    let placing = eng.placing("default").unwrap();
    let was_in = |actions: Option<&str>, limit: usize| {
        let mut answer = was(None, actions, usize::MAX);
        let all = answer["total"].as_u64().unwrap() as usize;
        let entries = answer["entries"].as_array_mut().unwrap();
        entries.retain(|e| placing.of_entry(e, "default") != placing::Place::Elsewhere);
        let kept = entries.len();
        entries.drain(..kept.saturating_sub(limit));
        answer["total"] = json!(kept);
        answer["elsewhere"] = json!(all - kept);
        answer
    };
    let mut some_elsewhere = false;
    for actions in [
        None,
        Some("task."),
        Some("settings."),
        Some("decision"),
        Some("no such"),
    ] {
        for limit in [0, 1, 6, 1000, usize::MAX] {
            for task in [None, Some(1), Some(2), Some(9)] {
                assert_eq!(
                    eng.record_entries(task, actions, limit).unwrap(),
                    was(task, actions, limit),
                    "{task:?} {actions:?} {limit}"
                );
            }
            let now = eng.record_entries_in("default", actions, limit).unwrap();
            assert_eq!(now, was_in(actions, limit), "{actions:?} {limit}");
            some_elsewhere |=
                now["elsewhere"].as_u64() > Some(0) && now["total"].as_u64() > Some(0);
        }
    }
    assert!(
        some_elsewhere,
        "the test tells an organization's entries from another's"
    );
    assert_eq!(was(Some(1), None, 6)["entries"][5]["detail"]["n"], 99);
}

/// A record with bytes in it that are not text was not read at all, and still is not: no reading goes by the lines
/// around the damaged one.
#[test]
fn a_record_with_bytes_that_are_not_text_gives_no_entries_but_an_error() {
    let dir = testdir::TestDir::new("wr", "record-not-text");
    let eng = engine_in(&dir, "");
    let kinds = |v: &str| json!({"key": "agent.kinds", "value": v, "via": "page"});
    eng.rec("person", "settings.set", "settings", kinds("claude,pi"))
        .unwrap();
    eng.rec("person", "settings.set", "settings", kinds("claude"))
        .unwrap();
    eng.rec("person", "task.merge", &subject(1), json!({}))
        .unwrap();
    assert_eq!(eng.record_entries(Some(1), None, 6).unwrap()["total"], 1);
    assert!(eng.record_entries_in("default", None, 6).is_ok());
    let off = eng.agent_turned_off("pi");
    assert_eq!(
        (&off["action"], &off["via"]),
        (&json!("settings.set"), &json!("page"))
    );

    let file = crate::paths::record_file(&eng.home);
    let mut bytes = std::fs::read(&file).unwrap();
    bytes.extend_from_slice(
        b"{\"action\":\"task.merge\",\"subject\":\"task/1\",\"detail\":{\"by\":\"\xff\"}}\n",
    );
    std::fs::write(&file, &bytes).unwrap();
    assert!(std::fs::read_to_string(&file).is_err());
    for limit in [0, 6, usize::MAX] {
        let asked = eng.record_entries(Some(1), None, limit).unwrap_err();
        assert_eq!(asked.status, 500, "{limit}");
        assert!(
            asked.text.contains("the record cannot be read"),
            "{}",
            asked.text
        );
        assert!(
            eng.record_entries_in("default", None, limit).is_err(),
            "{limit}"
        );
    }
    // What it read before the damaged line is not gone by either.
    let off = eng.agent_turned_off("pi");
    assert_eq!(
        (&off["at"], &off["action"]),
        (&Value::Null, &Value::Null),
        "{off}"
    );
}

/// When an agent kind left the settings is read from the record a line at a time: the change that took the word
/// out, not one after it that did not name it either, and nothing once a later change names it again.
#[test]
fn when_an_agent_was_turned_off_is_the_change_that_took_its_word_out() {
    let dir = testdir::TestDir::new("wr", "record-turned-off");
    let eng = engine_in(&dir, "");
    let kinds = |v: &str, via: &str| json!({"key": "agent.kinds", "value": v, "via": via});
    let set = |v: &str, via: &str| {
        eng.rec("person", "settings.set", "settings", kinds(v, via))
            .unwrap()
    };
    assert_eq!(
        eng.agent_turned_off("pi")["at"],
        Value::Null,
        "nothing in the record"
    );
    set("claude, pi", "page");
    assert_eq!(eng.agent_turned_off("pi")["at"], Value::Null, "it is named");
    set("claude", "page");
    eng.rec("person", "task.merge", &subject(1), json!({}))
        .unwrap();
    set("claude,codex", "terminal");
    let off = eng.agent_turned_off("pi");
    assert_eq!(
        off["via"], "page",
        "the change that took it out, not the one after: {off}"
    );
    assert_eq!(off["action"], "settings.set");
    assert!(off["at"].as_i64().is_some(), "{off}");
    set("claude,pi", "terminal");
    assert_eq!(eng.agent_turned_off("pi")["at"], Value::Null, "named again");
    eng.rec(
        "person",
        "settings.unset",
        "settings",
        json!({"key": "agent.kinds", "via": "terminal"}),
    )
    .unwrap();
    let off = eng.agent_turned_off("pi");
    assert_eq!(
        (&off["action"], &off["via"]),
        (&json!("settings.unset"), &json!("terminal"))
    );
    eng.rec(
        "person",
        "settings.account.remove",
        "settings",
        json!({"id": "pi", "via": "page"}),
    )
    .unwrap();
    assert_eq!(
        eng.agent_turned_off("pi")["action"],
        "settings.account.remove"
    );
    assert_eq!(eng.agent_turned_off("claude")["action"], "settings.unset");
}

/// The hang of two looks at one waiting task: a thread held the mark of the tasks being looked at and asked for it
/// again. Every new task waited behind it for ever, and the health answer passed. A thread of its own now looks at
/// such parts without waiting for them, and the health answer fails with what to do.
#[test]
fn a_part_of_the_engine_that_is_never_given_back_fails_the_health_answer() {
    let dir = testdir::TestDir::new("wr", "health-stuck");
    let eng = engine_in(&dir, "");
    let starting = |eng: &Engine| eng.health()["checks"]["work:starting"][0].clone();
    assert_eq!(starting(&eng)["status"], "pass", "{}", starting(&eng));

    let (held, hold) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
    let keeper = {
        let eng = eng.clone();
        std::thread::spawn(move || {
            let _mark = lock(&eng.after_looking);
            held.0.send(()).unwrap();
            let _ = hold.1.recv();
        })
    };
    held.1.recv().unwrap();
    // The engine started its own watch, which looks every few seconds: its first look at the held part comes.
    let by = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while eng.held_seen.looks("after_looking") == 0 {
        assert!(
            std::time::Instant::now() < by,
            "the engine's own watch never looked"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(starting(&eng)["status"], "pass", "one look is not stuck");
    // The rest of the minute with a watch that looks often, so the test waits for the thing and not for the time.
    eng.start_held_watch(std::time::Duration::from_millis(5));
    // A look does not wait for the part.
    let began = std::time::Instant::now();
    eng.held_look(now());
    assert!(began.elapsed() < std::time::Duration::from_secs(2));
    let until = |want: &str| {
        let by = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while starting(&eng)["status"] != want {
            assert!(
                std::time::Instant::now() < by,
                "never {want}: {}",
                starting(&eng)
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        starting(&eng)
    };
    let said = until("fail");
    let (output, fix) = (
        said["output"].as_str().unwrap(),
        said["fix"][0].as_str().unwrap(),
    );
    assert!(
        output.ends_with("(for a report of this fault: after_looking)"),
        "{said}"
    );
    assert!(fix.contains("workroom service restart --now"), "{said}");
    assert_eq!(eng.health()["status"], "fail");

    drop(hold.0);
    keeper.join().unwrap();
    until("pass");
}
