//! Area: Turns.
//!
//! What a task begun from an earlier message of another (`begun_from.rs`) knows of the conversation up to there.
//!
//! - **A copy, cut before the message.** Claude Code goes on in a copy of the conversation's file as a side question does
//!   (`conversation_file.rs`), but the copy ends where the turn began that the message went into. So that this can be told
//!   later, each turn that goes on in a conversation notes as it begins how long the file is then ([`Engine::note_cut`]).
//!   A copy goes only to the same account, held as the same named agent: it has all that agent saw and was told.
//! - **Text, for everyone else**: another account or program, a file that is gone or not the one that was measured, a turn
//!   from before this was kept. That is the newest part of what was said, as a quick chat carried into a task has it.
//! - **Told with the first message, always.** A copy keeps the words its first agent was told, of where it works and what for.
//!   So the new task's agent is told that this is another task, in a folder of its own, that nothing after that point is in
//!   it, and that what the person allowed there does not hold here. Unlike a side question it is no guest: it may change the
//!   files, has Workroom's tools and asks the person.
//! - **Told again to whoever begins a new conversation in the task** (another account, the agent of a later step): the
//!   task's own words may make sense only with what was said before them. As text then, for a copy is where the first agent
//!   of the task begins.
//!
//! What the page says before the task is made ([`Engine::begin_from_view`]) is worked out here too.

use super::begun_from::{BegunFrom, FromMessage};
use super::conversation_file::{can_copy, copy_conversation, last_read, length_of, Upto};
use super::*;

/// Where a conversation stood as a turn of it began (the table `cut_points`).
struct Cut {
    account: String,
    named_agent: String,
    conversation: String,
    length: u64,
    total: String,
    /// The session's settings folder, which holds the file.
    login: PathBuf,
}

/// A file of a message as the page sends one: a text as its words, any other as its bytes in base64.
fn as_sent(name: &Value, kind: &Value, data: String) -> Value {
    let words = (*kind == "text/plain")
        .then(|| <base64ct::Base64 as base64ct::Encoding>::decode_vec(&data).ok())
        .flatten()
        .and_then(|bytes| String::from_utf8(bytes).ok());
    match words {
        Some(text) => json!({"name": name, "text": text}),
        None => json!({"name": name, "type": kind, "data": data}),
    }
}

impl Engine {
    /// A turn begins that goes on in a conversation: note where that stands, for a task that is begun from before this
    /// turn later. Only for a program that can go on in a copy. Without the note such a task is given text, so what goes
    /// wrong here stops no turn.
    pub(super) fn note_cut(&self, turn_id: i64, session: &Value, task: &Value, agent: &AgentEntry) {
        let conversation = session["agent_session"].as_str().unwrap_or("");
        if !Self::copies(agent, conversation) || task["side_of"] != 0 {
            return;
        }
        let login = self.login_of(session["id"].as_i64().unwrap_or(0));
        let length = match length_of(&login, conversation) {
            Ok(Some(length)) => length,
            Ok(None) => return,
            Err(e) => {
                eprintln!(
                    "workroom: the conversation of turn {turn_id} could not be measured: {e}"
                );
                return;
            }
        };
        let row = params![
            turn_id,
            agent.id,
            task["named_agent"].as_str().unwrap_or(""),
            conversation,
            i64::try_from(length).unwrap_or(0),
            session["agent_cost"].as_str().unwrap_or("")
        ];
        if let Err(e) = self.db(|c| {
            db::exec(
                c,
                "INSERT OR REPLACE INTO cut_points (turn_id, account, named_agent, conversation, length, total) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                row,
            )
        }) {
            eprintln!("workroom: where the conversation stood at turn {turn_id} was not kept: {}", e.text);
        }
    }

    /// Where the conversation stood as this turn began, when a copy of it can be cut there still.
    fn cut_at(&self, turn_id: i64) -> R<Option<Cut>> {
        let row = self.db(|c| {
            db::one(
                c,
                "SELECT p.*, t.session_id FROM cut_points p JOIN turns t ON t.id = p.turn_id WHERE p.turn_id = ?1",
                params![turn_id],
            )
        })?;
        let Some(r) = row else {
            return Ok(None);
        };
        let text = |key: &str| r[key].as_str().unwrap_or("").to_string();
        let cut = Cut {
            account: text("account"),
            named_agent: text("named_agent"),
            conversation: text("conversation"),
            length: r["length"].as_u64().unwrap_or(0),
            total: text("total"),
            login: self.login_of(r["session_id"].as_i64().unwrap_or(0)),
        };
        let there = can_copy(&cut.login, &cut.conversation, Upto::Turn(cut.length));
        Ok(there.unwrap_or(false).then_some(cut))
    }

