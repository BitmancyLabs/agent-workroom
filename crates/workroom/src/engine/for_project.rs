//! Which named agents and workflows a project may be given, and what its new tasks get where nobody names one.
//!
//! A named agent or a workflow is everybody's in its organization, or for one of its workspaces (`workspace: ID` in its
//! file) and then offered in that workspace's projects only. One function answers whether it may be used for a project,
//! [`may_be_used`], and every place that puts one to new use asks it: a new task, a project's default workflow, a
//! coordinator, a schedule, a webhook, a team chat about a project, the lists of a project, `workroom config`. A test below
//! refuses a new reader of those files that is not named there with what it does.
//!
//! Work under way is not asked: a task keeps the agent and the workflow it was made with, also when a file is given to
//! another workspace or the project moves. It is a matter of what is offered, and no wall: it keeps nothing secret, and an
//! agent has no other permission for it (`holds.rs` says what holds).
//!
//! What a new task gets, for each of the two ([`first_said`]): what the task names; else what its project's own settings say;
//! else its workspace's `agent` and `workflow` (`workspace.md`); else what it gets with none of these. One that cannot be
//! used is refused with the reason, and no other is put in its place.
//!
//! Area: Accounts and agents.

use super::*;
use crate::agent_files::{self, NamedAgent};
use crate::settings::Settings;
use crate::workflows::{self, Workflow};
use crate::workspaces::{self, Workspace};

/// A named agent or a workflow that is to be put to use, as its file says it.
pub(crate) struct Put<'a> {
    /// "named agent" or "workflow".
    what: &'static str,
    name: &'a str,
    /// The workspace it is for; empty for everybody's.
    workspace: &'a str,
}

impl<'a> Put<'a> {
    pub(crate) fn agent(a: &'a NamedAgent) -> Put<'a> {
        Put {
            what: "named agent",
            name: &a.name,
            workspace: &a.workspace,
        }
    }

    pub(crate) fn workflow(w: &'a Workflow) -> Put<'a> {
        Put {
            what: "workflow",
            name: &w.name,
            workspace: &w.workspace,
        }
    }
}

/// Where it is to be used.
pub(crate) struct At<'a> {
    pub org: &'a str,
    pub workspace: Option<&'a str>,
    /// Who is there, for the refusal: `the project "Letters" is in`.
    who: String,
}

impl<'a> At<'a> {
    /// The project called `name`, in this organization and this workspace of it.
    pub(crate) fn project(name: &str, org: &'a str, workspace: Option<&'a str>) -> At<'a> {
        At {
            org,
            workspace,
            who: format!("the project {name:?} is in"),
        }
    }
}

/// May this agent, or this workflow, be used here? Everybody's may. One that is for a workspace may in that workspace's
/// projects, while the workspace can be used. Else why not, in words that name it, its workspace and the project.
pub(crate) fn may_be_used(root: Option<&Path>, put: &Put, at: &At) -> Result<(), String> {
    if put.workspace.is_empty() {
        return Ok(());
    }
    let Put {
        what,
        name,
        workspace,
    } = put;
    if let Some(why) = workspaces::cannot_be_for(root, at.org, workspace) {
        return Err(format!("the {what} {name:?} cannot be used: {why}"));
    }
    if at.workspace == Some(workspace) {
        return Ok(());
    }
    let called =
        |id: &str| workspaces::holding(root, at.org, id).map_or(id.to_string(), |w| w.name);
    let there = at.workspace.map_or("no workspace".to_string(), |id| {
        format!("the workspace {:?}", called(id))
    });
    Err(format!(
        "the {what} {name:?} is offered only in projects of the workspace {:?}, and {} {there}",
        called(workspace),
        at.who
    ))
}

/// Who says what a new task gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaidBy {
    Task,
    Project,
    Workspace,
    Organization,
    BuiltIn,
}

impl SaidBy {
    fn word(self) -> &'static str {
        match self {
            SaidBy::Task => "task",
            SaidBy::Project => "project",
            SaidBy::Workspace => "workspace",
            SaidBy::Organization => "organization",
            SaidBy::BuiltIn => "built in",
        }
    }
}

/// What a new task gets: an id, and who says it. Of an agent an empty one is said too: no named agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Gets {
    pub id: String,
    pub by: SaidBy,
}

