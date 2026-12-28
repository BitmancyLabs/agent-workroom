//! An agent's notes changed by the person: on its page (add, change, remove, undo), or by approving a suggestion
//! (`suggestions.rs`). Its skills are changed here too, in the same way: "a note" below is either, and what differs
//! between them is in `agent_files/learned.rs`, by [`Kind`].
//!
//! Only the person's own requests come here (`api/routes.rs`). No tool of an agent, no message, no workflow and no
//! coordinator calls anything of this file; `tests/checks/test_agent_notes.py` reads the source for one that does.
//!
//! Each change says what the note said when the person looked at it, and is refused where the file says something else
//! by now: nothing is written over that nobody saw. Each is in the record with all its words, and kept with the file's
//! text before and after (`note_changes`), so that it can be undone.
//!
//! What is to change is kept before the file is touched, and marked as done when the file and the record have it. So a
//! change that Workroom was stopped in the middle of is gone on from at the next start
//! ([`Engine::finish_cut_note_changes`]), and only there. One that fails while Workroom runs is over at once
//! ([`Engine::note_change_failed`]): the person was told so. Either way it is in place as a whole, with the suggestion
//! it came from, or it is not, and then the record says so where it had said it was.
//!
//! Two kinds have no end yet, and are remembered while Workroom runs ([`Unended`]). One is in its file and the record,
//! and the database could not take it: that is tried again before anything is decided, listed or told
//! ([`Engine::keep_note_changes`]). The other was cut, and the start did not find its agent: it is the next start's. The
//! suggestion of either is not decided meanwhile ([`Engine::note_change_ended`]), so that its card says what the file does.
//!
//! Area: Accounts and agents.

use super::agents_page::{places, SAVING_ORG_FILES};
use super::org_files::{inside, FileEntry};
use super::*;
use crate::agent_files::learned::{self, Kind};
use crate::agent_files::{self, notes, skills};
use crate::test_hooks;

/// How many of the latest changes the page is given.
const SHOWN: i64 = 20;

/// The notes, or the skills, of one agent as they are now, looked at under the lock that every change of the settings
/// folder's agents takes ([`SAVING_ORG_FILES`]): the caller holds it.
pub(super) struct Notes {
    pub(super) kind: Kind,
    org: String,
    agent: String,
    life: i64,
    root: PathBuf,
    agents: PathBuf,
    /// The agent as its file says it, or why that cannot be read. Its notes are the person's to change all the same.
    pub(super) named: Result<agent_files::NamedAgent, String>,
    pub(super) all: Vec<notes::Listed>,
}

/// What the person is told of a change that is in place and that the database could not take.
fn not_kept(kind: Kind) -> Refusal {
    let what = kind.word();
    no(
        500,
        format!("The {what} is changed, but Workroom could not write that down"),
    )
}
/// And of one whose agent a start did not find.
const LEFT: &str = "Workroom was stopped while it put this in place, and did not find the agent when it started again. Start Workroom once more: it finishes this then";

/// The changes that have no end yet.
#[derive(Default)]
pub(super) struct Unended {
    /// In place as a whole, by its file and the record; the database does not have it.
    in_place: Vec<Under>,
    /// Cut by a stop, and not looked at by the start since: nobody knows how far it came.
    left: Vec<Under>,
}

/// How a change that failed ended.
enum Failed {
    /// Nothing of it is there.
    Over,
    /// It could not be taken back, so it counts.
    Counts,
    /// The same, and the database could not take that either ([`Unended`]).
    NotKept,
}

/// A change that is under way, as its row of `note_changes` has it.
#[derive(Clone)]
struct Under {
    id: i64,
    /// By which the record's entry of it is known: random, so that no other change ever has it. The row's number is
    /// given again when an older database takes this one's place, and the record goes on.
    mark: String,
    /// The suggestion that is approved with it, 0 for none.
    suggestion: i64,
    kind: Kind,
    note: String,
    agents: PathBuf,
    org: String,
    agent: String,
    /// Which agent of that id it is for (`crate::track`).
    life: i64,
    /// The file's text before and after; none: no file.
    was: Option<String>,
    is_now: Option<String>,
    /// What the record is to say, and its action.
    action: String,
    detail: Value,
    /// Who made it, by their id (`crate::people`): whoever is at hand when it is gone on with, it stays theirs.
    person: String,
}

/// What the record says of a change.
#[derive(Clone, Copy, PartialEq)]
enum Told {
    Nothing,
    Done,
    NotDone,
}

