//! Whose move a task waits for, and why: the one place that says so. The task list, Needs you, the numbers in the
//! page's title and side column, the bell and `workroom task` all read what is said here and count nothing themselves
//! (`tests/pages-whose-move.mjs` and `tests/flow_whose_move.py` hold them to it).
//!
//! Where a task stands is a word (`standing.rs`). This file adds who has to act on it:
//!
//! - **Nobody**, while it goes on by itself, once it is closed, and before it is started.
//! - **The person, always**, for what only they can answer: a request, a question, an item to let in, a workflow that
//!   waits for them, two versions to choose from, finished work online that a person has to merge.
//! - **Its maker first, the person after**, for a task at rest: its turn ended, failed or was cut, its check failed,
//!   its answer is there to be read. A task somebody else made and drives is that one's to look at, and becomes the
//!   person's when the maker has looked and left it, gave it to the person, or has gone quiet.
//!
//! **Who the maker is.** As the task was made: another task (its workflow made it), the project's coordinator, else
//! the person. `tasks.driver` overrules that: `script` or `name:NAME` for whoever drives it with `workroom task`
//! ([`Driver`]), `person` once the person wrote to it themselves or was given it. Whoever finishes a task that then
//! waits in the line of finished work drives it too: when it is sent back, it is theirs to look at. A message from the
//! coordinator or the task that made it takes the task back.
//!
//! **What the person has put aside** until later is nobody's move until then, or until something new waits for them on the
//! task (`later.rs`).
//!
//! **When a maker still holds a task.** The coordinator, while news of its project waits for it or it works; the task
//! that made it, while that works or waits for its items to end; a driver of `workroom task`, until it has been quiet
//! for longer than the setting `tasks.maker_quiet_hours` allows (0: it never moves). Any `workroom task` command under
//! its name is a sign of life; without a name, one that names the task. Past that time the task is the person's, and
//! says that its maker has not looked, and since when.
//!
//! Area: Turns.

use std::collections::BTreeSet;

use super::at_once::AtOnce;
use super::attempts::could_not_start;
use super::attempts_row::{pieces, say_choice, waits_words, Piece};
use super::maker::{maker_of, one_line, Maker, ANSWER};
pub use super::maker::{named, Driver, Sender};
use super::notices::Notice;
use super::*;

/// The words of `standing.rs` that stop work until the person answers, whoever made the task. `line_stands`: the line of
/// finished work stands still on this task for something in the person's own folder.
/// `before_you_start`: only the person can accept it, and the task goes on by itself then.
pub(super) const STOPS: &[&str] = &[
    "asks",
    "before_you_start",
    "held",
    "decide",
    "choice",
    "line_stands",
];
/// Those of a task at rest that waits for a next move: its maker's, when it has one that still looks.
pub(super) const TURN: &[&str] = &[
    "failed",
    "stopped",
    "interrupted",
    "check_failed",
    "check_unsure",
    // The quick check after a turn, where no check of all the work has run (`quick_after.rs`).
    "quick_check_found",
    "sent_back",
    "online_back",
    "ready",
];

/// How a maker holds a task at rest: not any more (`None` from [`Engine::holds`]), or since when it was last heard of.
struct Hold {
    /// When it last did anything, or, when that is not known, when the task came to rest.
    seen: i64,
    /// It has had longer than the setting allows and did not look.
    quiet: bool,
}

/// What is kept between two looks.
#[derive(Default)]
pub(super) struct Moves {
    /// Whether two commits hold the same files, as git said (`Engine::branch_is_as_its_base`).
    pub(super) same: Mutex<HashMap<(String, String), bool>>,
    /// What git said of that and is not written down yet (`Engine::keep_same_work`).
    pub(super) same_to_keep: Mutex<Vec<((String, String), bool)>>,
    /// How often git was asked that.
    #[cfg(test)]
    pub(super) git_asked: AtomicUsize,
    /// Whose move each task with a maker was at the last look of [`Engine::moves_tick`].
    last: Mutex<HashMap<i64, String>>,
}

