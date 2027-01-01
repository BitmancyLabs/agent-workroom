//! Area: Project setup.
//!
//! A task the person began from an earlier message of another: the files and the conversation of that task as they were
//! before the message, and from there another way. The task it came from stays as it is; nothing in it is taken back.
//!
//! This file knows which message that is, and what may be begun from it ([`Engine::message_to_begin_from`]), and keeps it
//! with the new task (the table `begun_from`). The new task is a task like any other: it is made by `new_task.rs`, begins
//! its workflow at the first step, and is given nothing the person did not give it in the form: no permission, folder or
//! tool of the other task goes along. What its agent is told of the conversation is in `from_message.rs`.
//!
//! **Where it begins.** At the commit the turn began on that the message went into. A message that went into a turn that
//! ran already has no commit of its own, so the new task begins before that turn. The change of the new task is counted
//! from where the first task's was (`worktree::counted_from`), so it holds what that one had made by then, and each of the
//! two can be finished without the other.
//!
//! **What both began with goes in once.** Finish puts a task's work on the base as one new commit, in which git finds
//! nothing of the commits the other task has too: it would take the common beginning for a change on both sides. So once
//! one of them is in, the change of the others is counted from where they parted ([`Engine::beginning_went_in`]), and the
//! base is merged into them as one that let go of that commit (`crates/worktree/src/aside.rs`).
//!
//! **Only while it is in.** The finished work may leave the project again: a plain folder's keep is undone, or the base is
//! set back to what is online. What both began with is each one's own again then, or it would be missing without a word. So
//! the table `common_work` keeps where the change was counted from before, and which commit brought the work in, and
//! whoever counts a task's change asks [`Engine::counted`]. Nothing online stands on the commit where two tasks parted: it
//! is one of a turn, which the person never read ([`Engine::counted_in_project`]).

use super::*;

/// The turn a message went into, and what of it says where a new task would begin.
pub(super) struct FromMessage {
    pub task: rows::Task,
    /// The message, by its event in the conversation, and what the event holds.
    pub message: i64,
    pub data: Value,
    /// Which of the person's messages it is, from 1.
    pub nth: usize,
    /// It went into a turn that ran already: the words that turn had begun with.
    pub into: Option<String>,
    pub turn: i64,
    /// The event the turn began with: what was said before it is the conversation up to there.
    pub before: i64,
    /// Nothing was said before it.
    pub nothing_before: bool,
    /// The commit the turn began on.
    pub commit: String,
}

/// Where the task of a row of `begun_from` came from.
pub(super) struct BegunFrom {
    pub task: i64,
    pub turn: i64,
    pub before: i64,
    commit: String,
    /// The conversation its first agent went on in a copy of; empty when it did not.
    pub conversation: String,
    /// An agent was told of it. Not one whose first message was a command of its own, which takes no words around it.
    pub told: bool,
}

/// Where the work copy of such a task begins.
pub(super) struct BeginsAt {
    pub commit: String,
    pub counted_from: String,
}

/// `third` for 3, in words as far as anyone counts.
pub(super) fn nth_in_words(n: usize) -> String {
    const WORDS: [&str; 10] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
        "tenth",
    ];
    if let Some(word) = n.checked_sub(1).and_then(|i| WORDS.get(i)) {
        return word.to_string();
    }
    let end = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{end}")
}

impl FromMessage {
    /// Where it goes on from, in one line for the form and for the new task's own conversation.
    pub(super) fn said(&self) -> String {
        format!(
            "Goes on from before your {} message in {}",
            nth_in_words(self.nth),
            self.task.title
        )
    }
}