impl Under {
    fn file(&self) -> PathBuf {
        learned::file(self.kind, &self.agents, &self.agent, &self.note)
    }

    fn write_file(&self, text: &str) -> Result<PathBuf, String> {
        let (dir, name) = learned::place(self.kind, &self.agents, &self.agent, &self.note);
        agent_files::write_file(&dir, &name, text)
    }

    fn linked(&self) -> bool {
        learned::linked(self.kind, &self.agents, &self.agent, &self.note).is_some()
    }

    /// Whether the file is this now. One that cannot be read, or is behind a link, is neither what it was nor what it
    /// was to be.
    fn says(&self, text: Option<&str>) -> bool {
        let file = self.file();
        !self.linked()
            && match text {
                Some(text) => learned::read(self.kind, &file).is_ok_and(|now| now == text),
                None => !notes::there(&file),
            }
    }

    /// Whether a file has the note's name, whatever it says; a link is none.
    fn has_file(&self) -> bool {
        let file = self.file();
        !self.linked() && !file.is_symlink() && file.is_file()
    }

    fn remove_file(&self) -> R<()> {
        let file = self.file();
        std::fs::remove_file(&file).map_err(|e| super::org_files::cannot_remove(&file, e))?;
        learned::remove_folders(&self.agents, &self.agent);
        Ok(())
    }

    /// Give the file what it said before the change.
    fn take_back(&self) -> bool {
        match &self.was {
            Some(text) => self.write_file(text).is_ok(),
            None => self.remove_file().is_ok(),
        }
    }
}

/// What a note says: its words, or its file's where they cannot be read as a note.
pub(super) fn says(kind: Kind, n: &notes::Listed) -> String {
    match &n.note {
        Some(note) => note.text.clone(),
        None => learned::read(kind, &n.file).unwrap_or_default(),
    }
}

/// The words of a note's file, as they are shown.
fn words_in(kind: Kind, id: &str, file: &str) -> String {
    learned::parse(kind, id, file).map_or_else(|_| file.to_string(), |n| n.text)
}

/// One change of a note.
pub(super) struct Change<'a> {
    /// The note's name; empty for a new note, which is named after its words. A new skill has one.
    pub(super) note: &'a str,
    /// Its words from now on; none takes it away.
    pub(super) text: Option<&'a str>,
    /// Where it came from: a task (`notes::from_task`), or empty.
    pub(super) task: String,
    pub(super) how: How<'a>,
}

/// How a change came about.
pub(super) struct How<'a> {
    /// The record's action, and more for its detail.
    pub(super) action: &'a str,
    pub(super) detail: Value,
    /// The suggestion that is approved with it, 0 for none.
    pub(super) suggestion: i64,
}

impl Notes {
    fn one(&self, id: &str) -> Option<&notes::Listed> {
        self.all.iter().find(|n| n.id == id)
    }

    /// Which agent of this id it is (`crate::track`).
    pub(super) fn life(&self) -> i64 {
        self.life
    }

    /// What a note says now; none when it is not there. The words of its file, where they cannot be read as a note.
    pub(super) fn says(&self, id: &str) -> Option<String> {
        self.one(id).map(|n| says(self.kind, n))
    }

    /// Whether a new one can have this name. A note is given a free one ([`Notes::name_for`]).
    pub(super) fn free(&self, id: &str) -> R<()> {
        if self.kind == Kind::Note {
            return Ok(());
        }
        skills::name_ok(id).map_err(|why| no(400, why))?;
        match self.one(id) {
            Some(_) => Err(conflict(format!(
                "the agent has a skill {id:?} already: change that one, or take another name"
            ))),
            None => Ok(()),
        }
    }

    pub(super) fn has(&self, text: &str) -> bool {
        self.all
            .iter()
            .filter_map(|n| n.note.as_ref())
            .any(|n| n.text == text)
    }

    /// Whether `text` fits, in place of the note `instead` (empty: beside them all).
    pub(super) fn fits(&self, text: &str, instead: &str) -> Result<(), String> {
        learned::fits(self.kind, &self.all, text, instead)
    }

    /// A free name in the folder.
    pub(super) fn name_for(&self, text: &str) -> String {
        super::org_files::free_id(
            &notes::folder(&self.agents, &self.agent),
            notes::name_of(text),
        )
    }

    fn file(&self, id: &str) -> PathBuf {
        learned::file(self.kind, &self.agents, &self.agent, id)
    }
}