fn nobody(why: &str) -> Value {
    json!({"who": "", "why": why, "level": "", "maker": null, "seen": null, "quiet": false, "words": ""})
}

fn yours(why: &str, level: &str) -> Value {
    json!({"who": "you", "why": why, "level": level, "maker": null, "seen": null, "quiet": false, "words": ""})
}

impl Engine {
    /// Whose move the task waits for, and why. `word` is where it stands ([`Engine::standing`]). In the answer:
    ///
    /// - `who`: `you`, `maker`, or empty for nobody
    /// - `why`: the word for where it stands
    /// - `level`: `stops` (work cannot go on without the person's answer), `turn` (their next move) or `read` (an
    ///   answer to read); empty when it is not the person's
    /// - `maker`: `kind` (`task`, `coordinator` or `command`), `id` and `name`, when somebody else made it
    /// - `seen` and `quiet`: when the maker was last heard of, and whether that is too long ago
    /// - `since`: when the task came to rest, so when it began to wait for that maker
    /// - `words`: what to say of the maker, to be followed by the time `seen` when `quiet`
    /// - `later`, `put_aside`, `not_later` and `goes_on`: what the person has put aside, or can't ([`Engine::say_later`])
    ///
    /// - `choice`: only while a choice between two versions of a file waits, that and the files, in words
    ///
    /// `rows`: those the word was made of ([`Engine::at_once`]). `files`: those the person has to choose a version of
    /// ([`Engine::choice_waits`]).
    pub(super) fn whose_move(
        &self,
        task: &Value,
        word: &str,
        files: &[String],
        rows: &AtOnce,
    ) -> Value {
        // What stops its work already stays the reason.
        let word = match !files.is_empty() && !STOPS.contains(&word) {
            true => "choice",
            false => word,
        };
        let mut said = self.next_move(task, word, rows);
        if said["who"] == "you" {
            self.say_later(&mut said, task, rows);
        }
        if !files.is_empty() {
            said["choice"] = json!(versions::waits_words(files));
        }
        said
    }

    /// The same, whether the person has put it aside or not.
    fn next_move(&self, task: &Value, word: &str, rows: &AtOnce) -> Value {
        let id = task["id"].as_i64().unwrap_or(0);
        // The line stands still on this task for something only the person can put right.
        let line_stands = || {
            let place = rows.finish(id);
            place["state"] == "waits" && !place["still"].as_str().unwrap_or("").is_empty()
        };
        let word = match word {
            "line_to_finish" if line_stands() => "line_stands",
            // Merged online, and only the person can say what comes of what keeps it out of their folder.
            "online_back" if rows.merged_online(id) => "line_stands",
            _ => word,
        };
        // Put away by the person, and nothing has happened on it since.
        let away = task["archived_ts"].as_i64().unwrap_or(0);
        if away > 0 && word != "asks" && self.rest_since(task) <= away {
            return nobody(word);
        }
        let attempt = rows.attempt(id);
        // One that was not kept is about to be discarded: it waits for nobody.
        if attempt.is_some_and(|a| a["try_state"] != "open") {
            return nobody(word);
        }
        if STOPS.contains(&word) {
            return yours(word, "stops");
        }
        // Only a person merges it, whoever drives the task.
        if word == "online_back" && rows.pull(id)["way"] == pull_stands::PERSON {
            return yours(word, "turn");
        }
        // One of several at the same work: what is done waits for the others, and then for the choice
        // (`attempts_row.rs`). What went wrong is told at once.
        if attempt.is_some() {
            let wrong = matches!(word, "failed" | "interrupted")
                || word == "not_started" && could_not_start(&task["state"], &task["note"]);
            return if wrong {
                yours(word, "turn")
            } else {
                nobody(word)
            };
        }
        let level = match word {
            ANSWER => "read",
            w if TURN.contains(&w) => "turn",
            _ => return nobody(word),
        };
        // A quick chat's turn that was cut waits on nothing: it is read when the person comes back to it.
        if matches!(word, "stopped" | "interrupted") && rows.is_chat(task) {
            return nobody(word);
        }
        let mut out = yours(word, level);
        let maker = maker_of(task);
        if let Some(by) = handed_by(task).filter(|_| maker == Maker::Person) {
            out["words"] = json!(by);
        }
        let Some(hold) = self.holds(task, &maker, rows) else {
            return out;
        };
        let (kind, maker_id, name) = maker_said(&maker, rows);
        out["maker"] = json!({"kind": kind, "id": maker_id, "name": name});
        out["since"] = json!(self.rest_since(task));
        out["seen"] = json!(hold.seen);
        out["quiet"] = json!(hold.quiet);
        if hold.quiet {
            out["words"] = json!(format!("{} has not looked since", capital(&name)));
        } else {
            out["who"] = json!("maker");
            out["level"] = json!("");
            out["words"] = json!(format!("waiting for {name}"));
        }
        out
    }

