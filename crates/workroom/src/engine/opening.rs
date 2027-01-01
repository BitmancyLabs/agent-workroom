//! The start: how the engine is built from the data folder and the settings, and what is done before anything else can
//! happen: what the last stop cut is found and taken up again, and the threads that go on beside it begin.
//!
//! The order of the steps counts. What each step needs from the ones before stands at the step.

use super::*;

/// Take away the second name of an agent's sign-in that the last run left behind (it ended mid-turn).
fn drop_shown_logins(home: &Path) {
    if let Ok(folders) = std::fs::read_dir(home.join("sign-in")) {
        for folder in folders.flatten() {
            let _ = std::fs::remove_file(folder.path().join(entry::SHOWN_LOGIN_NAME));
        }
    }
    // All that a cut search left (`searcher/`), its name for the sign-in with it.
    check::remove_tree(&home.join("searches"));
}

impl Engine {
    pub fn open(home: PathBuf, cfg: Config) -> Result<Arc<Engine>, String> {
        for sub in [
            "",
            "sessions",
            "login",
            "worktrees",
            "record",
            "wall",
            "checks",
            "commands",
            "sign-in",
            "history",
            "made",
        ] {
            crate::fsutil::private_dir(&home.join(sub))?;
        }
        drop_shown_logins(&home);
        write_wall(&home)?;
        let conn = crate::database::open(&home)?;
        // The projects of the database, besides the file's own: an account whose login folder is in one is not used,
        // and the settings say why. The start is not refused for it: no project is taken out of the database, so
        // a Workroom that knew such a project before the rule would not start again, and the account could not be
        // changed from the page.
        let in_database = project_folder::all(&conn)?;
        let projects: Vec<PathBuf> = in_database
            .iter()
            .map(|p| PathBuf::from(p.folder()))
            .collect();
        // The plain folders whose history Workroom keeps: from here on, every git call on one of them uses its
        // repository in the data folder (`engine/kept.rs`).
        for p in in_database.iter().filter(|p| p.is_kept()) {
            worktree::keep_history(Path::new(p.folder()), Path::new(p.history()));
        }
        let mut agents_now = cfg.agents.clone();
        let login_problem = crate::settings::without_logins_in(&mut agents_now, &projects);
        // A sign-in file in a project is still refused: git would take it into a commit.
        crate::settings::logins_outside(&agents_now, &projects)?;
        let words = crate::settings::Settings::load()
            .ok()
            .and_then(|s| crate::settings::word_warnings(&s));
        let login_problem = match (login_problem, words) {
            (Some(a), Some(b)) => Some(format!("{a} {b}")),
            (a, b) => a.or(b),
        };
        let own_person = people::own(&conn)?;
        on_its_way::number_further_on(&conn)?;
        let reads = Reads::open(&crate::paths::db_file(&home))?;
        let store = Store::open(&crate::paths::db_file(&home))?;
        let recorder = Recorder::open(crate::paths::record_file(&home), store, Waits::default())?;
        let agents = (
            cfg.settings_seen.clone(),
            Arc::new(agents_now),
            login_problem,
        );
        let engine = Arc::new(Engine {
            home,
            own_person,
            cfg,
            db: Mutex::new(conn),
            reads,
            finding: find_said::Finding::default(),
            said_index: crate::said_index::Care::default(),
            recorder: Arc::new(recorder),
            hub: Mutex::new(Vec::new()),
            live: Mutex::new(HashMap::new()),
            git_repos: Mutex::new(HashMap::new()),
            bringing: Mutex::new(HashMap::new()),
            starting: starting::Gate::default(),
            connecting: services::Connecting::default(),
            room: Mutex::default(),
            line_shown: shared_answer::Shared::default(),
            stirred: stirred::Stirred::default(),
            finish_line: finish_line::Line::default(),
            pulls: finish_pull::Pulls::default(),
            restarting: Mutex::new(restart::Restarting::default()),
            servers_off: own_servers::ServersOff::default(),
            plan_looks: Mutex::default(),
            sign_in_looks: Mutex::default(),
            paused_looks: Mutex::default(),
            retried: Mutex::new(HashSet::new()),
            refusal_told: Mutex::new(HashSet::new()),
            cut_off_told: Mutex::new(HashMap::new()),
            verified: Mutex::new(None),
            record_checked: Mutex::new(None),
            consent_word: Mutex::new(None),
            consent_refused: AtomicBool::new(false),
            checking: Mutex::new(HashMap::new()),
            check_stops: Mutex::default(),
            quick_after: Mutex::default(),
            quick_begins: Mutex::default(),
            own_words_trials: Mutex::new(Vec::new()),
            check_line: check_line::Lines::default(),
            memory_watch: Arc::default(),
            keeping: Mutex::new(()),
            following: Mutex::new(HashMap::new()),
            to_follow: Mutex::new(HashMap::new()),
            seeding: Mutex::new(()),
            ready: Mutex::new(()),
            making_ready: AtomicBool::new(false),
            ahead: Mutex::default(),
            offered: Mutex::default(),
            offers: Mutex::new(probe::Offers::default()),
            agents: Mutex::new(agents),
            taking_back: taking_back::TakingBack::default(),
            half_saved: half_saved::HalfSaved::default(),
            flowing: Mutex::new(HashSet::new()),
            flow_changes: AtomicUsize::new(0),
            step_room: Mutex::new(()),
            room_goes: Mutex::default(),
            commands: Mutex::new(HashMap::new()),
            command_waiters: Mutex::default(),
            making: Mutex::new(HashSet::new()),
            updating: Mutex::new(HashSet::new()),
            intake: Mutex::new(intake::Intake::default()),
            firing: Mutex::new(()),
            scratches: scratch::Watch::default(),
            me: std::sync::OnceLock::new(),
            awaiting: Mutex::new(messages::Awaiting::default()),
            backup_next: Mutex::new(0),
            backing_up: AtomicBool::new(false),
            space: space::Space::default(),
            clock_seen: health::ClockSeen::default(),
            held_seen: health::HeldSeen::default(),
            unsaved: saved::Unsaved::default(),
            started_ts: now(),
            tidied: Mutex::new(0),
            not_saved: Mutex::default(),
            disk_room: disk_room::Room::default(),
            lead_settling: Mutex::new(HashSet::new()),
            lead_refused: Mutex::default(),
            after_looking: Mutex::new(HashSet::new()),
            changed_files: Mutex::new(HashMap::new()),
            moves: whose_move::Moves::default(),
            asides: Mutex::new(HashSet::new()),
            note_changes: Mutex::default(),
            clash_counts: Mutex::new(HashMap::new()),
        });
        let _ = engine.me.set(Arc::downgrade(&engine));
        let left = engine.left_by_stop()?; // Before the first write: what follows changes these rows.
        engine.say_what_the_record_waits_for();
        engine.clear_old_scratch();
        engine.rec(
            "workroom",
            "workroom.start",
            "workroom",
            json!({
                "version": env!("CARGO_PKG_VERSION"),
                "agent": engine.cfg.agents.every.id,
                "program": engine.cfg.agents.every.program.to_string_lossy(),
                "pid": std::process::id(),
            }),
        )?;
        engine.database_steps_to_record();
        let cut_checks = engine.forget_running_checks(&left.checks);
        engine.forget_running_quick_checks();
        // Before anything runs: a run of an agent's that the last stop ended is closed in its conversation.
        engine.close_open_runs();
        // And before anything asks for a place: those the restart wrote down stand in the line again.
        engine.places_kept();
        engine.drop_old_check_copies();
        engine.load_same_work();
        engine.undo_half_moves();
        // The page does not wait for the work of turns the last stop cut: those tasks are left out of what follows
        // here, and each has it done once its own work is back (`recover.rs`).
        let cut_turns = engine.cut_turns(&left);
        engine.drop_cut_copies();
        engine.finish_after_restart(&left.finishes);
        engine.drop_cut_making();
        // After that one: it compares in the same place.
        engine.finish_halves_at_start();
        engine.start_track();
        // A project may have moved to another organization while Workroom was stopped.
        engine.directions_at_start();
        engine.take_back_rest();
        // The settings may run other programs than when Workroom stopped: before anything starts a turn or reads a list.
        engine.settle_programs(None);
        engine.flow_recover(None);
        engine.flow_recover_waiting(None);
        engine.rooms_after_restart(None);
        engine.after_finish_resume();
        engine.drop_open_grants();
        engine.news_sync();
        engine.load_offers();
        engine.start_schedules();
        engine.start_memory_watch();
        let (theirs, others) = cut_checks
            .into_iter()
            .partition(|(task_id, _)| engine.bringing_back(*task_id));
        engine.checks_after_restart(others);
        engine.quick_checks_after_restart(&|task_id| !engine.bringing_back(task_id));
        engine.finish_failures_again(None);
        engine.check_waits_again(None);
        engine.bring_back(cut_turns, theirs);
        warm_accounts(&engine);
        Ok(engine)
    }

