//! The reply box: the choices a person makes for the next turn, among what the agent offers (`offers.rs`), files of the
//! work copy a message points at, files and images attached to a message, and messages that wait for the running turn.

use super::*;

mod attachments;
mod choices;
mod queue;

pub(super) use attachments::attachments_of;
use attachments::doc_size;
pub(super) use queue::{queue_message, queued_back, queued_in, take_queued};

/// At most this many files and images go with one message.
pub(crate) const MAX_ATTACHMENTS: usize = 6;
/// An image as the page sends it, base64: the page scales a picture down before it sends it.
pub(crate) const MAX_IMAGE_B64: usize = 1_400_000;
/// A text file attached to a message.
pub(super) const MAX_TEXT_FILE: usize = 200 * 1024;
/// Any other file attached to a message (a PDF, a spreadsheet, an archive), as its bytes: it is saved in the work copy
/// for the agent to open with its own tools, and the message says where.
pub(super) const MAX_DOC: usize = 1024 * 1024;
/// Where in the work copy such files are saved. The folder holds an ignore file of its own, so nothing in it is in a
/// task's commit.
pub(super) const SAVED_DIR: [&str; 2] = [".workroom", "attachments"];
/// How many files of the work copy one search gives, and how many are looked through.
const FILES_SHOWN: usize = 50;
const FILES_LOOKED: usize = 200_000;

/// The modes a task can be in. Workroom's rules apply in each; plan mode refuses every change to a file.
pub(super) const MODES: [&str; 3] = ["ask", "accept-edits", "plan"];

/// What goes with a message besides its words.
#[derive(Clone, Default, Debug)]
pub(super) struct Extra {
    /// Images: media type, base64 data and the name it had.
    pub images: Vec<(String, String, String)>,
    /// Text files: name and text.
    pub files: Vec<(String, String)>,
    /// Other files: saved in the work copy as the turn begins ([`attachments::save_docs`]), and named in the message.
    pub docs: Vec<Doc>,
    /// Paths in the work copy the message points at with `@`.
    pub mentions: Vec<String>,
    /// What Workroom tells the agent before the person's words, and does not show as theirs: that the task was
    /// reopened, say.
    pub preface: String,
    /// Which of the person's folders the agent of a team chat can read in this turn (`room_project.rs`): written as the
    /// turn begins, after its sandbox was made, so it is kept with no message that waits.
    pub folders: String,
    /// Messages from other agents that are given with this turn (`messages/`), as the agent is told them. They
    /// come first, and are not shown as the person's.
    pub messages: String,
    /// The messages from other agents a wake took for this turn (`messages/`), as their rows. The turn takes their
    /// chain on before it can run, so a message it sends at once is one hop further along it.
    pub woken: Vec<Value>,
    /// The waiting message this turn sends, by its id in `queued`. It leaves the line in the same step that writes
    /// the turn and makes the task working, so that no one reading the task sees the message in neither place, or a
    /// turn running in a task that says it is idle.
    pub queued: Option<i64>,
    /// The turn is the start again of one its account's usage limit cut (`rest.rs`): it is not started again a
    /// second time, and it goes on along the cut turn's chain of messages.
    pub after_limit: Option<super::rest::AfterLimit>,
    /// The turn is the start again of one a restart of Workroom cut (`recover.rs`): it goes on along the cut turn's
    /// chain of messages. Its account's usage limit may still start it again after it.
    pub after_restart: Option<super::rest::AfterLimit>,
    /// What was asked first, for a turn that starts a cut one again with words around it, kept with the turn so a
    /// later start again asks it and not those words; empty when the prompt is the request.
    pub request: String,
    /// The message is about what the agent's next sandbox holds (a folder just shared): while a turn runs it waits for
    /// that turn to end, and is never given to the running turn, whose sandbox does not hold it.
    pub after_turn: bool,
    /// The turn is a person's message: where it has to wait for room, it waits as a message they can still change
    /// (`turn_line.rs`).
    pub message: bool,
    /// The turn starts from the line of those that wait for room, at its own place in it.
    pub from_line: bool,
    /// The turn goes on with one that just ended, started again by Workroom: it waits in front of the others.
    pub front: bool,
    /// The text files are summaries the project's coordinator handed on with a task it made (`lead_choices.rs`): the
    /// agent is not told that the person attached them.
    pub by_lead: bool,
    /// What Workroom itself asks for with the turn, which the agent that wrote the work sees to (`writer.rs`).
    pub ask: super::writer::Ask,
    /// That agent was asked already, and its account turned out not to be signed in: the next one takes it.
    pub not_writer: bool,
}

