//! Who made a task or drives it now, and whether it changed anything: what a task's own row and its commits say, with
//! nothing asked of its turns, its workflow or its check. Whose move a task waits for is made of this and of where it
//! stands, in `whose_move.rs`; that file says what a maker is.
//!
//! Area: Base.

use super::*;

/// The word for a task at rest that changed no file: its answer waits to be read.
pub(super) const ANSWER: &str = "answer";

/// The longest name a driver of `workroom task` may say, in characters.
const MAX_NAME: usize = 60;

/// Who uses `workroom task`, as each of its requests says (the header `Workroom-Driver`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Driver {
    /// Someone at a terminal, or the page.
    Person,
    /// No terminal, and no name given.
    Script,
    Named(String),
}

impl Driver {
    /// What a request says: `person`, `script`, or `name:NAME`. One that says nothing is the page's.
    pub fn read(said: &str) -> Result<Driver, String> {
        match said {
            "" | "person" => Ok(Driver::Person),
            "script" => Ok(Driver::Script),
            other => match other.strip_prefix("name:") {
                Some(name) => named(name),
                None => Err("Workroom-Driver is person, script or name:NAME".into()),
            },
        }
    }

    /// The same words back: what a request says, and what `tasks.driver` keeps.
    pub fn kept(&self) -> String {
        match self {
            Driver::Person => "person".into(),
            Driver::Script => "script".into(),
            Driver::Named(n) => format!("name:{n}"),
        }
    }
}

/// Who sent the request that this thread answers, as far as others may be told: no name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sender {
    Person,
    Program,
    /// No request is answered here, or it does not say so that it can be read.
    Unknown,
}

thread_local! {
    static SENDER: Cell<Sender> = const { Cell::new(Sender::Unknown) };
}

impl Sender {
    /// By what a request says of its driver ([`Driver::read`]).
    pub fn of(said: &str) -> Sender {
        match Driver::read(said) {
            Ok(Driver::Person) => Sender::Person,
            Ok(Driver::Script | Driver::Named(_)) => Sender::Program,
            Err(_) => Sender::Unknown,
        }
    }

    /// Who it is on this thread now.
    pub(super) fn now() -> Sender {
        SENDER.get()
    }

    /// Run `f` as what this sender asked for. Who it was before is put back, also when `f` panics.
    pub fn asks<T>(self, f: impl FnOnce() -> T) -> T {
        struct Back(Sender);
        impl Drop for Back {
            fn drop(&mut self) {
                SENDER.set(self.0);
            }
        }
        let _back = Back(SENDER.replace(self));
        f()
    }
}

/// What Workroom calls the person and its own kinds of maker (`maker_said` in `whose_move.rs`), without an article
/// before it: a driver of such a name would be read as one of them.
const OWN_WORDS: &[&str] = &[
    "you",
    "person",
    "script",
    "coordinator",
    "project's coordinator",
    "workroom",
];
/// How it names the task that made another, before that one's title.
const MADE_IT: &str = "task that made it";

/// Whether a name reads as one of Workroom's own words for who has the move, however it is written: in capitals, with
/// an article, with more than one space, with a printer's apostrophe.
fn is_own_word(name: &str) -> bool {
    let name = name.to_lowercase().replace('\u{2019}', "'");
    let mut words: Vec<&str> = name.split_whitespace().collect();
    if words.len() > 1 && ["a", "an", "the"].contains(&words[0]) {
        words.remove(0);
    }
    let plain = words.join(" ");
    OWN_WORDS.contains(&plain.as_str()) || plain.starts_with(MADE_IT)
}

/// A driver by its name: one short line of characters that can be seen, that is none of Workroom's own words.
pub fn named(name: &str) -> Result<Driver, String> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_NAME
        || !one_line(name)
        || name.chars().any(unseen)
    {
        return Err(format!(
            "a driver's name is one line of 1 to {MAX_NAME} characters, without any that cannot be seen or that change how a line reads"
        ));
    }
    if is_own_word(name) {
        return Err(format!(
            "a driver cannot be called {name:?}: that is Workroom's own word for somebody else"
        ));
    }
    Ok(Driver::Named(name.to_string()))
}