    /// The open pages hear each time what waits to be written to the record changes.
    fn say_what_the_record_waits_for(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        self.recorder.when_changed(move || {
            if let Some(engine) = me.upgrade() {
                engine.emit_passing(0, "record_waiting", engine.record_waiting());
            }
        });
    }

    /// What was done to the database before this start opened the record: a change with its copy, a copy put back.
    /// Taken off the list after the record has it: a stop between the two says it twice rather than never.
    pub(super) fn database_steps_to_record(&self) {
        for (id, actor, action, detail) in self.db(crate::database::log).unwrap_or_default() {
            match action.as_str() {
                "database.change" => self.happened(&actor, "database.change", "database", detail),
                // Done with a command, which is given by the person who runs this computer.
                "database.put_back" => people::by(&self.own_person, || {
                    self.happened(&actor, "database.put_back", "database", detail)
                }),
                other => eprintln!("workroom: the database's list names a step this version does not know: {other}"),
            }
            let _ = self.db(|c| crate::database::logged(c, id));
        }
    }
}

/// What Accounts shows is asked once now, so the first visit to it does not wait on the programs (`said.rs`).
fn warm_accounts(engine: &Arc<Engine>) {
    let warm = Arc::clone(engine);
    let _ = std::thread::Builder::new()
        .name("accounts-warm".into())
        .spawn(move || {
            let _ = warm.accounts_view(Afresh::Nothing);
        });
}