    /// When the task came to the state it is in.
    fn rest_since(&self, task: &Value) -> i64 {
        if let Some(ts) = task["state_ts"].as_i64() {
            return ts;
        }
        let created = task["created_ts"].as_i64().unwrap_or(0);
        self.db(|c| {
            db::one(
                c,
                "SELECT ts FROM events WHERE id = (SELECT MAX(id) FROM events WHERE task_id = ?1 AND kind = 'state')",
                params![task["id"].as_i64().unwrap_or(0)],
            )
        })
        .ok()
        .flatten()
        .and_then(|r| r["ts"].as_i64())
        .unwrap_or(created)
    }

    /// Whether the maker of a task at rest still has it to look at. None when it is the person's: nobody else made
    /// it, or its maker has looked and left it, is turned off, or is gone.
    fn holds(&self, task: &Value, maker: &Maker, rows: &AtOnce) -> Option<Hold> {
        let rest = self.rest_since(task);
        let seen = match maker {
            Maker::Person => return None,
            Maker::Command(driver) => {
                let own = task["driver_ts"].as_i64().unwrap_or(0);
                match driver {
                    Driver::Named(name) => own.max(rows.driver_seen(name)),
                    _ => own,
                }
            }
            // While news of its project still comes to it, or it works. News that waits only for the day's limit on
            // how often it may be started is none (`AtOnce::lead_of`).
            Maker::Coordinator(lead) => {
                let now = rows.lead_of(task, rest).filter(|l| l.id == *lead)?;
                let works = rows.at_work(*lead).is_some_and(|(_, works)| works);
                (now.hears || works).then(|| rows.last_turn_ts(*lead))?
            }
            // While it works, or waits for its items and this one has ended for it.
            Maker::Task(parent) => {
                let (made_it, works) = rows.at_work(*parent)?;
                let waits = || {
                    actions::Flow::of(made_it).waits_for_items()
                        && self.has_ended_in(task, &mut rows.versions.borrow_mut())
                };
                (works || waits()).then(|| rows.last_turn_ts(*parent))?
            }
        };
        let seen = if seen == 0 { rest } else { seen };
        let limit = self.agents().maker_quiet_secs as i64;
        Some(Hold {
            seen,
            // Counted from when there was something to look at, however long the maker had nothing to do before.
            quiet: limit > 0 && now() - seen.max(rest) > limit,
        })
    }

    fn driver_seen(&self, name: &str) -> i64 {
        self.db(|c| {
            db::one(
                c,
                "SELECT seen_ts FROM drivers WHERE name = ?1",
                params![name],
            )
        })
        .ok()
        .flatten()
        .and_then(|r| r["seen_ts"].as_i64())
        .unwrap_or(0)
    }

    // ------------------------------------------------------------------ what every place counts

