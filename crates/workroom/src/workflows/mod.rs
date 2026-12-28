//! Workflows: the steps a work item goes through, made by the person and kept as one YAML file each, in the
//! `workflows/` folder of an organization (`orgs.rs`). The format is in `docs/workflows.md`, and as a JSON Schema
//! in `docs/workflow.schema.json`.
//!
//! ```text
//! workflows/
//!   default.yaml         the workflow a new task of this organization gets, when there is one
//!   build-and-check.yaml
//!   .layout/
//!     build-and-check.json   where the person put each box on a canvas; never read for anything else
//! ```
//!
//! A workflow is a small status machine: steps, each in one of five categories, and the words that lead from one
//! step to another. Workroom has no steps of its own to add: no review, no check and no approval is in a
//! workflow unless its file says so. With no file at all there is the built-in workflow `simple`, whose steps
//! follow what a person does with a task today.
//!
//! What this file promises:
//!
//! - **A file is used whole or not at all.** A key that is not known, a step that is named and not there, a value
//!   of the wrong kind: each is said with its line, and the workflow is not used. Other workflows of the
//!   organization still load.
//! - **A workflow file holds nothing of the machine and widens nothing.** Its keys are a closed set, none for a
//!   sign-in, a rule, the network or a folder. A step names an agent by the id of a named agent of the same
//!   organization, and a prompt by a path that stays inside the organization's folder.
//! - **One that is for a workspace** (`workspace: ID`) may name that workspace's agents beside everybody's; one that says
//!   none may name only everybody's, since any project may use it. Who may use it is `engine/for_project.rs`.
//! - **A command is a list of words**, never a line for a shell, and nothing is filled into it.
//! - **The layout is not the workflow.** The side file may be deleted, or be wrong, and nothing changes but
//!   where the boxes are drawn.
//!
//! What it does not do: run anything. This file reads, checks and writes workflows, and holds the rules that
//! need no engine: how an outcome word is read (`outcome_of_message`, `follow`), and the limits on what runs by
//! itself. `engine/workflows.rs` puts tasks on them and moves them by a person's hand; `engine/actions/`
//! carries out their triggers and actions.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use serde_json::{json, Map, Value};

pub use crate::names::word_ok;
use crate::yaml::{self, Entry, Item, Node};
use crate::{agent_files, orgs, workspaces};