impl Engine {
    /// The person's message `message` in the conversation of a task, where a new task can begin before it. Refused with why
    /// not, in words for the person who pressed the button.
    pub(super) fn message_to_begin_from(&self, task_id: i64, message: i64) -> R<FromMessage> {
        let task = self.task(task_id)?;
        if task.side_of != 0 || task.part_of != 0 {
            return Err(not_found("task", task_id));
        }
        if self.is_chat(task_id) || self.in_a_team(task_id) {
            return Err(no(
                409,
                "a new task begins from a message of a task, not of a chat",
            ));
        }
        self.not_an_attempt(task_id, "begun")?;
        if !self.parts_of(task_id)?.is_empty() {
            return Err(no(
                409,
                "this task changes several projects, and a new task can't begin from a message of such a task yet",
            ));
        }
        let prompts = self.db(|c| {
            db::rows(
                c,
                "SELECT id, data FROM events WHERE task_id = ?1 AND kind = 'prompt' ORDER BY id",
                params![task_id],
            )
        })?;
        let prompts: Vec<(i64, Value)> = prompts
            .iter()
            .filter_map(|e| {
                let data = serde_json::from_str(e["data"].as_str()?).ok()?;
                Some((e["id"].as_i64()?, data))
            })
            .collect();
        let of_person = |data: &Value| data["by"] == "person";
        let Some(at) = prompts
            .iter()
            .position(|(id, data)| *id == message && of_person(data))
        else {
            return Err(not_found("message", message));
        };
        let data = prompts[at].1.clone();
        let nth = prompts[..=at].iter().filter(|(_, d)| of_person(d)).count();
        const TOO_OLD: &str =
            "this message is from before Workroom kept what a new task needs to begin from it";
        let turn = data["turn"].as_i64().ok_or_else(|| no(409, TOO_OLD))?;
        // The turn's first words: the message itself, unless that went into a turn that ran.
        let began = prompts[..=at]
            .iter()
            .position(|(_, d)| d["turn"] == turn && d["steered"] != json!(true))
            .ok_or_else(|| no(409, TOO_OLD))?;
        let commit = self.db(|c| {
            db::one(
                c,
                "SELECT t.head_start FROM turns t JOIN sessions s ON s.id = t.session_id WHERE t.id = ?1 AND s.task_id = ?2",
                params![turn, task_id],
            )
        })?;
        let commit = commit
            .as_ref()
            .and_then(|r| r["head_start"].as_str())
            .filter(|c| !c.is_empty())
            .ok_or_else(|| no(409, TOO_OLD))?
            .to_string();
        let project = self.project(task.project_id)?;
        if worktree::rev_parse(Path::new(project.folder()), &commit).is_err() {
            return Err(no(409, FILES_GONE));
        }
        Ok(FromMessage {
            message,
            nth,
            into: (began != at)
                .then(|| prompts[began].1["text"].as_str().unwrap_or("").to_string()),
            turn,
            before: prompts[began].0,
            nothing_before: began == 0 && self.begun_from(task_id)?.is_none(),
            commit,
            data,
            task,
        })
    }

    /// What a request for a new task says of an earlier message to begin from (`from`), checked. Only a person asks for that.
    pub(super) fn begins_from(
        &self,
        from: &Value,
        project_id: i64,
        org: &str,
        by_person: bool,
        also: &Value,
    ) -> R<Option<FromMessage>> {
        if from.is_null() {
            return Ok(None);
        }
        let (Some(task), Some(message)) = (from["task"].as_i64(), from["message"].as_i64()) else {
            return Err(no(
                400,
                "from names a task and one of the person's messages in it, both by number",
            ));
        };
        if !by_person {
            return Err(no(
                409,
                "only a person begins a task from an earlier message of another. Leave from out",
            ));
        }
        if also.as_array().is_some_and(|a| !a.is_empty()) {
            return Err(no(
                409,
                "a task that begins from an earlier message changes its own project alone",
            ));
        }
        let from = self.message_to_begin_from(task, message)?;
        if from.task.project_id != project_id {
            return Err(no(
                409,
                "a task that begins from a message of another is in the same project",
            ));
        }
        // The conversation goes along, which another organization's agents are not given.
        if self.org_of_task(task) != org {
            return Err(no(
                409,
                "the project is in another organization now than that task was, so nothing can begin from its messages",
            ));
        }
        Ok(Some(from))
    }

    /// Keep where a new task began, with a link between the two.
    pub(super) fn keep_begun_from(&self, task_id: i64, from: Option<&FromMessage>) -> R<()> {
        let Some(from) = from else {
            return Ok(());
        };
        let person = self.person_for("person", "", task_id);
        self.db(|c| {
            let tx = db::write_tx(c)?;
            db::exec(
                &tx,
                "INSERT INTO begun_from (task_id, from_task, message, turn_id, before, commit_sha) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![task_id, from.task.id, from.message, from.turn, from.before, from.commit],
            )?;
            db::exec(
                &tx,
                "INSERT INTO links (id, from_task, to_task, kind, starts, by, ts, person_id) VALUES (?1, ?2, ?3, 'begun', 0, 'person', ?4, ?5)",
                params![new_number(&tx, "links")?, from.task.id, task_id, now(), person],
            )?;
            tx.commit().map_err(|e| format!("database: {e}"))
        })?;
        // The first words of a task that a webhook made are in the person's name, and from outside all the same.
        if from.nothing_before && !from.task.source.starts_with("hook:") {
            return Ok(());
        }
        self.outside_goes_along(from.task.id, task_id, from.task.project_id)
    }