/// Whether a character is there without being seen: all of Unicode's format kind (Cf; its control kind is
/// [`one_line`]'s to refuse), and those of other kinds that are drawn as nothing. A name with one would look blank, or
/// the same as another. Not asked of a text: some scripts and small pictures are written with them.
fn unseen(c: char) -> bool {
    matches!(c,
        '\u{ad}' // soft hyphen
        | '\u{34f}' // joins two letters
        | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{6dd}' | '\u{70f}' | '\u{890}'..='\u{891}' | '\u{8e2}'
        | '\u{115f}'..='\u{1160}' | '\u{3164}' | '\u{ffa0}' // Hangul fillers
        | '\u{17b4}'..='\u{17b5}'
        | '\u{180b}'..='\u{180f}' // Mongolian variation selectors
        | '\u{200b}'..='\u{200f}' // no width, joiner and non-joiner, direction
        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{2800}' // a Braille cell without a dot
        | '\u{fe00}'..='\u{fe0f}' // variation selectors
        | '\u{feff}' | '\u{fff0}'..='\u{fffb}'
        | '\u{110bd}' | '\u{110cd}' | '\u{13430}'..='\u{1343f}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}'
        | '\u{e0000}'..='\u{e0fff}') // tag characters, and more variation selectors
}

/// Whether a text reads as the one line it is written as: nothing in it ends a line, turns the direction letters are
/// shown in, or is there without being seen.
pub(super) fn one_line(text: &str) -> bool {
    !text.chars().any(|c| {
        c.is_control()
            || matches!(c,
                '\u{2028}' | '\u{2029}' // line and paragraph separators
                | '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' // direction
                | '\u{200b}' | '\u{2060}' | '\u{feff}') // no width at all
    })
}

/// Who made a task, or drives it now.
#[derive(PartialEq, Debug)]
pub(super) enum Maker {
    Person,
    Task(i64),
    Coordinator(i64),
    Command(Driver),
}

pub(super) fn maker_of(task: &Value) -> Maker {
    match task["driver"].as_str().unwrap_or("") {
        "person" => return Maker::Person,
        "script" => return Maker::Command(Driver::Script),
        d => {
            if let Some(name) = d.strip_prefix("name:") {
                return Maker::Command(Driver::Named(name.to_string()));
            }
        }
    }
    let lead = task["source"]
        .as_str()
        .and_then(|s| s.strip_prefix("lead:"))
        .and_then(|n| n.parse().ok());
    match (lead, task["parent_id"].as_i64().unwrap_or(0)) {
        (Some(lead), _) => Maker::Coordinator(lead),
        (None, 0) => Maker::Person,
        (None, parent) => Maker::Task(parent),
    }
}