// The parts of the module, whose items are named as the module's own.
mod files;
pub use files::*;
mod layout;
pub use layout::*;
mod parse;
pub use parse::*;
/// The one version of the file this program reads.
pub const SCHEMA: i64 = 1;
/// The built-in workflow: what a task gets where no file says otherwise. No file may have this name.
pub const BUILTIN: &str = "simple";
/// The file of an organization that its new tasks get, when it is there (`default.yaml`).
pub const ORG_DEFAULT: &str = "default";
/// The five kinds of step, in the order a board shows them (`category_rank`; inside one, the file's order). `done` and `stopped` are final.
pub const CATEGORIES: [&str; 5] = ["backlog", "active", "waiting", "done", "stopped"];
/// The keys a workflow file may have.
pub const KEYS: [&str; 9] = [
    "schema",
    "id",
    "name",
    "about",
    "workspace",
    "start",
    "stop_new_when_waiting",
    "steps",
    "schedules",
];
/// What a schedule may say.
pub const SCHEDULE_KEYS: [&str; 9] = [
    "id", "cron", "tz", "title", "prompt", "project", "agent", "overlap", "step",
];
/// What a schedule does when the item it made last has not ended: `skip` this time, or `allow` a second one.
pub const OVERLAPS: [&str; 2] = ["skip", "allow"];
pub const MAX_SCHEDULES: usize = 20;
/// The keys a step may have.
pub const STEP_KEYS: [&str; 21] = [
    "id",
    "name",
    "about",
    "category",
    "agent",
    "prompt",
    "access",
    "conversation",
    "show",
    "beside",
    "stop_rest_on",
    "independent_of",
    "max_items",
    "max_visits",
    "on_cap",
    "stall_after",
    "on_stall",
    "ask_again",
    "manual",
    "on",
    "outcomes",
];
/// What an agent that is started while an item is in a step may do with the item's work: change it (`write`),
/// only read it (`read`), or try things in a copy of it that is thrown away (`try`). What each means for a turn is in
/// `engine/access.rs`.
pub const ACCESS: [&str; 3] = [ACCESS_WRITE, ACCESS_READ, ACCESS_TRY];
pub const ACCESS_WRITE: &str = "write";
pub const ACCESS_READ: &str = "read";
pub const ACCESS_TRY: &str = "try";
/// How an agent that is started in a step begins: in its own conversation about the item where it has one still
/// (`own`), or in a new one each time (`new`).
pub const CONVERSATIONS: [&str; 2] = ["own", CONVERSATION_NEW];
pub const CONVERSATION_NEW: &str = "new";
/// What a step can have added to what its agent is told: the change on the item's branch against its base, the
/// last message of the agent that worked on the item before, the end of the last command's output, how the project's
/// check stands for the work as it is, the last note of each step, and what the step's own last turn said with what
/// changed in the work since.
pub const SHOWS: [&str; 6] = [
    "diff",
    "last_message",
    "command_output",
    "check",
    "notes",
    "since_last",
];
/// What may go on beside a step's agent while it reads the item's work: the project's own check, of the same commit, or
/// its quick check of the same work. One of the two.
pub const BESIDE: [&str; 2] = CHECK_ACTIONS;
/// The actions by which an item waits in its step for one of the project's two checks.
pub const CHECK_ACTIONS: [&str; 2] = [RUN_CHECK, RUN_QUICK_CHECK];
pub const RUN_CHECK: &str = "run_check";
pub const RUN_QUICK_CHECK: &str = "run_quick_check";
/// What a step's actions may hang on.
pub const TRIGGERS: [&str; 5] = ["enter", "turn_end", "comment", "children_done", "unblocked"];
/// The actions that are one word.
pub const PLAIN_ACTIONS: [&str; 5] = [
    "start_agent",
    "use_outcome",
    "wait_for_person",
    RUN_CHECK,
    RUN_QUICK_CHECK,
];
/// The actions that take a value.
pub const VALUE_ACTIONS: [&str; 3] = ["move_to", "run_command", "create_items"];
/// The highest `max_items` of a step and `stop_new_when_waiting` of a workflow. Neither has a default: a file that
/// does not say one has no such limit (`engine/actions/room.rs`).
pub const MAX_ITEMS_LIMIT: i64 = 100;
/// How often an item may come into a step, where the step does not say.
pub const DEFAULT_MAX_VISITS: i64 = 3;
pub const MAX_VISITS: i64 = 50;
/// How often a step's agent is asked once more for its outcome, in one visit, when its turn reported none the step
/// can follow, where the step does not say (`ask_again`); and the most a step may say.
pub const DEFAULT_ASK_AGAIN: i64 = 1;
pub const MAX_ASK_AGAIN: i64 = 3;
/// How long a command may run, in seconds, where it does not say; and the longest it may say.
pub const DEFAULT_TIMEOUT: i64 = 600;
pub const MAX_TIMEOUT: i64 = 24 * 3600;
/// The longest workflow file.
pub const MAX_TEXT: usize = 64 << 10;
/// How many moves a workflow may make on one item by itself, over the item's whole life. Then it stops and the
/// item waits for the person.
pub const MAX_AUTO_MOVES: i64 = 100;
/// How many moves may follow one another with no turn of an agent between them.
pub const MAX_CHAIN: usize = 20;
/// How many items one `create_items` action may make, and how many one item may have made in all.
pub const MAX_ITEMS_PER_ACTION: usize = 20;
pub const MAX_CHILDREN: i64 = 50;
/// How deep made items go: an item, the items it made, and the items those made. The last make none.
pub const MAX_ITEM_DEPTH: i64 = 2;
/// What a line that reports an outcome starts with.
pub const OUTCOME_LINE: &str = "OUTCOME: ";
/// The words a command's end is reported with.
pub const COMMAND_OK: &str = "ok";
pub const COMMAND_FAILED: &str = "failed";
/// The word for a project's check that could not run, or is not known to have passed (`run_check`), beside `ok` and
/// `failed`.
pub const CHECK_NOT_RUN: &str = "not-run";
/// The word for work that was combined with newer work of the project when the person had finished it.
pub const COMBINED: &str = "combined";
/// The words of the project's quick check (`run_quick_check`), beside `not-run`. The first is none that a check which
/// passed has: it says no more than that nothing was found in what the quick check looked at.
pub const QUICK_NOTHING: &str = "nothing-found";
pub const QUICK_FOUND: &str = "found";

/// The words that only the check of this action reports: the one with which the agent's own word leads, the one that
/// says what is wrong, and that of a check that says nothing of the work.
pub fn check_words(action: &str) -> [&'static str; 3] {
    if action == RUN_QUICK_CHECK {
        [QUICK_NOTHING, QUICK_FOUND, CHECK_NOT_RUN]
    } else {
        [COMMAND_OK, COMMAND_FAILED, CHECK_NOT_RUN]
    }
}

/// What a person calls the check of this action, after "the".
pub fn check_name(action: &str) -> &'static str {
    if action == RUN_QUICK_CHECK {
        "project's quick check"
    } else {
        "project's check"
    }
}
const MAX_STEPS: usize = 50;
const MAX_NAME: usize = 60;
const MAX_ABOUT: usize = 300;
const MAX_LIST: usize = 20;
const MAX_ARG: usize = 1000;
/// The most workflow files read from one folder.
const MAX_FILES: usize = 200;

