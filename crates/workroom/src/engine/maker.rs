//! Who made a task or drives it now, and whether it changed anything: what a task's own row and its commits say, with
//! nothing asked of its turns, its workflow or its check. Whose move a task waits for is made of this and of where it
//! stands, in `whose_move.rs`; that file says what a maker is.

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

/// A driver by its name: one short line.
pub fn named(name: &str) -> Result<Driver, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(format!(
            "a driver's name is one line of 1 to {MAX_NAME} characters"
        ));
    }
    Ok(Driver::Named(name.to_string()))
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
        if self.changed_nothing(task) {
            ANSWER
        } else {
            "ready"
        }
    }

    /// Whether the task's branch holds the same files as the commit it left the base at, and nothing of its agent's
    /// is still outside. Not known counts as changed: work is never said to be nothing on a guess.
    fn changed_nothing(&self, task: &Value) -> bool {
        let text = |k: &str| task[k].as_str().unwrap_or("").to_string();
        let (base, head) = (text("base_sha"), text("head_sha"));
        if base.is_empty() || head.is_empty() {
            return false;
        }
        let same = base == head || {
            let key = (base, head);
            let known = lock(&self.moves.same).get(&key).copied();
            known.unwrap_or_else(|| {
                let Some(dir) = self.git_dir_of(task) else {
                    return false;
                };
                let same = worktree::same_files(&dir, &key.0, &key.1);
                lock(&self.moves.same).insert(key, same);
                same
            })
        };
        let id = task["id"].as_i64().unwrap_or(0);
        same && !self
            .has_row(id, "sessions", "work_pending != ''")
            .unwrap_or(true)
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

    pub(super) fn keep_driver(&self, task_id: i64, driver: &str, handed: &str) {
        let at = if driver.is_empty() || driver == "person" {
            0
        } else {
            now()
        };
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET driver = ?1, driver_ts = ?2, handed = ?3 WHERE id = ?4",
                params![driver, at, handed, task_id],
            )
        });
    }

    /// What went on after a turn is over (its check, its workflow): the pages read whose move it is again. Said of no
    /// task, so it is no news on the task itself.
    pub(super) fn at_rest_now(&self, task_id: i64) {
        if self
            .row("tasks", task_id)
            .is_ok_and(|t| t["state"] == TaskState::Idle)
        {
            self.emit(0, 0, "state", json!({"move": task_id}));
        }
    }
}