/// The person decided a suggestion that waited. Nothing else writes what became of one; it is here, and not with the
/// suggestions, because an approval is kept in one step with the change of the note.
pub(super) fn decide_suggestion(
    c: &Connection,
    id: i64,
    state: &str,
    note: &str,
    person: &str,
) -> Result<(), String> {
    db::exec(
        c,
        "UPDATE suggestions SET state = ?1, decided_ts = ?2, note = ?3, person_id = ?5 WHERE id = ?4 AND state = 'open'",
        params![state, now(), note, id, person],
    )
    .map(|_| ())
}

/// Today, as a note's file has it.
fn today() -> String {
    jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date()
        .to_string()
}

fn text_in<'a>(body: &'a Value, key: &str) -> &'a str {
    body[key].as_str().unwrap_or("")
}

/// The person looked at something else than what is there now.
pub(super) fn changed_since(kind: Kind, now: Option<&str>) -> Refusal {
    let what = kind.word();
    no(
        409,
        match now {
            // A skill is too long for a line of an answer: its card and its page show it.
            Some(_) if kind == Kind::Skill => format!("this {what} has changed since"),
            Some(now) => format!("this {what} has changed since. It says now: {now}"),
            None => format!("this {what} is not there any more"),
        },
    )
}

impl Engine {
    /// The notes, or the skills, of an agent whose file is there; the caller holds [`SAVING_ORG_FILES`].
    pub(super) fn notes_of(&self, org: &str, agent: &str, kind: Kind) -> R<Notes> {
        self.keep_note_changes();
        let (root, agents) = places(org)?;
        let (file, all) = Some(agent)
            .filter(|id| agent_files::id_ok(id))
            .and_then(|id| agent_files::find_with_learned(&agents, id))
            .ok_or_else(|| not_found("named agent", agent))?;
        Ok(Notes {
            kind,
            org: org.into(),
            agent: agent.into(),
            life: self.life_of(org, &file)?,
            named: file.agent,
            all: all.into_of(kind),
            root,
            agents,
        })
    }

    /// Put a change in place: the file, the record, and what is kept to undo it. The note's name.
    pub(super) fn change_note(&self, of: &Notes, c: Change) -> R<String> {
        let (id, now) = match c.text {
            Some(text) => {
                let id = if c.note.is_empty() {
                    of.name_for(text)
                } else {
                    c.note.to_string()
                };
                of.fits(text, &id).map_err(conflict)?;
                let note = notes::Note {
                    date: today(),
                    task: c.task,
                    text: text.into(),
                };
                // What of a skill's header Workroom does not use stays.
                let was = learned::read(of.kind, &of.file(&id)).ok();
                let file = learned::render(of.kind, &id, &note, was.as_deref()).map_err(|why| {
                    conflict(format!(
                        "the {} {id:?} cannot be written: {why}",
                        of.kind.word()
                    ))
                })?;
                // What is written reads back as the words that were approved, or it is not written.
                if learned::parse(of.kind, &id, &file).as_ref() != Ok(&note) {
                    return Err(no(400, "these words cannot be kept in a file as they are"));
                }
                (id, Some(file))
            }
            None => (c.note.to_string(), None),
        };
        self.put_note(of, &id, now, c.how)?;
        Ok(id)
    }