/// The built-in workflow, as a file would say it. Its steps follow the task: a person does not drag an item
/// between them, and the words on its arrows are what a person does with a task today.
pub const BUILTIN_TEXT: &str = "\
schema: 1
id: simple
name: Basic board
about: To do, doing, done. Its steps follow what you do with the task.
start: todo

steps:
  - id: todo
    name: To do
    category: backlog
    manual: false
    outcomes:
      start: doing
      discard: stopped

  - id: doing
    name: Doing
    category: active
    manual: false
    outcomes:
      merge: done
      discard: stopped

  - id: done
    name: Done
    category: done
    manual: false
    outcomes:
      reopen: doing

  - id: stopped
    name: Stopped
    category: stopped
    manual: false
    outcomes:
      reopen: doing
";

/// One thing that is wrong with a file, or worth a word: where, and what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// The line of the file; 0 where it is about the whole file.
    pub line: usize,
    /// The step it is about, by its id; empty for the file.
    pub step: String,
    pub text: String,
}

impl Said {
    pub fn json(&self) -> Value {
        json!({"line": self.line, "step": self.step, "text": self.text})
    }

    /// One line for a person.
    pub fn line_text(&self) -> String {
        match (self.line, self.step.is_empty()) {
            (0, true) => self.text.clone(),
            (0, false) => format!("step {}: {}", self.step, self.text),
            (line, true) => format!("line {line}: {}", self.text),
            (line, false) => format!("line {line}, step {}: {}", self.step, self.text),
        }
    }
}

