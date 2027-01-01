//! Organizations: a person's agents, grouped. One person may have several, in any field: a software studio, a
//! newsroom, a research desk. An organization is a folder of plain files that a person can read, change by hand, copy
//! and keep in git. The page and a text editor change the same files; neither keeps a copy of its own.
//!
//! ```text
//! config.toml            the machine's settings: accounts, rules, network, folders, which project is in which org
//! org.md                 the built-in organization `default` (optional)
//! agents/                its named agents, as before there were organizations
//! workflows/             its workflows, one YAML file each (`workflows/`)
//! orgs/
//!   newsroom/
//!     org.md             the organization: a header, then its standing notes
//!     agents/            its named agents, one file each (`agent_files.rs`)
//!     workflows/         its workflows
//! ```
//!
//! The settings folder itself is the organization `default`: its `agents/` folder is the one named agents were
//! always in, so a setup from before organizations works unchanged, with nothing moved. Its `org.md` is optional;
//! every other organization needs one:
//!
//! ```text
//! ---
//! schema_version: 1
//! name: Newsroom
//! about: Drafts and checks the weekly letter
//! ---
//! Write in plain words. Name a source for every figure.
//! ```
//!
//! Only these three keys are read, each one line of plain text; the rest of the file is the organization's standing
//! notes, which the author agent of each of its tasks is given. A file with any other key, another
//! `schema_version`, or a value that is not plain is shown with what is wrong, and the organization is not used:
//! its agents are not offered and no task is made in it, so a task never runs with half of what the person wrote.
//! One named agent's file that is wrong is shown the same way and left out alone; the organization's other agents
//! still load.
//!
//! An organization's files hold nothing of the machine: no sign-in, key, host name or path. They have no key that
//! could: an agent names an account by its id, and the account itself stays in the settings file. So an
//! organization cannot widen what the settings allow. It has no key for network or folders at all. Its limits
//! ([`LIMIT_KEYS`]: the rules, and which other items its agents may message or read) only narrow: each is the most
//! its agents may do, whatever this computer's or a project's settings say, and a looser setting there is held to
//! it. A file copied from someone else can make its agents ask more, never less. A limit written `only WORD` is set for
//! everyone: it holds as WORD does, and what its workspaces and projects say otherwise counts where it is stricter.
//!
//! One limit holds for every organization's agents and not for its own alone: `sandbox.off`, what may run with no
//! sandbox ([`sandbox_off_cap`]). What runs with none can read the files of every organization of this computer. For the
//! same reason the limit holds until something runs with no sandbox, and is no wall after: that program could change
//! this file too.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::settings::sandbox_off::{SandboxOff, When, SANDBOX_OFF};

use crate::agent_files;
pub use crate::names::{file_id_ok as id_ok, DEFAULT_ORG as DEFAULT};

/// The keys an `org.md` header may have, in the order they are written.
pub const KEYS: [&str; 10] = [
    "schema_version",
    "name",
    "about",
    "rules.edits",
    "rules.commands",
    "rules.read_commands",
    "rules.other_tools",
    "messages.reach",
    "sessions.reach",
    SANDBOX_OFF,
];
/// The limits an organization may set: settings of this computer's, by the same keys and words, that the
/// organization can only make stricter for its own agents ([`Org::rules_cap`], [`Org::reach_cap`]).
pub const LIMIT_KEYS: [&str; 7] = [
    "rules.edits",
    "rules.commands",
    "rules.read_commands",
    "rules.other_tools",
    "messages.reach",
    "sessions.reach",
    SANDBOX_OFF,
];

/// The words a limit takes: its setting's own.
pub fn limit_words(key: &str) -> &'static [&'static str] {
    use crate::settings::Shape;
    if key == SANDBOX_OFF {
        return &When::WORDS;
    }
    match crate::settings::setting(key).map(|s| s.shape) {
        Some(Shape::Rule(words)) | Some(Shape::Word(words)) if LIMIT_KEYS.contains(&key) => words,
        _ => &[],
    }
}

/// A limit as a person reads it: its setting's own label.
pub(crate) fn label_of(key: &str) -> &str {
    crate::settings::setting(key).map_or(key, |s| s.label)
}

/// The word of a limit that lets the least through: what an organization's limits are taken as while its file cannot be
/// used.
pub fn strictest(key: &str) -> &'static str {
    if key == SANDBOX_OFF {
        When::Never.word()
    } else if key.ends_with(".reach") {
        "off"
    } else {
        "ask"
    }
}

/// How far a reach of messages or sessions goes: off least, then the item's family, its project, its goal.
pub fn reach_rank(word: &str) -> u8 {
    match word {
        "family" => 1,
        "project" => 2,
        "goal" => 3,
        _ => 0,
    }
}

