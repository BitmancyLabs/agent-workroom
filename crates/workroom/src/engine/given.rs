//! Giving a named agent or a workflow to one workspace of its organization, or back to everybody, by a request of the
//! page's API. No tool of an agent's does it.
//!
//! What is for one workspace is offered in its projects only (`for_project.rs`). So before the word is written, all that uses
//! the agent or the workflow now and could not choose it any more is looked for ([`Engine::may_be_given`]): with one such use
//! the request is refused, each use is named with the place on the page where it is changed, and nothing is written. The
//! caller holds [`agents_page::SAVING_ORG_FILES`] from that look to its write; whoever puts one to such a use takes the same
//! lock, so of two changes at once the later sees the earlier.
//!
//! Work under way is no such use: a task keeps what it was made with. The answer says how many go on
//! ([`Engine::goes_on_elsewhere`]).
//!
//! Area: Accounts and agents.

use super::*;
use crate::project_folder::ROWS;
use crate::workflows::{self, Action, Schedule, Workflow};
use crate::workspaces::{self, Listed};

/// What is given.
#[derive(Clone, Copy)]
pub(super) enum What<'a> {
    Agent,
    /// With its schedules, as its file will have them.
    Workflow(&'a [Schedule]),
}

/// One that is given to another workspace than it is for now. An empty workspace is everybody's.
pub(super) struct Giving<'a> {
    pub org: &'a str,
    pub what: What<'a>,
    pub id: &'a str,
    pub name: &'a str,
    pub was: &'a str,
    pub to: &'a str,
    /// The id of another workflow that is given there in the same save, so it is in no way; empty for none.
    pub with: &'a str,
}

/// The names of the steps of `w` that make items on the workflow `id`.
fn steps_that_make(w: &Workflow, id: &str) -> Vec<String> {
    let makes = |a: &Action| matches!(a, Action::CreateItems(items) if items.iter().any(|i| i.workflow == id));
    w.steps
        .iter()
        .filter(|s| s.on.iter().any(|(_, actions)| actions.iter().any(makes)))
        .map(|s| s.name.clone())
        .collect()
}

/// The workflows that make items on `w` and that `w` makes items on: neither of two such can go to a workspace first.
pub(super) fn make_each_other(root: &Path, org: &str, w: &Workflow) -> Vec<Workflow> {
    workflows::list(root, org)
        .into_iter()
        .filter(|l| !l.builtin() && l.id != w.id && l.id != workflows::ORG_DEFAULT)
        .filter_map(|l| Some(workflows::parse(&l.id, &l.text).ok()?.workflow))
        .filter(|o| !steps_that_make(o, &w.id).is_empty() && !steps_that_make(w, &o.id).is_empty())
        .collect()
}

/// A word of a request that names something by its id: none where it is left out (or null), which changes nothing; empty to
/// take it out.
pub(super) fn word_of(body: &Value, key: &str) -> R<Option<String>> {
    match &body[key] {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.trim().to_string())),
        _ => Err(bad_input(format!(
            "{key} is an id, empty to take it out, or left out to keep what is there"
        ))),
    }
}

fn listed(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("{n:?}")).collect();
    quoted.join(", ")
}

impl Giving<'_> {
    /// Whether one that uses it in this workspace, or in none, can choose it now and could not any more.
    fn ends(&self, workspace: Option<&str>) -> bool {
        let there = |its: &str| its.is_empty() || workspace == Some(its);
        there(self.was) && !there(self.to)
    }

    /// The other files of the organization that use it so: its workspaces, for their new tasks, and its workflows. Also one
    /// whose own file is wrong for another reason.
    fn files_in_the_way(&self, root: &Path) -> Vec<String> {
        let mut uses = Vec::new();
        for w in workspaces::list(root, self.org)
            .into_iter()
            .filter_map(Listed::into_said)
        {
            let its = match self.what {
                What::Agent => &w.agent,
                What::Workflow(_) => &w.workflow,
            };
            if its == self.id && self.ends(Some(&w.id)) {
                uses.push(format!(
                    "new tasks in the workspace {:?} get it (change that in the workspace, under Organizations)",
                    w.name
                ));
            }
        }
        let flows = workflows::list(root, self.org).into_iter();
        for l in flows.filter(|l| !l.builtin()) {
            let Ok(p) = workflows::parse(&l.id, &l.text) else {
                continue;
            };
            let w = p.workflow;
            let its = Some(w.workspace.as_str()).filter(|id| !id.is_empty());
            if !self.ends(its) {
                continue;
            }
            uses.extend(match self.what {
                What::Agent => self.agent_in(&w),
                What::Workflow(_) if l.id == self.id || l.id == self.with => Vec::new(),
                What::Workflow(_) => self.made_by(&w),
            });
        }
        uses
    }

    /// Where a workflow names the agent.
    fn agent_in(&self, w: &Workflow) -> Vec<String> {
        let steps = w.steps.iter().filter(|s| s.agent == self.id);
        let steps: Vec<String> = steps.map(|s| s.name.clone()).collect();
        let mut uses = Vec::new();
        if !steps.is_empty() {
            uses.push(format!(
                "the workflow {:?} has it in the step{} {} (pick another agent there, under Workflows)",
                w.name,
                if steps.len() == 1 { "" } else { "s" },
                listed(&steps)
            ));
        }
        for s in w.schedules.iter().filter(|s| s.agent == self.id) {
            uses.push(format!(
                "the schedule {:?} of the workflow {:?} names it (change that in the workflow's text, under Workflows)",
                s.id, w.name
            ));
        }
        uses
    }

    /// Where another workflow makes items on this one.
    fn made_by(&self, w: &Workflow) -> Vec<String> {
        let steps = steps_that_make(w, self.id);
        if steps.is_empty() {
            return Vec::new();
        }
        vec![format!(
            "the workflow {:?} makes tasks on it in {} (change that in the workflow's text, under Workflows)",
            w.name,
            listed(&steps)
        )]
    }
}