/// The first of them that says something, in the one order there is. The workspace is asked only where neither the task nor
/// its project has said it, and says nothing with an empty word.
fn first_said(
    task: Option<&str>,
    project: Option<&str>,
    workspace: impl FnOnce() -> Result<String, String>,
    org: Option<&str>,
    built_in: &str,
) -> Result<Gets, String> {
    let gets = |id: &str, by| {
        Ok(Gets {
            id: id.to_string(),
            by,
        })
    };
    if let Some(id) = task {
        return gets(id, SaidBy::Task);
    }
    if let Some(id) = project {
        return gets(id, SaidBy::Project);
    }
    let its = workspace()?;
    if !its.is_empty() {
        return gets(&its, SaidBy::Workspace);
    }
    match org {
        Some(id) => gets(id, SaidBy::Organization),
        None => gets(built_in, SaidBy::BuiltIn),
    }
}

/// The named agent a new task of a project gets where the task says nothing of it ([`Engine::agent_of_new_tasks`]).
fn agent_said(
    project: &Value,
    workspace: impl FnOnce() -> Result<String, String>,
) -> Result<Gets, String> {
    let own = ["task_kind", "task_model", "task_effort"]
        .iter()
        .any(|key| !project[*key].as_str().unwrap_or("").trim().is_empty());
    first_said(None, own.then_some(""), workspace, None, "")
}

fn no_usual(project: &str, word: &str, why: &str) -> String {
    format!("new tasks of the project {project:?} cannot get their usual {word}: {why}")
}

/// Why a new task of a project's row that names no agent would be refused, from the files alone, for the command line: what
/// [`Engine::new_tasks_refused`] says of the agent.
pub(crate) fn usual_agent_refused(
    root: &Path,
    project: &Value,
    (org, workspace): (&str, Option<&str>),
) -> Option<String> {
    let name = project["name"].as_str().unwrap_or("");
    let gives = || {
        workspace.map_or(Ok(String::new()), |id| {
            workspaces::gets(Some(root), org, id, |w| w.agent)
        })
    };
    let may = |id: &str| {
        let a = agent_files::load(&crate::orgs::agents_of(root, org), id)?;
        let at = At::project(name, org, workspace);
        may_be_used(Some(root), &Put::agent(&a), &at)
    };
    let why = match agent_said(project, gives) {
        Ok(gets) if gets.id.is_empty() => return None,
        Ok(gets) => may(&gets.id).err()?,
        Err(why) => why,
    };
    Some(no_usual(name, "agent", &why))
}

/// The two words of a workspace that say what its new tasks get.
pub(crate) const WORDS: [&str; 2] = ["agent", "workflow"];

/// Why the agent, or the workflow (`word`), that a workspace names for its new tasks cannot be used: it must be there, and
/// be the organization's or this workspace's own. None where it can be, and where it names none.
pub(crate) fn wrong_word(root: &Path, org: &str, w: &Workspace, word: &str) -> Option<String> {
    let at = At {
        org,
        workspace: Some(&w.id),
        who: "these are in".into(),
    };
    let may = |put: Put| may_be_used(Some(root), &put, &at);
    let read = match word {
        "agent" if !w.agent.is_empty() => {
            agent_files::load(&crate::orgs::agents_of(root, org), &w.agent)
                .and_then(|a| may(Put::agent(&a)))
        }
        "workflow" if !w.workflow.is_empty() => {
            workflows::named_usable(root, org, &w.workflow).and_then(|it| may(Put::workflow(&it)))
        }
        _ => Ok(()),
    };
    read.err()
}

/// What is wrong with the two words of a workspace, each with what comes of it.
pub(crate) fn wrong_words(root: &Path, org: &str, w: &Workspace) -> Vec<String> {
    let said = |word: &str| {
        let why = wrong_word(root, org, w, word)?;
        Some(format!(
            "{word}: {why}. Until this is mended, its new tasks are refused where neither the task nor its project says \
             which {word} it gets"
        ))
    };
    WORDS.into_iter().filter_map(said).collect()
}

/// Every named agent and workflow that is for the workspace, by name: also one whose file cannot be used.
pub(crate) fn what_is_for(root: &Path, org: &str, workspace: &str) -> Vec<String> {
    let agents = agent_files::list(&crate::orgs::agents_of(root, org));
    let agents = agents.into_iter().map(|l| {
        let its = Some(l.workspace());
        ("named agent", l.agent.map_or(l.id, |a| a.name), its)
    });
    let flows = workflows::list(root, org);
    let flows = flows.into_iter().map(|l| match l.read {
        Ok(p) => ("workflow", p.workflow.name, Some(p.workflow.workspace)),
        Err(_) => ("workflow", l.id, agent_files::said_workspace(&l.text)),
    });
    agents
        .chain(flows)
        .filter(|(_, _, its)| its.as_deref() == Some(workspace))
        .map(|(what, name, _)| format!("the {what} {name:?}"))
        .collect()
}