impl Engine {
    /// The word for a task whose last turn ended well and left nothing to answer: `answer` when it changed no file, so
    /// there is nothing to finish, else `ready`.
    pub(super) fn word_at_rest(&self, task: &Value) -> &'static str {
        let id = task["id"].as_i64().unwrap_or(0);
        self.word_of_files(task, || {
            self.has_row(id, "sessions", "work_pending != ''")
                .unwrap_or(true)
        })
    }

    /// The same, where `unfetched` says whether work of its agent's is still outside its branch.
    pub(super) fn word_of_files(
        &self,
        task: &Value,
        unfetched: impl FnOnce() -> bool,
    ) -> &'static str {
        if self.branch_is_as_its_base(task) && !unfetched() {
            ANSWER
        } else {
            "ready"
        }
    }

    /// Whether the task's branch holds the same files as the commit it left the base at. Not known counts as changed:
    /// work is never said to be nothing on a guess.
    ///
    /// Git is asked once for two commits, which never change, and what it said is kept (the table `same_work`), also
    /// over a restart: this is asked of every task at rest each time the page reads the state.
    fn branch_is_as_its_base(&self, task: &Value) -> bool {
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let (base, head) = (text("base_sha"), text("head_sha"));
        if base.is_empty() || head.is_empty() {
            return false;
        }
        if base == head {
            return true;
        }
        let key = (base, head);
        let known = lock(&self.moves.same).get(&key).copied();
        known.unwrap_or_else(|| {
            let Some(dir) = self.git_dir_of(task) else {
                return false;
            };
            #[cfg(test)]
            self.moves.git_asked.fetch_add(1, Ordering::SeqCst);
            let said = worktree::same_files_known(&dir, &key.0, &key.1);
            // Its own files may be as they were where its work is in another project: its commit names that work.
            let said = said.map(|same| same && part_lines::named_at(&dir, &key.1).is_empty());
            // One that could not be read is asked again after a restart, not at every reading.
            if let Some(same) = said {
                lock(&self.moves.same_to_keep).push((key.clone(), same));
            }
            let same = said.unwrap_or(false);
            lock(&self.moves.same).insert(key, same);
            same
        })
    }

    /// Write down what git said since the last look of the clock. Not where it is asked: the page's reading comes there,
    /// and waits for nobody who writes.
    pub(super) fn keep_same_work(&self) {
        let said = std::mem::take(&mut *lock(&self.moves.same_to_keep));
        if said.is_empty() {
            return;
        }
        let kept = self.db(|c| {
            for ((base, head), same) in &said {
                db::exec(
                    c,
                    "INSERT OR REPLACE INTO same_work (base, head, same) VALUES (?1, ?2, ?3)",
                    params![base, head, same],
                )?;
            }
            Ok(())
        });
        if kept.is_err() {
            lock(&self.moves.same_to_keep).extend(said);
        }
    }

    /// What git said before this start of the commits the tasks are at. What it said of others is let go.
    pub(super) fn load_same_work(&self) {
        let rows = self.db(|c| {
            db::exec(
                c,
                "DELETE FROM same_work WHERE head NOT IN (SELECT head_sha FROM seen_tasks)",
                [],
            )?;
            db::rows(c, "SELECT base, head, same FROM same_work", [])
        });
        let mut same = lock(&self.moves.same);
        for r in rows.unwrap_or_default() {
            if let (Some(base), Some(head)) = (r["base"].as_str(), r["head"].as_str()) {
                same.insert((base.into(), head.into()), r["same"] == 1);
            }
        }
    }

    /// A folder where the task's commits can be read: its worktree, else its project.
    fn git_dir_of(&self, task: &Value) -> Option<PathBuf> {
        let wt = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if wt.is_dir() && worktree::is_worktree(&wt) {
            return Some(wt);
        }
        let project = self
            .row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()?;
        let repo = PathBuf::from(project.folder());
        repo.is_dir().then_some(repo)
    }

    /// Whether a row of `table` that is the task's fits `what`.
    pub(super) fn has_row(&self, task_id: i64, table: &str, what: &str) -> R<bool> {
        let row = self.db(|c| {
            db::one(
                c,
                &format!("SELECT 1 FROM {table} WHERE task_id = ?1 AND {what} LIMIT 1"),
                params![task_id],
            )
        })?;
        Ok(row.is_some())
    }

    /// A message from the task that made this one, or from its project's coordinator, is that one's next move: a task
    /// the person had taken up is its maker's again.
    pub(super) fn maker_wrote(&self, from: i64, task_id: i64) {
        let Ok(mut task) = self.row("tasks", task_id) else {
            return;
        };
        if task["driver"] != "person" {
            return;
        }
        task["driver"] = json!("");
        if [Maker::Coordinator(from), Maker::Task(from)].contains(&maker_of(&task)) {
            self.keep_driver(task_id, "", "");
        }
    }

    /// Whether it is saved. One try: a later one could put an older driver over a newer.
    pub(super) fn keep_driver(&self, task_id: i64, driver: &str, handed: &str) -> bool {
        let at = if driver.is_empty() || driver == "person" {
            0
        } else {
            now()
        };
        let saved = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET driver = ?1, driver_ts = ?2, handed = ?3 WHERE id = ?4",
                params![driver, at, handed, task_id],
            )
        });
        let what = format!("who drives task {task_id}");
        saved.map_err(|e| self.unsaved.lost(&what, &e.text)).is_ok()
    }

    /// What went on after a turn is over (its check, its workflow): the pages read whose move it is again. Said of no
    /// task, so it is no news on the task itself.
    pub(super) fn at_rest_now(&self, task_id: i64) {
        self.stirred.stir(task_id);
        if self
            .row("tasks", task_id)
            .is_ok_and(|t| t["state"] == TaskState::Idle)
        {
            self.emit(0, 0, "state", json!({"move": task_id}));
        }
    }
}