/// A file attached to a message that is neither text nor a picture a model reads: its bytes go into the agent's work
/// copy, not into the prompt.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(super) struct Doc {
    /// The name it had, as shown.
    pub name: String,
    /// Its media type, as the page said it; empty when it said none.
    pub kind: String,
    /// Its bytes, base64, until it is saved.
    pub data: String,
    /// How many bytes it has.
    pub size: usize,
    /// Where it was saved, from the top of the work copy, once it was.
    pub at: String,
    /// Why it could not be saved, when it could not.
    pub why: String,
    /// A picture the person attached that the agent's model cannot be given as a picture ([`Extra::images_as_files`]).
    pub picture: bool,
}

impl Extra {
    /// Whether the message has anything attached.
    pub fn attached(&self) -> bool {
        !self.images.is_empty() || !self.files.is_empty() || !self.docs.is_empty()
    }

    /// The pictures go as files saved in the work copy, for an agent whose model cannot be given a picture: the
    /// message says where each is, so the agent can still open it with its own tools or hand it on. Gives their names.
    pub(super) fn images_as_files(&mut self) -> Vec<String> {
        let names: Vec<String> = self.images.iter().map(|(_, _, n)| n.clone()).collect();
        for (kind, data, name) in std::mem::take(&mut self.images) {
            let size = doc_size(&data).unwrap_or(data.len() / 4 * 3);
            self.docs.push(Doc {
                name,
                kind,
                data,
                size,
                picture: true,
                ..Doc::default()
            });
        }
        names
    }

    /// The attachments as they are kept with a queued message.
    pub(super) fn stored(&self) -> Value {
        json!({
            "images": self.images.iter().map(|(t, d, n)| json!({"type": t, "data": d, "name": n})).collect::<Vec<_>>(),
            "files": self.files.iter().map(|(n, t)| json!({"name": n, "text": t})).collect::<Vec<_>>(),
            "docs": self.docs.iter().map(|d| json!({"name": d.name, "type": d.kind, "data": d.data, "size": d.size})).collect::<Vec<_>>(),
            "after_turn": self.after_turn,
        })
    }

    /// Everything a turn that starts later is to be started with (`restart.rs`, `turn_line.rs`): the attachments, who
    /// handed them on, and what Workroom tells the agent before the prompt.
    pub(super) fn stored_whole(&self) -> Value {
        let mut v = self.stored();
        v["preface"] = json!(self.preface);
        v["by_lead"] = json!(self.by_lead);
        self.ask_stored(&mut v);
        v
    }

    /// What Workroom asks for with the turn, put in what is kept of it: nothing for any other turn.
    fn ask_stored(&self, v: &mut Value) {
        if self.ask != super::writer::Ask::Nothing {
            v["ask"] = json!(self.ask.word());
            v["not_writer"] = json!(self.not_writer);
        }
    }

    /// That alone, for a cut turn that starts again: what was attached to it was given already. Empty for a turn
    /// Workroom asked nothing with.
    pub(super) fn stored_ask(&self) -> String {
        let mut v = json!({});
        self.ask_stored(&mut v);
        if v == json!({}) {
            return String::new();
        }
        v.to_string()
    }