impl Engine {
    /// Whether it can be given to that workspace: the organization has it, and nothing that uses the agent or the workflow
    /// now would be left with one it could not choose. The caller holds [`agents_page::SAVING_ORG_FILES`]. What the file
    /// itself would have wrong is for whoever writes it.
    pub(super) fn may_be_given(&self, giving: &Giving) -> R<()> {
        let Giving { org, id, to, .. } = *giving;
        if to.is_empty() || to == giving.was {
            return Ok(());
        }
        let root = crate::orgs::root().unwrap_or_default();
        let into = workspaces::load(&root, org, to).map_err(bad_input)?;
        let mut uses = giving.files_in_the_way(&root);
        let agents = self.agents();
        for p in self.db(project_folder::all)? {
            let dir = p.folder();
            let its = agents.workspaces.get(dir).map(String::as_str);
            if p["kind"] == chats::CHATS || agents.org_of(dir) != org || !giving.ends(its) {
                continue;
            }
            let name = p["name"].as_str().unwrap_or("");
            let What::Workflow(schedules) = giving.what else {
                if for_project::lead_of(Some(&p)) == id {
                    uses.push(format!(
                        "the coordinator of the project {name:?} runs as it (choose another there, or turn the coordinator off)"
                    ));
                }
                continue;
            };
            if agents.workflows.get(dir).is_some_and(|w| w == id) {
                uses.push(format!(
                    "new tasks of the project {name:?} get it (change that in the project's settings)"
                ));
            }
            let hooks = agents.hooks.iter().filter(|(_, h)| {
                h.project == dir && h.workflow == id && (h.org.is_empty() || h.org == org)
            });
            for (hook, _) in hooks {
                uses.push(format!(
                    "the webhook {hook:?} makes tasks on it in the project {name:?} (change that under Schedules and webhooks)"
                ));
            }
            let word = agents.intakes.get(dir);
            for s in schedules.iter().filter(|s| Some(&s.project) == word) {
                uses.push(format!(
                    "its schedule {:?} makes tasks in the project {name:?} (change that under Schedules and webhooks)",
                    s.id
                ));
            }
        }
        if uses.is_empty() {
            return Ok(());
        }
        Err(conflict(format!(
            "{:?} cannot be for {:?} alone while it is used elsewhere: {}. Nothing was changed",
            giving.name,
            into.name,
            uses.join("; ")
        )))
    }

    /// How many open tasks go on with it though they are in no project of the workspace it is given to, in a sentence;
    /// empty for none. A quick chat is in no project, and may have any agent.
    pub(super) fn goes_on_elsewhere(&self, giving: &Giving) -> R<String> {
        if giving.to.is_empty() || giving.to == giving.was {
            return Ok(String::new());
        }
        let column = match giving.what {
            What::Agent => "named_agent",
            What::Workflow(_) => "workflow",
        };
        let rows = self.db(|c| {
            db::rows(
                c,
                &format!(
                    "SELECT p.path AS path, p.kind AS kind, COUNT(*) AS n FROM seen_tasks t \
                     JOIN {ROWS} p ON p.id = t.project_id \
                     WHERE t.{column} = ?1 AND (t.org = ?2 OR (?2 = 'default' AND t.org = '')) \
                     AND t.state NOT IN ('merged', 'done', 'discarded') GROUP BY p.id"
                ),
                params![giving.id, giving.org],
            )
        })?;
        let agents = self.agents();
        let elsewhere = rows.iter().filter(|p| {
            p["kind"] != chats::CHATS
                && agents.workspaces.get(p.folder()).map(String::as_str) != Some(giving.to)
        });
        let n: i64 = elsewhere.filter_map(|p| p["n"].as_i64()).sum();
        Ok(match n {
            0 => String::new(),
            1 => "1 open task elsewhere goes on with it.".into(),
            n => format!("{n} open tasks elsewhere go on with it."),
        })
    }
}

/// The text of a workflow with another workspace on its one line for it, or without that line: nothing else of the text
/// is another. None where the text cannot be read, or its line is written in a way this does not know.
pub(super) fn text_for(id: &str, text: &str, workspace: &str) -> Option<String> {
    let before = workflows::parse(id, text).ok()?.workflow;
    // A word that YAML would read as something else than text stands in quotes.
    let plain = workspace.starts_with(|c: char| c.is_ascii_lowercase())
        && !["true", "false", "null", "yes", "no", "on", "off"].contains(&workspace);
    let line = match plain {
        true => format!("workspace: {workspace}"),
        false => format!("workspace: \"{workspace}\""),
    };
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let end = if text.contains("\r\n") { "\r" } else { "" };
    if before.workspace_line > 0 {
        let at = before.workspace_line - 1;
        let was = lines.get(at).filter(|l| l.starts_with("workspace:"))?;
        if workspace.is_empty() {
            lines.remove(at);
        } else {
            // What a person wrote behind it stays.
            let said = was.find(" #").map_or("", |from| was[from..].trim_end());
            lines[at] = format!("{line}{said}{end}");
        }
    } else if !workspace.is_empty() {
        let named = |key: &str| lines.iter().position(|l| l.starts_with(key));
        let at = named("name:").or_else(|| named("id:"))?;
        lines.insert(at + 1, format!("{line}{end}"));
    }
    let text = lines.join("\n");
    let after = workflows::parse(id, &text).ok()?.workflow;
    let same = after.workspace == workspace
        && after.name == before.name
        && after.steps.len() == before.steps.len();
    same.then_some(text)
}

#[cfg(test)]
#[path = "given_tests.rs"]
mod tests;
