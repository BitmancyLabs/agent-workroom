//! Workspaces, from the page's side: added to an organization, changed and removed, and which one a project is in.
//!
//! The files are the workspaces (`crate::workspaces`), and `GET /api/orgs` lists them (`orgs.rs`). A workspace sorts an
//! organization's projects, may hold them to limits and tells their agents its notes (`holds.rs`). A change writes only what
//! the request names, so two pages that save at once each keep what the other saved.
//!
//! Area: Project setup.

use serde_json::{json, Value};

use super::agents_page::SAVING_ORG_FILES;
use super::given::word_of;
use super::org_files::{cannot_remove, inside, FileEntry};
use super::orgs::{limits_of, root, usable};
use super::*;
use crate::agent_files;
use crate::orgs::{self, Org};
use crate::workspaces::{self, Listed, Workspace, FILE, MAX_WORKSPACES};

/// A workspace of an organization that a request's body puts a project in: it is there and can be used.
pub(super) fn usable_in(org: &str, id: &str) -> R<Workspace> {
    usable(org).map_err(named_in_body)?;
    workspaces::load(&root()?, org, id).map_err(bad_input)
}

/// One folder of the organization's `workspaces/`, whatever its file says. Only a name that is there is ever a path.
fn listed(root: &Path, org: &str, id: &str) -> R<Listed> {
    workspaces::list(root, org)
        .into_iter()
        .find(|l| l.id == id)
        .ok_or_else(|| not_found("workspace", id))
}

/// Refused where one of these folders is a link: the file over there can be another organization's.
fn no_link(dirs: &[&Path]) -> R<()> {
    match dirs.iter().find(|dir| workspaces::is_link(dir)) {
        None => Ok(()),
        Some(dir) => Err(conflict(format!(
            "{} is a link to somewhere else, where Workroom changes nothing: put a folder in its place first",
            dir.display()
        ))),
    }
}

/// The folder's name for a new workspace, made from its name. One written in letters a folder's name here cannot have
/// is `workspace`, `workspace-2` and so on: the person gave no word that could be taken.
fn id_for(name: &str, taken: &[Listed]) -> String {
    if let Some(id) = agent_files::plain_id(name) {
        return id;
    }
    (1..)
        .map(|n| match n {
            1 => "workspace".to_string(),
            n => format!("workspace-{n}"),
        })
        .find(|id| taken.iter().all(|l| l.id != *id))
        .unwrap_or_default()
}

fn detail_of(org: &str, w: &Workspace, root: &Path, file: &Path) -> Value {
    let mut detail = w.json();
    detail["file"] = json!(inside(root, file));
    detail["org"] = json!(org);
    detail
}

fn answer(w: &Workspace) -> Value {
    json!({"ok": true, "workspace": w.json()})
}

/// A workspace's limits as a request changes them. A word it has already may stay whatever `org` says now, and may always be
/// taken out; a new one is set only where the organization leaves it to its workspaces.
fn limits_within(org: &Org, body: &Value, was: &[(String, String)]) -> R<Vec<(String, String)>> {
    let limits = limits_of(body, was, &workspaces::LIMIT_KEYS, "a workspace")?;
    // A word that is none is said to be that first.
    orgs::check_limits(&limits, &workspaces::LIMIT_KEYS, "a workspace").map_err(bad_input)?;
    let new = limits.iter().filter(|limit| !was.contains(limit));
    match new
        .filter_map(|(k, w)| workspaces::may_not_limit(org, k, w))
        .next()
    {
        Some(why) => Err(conflict(why)),
        None => Ok(limits),
    }
}

/// Refused where an agent or a workflow the workspace is newly to give its new tasks cannot be used there. A word it has
/// already may stay, so that the rest can be changed while that one is wrong.
fn new_words(root: &Path, org: &str, new: &Workspace, was: &Workspace) -> R<()> {
    for (word, its, before) in [
        ("agent", &new.agent, &was.agent),
        ("workflow", &new.workflow, &was.workflow),
    ] {
        if its == before {
            continue;
        }
        if let Some(why) = for_project::wrong_word(root, org, new, word) {
            return Err(conflict(format!(
                "new tasks in the workspace {:?} cannot get it: {why}",
                new.name
            )));
        }
    }
    Ok(())
}