    /// Everything the page shows of all there is (`GET /api/state`), with whose move each task waits for.
    pub fn state(&self) -> R<Value> {
        let (mut state, rows) = self.state_read()?;
        // Messages agents asked to send to another project, waiting for the person's yes (`messages/crossing.rs`).
        state["crossings"] = json!(self.open_crossings());
        let many = |k: &str| state[k].as_array().map_or(0, Vec::len);
        let besides =
            many("held_messages") + many("crossings") + many("proposals") + many("suggestions");
        let shares = state["shares"].as_array().cloned().unwrap_or_default();
        if let Value::Array(mut tasks) = state["tasks"].take() {
            let (needs, pieces) = self.add_moves(&mut tasks, besides, &shares, &rows);
            state["needs_you"] = needs;
            // The page lists a folder an agent asked for by itself, so it is said there too.
            for share in state["shares"].as_array_mut().into_iter().flatten() {
                share["put_aside"] = json!(is_put_aside(&tasks, share));
            }
            Self::say_attempts(&mut state, tasks, &rows.tried, &pieces);
            self.say_trials(&mut state, &pieces);
        }
        Ok(state)
    }

    /// An answer to the page as it is, with whose move it is when it is a task's own view.
    pub fn with_move(&self, mut answer: Value) -> Value {
        if answer["task"]["id"].is_i64() && answer["sessions"].is_array() {
            answer["task"]["move"] = page_reads::reading(|| {
                self.move_of(&answer["task"], &waits::HoldsAll::default(), None)
            });
            if let Some(task) = answer["task"].as_object_mut() {
                task.remove("acted_on");
            }
            page_reads::reading(|| self.say_attempt(&mut answer["task"], "move"));
        }
        answer
    }

    /// Put on each task whose move it is (`move`), and give what the page counts and lists: `count`, all that waits for
    /// the person; `tasks`, those of it that are tasks; `others`, the tasks that wait for somebody else. `besides` is
    /// what waits for the person and is no task: messages held, messages to another project, tasks proposed, notes
    /// suggested. A folder an agent asked for is counted as its request, and its task not once more; one that is put
    /// aside with its task is not. `rows`: those read with the tasks. With it the pieces of work whose attempts are still
    /// to be chosen from: each attempt that asks counts, and an open choice counts once.
    pub(super) fn add_moves(
        &self,
        tasks: &mut [Value],
        besides: usize,
        shares: &[Value],
        rows: &AtOnce,
    ) -> (Value, Vec<Piece>) {
        let asked: BTreeSet<i64> = shares
            .iter()
            .filter_map(|s| s["task_id"].as_i64())
            .collect();
        let (mut mine, mut others) = (Vec::new(), Vec::new());
        let all = waits::HoldsAll::default();
        for task in tasks.iter_mut() {
            task["move"] = self.move_of(task, &all, Some(rows));
        }
        let pieces = pieces(&rows.tried, |id| {
            let row = tasks.iter().find(|t| t["id"] == json!(id));
            row.map_or_else(Default::default, |t| {
                let word = t["move"]["why"].as_str().unwrap_or("");
                (word.to_string(), waits_words(t).to_string())
            })
        });
        for task in tasks.iter_mut() {
            let id = task["id"].as_i64().unwrap_or(0);
            let mut said = task["move"].take();
            say_choice(&pieces, id, &mut said);
            match said["who"].as_str() {
                Some("you")
                    if said["why"] == "asks"
                        && task["pending"].as_i64() == Some(0)
                        && asked.contains(&id) => {}
                Some("you") => mine.push(id),
                Some("maker") => others.push(id),
                _ => {}
            }
            task["move"] = said;
        }
        let asked_now = shares.iter().filter(|s| !is_put_aside(tasks, s)).count();
        let count = mine.len() + besides + asked_now;
        (
            json!({"count": count, "tasks": mine, "others": others}),
            pieces,
        )
    }

