//! Workspaces: the parts of an organization, such as its marketing and its research. Each holds some of the
//! organization's projects. A workspace is a folder in its organization's own, with one file a person can read, change by
//! hand and copy with the rest:
//!
//! ```text
//! workspaces/
//!   marketing/
//!     workspace.md       the workspace: a header
//! ```
//!
//! ```text
//! ---
//! schema_version: 1
//! name: Marketing
//! about: Campaigns, the newsletter and the shop window
//! ---
//! ```
//!
//! Which workspace a project is in is a word of its table in the settings file (`workspace = "marketing"`), beside its
//! organization's: the word names a workspace of that organization. A project without one is the organization's own.
//!
//! Only these three keys are read, and nothing may follow the header: a workspace changes nothing that an agent is told or
//! may do. A file that says more is shown with what is wrong and not used, so that nobody takes for a rule what is none. It is
//! no wall either: what keeps things apart is the organization.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::agent_files;
use crate::orgs::{self, id_ok, MAX_ABOUT, MAX_NAME, SCHEMA_VERSION};

/// The keys a `workspace.md` header may have.
const KEYS: [&str; 3] = ["schema_version", "name", "about"];
/// The file of a workspace, in its folder.
pub const FILE: &str = "workspace.md";
/// The most workspaces read of an organization, and the longest file read as one.
pub const MAX_WORKSPACES: usize = 100;
const MAX_FILE: u64 = 4096;

/// A workspace as its `workspace.md` says it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workspace {
    /// The folder's name: lower-case letters, digits and dashes.
    pub id: String,
    pub name: String,
    pub about: String,
}

/// The folder that holds an organization's workspaces.
pub fn folder_of(root: &Path, org: &str) -> PathBuf {
    orgs::folder_of(root, org).join("workspaces")
}

impl Workspace {
    /// Read a `workspace.md`. `id` is its folder's name.
    pub fn parse(id: &str, text: &str) -> Result<Workspace, String> {
        let (head, rest) = agent_files::header(text, &KEYS, "a workspace")?;
        let of = |key: &str| {
            let found = head.iter().find(|(k, _)| *k == key);
            found.map(|(_, v)| v.clone())
        };
        match of("schema_version").as_deref() {
            Some(SCHEMA_VERSION) => {}
            Some(other) => {
                return Err(format!(
                    "schema_version is {other:?}, and this Workroom reads {SCHEMA_VERSION}"
                ))
            }
            None => {
                return Err(format!(
                    "the header has no schema_version (schema_version: {SCHEMA_VERSION})"
                ))
            }
        }
        if !rest.is_empty() {
            return Err(
                "there is text after the header, which no agent would be told: a workspace has no standing notes"
                    .into(),
            );
        }
        let it = Workspace {
            id: id.to_string(),
            name: of("name").unwrap_or_default(),
            about: of("about").unwrap_or_default(),
        };
        if it.name.trim().is_empty() {
            return Err("a workspace needs a name".into());
        }
        agent_files::plain("name", &it.name, MAX_NAME)?;
        agent_files::plain("about", &it.about, MAX_ABOUT)?;
        Ok(it)
    }

    /// Whether it can be written: what its file would say is read back as the same workspace.
    pub fn check(&self) -> Result<(), String> {
        if !id_ok(&self.id) {
            return Err(format!(
                "{:?} is not a folder name of lower-case letters, digits and dashes",
                self.id
            ));
        }
        agent_files::plain("name", &self.name, MAX_NAME)?;
        agent_files::plain("about", &self.about, MAX_ABOUT)?;
        if Workspace::parse(&self.id, &self.render())? != *self {
            return Err("its name or the line about it would not be read back as written".into());
        }
        Ok(())
    }

    /// The file's text.
    pub fn render(&self) -> String {
        let about = match self.about.as_str() {
            "" => String::new(),
            about => format!("about: {about}\n"),
        };
        format!(
            "---\nschema_version: {SCHEMA_VERSION}\nname: {}\n{about}---\n",
            self.name
        )
    }
}

