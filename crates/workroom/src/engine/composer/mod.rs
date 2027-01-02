//! The reply box: the choices a person makes for the next turn, among what the agent offers (`offers.rs`), files of the
//! work copy a message points at, files and images attached to a message, and messages that wait for the running turn.

use super::*;

mod attachments;
mod choices;
pub(super) mod item_files;
mod marks;
mod queue;

use super::attached_folder::{saved_dir, SAVED_DIR};
use super::combining::Told;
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
    /// Other files: saved in the work copy as the turn begins ([`attachments::save_docs_but`]), and named in the message.
    pub docs: Vec<Doc>,
    /// Words of an answer, or lines of the change, that the person marked and replies to (`marks.rs`).
    pub marks: Vec<super::marked_words::Mark>,
    /// Paths in the work copy the message points at with `@`.
    pub mentions: Vec<String>,
    /// What Workroom tells the agent before the person's words, and does not show as theirs: that the task was
    /// reopened, say.
    pub preface: String,
    /// Which of the person's folders the agent of a team chat can read in this turn (`room_project.rs`), and which files
    /// the item has that the agent does not know of (`item_files.rs`): written as the turn begins, after its sandbox was
    /// made, so it is kept with no message that waits.
    pub folders: String,
    /// Messages from other agents that are given with this turn (`messages/`), as the agent is told them. They
    /// come first, and are not shown as the person's.
    pub messages: String,
    /// The messages from other agents a wake took for this turn (`messages/`), as their rows. The turn takes their
    /// chain on before it can run, so a message it sends at once is one hop further along it.
    pub woken: Vec<Value>,
    /// The start in the line has put `woken` back to wait (`turn_line.rs`).
    pub woken_back: Arc<AtomicBool>,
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
    /// It goes on along that chain after a pause of its agent, which stopped it (`agent_stop.rs`), and not after a restart.
    pub after_pause: bool,
    /// Its agent was paused, and is started again: the turn takes it as its file is now.
    pub anew: bool,
    /// How often this request was cut already because its model server was off (`server_off.rs`): the turn is then its
    /// start again, and goes on along the cut turn's chain of messages as after a restart (`after_restart`).
    pub server_cuts: u32,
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
    /// The visit of the item's step that a turn of the line was read with (`turn_line.step`); empty for one of no step.
    pub step: String,
    /// The turn goes on with one that just ended, started again by Workroom: it waits in front of the others.
    pub front: bool,
    /// It was that when it began to wait in line, and still goes on with a turn that was cut.
    pub goes_on: bool,
    /// What Workroom asks for with the turn comes of what the person pressed (Update, Finish): it is a turn they asked for.
    pub for_person: bool,
    /// The text files are summaries the project's coordinator handed on with a task it made (`lead_choices.rs`): the
    /// agent is not told that the person attached them.
    pub by_lead: bool,
    /// What Workroom itself asks for with the turn, which the agent that wrote the work sees to (`writer.rs`).
    pub ask: super::writer::Ask,
    /// That agent was asked already, and its account turned out not to be signed in: the next one takes it.
    pub not_writer: bool,
    /// What the turn's agent is told of files with two versions (`combining.rs`), decided as the turn begins. That it was
    /// asked to combine them is kept with a start again of it.
    pub told_combine: Told,
    /// The words of that, in a turn that is for something else: made as it begins, and kept with none that waits.
    pub to_combine: String,
    /// The turn of the line waited behind what Workroom asks for itself, and takes its place (`Engine::start_instead`).
    pub over_ask: bool,
    /// The turn is the start again of one that was cut before its agent began (`cut_before.rs`): it is told all of it, and
    /// nothing of the cut.
    pub whole: bool,
    /// The turn begins a new conversation, as the last one ended too long ago (`writer.rs`). The old one stays until then.
    pub fresh: bool,
    /// The turn's words and attachments without the person's: what is kept of a turn that waits. Said of one start alone.
    pub apart: Option<Box<Apart>>,
    /// It starts again from its row in `resume_after_limit`: not where a move has taken that away since it was read.
    pub has_row: bool,
    /// Of a turn of a step that began: what the person said that it was told, if anything, which goes back to the item where
    /// the turn is dropped (`actions::said_goes_back`). None for one that a Workroom kept without that.
    pub said: Option<Option<Box<super::actions::Comment>>>,
    /// What the person said while this turn ran, before it was cut, as it is stored (`said_in_turn.rs`).
    pub heard: Vec<serde_json::Value>,
    /// What of that its conversation does not have: made as the turn begins, and kept with none that waits.
    pub told_again: String,
    /// Of a message that waited while the person said more: what they had said before it and no agent was told. What was
    /// said since stands behind the message.
    pub ahead: Option<String>,
}

