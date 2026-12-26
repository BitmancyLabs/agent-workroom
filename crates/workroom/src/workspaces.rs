//! Workspaces: the parts of an organization, such as its marketing and its research. Each holds some of the
//! organization's projects. A workspace is a folder in its organization's own, with one file a person can read, change by
//! hand and copy with the rest:
//!
//! ```text
//! workspaces/
//!   marketing/
//!     workspace.md       the workspace: a header, then its standing notes
//! ```
//!
//! ```text
//! ---
//! schema_version: 1
//! name: Marketing
//! about: Campaigns, the newsletter and the shop window
//! rules.commands: ask
//! ---
//! Write as the house style says.
//! ```
//!
//! Which workspace a project is in is a word of its table in the settings file (`workspace = "marketing"`), beside its
//! organization's: the word names a workspace of that organization. A project without one is the organization's own.
//!
//! Besides its name and the line about it, it may have the limits an organization has ([`LIMIT_KEYS`]), with the same words,
//! and standing notes. A limit only narrows: an agent is held to the organization's and to the workspace's, whichever is
//! stricter (`engine/holds.rs`). The one limit it does not have is `sandbox.off`, which is about the whole computer. A file
//! with any other key is shown with what is wrong and not used, and the projects that name it are then held as strictly as a
//! limit goes ([`holding`]).
//!
//! And it may say which named agent and which workflow new tasks of its projects get (`agent: ID`, `workflow: ID`), where the
//! task and its project say nothing (`engine/for_project.rs`). Each must be there and be the organization's or this
//! workspace's own. Where one is not, the workspace stays usable, since its limits must go on holding: the lists say what is
//! wrong, and a task that would get it is refused. No request writes these two words yet; a change of the rest keeps them.
//!
//! The page and the API write the rest too, and set no limit that the organization does not leave to its workspaces
//! ([`may_not_limit`]). A Workroom from before they were read takes such a file for a wrong one and holds its projects to
//! nothing. It is no wall either: what keeps things apart is the organization.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::agent_files;
use crate::orgs::{self, id_ok, MAX_ABOUT, MAX_NAME, MAX_NOTES, SCHEMA_VERSION};

/// The keys a `workspace.md` header may have.
const KEYS: [&str; 11] = [
    "schema_version",
    "name",
    "about",
    "agent",
    "workflow",
    "rules.edits",
    "rules.commands",
    "rules.read_commands",
    "rules.other_tools",
    "messages.reach",
    "sessions.reach",
];
/// The limits a workspace may set: an organization's ([`orgs::LIMIT_KEYS`]) but `sandbox.off`.
pub const LIMIT_KEYS: [&str; 6] = [
    "rules.edits",
    "rules.commands",
    "rules.read_commands",
    "rules.other_tools",
    "messages.reach",
    "sessions.reach",
];
/// The file of a workspace, in its folder.
pub const FILE: &str = "workspace.md";
/// The most workspaces read of an organization, and the longest file read as one.
pub const MAX_WORKSPACES: usize = 100;
const MAX_FILE: u64 = (MAX_NOTES as u64) + 4096;

/// A workspace as its `workspace.md` says it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workspace {
    /// The folder's name: lower-case letters, digits and dashes.
    pub id: String,
    pub name: String,
    pub about: String,
    /// The named agent and the workflow that new tasks of its projects get, by their ids, as the file has them: whether
    /// they are there is not looked at here. Empty: it says none.
    pub agent: String,
    pub workflow: String,
    /// The file's body: what the author agents of its projects' tasks are told, after the organization's.
    pub notes: String,
    /// Its limits, each `(key, word)` of [`LIMIT_KEYS`], in that order.
    pub limits: Vec<(String, String)>,
}

/// The folder that holds an organization's workspaces.
pub fn folder_of(root: &Path, org: &str) -> PathBuf {
    orgs::folder_of(root, org).join("workspaces")
}

impl Workspace {
    /// Read a `workspace.md`. `id` is its folder's name.
    pub fn parse(id: &str, text: &str) -> Result<Workspace, String> {
        let (head, notes) = agent_files::header(text, &KEYS, "a workspace")?;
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
        let limit = |key: &&str| Some((key.to_string(), of(key)?));
        let it = Workspace {
            id: id.to_string(),
            name: of("name").unwrap_or_default(),
            about: of("about").unwrap_or_default(),
            agent: of("agent").unwrap_or_default(),
            workflow: of("workflow").unwrap_or_default(),
            limits: LIMIT_KEYS.iter().filter_map(limit).collect(),
            notes,
        };
        if it.name.trim().is_empty() {
            return Err("a workspace needs a name".into());
        }
        it.values_ok()?;
        Ok(it)
    }