    /// What was said in a task before that event, with what was said before the task where it was itself begun from an
    /// earlier message: the newest of it, and whether that is all.
    fn said_before(&self, task_id: i64, before: i64) -> R<(Vec<String>, bool)> {
        let (mut said, mut whole) = self.newest_said(task_id, Some(before))?;
        if whole {
            if let Some(from) = self.begun_from(task_id)? {
                let (mut earlier, all) = self.said_before(from.task, from.before)?;
                earlier.append(&mut said);
                (said, whole) = (earlier, all);
            }
        }
        Ok((said, whole))
    }

    /// A turn is about to be written: where it is the first of a conversation in a task begun from an earlier message, its
    /// agent goes on in a copy of the conversation up to there, which is put in its place and into `session`, or is given it
    /// as text. Gives what the agent is told ahead of the turn's message.
    pub(super) fn begin_from_there(
        &self,
        task: &Value,
        session: &mut Value,
        agent: &AgentEntry,
    ) -> R<Option<String>> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let Some(from) = self.begun_from(task_id)? else {
            return Ok(None);
        };
        let own = session["agent_session"].as_str().unwrap_or("").to_string();
        if !own.is_empty() && own != from.conversation {
            // It has a conversation of its own by now, and was told: but for one that began with a command of the agent's.
            return Ok(match (from.told, from.conversation.is_empty()) {
                (true, _) => None,
                (false, false) => Some(self.told_in_copy(task, session, &from)?),
                (false, true) => self.told_as_text(&from, false)?,
            });
        }
        let first = self.nobody_worked_yet(task_id)?;
        if first {
            self.bring_files(task_id, &from)?;
            if let Some(cut) = self.copy_for(task, session, agent, &from)? {
                self.goes_on_in(task_id, session, &cut.conversation, &cut.total)?;
                return self.told_in_copy(task, session, &from).map(Some);
            }
        }
        if !own.is_empty() {
            self.goes_on_in(task_id, session, "", "")?;
        }
        self.told_as_text(&from, first)
    }

    /// The words of [`Engine::begin_from_there`] go to the agent with this turn's message, or don't: nothing goes with a
    /// command of its own, and the next message takes them then.
    pub(super) fn told_of_beginning(
        &self,
        task_id: i64,
        told: Option<String>,
        text: &str,
    ) -> Option<String> {
        let told = told.filter(|_| !rest::is_agent_command(text))?;
        let kept = self.db(|c| {
            db::exec(
                c,
                "UPDATE begun_from SET told = 1 WHERE task_id = ?1",
                params![task_id],
            )
        });
        if let Err(e) = kept {
            eprintln!(
                "workroom: that task {task_id} was told where it began was not kept: {}",
                e.text
            );
        }
        Some(told)
    }

    /// The conversation up to there, as text; nothing where nothing was said before it. `first`: no agent worked here yet.
    fn told_as_text(&self, from: &BegunFrom, first: bool) -> R<Option<String>> {
        let (said, whole) = self.said_before(from.task, from.before)?;
        if said.is_empty() {
            return Ok(None);
        }
        let title = self.title_of(from.task);
        Ok(Some(format!(
            "This task goes on from an earlier point of another task of the person's, titled {title:?}: from before one of \
             the messages they sent there. {} The conversation up to there, as text (\"Me\" is the person, \"Agent\" the agent \
             of that task):\n\n{}{}\n\nThat is the end of it. What follows is about this task.",
            if first {
                "Your files are as they were at that point, and nothing that was said or done in that task after it is known here."
            } else {
                "This task began with the files as they were at that point."
            },
            if whole { "" } else { "(the start is left out)\n\n" },
            said.join("\n\n"),
        )))
    }

    fn title_of(&self, task_id: i64) -> String {
        self.task(task_id).map(|t| t.title).unwrap_or_default()
    }

    /// Whether no agent has said or done anything in the task yet.
    fn nobody_worked_yet(&self, task_id: i64) -> R<bool> {
        let any = self.db(|c| {
            db::one(
                c,
                "SELECT id FROM events WHERE task_id = ?1 AND kind IN ('say', 'think', 'tool') LIMIT 1",
                params![task_id],
            )
        })?;
        Ok(any.is_none())
    }

    /// Put a copy of the conversation, cut before the message, where this agent finds it. Nothing where it is not this
    /// agent's to go on in, or can't be copied: it is given text then.
    fn copy_for(
        &self,
        task: &Value,
        session: &Value,
        agent: &AgentEntry,
        from: &BegunFrom,
    ) -> R<Option<Cut>> {
        let Some(cut) = self.cut_at(from.turn)? else {
            return Ok(None);
        };
        let same = agent.id == cut.account
            && Self::copies(agent, &cut.conversation)
            && task["named_agent"].as_str().unwrap_or("") == cut.named_agent
            && self.org_of_task(from.task) == self.org_of_task(task["id"].as_i64().unwrap_or(0));
        if !same {
            return Ok(None);
        }
        let to = self.login_of(session["id"].as_i64().unwrap_or(0));
        crate::fsutil::private_dir(&to).map_err(|e| no(500, e))?;
        match copy_conversation(&cut.login, &to, &cut.conversation, Upto::Turn(cut.length)) {
            Ok(true) => Ok(Some(cut)),
            Ok(false) => Ok(None),
            Err(e) => {
                eprintln!(
                    "workroom: the conversation of task {} could not be copied: {e}",
                    from.task
                );
                Ok(None)
            }
        }
    }

    /// The conversation the session goes on in from now on: the copy's, by the name it has in its file until the program
    /// gives it one of its own, or (empty) none.
    fn goes_on_in(
        &self,
        task_id: i64,
        session: &mut Value,
        conversation: &str,
        total: &str,
    ) -> R<()> {
        self.db(|c| {
            let tx = db::write_tx(c)?;
            db::exec(
                &tx,
                "UPDATE begun_from SET conversation = ?1 WHERE task_id = ?2",
                params![conversation, task_id],
            )?;
            db::exec(
                &tx,
                "UPDATE sessions SET agent_session = ?1, agent_cost = ?2 WHERE id = ?3",
                params![conversation, total, session["id"].as_i64().unwrap_or(0)],
            )?;
            tx.commit().map_err(|e| format!("database: {e}"))
        })?;
        session["agent_session"] = json!(conversation);
        session["agent_cost"] = json!(total);
        Ok(())
    }

    /// The files the person had attached before that point are the new task's too: what was said names them. Not those that
    /// came with that message or after it; what came with the message itself is in the form.
    fn bring_files(&self, task_id: i64, from: &BegunFrom) -> R<()> {
        let prompts = self.db(|c| {
            db::rows(
                c,
                "SELECT id, data FROM events WHERE task_id = ?1 AND kind = 'prompt'",
                params![from.task],
            )
        })?;
        let (mut before, mut later) = (HashSet::new(), HashSet::new());
        for event in &prompts {
            let data: Value =
                serde_json::from_str(event["data"].as_str().unwrap_or("")).unwrap_or(Value::Null);
            let had = event["id"].as_i64().unwrap_or(0) < from.before;
            for attached in data["attachments"].as_array().into_iter().flatten() {
                let kept = self.kept_for(from.task, attached)?;
                let names = kept.into_iter().map(|(name, _)| name);
                if had { &mut before } else { &mut later }.extend(names);
            }
        }
        let not_yet: Vec<&String> = later.difference(&before).collect();
        self.db(|c| {
            db::exec(
                c,
                "INSERT OR IGNORE INTO item_files (task_id, name, data) SELECT ?1, name, data FROM item_files \
                 WHERE task_id = ?2 AND name NOT IN (SELECT value FROM json_each(?3)) ORDER BY rowid",
                params![task_id, from.task, json!(not_yet).to_string()],
            )
            .map(|_| ())
        })
    }

    /// What the agent of a copy is told with its first message.
    fn told_in_copy(&self, task: &Value, session: &Value, from: &BegunFrom) -> R<String> {
        let work = |sid: i64| {
            let dir = self.home.join("sessions").join(format!("s{sid}"));
            dir.join("work").to_string_lossy().into_owned()
        };
        let theirs = self.author_session(from.task)?["id"].as_i64().unwrap_or(0);
        let text = |key: &str| task[key].as_str().unwrap_or("").trim().to_string();
        let mut told = format!(
            "This is a new task of the person's, titled {:?}, with the number {}. You are a copy of the agent of another task, \
             titled {:?}, number {}: the conversation above is that task's, up to before one of the messages the person sent \
             there. The person goes on from that point here, another way. What was said and done in that task after it is not \
             above and not in your files, and that task goes on without you.\n\nYour working folder is {}. It is this task's \
             own, with the files as they were at that point. Where the conversation above names {}, look in your own folder. \
             What the person allowed in that task does not hold here: what needs their yes is asked again. A program, a \
             server or a check that was left running there is not yours, and may be gone.",
            text("title"),
            task["id"],
            self.title_of(from.task),
            from.task,
            work(session["id"].as_i64().unwrap_or(0)),
            work(theirs),
        );
        // The copy was told the notes of its own task as that began. These are the person's words for this one.
        let old = self.row("tasks", from.task)?;
        let changed = |keys: &[&str]| keys.iter().any(|k| old[*k] != task[*k]);
        if changed(&["goal", "goal_notes"]) {
            told.push_str(&match text("goal_name") {
                name if name.is_empty() => {
                    "\n\nThis task is part of no goal, whatever is said of one above.".to_string()
                }
                name => format!(
                    "\n\nThis task is part of the person's goal {name:?}, and of no other named above. Its notes, which you \
                     follow:\n\n{}",
                    text("goal_notes")
                ),
            });
        }
        if changed(&["org_notes"]) && !text("org_notes").is_empty() {
            told.push_str(&format!(
                "\n\nThe standing notes of the person's organization, as they are now, which you follow:\n\n{}",
                text("org_notes")
            ));
        }
        if changed(&["agent_notes"]) && !text("agent_notes").is_empty() {
            told.push_str(&format!(
                "\n\nThe person's instructions for you as {:?}, as they are now, which you follow:\n\n{}",
                text("agent_name"),
                text("agent_notes")
            ));
        }
        Ok(told)
    }

    /// `GET /api/tasks/N/from/M`: what the New task form opens with for a task that begins from before the person's message
    /// M, and what the person is told of it.
    pub fn begin_from_view(&self, task_id: i64, message: i64) -> R<Value> {
        let from = self.message_to_begin_from(task_id, message)?;
        let project = self.row("projects", from.task.project_id)?;
        if let Some(why) = self.project_held(from.task.project_id, 0) {
            return Err(no(409, why));
        }
        let (files, gone) = self.files_with(&from)?;
        let row = self.row("tasks", task_id)?;
        let kind = self.agent_id(task_id);
        Ok(json!({
            "task": task_id, "message": message, "project": from.task.project_id,
            "prompt": marked_words::said_with_marks(&from.data),
            // The first message anew is that task anew. Any other is work of its own, named by its words.
            "title": if from.nothing_before { from.task.title.as_str() } else { "" },
            "kind": kind, "model": row["model"], "agent": row["named_agent"], "goal": row["goal"],
            "files": files, "gone": gone,
            "told": {
                "from": format!("{}.", from.said()),
                "into": from.into.as_ref().map(|words| format!(
                    "This message went in while the agent was at work, so the new task begins before that turn, which you began with “{}”.",
                    subject_line(words, 80).trim_end_matches('.'))),
                "outside": "The files and the conversation are as they were then. What was done outside the task stays done: a \
                    message that was sent, a page that was published, a note its agent saved for the project.",
            },
            "conversation": if from.nothing_before { Value::Null } else { self.conversation_told(&from, &project)? },
        }))
    }

    /// How the new task's agent will know the conversation: where it can go on in a copy, as whom (`copy`), and the words
    /// for that and for the other case.
    fn conversation_told(&self, from: &FromMessage, project: &Value) -> R<Value> {
        let (_, whole) = self.said_before(from.task.id, from.before)?;
        let mut told = json!({
            "text": format!(
                "The agent is given what was said up to there as text{}.",
                if whole { "" } else { ", without the start, as it is long" }
            ),
            "first_agent": self.first_agent(project, &from.task.org),
        });
        let cut = self.cut_at(from.turn)?.and_then(|cut| {
            let agent = self.agent_of_kind(project.folder(), &cut.account)?;
            Some((cut, agent))
        });
        if let Some((cut, agent)) = cut {
            let hour = last_read(&cut.login, &cut.conversation)
                .unwrap_or_default()
                .hour;
            told["copy"] = json!({
                "kind": cut.account,
                "agent": cut.named_agent,
                "said": "The agent goes on in a copy of the conversation up to there, and knows all of it. It reads that \
                    first, so its first answer costs more than the next ones.",
                "again": self.cheap_to_read(from.task.id, &agent, hour),
            });
        }
        Ok(told)
    }

    /// The agent that the first step of the project's workflow names for itself, with the account it runs as; nothing
    /// where the task's own agent begins.
    fn first_agent(&self, project: &Value, org: &str) -> Value {
        let org = if org.is_empty() {
            crate::orgs::DEFAULT
        } else {
            org
        };
        let named = || -> Option<Value> {
            let id = self.first_steps_agent(project, org)?;
            let agent = agents_page::named_agent(org, &id).ok()?;
            let account = self.agent_of_kind(project.folder(), agent.runs_as())?.id;
            Some(json!({"agent": id, "kind": account}))
        };
        named().unwrap_or(Value::Null)
    }

    /// The files that went with a message, as the form takes them, and the names of those that are not kept any more or
    /// can't be told from another of the same name.
    fn files_with(&self, from: &FromMessage) -> R<(Vec<Value>, Vec<Value>)> {
        let (mut files, mut gone) = (Vec::new(), Vec::new());
        for a in from.data["attachments"].as_array().into_iter().flatten() {
            let mut kept = self.kept_for(from.task.id, a)?;
            match kept.pop().filter(|_| kept.is_empty()) {
                Some((_, data)) => files.push(as_sent(&a["name"], &a["type"], data)),
                None => gone.push(a["name"].clone()),
            }
        }
        Ok((files, gone))
    }
}