    /// What [`Extra::stored_whole`] kept in a row's `extra`; nothing where the row has none.
    pub(super) fn whole_in(row: &Value) -> Extra {
        let mut extra = Extra::stored_in(row);
        if let Some(v) = row["extra"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
        {
            extra.preface = v["preface"].as_str().unwrap_or("").to_string();
        }
        extra
    }

    /// At most `n` files and pictures, the newest (last added) kept.
    pub(super) fn keep_newest(&mut self, n: usize) {
        while self.images.len() + self.files.len() + self.docs.len() > n {
            // The oldest of each kind goes first: pictures, then text files, then other files.
            if !self.images.is_empty() {
                self.images.remove(0);
            } else if !self.files.is_empty() {
                self.files.remove(0);
            } else {
                self.docs.remove(0);
            }
        }
    }

    /// Another message's attachments put after this one's.
    pub(super) fn add(&mut self, other: Extra) {
        self.images.extend(other.images);
        self.files.extend(other.files);
        self.docs.extend(other.docs);
        self.by_lead |= other.by_lead;
    }

    /// The attachments of a waiting message's row, as its `extra` column keeps them.
    pub(super) fn stored_in(row: &Value) -> Extra {
        row["extra"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .map(|v| Extra::from_stored(&v))
            .unwrap_or_default()
    }

    pub(super) fn from_stored(v: &Value) -> Extra {
        let s = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
        Extra {
            images: v["images"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| (s(x, "type"), s(x, "data"), s(x, "name")))
                .collect(),
            files: v["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| (s(x, "name"), s(x, "text")))
                .collect(),
            docs: v["docs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| Doc {
                    name: s(x, "name"),
                    kind: s(x, "type"),
                    data: s(x, "data"),
                    size: x["size"].as_u64().unwrap_or(0) as usize,
                    ..Doc::default()
                })
                .collect(),
            mentions: Vec::new(),
            preface: String::new(),
            folders: String::new(),
            messages: String::new(),
            woken: Vec::new(),
            queued: None,
            after_limit: None,
            after_restart: None,
            request: String::new(),
            after_turn: v["after_turn"] == json!(true),
            message: false,
            from_line: false,
            front: false,
            by_lead: v["by_lead"] == json!(true),
            ask: super::writer::Ask::of(v["ask"].as_str().unwrap_or("")),
            not_writer: v["not_writer"] == json!(true),
        }
    }

    /// What the conversation and the record show of it: names and sizes, never the contents.
    pub fn shown(&self) -> Value {
        let mut list: Vec<Value> = self
            .images
            .iter()
            .map(|(t, d, n)| json!({"name": n, "type": t, "size": d.len() / 4 * 3}))
            .collect();
        list.extend(
            self.files
                .iter()
                .map(|(n, t)| json!({"name": n, "type": "text/plain", "size": t.len()})),
        );
        list.extend(self.docs.iter().map(|d| {
            let mut v = json!({"name": d.name, "type": d.kind, "size": d.size});
            if !d.at.is_empty() {
                v["path"] = json!(d.at);
            }
            if !d.why.is_empty() {
                v["not_saved"] = json!(d.why);
            }
            v
        }));
        Value::Array(list)
    }

    /// The text of the attached files, put after the person's words.
    pub fn text_after(&self, prompt: &str) -> String {
        let mut text = if self.preface.is_empty() {
            prompt.to_string()
        } else {
            format!(
                "[Workroom] {}\n\n[The person's message]\n\n{prompt}",
                self.preface
            )
        };
        let by = if self.by_lead {
            "the project's coordinator"
        } else {
            "the person"
        };
        for (name, body) in &self.files {
            text.push_str(&format!(
                "\n\n[File attached by {by}: {name}]\n{body}\n[End of {name}]"
            ));
        }
        for d in &self.docs {
            if d.at.is_empty() {
                text.push_str(&format!(
                    "\n\n[File attached by the person: {}. It could not be saved in your working folder: {}]",
                    d.name,
                    if d.why.is_empty() { "it was not saved" } else { &d.why }
                ));
            } else if d.picture {
                text.push_str(&format!(
                    "\n\n[Picture attached by the person: {}, saved in your working folder at {} ({} bytes, {}). Your \
                     model cannot be given pictures here, so it was not shown to you; open it with your own tools if \
                     they can read it, and say so if you need it described in words.]",
                    d.name, d.at, d.size, d.kind
                ));
            } else {
                text.push_str(&format!(
                    "\n\n[File attached by the person: {}, saved in your working folder at {} ({} bytes{}). Open it there \
                     with your own tools.]",
                    d.name,
                    d.at,
                    d.size,
                    if d.kind.is_empty() { String::new() } else { format!(", {}", d.kind) }
                ));
            }
        }
        if !self.folders.is_empty() {
            text.push_str(&format!(
                "\n\n[Workroom, not part of the message above] {}",
                self.folders
            ));
        }
        if !self.messages.is_empty() {
            text = format!(
                "[Workroom] {}\n\n[What started this turn]\n\n{text}",
                self.messages
            );
        }
        text
    }
}

/// The files of the work copy a message points at: words that start with `@` and name a file or folder in it. A word
/// that names nothing there is left as it is, as words.
pub(super) fn mentions_in(text: &str, worktree: &Path) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let Some(path) = word.strip_prefix('@') else {
            continue;
        };
        let path = path.trim_end_matches(['.', ',', ';', ':', ')', '!', '?', '"', '\'']);
        if path.is_empty()
            || path.starts_with('/')
            || path.split('/').any(|p| p == ".." || p == ".git")
            || !path
                .chars()
                .all(|c| c.is_alphanumeric() || "._-/+@~".contains(c))
        {
            continue;
        }
        let full = worktree.join(path);
        let inside = std::fs::canonicalize(&full)
            .ok()
            .zip(std::fs::canonicalize(worktree).ok())
            .is_some_and(|(f, w)| f.starts_with(&w));
        if inside && !found.iter().any(|f| f == path) {
            found.push(path.to_string());
        }
        if found.len() >= 20 {
            break;
        }
    }
    found
}