    /// Every value as an organization's file wants it.
    fn values_ok(&self) -> Result<(), String> {
        agent_files::plain("name", &self.name, MAX_NAME)?;
        agent_files::plain("about", &self.about, MAX_ABOUT)?;
        if self.notes.len() > MAX_NOTES {
            return Err(format!("the notes are longer than {} KB", MAX_NOTES >> 10));
        }
        orgs::check_limits(&self.limits, &LIMIT_KEYS, "a workspace")
    }

    /// Whether it can be written: what its file would say is read back as the same workspace.
    pub fn check(&self) -> Result<(), String> {
        if !id_ok(&self.id) {
            return Err(format!(
                "{:?} is not a folder name of lower-case letters, digits and dashes",
                self.id
            ));
        }
        self.values_ok()?;
        if Workspace::parse(&self.id, &self.render())? != *self {
            return Err("its name or the line about it would not be read back as written".into());
        }
        Ok(())
    }

    /// What it says, as an organization's is given.
    pub fn json(&self) -> Value {
        let limits = self.limits.iter().map(|(k, w)| (k.clone(), json!(w)));
        let limits: serde_json::Map<String, Value> = limits.collect();
        let mut v = json!({"id": self.id, "name": self.name, "about": self.about, "notes": self.notes, "limits": limits});
        // Only where it says one: most name none.
        for (key, id) in [("agent", &self.agent), ("workflow", &self.workflow)] {
            if !id.is_empty() {
                v[key] = json!(id);
            }
        }
        v
    }

    /// The file's text. What a change does not name stays as it was.
    pub fn render(&self) -> String {
        let about = match self.about.as_str() {
            "" => String::new(),
            about => format!("about: {about}\n"),
        };
        let gets: String = [("agent", &self.agent), ("workflow", &self.workflow)]
            .iter()
            .filter(|(_, id)| !id.is_empty())
            .map(|(key, id)| format!("{key}: {id}\n"))
            .collect();
        let limits: String = self
            .limits
            .iter()
            .map(|(key, word)| format!("{key}: {word}\n"))
            .collect();
        let notes = match self.notes.as_str() {
            "" => String::new(),
            notes => format!("\n{notes}\n"),
        };
        format!(
            "---\nschema_version: {SCHEMA_VERSION}\nname: {}\n{about}{gets}{limits}---\n{notes}",
            self.name
        )
    }
}

/// Why a workspace of `org` may not be given `word` as its limit for `key`: the organization sets that one for everyone, or
/// is stricter itself, so the word would hold nothing back.
pub fn may_not_limit(org: &orgs::Org, key: &str, word: &str) -> Option<String> {
    org.set_for_everyone(key).or_else(|| {
        let most = org.limit(key)?;
        (org.held(key, word) != word).then(|| {
            format!(
                "{} holds {:?} to at most {most}: a workspace of it can only be stricter, and {word} is not",
                org.name,
                orgs::label_of(key)
            )
        })
    })
}

/// Whether an organization has a workspace of this id, also one whose file cannot be used.
pub fn is_there(root: &Path, org: &str, id: &str) -> bool {
    list(root, org).iter().any(|w| w.id == id)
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
            let link = behind_a_link(&folder, &folder.join(&id), &file);
            Listed {
                workspace: link.map_or_else(|| read(&id, &file), Err),
                file,
                id,
            }
        })
        .collect()
}

/// Why a workspace that is reached through a link is not used: what is behind a link can lie where an agent writes, or be
/// another organization's.
fn behind_a_link(folder: &Path, dir: &Path, file: &Path) -> Option<String> {
    let link = [folder, dir, file].into_iter().find(|at| is_link(at))?;
    Some(format!(
        "it is a link to somewhere else ({})",
        link.display()
    ))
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

/// The workspace that holds the projects of `org` which name `id`, as its file says it now, or why it cannot be used: such
/// projects are then held as strictly as a limit goes. `None` as `root`: there is no settings folder.
pub fn holding(root: Option<&Path>, org: &str, id: &str) -> Result<Workspace, String> {
    let none = || format!("its organization has no workspace {id:?}");
    let root = root.filter(|_| id_ok(id)).ok_or_else(none)?;
    let folder = folder_of(root, org);
    let dir = folder.join(id);
    let file = dir.join(FILE);
    if let Some(why) = behind_a_link(&folder, &dir, &file) {
        return Err(why);
    }
    match file.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(none()),
        _ => read(id, &file),
    }
}