    /// [`Engine::whose_move`] of a task from its row, with the cheap answers first: this is asked of every task there
    /// is each time the page reads the state.
    ///
    /// Whose move it is and where it stands are said of one reading: `rows`, read in one go with this row and all
    /// others ([`Engine::at_once`]), or else one of this task alone, made now. A caller that has read the row by itself,
    /// and found a workflow acting on the task then, hands that in (`acted_on`), and it holds: asked again after the
    /// move has ended, the task would wait for the person in a view that says its workflow is at it. A "no" is not
    /// taken over: what has begun since then (a turn, a place in the line) would be asked beside a row that does not
    /// know of it.
    pub(super) fn move_of(
        &self,
        task: &Value,
        all: &waits::HoldsAll,
        rows: Option<&AtOnce>,
    ) -> Value {
        let id = task["id"].as_i64().unwrap_or(0);
        if TaskState::is_closed(task) {
            return nobody("");
        }
        if task["state"] == TaskState::Working && task["pending"].as_i64() == Some(0) {
            return nobody("working");
        }
        if let Some(rows) = rows.filter(|r| r.steady()) {
            let mut row = task.clone();
            return match self.word_for(&mut row, rows.is_busy(id), all, rows) {
                Ok(word) => self.whose_move(&row, word, &self.choice_waits(&row), rows),
                Err(_) => nobody(""),
            };
        }
        // Asked before the row is read again: what the task comes to after this is not taken for older than it is.
        let rest = self.rest_since(task);
        let read = if task["acted_on"] == true {
            let mut row = task.clone();
            self.at_once(Some(id), |_| Ok(())).and_then(|((), own)| {
                let word = self.word_for(&mut row, true, all, &own)?;
                Ok((row, word, own))
            })
        } else {
            self.standing(id, all)
        };
        match read {
            Ok((mut row, word, own)) => {
                row["state_ts"] = json!(rest);
                // A check that runs is no such move: the choice waits beside it, as the command says too.
                let choice = match task["acted_on"] == true {
                    true => Vec::new(),
                    false => self.choice_waits(&row),
                };
                self.whose_move(&row, word, &choice, &own)
            }
            Err(_) => nobody(""),
        }
    }

    // ------------------------------------------------------------------ who drives it