    /// Each of the two tasks says in its conversation where the other is.
    pub(super) fn say_begun_from(&self, task_id: i64, title: &str, from: &FromMessage) {
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("{}.", from.said()), "begun_from": {"task": from.task.id, "title": from.task.title}}),
        );
        self.emit(
            from.task.id,
            0,
            "note",
            json!({"text": format!("You began a new task from before your {} message here: {title}. This one stays as it is.", nth_in_words(from.nth)),
                "begun": {"task": task_id, "title": title}}),
        );
    }

    /// The earlier message a task began from; nothing for any other task.
    pub(super) fn begun_from(&self, task_id: i64) -> R<Option<BegunFrom>> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT * FROM begun_from WHERE task_id = ?1",
                params![task_id],
            )
        })?;
        Ok(row.map(|r| {
            let number = |key: &str| r[key].as_i64().unwrap_or(0);
            let text = |key: &str| r[key].as_str().unwrap_or("").to_string();
            BegunFrom {
                task: number("from_task"),
                turn: number("turn_id"),
                before: number("before"),
                commit: text("commit_sha"),
                conversation: text("conversation"),
                told: number("told") != 0,
            }
        }))
    }

    /// Whether two tasks have a beginning in common: one was begun from an earlier message of the other, or both, also by
    /// way of others, from messages of a third.
    pub(super) fn began_alike(&self, a: i64, b: i64) -> bool {
        let first_of = |mut task: i64| {
            // Each was made after the one it came from.
            while let Ok(Some(from)) = self.begun_from(task) {
                task = from.task;
            }
            task
        };
        first_of(a) == first_of(b)
    }

    /// The work of a task is in the project. What an open task has in common with it, as one was begun from an earlier
    /// message of the other, is in with it: that one's change is counted from where the two parted from now on. Done a
    /// second time, it finds nothing to do.
    ///
    /// `sha`: the commit that brought it in.
    pub(super) fn beginning_went_in(&self, task_id: i64, sha: &str) {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT t.id, t.base_sha, t.head_sha FROM seen_tasks t WHERE t.id != ?1 AND t.head_sha != '' \
                 AND t.state NOT IN ('merged', 'done', 'discarded') \
                 AND t.project_id = (SELECT project_id FROM tasks WHERE id = ?1) \
                 AND (t.id IN (SELECT task_id FROM begun_from) OR t.id IN (SELECT from_task FROM begun_from)) ORDER BY t.id",
                params![task_id],
            )
        });
        let rows = rows.unwrap_or_default();
        if rows.is_empty() {
            return;
        }
        let Ok(task) = self.task(task_id) else {
            return;
        };
        let Ok(project) = self.project(task.project_id) else {
            return;
        };
        let repo = Path::new(project.folder());
        for other in rows {
            let text = |key: &str| other[key].as_str().unwrap_or("");
            let (id, was) = (other["id"].as_i64().unwrap_or(0), text("base_sha"));
            if !self.began_alike(id, task_id) {
                continue;
            }
            let Some(parted) = worktree::parted_at(repo, text("head_sha"), &task.head_sha) else {
                continue;
            };
            // One that has taken in newer work of the project since is counted from that, and stays so.
            if parted == was || !worktree::is_ancestor(repo, was, &parted).unwrap_or(false) {
                continue;
            }
            let set = self.db(|c| {
                let tx = db::write_tx(c)?;
                keep_common(&tx, id, &parted, was, sha)?;
                let set = db::exec(
                    &tx,
                    "UPDATE tasks SET base_sha = ?1 WHERE id = ?2 AND base_sha = ?3",
                    params![parted, id, was],
                )?;
                if set == 1 {
                    tx.commit().map_err(|e| format!("database: {e}"))?;
                }
                Ok(set)
            });
            if matches!(set, Ok(1)) {
                self.emit(
                    id,
                    0,
                    "note",
                    json!({"text": format!(
                        "“{}” is finished, and what this task has in common with it is in the project now. The changes shown here are what came after that.",
                        task.title
                    )}),
                );
            }
        }
    }

    /// The commit the change of a task, which its row says is counted from `base_sha`, is counted from now: that one, or,
    /// where the work it has in common with a finished task is not in the project any more, the one from before.
    pub(super) fn counted_from(&self, task_id: i64, base_sha: &str, project: &Value) -> String {
        let (repo, base) = (Path::new(project.folder()), project.base_branch());
        self.counted_where(task_id, base_sha, |went_in| {
            !went_in.is_empty()
                && worktree::base_tip(repo, base)
                    .and_then(|tip| worktree::is_ancestor(repo, went_in, &tip))
                    .unwrap_or(false)
        })
    }

    /// The commit of the project itself that a task's work stands on, never one of a turn.
    pub(super) fn counted_in_project(&self, task_id: i64, base_sha: &str) -> String {
        self.counted_where(task_id, base_sha, |_| false)
    }

    fn counted_where(&self, task_id: i64, base_sha: &str, is_in: impl Fn(&str) -> bool) -> String {
        let mut at = base_sha.to_string();
        // Each was counted from an earlier commit before.
        while let Ok(Some(row)) = self.db(|c| {
            db::one(
                c,
                "SELECT was, went_in FROM common_work WHERE task_id = ?1 AND parted = ?2",
                params![task_id, at],
            )
        }) {
            let was = row["was"].as_str().unwrap_or("");
            if was.is_empty() || was == at || is_in(row["went_in"].as_str().unwrap_or("")) {
                break;
            }
            at = was.to_string();
        }
        at
    }

    /// The row of a task, with the commit its change is counted from now ([`Engine::counted_from`]) as its `base_sha`.
    pub(super) fn counted(&self, mut task: Value) -> Value {
        let (id, was) = (
            task["id"].as_i64().unwrap_or(0),
            task["base_sha"].as_str().unwrap_or(""),
        );
        if was.is_empty() || self.counted_in_project(id, was) == was {
            return task;
        }
        if let Ok(project) = self.row("projects", task["project_id"].as_i64().unwrap_or(0)) {
            task["base_sha"] = json!(self.counted_from(id, was, &project));
        }
        task
    }

    /// Where the work copy of a task begun from an earlier message starts; nothing for any other task.
    pub(super) fn begins_at(&self, task_id: i64, repo: &Path, base: &str) -> R<Option<BeginsAt>> {
        let Some(from) = self.begun_from(task_id)? else {
            return Ok(None);
        };
        if worktree::rev_parse(repo, &from.commit).is_err() {
            let why = format!("Not started: {FILES_GONE}. Discard this task, or make a new one.");
            self.emit(task_id, 0, "note", json!({"text": why, "error": true}));
            self.set_task(task_id, TaskState::New, &why);
            return Err(no(409, why));
        }
        let failed = |e| no(409, e);
        let on = worktree::stands_on_base(repo, &from.commit, base).map_err(failed)?;
        let first = self.task(from.task).ok();
        // A plain folder has the commit in its history once the first task's work was kept. Where that was undone since, the
        // first task has its work under another commit, and so does this one.
        if worktree::is_kept(repo)
            && first.as_ref().is_some_and(|t| {
                !t.head_sha.is_empty()
                    && !worktree::is_ancestor(repo, &from.commit, &t.head_sha).unwrap_or(true)
            })
        {
            return Ok(Some(BeginsAt {
                commit: worktree::made_anew(repo, &from.commit, &on).map_err(failed)?,
                counted_from: on,
            }));
        }
        // Up to where the first task's work is in the project already: all of it, once that one is finished.
        let was = match &first {
            Some(t) if t.state == TaskState::Merged.as_str() => t.head_sha.clone(),
            Some(t) => self.counted_in_project(t.id, &t.base_sha),
            None => String::new(),
        };
        let counted_from =
            worktree::counted_from(repo, &from.commit, &was, base).map_err(failed)?;
        let went_in = first.map(|t| t.merge_sha).unwrap_or_default();
        if counted_from == from.commit && on != from.commit {
            self.db(|c| keep_common(c, task_id, &from.commit, &on, &went_in))?;
        }
        Ok(Some(BeginsAt {
            commit: from.commit,
            counted_from,
        }))
    }

    /// Whether the conversation `resume` that a turn goes on in is the one of the task this one began from, which it
    /// continues in a copy.
    pub(super) fn begins_in_copy(&self, task_id: i64, resume: &str) -> bool {
        !resume.is_empty()
            && matches!(self.begun_from(task_id), Ok(Some(from)) if from.conversation == resume)
    }
}

/// Keep that the change of a task is counted from `parted` while the commit `went_in` is in the project, and from `was`
/// else.
fn keep_common(
    c: &rusqlite::Connection,
    task_id: i64,
    parted: &str,
    was: &str,
    went_in: &str,
) -> Result<usize, String> {
    db::exec(
        c,
        "INSERT OR REPLACE INTO common_work (task_id, parted, was, went_in) VALUES (?1, ?2, ?3, ?4)",
        params![task_id, parted, was, went_in],
    )
}

const FILES_GONE: &str =
    "the files as they were before this message are not kept any more, as the task they were in is gone";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_message_it_was_is_said_as_a_person_counts() {
        for (n, words) in [
            (1, "first"),
            (3, "third"),
            (10, "tenth"),
            (11, "11th"),
            (12, "12th"),
            (21, "21st"),
            (22, "22nd"),
            (103, "103rd"),
            (111, "111th"),
        ] {
            assert_eq!(nth_in_words(n), words);
        }
    }
}
