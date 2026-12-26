//! Where each project is now, for the budgets that count a workspace's projects or one project and for usage added up by
//! either, and what a person calls them.

use std::collections::HashMap;

use super::*;
use crate::project_folder::{self, WorksIn};
use crate::{orgs, workspaces};

/// The organization and the workspace each project names, by its folder, as the settings file has them. A workspace whose
/// file cannot be used counts as any other: a file that is wrong must not lift a limit.
pub struct Places<'a> {
    pub orgs: &'a BTreeMap<String, String>,
    pub workspaces: &'a BTreeMap<String, String>,
}

impl Places<'_> {
    pub fn org_of(&self, folder: &str) -> &str {
        self.orgs.get(folder).map_or(DEFAULT_ORG, String::as_str)
    }

    /// The projects a scope is about: those in its workspace now, or the one in its folder. None for a scope that asks for
    /// no project.
    pub fn projects(&self, conn: &Connection, scope: &Scope) -> Result<Vec<i64>, String> {
        let its = |folder: &str| match scope {
            Scope::Project(one) => folder == one,
            Scope::Workspace { org, id } => {
                self.org_of(folder) == org && self.workspaces.get(folder) == Some(id)
            }
            _ => false,
        };
        if !matches!(scope, Scope::Project(_) | Scope::Workspace { .. }) {
            return Ok(Vec::new());
        }
        let all = project_folder::all(conn)?;
        let its = all.iter().filter(|p| its(p.folder()));
        Ok(its.filter_map(|p| p["id"].as_i64()).collect())
    }

    /// Every project and workspace by name, read once for one answer.
    pub fn names(&self, conn: &Connection) -> Result<Names, String> {
        let (mut org_names, mut spaces) = (BTreeMap::new(), BTreeMap::new());
        for l in orgs::root().iter().flat_map(|root| orgs::list(root)) {
            // The built-in one comes first: `orgs/default` is not it.
            if org_names.contains_key(&l.id) {
                continue;
            }
            for w in orgs::root()
                .iter()
                .flat_map(|root| workspaces::list(root, &l.id))
            {
                let (usable, name) = match w.workspace {
                    Ok(its) => (true, its.name),
                    Err(_) => (false, w.id.clone()),
                };
                spaces.insert((l.id.clone(), w.id), Space { name, usable });
            }
            let name = l.org.map_or_else(|_| l.id.clone(), |org| org.name);
            org_names.insert(l.id, name);
        }
        let mut projects = HashMap::new();
        for p in project_folder::all(conn)? {
            let folder = p.folder().to_string();
            // One whose organization is gone is in the built-in one, as in the page's lists.
            let org = Some(self.org_of(&folder))
                .filter(|org| org_names.contains_key(*org))
                .unwrap_or(DEFAULT_ORG)
                .to_string();
            let its = Its {
                name: p["name"].as_str().unwrap_or("").to_string(),
                workspace: self.workspaces.get(&folder).cloned(),
                chats: p["kind"] == crate::rows::CHATS,
                folder,
                org,
            };
            projects.insert(p["id"].as_i64().unwrap_or(0), its);
        }
        Ok(Names {
            orgs: org_names,
            spaces,
            projects,
        })
    }
}

struct Its {
    name: String,
    folder: String,
    org: String,
    workspace: Option<String>,
    /// The quick chats' own, which is nobody's project.
    chats: bool,
}

struct Space {
    name: String,
    /// Its file can be read: one that cannot be chosen on the page holds no usage of its own there either.
    usable: bool,
}

/// What a person calls the projects and workspaces, and where each is now.
pub struct Names {
    orgs: BTreeMap<String, String>,
    /// By organization and id.
    spaces: BTreeMap<(String, String), Space>,
    projects: HashMap<i64, Its>,
}

/// A workspace or a project as a person knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// Its name; of a workspace that is gone its id, of such a project nothing.
    pub name: String,
    /// What tells it from another of the same name: a project's folder, a workspace's organization. A project that is gone
    /// has only its folder. Empty where the name says it.
    pub beside: String,
    pub project: Option<i64>,
    pub gone: bool,
}

impl Names {
    pub fn org(&self, id: &str) -> String {
        self.orgs.get(id).map_or(id, String::as_str).to_string()
    }

    /// `org`: the one an answer is about. Two of one name are told apart among what that answer may show.
    fn project(&self, id: i64, org: Option<&str>) -> Option<Named> {
        let its = self.projects.get(&id).filter(|p| !p.chats)?;
        let shown = |p: &Its| !p.chats && org.is_none_or(|org| p.org == org);
        let twin = self
            .projects
            .iter()
            .any(|(other, p)| *other != id && shown(p) && p.name == its.name);
        Some(Named {
            name: its.name.clone(),
            beside: if twin {
                its.folder.clone()
            } else {
                String::new()
            },
            project: Some(id),
            gone: false,
        })
    }

    fn space(&self, at: &(String, String), org: Option<&str>) -> Named {
        let its = self.spaces.get(at);
        let name = its.map_or(at.1.as_str(), |w| w.name.as_str());
        let mut others = self.spaces.iter().filter(|(k, _)| *k != at);
        let twin = org.is_none() && others.any(|(_, w)| w.name == name);
        Named {
            name: name.to_string(),
            beside: if twin { self.org(&at.0) } else { String::new() },
            project: None,
            gone: its.is_none(),
        }
    }