/// The names of the organization's workspaces whose new tasks get this: `named` says which of a workspace's two words. One
/// whose own file is wrong counts with what its text says.
pub(crate) fn workspaces_naming(
    root: &Path,
    org: &str,
    id: &str,
    named: impl Fn(&Workspace) -> &str,
) -> Vec<String> {
    workspaces::list(root, org)
        .into_iter()
        .filter_map(workspaces::Listed::into_said)
        .filter(|w| named(w) == id)
        .map(|w| w.name)
        .collect()
}

/// The named agent of a project's coordinator, while it has one; empty for none.
pub(crate) fn lead_of(project: Option<&Value>) -> String {
    project
        .filter(|p| p["lead_on"] == json!(1))
        .and_then(|p| p["lead_agent"].as_str())
        .unwrap_or("")
        .to_string()
}

/// Why something cannot be, and where a person changes what it is about: `change` of an answer, which the page makes a way
/// there of. Its `what` is `workflow` (the project's own, by its `id`), `coordinator`, `webhook` (by its `id`), `workspace`
/// (what that one gives new tasks) or `project` (which workspace the project is in). None where no one place mends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stands {
    pub text: String,
    pub change: Option<Value>,
}

impl Stands {
    pub(crate) fn at(text: String, what: &str, id: &str) -> Stands {
        Stands {
            text,
            change: Some(json!({"what": what, "id": id})),
        }
    }
}

impl From<String> for Stands {
    fn from(text: String) -> Stands {
        Stands { text, change: None }
    }
}

/// Whether the project in `dir` can go to a workspace of `org`, or to none: what it names for itself must be usable there,
/// or no task of it could be made. That is its default workflow, the named agent of its coordinator (`lead`, empty for
/// none) and the workflows of its webhooks. Else what stands in the way, with what to change first.
///
/// Within one organization a file that cannot be used at all stands in no move's way: it is no worse there.
pub(crate) fn may_move(
    root: Option<&Path>,
    settings: &Settings,
    dir: &str,
    to: (&str, Option<&str>),
    lead: &str,
) -> Result<(), Stands> {
    let Some(root) = root else {
        return Ok(());
    };
    let (org, workspace) = to;
    let from = settings.project_org(dir);
    let at = At {
        org,
        workspace,
        who: "the project would be in".into(),
    };
    let flow = |id: &str| match workflows::named_usable(root, org, id) {
        Err(why) if from != org => Err(why),
        Err(_) => Ok(()),
        Ok(w) => may_be_used(Some(root), &Put::workflow(&w), &at),
    };
    if let Some(id) = settings.project_workflow(dir) {
        flow(&id).map_err(|why| {
            let text = format!(
                "the project names the workflow {id:?} for its new tasks, and {why}. Name one it can use there first, or none"
            );
            Stands::at(text, "workflow", &id)
        })?;
    }
    if !lead.is_empty() {
        let agent = match agent_files::load(&crate::orgs::agents_of(root, org), lead) {
            Err(why) if from != org => Err(format!("{why} (in the organization {org:?})")),
            Err(_) => Ok(()),
            Ok(a) => may_be_used(Some(root), &Put::agent(&a), &at),
        };
        agent.map_err(|why| {
            let text = format!(
                "the project's coordinator runs as the named agent {lead:?}, and {why}. Choose another agent for the \
                 coordinator first, or turn it off, on the project's page"
            );
            Stands::at(text, "coordinator", lead)
        })?;
    }
    // One made for another organization makes nothing here already, and says so.
    let hooks = settings.hooks().into_iter().filter(|(_, h)| {
        h.project == dir && !h.workflow.is_empty() && (h.org.is_empty() || h.org == from)
    });
    for (id, hook) in hooks {
        flow(&hook.workflow).map_err(|why| {
            let text = format!(
                "the webhook {id:?} makes its items in this project on the workflow {:?}, and {why}. Give the webhook \
                 another workflow first",
                hook.workflow
            );
            Stands::at(text, "webhook", &id)
        })?;
    }
    Ok(())
}

impl Engine {
    /// [`may_be_used`] for a project's row, as the files and the settings are now.
    pub(super) fn may_be_used(&self, put: &Put, project: &Value) -> R<()> {
        let agents = self.agents();
        let dir = project.folder();
        let at = At::project(
            project["name"].as_str().unwrap_or(""),
            agents.org_of(dir),
            agents.workspaces.get(dir).map(String::as_str),
        );
        may_be_used(crate::orgs::root().as_deref(), put, &at).map_err(conflict)
    }

