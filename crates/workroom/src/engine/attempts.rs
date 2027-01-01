//! Attempts: tasks that several agents were given at once, as one piece of work, of which one is kept.
//!
//! The piece of work is a row of `tries`; `attempts` says which tasks are its attempts. An attempt is a task like any
//! other (its own number, work copy, turns, check and cost), so all that runs tasks runs it too. What it may *not* do
//! until it is the one that was kept stands here, asked in one line at each place where a task is finished, sent on,
//! written to or moved. Making a try, choosing and discarding are in `tries.rs`.
//!
//! **Which tasks a list shows** is said here once, by [`UNDER_A_TRY`]: every list of tasks a person is shown reads it from
//! here ([`tried_rows`], [`counts_as_work`]), and none works it out again. The one row that stands for the attempts, and
//! its words, are made in `attempts_row.rs`. A test holds every file that reads tasks to it (`attempts_row_tests.rs`).
//!
//! **A trial** of a suggestion for an agent (`trials.rs`) is a piece of work too, of two attempts, whose second is the one
//! the suggestion counts for. None of them is ever kept, so for both holds always, also after the trial, what holds for an
//! attempt whose choice is open. What tells a trial from other work is here: [`AttemptOf::trial`], [`Engine::trial_of`]
//! and the names of the two ([`names_in_trial`]).
//!
//! Attempts work apart: none is told of the others, by Workroom's tools or its words, and while the choice is open
//! nobody's git shows an attempt's branch but its own ([`Engine::branches_apart`], `git_view.rs`). What is left is the
//! project's one object folder, which every sandbox reads: no branch or name leads to another attempt's commits, but an
//! agent that lists all objects there could find them. And a project's own folder that the person shares with an agent
//! (`shares.rs`) has its git in it, with every branch. An agent that runs with the sandbox off is not kept from the other
//! attempts at all: it can read whatever the person can.
//!
//! Area: Base.

use super::*;

/// The one rule for which tasks have a row of their own in a list: all but the ones this gives (SQL, task numbers). Those
/// are the attempts of a piece of work that were not kept, or not yet: they stand under it, and it has the one row.
/// The attempt that was kept is a task like any other again.
pub(super) const UNDER_A_TRY: &str =
    "SELECT a.task_id FROM attempts a JOIN tries t ON t.id = a.try_id \
     WHERE t.state != 'kept' OR t.kept_task != a.task_id";

/// The attempt that stands for its piece of work where open work is only counted: the first that was not discarded.
const STANDS_FOR_A_TRY: &str =
    "SELECT a.task_id FROM attempts a JOIN tries t ON t.id = a.try_id WHERE t.state = 'open' \
     AND a.place = (SELECT MIN(b.place) FROM attempts b JOIN tasks k ON k.id = b.task_id \
       WHERE b.try_id = t.id AND k.state != 'discarded')";

/// What of the tasks counts as a piece of work (SQL, for a query with the task's number in the column `id`): each with a
/// row of its own, and one for all attempts at the same work.
pub(super) fn counts_as_work(id: &str) -> String {
    format!("({id} NOT IN ({UNDER_A_TRY}) OR {id} IN ({STANDS_FOR_A_TRY}))")
}

/// Every attempt that has no row of its own ([`UNDER_A_TRY`]), by its piece of work and its number there (`place`), with
/// how the choice stands (`try_state`, `kept_task`, `kept_place`). `only`: those of that task's piece of work, 0 for all.
pub(super) fn tried_rows(c: &Connection, only: i64) -> Result<Vec<Value>, String> {
    db::rows(
        c,
        &format!(
            "SELECT a.task_id, a.try_id, a.place, t.title, t.state AS try_state, t.kept_task, t.hidden, k.state AS task_state, k.note, \
               k.archived_ts, k.archived_working, k.project_id, (SELECT r.kind FROM trials r WHERE r.try_id = t.id) AS trial_kind, \
               (SELECT r.action FROM trials r WHERE r.try_id = t.id) AS trial_action, \
               (SELECT e.ts FROM events e WHERE e.task_id = k.id AND e.kind = 'state' ORDER BY e.id DESC LIMIT 1) AS state_ts, \
               (SELECT MAX(u.id) FROM turns u JOIN sessions s ON s.id = u.session_id WHERE s.task_id = k.id) AS last_turn, \
               (SELECT COUNT(*) FROM attempts b WHERE b.try_id = t.id) AS count, \
               (SELECT b.place FROM attempts b WHERE b.task_id = t.kept_task) AS kept_place \
             FROM attempts a JOIN tries t ON t.id = a.try_id JOIN tasks k ON k.id = a.task_id \
             WHERE a.task_id IN ({UNDER_A_TRY}) \
               AND (?1 = 0 OR a.try_id = (SELECT o.try_id FROM attempts o WHERE o.task_id = ?1)) \
             ORDER BY a.try_id, a.place"
        ),
        params![only],
    )
}