/// What a step's agent is told, and what the person said that no agent was told yet, each for itself. A turn that waits
/// is kept without the person's words, which are kept with the item (`actions/command_wait.rs`): they are told once a
/// turn has begun, so they are not lost with one that never does.
#[derive(Clone, Default, Debug)]
pub(super) struct Apart {
    pub prompt: String,
    pub extra: Extra,
    /// The message. The words of an outcome or a move are with the item already.
    pub said: Option<super::actions::Comment>,
    /// Those words, as the turn tells them.
    pub chose: Option<String>,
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
    /// Attached to the item when it was made, and sent by Workroom with the item's text (`task_attached`): where the
    /// item has the file already, that is the one meant, also when a step changed it since.
    pub of_item: bool,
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

    /// The turn's words `prompt` with what Workroom tells before them, and the text of the attached files after them.
    /// `persons`: they are the person's own message, and stand below a heading that says so.
    pub fn text_after(&self, prompt: &str, persons: bool) -> String {
        let mut told = combining::with_more(self.preface.clone(), &self.to_combine);
        let mut text = if told.is_empty() || !persons {
            prompt.to_string()
        } else {
            let told = std::mem::take(&mut told);
            format!("[Workroom] {told}\n\n[The person's message]\n\n{prompt}")
        };
        text.push_str(&self.told_again);
        text.push_str(&self.marks_told());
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
        let first = combining::with_more(self.messages.clone(), &told);
        if !first.is_empty() {
            text = format!("[Workroom] {first}\n\n[What started this turn]\n\n{text}");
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
        self.not_an_attempt(task_id, "sent")?;
        self.finish_not_owed(task_id)?;
        // It comes before a command of the item's workflow that waits for its place, which then does not run. Not the
        // news of a folder the person shared (`shares.rs`), which waits for what is under way.
        let mut over = match body["after_turn"] == json!(true) {
            true => None,
            false => self.message_comes_first(task_id, None)?,
        };
        // What they said before, that waited with the command: it goes with this message.
        let first = over.as_mut().and_then(|o| o.said.take());
        let sent = match self.take_message(task_id, body, ask, first) {
            Ok(sent) => sent,
            Err(refused) => {
                if let Some(over) = over {
                    self.command_wait_back(task_id, over);
                }
                return Err(refused);
            }
        };
        if let Some(over) = over {
            self.command_gave_way(task_id, &over);
        }
        self.finish_written_to(task_id);
        Ok(sent)
    }

    fn take_message(
        self: &Arc<Self>,
        task_id: i64,
        body: &Value,
        ask: super::writer::Ask,
        first: Option<(String, Extra)>,
    ) -> R<Value> {
        let text = body["text"].as_str().unwrap_or("").trim().to_string();
        // A past task the person picked goes as its summary, which the server builds (`referred.rs`).
        let (body, referred) = self.with_referred(task_id, body)?;
        let (body, mut marks) = marks::taken_from(body)?;
        self.marks_of_task(task_id, &mut marks)?;
        let body = &body;
        let mut extra = attachments_of(body)?;
        extra.marks = marks;
        let text = match (text.is_empty(), extra.attached(), extra.marks.is_empty()) {
            (false, ..) => text,
            (true, true, _) => "Look at what I attached.".to_string(),
            (true, false, false) => "Look at what I marked.".to_string(),
            (true, false, true) => return Err(no(400, "a follow-up needs text")),
        };
        let (text, mut extra) = match first {
            Some(first) => actions::said_since(first, (text, extra)),
            None => (text, extra),
        };
        extra.after_turn = body["after_turn"] == json!(true);
        // A finished or discarded task takes more work: the message reopens it, and the agent is told how.
        let reopened = self.reopen(task_id, &text)?;
        if let Some(preface) = &reopened {
            extra.preface = preface.clone();
            // That says what to do about files with two versions too.
            if self.combining(task_id) {
                extra.told_combine = Told::Asked;
            }
        }
        let sent = self.goes_or_waits(task_id, text, extra, ask, &referred);
        if let (Err(_), Some(preface)) = (&sent, &reopened) {
            // The task is open all the same, and no later message opens it: the next one tells this.
            self.told_first_stays(task_id, preface);
        }
        sent
    }

    /// Give a message to an agent, or to what the task's step does with one, or keep it where neither can be now.
    fn goes_or_waits(
        self: &Arc<Self>,
        task_id: i64,
        text: String,
        mut extra: Extra,
        ask: super::writer::Ask,
        referred: &[(i64, String)],
    ) -> R<Value> {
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
        // Behind one that was promised to go by itself and has not gone yet, so that they go in the order written, and
        // promised as that one is. Only what the person says: what Workroom asks for goes as soon as it can.
        let behind = ask == super::writer::Ask::Nothing
            && !extra.after_turn
            && self.promised_waits(&task)?;
        // Git can't read the task's folder: the message waits until it can (`copy_unread.rs`). What a button asks for is
        // refused with that instead.
        let asks_folder = ask == super::writer::Ask::Nothing
            && !running
            && task["state"] != TaskState::New
            && self.task_held(task_id).is_none();
        let unread = asks_folder
            .then(|| self.unread_for_turn(&task, ask, "person"))
            .flatten();
        if let Some(unread) = &unread {
            self.say_unread(task_id, unread);
        }
        let unread = unread.is_some();
        // Messages held back after a turn that failed stay held: one written now, with nothing running, goes now.
        if resting || running || restarts || in_line || making || behind || unread {
            // Waiting for the account's reset, the restart, the folder or a command, not for a turn: it goes after that,
            // whatever the item's last turn came to, as the person was told.
            let rest =
                !running && (behind || (resting || restarts || making || unread) && !in_line);
            return self.message_waits(task_id, &text, &extra, rest, referred);
        }
        // Where the step the task is in says what a person's message sets off (`on: comment`), that is what
        // happens with it, and only that.
        if self.flow_comment(task_id, &text, &extra)? {
            self.note_referred(task_id, "person", referred);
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
            referred,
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
        // One that waits after all is kept without the words of a choice, which that other turn may tell.
        let mut with = extra.clone();
        let first = self.with_told_first(task_id, text, &mut with)?;
        let told = self.choice_with_message(task_id, text, &mut with);
        match self.begin_turn_with(sid, text, "person", with) {
            Ok(turn) => {
                self.first_was_told(task_id, turn, &first);
                self.choice_went(task_id, turn, told);
            }
            Err(e) if e.status == 409 && self.running_session(task_id)?.is_some() => {
                return self.message_waits(task_id, text, &extra, false, referred);
            }
            Err(e) => return Err(e),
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
        let mut entry =
            json!({"queued": id, "text": clip_clean(text, 2000), "attachments": extra.shown()});
        extra.count_marks(&mut entry);
        self.happened("person", "prompt.queue", &subject(task_id), entry);
        self.emit(
            task_id,
            0,
            "queue",
            json!({"queued": self.queued(task_id)?}),
        );
        self.note_referred(task_id, "person", referred);
        self.let_go_for_person(task_id);
        // The turn may have ended while this was stored.
        self.send_queued(task_id);
        let mut view = self.task_view(task_id)?;
        view["queued_now"] = json!(id);
        Ok(view)
    }
}

#[cfg(test)]
pub(super) use tests::engine_with_a_task;

#[cfg(test)]
mod tests {
    use super::*;

    /// What a turn that begins is told of files with two versions, and that only having been asked is kept with one that
    /// waits or starts again: any other is told anew.
    #[test]
    fn a_turn_is_told_of_two_versions_by_what_it_is_for_and_what_its_agent_may_do() {
        use crate::engine::{writer::Ask, Access, Engine};
        let told = |by: &str, access, extra: &Extra| Engine::told_of(by, "do it", access, extra);
        let kept = |extra: &Extra| Extra::from_stored(&extra.stored_whole());
        let asks = |ask| Extra {
            ask,
            ..Extra::default()
        };
        for (by, else_) in [
            ("workroom", Told::OnTheWay),
            ("workflow:default/a", Told::OnTheWay),
            ("agent:default/a", Told::OnTheWay),
            ("person", Told::Message),
        ] {
            let of = |extra: &Extra| told(by, Access::Writes, extra);
            assert_eq!(of(&Extra::default()), else_, "{by}");
            assert_eq!(of(&asks(Ask::Combine)), Told::Asked, "{by}");
            // A failed check to mend is no message of the person's own, also where they press the button.
            assert_eq!(of(&asks(Ask::Mend)), Told::OnTheWay, "{by}");
            for told_combine in [Told::OnTheWay, Told::Message, Told::Asked] {
                let mut extra = asks(Ask::Nothing);
                extra.told_combine = told_combine;
                let again = match told_combine {
                    Told::Asked => Told::Asked,
                    _ => else_,
                };
                assert_eq!(of(&kept(&extra)), again, "{by} {told_combine:?}");
            }
            for access in [Access::Reads, Access::Tries] {
                assert_eq!(told(by, access, &Extra::default()), Told::Nothing);
            }
            let command = Engine::told_of(by, "/compact", Access::Writes, &asks(Ask::Combine));
            assert_eq!(command, Told::Nothing, "{by}");
        }
        // A message that Workroom itself starts again at once is still one.
        let message = Extra {
            told_combine: Told::Message,
            ..Extra::default()
        };
        assert_eq!(told("workroom", Access::Writes, &message), Told::Message);
        // So is another agent's, but not a step's turn that one led to.
        crate::engine::acting::with_principal("message:3", || {
            let plain = Extra::default();
            assert_eq!(told("workroom", Access::Writes, &plain), Told::Message);
            let step = told("workflow:default/a", Access::Writes, &plain);
            assert_eq!(step, Told::OnTheWay);
        });
        // Joined in the line before an update of Workroom, the request is `first`, and its words are in the prompt.
        let joined = |ask: &str| Extra::from_stored(&json!({"first": {"ask": ask}})).told_combine;
        assert_eq!(
            [joined("combine"), joined("mend")],
            [Told::Asked, Told::Nothing]
        );
    }

    #[test]
    fn what_is_told_of_two_versions_stands_before_what_the_turn_is_for() {
        let mut extra = Extra {
            to_combine: "Combine a.".into(),
            ..Extra::default()
        };
        let text = "[Workroom] Combine a.\n\n[The person's message]\n\ndo it";
        assert_eq!(extra.text_after("do it", true), text);
        extra.preface = "It is yours now.".into();
        assert!(extra
            .text_after("do it", true)
            .starts_with("[Workroom] It is yours now.\n\nCombine a.\n\n["));
        assert!(!extra.stored_whole().to_string().contains("Combine a."));
        // What is not the person's message is not called so: one heading, whatever is told.
        extra.messages = "From item 5: hello".into();
        assert_eq!(
            extra.text_after("do it", false),
            "[Workroom] From item 5: hello\n\nIt is yours now.\n\nCombine a.\n\n[What started this turn]\n\ndo it"
        );
        let persons = |by: &str, ask| {
            let mut ctx = crate::engine::TurnCtx::for_tests();
            (ctx.by, ctx.extra.ask) = (by.into(), ask);
            ctx.persons_message()
        };
        use crate::engine::writer::Ask;
        assert!(persons("person", Ask::Nothing));
        for (by, ask) in [
            ("person", Ask::Mend),
            ("workroom", Ask::Nothing),
            ("workflow:default/a", Ask::Nothing),
        ] {
            assert!(!persons(by, ask), "{by} {ask:?}");
        }
    }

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

    /// Task 1 at rest in a project whose folder is not there, so that a start is tried and refused.
    pub(in crate::engine) fn engine_with_a_task(dir: &testdir::TestDir) -> Arc<Engine> {
        let e = crate::engine::tests::engine_in(dir, "");
        let facts = crate::consent::Facts::of_agents(&e.agents(), &e.home);
        e.accept_consent(&crate::consent::hash(&facts)).unwrap();
        e.db(|c| {
            c.execute_batch(
                "INSERT INTO folders (id, name, path, base_branch) VALUES (1, 'p', '/nonexistent/p', 'main');
                 INSERT INTO projects (id, name, main_folder, created_ts) VALUES (1, 'p', 1, 1);
                 INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (1, 1, 't', 'p', 'idle', 1);
                 INSERT INTO sessions (id, task_id, role, agent, state, created_ts) VALUES (1, 1, 'author', 'claude', 'idle', 1);",
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
        e
    }

    /// What the person writes goes behind a message that was promised to go by itself, and is promised too. What Workroom
    /// asks for, and its news of a shared folder, does not.
    #[test]
    fn only_what_the_person_says_goes_behind_a_promised_message() {
        use crate::engine::writer::Ask;
        let dir = testdir::TestDir::new("wr", "behind-promised");
        let e = engine_with_a_task(&dir);
        e.db(|c| queue_message(c, 1, "promised", "{}", true))
            .unwrap();
        // The account was reset a moment ago: the promised one waits out the margin, and all else may start.
        let account = e.agent_id(1);
        e.db(|c| {
            db::exec(
                c,
                "INSERT INTO account_rest (account, until, kind, since) VALUES (?1, ?2, 'five_hour', 1)",
                params![account, now() - 1],
            )
        })
        .unwrap();
        let waiting = || {
            let rows = e.db(|c| db::rows(c, "SELECT text, rest FROM queued ORDER BY pos", []));
            let rows = rows.unwrap().into_iter();
            rows.map(|r| format!("{} {}", r["text"].as_str().unwrap(), r["rest"]))
                .collect::<Vec<_>>()
        };
        for ask in [Ask::Mend, Ask::Combine] {
            let refused = e.prompt_for(1, &json!({"text": "asked"}), ask);
            assert!(refused.is_err(), "it was started at once");
        }
        let news = json!({"text": "news", "after_turn": true});
        assert!(e.prompt_or_queue(1, &news).is_err());
        assert_eq!(waiting(), ["promised 1"]);
        e.prompt_or_queue(1, &json!({"text": "theirs"})).unwrap();
        assert_eq!(waiting(), ["promised 1", "theirs 1"]);
    }

    /// An item from outside runs nothing until the person lets it in, whatever was promised.
    #[test]
    fn a_promised_message_starts_nothing_in_an_item_that_was_not_let_in() {
        let dir = testdir::TestDir::new("wr", "promised-not-let-in");
        let e = engine_with_a_task(&dir);
        let waits = |waiting: &str| {
            let flow = json!({ "waiting": waiting }).to_string();
            e.db(|c| db::exec(c, "UPDATE tasks SET flow = ?1", params![flow]))
                .unwrap();
        };
        let add = |rest: bool| {
            e.db(|c| queue_message(c, 1, "m", "{}", rest)).unwrap();
        };
        let left = || {
            e.send_queued(1);
            e.queued(1).unwrap().len()
        };
        add(true);
        waits("held");
        assert_eq!(left(), 1);
        // The same message in an item whose step asked: its start is tried, and refused here for want of a folder.
        waits("asked");
        assert_eq!(left(), 0);
        add(false);
        assert_eq!(left(), 1, "one that was not promised stays");
    }

    /// A promised message goes after the task's cut turn where that starts at the clock's next look, and only there: not
    /// behind one whose account rests until later, nor behind one that was refused and is tried again minutes later.
    #[test]
    fn a_promised_message_waits_only_for_a_cut_turn_that_starts_next() {
        let dir = testdir::TestDir::new("wr", "promised-cut-turn");
        let e = engine_with_a_task(&dir);
        let goes = |why: &str, ahead: i64, tries: i64| {
            let at = crate::clock::clock() + ahead;
            let sql = "INSERT OR REPLACE INTO resume_after_limit (session_id, task_id, at, since, prompt, why, tries) \
                       VALUES (1, 1, ?1, 1, 'p', ?2, ?3)";
            e.db(|c| db::exec(c, sql, params![at, why, tries])).unwrap();
            e.db(|c| db::exec(c, "DELETE FROM queued", [])).unwrap();
            e.db(|c| queue_message(c, 1, "m", "{}", true)).unwrap();
            // Its start is tried, and refused here for want of a folder.
            e.send_queued(1);
            e.queued(1).unwrap().is_empty()
        };
        for why in ["restart", ""] {
            assert!(!goes(why, 0, 0), "{why:?}: the cut turn is next");
            assert!(goes(why, 3600, 0), "{why:?}: its account rests");
            assert!(goes(why, 0, 1), "{why:?}: it was refused");
        }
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