    /// The named agent `id` for new use in a project: as its file is now, and refused where it is not for that project.
    pub(super) fn agent_for_project(&self, project: &Value, id: &str) -> R<NamedAgent> {
        let a = agents_page::named_agent(&self.org_of_project(project), id)?;
        self.may_be_used(&Put::agent(&a), project)?;
        Ok(a)
    }

    /// What the workspace of a project says its new tasks get: `word` is its agent or its workflow.
    fn workspace_gives(
        &self,
        project: &Value,
        word: fn(Workspace) -> String,
    ) -> Result<String, String> {
        let (agents, dir) = (self.agents(), project.folder());
        let root = crate::orgs::root();
        match agents.workspaces.get(dir) {
            None => Ok(String::new()),
            Some(id) => workspaces::gets(root.as_deref(), agents.org_of(dir), id, word),
        }
    }

    /// The named agent a new task of a project gets where the task says nothing of it: its workspace's, else none, which
    /// is the project's own agent. A project with an agent program, a model or a thinking level of its own for new tasks has
    /// said it.
    pub(super) fn agent_of_new_tasks(&self, project: &Value) -> Result<Gets, String> {
        agent_said(project, || self.workspace_gives(project, |w| w.agent))
    }

    /// The workflow a new task of a project is on: the one it names, else the project's own, else its workspace's, else
    /// its organization's `default.yaml`, else the built-in one.
    pub(super) fn workflow_of_new_task(
        &self,
        project: &Value,
        named: Option<&str>,
    ) -> Result<Gets, String> {
        let agents = self.agents();
        let own = agents.workflows.get(project.folder()).map(String::as_str);
        let org = crate::orgs::root()
            .map(|root| workflows::default_of(&root, &self.org_of_project(project)))
            .filter(|id| *id != workflows::BUILTIN);
        let workspace = || self.workspace_gives(project, |w| w.workflow);
        first_said(named, own, workspace, org, workflows::BUILTIN)
    }

    /// Why a new task of a project that names no agent, and with `flow` no workflow either, would be refused: what the
    /// project's new tasks get cannot be used.
    pub(super) fn new_tasks_refused(&self, project: &Value, flow: bool) -> Option<Stands> {
        let gets = self.new_tasks_get(project);
        let words: &[&str] = if flow {
            &["workflow", "agent"]
        } else {
            &["agent"]
        };
        words.iter().find_map(|word| {
            let its = &gets[*word];
            let why = its["problem"].as_str()?;
            let name = project["name"].as_str().unwrap_or("");
            let text = no_usual(name, word, why);
            Some(match its["from"].as_str() {
                Some("project") => Stands::at(text, "workflow", its["id"].as_str().unwrap_or("")),
                // The workspace itself cannot be used, so it has no form in which another is chosen.
                Some("workspace") if its["id"] == "" => {
                    format!("{text}. Put that workspace right, or choose for the project itself")
                        .into()
                }
                Some("workspace") => {
                    let id = self.agents().workspaces.get(project.folder()).cloned();
                    Stands::at(text, "workspace", &id.unwrap_or_default())
                }
                _ => text.into(),
            })
        })
    }

    /// What a project's new tasks get and who says it, for its settings: the agent (empty: none, so the project's own) and
    /// the workflow, each with why a new task would be refused with it.
    pub(super) fn new_tasks_get(&self, project: &Value) -> Value {
        let shown = |gets: Result<Gets, String>, name: &dyn Fn(&str) -> Result<String, String>| {
            let gets = match gets {
                Ok(gets) => gets,
                Err(why) => {
                    let by = SaidBy::Workspace.word();
                    return json!({"id": "", "name": "", "from": by, "problem": why});
                }
            };
            let (name, problem) = match name(&gets.id) {
                Ok(name) => (name, None),
                Err(why) => (gets.id.clone(), Some(why)),
            };
            json!({"id": gets.id, "name": name, "from": gets.by.word(), "problem": problem})
        };
        let agent = |id: &str| match id {
            "" => Ok(String::new()),
            id => match self.agent_for_project(project, id) {
                Ok(a) => Ok(a.name),
                Err(refusal) => Err(refusal.text),
            },
        };
        let flow = |id: &str| {
            let root = crate::orgs::root().unwrap_or_default();
            let w = workflows::named_usable(&root, &self.org_of_project(project), id)?;
            match self.may_be_used(&Put::workflow(&w), project) {
                Ok(()) => Ok(w.name),
                Err(refusal) => Err(refusal.text),
            }
        };
        json!({
            "agent": shown(self.agent_of_new_tasks(project), &agent),
            "workflow": shown(self.workflow_of_new_task(project, None), &flow),
        })
    }
}

#[cfg(test)]
#[path = "for_project_tests.rs"]
mod tests;