/// Where the page shows a piece of work with its attempts beside each other (`lib/route.ts` there).
pub(super) fn page_of(project_id: i64, try_id: i64) -> String {
    format!("attempts/{project_id}/{try_id}")
}

/// An attempt whose choice is open, of those of [`tried_rows`], by the name of the piece of work and its number there: for
/// where one line has to say which it is. None for any other task.
pub(super) fn name_in(tried: &[Value], task_id: i64) -> Option<String> {
    let a = tried
        .iter()
        .find(|a| a["task_id"].as_i64() == Some(task_id) && a["try_state"] == "open")?;
    let title = a["title"].as_str().unwrap_or("");
    if let Some(name) = name_in_trial(a) {
        return Some(format!("{title} ({})", lower_first(name)));
    }
    Some(format!(
        "{title} (attempt {} of {})",
        a["place"], a["count"]
    ))
}

/// What the two attempts of a trial are called, in their order: first the agent as it is, then with the suggestion.
pub(super) fn names_in_trial(kind: &str, action: &str) -> [&'static str; 2] {
    match (action, kind) {
        ("change", _) => ["Without the change", "With the change"],
        ("remove", "skill") => ["With the skill", "Without it"],
        ("remove", _) => ["With the note", "Without it"],
        (_, "skill") => ["Without the skill", "With the skill"],
        _ => ["Without the note", "With the note"],
    }
}

/// The name of an attempt of [`tried_rows`] in the trial it is of; none for one of any other work.
pub(super) fn name_in_trial(a: &Value) -> Option<&'static str> {
    let names = names_in_trial(a["trial_kind"].as_str()?, a["trial_action"].as_str()?);
    Some(names[usize::from(a["place"] != json!(1))])
}

/// Such a name in the middle of a sentence.
pub(super) fn lower_first(name: &str) -> String {
    let mut all = name.chars();
    let first = all.next().map(|c| c.to_ascii_lowercase());
    first.into_iter().chain(all).collect()
}

/// Whether the task's row says that its start failed and nothing goes on by itself (`Engine::start_failed`,
/// `Engine::starts_from`).
pub(super) fn could_not_start(state: &Value, note: &Value) -> bool {
    let note = note.as_str().unwrap_or("");
    *state == TaskState::New
        && (note.starts_with("the start failed: ") || note.starts_with(NOT_STARTED))
}

/// How [`Engine::starts_from`] begins its refusal.
pub(super) const NOT_STARTED: &str = "Not started: ";

/// Tools of Workroom's that change what others read or do: an attempt gets none of them before it is kept. (The message
/// tools and `bring_in_newest` are not given to it either: `messaging_for`, `newest_for`.)
const NOT_YET: [&str; 7] = [
    "memory_write",
    "memory_delete",
    "project_file_save",
    "propose_task",
    "suggest_note",
    "suggest_skill",
    "pull_request_text",
];

/// What stands in place of "send a follow-up" on an attempt whose choice is open ([`Engine::once_kept`]).
const ONCE_KEPT: &str = "once you have kept this attempt, write to it";
const ONCE_KEPT_FIRST: &str = "Once you have kept this attempt, write to it";
/// And on one of a trial.
const ANOTHER_TRIAL: &str = "start another trial from the suggestion's card";
const ANOTHER_TRIAL_FIRST: &str = "Start another trial from the suggestion's card";