/// The one of two reaches that goes less far.
pub fn stricter_reach<'a>(a: &'a str, b: &'a str) -> &'a str {
    if reach_rank(b) < reach_rank(a) {
        b
    } else {
        a
    }
}

/// The one of two words of a limit's setting that lets less through; `a` where they let the same through.
pub fn stricter<'a>(key: &str, a: &'a str, b: &'a str) -> &'a str {
    if key.ends_with(".reach") {
        return stricter_reach(a, b);
    }
    let b_is = if key == SANDBOX_OFF {
        When::of(Some(b)) < When::of(Some(a))
    } else {
        let rank = |w: &str| match w {
            "allow" => 2,
            "ask" => 1,
            _ => 0,
        };
        rank(b) < rank(a)
    };
    if b_is {
        b
    } else {
        a
    }
}

/// Whether each limit is one of `keys` with a word of its setting. `what` has them: "an organization".
pub(crate) fn check_limits(
    limits: &[(String, String)],
    keys: &[&str],
    what: &str,
) -> Result<(), String> {
    for (key, word) in limits {
        if !keys.contains(&key.as_str()) {
            return Err(format!("{key} is not a limit {what} has"));
        }
        let words = limit_words(key);
        if !words.contains(&word.as_str()) {
            return Err(format!(
                "{key} is {}, not {word:?}",
                crate::words::or_list(words)
            ));
        }
    }
    Ok(())
}

/// The one version of the file this program reads.
pub const SCHEMA_VERSION: &str = "1";
/// The longest standing notes.
pub const MAX_NOTES: usize = agent_files::MAX_INSTRUCTIONS;
pub(crate) const MAX_NAME: usize = 60;
pub(crate) const MAX_ABOUT: usize = 300;
/// The most organizations read from the folder.
const MAX_ORGS: usize = 100;

/// An organization as its `org.md` says it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Org {
    /// The folder's name: lower-case letters, digits and dashes. `default` is the built-in one.
    pub id: String,
    pub name: String,
    pub about: String,
    /// The file's body: what the organization's author agents are told.
    pub notes: String,
    /// Its limits, each `(key, word)` of [`LIMIT_KEYS`], in that order. None: no limit, the settings decide.
    pub limits: Vec<(String, String)>,
    /// The limits its file says are set for everyone (`rules.commands: only ask`), by their keys. Each holds as its plain
    /// word does, and a stricter word that a workspace or a project has already still counts; no new one is set there
    /// ([`Org::set_for_everyone`]).
    pub only: Vec<String>,
}

/// The settings folder, which holds the organizations.
pub fn root() -> Option<PathBuf> {
    crate::settings::file_path().and_then(|p| p.parent().map(Path::to_path_buf))
}

/// The organization's folder: the settings folder for `default`, `orgs/ID` in it for another.
pub fn folder_of(root: &Path, id: &str) -> PathBuf {
    if id == DEFAULT {
        root.to_path_buf()
    } else {
        root.join("orgs").join(id)
    }
}

/// What an organization's folder holds that Workroom reads. For the default one that is beside the settings file, and a
/// backup that cannot go by what that file says copies these (`backup.rs`): one that is missing here is in no such copy.
pub const PARTS: [&str; 6] = [
    "org.md",
    "agents",
    "workflows",
    "prompts",
    "goals",
    "workspaces",
];

/// The part `name` of the organization's folder, which is one of [`PARTS`].
pub fn part_of(root: &Path, id: &str, name: &str) -> PathBuf {
    debug_assert!(PARTS.contains(&name), "{name} is not in orgs::PARTS");
    folder_of(root, id).join(name)
}

/// The folder of the organization's named agents.
pub fn agents_of(root: &Path, id: &str) -> PathBuf {
    part_of(root, id, "agents")
}

impl Org {
    /// The built-in organization when it has no `org.md`: a name and no notes.
    pub fn builtin() -> Org {
        Org {
            id: DEFAULT.into(),
            name: "Default".into(),
            ..Org::default()
        }
    }

    pub fn check(&self) -> Result<(), String> {
        if !id_ok(&self.id) {
            return Err(format!(
                "{:?} is not a folder name of lower-case letters, digits and dashes",
                self.id
            ));
        }
        if self.name.trim().is_empty() {
            return Err("an organization needs a name".into());
        }
        agent_files::plain("name", &self.name, MAX_NAME)?;
        agent_files::plain("about", &self.about, MAX_ABOUT)?;
        if self.notes.len() > MAX_NOTES {
            return Err(format!("the notes are longer than {} KB", MAX_NOTES >> 10));
        }
        check_limits(&self.limits, &LIMIT_KEYS, "an organization")
    }

