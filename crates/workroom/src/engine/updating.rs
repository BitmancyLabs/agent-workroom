//! An Update: a task is brought up to the newest files of its project, by the person's press, by the line of finished
//! work or by its agent's own tool. What waits for a turn to end is in `update_waits.rs`.
//!
//! [`Engine::update_now`] is the list of its steps. What is brought in comes first, with the task's start held
//! ([`Engine::bring_in`]): the merge that an update before left open (`updating/left_open.rs`), or a new one
//! (`updating/merge.rs`) and what it came to (`updating/outcome.rs`). Then, with nothing held, its agent is asked where
//! something is left for it (`updating/ask.rs`). Whether the update can go now, and who is asked, is in `tasks.rs`.
//!
//! Area: Finish.

use super::*;

mod ask;
mod left_open;
mod merge;
mod outcome;

/// An update as it was asked for.
struct Asked<'a> {
    task_id: i64,
    by: &'a str,
    /// The person wants its agent to look where the text of a removed file belongs that Workroom found nowhere.
    look: bool,
    /// Set when the command that writes the project's made files ran.
    ran: &'a Cell<bool>,
}

impl Asked<'_> {
    /// Whether its agent can do something about a file that has no marks: else the person is asked at once.
    fn for_the_agent(&self, t: &versions::TwoVersions) -> bool {
        t.for_the_agent() || (self.look && t.can_be_looked_for())
    }
}

/// The task at rest that is brought up to date, as it was when that began, and its project.
struct Resting<'a> {
    asked: &'a Asked<'a>,
    task: &'a Value,
    project: &'a Value,
    wt: &'a Path,
}

impl<'a> Resting<'a> {
    fn each(&self) -> (&'a Asked<'a>, &'a Value, &'a Value, &'a Path) {
        (self.asked, self.task, self.project, self.wt)
    }
}

/// What bringing in the newest files came to.
enum Brought {
    /// The task is done with: its view, for the caller.
    Done(Value),
    /// Its agent is to be asked.
    Ask(ToCombine),
}

/// What is found on the way, for its agent and for the conversation.
#[derive(Default)]
struct ToCombine {
    /// The files.
    files: Vec<String>,
    /// What the agent is asked to do about them (`combining.rs`).
    text: String,
    /// What it is asked instead, where only the command that writes the made files did not work.
    ask_instead: Option<String>,
    /// Files with two versions and no marks in them.
    open: Vec<versions::TwoVersions>,
    /// Who changed the files too, or what is left of them, as the conversation says it.
    who: String,
    /// The other projects the task changes too (`parts_update.rs`).
    parts: parts_update::PartsUpdated,
}

impl ToCombine {
    /// Only the files of the other projects are left to combine.
    fn of_the_parts(mut self) -> R<Brought> {
        self.text = self.parts.told();
        Ok(Brought::Ask(self))
    }
}

impl Engine {
    /// Bring the base branch into the task's branch, in the task's worktree. Where both changed the same lines
    /// the author is asked to resolve it, and the commit at the end of that turn concludes the merge. Asked for again
    /// while such a merge is not concluded (the turn failed, or left a file with both sides marked), the author is
    /// asked again.
    /// `look`: the person wants its agent to look where the text of a removed file belongs that Workroom found nowhere.
    pub fn update(self: &Arc<Self>, task_id: i64, look: bool) -> R<Value> {
        let updated = self.update_and_look(task_id, "person", look)?;
        // What it was sent back out of the line of finished work for is seen to now.
        self.finish_updated(task_id);
        self.update_is_through(task_id);
        Ok(updated)
    }

    /// An update was made, or its last file was settled, as the person asked: the workflow looks at the item again where
    /// it waits for that (`actions/after_update.rs`).
    pub(super) fn update_is_through(&self, task_id: i64) {
        if self
            .row("tasks", task_id)
            .is_ok_and(|t| update_waits::holds_an_outcome(&t))
        {
            self.after_making(task_id);
        }
    }

    /// [`Engine::update`], asked for by `by`: the person, or the task's agent (`bring_in_newest`).
    pub(super) fn update_by(self: &Arc<Self>, task_id: i64, by: &str) -> R<Value> {
        self.update_and_look(task_id, by, false)
    }

    fn update_and_look(self: &Arc<Self>, task_id: i64, by: &str, look: bool) -> R<Value> {
        let ran = std::cell::Cell::new(false);
        let done = self.update_now(task_id, by, look, &ran);
        if ran.get() {
            self.after_making(task_id);
        }
        // It may have asked the person with no turn, whose end would tell the bell.
        self.notice_choice_at_rest(task_id);
        done
    }

    /// [`Engine::update_by`]. `ran` is set when the command that writes the project's made files ran.
    fn update_now(
        self: &Arc<Self>,
        task_id: i64,
        by: &str,
        look: bool,
        ran: &std::cell::Cell<bool>,
    ) -> R<Value> {
        self.not_for_a_chat(task_id, "update from")?;
        self.not_an_attempt(task_id, "updated")?;
        // Before the merge: an update with conflicts starts the author, and a refusal after the merge would leave
        // the worktree in a merge nobody concludes.
        self.require_consent()?;
        let asked = Asked {
            task_id,
            by,
            look,
            ran,
        };
        // The task's start is held in there and nowhere after it: the agent's own start takes it again.
        let found = match self.bring_in(&asked)? {
            Brought::Done(view) => return Ok(view),
            Brought::Ask(found) => found,
        };
        if self.called_off(&asked) {
            self.tell(
                task_id,
                0,
                &format!("{}. Its agent was not asked to combine the two: press Update when you want that.", found.who),
            );
            return self.task_view(task_id);
        }
        let (agent, started) = self.ask_to_combine(&asked, &found)?;
        self.say_who_combines(task_id, found, &agent, &started);
        started?;
        self.task_view(task_id)
    }

    /// For the line of finished work: the person may take the task out of it, or stop it, at any time before its
    /// agent begins.
    fn called_off(&self, asked: &Asked) -> bool {
        asked.by == finish_combine::FOR_THE_LINE && !self.finish_combining(asked.task_id)
    }

    /// Bring the newest files in, or go on with what an update before brought in. The task's start is held from the first
    /// line to the end, on every way out; only `made_at_update` lets it go for a while.
    fn bring_in(self: &Arc<Self>, asked: &Asked) -> R<Brought> {
        let task_id = asked.task_id;
        let one_at_a_time = self.starting.of(task_id);
        if self.called_off(asked) {
            return self.task_view(task_id).map(Brought::Done);
        }
        let task = self.counted(self.row("tasks", task_id)?);
        if let Some(view) = self.update_cannot_go_now(task_id, &task, asked.by)? {
            return Ok(Brought::Done(view));
        }
        // Asked for now, it no longer waits.
        self.update_is_asked_now(task_id);
        self.needs_its_copies(&task, asked.by)?;
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_UPDATE_HOLD"));
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let found = ToCombine {
            parts: self.update_parts(task_id, asked.by)?,
            ..Default::default()
        };
        let resting = Resting {
            asked,
            task: &task,
            project: &project,
            wt,
        };
        if worktree::merge_head(wt).is_some() {
            self.go_on_with_the_open_merge(&resting, found)
        } else {
            self.merge_the_newest(&resting, one_at_a_time, found)
        }
    }
}