/// The first of several, as one sentence, with how many more there are.
pub fn first(said: &[Said]) -> String {
    match said {
        [] => String::new(),
        [one] => one.line_text(),
        [one, rest @ ..] => format!("{} (and {} more)", one.line_text(), rest.len()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewItem {
    pub title: String,
    pub prompt: String,
    pub workflow: String,
}

/// The key of `run_command` that says that the command may run again from the start when a restart cut it.
pub const RUN_AGAIN: &str = "run_again_after_restart";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    StartAgent,
    UseOutcome,
    WaitForPerson,
    RunCheck,
    RunQuickCheck,
    MoveTo(String),
    /// `again`: it may run again from the start when a restart of Workroom cut it (`run_again_after_restart`).
    RunCommand {
        run: Vec<String>,
        timeout: i64,
        again: bool,
    },
    CreateItems(Vec<NewItem>),
}

impl Action {
    fn json(&self) -> Value {
        match self {
            Action::StartAgent => json!("start_agent"),
            Action::UseOutcome => json!("use_outcome"),
            Action::WaitForPerson => json!("wait_for_person"),
            Action::RunCheck => json!(RUN_CHECK),
            Action::RunQuickCheck => json!(RUN_QUICK_CHECK),
            Action::MoveTo(step) => json!({"move_to": step}),
            Action::RunCommand {
                run,
                timeout,
                again,
            } => {
                let mut v = json!({"run": run, "timeout": timeout});
                if *again {
                    v[RUN_AGAIN] = json!(true);
                }
                json!({ "run_command": v })
            }
            Action::CreateItems(items) => json!({"create_items": items.iter().map(|i| {
                let mut v = json!({"title": i.title});
                if !i.prompt.is_empty() {
                    v["prompt"] = json!(i.prompt);
                }
                if !i.workflow.is_empty() {
                    v["workflow"] = json!(i.workflow);
                }
                v
            }).collect::<Vec<_>>()}),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    pub id: String,
    pub name: String,
    /// One line that says what the step is for: its definition, shown beside its name. Empty: not said.
    pub about: String,
    pub category: String,
    /// A named agent of the same organization, by its id. Empty: none.
    pub agent: String,
    /// A file inside the organization's folder. Empty: none.
    pub prompt: String,
    /// One of `ACCESS`, as the file says it: may an agent that is started here change the item's work? `write` when not
    /// said.
    pub access: String,
    /// One of `CONVERSATIONS`: does an agent that is started here go on in its own conversation about the item? Empty:
    /// not said, which is `own`.
    pub conversation: String,
    /// Words of `SHOWS`, in the file's order: what is added to what the step's agent is told.
    pub show: Vec<String>,
    /// Words of `BESIDE`: what goes on at the same time as the step's agent, which only reads. The item goes on once
    /// both have ended (`engine/actions/beside.rs`). Empty: nothing.
    pub beside: Vec<String>,
    /// Outcomes of the step that settle it at once: whichever of the two that run at the same time (`beside`) says one,
    /// the other is stopped and not waited for. Empty: the item goes on once both have ended.
    pub stop_rest_on: Vec<String>,
    /// Steps whose agent may not take a turn here: an agent that is started in this step must be another named
    /// agent than the one whose turn last ended in each of them, on another model where both models are known
    /// (`engine/actions/agents.rs`, `put_step_agent`). Empty: any agent may.
    pub independent_of: Vec<String>,
    /// How many items may be in this step at once, by the workflow's own moves. 0: not said, no limit.
    pub max_items: i64,
    pub max_visits: i64,
    /// Where an item goes when it has been here `max_visits` times. Empty: not said.
    pub on_cap: String,
    /// The longest an item may stay in this step with nothing running (no turn, no action): `stall_after` as the file
    /// writes it (`45m`, `2h`, `3d`), and in seconds. Empty and 0: no limit.
    pub stall_after: String,
    pub stall_secs: i64,
    /// Where an item goes when it has stayed here longer than `stall_after`. Set exactly when `stall_after` is.
    pub on_stall: String,
    /// How often, in one visit, the agent is asked once more for its outcome when its turn reported none that the
    /// step can follow (`DEFAULT_ASK_AGAIN` when not said; 0: never).
    pub ask_again: i64,
    /// May a person move an item here by hand?
    pub manual: bool,
    /// The actions of each trigger, in the file's order.
    pub on: Vec<(String, Vec<Action>)>,
    /// The words that lead on from here, each with the step it leads to, in the file's order.
    pub outcomes: Vec<(String, String)>,
    pub line: usize,
}

impl Step {
    pub fn is_final(&self) -> bool {
        is_final(&self.category)
    }

    /// Does an item wait here for the project's own check, alone or beside the step's agent?
    pub fn runs_check(&self) -> bool {
        self.beside.iter().any(|b| b == RUN_CHECK) || self.acts(&Action::RunCheck)
    }

    /// The same for the project's quick check.
    pub fn runs_quick_check(&self) -> bool {
        self.beside.iter().any(|b| b == RUN_QUICK_CHECK) || self.acts(&Action::RunQuickCheck)
    }

    /// Does one of the step's lists have this action?
    pub fn acts(&self, action: &Action) -> bool {
        self.on.iter().any(|(_, acts)| acts.contains(action))
    }

    /// Who has the next move when an item comes into this step, worked out from what the file says the step does,
    /// never written in it (so there is no second list to fall out of step): `nobody` on a final step; else what
    /// the first action of its `enter` list that does something leads to: `agent` for `start_agent`, `person` for
    /// `wait_for_person`, `workroom` for a command, the project's check, a move or made items; and `person` where `enter` has none of
    /// these, because then the item stays until someone moves it, writes to it or chooses an outcome.
    pub fn next_move(&self) -> &'static str {
        if self.is_final() {
            return NEXT_NOBODY;
        }
        let enter = self
            .on
            .iter()
            .find(|(t, _)| t == "enter")
            .map(|(_, acts)| acts.as_slice())
            .unwrap_or(&[]);
        for a in enter {
            match a {
                Action::StartAgent => return NEXT_AGENT,
                Action::WaitForPerson => return NEXT_PERSON,
                Action::RunCommand { .. }
                | Action::RunCheck
                | Action::RunQuickCheck
                | Action::MoveTo(_)
                | Action::CreateItems(_) => return NEXT_WORKROOM,
                Action::UseOutcome => {}
            }
        }
        NEXT_PERSON
    }
}

/// Who has the next move on an item in a step (`Step::next_move`): the step's agent, you, Workroom itself (a
/// command, a move), or nobody (the item has ended).
pub const NEXT_AGENT: &str = "agent";
pub const NEXT_PERSON: &str = "person";
pub const NEXT_WORKROOM: &str = "workroom";
pub const NEXT_NOBODY: &str = "nobody";
#[cfg(test)]
pub const NEXT_MOVES: [&str; 4] = [NEXT_AGENT, NEXT_PERSON, NEXT_WORKROOM, NEXT_NOBODY];

/// A step of these categories ends an item's way.
pub fn is_final(category: &str) -> bool {
    category == "done" || category == "stopped"
}

/// A time at which the workflow gets a new item by itself, where the machine's settings let schedules fire.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Schedule {
    pub id: String,
    /// Five fields (`cron.rs`), in `tz`.
    pub cron: String,
    /// A time zone's name; empty is UTC.
    pub tz: String,
    pub title: String,
    /// The item's text; empty: its title.
    pub prompt: String,
    /// The word a project carries in this machine's settings (`intake = "WORD"`), never a folder.
    pub project: String,
    /// A named agent of the organization the item is made to run as; empty: the project's.
    pub agent: String,
    /// `skip` or `allow`.
    pub overlap: String,
    /// The step its items are made in, whose `enter` list then runs; empty: the workflow's `start`.
    pub step: String,
    pub line: usize,
}

impl Schedule {
    pub fn json(&self) -> Value {
        json!({"id": self.id, "cron": self.cron, "tz": if self.tz.is_empty() { "UTC" } else { &self.tz },
            "title": self.title, "prompt": self.prompt, "project": self.project, "agent": self.agent,
            "overlap": self.overlap, "step": if self.step.is_empty() { Value::Null } else { json!(self.step) }, "line": self.line})
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workflow {
    pub id: String,
    pub name: String,
    pub about: String,
    /// The workspace of its organization it is for, by its id, and the line that says so. Empty: everybody's.
    pub workspace: String,
    pub workspace_line: usize,
    pub start: String,
    /// With this many items or more waiting for a person, the workflow starts nothing new. 0: not said, no limit.
    pub stop_new_when_waiting: i64,
    pub steps: Vec<Step>,
    pub schedules: Vec<Schedule>,
}

/// One arrow of the graph: from a step to a step. `kind` says what makes it: `outcome` (with its word),
/// `move_to` (an action that moves on by itself), `on_cap` or `on_stall`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub word: String,
    pub kind: &'static str,
}

impl Workflow {
    pub fn step(&self, id: &str) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }

    /// The file as it was read, for the page: [`Workflow::json`], with each step's `access` in the file's own word.
    pub fn shown(&self) -> Value {
        let mut v = self.json();
        for (step, s) in v["steps"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .zip(&self.steps)
        {
            step["access"] = json!(s.access);
            if let Some(step) = step.as_object_mut() {
                step.remove("tries");
            }
        }
        v
    }

    /// The file as it was read, with what a step leaves out filled in, as it is stored for the items made with it. An
    /// action is as the file writes it: a word, or a map of one key.
    ///
    /// A step whose agent tries things (`access: try`) is stored as one that reads, with `tries` beside it: an older
    /// Workroom, which does not check a stored workflow again and takes every word but `read` for `write`, then keeps
    /// nothing of its turns either (`engine/access.rs`).
    pub fn json(&self) -> Value {
        let steps: Vec<Value> = self
            .steps
            .iter()
            .map(|s| {
                let mut v = json!({
                    "id": s.id, "name": s.name, "category": s.category, "final": s.is_final(),
                    "max_visits": s.max_visits, "ask_again": s.ask_again, "manual": s.manual, "line": s.line,
                    "access": s.access, "show": s.show, "next_move": s.next_move(),
                });
                if s.access == ACCESS_TRY {
                    v["access"] = json!(ACCESS_READ);
                    v["tries"] = json!(true);
                }
                for (key, text) in [
                    ("about", &s.about),
                    ("agent", &s.agent),
                    ("prompt", &s.prompt),
                    ("conversation", &s.conversation),
                    ("on_cap", &s.on_cap),
                    ("stall_after", &s.stall_after),
                    ("on_stall", &s.on_stall),
                ] {
                    if !text.is_empty() {
                        v[key] = json!(text);
                    }
                }
                let on: Map<String, Value> =
                    s.on.iter()
                        .map(|(t, acts)| (t.clone(), acts.iter().map(Action::json).collect()))
                        .collect();
                if !s.beside.is_empty() {
                    v["beside"] = json!(s.beside);
                }
                if !s.stop_rest_on.is_empty() {
                    v["stop_rest_on"] = json!(s.stop_rest_on);
                }
                if !s.independent_of.is_empty() {
                    v["independent_of"] = json!(s.independent_of);
                }
                if s.stall_secs > 0 {
                    v["stall_secs"] = json!(s.stall_secs);
                }
                if s.max_items > 0 {
                    v["max_items"] = json!(s.max_items);
                }
                v["on"] = Value::Object(on);
                v["outcomes"] = Value::Object(
                    s.outcomes
                        .iter()
                        .map(|(w, to)| (w.clone(), json!(to)))
                        .collect(),
                );
                v
            })
            .collect();
        let mut v = json!({"schema": SCHEMA, "id": self.id, "name": self.name, "about": self.about, "start": self.start, "steps": steps});
        if !self.workspace.is_empty() {
            v["workspace"] = json!(self.workspace);
        }
        if self.stop_new_when_waiting > 0 {
            v["stop_new_when_waiting"] = json!(self.stop_new_when_waiting);
        }
        // A workflow with none reads as it did before there were schedules.
        if !self.schedules.is_empty() {
            v["schedules"] = self.schedules.iter().map(Schedule::json).collect();
        }
        v
    }

    /// Every arrow, in the file's order: each step's outcome words, then its `move_to` actions, then its
    /// `on_cap`.
    pub fn edges(&self) -> Vec<Edge> {
        let mut out = Vec::new();
        for s in &self.steps {
            for (word, to) in &s.outcomes {
                out.push(Edge {
                    from: s.id.clone(),
                    to: to.clone(),
                    word: word.clone(),
                    kind: "outcome",
                });
            }
            for (_, actions) in &s.on {
                for a in actions {
                    if let Action::MoveTo(to) = a {
                        out.push(Edge {
                            from: s.id.clone(),
                            to: to.clone(),
                            word: String::new(),
                            kind: "move_to",
                        });
                    }
                }
            }
            if !s.on_cap.is_empty() {
                out.push(Edge {
                    from: s.id.clone(),
                    to: s.on_cap.clone(),
                    word: String::new(),
                    kind: "on_cap",
                });
            }
            if !s.on_stall.is_empty() {
                out.push(Edge {
                    from: s.id.clone(),
                    to: s.on_stall.clone(),
                    word: String::new(),
                    kind: "on_stall",
                });
            }
        }
        out
    }

    /// The arrows for a page that draws them: `back` is true for one that leads to its own step or to one
    /// written earlier in the file.
    pub fn edges_json(&self) -> Value {
        let at = |id: &str| self.steps.iter().position(|s| s.id == id).unwrap_or(0);
        self.edges()
            .iter()
            .map(|e| {
                json!({"from": e.from, "to": e.to, "word": e.word, "kind": e.kind, "back": at(&e.to) <= at(&e.from)})
            })
            .collect()
    }

    /// What is worth a word and does not refuse the file.
    fn warnings(&self) -> Vec<Said> {
        let mut out = Vec::new();
        // A step is reached along an arrow from a step that is reached, or by a person's hand.
        let mut reached: BTreeSet<&str> = self
            .steps
            .iter()
            .filter(|s| s.manual || s.id == self.start)
            .map(|s| s.id.as_str())
            .collect();
        let edges = self.edges();
        loop {
            let more: Vec<&str> = edges
                .iter()
                .filter(|e| reached.contains(e.from.as_str()) && !reached.contains(e.to.as_str()))
                .map(|e| e.to.as_str())
                .collect();
            if more.is_empty() {
                break;
            }
            reached.extend(more);
        }
        if !self
            .steps
            .iter()
            .any(|s| s.is_final() && reached.contains(s.id.as_str()))
        {
            out.push(Said {
                line: 0,
                step: String::new(),
                text: "no step of the category done or stopped can be reached from the start, so an item here never ends".into(),
            });
        }
        for s in &self.steps {
            if !reached.contains(s.id.as_str()) {
                out.push(Said {
                    line: s.line,
                    step: s.id.clone(),
                    text:
                        "nothing leads here, and manual is false: no item can come into this step"
                            .into(),
                });
            }
            for (trigger, actions) in &s.on {
                let ends = actions.iter().position(|a| {
                    matches!(
                        a,
                        Action::StartAgent
                            | Action::WaitForPerson
                            | Action::RunCheck
                            | Action::RunQuickCheck
                            | Action::MoveTo(_)
                    )
                });
                if ends.is_some_and(|at| at + 1 < actions.len()) {
                    out.push(Said {
                        line: s.line,
                        step: s.id.clone(),
                        text: format!(
                            "on {trigger}: start_agent, wait_for_person, run_check, run_quick_check and move_to end their list, so what is written after one is never carried out (what follows a turn belongs under turn_end, and what the check says is followed by the step's outcomes)"
                        ),
                    });
                }
            }
            // An agent or a prompt on a step is started only by a `start_agent` (docs/workflows.md, How a workflow
            // runs): a step that names one and has none does nothing when an item comes in, which a person who gave
            // the step an agent would not expect.
            let starts =
                s.on.iter()
                    .any(|(_, acts)| acts.contains(&Action::StartAgent));
            if !starts && !s.is_final() && (!s.agent.is_empty() || !s.prompt.is_empty()) {
                let what = if s.agent.is_empty() {
                    "names a prompt, which only start_agent tells an agent".to_string()
                } else {
                    format!("names the agent {}", s.agent)
                };
                out.push(Said {
                    line: s.line,
                    step: s.id.clone(),
                    text: format!(
                        "{what}, and nothing here starts it: no list under on has start_agent, so an item that comes in waits until you write to it (on: enter: [start_agent] starts it when an item comes in)"
                    ),
                });
            }
            let uses =
                s.on.iter()
                    .any(|(_, acts)| acts.contains(&Action::UseOutcome));
            if uses && s.outcomes.is_empty() {
                out.push(Said {
                    line: s.line,
                    step: s.id.clone(),
                    text: "use_outcome is asked for and the step has no outcomes".into(),
                });
            }
            for (check, runs, says) in [
                (
                    RUN_CHECK,
                    s.runs_check(),
                    ["whose check fails", "ok (the check passed) and failed"],
                ),
                (
                    RUN_QUICK_CHECK,
                    s.runs_quick_check(),
                    [
                        "in which it finds something",
                        "nothing-found and found (the quick check found something)",
                    ],
                ),
            ] {
                let [_, wrong, _] = check_words(check);
                let silent: Vec<&str> = check_words(check)[..2]
                    .iter()
                    .copied()
                    .filter(|w| !s.outcomes.iter().any(|(word, _)| word == w))
                    .collect();
                if !runs || silent.is_empty() {
                    continue;
                }
                let text = if s.beside.is_empty() {
                    format!(
                        "{check} goes on by the outcomes {}, and this step does not say where {} leads: an item waits for you then",
                        says[1],
                        silent.join(" and ")
                    )
                } else if silent.contains(&wrong) {
                    // Where the check has nothing to say against the work the agent's word is followed, so the first of
                    // its words is none of this step's.
                    format!(
                        "the {} runs beside the agent here, and this step does not say where {wrong} leads: an item {} waits for you then",
                        check_name(check),
                        says[0]
                    )
                } else {
                    continue;
                };
                out.push(Said {
                    line: s.line,
                    step: s.id.clone(),
                    text,
                });
            }
            for (_, actions) in &s.on {
                for a in actions {
                    if let Action::RunCommand { run, .. } = a {
                        if run.iter().any(|w| w.contains("{{") || w.contains("${{")) {
                            out.push(Said {
                                line: s.line,
                                step: s.id.clone(),
                                text: "a command's words are passed as they are written: nothing is filled into {{...}}".into(),
                            });
                        }
                    }
                }
            }
        }
        out
    }
}

/// An outcome word that was reported for an item, and by what. Whatever reports one (the last line of an
/// agent's message today, a tool call of the agent's later, a command's end, a person's choice) gives this and
/// nothing more: a word. It names no step, no command and no workflow; where it leads is the step's own
/// `outcomes` (`follow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reported {
    pub word: String,
    /// `message` (the agent's last line), `command` or `person`.
    pub from: &'static str,
}

/// What a turn that left no words was made of, as the program reported it: so the reason a person reads says why
/// the agent's last message was empty, and that it was the model's doing, not a message Workroom lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Silence {
    /// Not known, or the turn wrote words.
    #[default]
    Unknown,
    /// Nothing at all came from the model: no words, no thinking, no tool call.
    Nothing,
    /// The model only thought: its words stayed in its thinking, and it wrote no reply.
    OnlyThinking,
    /// The turn ended right after a tool call, with no reply after it.
    AfterTool,
    /// The model's messages held only empty text.
    BlankText,
}

impl Silence {
    /// From what a turn's messages held: how many held words, thinking and tool calls, and what the last part was
    /// (`text`, `blank`, `thinking`, `tool_use`, or empty when there was none).
    pub fn of(texts: usize, thoughts: usize, tools: usize, last: &str) -> Silence {
        if texts > 0 {
            Silence::Unknown
        } else if last == "tool_use" {
            Silence::AfterTool
        } else if thoughts > 0 {
            Silence::OnlyThinking
        } else if tools > 0 {
            Silence::AfterTool
        } else if last == "blank" {
            Silence::BlankText
        } else {
            Silence::Nothing
        }
    }
}

/// The outcome a turn reports: `outcome_of_message` on the agent's last words, where a turn with none says what
/// the model did instead (`Silence`).
pub fn outcome_of_turn(text: &str, silence: Silence) -> Result<Reported, String> {
    if !text.trim().is_empty() {
        return outcome_of_message(text);
    }
    Err(match silence {
        Silence::Unknown => return outcome_of_message(text),
        Silence::Nothing => "the agent's turn ended with no reply at all: the model sent no words, no thinking and no tool call, so it reported no outcome",
        Silence::OnlyThinking => "the agent's last message was empty: the model only thought (its words stayed in its thinking) and wrote no reply, so it reported no outcome",
        Silence::AfterTool => "the agent's last message was empty: its turn ended right after a tool call, with no reply after it, so it reported no outcome",
        Silence::BlankText => "the agent's last message was empty: the model wrote only empty messages in its turn, so it reported no outcome",
    }
    .to_string())
}

/// The outcome an agent's last message reports: its last line that is not empty, when that line is exactly
/// `OUTCOME: word`. Anything else reports none, and the answer says why. Nothing is guessed: a word in the
/// middle of the text, in other letters, or with something after it is not an outcome.
pub fn outcome_of_message(text: &str) -> Result<Reported, String> {
    let Some(last) = text.lines().map(str::trim).rfind(|l| !l.is_empty()) else {
        return Err("the agent's last message was empty, so it reported no outcome".into());
    };
    match last.strip_prefix(OUTCOME_LINE) {
        Some(word) if word_ok(word) => Ok(Reported {
            word: word.to_string(),
            from: "message",
        }),
        _ => Err(format!(
            "the agent's last message did not end with a line `{OUTCOME_LINE}word`, so it reported no outcome"
        )),
    }
}

/// An agent's last message without the line that reports its outcome: what the agent said, for the item's note
/// and for the agent of the next step. Only a last line that `outcome_of_message` would read is taken off; a
/// message with no such line is given as it is.
pub fn message_without_outcome(text: &str) -> String {
    let text = text.trim_end();
    let (before, last) = match text.rfind('\n') {
        Some(i) => (&text[..i], &text[i + 1..]),
        None => ("", text),
    };
    match last.trim().strip_prefix(OUTCOME_LINE) {
        Some(word) if word_ok(word) => before.trim_end().to_string(),
        _ => text.to_string(),
    }
}

/// The commit an outcome of a turn is about: the one the task's branch was at when the turn had ended. A turn
/// leaves the branch where it found it, or one commit on: its own, made on the commit it started from
/// (`parent_of_end` is that commit's first parent). Anything else means the work was changed under the turn by
/// something that was not the turn, and the turn's word is about work nobody can name: there is no such commit,
/// and the answer says why.
pub fn commit_of_turn(
    start: &str,
    end: &str,
    own_commit: &str,
    parent_of_end: Option<&str>,
) -> Result<String, String> {
    let short = |sha: &str| sha[..sha.len().min(10)].to_string();
    if start.is_empty() || end.is_empty() {
        return Err(
            "the commit the item's branch was at during the agent's turn is not known".into(),
        );
    }
    if end == start || (own_commit == end && parent_of_end == Some(start)) {
        return Ok(end.to_string());
    }
    Err(format!(
        "the item's branch was at {} when the agent's turn started and at {} when it ended, and that is not the turn's own commit on the one it started from",
        short(start),
        short(end)
    ))
}

/// Is the task's branch (`now`) still at the commit a reported outcome is about? When it is not, the outcome
/// is not followed, and the answer says so in the person's words: `looked` is who looked at the work (`the
/// agent`, `the command`).
pub fn still_at(about: &str, now: &str, looked: &str) -> Result<(), String> {
    let short = |sha: &str| sha[..sha.len().min(10)].to_string();
    if !about.is_empty() && about == now {
        return Ok(());
    }
    Err(format!(
        "the work changed after {looked} looked at it: {looked} saw the commit {} and the item's branch is at {} now",
        if about.is_empty() { "(not known)".to_string() } else { short(about) },
        if now.is_empty() { "(not known)".to_string() } else { short(now) },
    ))
}

/// The words a step offers, as its stored form has them (by the alphabet).
pub fn words_of(step: &Value) -> Vec<String> {
    step["outcomes"]
        .as_object()
        .map(|o| o.keys().cloned().collect())
        .unwrap_or_default()
}

/// Where a word leads from a step (in its stored form), or why it leads nowhere. The word must be one of the
/// step's own, letter for letter.
pub fn follow(step: &Value, word: &str) -> Result<String, String> {
    match step["outcomes"][word].as_str() {
        Some(to) => Ok(to.to_string()),
        None => {
            let have = words_of(step);
            Err(format!(
                "the outcome {word:?} is not one of the step {:?} ({})",
                step["id"].as_str().unwrap_or(""),
                if have.is_empty() {
                    "it has none".to_string()
                } else {
                    format!("it has {}", have.join(", "))
                }
            ))
        }
    }
}

/// May an item that has been in a step `visits` times come into it once more by itself?
pub fn within_cap(step: &Value, visits: i64) -> bool {
    visits < step["max_visits"].as_i64().unwrap_or(DEFAULT_MAX_VISITS)
}

pub fn category_rank(category: &str) -> usize {
    CATEGORIES
        .iter()
        .position(|c| *c == category)
        .unwrap_or(CATEGORIES.len())
}

const WORD_RULE: &str = "a lower-case letter, then lower-case letters, digits and dashes";

/// A prompt's path as it is written: inside the organization's folder by its words alone. Where links lead is
/// looked at when the organization is known (`check_in`).
pub fn prompt_path_ok(path: &str) -> Result<(), String> {
    if path.is_empty() || path.len() > 200 {
        return Err("prompt is a short path to a file in the organization's folder".into());
    }
    if path.starts_with('/') || path.starts_with('~') || path.contains('\\') {
        return Err(format!(
            "prompt {path:?} must be a path inside the organization's folder, written from that folder (prompts/build.md)"
        ));
    }
    if path.chars().any(char::is_control) {
        return Err("prompt is one line of plain text".into());
    }
    for part in Path::new(path).components() {
        match part {
            Component::Normal(name) if !name.to_string_lossy().starts_with('.') => {}
            _ => {
                return Err(format!(
                    "prompt {path:?} must stay inside the organization's folder: no \"..\", no \".\" and no hidden file"
                ))
            }
        }
    }
    if path.split('/').any(str::is_empty) {
        return Err(format!("prompt {path:?} is not a path to a file"));
    }
    if !(path.ends_with(".md") || path.ends_with(".txt")) {
        return Err(format!(
            "prompt {path:?} must be a .md or .txt file: no other file of the folder is given to an agent"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