    /// The same organization with these limits as well: of each key the stricter word of both.
    pub fn with_limits(mut self, more: &[(String, String)]) -> Org {
        for (key, word) in more {
            let word = self.held(key, word).to_string();
            self.limits.retain(|(k, _)| k != key);
            self.limits.push((key.clone(), word));
        }
        self
    }

    /// The word of one limit, when the organization sets it.
    pub fn limit(&self, key: &str) -> Option<&str> {
        self.limits
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, w)| w.as_str())
    }

    /// Why none of its workspaces and projects may set a word of their own for `key`, where it sets that limit for everyone.
    /// One they have already is only ever taken out.
    pub fn set_for_everyone(&self, key: &str) -> Option<String> {
        let word = self
            .limit(key)
            .filter(|_| self.only.iter().any(|k| k == key))?;
        Some(format!(
            "{} sets {:?} for everyone in it ({word}), so no workspace or project of it can set it",
            self.name,
            label_of(key)
        ))
    }

    /// The most its agents' rules may let through: each rule it limits, and "allow" (no limit) for the rest. Taken
    /// with [`agent::rules::Rules::stricter`] over the rules the settings give, so it only narrows them.
    pub fn rules_cap(&self) -> agent::rules::Rules {
        use agent::rules::Answer;
        let answer = |key: &str| match self.limit(key) {
            Some("deny") => Answer::Deny,
            Some("ask") => Answer::Ask,
            _ => Answer::Allow,
        };
        agent::rules::Rules {
            edits: answer("rules.edits"),
            commands: answer("rules.commands"),
            other_tools: answer("rules.other_tools"),
            read_commands: self.limit("rules.read_commands") != Some("ask"),
        }
    }

    /// A reach (`messages.reach`, `sessions.reach`) as the organization lets its agents have it: the settings' word,
    /// held to the organization's limit when that goes less far.
    pub fn reach_cap<'a>(&'a self, key: &str, settings: &'a str) -> &'a str {
        match self.limit(key) {
            Some(cap) => stricter_reach(settings, cap),
            None => settings,
        }
    }

    /// The word a setting's value (`word`) keeps in this organization: the stricter of it and the limit, for a key
    /// the organization limits; the word itself for any other key. The page's "where each value comes from" says
    /// it, and it is what [`Org::rules_cap`] and [`Org::reach_cap`] hold agents to.
    pub fn held<'a>(&'a self, key: &str, word: &'a str) -> &'a str {
        self.limit(key).map_or(word, |cap| stricter(key, word, cap))
    }

    /// Read an `org.md`. `id` is its folder's name.
    pub fn parse(id: &str, text: &str) -> Result<Org, String> {
        let (head, notes) = agent_files::header(text, &KEYS, "an organization")?;
        let mut org = Org {
            id: id.to_string(),
            notes,
            ..Org::default()
        };
        let mut version = None;
        for (key, v) in head {
            match key {
                "schema_version" => version = Some(v),
                "name" => org.name = v,
                "about" => org.about = v,
                // `sandbox.off` holds for this whole computer already, and takes no `only`.
                limit => match v.strip_prefix("only ").filter(|_| limit != SANDBOX_OFF) {
                    Some(word) => {
                        org.only.push(limit.to_string());
                        org.limits
                            .push((limit.to_string(), word.trim().to_string()));
                    }
                    None => org.limits.push((limit.to_string(), v)),
                },
            }
        }
        org.limits
            .sort_by_key(|(k, _)| LIMIT_KEYS.iter().position(|l| l == k));
        org.only
            .sort_by_key(|k| LIMIT_KEYS.iter().position(|l| l == k));
        match version.as_deref() {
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
        org.check()?;
        Ok(org)
    }

    /// The file's text.
    pub fn render(&self) -> String {
        let mut out = format!(
            "---\nschema_version: {SCHEMA_VERSION}\nname: {}\n",
            self.name
        );
        if !self.about.is_empty() {
            out.push_str(&format!("about: {}\n", self.about));
        }
        for (key, word) in &self.limits {
            let only = if self.only.contains(key) { "only " } else { "" };
            out.push_str(&format!("{key}: {only}{word}\n"));
        }
        out.push_str("---\n");
        if !self.notes.is_empty() {
            out.push('\n');
            out.push_str(&self.notes);
            out.push('\n');
        }
        out
    }

    pub fn json(&self) -> Value {
        let limits: serde_json::Map<String, Value> = self
            .limits
            .iter()
            .map(|(k, w)| (k.clone(), json!(w)))
            .collect();
        let mut v = json!({"id": self.id, "name": self.name, "about": self.about, "notes": self.notes, "limits": limits});
        if !self.only.is_empty() {
            v["only"] = json!(self.only);
        }
        v
    }
}