impl Engine {
    /// A new workspace of an organization: a folder with a `workspace.md`. Its id is given, or made from its name.
    pub fn add_workspace(&self, org: &str, body: &Value) -> R<Value> {
        let root = root()?;
        let text = |k: &str| body[k].as_str().unwrap_or("").trim().to_string();
        let _one = lock(&SAVING_ORG_FILES);
        let limits = limits_within(&usable(org)?, &body["limits"], &[])?;
        no_link(&[&workspaces::folder_of(&root, org)])?;
        let there = workspaces::list(&root, org);
        let id = match text("id") {
            id if id.is_empty() => id_for(&text("name"), &there),
            id => id,
        };
        let new = Workspace {
            id,
            name: text("name"),
            about: text("about"),
            agent: word_of(body, "agent")?.unwrap_or_default(),
            workflow: word_of(body, "workflow")?.unwrap_or_default(),
            notes: text("notes").replace("\r\n", "\n"),
            limits,
        };
        new.check().map_err(bad_input)?;
        new_words(&root, org, &new, &Workspace::default())?;
        let dir = workspaces::folder_of(&root, org).join(&new.id);
        if dir.join(FILE).symlink_metadata().is_ok() {
            return Err(conflict(format!(
                "there is a workspace {:?} already: give this one another name",
                new.id
            )));
        }
        // A real folder with no file is what a removal leaves where the person keeps files of their own. A link would
        // have the file written elsewhere.
        if dir.symlink_metadata().is_ok_and(|m| !m.is_dir()) {
            return Err(conflict(format!(
                "{} is there already and is not a folder: move it away, or give the workspace another name",
                dir.display()
            )));
        }
        // More are not read, so one more would push another out of the list.
        if there.len() >= MAX_WORKSPACES && there.iter().all(|l| l.id != new.id) {
            return Err(conflict(format!(
                "an organization has at most {MAX_WORKSPACES} workspaces"
            )));
        }
        let file = workspaces::save(&root, org, &new).map_err(|why| no(500, why))?;
        let subject = format!("workspace/{org}/{}", new.id);
        let entry = FileEntry {
            action: "workspace.add",
            subject: &subject,
            detail: detail_of(org, &new, &root, &file),
        };
        if let Err(refused) = self.record_written(&file, None, entry) {
            let _ = std::fs::remove_dir(&dir);
            return Err(refused);
        }
        Ok(answer(&new))
    }

    /// A workspace's name, the line about it, its standing notes, its limits or what its new tasks get (`agent`, `workflow`:
    /// an id, or empty for none of its own) changed. A key left out stays as it is, and so
    /// does its id. A stricter limit holds from the next request on, also of a turn that runs; a rule made looser counts
    /// from the next turn.
    pub fn change_workspace(&self, org: &str, id: &str, body: &Value) -> R<Value> {
        let root = root()?;
        let _one = lock(&SAVING_ORG_FILES);
        let its_org = usable(org)?;
        let Listed {
            workspace, file, ..
        } = listed(&root, org, id)?;
        let folder = workspaces::folder_of(&root, org);
        no_link(&[&folder, &folder.join(id)])?;
        let was = workspace
            .map_err(|why| conflict(format!("the workspace {id:?} cannot be used: {why}")))?;
        let pick = |k: &str, was: &str| match body.get(k) {
            Some(v) => v.as_str().unwrap_or("").trim().replace("\r\n", "\n"),
            None => was.to_string(),
        };
        let new = Workspace {
            id: was.id.clone(),
            name: pick("name", &was.name),
            about: pick("about", &was.about),
            agent: word_of(body, "agent")?.unwrap_or_else(|| was.agent.clone()),
            workflow: word_of(body, "workflow")?.unwrap_or_else(|| was.workflow.clone()),
            notes: pick("notes", &was.notes),
            limits: limits_within(&its_org, &body["limits"], &was.limits)?,
        };
        new.check().map_err(bad_input)?;
        if new == was {
            return Ok(answer(&new));
        }
        new_words(&root, org, &new, &was)?;
        let before = std::fs::read_to_string(&file).ok();
        workspaces::save(&root, org, &new).map_err(|why| no(500, why))?;
        let subject = format!("workspace/{org}/{id}");
        self.record_written(
            &file,
            before.as_deref(),
            FileEntry {
                action: "workspace.change",
                subject: &subject,
                detail: detail_of(org, &new, &root, &file),
            },
        )?;
        Ok(answer(&new))
    }