/// A choice of model or thinking level as an agent names it: letters, digits and a few signs.
pub(super) fn valid_choice(text: &str) -> bool {
    text.len() <= 120
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._:/@[]".contains(c))
}

/// How well a path matches what was typed: a lower number is better, None is no match.
fn rank(path: &str, typed: &str) -> Option<usize> {
    if typed.is_empty() {
        return Some(path.matches('/').count() * 1000 + path.len());
    }
    let p = path.to_lowercase();
    let t = typed.to_lowercase();
    let name = p.rsplit('/').next().unwrap_or(&p);
    if name.starts_with(&t) {
        return Some(p.len());
    }
    if let Some(at) = p.find(&t) {
        return Some(10_000 + at * 10 + p.len());
    }
    // The letters in order, with anything between them.
    let mut letters = t.chars().filter(|c| !c.is_whitespace());
    let mut want = letters.next();
    for c in p.chars() {
        if Some(c) == want {
            want = letters.next();
        }
    }
    want.is_none().then(|| 100_000 + p.len())
}

impl Engine {
    /// Files of the task's work copy that match what was typed after `@`.
    pub fn task_files(&self, task_id: i64, typed: &str) -> R<Value> {
        let task = self.row("tasks", task_id)?;
        let wt = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        if !wt.is_dir() {
            return Ok(json!({"files": [], "why": "the task has no work copy yet"}));
        }
        let all = worktree::files(&wt, FILES_LOOKED).map_err(|e| no(500, e))?;
        let typed = clip(typed.trim(), 200);
        let mut ranked: Vec<(usize, &String)> = all
            .iter()
            .filter_map(|p| rank(p, &typed).map(|r| (r, p)))
            .collect();
        ranked.sort();
        let files: Vec<&String> = ranked.iter().take(FILES_SHOWN).map(|(_, p)| *p).collect();
        let changed = worktree::changed(&wt).unwrap_or_default();
        Ok(json!({
            "files": files.iter().map(|p| json!({"path": p, "changed": changed.contains(p)})).collect::<Vec<_>>(),
            "total": ranked.len(),
        }))
    }

    /// A message for the task's author. While a turn runs it waits, and is sent when that turn ends. After a restart of
    /// Workroom this is also how a session is resumed.
    ///
    /// Finished work of the task that waits to go into its project does not go in any more: it is not what they want now.
    pub fn prompt_or_queue(self: &Arc<Self>, task_id: i64, body: &Value) -> R<Value> {
        self.prompt_for(task_id, body, super::writer::Ask::Nothing)
    }

