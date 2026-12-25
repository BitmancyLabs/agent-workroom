//! Where each project is now, for the budgets that count a workspace's projects or one project.

use super::*;
use crate::project_folder::{self, WorksIn};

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
}

/// What is said of a budget that names a workspace its organization does not have.
pub fn no_workspace(org: &str, id: &str) -> String {
    format!("there is no workspace {id} in the organization {org}")
}

/// And of one that names a folder no project is in. A link to the folder, or another spelling of it, is not the project's.
pub fn no_project(folder: &str) -> String {
    format!(
        "there is no project in {folder}, so this budget counts nothing: name the folder as the project's page does"
    )
}