/// Write a workspace's file, in place of the one it has, and make its folder. Written whole, then moved into place.
pub fn save(root: &Path, org: &str, workspace: &Workspace) -> Result<PathBuf, String> {
    workspace.check()?;
    let dir = folder_of(root, org).join(&workspace.id);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let path = dir.join(FILE);
    crate::fsutil::write_atomic(
        &path,
        workspace.render().as_bytes(),
        crate::fsutil::WriteOpts::PLAIN,
    )
    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// One folder of an organization's `workspaces/`: the workspace its file says, or why it is not used.
pub struct Listed {
    pub id: String,
    pub file: PathBuf,
    pub workspace: Result<Workspace, String>,
}

/// Whether a folder of an organization's files is a link to somewhere else, where nothing is changed or removed: it can
/// be another organization's.
pub fn is_link(dir: &Path) -> bool {
    dir.symlink_metadata().is_ok_and(|m| m.is_symlink())
}

/// The folders of an organization's `workspaces/` that are its own, with a `workspace.md` or not: no link, and no name
/// that starts with a dot. None when `workspaces` itself is a link.
pub fn own_folders(root: &Path, org: &str) -> Vec<PathBuf> {
    let folder = folder_of(root, org);
    if is_link(&folder) {
        return Vec::new();
    }
    let own = |e: &std::fs::DirEntry| {
        e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().starts_with('.')
    };
    std::fs::read_dir(&folder)
        .map(|read| read.flatten().filter(own).map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// Every workspace of an organization, by id. Files that are not folders, folders without a `workspace.md` (what is left
/// of a workspace that was removed, say), and names that start with a dot, are none.
pub fn list(root: &Path, org: &str) -> Vec<Listed> {
    let folder = folder_of(root, org);
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .map(|read| {
            read.flatten()
                .filter(|e| e.path().is_dir() && e.path().join(FILE).symlink_metadata().is_ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names.truncate(MAX_WORKSPACES);
    names
        .into_iter()
        .map(|id| {
            let file = folder.join(&id).join(FILE);
            Listed {
                workspace: read(&id, &file),
                file,
                id,
            }
        })
        .collect()
}

fn read(id: &str, file: &Path) -> Result<Workspace, String> {
    if !id_ok(id) {
        return Err("its folder name is not lower-case letters, digits and dashes".into());
    }
    match std::fs::metadata(file) {
        Err(e) => Err(format!("it cannot be read: {e}")),
        Ok(m) if m.len() > MAX_FILE => Err("the file is too long to be a workspace".into()),
        Ok(_) => std::fs::read_to_string(file)
            .map_err(|e| format!("it cannot be read: {e}"))
            .and_then(|text| Workspace::parse(id, &text)),
    }
}

/// The workspace a project of the organization is to be put in: one that is there and can be used, or why not.
pub fn load(root: &Path, org: &str, id: &str) -> Result<Workspace, String> {
    match list(root, org).into_iter().find(|l| l.id == id) {
        None => Err(format!("there is no workspace {id:?}")),
        Some(l) => l
            .workspace
            .map_err(|why| format!("the workspace {id:?} cannot be used: {why}")),
    }
}

/// What is wrong with the word a project names its workspace by, where it names none that can be used.
pub fn missing(all: &[Listed], word: &str) -> Option<String> {
    match all.iter().find(|l| l.id == word) {
        Some(l) if l.workspace.is_ok() => None,
        Some(_) => Some(format!(
            "the workspace {word:?} cannot be used until its file is mended"
        )),
        None => Some(format!(
            "its organization has no workspace {word:?}, so it is in none"
        )),
    }
}

impl Listed {
    /// As the page is given it, with the ids of the projects that name it.
    pub fn json(&self, projects: &[Value]) -> Value {
        match &self.workspace {
            Ok(w) => {
                json!({"id": w.id, "ok": true, "name": w.name, "about": w.about, "projects": projects})
            }
            Err(why) => json!({"id": self.id, "ok": false, "problem": why, "projects": projects}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARKETING: &str = "---\nschema_version: 1\nname: Marketing\nabout: Campaigns\n---\n";

    #[test]
    fn a_workspace_is_a_header_and_nothing_that_would_only_look_like_a_rule() {
        let w = Workspace::parse("marketing", MARKETING).unwrap();
        assert_eq!(
            (w.name.as_str(), w.about.as_str()),
            ("Marketing", "Campaigns")
        );
        for (text, why) in [
            (MARKETING.replace("1", "2"), "schema_version"),
            (
                MARKETING.replace("schema_version: 1\n", ""),
                "schema_version",
            ),
            (MARKETING.replace("name: Marketing\n", ""), "a name"),
            (
                MARKETING.replace("about:", "rules.commands:"),
                "not a key a workspace has",
            ),
            (
                MARKETING.replace("about:", "agent.egress:"),
                "not a key a workspace has",
            ),
            (
                format!("{MARKETING}\nAsk before you spend.\n"),
                "no standing notes",
            ),
        ] {
            let said = Workspace::parse("marketing", &text).unwrap_err();
            assert!(said.contains(why), "{text}: {said}");
        }
    }

    #[test]
    fn what_is_written_reads_back_and_what_would_not_is_refused() {
        let w = Workspace {
            id: "marketing".into(),
            name: "Marketing: 茶 & more".into(),
            about: String::new(),
        };
        assert_eq!(w.check(), Ok(()));
        assert_eq!(Workspace::parse("marketing", &w.render()), Ok(w.clone()));
        for (id, name, about) in [
            ("", "x", ""),
            ("../x", "x", ""),
            ("x", "", ""),
            ("x", "a\nabout: b", ""),
            ("x", "x", "a\n---\nnotes"),
            ("x", &"n".repeat(MAX_NAME + 1), ""),
        ] {
            let w = Workspace {
                id: id.into(),
                name: name.into(),
                about: about.into(),
            };
            assert!(w.check().is_err(), "{w:?}");
        }
    }

    #[test]
    fn each_organization_has_its_own_and_a_wrong_one_is_listed_with_the_reason() {
        let root = testdir::TestDir::new("wr", "workspaces");
        let put = |org: &str, id: &str, text: &str| {
            let dir = folder_of(&root, org).join(id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(FILE), text).unwrap();
        };
        assert!(list(&root, orgs::DEFAULT).is_empty());
        put(orgs::DEFAULT, "marketing", MARKETING);
        put("tea", "marketing", &MARKETING.replace("Campaigns", "Tea"));
        put("tea", "Big Ideas", MARKETING);
        put("tea", "labs", "---\nname: Labs\n---\n");
        std::fs::create_dir_all(folder_of(&root, "tea").join("empty")).unwrap();
        std::fs::create_dir_all(folder_of(&root, "tea").join(".git")).unwrap();
        std::fs::write(folder_of(&root, "tea").join("notes.txt"), "x").unwrap();
        let of = |org: &str| {
            let all = list(&root, org);
            all.iter()
                .map(|l| (l.id.clone(), l.workspace.is_ok()))
                .collect::<Vec<_>>()
        };
        assert_eq!(of(orgs::DEFAULT), [("marketing".to_string(), true)]);
        assert_eq!(
            of("tea"),
            [("Big Ideas", false), ("labs", false), ("marketing", true)]
                .map(|(id, ok)| (id.to_string(), ok)),
            "a folder without a workspace.md is no workspace"
        );
        let tea = list(&root, "tea");
        assert!(missing(&tea, "empty").unwrap().contains("no workspace"));
        assert_eq!(missing(&tea, "marketing"), None);
        assert!(missing(&tea, "labs").unwrap().contains("mended"));
        assert!(missing(&tea, "sales").unwrap().contains("no workspace"));
        assert_eq!(tea[2].json(&[json!(4)])["about"], "Tea");
        assert_eq!(tea[2].json(&[json!(4)])["projects"], json!([4]));
    }
}