    /// The same, for a message Workroom wrote and the person sent by a button: with `ask`, whoever wrote the work takes
    /// it when it goes now (`writer.rs`).
    pub(super) fn prompt_for(
        self: &Arc<Self>,
        task_id: i64,
        body: &Value,
        ask: super::writer::Ask,
    ) -> R<Value> {
        self.finish_not_owed(task_id)?;
        let sent = self.take_message(task_id, body, ask)?;
        self.finish_written_to(task_id);
        Ok(sent)
    }

    fn take_message(
        self: &Arc<Self>,
        task_id: i64,
        body: &Value,
        ask: super::writer::Ask,
    ) -> R<Value> {
        let text = body["text"].as_str().unwrap_or("").trim().to_string();
        // A past task the person picked goes as its summary, which the server builds (`referred.rs`).
        let (body, referred) = self.with_referred(task_id, body)?;
        let body = &body;
        let extra = attachments_of(body)?;
        if text.is_empty() && !extra.attached() {
            return Err(no(400, "a follow-up needs text"));
        }
        let text = if text.is_empty() {
            "Look at what I attached.".to_string()
        } else {
            text
        };
        let mut extra = extra;
        extra.after_turn = body["after_turn"] == json!(true);
        // A finished or discarded task takes more work: the message reopens it, and the agent is told how.
        if let Some(preface) = self.reopen(task_id, &text)? {
            extra.preface = preface;
        }
        let task = self.row("tasks", task_id)?;
        // While the item's account rests after its usage limit, and no account of `agent.fallback` can take the
        // item, a message waits for the reset, as it waits for a running turn, and goes by itself then (`rest.rs`).
        // What whoever wrote the work is asked goes to an agent that can run, where there is one.
        let another =
            ask != super::writer::Ask::Nothing && self.who_combines(&task, None).is_some();
        let resting = !another
            && task["state"] != TaskState::New
            && self.resting(&self.agent_id(task_id)).is_some()
            && self.fallback_to(task_id).is_none();
        // Workroom waits to restart: the message waits too, and goes by itself once it has (`restart.rs`).
        let restarts = self.starts_no_turns()
            && task["state"] != TaskState::New
            && self.task_held(task_id).is_none();
        let running = self.running_session(task_id)?.is_some();
        // While the task waits in line for room, it waits with what the task is to start with, or after it.
        let in_line = self.in_line(task_id);
        // Workroom writes the project's made files again: the message goes to the result (`made.rs`).
        let making = self.is_making(task_id);
        // Messages held back after a turn that failed stay held: one written now, with nothing running, goes now.
        if resting || running || restarts || in_line || making {
            // Waiting for the account's reset, the restart or a command, not for a turn: it goes after that, whatever
            // the item's last turn came to, as the person was told.
            let rest = (resting || restarts || making) && !running && !in_line;
            return self.message_waits(task_id, &text, &extra, rest, &referred);
        }
        // Where the step the task is in says what a person's message sets off (`on: comment`), that is what
        // happens with it, and only that.
        if self.flow_comment(task_id, &text, &extra)? {
            self.note_referred(task_id, "person", &referred);
            return self.task_view(task_id);
        }
        self.not_while_flowing(task_id)?;
        if task["state"] == TaskState::New {
            return Err(no(409, "start the agent first"));
        }
        let s = self.author_session(task_id)?;
        extra.message = true;
        extra.ask = ask;
        self.starts_or_waits(
            task_id,
            s["id"].as_i64().unwrap_or(0),
            &text,
            extra,
            &referred,
        )
    }

    /// Start a turn with a message, in a task where none ran a moment ago. Where another turn (news for a
    /// coordinator, a step of its workflow) began since then, the message waits for it, as for any turn that runs.
    fn starts_or_waits(
        self: &Arc<Self>,
        task_id: i64,
        sid: i64,
        text: &str,
        extra: Extra,
        referred: &[(i64, String)],
    ) -> R<Value> {
        if let Err(e) = self.begin_turn_with(sid, text, "person", extra.clone()) {
            if e.status == 409 && self.running_session(task_id)?.is_some() {
                return self.message_waits(task_id, text, &extra, false, referred);
            }
            return Err(e);
        }
        self.note_referred(task_id, "person", referred);
        self.task_view(task_id)
    }