    /// A workspace taken away: its file goes, and the record keeps what it said. Refused while a project is in it, or while a named
    /// agent or a workflow is for it. One
    /// whose file is wrong can go too. Anything else a person keeps in its folder is left there.
    pub fn remove_workspace(&self, org: &str, id: &str) -> R<Value> {
        let root = root()?;
        // Held to the end: no project is put in it meanwhile ([`Engine::set_project_workspace`]).
        let _one = lock(&SAVING_ORG_FILES);
        usable(org)?;
        let Listed {
            workspace, file, ..
        } = listed(&root, org, id)?;
        let folder = workspaces::folder_of(&root, org);
        let dir = folder.join(id);
        no_link(&[&folder, &dir])?;
        let name = workspace.map_or_else(|_| id.to_string(), |w| w.name);
        let words = crate::settings::Settings::load()
            .map_err(unusable)?
            .project_workspaces();
        let its: Vec<String> = self
            .projects_in(org)?
            .iter()
            .filter(|p| words.get(p.folder()).is_some_and(|word| word == id))
            .map(|p| p["name"].as_str().unwrap_or("").to_string())
            .collect();
        if !its.is_empty() {
            return Err(conflict(format!(
                "the workspace {name:?} still has {}: {}. Put each in another workspace, or in none, first",
                if its.len() == 1 { "a project" } else { "projects" },
                its.join(", ")
            )));
        }
        let held = for_project::what_is_for(&root, org, id);
        if !held.is_empty() {
            return Err(conflict(format!(
                "in the workspace {name:?} alone {} offered: {}. Give each to the whole organization or to another workspace first (\"Who can use it\", under Agents and Workflows)",
                if held.len() == 1 { "is" } else { "are" },
                held.join(", ")
            )));
        }
        let text = std::fs::read_to_string(&file).ok();
        let detail =
            json!({"id": id, "name": name, "file": inside(&root, &file), "text": text, "org": org});
        let subject = format!("workspace/{org}/{id}");
        self.remove_recorded(
            &[&file],
            FileEntry {
                action: "workspace.remove",
                subject: &subject,
                detail,
            },
            cannot_remove,
        )?;
        let _ = std::fs::remove_dir(&dir);
        let left = dir.exists();
        let gone = if left {
            format!(
                "{name} is removed. {} holds other files, which are left as they are.",
                dir.display()
            )
        } else {
            format!("Removed {name}.")
        };
        let said = format!("{gone}{}", self.left_without(org, id));
        Ok(json!({"ok": true, "left": left, "said": said}))
    }