/// Why nothing can be for the workspace `id` of `org` (`workspace: ID` in a named agent's or a workflow's file): it is not
/// there, or its own file cannot be used. What says so is offered nowhere.
pub fn cannot_be_for(root: Option<&Path>, org: &str, id: &str) -> Option<String> {
    let why = holding(root, org, id).err()?;
    Some(format!(
        "it is for the workspace {id:?}, which cannot be used: {why}"
    ))
}

/// What a workspace says new tasks of its projects get: `word` is one of its two words, the named agent or the workflow.
/// Empty where it says none, also where the rest of its file is wrong, and where there is no such workspace. An error where
/// it cannot be used and names one, or cannot be read, so that nobody knows: nothing else is put in its place.
pub fn gets(
    root: Option<&Path>,
    org: &str,
    id: &str,
    word: fn(Workspace) -> String,
) -> Result<String, String> {
    let why = match holding(root, org, id) {
        Ok(w) => return Ok(word(w)),
        Err(why) => why,
    };
    let Some(folder) = root.filter(|_| id_ok(id)).map(|r| folder_of(r, org)) else {
        return Ok(String::new());
    };
    let dir = folder.join(id);
    let file = dir.join(FILE);
    let gone = behind_a_link(&folder, &dir, &file).is_none()
        && matches!(file.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
    let refused = format!("the workspace {id:?} cannot be used: {why}");
    let listed = Listed {
        id: id.to_string(),
        file,
        workspace: Err(why),
    };
    match listed.into_said().map(word) {
        Some(said) if said.is_empty() => Ok(said),
        None if gone => Ok(String::new()),
        _ => Err(refused),
    }
}

/// What is wrong with the word a project names its workspace by, where it names none that can be used.
pub fn missing(all: &[Listed], word: &str) -> Option<String> {
    match all.iter().find(|l| l.id == word).map(|l| &l.workspace) {
        Some(Ok(_)) => None,
        Some(Err(why)) => Some(format!(
            "the workspace {word:?} cannot be used, and until that is mended the strictest limits hold here: {why}"
        )),
        None => Some(format!(
            "its organization has no workspace {word:?}, so it is in none, and the strictest limits hold here until \
             that word is changed or taken out"
        )),
    }
}

impl Listed {
    /// As the page is given it, with the ids of the projects that name it.
    pub fn json(&self, projects: &[Value]) -> Value {
        match &self.workspace {
            Ok(w) => {
                let mut v = w.json();
                v["ok"] = json!(true);
                v["projects"] = json!(projects);
                v
            }
            Err(why) => json!({"id": self.id, "ok": false, "problem": why, "projects": projects}),
        }
    }

    /// Its name and what it says its new tasks get, from the text alone where its file is wrong. None where the file cannot
    /// be read; what is behind a link is not.
    pub fn into_said(self) -> Option<Workspace> {
        if let Ok(w) = self.workspace {
            return Some(w);
        }
        let dir = self.file.parent()?;
        if behind_a_link(dir.parent()?, dir, &self.file).is_some() {
            return None;
        }
        let text = std::fs::read_to_string(&self.file).ok()?;
        let said = |key: &str| agent_files::said_word(&text, key);
        Some(Workspace {
            name: said("name").unwrap_or_else(|| self.id.clone()),
            agent: said("agent").unwrap_or_default(),
            workflow: said("workflow").unwrap_or_default(),
            id: self.id,
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARKETING: &str = "---\nschema_version: 1\nname: Marketing\nabout: Campaigns\n---\n";

    /// A file with these lines in its header, and these notes.
    fn file(head: &str, notes: &str) -> String {
        format!("---\nschema_version: 1\nname: Lab\n{head}---\n{notes}")
    }

    #[test]
    fn it_has_an_organizations_limits_with_the_same_words_but_the_computers() {
        let of_orgs = orgs::LIMIT_KEYS.iter().filter(|k| **k != "sandbox.off");
        assert_eq!(LIMIT_KEYS.to_vec(), of_orgs.copied().collect::<Vec<_>>());
        for key in LIMIT_KEYS {
            assert!(KEYS.contains(&key), "{key}");
            for word in orgs::limit_words(key) {
                let w = Workspace::parse("lab", &file(&format!("{key}: {word}\n"), "")).unwrap();
                assert_eq!(w.limits, [(key.to_string(), word.to_string())]);
                assert_eq!(Workspace::parse("lab", &w.render()), Ok(w));
            }
            // "only" is the organization's word alone.
            let strictest = orgs::strictest(key);
            for word in ["", "maybe", &format!("only {strictest}")] {
                let said = Workspace::parse("lab", &file(&format!("{key}: {word}\n"), ""));
                assert!(said.unwrap_err().contains(key), "{key}: {word}");
            }
        }
        for key in ["sandbox.off: never", "agent.egress: example.com:443"] {
            let said = Workspace::parse("lab", &file(&format!("{key}\n"), "")).unwrap_err();
            assert!(said.contains("not a key a workspace has"), "{said}");
        }
    }

    /// Every word of the organization with every word of a workspace: one as strict or stricter may be set, a looser one not,
    /// and none at all where the organization's is the same for everyone.
    #[test]
    fn a_limit_is_only_set_where_the_organization_leaves_it_and_never_looser() {
        for key in LIMIT_KEYS {
            // From the loosest to the strictest.
            let words: &[&str] = match key {
                "rules.read_commands" => &["allow", "ask"],
                reach if reach.ends_with(".reach") => &["goal", "project", "family", "off"],
                _ => &["allow", "ask", "deny"],
            };
            let (mut known, mut here) = (orgs::limit_words(key).to_vec(), words.to_vec());
            known.sort();
            here.sort();
            assert_eq!(known, here, "{key}: every word is tried");
            for (w, word) in words.iter().enumerate() {
                let mut org = orgs::Org::builtin();
                assert_eq!(may_not_limit(&org, key, word), None, "{key}: {word}");
                for (o, most) in words.iter().enumerate() {
                    org.limits = vec![(key.to_string(), most.to_string())];
                    org.only.clear();
                    let why = may_not_limit(&org, key, word);
                    assert_eq!(why.is_none(), w >= o, "{key}: {most}, {word}: {why:?}");
                    assert_eq!(org.set_for_everyone(key), None);
                    org.only.push(key.to_string());
                    let why = may_not_limit(&org, key, word).unwrap();
                    assert!(why.starts_with("Default sets ") && why.contains("for everyone"));
                    assert_eq!(Some(why), org.set_for_everyone(key));
                }
            }
        }
    }

    #[test]
    fn its_notes_are_as_long_as_an_organizations_and_written_back_with_its_limits() {
        let root = testdir::TestDir::new("wr", "workspace-notes");
        let dir = folder_of(&root, orgs::DEFAULT).join("lab");
        std::fs::create_dir_all(&dir).unwrap();
        let long = "n".repeat(MAX_NOTES);
        let text = file("messages.reach: off\nrules.edits: ask\n", &long);
        std::fs::write(dir.join(FILE), &text).unwrap();
        let w = holding(Some(&root), orgs::DEFAULT, "lab").unwrap();
        assert_eq!(w.notes, long);
        assert_eq!(w.limits[0].0, "rules.edits", "in the keys' own order");
        assert_eq!(w.check(), Ok(()));
        save(&root, orgs::DEFAULT, &w).unwrap();
        assert_eq!(holding(Some(&root), orgs::DEFAULT, "lab"), Ok(w));
        let said = Workspace::parse("lab", &file("", &format!("{long}n"))).unwrap_err();
        assert!(said.contains("longer than 16 KB"), "{said}");
    }

    #[test]
    fn one_that_is_missing_broken_a_link_or_anothers_holds_nobody_as_it_says() {
        let root = testdir::TestDir::new("wr", "workspace-holding");
        let put = |org: &str, id: &str, text: &str| {
            let dir = folder_of(&root, org).join(id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(FILE), text).unwrap();
        };
        let why = |org: &str, id: &str| holding(Some(&root), org, id).unwrap_err();
        put("tea", "lab", &file("", ""));
        assert!(holding(Some(&root), "tea", "lab").is_ok());
        assert!(why(orgs::DEFAULT, "lab").contains("no workspace"));
        assert!(why("tea", "../lab").contains("no workspace"));
        assert!(holding(None, "tea", "lab").is_err());
        std::fs::create_dir_all(folder_of(&root, "tea").join("empty")).unwrap();
        assert!(why("tea", "empty").contains("no workspace"));
        put("tea", "odd", &file("rules.network: ask\n", ""));
        assert!(why("tea", "odd").contains("rules.network"));
        put("tea", "long", &"x".repeat(MAX_FILE as usize + 1));
        assert!(why("tea", "long").contains("too long"));
        // A link at each place, the last of them to nothing.
        let link = |to: &Path, at: &Path| std::os::unix::fs::symlink(to, at).unwrap();
        let tea = folder_of(&root, "tea");
        link(&tea.join("lab"), &tea.join("dir"));
        std::fs::create_dir_all(tea.join("file")).unwrap();
        link(&tea.join("lab").join(FILE), &tea.join("file").join(FILE));
        std::fs::create_dir_all(orgs::folder_of(&root, "lent")).unwrap();
        link(&tea, &folder_of(&root, "lent"));
        std::fs::create_dir_all(tea.join("gone")).unwrap();
        link(Path::new("/no/such"), &tea.join("gone").join(FILE));
        for (org, id) in [
            ("tea", "dir"),
            ("tea", "file"),
            ("lent", "lab"),
            ("tea", "gone"),
        ] {
            assert!(why(org, id).contains("is a link"), "{org}/{id}");
            // The lists say the same, and no project is put in it.
            let listed = list(&root, org).into_iter().find(|l| l.id == id).unwrap();
            assert_eq!(listed.workspace, Err(why(org, id)));
            assert!(load(&root, org, id).unwrap_err().contains("is a link"));
            let said = missing(&list(&root, org), id).unwrap();
            assert!(said.contains("is a link"), "{said}");
        }
    }

    #[test]
    fn what_its_new_tasks_get_is_read_and_never_stops_its_limits() {
        let root = testdir::TestDir::new("wr", "workspace-gets");
        let put = |id: &str, text: &str| {
            let dir = folder_of(&root, "tea").join(id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(FILE), text).unwrap();
        };
        let gets = |id: &str| {
            let of = |word| gets(Some(&root), "tea", id, word);
            (of(|w| w.agent), of(|w| w.workflow))
        };
        let none = || (Ok(String::new()), Ok(String::new()));
        let both = "agent: editor\nworkflow: letter\nrules.edits: ask\n";
        put("lab", &file(both, "Notes.\n"));
        let w = holding(Some(&root), "tea", "lab").unwrap();
        assert_eq!(w.render(), file(both, "\nNotes.\n"));
        assert_eq!(w.check(), Ok(()));
        assert_eq!(gets("lab"), (Ok("editor".into()), Ok("letter".into())));
        // A word that names nothing there can be: the workspace goes on holding.
        put("lab", &file("agent: Big Editor\nrules.edits: ask\n", ""));
        let w = holding(Some(&root), "tea", "lab").unwrap();
        assert_eq!((w.agent.as_str(), w.limits.len()), ("Big Editor", 1));
        // One that cannot be used says so for what its text names, and else names nothing.
        put("real", &file("agent: editor\n", ""));
        let tea = folder_of(&root, "tea");
        std::os::unix::fs::symlink(tea.join("real"), tea.join("linked")).unwrap();
        let said = |id: &str| {
            let of = list(&root, "tea").into_iter().find(|l| l.id == id).unwrap();
            of.into_said().map(|w| (w.name, w.agent, w.workflow))
        };
        let text = file("rules.odd: ask\n workflow : letter # ours\n", "");
        put("lab", &text);
        let (agent, workflow) = gets("lab");
        assert_eq!(agent, Ok(String::new()));
        assert!(workflow.unwrap_err().contains("rules.odd"));
        let lab = |workflow: &str| Some(("Lab".into(), String::new(), workflow.into()));
        assert_eq!(said("lab"), lab("letter"));
        put("lab", &file("rules.odd: ask\n", "agent: in the notes\n"));
        assert_eq!(gets("lab"), none());
        assert_eq!(said("lab"), lab(""));
        assert_eq!(gets("gone"), none());
        // What cannot be read could name anything: what is behind a link is not read, and nothing is for it.
        std::fs::create_dir_all(tea.join("shut").join(FILE)).unwrap();
        for (id, word) in [("linked", "is a link"), ("shut", "cannot be read")] {
            let (agent, workflow) = gets(id);
            assert!(agent.unwrap_err().contains(word), "{id}");
            assert!(workflow.unwrap_err().contains(word), "{id}");
            assert_eq!(said(id), None);
        }
        let why = |org: &str, id: &str| cannot_be_for(Some(&root), org, id);
        assert_eq!(why("tea", "real"), None);
        assert!(why("tea", "linked").unwrap().contains("is a link"));
        assert!(why("tea", "lab").unwrap().contains("rules.odd"));
        for (org, id) in [("tea", "gone"), (orgs::DEFAULT, "real")] {
            assert!(why(org, id).unwrap().contains("no workspace"), "{org}/{id}");
        }
    }

    #[test]
    fn a_file_that_is_wrong_is_refused_with_the_reason() {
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
                "rules.commands is",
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
            ..Workspace::default()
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
                ..Workspace::default()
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
