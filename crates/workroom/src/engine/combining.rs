//! Two versions of a task's files, brought together by an Update and not made one yet: who is told of them, and in which
//! words.
//!
//! **The rule**, held where a turn begins (`turn/begin.rs`): while a combining is under way in the task's copy, or in
//! its copy of another project, every turn whose agent may write is told of it, before what the turn is for. Only git
//! says whether one is under way, so nothing is carried from one waiting turn to the next. The request that an Update
//! makes (`Ask::Combine`) has the words already; a start of a step that waits behind it takes its place
//! (`turn_line.rs`), and one turn does both.
//!
//! What a turn was told decides what its end may settle: [`Told`]. One that a message started is told in short, and may
//! leave them as they are; while it does, nothing that its step says follows a turn is carried out (`flow_turn_end`).
//!
//! Area: Finish.

use super::parts_update::PartsUpdated;
use super::versions::{TwoVersions, SHOWN_AS};
use super::*;

/// What a turn's agent was told of files with two versions, as `turns.told_combine` has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Told {
    /// Nothing: the turn may settle none.
    #[default]
    Nothing = 0,
    /// To combine them, in the words it was started with: a file without marks counts as settled, also where the agent
    /// left it alone.
    Asked = 1,
    /// The same request, or it would have been, ahead of a step's part. It settles what [`Told::Asked`] does; that it is
    /// kept apart says that its own words do not ask (it is told anew when it starts again), and who combines now.
    OnTheWay = 2,
    /// In short, with a message that started the turn, a person's or another agent's: it is asked for something else, may
    /// leave them as they are, and settles only files it changed itself.
    Message = 3,
}

/// What an agent is told as its turn begins, and of which files.
pub(super) struct OnTheWay {
    pub words: String,
    pub files: Vec<String>,
}

impl OnTheWay {
    /// The note of it in the conversation: `who` begins the turn.
    pub fn note(&self, who: &str, told: Told) -> Value {
        let files = self.files.join(", ");
        let why = format!("Newer work of the project changed files of this task too, and two versions are not combined yet: {files}");
        if told == Told::Message {
            return json!({"text": format!("{why}. {who} was told so, and need not combine them for this message.")});
        }
        json!({"text": format!("{why}. {who} was told so, and combines them first, in this same turn."),
            "combine": self.files, "begun": true})
    }
}

impl TurnCtx {
    /// Whether the turn's words are a message of the person's own: not a step's prompt, another agent's message, or what
    /// Workroom asks for, also where the person's button sent it.
    pub(super) fn persons_message(&self) -> bool {
        self.by == "person" && self.extra.ask == writer::Ask::Nothing
    }
}

impl Engine {
    /// Whether two versions wait to be made one in a copy of the task's. Asked at every turn: it starts no git program.
    pub(super) fn combining(&self, task_id: i64) -> bool {
        let there = |t: &Value| worktree::merging(Path::new(t["worktree"].as_str().unwrap_or("")));
        self.row("tasks", task_id).is_ok_and(|t| there(&t))
            || self
                .parts_of(task_id)
                .is_ok_and(|parts| parts.iter().any(there))
    }

    /// What a turn that begins now is told of, as far as that hangs on the turn alone.
    pub(super) fn told_of(by: &str, text: &str, access: Access, extra: &composer::Extra) -> Told {
        // Another agent's starts the turn as Workroom's, and is what set it off.
        let message = || {
            by == "person"
                || extra.told_combine == Told::Message
                || by == "workroom"
                    && acting::acting_for().is_some_and(|p| p.starts_with("message:"))
        };
        // A command of the agent's own (`/compact`) takes any words with it as its own.
        if access.keeps_nothing() || rest::is_agent_command(text) {
            Told::Nothing
        } else if extra.ask == writer::Ask::Combine || extra.told_combine == Told::Asked {
            Told::Asked
        } else if extra.ask == writer::Ask::Nothing && message() {
            Told::Message
        } else {
            Told::OnTheWay
        }
    }

    /// What the agent of a turn that is for something else is told now, with each version put where it can read it:
    /// nothing where no combining is under way, or only the person's choice is left of it.
    pub(super) fn told_on_the_way(&self, task_id: i64, told: Told) -> R<Option<OnTheWay>> {
        if !matches!(told, Told::OnTheWay | Told::Message) || !self.combining(task_id) {
            return Ok(None);
        }
        let failed = |e: String| no(500, e);
        let task = self.counted(self.row("tasks", task_id)?);
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let (mut files, mut open) = (Vec::new(), Vec::new());
        if worktree::merging(wt) {
            files = worktree::unmerged(wt).map_err(failed)?;
            open = self.open_versions(&task, &project).map_err(failed)?;
        }
        let look = open.iter().any(|t| self.asked_to_look(task_id, t));
        let persons = |t: &TwoVersions| !t.for_the_agent() && !(look && t.can_be_looked_for());
        files.retain(|f| !open.iter().any(|t| t.file == *f && persons(t)));
        let parts = self.parts_under_way(task_id)?;
        if files.is_empty() && parts.clashes.is_empty() {
            return Ok(None);
        }
        let words = self.words_to_combine(&task, &project, &files, &open, (true, look), &parts)?;
        files.extend(parts.files());
        let words = if told == Told::Message {
            format!(
                "Newer work of the project was brought into this task, and these files have two versions that are not \
                 combined yet: {}. You need not combine them for this message, but where you change one of them, make it \
                 one file that keeps what both sides meant: both are marked in it, or, where it has no marks{}, each version \
                 is in {}/{SHOWN_AS}, read-only.",
                files.join(", "),
                // Those of another project's copy are not put there.
                if parts.clashes.is_empty() { "" } else { " and is of the task's own project" },
                shares::SHARE_ROOT
            )
        } else {
            with_more(
                words,
                "All that is said here is about making those files one each. Do that first, and then go on in this same turn \
                 with what started it, which follows and may change other files.",
            )
        };
        Ok(Some(OnTheWay { words, files }))
    }