/// One organization as its files are now, or why it cannot be used. `Ok(None)`: there is no such organization.
pub fn read(root: &Path, id: &str) -> Result<Option<Org>, String> {
    if !id_ok(id) {
        return Ok(None);
    }
    let dir = folder_of(root, id);
    let file = dir.join("org.md");
    if id != DEFAULT && !dir.is_dir() {
        return Ok(None);
    }
    match std::fs::metadata(&file) {
        Err(_) if id == DEFAULT => Ok(Some(Org::builtin())),
        Err(_) => Err("its folder has no org.md (when an organization is removed, the files it does not remove stay in its folder: add an organization with this id to use them again, or take the folder away)".into()),
        Ok(m) if m.len() > (MAX_NOTES as u64) + 4096 => {
            Err("org.md: the file is too long to be an organization".into())
        }
        Ok(_) => std::fs::read_to_string(&file)
            .map_err(|e| format!("org.md cannot be read: {e}"))
            .and_then(|t| Org::parse(id, &t).map_err(|why| format!("org.md: {why}")))
            .map(Some),
    }
}

/// The organization a task is made in: as its files say it now. One that is not there, or whose `org.md` is wrong,
/// is refused with the reason.
pub fn load(root: &Path, id: &str) -> Result<Org, String> {
    match read(root, id) {
        Ok(Some(org)) => Ok(org),
        Ok(None) => Err(format!(
            "there is no organization {id:?} ({} has no such folder with an org.md)",
            root.join("orgs").display()
        )),
        Err(why) => Err(cannot_use(id, &why)),
    }
}

/// Why a project of the organization `id` may not be given a word of its own for `key` ([`Org::set_for_everyone`]). None too
/// where the organization's file cannot be read: its projects are then held as strictly as a limit goes, whatever they say.
pub fn project_may_not_set(root: Option<&Path>, id: &str, key: &str) -> Option<String> {
    read(root?, id).ok()??.set_for_everyone(key)
}

/// Why an organization that is there cannot be used, in words.
pub fn cannot_use(id: &str, why: &str) -> String {
    format!("the organization {id:?} cannot be used: {why}")
}

/// One organization of the folder: what its `org.md` says, or why it is not used, and each file of its `agents/`.
pub struct Listed {
    pub id: String,
    pub folder: PathBuf,
    pub org: Result<Org, String>,
    pub agents: Vec<agent_files::Listed>,
}