    /// Keep a message as the last that waits in the task, and give the task as the page shows it. `rest`: it does not
    /// wait for a turn (`queue_message`).
    fn message_waits(
        self: &Arc<Self>,
        task_id: i64,
        text: &str,
        extra: &Extra,
        rest: bool,
        referred: &[(i64, String)],
    ) -> R<Value> {
        if self.queued(task_id)?.len() >= queue::MAX_QUEUED {
            return Err(no(
                409,
                format!(
                    "{} messages wait already; send one now or drop some",
                    queue::MAX_QUEUED
                ),
            ));
        }
        // With what the agent is told of a task this message reopened: the turn that takes it starts later.
        let stored = extra.stored_whole().to_string();
        let id = self.db(|c| queue_message(c, task_id, text, &stored, rest))?;
        self.happened(
            "person",
            "prompt.queue",
            &subject(task_id),
            json!({"queued": id, "text": clip(text, 2000), "attachments": extra.shown()}),
        );
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.note_referred(task_id, "person", referred);
        // The turn may have ended while this was stored.
        self.send_queued(task_id);
        let mut view = self.task_view(task_id)?;
        view["queued_now"] = json!(id);
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message comes in just as another turn of the task starts, one Workroom starts by itself: whoever wrote it did
    /// nothing wrong, and it waits like one written a moment later.
    #[test]
    fn a_message_that_meets_a_turn_just_starting_waits_for_it() {
        let dir = testdir::TestDir::new("wr", "message-meets-turn");
        let e = crate::engine::tests::engine_in(&dir, "");
        let facts = crate::consent::Facts::of_agents(&e.agents(), &e.home);
        e.accept_consent(&crate::consent::hash(&facts)).unwrap();
        e.db(|c| {
            c.execute_batch(
                "INSERT INTO folders (id, name, path, base_branch) VALUES (1, 'p', '/nonexistent/p', 'main');
                 INSERT INTO projects (id, name, main_folder, created_ts) VALUES (1, 'p', 1, 1);
                 INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (1, 1, 't', 'p', 'idle', 1);
                 INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (1, 1, 'author', 'claude', 'running', 1);",
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
        // Past the look at what runs: the other turn is there by now.
        let sent = e
            .starts_or_waits(1, 1, "and this", Extra::default(), &[])
            .unwrap();
        let waits = e.queued(1).unwrap();
        assert_eq!(waits.len(), 1, "{waits:?}");
        assert_eq!(waits[0]["text"], "and this");
        assert_eq!(sent["queued_now"], waits[0]["id"]);

        // Refused for another reason, with nothing running: it is said, and nothing waits.
        e.db(|c| db::exec(c, "UPDATE sessions SET state = 'idle'", []))
            .unwrap();
        e.db(|c| db::exec(c, "UPDATE tasks SET state = 'merged'", []))
            .unwrap();
        let refused = e.starts_or_waits(1, 1, "more", Extra::default(), &[]);
        assert_eq!(refused.unwrap_err().status, 409);
        assert_eq!(e.queued(1).unwrap().len(), 1);
    }

    #[test]
    fn a_path_is_found_by_its_name_first_then_anywhere_then_by_its_letters() {
        assert!(
            rank("src/auth/session.ts", "ses").unwrap()
                < rank("docs/sessions-old.md", "ion").unwrap()
        );
        assert!(rank("src/auth/session.ts", "auth/s").is_some());
        assert!(rank("src/auth/session.ts", "sats").is_some());
        assert!(rank("src/auth/session.ts", "zz").is_none());
        assert!(rank("README.md", "").unwrap() < rank("a/b/c.md", "").unwrap());
    }

    #[test]
    fn only_files_inside_the_work_copy_are_mentions() {
        let dir = std::env::temp_dir().join(format!("wr-mention-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "x").unwrap();
        std::fs::write(dir.join("b.md"), "x").unwrap();
        let found = mentions_in(
            "look at @src/a.rs, @b.md. and @nothing.txt @../etc/passwd @/etc/passwd @.git/config me@example", // leak-gate: allow made-up address
            &dir,
        );
        assert_eq!(found, vec!["src/a.rs".to_string(), "b.md".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