    /// Put a project in a workspace of its own organization (`workspace = "ID"` in the project's table of the settings
    /// file), or in none. Its limits hold from the next request on, also of a turn that runs. They only narrow what "Before
    /// you start" says, so that is not asked again.
    pub(super) fn set_project_workspace(self: &Arc<Self>, project_id: i64, id: &str) -> R<Value> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(bad_input("quick chats are not a project of a workspace"));
        }
        let dir = project.folder().to_string();
        let new = Some(id.trim()).filter(|id| !id.is_empty());
        // The organization's files first, then the settings file, as every change that needs both takes them.
        let files = lock(&SAVING_ORG_FILES);
        let one = lock(&settings_page::SAVING_SETTINGS);
        let before = crate::settings::Settings::load().map_err(unusable)?;
        let was = before.project_workspaces().remove(&dir);
        if was.as_deref() == new {
            drop((one, files));
            return self.project_settings_view(project_id);
        }
        let org = before.project_org(&dir);
        let into = new.map(|id| usable_in(&org, id)).transpose()?;
        self.may_move(&before, &dir, (&org, new))?;
        let mut after = before.clone();
        after.put_project_workspace(&dir, new);
        self.save_settings(
            &before,
            &after,
            settings_page::SettingsChange {
                check_key: None,
                action: "project.workspace",
                subject: &format!("project/{project_id}"),
                detail: json!({"project": dir, "org": org, "workspace": new,
                    "name": into.as_ref().map(|w| &w.name), "was": was}),
            },
        )?;
        drop((one, files));
        self.agents();
        self.emit(0, 0, "state", json!({"project": project_id}));
        let mut view = self.project_settings_view(project_id)?;
        view["said"] = json!(match into {
            Some(w) => format!("This project is in the workspace {} now.", w.name),
            None => "This project is in no workspace now.".to_string(),
        });
        let at = |id| (org.as_str(), id);
        view["budgets"] = json!(self.use_goes_along(was.as_deref().map(at), new.map(at), false));
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the settings file does with the word is `crates/settings`' own test.
    #[test]
    fn the_document_says_who_takes_the_word_out_when_a_project_moves() {
        let text = include_str!("../../../../docs/agents.md");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        for said in [
            "A project that you move to another organization on the page or with `workroom config` leaves its workspace in the same save.",
            "If you change its `org` in the settings file by hand, take its `workspace` line out too",
        ] {
            assert!(text.contains(said), "docs/agents.md does not say: {said}");
        }
    }

    /// A word it has already stays, whatever its organization says now, until it is changed or taken out.
    #[test]
    fn only_a_new_word_of_a_workspace_is_held_against_its_organization() {
        const KEY: &str = "rules.commands";
        let one = |word: &str| vec![(KEY.to_string(), word.to_string())];
        let mut org = Org {
            limits: one("ask"),
            ..Org::builtin()
        };
        for everyone in [false, true] {
            if everyone {
                org.only = vec![KEY.into()];
            }
            for had in ["", "allow", "ask", "deny"] {
                let was = if had.is_empty() { vec![] } else { one(had) };
                let after = |body: Value| {
                    limits_within(&org, &body, &was).map_err(|no| (no.status, no.text))
                };
                assert_eq!(after(Value::Null), Ok(was.clone()));
                assert_eq!(after(json!({ KEY: "" })), Ok(vec![]), "taken out: {had}");
                for word in ["allow", "ask", "deny"] {
                    let free = word == had || (!everyone && word != "allow");
                    match after(json!({ KEY: word })) {
                        Ok(limits) => assert!(free && limits == one(word), "{had}, {word}"),
                        Err((status, why)) => {
                            assert!(!free && status == 409 && why.starts_with("Default "));
                            assert_eq!(why.contains("for everyone"), everyone, "{why}");
                        }
                    }
                }
                assert_eq!(after(json!({ KEY: "maybe" })).unwrap_err().0, 400);
                assert_eq!(after(json!({"sandbox.off": "never"})).unwrap_err().0, 400);
            }
        }
    }

    #[test]
    fn an_id_is_made_from_the_name_and_a_name_in_other_letters_gets_a_free_one() {
        assert_eq!(id_for("Marketing & shop", &[]), "marketing-shop");
        assert_eq!(id_for("茶", &[]), "workspace");
        let there = ["workspace", "workspace-2"].map(|id| Listed {
            id: id.into(),
            file: PathBuf::new(),
            workspace: Err(String::new()),
        });
        assert_eq!(id_for("茶", &there), "workspace-3");
        // A name's own word that is taken stays, and is refused.
        assert_eq!(id_for("Workspace", &there), "workspace");
    }
}