    /// Give a note's file the text `now` (none: no file).
    fn put_note(&self, of: &Notes, id: &str, now: Option<String>, how: How) -> R<()> {
        let what = of.kind.word();
        if let Some(dir) = learned::linked(of.kind, &of.agents, &of.agent, id) {
            let dir = inside(&of.root, &dir);
            return Err(conflict(format!(
                "{dir}: the folder is a link, and a {what} is not written through one"
            )));
        }
        let file = of.file(id);
        let was = if notes::there(&file) {
            Some(
                learned::read(of.kind, &file)
                    .map_err(|why| conflict(format!("the {what} {id:?}: {why}")))?,
            )
        } else {
            None
        };
        let mut detail = json!({"org": of.org, "agent": of.agent, "note": id, "file": inside(&of.root, &file), "was": was, "text": now});
        if let (Some(d), Some(more)) = (detail.as_object_mut(), how.detail.as_object()) {
            d.extend(more.clone());
        }
        let mark = crate::password::random_hex::<16>().map_err(|why| no(500, why))?;
        detail["note_change"] = json!(mark);
        let person = people::at_hand();
        let change = self.db(|c| {
            db::insert(
                c,
                "INSERT INTO note_changes (org, agent, life, note, was, is_now, how, suggestion, ts, detail, mark, person_id, kind) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![of.org, of.agent, of.life, id, was, now, how.action, how.suggestion, super::now(), detail.to_string(), mark, person, what],
            )
        })?;
        let c = Under {
            id: change,
            mark,
            suggestion: how.suggestion,
            kind: of.kind,
            note: id.into(),
            agents: of.agents.clone(),
            org: of.org.clone(),
            agent: of.agent.clone(),
            life: of.life,
            was,
            is_now: now,
            action: how.action.into(),
            detail,
            person,
        };
        let mut told = Told::Nothing;
        if let Err(e) = self.make_note_change(&c, &mut told) {
            match self.note_change_failed(&c, told) {
                Failed::Over => return Err(e),
                Failed::Counts => {}
                Failed::NotKept => return Err(not_kept(of.kind)),
            }
        }
        // The agent is another version of itself from here on: its record shows the date.
        if let Some(Ok(a)) = agent_files::find(&of.agents, &of.agent).map(|l| l.agent) {
            self.agent_file_now(&of.org, &a);
        }
        Ok(())
    }

    /// The change itself: a file is written before the record has it, and removed after. `told` is what the record says
    /// of it by the end, also when it fails.
    fn make_note_change(&self, c: &Under, told: &mut Told) -> R<()> {
        let entry = FileEntry {
            action: &c.action,
            subject: "agents",
            detail: c.detail.clone(),
        };
        let recorded = match &c.is_now {
            Some(text) => {
                let file = c.write_file(text).map_err(|why| no(500, why))?;
                test_hooks::wait(test_hook!("WORKROOM_TEST_NOTE_WRITTEN_WAITS"));
                self.record_written(&file, c.was.as_deref(), entry)
            }
            None => self.remove_recorded::<PathBuf>(&[], entry, super::org_files::cannot_remove),
        };
        if let Err(e) = recorded {
            // An entry that failed can stand in the record all the same.
            *told = self.note_change_told(c).unwrap_or(Told::Nothing);
            return Err(e);
        }
        *told = Told::Done;
        test_hooks::wait(test_hook!("WORKROOM_TEST_NOTE_RECORDED_WAITS"));
        if c.is_now.is_none() {
            c.remove_file()?;
        }
        test_hooks::wait(test_hook!("WORKROOM_TEST_NOTE_CHANGED_WAITS"));
        self.note_change_done(c)
    }