    /// What a budget's scope names. None for a scope that is neither a workspace nor a project.
    pub fn of(&self, scope: &Scope, org: Option<&str>) -> Option<Named> {
        match scope {
            Scope::Workspace { org: of, id } => Some(self.space(&(of.clone(), id.clone()), org)),
            Scope::Project(folder) => {
                let here = |p: &&Its| !p.chats && p.folder == *folder;
                let id = self
                    .projects
                    .iter()
                    .find(|(_, p)| here(p))
                    .map(|(id, _)| *id);
                Some(id.and_then(|id| self.project(id, org)).unwrap_or(Named {
                    name: String::new(),
                    beside: folder.clone(),
                    project: None,
                    gone: true,
                }))
            }
            _ => None,
        }
    }

    /// The scope in a sentence: "the workspace Marketing", "the project Newsletter". None for the other scopes.
    pub fn words(&self, scope: &Scope) -> Option<String> {
        let kind = match scope {
            Scope::Workspace { .. } => "workspace",
            _ => "project",
        };
        let its = self.of(scope, None)?;
        Some(if its.name.is_empty() {
            format!("the {kind} in {}", its.beside)
        } else {
            format!("the {kind} {}", its.name)
        })
    }

    /// An id for a new budget that was given none, made from what it counts and its period: `marketing-month`, and
    /// `marketing-month-2` where the first is `taken`. A name with no letter or digit an id can have gives the kind's word.
    pub fn made_id(&self, scope: &Scope, period: Period, taken: impl Fn(&str) -> bool) -> String {
        let named = || self.of(scope, None).map_or(String::new(), |its| its.name);
        let (kind, name) = match scope {
            Scope::Account(id) => ("account", id.clone()),
            Scope::Org(id) => ("organization", self.org(id)),
            Scope::Workflow { id, .. } => ("workflow", id.clone()),
            Scope::Workspace { .. } => ("workspace", named()),
            Scope::Project(_) => ("project", named()),
            Scope::Item => ("each-item", String::new()),
        };
        let front = crate::agent_files::plain_id(&name).unwrap_or_else(|| kind.to_string());
        (1..)
            .map(|n: u32| {
                let end = match n {
                    1 => format!("-{}", period.word()),
                    n => format!("-{}-{n}", period.word()),
                };
                let short: String = front.chars().take(MAX_ID - end.len()).collect();
                format!("{}{end}", short.trim_end_matches('-'))
            })
            .find(|id| !taken(id))
            .unwrap_or_default()
    }

    /// The project (`by` is `project`) or the workspace a row of the meter belongs to, as the fields of a row of usage, and
    /// what it is sorted by: by name, what is none of them last. A project that is in another organization now than the one
    /// asked for is there without its name, and a workspace holds only turns of its own organization, as its budget does.
    pub(super) fn part(&self, by: &str, row: &Value, org: Option<&str>) -> (String, Value) {
        let number = |key: &str| row[key].as_i64().unwrap_or(0);
        let known = self.projects.get(&number("project_id"));
        // A coordinator's turn from before its row named the project it coordinates.
        let id = match number("lead_of") {
            led if led != 0 && known.is_none_or(|p| p.chats) => led,
            _ => number("project_id"),
        };
        let its = self.projects.get(&id);
        let none = |rank: u8, what: &str| {
            let v = json!({by: Value::Null, "name": what, "beside": ""});
            (format!("{rank}"), v)
        };
        let named = |n: Named, key: Value| {
            let sort = format!("0{}\0{}\0{key}", n.name.to_lowercase(), n.beside);
            (sort, json!({by: key, "name": n.name, "beside": n.beside}))
        };
        if by == "project" {
            return match (its, self.project(id, org)) {
                (Some(p), _) if p.chats => none(1, "Quick chats"),
                (Some(p), _) if org.is_some_and(|org| p.org != org) => {
                    none(2, "Projects now in another organization")
                }
                (_, Some(named_so)) => named(named_so, json!(id)),
                _ => none(3, "Projects that are no longer here"),
            };
        }
        let at = its
            .filter(|p| p.org == org_of(row))
            .and_then(|p| Some((p.org.clone(), p.workspace.clone()?)))
            .filter(|at| self.spaces.get(at).is_some_and(|w| w.usable));
        match at {
            Some(at) => {
                let (sort, mut v) = named(self.space(&at, org), json!(at.1));
                v["org"] = json!(at.0);
                (format!("{sort}\0{}", at.0), v)
            }
            None => none(1, "No workspace"),
        }
    }
}

/// What is said of a budget that names a workspace its organization does not have.
pub fn no_workspace(org: &str, id: &str) -> String {
    format!("there is no workspace {id} in the organization {org}")
}

/// The refusal of a budget for a project that is not there. The same words for one that is another organization's.
pub fn not_a_project(folder: &str) -> String {
    format!("not saved: there is no project in {folder} here. Choose one of this organization's projects")
}

/// And of one that names a folder no project is in. A link to the folder, or another spelling of it, is not the project's.
pub fn no_project(folder: &str) -> String {
    format!(
        "there is no project in {folder}, so this budget counts nothing: name the folder as the project's page does"
    )
}