    /// The words that ask an agent to combine what an update brought together, the one source of them, with each version
    /// of a file without marks put where it can read it. `files` are those of the task's own project, `open` those of
    /// them that have no marks to show it. `again`: it was asked before. `look`: as in [`Engine::told_of_versions`].
    pub(super) fn words_to_combine(
        &self,
        task: &Value,
        project: &Value,
        files: &[String],
        open: &[TwoVersions],
        (again, look): (bool, bool),
        parts: &PartsUpdated,
    ) -> R<String> {
        let failed = |e: String| no(500, e);
        let task_id = task["id"].as_i64().unwrap_or(0);
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let mut marked = tasks::without(files.to_vec(), open);
        // Files with no mark left that no turn which ended well combined: the turn at them was cut, or failed.
        let mut unsure = Vec::new();
        if again && !marked.is_empty() {
            let still = worktree::still_marked(wt).map_err(failed)?;
            (marked, unsure) = marked.into_iter().partition(|f| still.contains(f));
        }
        let whole = self
            .unsure_versions(task, project, &unsure)
            .map_err(failed)?;
        // All in one go: what was put there before is cleared.
        self.put_versions(task, &[open, &whole[..]].concat(), look)
            .map_err(failed)?;
        if files.is_empty() {
            return Ok(parts.told());
        }
        let mut told = vec![
            Self::told_of_unsure(&whole),
            Self::told_of_versions(wt, open, look),
        ];
        told.retain(|t| !t.is_empty());
        let unmarked = told.join("\n\n");
        let mut git =
            "Do not run git: Workroom concludes the merge when your turn ends.".to_string();
        let mut base = project.base_branch().to_string();
        if again && self.joins_online(project, wt) {
            git.push_str(
                " Your task was finished, and is taken up again only for this: its branch has all work that was finished \
                 here, yours too, and what comes in is the version of the project that others made online meanwhile.",
            );
            base.push_str(", as it is online now,");
        }
        let not_yet = if again {
            "it is not concluded yet: "
        } else {
            ""
        };
        let opening = finish_combine::COMBINE_OPENING;
        let due = self.due_told(task_id);
        let text = if marked.is_empty() {
            format!(
                "{opening}{base} into your task's branch, and {not_yet}some files have two versions. {git}{due}\n\n{unmarked}"
            )
        } else {
            format!(
                "{opening}{base} into your task's branch, and {not_yet}these files have conflicts: {}.\n\
                 In each of them both sides are marked with lines that start with <<<<<<<, ======= and >>>>>>>. Resolve every \
                 conflict so that the result keeps what both sides meant, remove every marker line, and change nothing else. \
                 Make a file that a build writes again with that build, from the combined sources, rather than by hand. \
                 {git}{due}{}{}{unmarked}",
                marked.join(", "),
                self.told_of_parts(task, project, &marked),
                if unmarked.is_empty() { "" } else { "\n\n" },
            )
        };
        Ok(with_more(text, &parts.told()))
    }
}

/// `text`, and then `more`, where there is any of either.
pub(super) fn with_more(text: String, more: &str) -> String {
    if text.is_empty() || more.is_empty() {
        text + more
    } else {
        format!("{text}\n\n{more}")
    }
}

/// The files of the merge in the copy `wt`, the task's own or that of another project, that stay open at the end of a turn
/// which was `told` that much: those with a line of the marks, and, where a message started it, those it did not touch.
/// All of them where it `concludes` nothing. None where no merge is under way.
pub(super) fn stays_open(
    wt: &Path,
    told: Told,
    concludes: bool,
    touched: &[&[String]],
) -> Result<Vec<String>, String> {
    if !worktree::merging(wt) {
        return Ok(Vec::new());
    }
    if concludes && told != Told::Message {
        return worktree::still_marked(wt);
    }
    let mut open = worktree::unmerged(wt)?;
    if concludes {
        let marked = worktree::still_marked(wt)?;
        open.retain(|f| marked.contains(f) || !touched.iter().any(|t| t.contains(f)));
    }
    Ok(open)
}