    /// The file and the record have a change: it counts, and the suggestion it came from is approved with it.
    fn note_change_done(&self, c: &Under) -> R<()> {
        self.db(|db| {
            let tx = db::write_tx(db)?;
            db::exec(
                &tx,
                "UPDATE note_changes SET done = 1 WHERE id = ?1",
                params![c.id],
            )?;
            if c.suggestion != 0 {
                decide_suggestion(&tx, c.suggestion, "approved", &c.note, &c.person)?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))
        })?;
        self.emit(
            0,
            0,
            "state",
            json!({"suggestion": c.suggestion, "org": c.org}),
        );
        Ok(())
    }

    /// A change could not be made, or not be brought to its end: it is over, and nothing goes on with it later. What of
    /// it is there is taken back, and the change is forgotten: the suggestion waits as before, and the record says that
    /// it was not done where it had said it was. Only where the file cannot be taken back is it in place after all, as
    /// a whole.
    fn note_change_failed(&self, c: &Under, told: Told) -> Failed {
        if c.says(c.is_now.as_deref()) && !c.take_back() {
            if told == Told::Nothing {
                self.happened("person", &c.action, "agents", c.detail.clone());
            }
            return match self.note_change_done(c) {
                Ok(()) => Failed::Counts,
                Err(e) => {
                    self.not_kept(c, &e.text);
                    Failed::NotKept
                }
            };
        }
        if told == Told::Done {
            self.happened(
                "workroom",
                match c.kind {
                    Kind::Note => "agent_note.not_done",
                    Kind::Skill => "agent_skill.not_done",
                },
                "agents",
                // It ends what a person began, so it is kept with them.
                json!({"org": c.org, "agent": c.agent, "note": c.note, "change": c.action,
                    "suggestion": c.suggestion, "note_change": c.mark, "principal": "person"}),
            );
        }
        self.forget_note_change(c);
        Failed::Over
    }

    /// A change is in place, and the database could not take it: it is tried again ([`Engine::keep_note_changes`]).
    fn not_kept(&self, c: &Under, why: &str) {
        eprintln!("workroom: a change of an agent's notes is in its file and the record, and not in the database: {why}");
        lock(&self.note_changes).in_place.push(c.clone());
    }

    /// Write down the changes that are in place and that the database could not take before. Called before a suggestion
    /// is decided, and before an agent's notes are listed, changed or told. It writes no file and decides nothing: the
    /// person had approved each, and its file and the record have it.
    pub(super) fn keep_note_changes(&self) {
        let mut unended = lock(&self.note_changes);
        unended
            .in_place
            .retain(|c| self.note_change_done(c).is_err());
    }

    /// Whether a suggestion can be decided: not while its change is in place and the database cannot take that, nor
    /// while a cut one waits for the next start. Where the agent it is for is not there, it can be dismissed all the
    /// same, and the start then takes back what is there of it ([`Engine::finish_cut_note_changes`]).
    pub(super) fn note_change_ended(&self, suggestion: i64) -> R<()> {
        self.keep_note_changes();
        let of = |all: &[Under]| all.iter().find(|c| c.suggestion == suggestion).cloned();
        let (in_place, left) = {
            let unended = lock(&self.note_changes);
            (of(&unended.in_place), of(&unended.left))
        };
        if let Some(c) = in_place {
            return Err(not_kept(c.kind));
        }
        match left {
            Some(c) if self.life_there(&c) == Some(c.life) => Err(conflict(LEFT)),
            _ => Ok(()),
        }
    }

    /// Which agent has the name of a change's agent now; none when its file is not there, or nobody can say.
    fn life_there(&self, c: &Under) -> Option<i64> {
        let file = agent_files::find(&c.agents, &c.agent)?;
        self.life_of(&c.org, &file).ok()
    }

    /// Nothing of it is there: its row goes, and an empty folder that was made for it.
    fn forget_note_change(&self, c: &Under) {
        if !c.linked() {
            learned::remove_folders(&c.agents, &c.agent);
        }
        if let Err(e) =
            self.db(|db| db::exec(db, "DELETE FROM note_changes WHERE id = ?1", params![c.id]))
        {
            // The next start finds that it was not done, and forgets it.
            eprintln!(
                "workroom: a change of an agent's notes that was not made is still kept: {}",
                e.text
            );
        }
    }

    /// At a start, and only then: go on from each change that a stop cut. The person had asked for it, so one whose file
    /// or record has it is brought to its end. One of which nothing is there is forgotten, and so is one that cannot be
    /// finished now either ([`Engine::note_change_failed`]), or whose agent is another one by now. Where the agent's own
    /// file is not there, such as on a disk that is not mounted yet, its notes say nothing: the change is left as it is.
    /// Each is gone on with as what the person who made it does, not whoever starts Workroom.
    pub(super) fn finish_cut_note_changes(&self) {
        let _one = lock(&SAVING_ORG_FILES);
        let Some(root) = crate::orgs::root() else {
            return;
        };
        // `newer`: a later change of the same note was made. This one was over before that, whatever the file says.
        let cut = self.db(|c| {
            db::rows(
                c,
                "SELECT c.id, c.mark, c.kind, c.org, c.agent, c.life, c.note, c.was, c.is_now, c.how, c.suggestion, c.detail, c.person_id, \
                 EXISTS (SELECT 1 FROM note_changes n WHERE n.id > c.id AND n.org = c.org AND n.agent = c.agent AND n.note = c.note AND (n.kind = 'skill') = (c.kind = 'skill')) AS newer, \
                 EXISTS (SELECT 1 FROM suggestions s WHERE s.id = c.suggestion AND s.state = 'dismissed') AS dismissed \
                 FROM note_changes c WHERE c.done = 0 ORDER BY c.id",
                params![],
            )
        });
        for row in cut.unwrap_or_default() {
            let word = |k: &str| row[k].as_str().unwrap_or("").to_string();
            let c = Under {
                id: row["id"].as_i64().unwrap_or(0),
                mark: word("mark"),
                suggestion: row["suggestion"].as_i64().unwrap_or(0),
                kind: Kind::of(&word("kind")),
                note: word("note"),
                agents: crate::orgs::agents_of(&root, &word("org")),
                org: word("org"),
                agent: word("agent"),
                life: row["life"].as_i64().unwrap_or(0),
                was: row["was"].as_str().map(str::to_string),
                is_now: row["is_now"].as_str().map(str::to_string),
                action: word("how"),
                detail: serde_json::from_str(&word("detail")).unwrap_or(json!({})),
                person: people::of(&row).to_string(),
            };
            people::by(people::of(&row), || {
                self.end_cut_note_change(c, row["newer"] == 1, row["dismissed"] == 1)
            });
        }
    }

    /// One of them. `dismissed`: its suggestion was, while the agent was not there.
    fn end_cut_note_change(&self, c: Under, newer: bool, dismissed: bool) {
        let told = match self.life_there(&c) {
            Some(life) if life != c.life => return self.forget_note_change(&c),
            Some(_) => self.note_change_told(&c),
            None => Err(format!("the agent {:?} is not there", c.agent)),
        };
        match told {
            // What is there of it goes. (One that had failed before has nothing there, nor has a removal that the
            // record does not have.)
            Ok(told)
                if dismissed
                    && !newer
                    && (told == Told::Done || told == Told::Nothing && c.is_now.is_some()) =>
            {
                self.note_change_failed(&c, told);
            }
            Ok(told) => self.finish_cut_note_change(&c, told, newer),
            // Nobody can say how far it came: the next start asks again.
            Err(why) => {
                eprintln!("workroom: a change of an agent's notes is not finished: {why}");
                lock(&self.note_changes).left.push(c);
            }
        }
    }

    fn finish_cut_note_change(&self, c: &Under, told: Told, newer: bool) {
        let in_place = match (told, &c.is_now) {
            // A later change went on from it.
            (Told::Done, _) if newer => true,
            (Told::Done, Some(_)) => !c.says(c.was.as_deref()),
            (Told::Done, None) => {
                c.says(None) || c.says(c.was.as_deref()) && c.remove_file().is_ok()
            }
            // It had failed, and only its row could not be taken away then.
            (Told::NotDone, _) => return self.forget_note_change(c),
            (Told::Nothing, _) if newer => return self.forget_note_change(c),
            // The entry comes before a removal: without one nothing was removed.
            (Told::Nothing, None) => return self.forget_note_change(c),
            (Told::Nothing, Some(now)) => {
                // A new note's name was free: a file of that name is this note, also when somebody changed it since.
                if !(c.says(Some(now)) || c.was.is_none() && c.has_file()) {
                    return self.forget_note_change(c);
                }
                self.happened("person", &c.action, "agents", c.detail.clone());
                true
            }
        };
        let kept = if in_place {
            self.note_change_done(c)
        } else {
            Ok(())
        };
        match kept {
            Ok(()) if in_place => {}
            // Its file was changed since: there is nothing to take back, and the change was made.
            Err(e) if !c.says(c.is_now.as_deref()) => self.not_kept(c, &e.text),
            _ => {
                self.note_change_failed(c, Told::Done);
            }
        }
    }

    /// What the record says of a change, with what waits to go into it.
    fn note_change_told(&self, c: &Under) -> Result<Told, String> {
        // What does not wait is in the record already, if it ever happened: so this first.
        let waits = |action: &str| self.recorder.waits(action, "note_change", &c.mark);
        if waits("agent_note.not_done") || waits("agent_skill.not_done") {
            return Ok(Told::NotDone);
        }
        let mut told = if waits(&c.action) {
            Told::Done
        } else {
            Told::Nothing
        };
        let file = match std::fs::File::open(crate::paths::record_file(&self.home)) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(told),
            Err(e) => return Err(format!("the record cannot be read: {e}")),
        };
        for line in BufReader::new(file).split(b'\n') {
            let line = line.map_err(|e| format!("the record cannot be read: {e}"))?;
            let line = String::from_utf8_lossy(&line);
            if !line.contains(&c.mark) {
                continue;
            }
            let entry: Value = serde_json::from_str(&line).unwrap_or_default();
            if entry["detail"]["note_change"] != c.mark.as_str() {
                continue;
            }
            if entry["action"] == "agent_note.not_done" || entry["action"] == "agent_skill.not_done"
            {
                return Ok(Told::NotDone);
            }
            told = Told::Done;
        }
        Ok(told)
    }

    /// The task a note says it came from, as its organization is told it now, and its number where the page can open it.
    /// One that is in another organization by now, with its project, keeps its number alone: its title stays there.
    fn came_from(&self, placed: &Placing, org: &str, from: &str) -> (String, Option<i64>) {
        let named = from.strip_prefix('#').and_then(|t| t.split_once(' '));
        let task = named.and_then(|(id, _)| self.task(id.parse().ok()?).ok());
        let Some(task) = task else {
            return (from.into(), None);
        };
        if placed.of_task(task.id) != Some(org) {
            return (notes::from_task(task.id, ""), None);
        }
        let same = notes::from_task(task.id, &task.title) == from;
        (from.into(), same.then_some(task.id))
    }

    /// `GET /api/orgs/ORG/agents/ID/notes`, or `skills`: each of them, a file that cannot be used with why, and the
    /// latest changes, each with whether it can be undone.
    pub fn agent_notes_view(&self, org: &str, agent: &str, kind: Kind) -> R<Value> {
        let _one = lock(&SAVING_ORG_FILES);
        let of = self.notes_of(org, agent, kind)?;
        let placed = self.placed()?;
        let shown: Vec<Value> = of
            .all
            .iter()
            .map(|n| {
                let note = n.note.clone().unwrap_or_default();
                let (task, task_id) = self.came_from(&placed, org, &note.task);
                json!({
                    "id": n.id, "file": n.file.display().to_string(), "problem": n.problem,
                    "says": of.says(&n.id), "date": note.date, "task": task,
                    // The number, where this Workroom has that task: the page leads to it.
                    "task_id": task_id,
                    // What is in its header or its folder that Workroom does not use.
                    "unused": n.unused,
                })
            })
            .collect();
        let changes = self.db(|c| {
            db::rows(
                c,
                "SELECT id, note, was, is_now, how, suggestion, ts FROM note_changes \
                 WHERE org = ?1 AND agent = ?2 AND life = ?3 AND done = 1 AND (kind = 'skill') = (?5 = 'skill') \
                 ORDER BY id DESC LIMIT ?4",
                params![org, agent, of.life, SHOWN, kind.word()],
            )
        })?;
        let changes: Vec<Value> = changes
            .into_iter()
            .map(|mut c| {
                let id = c["note"].as_str().unwrap_or("").to_string();
                let words = |v: &Value| v.as_str().map(|text| words_in(kind, &id, text));
                let file = of.file(&id);
                c["can_undo"] = json!(self.undoes(&of, &c, &file).is_ok());
                c["was"] = json!(words(&c["was"]));
                c["is_now"] = json!(words(&c["is_now"]));
                c
            })
            .collect();
        let (length, most, most_one) = match kind {
            Kind::Note => (notes::length(&of.all), notes::MAX_ALL, notes::MAX_NOTE),
            Kind::Skill => (of.all.len(), skills::MAX_SKILLS, skills::MAX_TEXT),
        };
        Ok(json!({
            kind.many(): shown, "changes": changes, "length": length, "most": most, "most_note": most_one,
        }))
    }

    /// Whether a change can be undone: the note's file is still what the change left.
    fn undoes(&self, of: &Notes, change: &Value, file: &Path) -> R<()> {
        let there = notes::there(file).then(|| learned::read(of.kind, file).unwrap_or_default());
        if there.as_deref() != change["is_now"].as_str() {
            return Err(conflict(format!(
                "the {} has changed again since, so this change cannot be undone",
                of.kind.word()
            )));
        }
        let id = change["note"].as_str().unwrap_or("");
        let was = change["was"].as_str();
        if let Some(Ok(note)) = was.map(|text| learned::parse(of.kind, id, text)) {
            of.fits(&note.text, id).map_err(conflict)?;
        }
        Ok(())
    }

    /// `POST …/notes` or `…/skills`: one of the person's own. A skill is named (`name`). With `file`, a whole SKILL.md,
    /// in place of them, a skill's only answers what that file says, for the page to fill its fields: nothing is saved.
    pub fn add_agent_note(&self, org: &str, agent: &str, kind: Kind, body: &Value) -> R<Value> {
        if let (Kind::Skill, Some(file)) = (kind, body["file"].as_str()) {
            let (name, text, unused) = skills::pasted(file).map_err(|why| no(400, why))?;
            return Ok(json!({"name": name, "text": text, "unused": unused}));
        }
        let text = learned::words(kind, text_in(body, "text")).map_err(|why| no(400, why))?;
        let name = match kind {
            Kind::Note => "",
            Kind::Skill => text_in(body, "name"),
        };
        let _one = lock(&SAVING_ORG_FILES);
        let of = self.notes_of(org, agent, kind)?;
        of.free(name)?;
        if of.has(&text) {
            let what = kind.word();
            return Err(conflict(format!("the agent has this {what} already")));
        }
        let id = self.change_note(
            &of,
            Change {
                note: name,
                text: Some(&text),
                task: String::new(),
                how: How {
                    action: match kind {
                        Kind::Note => "agent_note.add",
                        Kind::Skill => "agent_skill.add",
                    },
                    detail: json!({}),
                    suggestion: 0,
                },
            },
        )?;
        Ok(json!({"ok": true, kind.word(): id}))
    }

    /// `POST …/notes/NOTE`: other words for a note (`text`); `was` is what the person saw.
    pub fn change_agent_note(
        &self,
        org: &str,
        agent: &str,
        kind: Kind,
        note: &str,
        body: &Value,
    ) -> R<Value> {
        let text = learned::words(kind, text_in(body, "text")).map_err(|why| no(400, why))?;
        let _one = lock(&SAVING_ORG_FILES);
        let of = self.notes_of(org, agent, kind)?;
        self.seen_as_it_is(&of, note, body)?;
        if of.says(note).as_deref() == Some(&text) {
            return Ok(json!({"ok": true, "same": true}));
        }
        // It still came from the task it came from.
        let task = of
            .one(note)
            .and_then(|n| n.note.as_ref())
            .map_or_else(String::new, |n| n.task.clone());
        let (task, _) = self.came_from(&self.placed()?, org, &task);
        self.change_note(
            &of,
            Change {
                note,
                text: Some(&text),
                task,
                how: How {
                    action: match kind {
                        Kind::Note => "agent_note.change",
                        Kind::Skill => "agent_skill.change",
                    },
                    detail: json!({}),
                    suggestion: 0,
                },
            },
        )?;
        Ok(json!({"ok": true}))
    }

    /// `POST …/notes/NOTE/remove`; `was` is what the person saw.
    pub fn remove_agent_note(
        &self,
        org: &str,
        agent: &str,
        kind: Kind,
        note: &str,
        body: &Value,
    ) -> R<Value> {
        let _one = lock(&SAVING_ORG_FILES);
        let of = self.notes_of(org, agent, kind)?;
        self.seen_as_it_is(&of, note, body)?;
        self.change_note(
            &of,
            Change {
                note,
                text: None,
                task: String::new(),
                how: How {
                    action: match kind {
                        Kind::Note => "agent_note.remove",
                        Kind::Skill => "agent_skill.remove",
                    },
                    detail: json!({}),
                    suggestion: 0,
                },
            },
        )?;
        Ok(json!({"ok": true}))
    }

    /// The note is there and says what the person was shown (`was`).
    fn seen_as_it_is(&self, of: &Notes, note: &str, body: &Value) -> R<()> {
        let what = of.kind.word();
        let says = of.says(note).ok_or_else(|| not_found(what, note))?;
        match body["was"].as_str() {
            Some(was) if was == says => Ok(()),
            Some(_) => Err(changed_since(of.kind, Some(&says))),
            None => Err(no(
                400,
                format!("was is what the {what} said when you looked at it"),
            )),
        }
    }

    /// `POST …/note-changes/N/undo`: the note is again what it was before that change. It is a change itself.
    pub fn undo_agent_note(&self, org: &str, agent: &str, change: i64) -> R<Value> {
        let _one = lock(&SAVING_ORG_FILES);
        self.keep_note_changes();
        let c = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT kind, life, note, was, is_now FROM note_changes WHERE id = ?1 AND org = ?2 AND agent = ?3 AND done = 1",
                    params![change, org, agent],
                )
            })?
            .unwrap_or_default();
        let kind = Kind::of(c["kind"].as_str().unwrap_or(""));
        let of = self.notes_of(org, agent, kind)?;
        if c["life"].as_i64() != Some(of.life) {
            return Err(not_found("change", change));
        }
        let id = c["note"].as_str().unwrap_or("");
        self.undoes(&of, &c, &of.file(id))?;
        let was = c["was"].as_str().map(str::to_string);
        let how = How {
            action: match kind {
                Kind::Note => "agent_note.undo",
                Kind::Skill => "agent_skill.undo",
            },
            detail: json!({"change": change}),
            suggestion: 0,
        };
        self.put_note(&of, id, was, how)?;
        Ok(json!({"ok": true}))
    }
}