/// The names of the folders that hold an organization each, the built-in one's aside.
pub(crate) fn folders(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root.join("orgs"))
        .map(|read| {
            read.flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names.truncate(MAX_ORGS);
    names
}

/// Every organization: the built-in one first, then each folder of `orgs/` by name. A folder whose name cannot be
/// an organization's is listed with that said. Files that are not folders, and names that start with a dot, are
/// not organizations.
pub fn list(root: &Path) -> Vec<Listed> {
    let names = folders(root);
    let one = |id: String, org: Result<Org, String>| Listed {
        folder: folder_of(root, &id),
        agents: agent_files::list(&agents_of(root, &id)),
        org,
        id,
    };
    let mut out = vec![one(
        DEFAULT.into(),
        read(root, DEFAULT).map(|o| o.unwrap_or_else(Org::builtin)),
    )];
    for name in names {
        let org = if name == DEFAULT {
            Err(
                "default is the built-in organization, whose files are beside the settings file"
                    .into(),
            )
        } else if !id_ok(&name) {
            Err("its folder name is not lower-case letters, digits and dashes".into())
        } else {
            read(root, &name).and_then(|o| o.ok_or_else(|| "its folder cannot be read".into()))
        };
        // `orgs/default` would otherwise be shown with the built-in one's folder and agents.
        if name == DEFAULT {
            out.push(Listed {
                folder: root.join("orgs").join(DEFAULT),
                agents: Vec::new(),
                org,
                id: name,
            });
        } else {
            out.push(one(name, org));
        }
    }
    out
}

/// What may run with no sandbox on this computer: the settings' word (`off`), held to its organizations. Their files are
/// read only when the settings let something through.
pub fn sandbox_off_here(off: SandboxOff) -> SandboxOff {
    match root() {
        Some(root) if off.switched_on() => off.held_to(sandbox_off_cap(&root)),
        _ => off,
    }
}

/// The most that the organizations of this computer let run with no sandbox: the word of the strictest one, and `always`
/// when none has such a limit. One whose `org.md` is there and cannot be used counts as the strictest, since what it
/// asks for cannot be read, and so does a folder of organizations that cannot be read. A folder with no `org.md` is what
/// is left of an organization that was removed, and asks for nothing.
pub fn sandbox_off_cap(root: &Path) -> When {
    let gone = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    let cap = |id: &str, file: &Path| match std::fs::symlink_metadata(file) {
        Err(e) if gone(&e) => When::Always,
        _ => match read(root, id) {
            Ok(Some(org)) => org
                .limit(SANDBOX_OFF)
                .map_or(When::Always, |word| When::of(Some(word))),
            _ => When::Never,
        },
    };
    let mut strictest = cap(DEFAULT, &root.join("org.md"));
    let folders = match std::fs::read_dir(root.join("orgs")) {
        Ok(folders) => folders,
        Err(e) if gone(&e) => return strictest,
        Err(_) => return When::Never,
    };
    for folder in folders {
        let Ok(folder) = folder else {
            return When::Never;
        };
        let name = folder.file_name().to_string_lossy().into_owned();
        // As `list` has it: a file beside the folders is none, nor is a name that starts with a dot.
        if name.starts_with('.') || !folder.path().is_dir() {
            continue;
        }
        // `orgs/default` is not the built-in one, and cannot be used.
        let id = if name == DEFAULT { "" } else { name.as_str() };
        strictest = strictest.min(cap(id, &folder.path().join("org.md")));
    }
    strictest
}

/// A named agent whose file can be read, with the tools (MCP servers) it names.
pub struct ToolUser {
    pub org: String,
    pub agent: String,
    pub name: String,
    pub tools: Vec<String>,
    pub file: PathBuf,
}

/// Every named agent of every organization that names a tool.
pub fn tool_users(root: &Path) -> Vec<ToolUser> {
    let mut out = Vec::new();
    for org in list(root) {
        for listed in org.agents {
            let Ok(a) = listed.agent else { continue };
            if !a.tools.is_empty() {
                out.push(ToolUser {
                    org: org.id.clone(),
                    agent: a.id,
                    name: a.name,
                    tools: a.tools,
                    file: listed.file,
                });
            }
        }
    }
    out
}

/// Write an organization's `org.md`, in place of the one it has, and make the folders beside it. Written whole,
/// then moved into place.
pub fn save(root: &Path, org: &Org) -> Result<PathBuf, String> {
    org.check()?;
    let dir = folder_of(root, &org.id);
    for d in [dir.clone(), dir.join("agents"), dir.join("workflows")] {
        std::fs::create_dir_all(&d).map_err(|e| format!("cannot make {}: {e}", d.display()))?;
    }
    let path = dir.join("org.md");
    crate::fsutil::write_atomic(
        &path,
        org.render().as_bytes(),
        crate::fsutil::WriteOpts::PLAIN,
    )
    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// The name a record actor has for an agent at work in an organization: `agent:ID` in the built-in one, as before
/// there were organizations, and `agent:ORG/ID` in another, so two organizations' agents are never one actor.
pub fn agent_actor(org: &str, agent: &str) -> String {
    if org.is_empty() || org == DEFAULT {
        format!("agent:{agent}")
    } else {
        format!("agent:{org}/{agent}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Org {
        Org {
            id: "newsroom".into(),
            name: "Newsroom".into(),
            about: "Drafts and checks the weekly letter".into(),
            notes: "Write in plain words.\n\n- name a source".into(),
            ..Org::default()
        }
    }

    fn scratch(name: &str) -> testdir::TestDir {
        testdir::TestDir::new("workroom-orgs", name)
    }

    #[test]
    fn an_org_file_reads_back_as_it_was_written() {
        let org = sample();
        let text = org.render();
        assert!(
            text.starts_with("---\nschema_version: 1\nname: Newsroom\n"),
            "{text}"
        );
        assert_eq!(Org::parse("newsroom", &text), Ok(org.clone()));
        let bare = Org {
            about: String::new(),
            notes: String::new(),
            ..org
        };
        assert_eq!(
            bare.render(),
            "---\nschema_version: 1\nname: Newsroom\n---\n"
        );
        assert_eq!(Org::parse("newsroom", &bare.render()), Ok(bare));
    }

    #[test]
    fn a_file_closed_to_others_stays_closed_when_it_is_written_again() {
        use std::os::unix::fs::PermissionsExt;
        let root = testdir::TestDir::new("workroom", "org-closed");
        let file = save(root.path(), &sample()).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        save(root.path(), &sample()).unwrap();
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    }

    /// `only ask` holds as `ask` does, is written back as it was, and is no word of its own anywhere else.
    #[test]
    fn a_limit_set_for_everyone_holds_as_its_plain_word() {
        let file = |line: &str| format!("---\nschema_version: 1\nname: Home\n{line}\n---\n");
        let org = Org::parse("home", &file("rules.commands: only ask")).unwrap();
        assert_eq!(org.limit("rules.commands"), Some("ask"));
        assert_eq!(org.only, ["rules.commands"]);
        assert_eq!(org.render(), file("rules.commands: only ask"));
        assert_eq!(org.json()["limits"]["rules.commands"], "ask");
        assert_eq!(org.json()["only"], json!(["rules.commands"]));
        let plain = Org::parse("home", &file("rules.commands: ask")).unwrap();
        assert_eq!(org.rules_cap(), plain.rules_cap());
        assert_eq!(plain.json().get("only"), None);
        // A stricter word beside it still counts, a looser one does not.
        for (word, held) in [("allow", "ask"), ("ask", "ask"), ("deny", "deny")] {
            let more = [("rules.commands".to_string(), word.to_string())];
            let both = org.clone().with_limits(&more);
            assert_eq!(both.limit("rules.commands"), Some(held));
        }
        for wrong in [
            "rules.commands: only",
            "rules.commands: only maybe",
            "rules.commands: only only ask",
            "sandbox.off: only never",
        ] {
            assert!(Org::parse("home", &file(wrong)).is_err(), "{wrong}");
        }
    }

    /// An organization's limits are read, written back as they were, and only narrow: an "allow" in the settings
    /// is held to the organization's "ask", and a "deny" stays a "deny".
    #[test]
    fn limits_are_kept_and_only_narrow() {
        use agent::rules::{Answer, Rules};
        let text = "---\nschema_version: 1\nname: Home\nsessions.reach: family\nrules.commands: ask\n---\nBe careful.\n";
        let org = Org::parse("home", text).unwrap();
        assert_eq!(
            org.limits,
            vec![
                ("rules.commands".to_string(), "ask".to_string()),
                ("sessions.reach".to_string(), "family".to_string())
            ]
        );
        assert_eq!(Org::parse("home", &org.render()).unwrap(), org);
        let loose = Rules {
            edits: Answer::Allow,
            commands: Answer::Allow,
            other_tools: Answer::Deny,
            read_commands: true,
        };
        let held = loose.stricter(&org.rules_cap());
        assert_eq!(
            (
                held.edits,
                held.commands,
                held.other_tools,
                held.read_commands
            ),
            (Answer::Allow, Answer::Ask, Answer::Deny, true)
        );
        assert_eq!(org.reach_cap("sessions.reach", "goal"), "family");
        assert_eq!(org.reach_cap("sessions.reach", "off"), "off");
        assert_eq!(org.reach_cap("messages.reach", "goal"), "goal");
        assert_eq!(org.json()["limits"]["rules.commands"], "ask");
        assert_eq!(org.held("rules.commands", "allow"), "ask");
        assert_eq!(org.held("rules.commands", "deny"), "deny");
        assert_eq!(org.held("rules.edits", "allow"), "allow");
    }

    #[test]
    fn a_key_it_does_not_know_a_version_it_does_not_read_or_a_bad_value_refuses_the_file() {
        let refused = [
            // Nothing of the machine, and nothing that could widen what the settings allow, has a key.
            (
                "schema_version: 1\nname: a\nrules.commands: always\n",
                "rules.commands is allow, ask or deny",
            ),
            (
                "schema_version: 1\nname: a\nrules.network: allow\n",
                "not a key an organization has",
            ),
            (
                "schema_version: 1\nname: a\negress: example.com:443\n",
                "not a key",
            ),
            (
                "schema_version: 1\nname: a\ntools: /opt/tools\n",
                "not a key",
            ),
            (
                "schema_version: 1\nname: a\nlogin_dir: ~/.claude\n",
                "not a key",
            ),
            ("schema_version: 1\nname: a\naccount: work\n", "not a key"),
            ("schema_version: 2\nname: a\n", "this Workroom reads 1"),
            ("schema_version: one\nname: a\n", "this Workroom reads 1"),
            ("name: a\n", "no schema_version"),
            ("schema_version: 1\n", "needs a name"),
            ("schema_version: 1\nname: a\nname: b\n", "twice"),
            ("schema_version: 1\nname a\n", "key: value"),
        ];
        for (head, why) in refused {
            let said = Org::parse("x", &format!("---\n{head}---\n")).unwrap_err();
            assert!(said.contains(why), "{head:?}: {said}");
        }
        assert!(Org::parse("x", "name: a\n").unwrap_err().contains("---"));
        let long = Org {
            notes: "x".repeat(MAX_NOTES + 1),
            ..sample()
        };
        assert!(long.check().unwrap_err().contains("longer"));
        let two_lines = Org {
            about: "a\nb".into(),
            ..sample()
        };
        assert!(two_lines.check().is_err());
        for bad in ["", "News room", "../x", "-a", "A"] {
            let named = Org {
                id: bad.into(),
                ..sample()
            };
            assert!(named.check().is_err(), "{bad}");
        }
    }

    #[test]
    fn the_settings_folder_is_the_default_organization_with_nothing_moved() {
        let root = scratch("default");
        // A setup from before organizations: named agents in agents/, and no org.md.
        let agent = "---\nname: Writer\nkind: claude\n---\nWrite.\n";
        std::fs::create_dir_all(root.join("agents")).unwrap();
        std::fs::write(root.join("agents/writer.md"), agent).unwrap();
        assert_eq!(folder_of(&root, DEFAULT), root.path());
        assert_eq!(agents_of(&root, DEFAULT), root.join("agents"));
        assert_eq!(load(&root, DEFAULT), Ok(Org::builtin()));
        let all = list(&root);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, DEFAULT);
        assert_eq!(all[0].agents.len(), 1);
        assert!(all[0].agents[0].agent.is_ok());
        // Its optional org.md gives it a name and notes; a wrong one refuses it.
        std::fs::write(
            root.join("org.md"),
            "---\nschema_version: 1\nname: Studio\n---\nShip small.\n",
        )
        .unwrap();
        let org = load(&root, DEFAULT).unwrap();
        assert_eq!(
            (org.name.as_str(), org.notes.as_str()),
            ("Studio", "Ship small.")
        );
        std::fs::write(root.join("org.md"), "---\nname: Studio\n---\n").unwrap();
        let said = load(&root, DEFAULT).unwrap_err();
        assert!(
            said.contains("cannot be used") && said.contains("schema_version"),
            "{said}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn each_folder_of_orgs_is_one_and_a_wrong_one_says_why_and_is_not_used() {
        let root = scratch("list");
        let made = save(&root, &sample()).unwrap();
        assert_eq!(made, root.join("orgs/newsroom/org.md"));
        // The places for its agents and its workflows are made with it.
        assert!(root.join("orgs/newsroom/agents").is_dir());
        assert!(root.join("orgs/newsroom/workflows").is_dir());
        let agents = root.join("orgs/newsroom/agents");
        std::fs::write(
            agents.join("editor.md"),
            "---\nname: Editor\nkind: claude\n---\n",
        )
        .unwrap();
        std::fs::write(
            agents.join("broken.md"),
            "---\nname: b\nkind: claude\nsecret: x\n---\n",
        )
        .unwrap();
        for (dir, text) in [
            (
                "research",
                Some("---\nschema_version: 1\nname: Research\nnetwork: all\n---\n"),
            ),
            ("empty", None),
            ("Not Ok", Some("---\nschema_version: 1\nname: n\n---\n")),
            ("default", Some("---\nschema_version: 1\nname: n\n---\n")),
            (".git", None),
        ] {
            std::fs::create_dir_all(root.join("orgs").join(dir)).unwrap();
            if let Some(text) = text {
                std::fs::write(root.join("orgs").join(dir).join("org.md"), text).unwrap();
            }
        }
        std::fs::write(root.join("orgs/README.md"), "not an organization").unwrap();
        let all = list(&root);
        let ids: Vec<&str> = all.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(
            ids,
            ["default", "Not Ok", "default", "empty", "newsroom", "research"]
        );
        let by = |id: &str| all.iter().rfind(|l| l.id == id).unwrap();
        assert_eq!(by("newsroom").org.as_ref().unwrap(), &sample());
        // One wrong agent file is left out alone: the organization and its other agent load.
        let named: Vec<(&str, bool)> = by("newsroom")
            .agents
            .iter()
            .map(|a| (a.id.as_str(), a.agent.is_ok()))
            .collect();
        assert_eq!(named, [("broken", false), ("editor", true)]);
        // A wrong org.md refuses the whole organization.
        for (id, why) in [
            ("research", "not a key"),
            ("empty", "no org.md"),
            ("Not Ok", "folder name"),
            ("default", "built-in"),
        ] {
            let said = by(id).org.as_ref().unwrap_err();
            assert!(said.contains(why), "{id}: {said}");
        }
        assert!(
            all[0].org.is_ok(),
            "the built-in one is not the folder orgs/default"
        );
        assert!(load(&root, "research")
            .unwrap_err()
            .contains("cannot be used"));
        assert!(load(&root, "nobody")
            .unwrap_err()
            .contains("no organization"));
        assert!(load(&root, "../newsroom")
            .unwrap_err()
            .contains("no organization"));
        assert!(load(&root, "Not Ok")
            .unwrap_err()
            .contains("no organization"));
        // No half-written file is left behind.
        assert!(std::fs::read_dir(root.join("orgs/newsroom"))
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".new")));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// One organization that requires the sandbox requires it for the whole computer, and so does one whose file cannot
    /// be used. What is left of a removed one does not.
    #[test]
    fn the_strictest_organization_says_what_may_run_with_no_sandbox() {
        let root = scratch("sandbox-off");
        let write = |dir: &str, text: &str| {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join("org.md"), text).unwrap();
        };
        let limited =
            |word: &str| format!("---\nschema_version: 1\nname: a\nsandbox.off: {word}\n---\n");
        assert_eq!(sandbox_off_cap(&root), When::Always, "no organization");
        save(&root, &sample()).unwrap();
        // Removed: its folder is left, with files Workroom does not remove.
        std::fs::create_dir_all(root.join("orgs/removed/agents")).unwrap();
        std::fs::create_dir_all(root.join("orgs/.git")).unwrap();
        std::fs::write(root.join("orgs/README.md"), "not an organization").unwrap();
        assert_eq!(sandbox_off_cap(&root), When::Always, "none has the limit");
        write("orgs/studio", &limited("attended"));
        write("orgs/loose", &limited("always"));
        assert_eq!(sandbox_off_cap(&root), When::Attended);
        write("orgs/clinic", &limited("never"));
        assert_eq!(sandbox_off_cap(&root), When::Never);
        std::fs::remove_dir_all(root.join("orgs/clinic")).unwrap();
        assert_eq!(sandbox_off_cap(&root), When::Attended);
        // The built-in one's limit counts as any other's.
        write("", &limited("never"));
        assert_eq!(sandbox_off_cap(&root), When::Never);
        std::fs::remove_file(root.join("org.md")).unwrap();
        // A file that cannot be used, for whatever reason.
        for (dir, text) in [
            (
                "orgs/broken",
                "---\nschema_version: 1\nname: a\nsandbox: on\n---\n",
            ),
            ("orgs/word", &limited("no")),
            ("orgs/Not Ok", &limited("always")),
            ("orgs/default", &limited("always")),
            ("", "no header"),
        ] {
            write(dir, text);
            assert_eq!(sandbox_off_cap(&root), When::Never, "{dir:?}");
            std::fs::remove_file(root.join(dir).join("org.md")).unwrap();
        }
        std::fs::create_dir_all(root.join("orgs/link")).unwrap();
        std::os::unix::fs::symlink("nowhere", root.join("orgs/link/org.md")).unwrap();
        assert_eq!(sandbox_off_cap(&root), When::Never, "a link to nothing");
        std::fs::remove_dir_all(root.join("orgs")).unwrap();
        std::fs::write(root.join("orgs"), "not a folder").unwrap();
        assert_eq!(sandbox_off_cap(&root), When::Never, "not a folder");
    }

    /// The limit is kept in the file as the others are, and holds a looser word back.
    #[test]
    fn the_limit_on_no_sandbox_is_one_of_its_limits() {
        let text = "---\nschema_version: 1\nname: Clinic\nsandbox.off: attended\n---\n";
        let org = Org::parse("clinic", text).unwrap();
        assert_eq!(Org::parse("clinic", &org.render()).unwrap(), org);
        assert_eq!(org.json()["limits"][SANDBOX_OFF], "attended");
        for (word, held) in [
            ("never", "never"),
            ("attended", "attended"),
            ("always", "attended"),
        ] {
            assert_eq!(org.held(SANDBOX_OFF, word), held);
        }
        // Every limit has a strictest word of its own, which is one it takes.
        for key in LIMIT_KEYS {
            assert!(limit_words(key).contains(&strictest(key)), "{key}");
            let strict = Org {
                limits: vec![(key.into(), strictest(key).into())],
                ..sample()
            };
            assert_eq!(strict.check(), Ok(()));
        }
    }

    #[test]
    fn an_agent_actor_is_named_with_its_organization_outside_the_built_in_one() {
        assert_eq!(agent_actor("", "claude"), "agent:claude");
        assert_eq!(agent_actor(DEFAULT, "claude"), "agent:claude");
        assert_eq!(agent_actor("newsroom", "claude"), "agent:newsroom/claude");
        assert_ne!(
            agent_actor("newsroom", "work"),
            agent_actor("studio", "work")
        );
    }
}