    /// A request of `workroom task` came: a sign of life of whoever sent it, about `task_id` when it names one.
    pub fn heard_from(&self, driver: &Driver, task_id: Option<i64>) {
        let at = now();
        let was = match driver {
            Driver::Person => return,
            Driver::Named(name) => {
                let was = self.driver_seen(name);
                self.save_may_lose("when a program that drives tasks was last heard of", |c| {
                    db::exec(
                        c,
                        "INSERT INTO drivers (name, seen_ts) VALUES (?1, ?2) \
                         ON CONFLICT (name) DO UPDATE SET seen_ts = ?2",
                        params![name, at],
                    )
                    .map(|_| ())
                });
                was
            }
            Driver::Script => {
                let Some(id) = task_id else { return };
                let was = self.task(id).map_or(0, |t| t.driver_ts);
                let touched = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE tasks SET driver_ts = ?1 WHERE id = ?2 AND driver = 'script'",
                        params![at, id],
                    )
                });
                if !touched.is_ok_and(|n| n > 0) {
                    return;
                }
                was
            }
        };
        let limit = self.agents().maker_quiet_secs as i64;
        if was != 0 && limit > 0 && at - was > limit {
            // Its tasks were the person's meanwhile, and are its own again.
            self.emit(0, 0, "state", json!({"move": task_id.unwrap_or(0)}));
        }
    }

    /// Whoever wrote to the task, or made it, drives it from here on: the next move after its turn is theirs. A task
    /// the person made and still drives keeps nothing: that is how it was made.
    pub fn driven_by(&self, task_id: i64, driver: &Driver) {
        let Ok(task) = self.row("tasks", task_id) else {
            return;
        };
        let as_made = task["driver"] == "" && maker_of(&task) == Maker::Person;
        if *driver == Driver::Person && as_made && task["handed"] == "" {
            return;
        }
        self.keep_driver(task_id, &driver.kept(), "");
    }

    /// `POST /api/tasks/N/hand-over` with `{"why": TEXT}`: whoever drives the task gives it to the person, who has the
    /// next move from now on, however lately its maker was heard of.
    pub fn hand_over(&self, task_id: i64, by: &Driver, why: &str) -> R<Value> {
        self.not_for_a_chat(task_id, "hand over")?;
        let why = why.trim();
        if why.chars().count() > 500 {
            return Err(no(400, "why is at most 500 characters"));
        }
        if !one_line(why) {
            return Err(no(
                400,
                "why is one line, without characters that change how a line reads",
            ));
        }
        let task = self.row("tasks", task_id)?;
        if TaskState::is_closed(&task) {
            return Err(no(409, "this task is closed: nobody has a move to make"));
        }
        let name = match by {
            Driver::Named(name) => name.clone(),
            Driver::Script => "A script".into(),
            Driver::Person => String::new(),
        };
        let handed = json!({"name": name, "why": why, "ts": now()}).to_string();
        if !self.keep_driver(task_id, "person", &handed) {
            let why = "the task was not handed over: that could not be saved just now. Try again";
            return Err(no(500, why));
        }
        self.happened(
            "person",
            "task.hand_over",
            &subject(task_id),
            json!({"by": by.kept(), "why": why}),
        );
        let said = handed_words(&name, why);
        self.tell(task_id, 0, &format!("{}.", said.trim_end_matches('.')));
        // Its number is this event's, so each time it is given over is told once.
        let n = self.emit(
            task_id,
            0,
            "state",
            json!({"state": task["state"], "note": task["note"]}),
        );
        if task["state"] == TaskState::Idle {
            self.notice(Notice {
                key: format!("handed-{n}"),
                kind: "ready",
                task_id,
                room_id: 0,
                title: format!("{} is yours now", task["title"].as_str().unwrap_or("")),
                body: said,
            });
        }
        Ok(json!({"ok": true}))
    }

    // ------------------------------------------------------------------ the bell, and time passing

    /// What came to the bell since the last look of tasks that somebody else drives ([`Engine::notice`] put it aside):
    /// the person is told what is theirs, and not what waits for its maker. One whose check or workflow is still at it
    /// is looked at again.
    fn tell_what_is_theirs(&self, all: &waits::HoldsAll) {
        for (notice, task_id, kind) in self.notices_put_aside() {
            let Ok(task) = self.row("tasks", task_id) else {
                self.put_aside_for_good(notice);
                continue;
            };
            let said = self.move_of(&task, all, None);
            if said["why"] == "working" {
                continue;
            }
            if said["who"] == "you" {
                self.tell_after_all(notice, &kind);
            } else {
                self.put_aside_for_good(notice);
            }
        }
    }

    /// Time passing moves a task too: its maker has looked and left it, or has been quiet for too long. The pages read
    /// the tasks again, and the bell tells the person, once, of a task that has become theirs.
    pub(super) fn moves_tick(&self) {
        self.tell_what_is_theirs(&waits::HoldsAll::default());
        self.keep_same_work();
        let read = self.at_once(None, |c| {
            let driven = db::rows(
                c,
                "SELECT * FROM seen_tasks WHERE state = 'idle' AND driver != 'person' \
                 AND (driver != '' OR parent_id != 0 OR source LIKE 'lead:%') ORDER BY id",
                [],
            )?;
            let sql = "SELECT * FROM seen_tasks WHERE later != '' ORDER BY id";
            Ok((driven, db::rows(c, sql, [])?))
        });
        let Ok(((tasks, put_aside), rows)) = read else {
            return;
        };
        self.tell_of_choices(&rows.tried);
        let mut now_said: HashMap<i64, String> = HashMap::new();
        let all = waits::HoldsAll::default();
        self.look_at_later(&put_aside, &all, &rows);
        for task in &tasks {
            let id = task["id"].as_i64().unwrap_or(0);
            let said = self.move_of(task, &all, Some(&rows));
            let who = said["who"].as_str().unwrap_or("").to_string();
            let was = lock(&self.moves.last).get(&id).cloned();
            if was.as_ref().is_some_and(|w| *w != who) {
                self.emit(0, 0, "state", json!({"move": id}));
            }
            if who == "you" && said["level"] != "stops" {
                self.told_it_is_yours(task, &said);
            }
            now_said.insert(id, who);
        }
        *lock(&self.moves.last) = now_said;
    }

    /// The bell for a task that has become the person's with no turn that ended just now. Once for each time it came to
    /// rest, and not when the bell told of that rest already.
    fn told_it_is_yours(&self, task: &Value, said: &Value) {
        let id = task["id"].as_i64().unwrap_or(0);
        let rest = self.rest_since(task);
        let told = self.db(|c| {
            db::one(
                c,
                "SELECT 1 FROM notices WHERE task_id = ?1 AND ts >= ?2 AND kind IN ('ready', 'failed', 'interrupted')",
                params![id, rest],
            )
        });
        if !matches!(told, Ok(None)) {
            return;
        }
        let title = task["title"].as_str().unwrap_or("An item");
        let (kind, what) = match said["why"].as_str() {
            Some("failed") => ("failed", format!("{title}: the turn failed")),
            Some("interrupted") => (
                "interrupted",
                format!("{title}: the turn was interrupted by a restart"),
            ),
            Some("sent_back") => ("failed", format!("{title} did not go in")),
            Some(ANSWER) => ("ready", format!("{title}: its answer is ready to read")),
            _ => ("ready", format!("{title} is ready for you")),
        };
        let maker = said["maker"]["name"].as_str().unwrap_or("");
        self.write_notice(Notice {
            key: format!("yours-{id}-{rest}"),
            kind,
            task_id: id,
            room_id: 0,
            title: what,
            body: if maker.is_empty() {
                String::new()
            } else {
                format!(
                    "{} has not looked at it, so it is yours now.",
                    capital(maker)
                )
            },
        });
    }
}