/// One start notes the commit of a piece of work, and the others wait for it.
static NOTING: Mutex<()> = Mutex::new(());

/// The piece of work a task is an attempt of.
pub(super) struct AttemptOf {
    pub try_id: i64,
    /// `open`, `kept` or `none`.
    pub state: String,
    pub kept_task: i64,
    /// How many attempts it has.
    pub count: i64,
    /// It only tries a suggestion for an agent.
    pub trial: bool,
}

/// The trial a task was made for, as its row of `trials` says it, with the task's part in it.
pub(super) struct TrialOf {
    /// `note` or `skill`; and `add`, `change` or `remove`.
    pub kind: String,
    pub action: String,
    /// The name of the note or skill, and the words that are tried.
    pub note: String,
    pub text: String,
    /// It is the attempt that the suggestion counts for.
    pub with: bool,
}

/// What a trial's attempt says in place of a way to go on: it has none, also after the trial.
const IN_A_TRIAL: &str = "this task was made to try a suggestion, and nothing of a trial is kept. Make a new task for it";

impl Engine {
    /// The trial a task was made for; None for any other task.
    pub(super) fn trial_of(&self, task_id: i64) -> R<Option<TrialOf>> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT r.*, a.place FROM attempts a JOIN trials r ON r.try_id = a.try_id WHERE a.task_id = ?1",
                params![task_id],
            )
        })?;
        Ok(row.map(|r| {
            let word = |key: &str| r[key].as_str().unwrap_or("").to_string();
            TrialOf {
                kind: word("kind"),
                action: word("action"),
                note: word("note"),
                text: word("text"),
                with: r["place"] != json!(1),
            }
        }))
    }

    /// The piece of work the task is an attempt of; None for any other task.
    pub(super) fn attempt_of(&self, task_id: i64) -> R<Option<AttemptOf>> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT t.*, (SELECT COUNT(*) FROM attempts b WHERE b.try_id = t.id) AS count, \
                   EXISTS (SELECT 1 FROM trials r WHERE r.try_id = t.id) AS trial \
                 FROM attempts a JOIN tries t ON t.id = a.try_id WHERE a.task_id = ?1",
                params![task_id],
            )
        })?;
        Ok(row.map(|r| AttemptOf {
            try_id: r["id"].as_i64().unwrap_or(0),
            state: r["state"].as_str().unwrap_or("").to_string(),
            kept_task: r["kept_task"].as_i64().unwrap_or(0),
            count: r["count"].as_i64().unwrap_or(0),
            trial: r["trial"] == json!(1),
        }))
    }

    /// Refuse what only a task of its own may do, for an attempt that was not kept, or not yet. `what`: what was asked
    /// for, to follow "Not".
    pub(super) fn not_an_attempt(&self, task_id: i64, what: &str) -> R<()> {
        let why = match self.attempt_of(task_id)? {
            Some(of) if of.trial => IN_A_TRIAL.into(),
            Some(of) if of.state == "open" => format!(
                "this task is one of {} attempts at the same work. Choose the one to keep first",
                of.count
            ),
            Some(of) if of.state == "kept" && of.kept_task != task_id => format!(
                "another attempt at the same work was kept, task {}. Go on there, or make a new task",
                of.kept_task
            ),
            Some(of) if of.state != "kept" => {
                "no attempt at this work was kept. Make a new task for it".into()
            }
            _ => return Ok(()),
        };
        Err(no(409, format!("Not {what}: {why}.")))
    }

    /// No turn starts in an attempt once the choice is made and it is another one, or none.
    pub(super) fn not_given_up(&self, task_id: i64) -> R<()> {
        match self.attempt_of(task_id)? {
            Some(of) if of.state != "open" => self.not_an_attempt(task_id, "started"),
            _ => Ok(()),
        }
    }

    /// Whether the task is an attempt that was not kept, or not yet. Where that cannot be read, it counts as one: what is
    /// asked for then is refused rather than let through.
    pub(super) fn is_unkept_attempt(&self, task_id: i64) -> bool {
        self.not_an_attempt(task_id, "").is_err()
    }

    /// Workroom's own words on how a task goes on, as they are true for this one: where they ask the person to write to it,
    /// an attempt whose choice is open says that this comes after the choice, as it takes no message before. Asked where
    /// such words are kept (a line of the conversation, how a turn ended, a notice), so that whoever writes them need not
    /// know of attempts. One of a trial takes none after it either: what goes on there is another trial.
    pub(super) fn once_kept(&self, task_id: i64, words: &str) -> String {
        const ASKS: [&str; 4] = [
            "Send a follow-up",
            "Send a message",
            "send a follow-up",
            "send a message",
        ];
        if !ASKS.iter().any(|asks| words.contains(asks)) {
            return words.to_string();
        }
        let [first, inside] = match self.attempt_of(task_id) {
            Ok(Some(of)) if of.trial => [ANOTHER_TRIAL_FIRST, ANOTHER_TRIAL],
            Ok(Some(of)) if of.state == "open" => [ONCE_KEPT_FIRST, ONCE_KEPT],
            _ => return words.to_string(),
        };
        ASKS.iter().fold(words.to_string(), |said, asks| {
            said.replace(asks, if asks.starts_with('S') { first } else { inside })
        })
    }

    /// What a task is called where one line says which it is, `title` for any other than an attempt still to be chosen from.
    pub(super) fn title_with_attempt(&self, task_id: i64, title: &str) -> String {
        // Its number is of the mixed order where who does it is hidden: nothing of that is asked here.
        let tried = self.db(|c| tried_rows(c, task_id)).unwrap_or_default();
        name_in(&tried, task_id).unwrap_or_else(|| title.to_string())
    }

    /// The attempts of work whose choice is still to be made, and those of every trial, also of one that is over: agents of
    /// other tasks see none of them, nor they each other. What a trial's attempt was told may be nobody's yes.
    pub(super) fn open_attempts(&self) -> R<HashSet<i64>> {
        self.task_numbers(
            "SELECT a.task_id FROM attempts a JOIN tries t ON t.id = a.try_id \
             WHERE t.state = 'open' OR EXISTS (SELECT 1 FROM trials r WHERE r.try_id = t.id)",
            [],
        )
    }

    /// The tasks an agent's reading tools do not show it, for the agent of `task_id`: [`Engine::open_attempts`]; and in a
    /// trial also the task that is done again, which has the work done, and the one the suggestion came from, whose
    /// conversation has its words.
    pub(super) fn apart_from(&self, task_id: i64) -> R<HashSet<i64>> {
        let mut apart = self.open_attempts()?;
        apart.extend(self.task_numbers(
            "SELECT r.from_task AS task_id FROM attempts a JOIN trials r ON r.try_id = a.try_id WHERE a.task_id = ?1 \
             UNION SELECT s.from_task FROM attempts a JOIN trials r ON r.try_id = a.try_id \
               JOIN suggestions s ON s.id = r.suggestion WHERE a.task_id = ?1",
            params![task_id],
        )?);
        Ok(apart)
    }

    fn task_numbers(&self, sql: &str, with: impl rusqlite::Params) -> R<HashSet<i64>> {
        let rows = self.db(|c| db::rows(c, sql, with))?;
        Ok(rows.iter().filter_map(|r| r["task_id"].as_i64()).collect())
    }

    /// The branches a view of a repository leaves out (`worktree::view`): those of all open attempts but `own`, the branch
    /// the view is for, and those a check in the project's CI pushes for them. Of every project, since two can be of one
    /// repository. Where they cannot be read there is no view: it would show too much.
    ///
    /// An attempt's branch is made a moment before its row names it, so one with none yet counts by the name it will get.
    /// Where another Workroom has that name in the repository already, a number follows it, and a view made in that moment
    /// shows the numbered name: at the commit all attempts start from, with none of the attempt's work.
    ///
    /// Only while the choice is open. After it an attempt that was not kept shows as any discarded task does, whose
    /// branch stays in the project: there is nothing left to compare fairly, and its page says where the branch is. Those of
    /// a trial stay left out, as they do from every other place an agent looks ([`Engine::open_attempts`]).
    pub(super) fn branches_apart(&self, own: &str) -> Result<Vec<String>, String> {
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT k.id, k.title, k.branch FROM attempts a JOIN tries t ON t.id = a.try_id JOIN tasks k ON k.id = a.task_id \
                     WHERE (t.state = 'open' OR EXISTS (SELECT 1 FROM trials r WHERE r.try_id = t.id)) AND k.branch != ?1",
                    params![own],
                )
            })
            .map_err(|e| {
                format!(
                    "which branches are attempts still to be chosen from could not be read: {}",
                    e.text
                )
            })?;
        Ok(rows
            .iter()
            .flat_map(|r| {
                let in_ci = format!("{}t{}", check_ci::CI_BRANCH, r["id"]);
                let named = r["branch"].as_str().filter(|b| !b.is_empty());
                let branch = named.map_or_else(
                    || {
                        branch_name(
                            r["id"].as_i64().unwrap_or(0),
                            r["title"].as_str().unwrap_or(""),
                        )
                    },
                    str::to_string,
                );
                [branch, in_ci]
            })
            .collect())
    }

    /// The tools of `tools` that the agent of this task is given.
    pub(super) fn tools_for_attempt(&self, task_id: i64, mut tools: Vec<Value>) -> Vec<Value> {
        if self.is_unkept_attempt(task_id) {
            tools.retain(|t| !NOT_YET.contains(&t["name"].as_str().unwrap_or("")));
        }
        tools
    }

    /// What the server's instructions, which name every tool, say to an agent that is not given all of them.
    pub(super) fn not_given_words(&self, task_id: i64) -> String {
        if !self.is_unkept_attempt(task_id) {
            return String::new();
        }
        format!(
            " In this task you have none of these tools, whatever is said of them above: {}. Say in your answer what you \
             would have written with them.",
            NOT_YET.join(", ")
        )
    }

    /// Refuse a tool call that has to do with attempts: one an attempt is not given, and one by which an agent would give a
    /// task to several agents, which only a person does. Its agent is not told that there are other attempts.
    pub(super) fn call_for_attempts(&self, task_id: i64, tool: &str, args: &Value) -> R<()> {
        if !args["attempts"].is_null() {
            return Err(only_a_person());
        }
        if NOT_YET.contains(&tool) && self.is_unkept_attempt(task_id) {
            return Err(no(404, format!("there is no tool {tool:?} here")));
        }
        Ok(())
    }

    /// The commit a task's work copy is made from, with the note on how the project was brought up to date for it: what
    /// `newest` gives. All attempts at the same work start from one commit: the first that starts notes it, and every later
    /// one starts from there, also when the project has moved on. Where that commit is gone, none starts from another.
    pub(super) fn starts_from(
        &self,
        task_id: i64,
        repo: &Path,
        newest: impl FnOnce() -> R<(Option<Value>, String)>,
    ) -> R<(Option<Value>, String)> {
        let Some(of) = self.attempt_of(task_id)? else {
            return newest();
        };
        let _one = lock(&NOTING);
        let noted = self.row("tries", of.try_id)?["base_sha"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if noted.is_empty() {
            let (first, commit) = newest()?;
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE tries SET base_sha = ?1 WHERE id = ?2",
                    params![commit, of.try_id],
                )
            })?;
            return Ok((first, commit));
        }
        if worktree::rev_parse(repo, &noted).is_err() {
            let why = format!(
                "{NOT_STARTED}all attempts at this work start from the same version of the project ({}), and the project \
                 does not have it any more. Discard this attempt, or make a new task.",
                &noted[..noted.len().min(10)]
            );
            self.emit(task_id, 0, "note", json!({"text": why, "error": true}));
            self.set_task(task_id, TaskState::New, &why);
            return Err(no(409, why));
        }
        Ok((Some(Value::Null), noted))
    }
}

/// What anyone else than a person is told who asks for attempts.
pub(super) fn only_a_person() -> Refusal {
    no(
        409,
        "only a person gives one task to several agents, each time: it costs several times as much. Leave attempts out",
    )
}