/// Whether the task that asked for this folder is put aside until later, and its request with it.
fn is_put_aside(tasks: &[Value], share: &Value) -> bool {
    let of = tasks.iter().find(|t| t["id"] == share["task_id"]);
    of.is_some_and(|t| t["move"]["later"].is_object())
}

/// A maker's kind, its task's number (0 for none), and what it is called in a sentence.
fn maker_said(maker: &Maker, rows: &AtOnce) -> (&'static str, i64, String) {
    match maker {
        Maker::Person => ("person", 0, "you".into()),
        Maker::Command(Driver::Named(name)) => ("command", 0, name.clone()),
        Maker::Command(_) => ("command", 0, "a script".into()),
        Maker::Coordinator(lead) => ("coordinator", *lead, "the project's coordinator".into()),
        Maker::Task(parent) => {
            let title = rows
                .at_work(*parent)
                .map_or("", |(t, _)| t["title"].as_str().unwrap_or(""));
            (
                "task",
                *parent,
                format!("the task that made it, “{}”", clip(title, 60)),
            )
        }
    }
}

/// That the task was given to the person, in words; none when nobody did.
fn handed_by(task: &Value) -> Option<String> {
    let kept: Value = serde_json::from_str(task["handed"].as_str()?).ok()?;
    Some(handed_words(kept["name"].as_str()?, kept["why"].as_str()?))
}

fn handed_words(name: &str, why: &str) -> String {
    let who = if name.is_empty() {
        "Given to you".to_string()
    } else {
        format!("{} gave it to you", capital(name))
    };
    if why.is_empty() {
        who
    } else {
        format!("{who}: {why}")
    }
}

/// A name at the start of a sentence: words of Workroom's own get a capital, a name the driver chose stays as it is.
fn capital(name: &str) -> String {
    for (own, said) in [("a script", "A script"), ("the ", "The ")] {
        if let Some(rest) = name.strip_prefix(own) {
            return format!("{said}{rest}");
        }
    }
    name.to_string()
}

#[cfg(test)]
pub(super) mod tests;
