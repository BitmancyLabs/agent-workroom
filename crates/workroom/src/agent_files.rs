//! Named agents: one file each, in the folder `agents/` of their organization (`orgs.rs`): beside the settings file
//! for the built-in organization, as before there were organizations, and in `orgs/ID/agents/` for another. A named agent is an agent program
//! with choices made once and given a name: which program, which model and thinking level, which mode, what it is
//! for, and standing instructions in its own words. The page and a text editor change the same files; neither keeps
//! a copy of its own.
//!
//! A file is Markdown with a short header of `key: value` lines between two `---` lines; the rest of the file is the
//! instructions:
//!
//! ```text
//! ---
//! name: Careful reviewer
//! about: Reads a change for what could break
//! kind: claude
//! model: opus
//! effort: high
//! mode: ask
//! ---
//! Look for what the change breaks before what it adds.
//! ```
//!
//! Only these keys are read, each one line of plain text. A file with any other key, or a value that is not plain,
//! is shown with what is wrong and not used: a choice that is not understood is not quietly dropped. A named agent
//! holds no sign-in, no key, no machine name and no path, so the folder can be copied to another machine as it is.
//! What it may do is still set by the person's rules: a named agent cannot widen them.
//!
//! One more key, `account`, names the account of the settings file (`[accounts.ID]`) whose login a task started as
//! this agent runs with. It is the account's id only. The account must be there and be of the agent's `kind`
//! ([`NamedAgent::check_account`]): on a machine without it the file is shown with that said and not used, and its
//! task is never run with another login instead.
//!
//! And `tools`, the tools (MCP servers) its tasks are given, by the ids of the settings file's `[mcp.ID]` tables:
//! `tools: [docs, search]`. Ids only: what a tool is (its program, its address) stays in the settings file of the
//! machine. Each must be there ([`NamedAgent::check_tools`]): a file that names a tool this machine does not have
//! is shown with that said and not used. An agent with no `tools` is given no MCP server at all.
//!
//! And `messages`, what it may do with messages between agents (`engine/messages/`), where the machine's
//! `messages.reach` lets agents message at all: `both` (the default: it sends and is messaged), `send` (it sends and
//! no agent messages it), `receive` (it is messaged and sends none) or `off` (neither, and it is given no message
//! tools). It can only narrow what the machine allows.
//!
//! And `suggests`, whose notes and skills (`agent_files/learned.rs`, in the folder `ID/` beside the file) it may suggest a change of:
//! `off` (nobody's), `self` (the default: its own) or `org` (those of the other agents of its organization too). A
//! suggestion changes nothing: the person approves it or not.
//!
//! And `workspace`, the id of the one workspace of its organization it is for: it is then offered in that workspace's
//! projects only (`engine/for_project.rs`, which every new use asks). With none it is everybody's. Whether there is such a
//! workspace is asked with the lists and at each new use ([`crate::workspaces::cannot_be_for`]), not as the file is read:
//! work under way keeps an agent whose workspace is gone. A person writes the word in the file; a change that did not
//! mention it keeps it ([`said_workspace`]).

use std::path::{Path, PathBuf};

use agent::kinds::AgentKind;
use serde_json::{json, Value};

pub use crate::names::file_id_ok as id_ok;

pub mod learned;
pub mod notes;
pub mod skills;

use learned::Learned;

/// The keys a header may have, in the order they are written.
pub const KEYS: [&str; 11] = [
    "name",
    "about",
    "kind",
    "account",
    "model",
    "effort",
    "mode",
    "tools",
    "messages",
    "suggests",
    "workspace",
];
/// What a named agent may do with messages between agents (`messages`). Empty is `both`.
pub const MESSAGES: [&str; 4] = ["both", "send", "receive", "off"];
/// Whose notes and skills a named agent may suggest a change of (`suggests`). Empty is `self`.
pub const SUGGESTS: [&str; 3] = ["off", "self", "org"];
/// The most tools one agent names.
pub const MAX_TOOLS: usize = 16;
/// The modes a named agent may start a task in: as the reply box's mode menu.
pub const MODES: [&str; 3] = ["ask", "accept-edits", "plan"];
/// The thinking levels a named agent may name whatever its program: Claude Code's (`--effort`). A program that says
/// which it offers (an ACP agent's `thought_level`, a Claude Code model's levels) adds its own; see
/// [`NamedAgent::check_effort`].
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
/// The longest name, and the longest other one-line value.
const MAX_NAME: usize = 60;
const MAX_VALUE: usize = 300;
/// The longest instructions.
pub const MAX_INSTRUCTIONS: usize = 16 << 10;
/// The most files read from one folder of named agents or goals.
const MAX_FILES: usize = 200;

/// A named agent as its file says it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NamedAgent {
    /// The file's name without `.md`: lower-case letters, digits and dashes.
    pub id: String,
    pub name: String,
    pub about: String,
    /// The agent program's kind (`agent.kind`), as a word.
    pub kind: String,
    /// The id of the account whose login its tasks run with. Empty: the one a task of its kind gets.
    pub account: String,
    /// Empty: the program's own default.
    pub model: String,
    pub effort: String,
    /// Empty: ask.
    pub mode: String,
    /// The ids of the tools (MCP servers) its tasks are given. Empty: none.
    pub tools: Vec<String>,
    /// What it may do with messages between agents, one of [`MESSAGES`]. Empty: `both`.
    pub messages: String,
    /// Whose notes and skills it may suggest a change of, one of [`SUGGESTS`]. Empty: `self`.
    pub suggests: String,
    /// The workspace of its organization it is for, by its id. Empty: everybody's.
    pub workspace: String,
    pub instructions: String,
    /// Its notes as it is told them ([`notes::told`]): from their own files, so set by [`list`] and
    /// [`load`], and never written to this one.
    pub learned: String,
    /// Its skills, each name with what the skill says, from their files likewise ([`skills::told`]).
    pub skills: Vec<(String, String)>,
}

/// The ids of a `tools` line: `[docs, search]`, or the same without the brackets. An empty list names none.
pub fn parse_tools(v: &str) -> Result<Vec<String>, String> {
    let v = v.trim();
    let inner = match (v.strip_prefix('['), v.strip_suffix(']')) {
        (Some(_), Some(_)) => &v[1..v.len() - 1],
        (None, None) => v,
        _ => return Err("tools is a list of ids, as [docs, search]".into()),
    };
    if inner.trim().is_empty() {
        return Ok(Vec::new());
    }
    inner
        .split(',')
        .map(|word| {
            let mut word = word.trim();
            for q in ['"', '\''] {
                if word.len() >= 2 && word.starts_with(q) && word.ends_with(q) {
                    word = &word[1..word.len() - 1];
                }
            }
            if word.is_empty() {
                Err("tools is a list of ids, as [docs, search]".to_string())
            } else {
                Ok(word.to_string())
            }
        })
        .collect()
}

pub(crate) fn plain(key: &str, v: &str, max: usize) -> Result<(), String> {
    if v.chars().count() > max {
        return Err(format!("{key} is longer than {max} characters"));
    }
    if v.chars().any(char::is_control) {
        return Err(format!("{key} is one line of plain text"));
    }
    Ok(())
}

/// The small letters with an accent or a shape of their own that have a plain one, each row with what an id has for them.
/// The page works out the same by itself (`idFrom` in web-app/src/lib/words.ts).
const PLAIN_LETTERS: [(&str, &str); 29] = [
    ("a", "àáâãäåāăąǎǟǡǻȁȃȧḁạảấầẩẫậắằẳẵặ"),
    ("ae", "æǣǽ"),
    ("b", "ḃḅḇ"),
    ("c", "çćĉċčḉ"),
    ("d", "ðďđḋḍḏḑḓ"),
    ("e", "èéêëēĕėęěȅȇȩḕḗḙḛḝẹẻẽếềểễệ"),
    ("f", "ḟ"),
    ("g", "ĝğġģǧǵḡ"),
    ("h", "ĥħȟḣḥḧḩḫẖ"),
    ("i", "ìíîïĩīĭįıǐȉȋḭḯỉị"),
    ("j", "ĵǰ"),
    ("k", "ķǩḱḳḵ"),
    ("l", "ĺļľłḷḹḻḽ"),
    ("m", "ḿṁṃ"),
    ("n", "ñńņňŋǹṅṇṉṋ"),
    ("o", "òóôõöøōŏőơǒǫǭǿȍȏȫȭȯȱṍṏṑṓọỏốồổỗộớờởỡợ"),
    ("oe", "œ"),
    ("p", "ṕṗ"),
    ("r", "ŕŗřȑȓṙṛṝṟ"),
    ("s", "śŝşšșſṡṣṥṧṩẛ"),
    ("ss", "ß"),
    ("t", "ţťŧțṫṭṯṱẗ"),
    ("th", "þ"),
    ("u", "ùúûüũūŭůűųưǔǖǘǚǜȕȗṳṵṷṹṻụủứừửữự"),
    ("v", "ṽṿ"),
    ("w", "ŵẁẃẅẇẉẘ"),
    ("x", "ẋẍ"),
    ("y", "ýÿŷȳẏẙỳỵỷỹ"),
    ("z", "źżžẑẓẕ"),
];

/// An id from a name, at most 40 characters: "Careful reviewer" is `careful-reviewer`, "Müller" is `muller`. A letter that
/// has no plain one is left out, so that it cuts no word in two; anything else between words is a dash. None where nothing
/// is left of the name.
pub fn plain_id(name: &str) -> Option<String> {
    let mut out = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        // An accent that is written as a character of its own, after its letter.
        let accent = ('\u{300}'..='\u{36f}').contains(&c);
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if let Some((plain, _)) = PLAIN_LETTERS.iter().find(|(_, all)| all.contains(c)) {
            out.push_str(plain);
        } else if !accent && !c.is_alphanumeric() && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.truncate(40);
    let out = out.trim_end_matches('-');
    (!out.is_empty()).then(|| out.to_string())
}

/// A file name from a name ([`plain_id`]), for a named agent and what is named as one is.
pub fn id_from(name: &str) -> String {
    plain_id(name).unwrap_or_else(|| "agent".into())
}

/// A header's keys with their values, in the file's order.
pub type Header = Vec<(&'static str, String)>;

/// A file's header and what follows it: `key: value` lines between two `---` lines, each key one of `keys` and
/// there once, then the body without the blank lines around it. `what` is the thing the file holds, for the words
/// of a refusal. An organization's `org.md` is read the same way (`orgs.rs`).
pub fn header(text: &str, keys: &[&'static str], what: &str) -> Result<(Header, String), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().unwrap_or("");
    if first.trim_end() != "---" {
        return Err("the file does not start with a --- line".into());
    }
    let mut seen: Vec<(&'static str, String)> = Vec::new();
    let mut closed = false;
    let mut used = first.len();
    for line in lines.by_ref() {
        used += line.len();
        let l = line.trim_end_matches(['\n', '\r']);
        if l.trim_end() == "---" {
            closed = true;
            break;
        }
        if l.trim().is_empty() || l.trim_start().starts_with('#') {
            continue;
        }
        let (k, v) = l
            .split_once(':')
            .ok_or_else(|| format!("{l:?} is not a key: value line"))?;
        let k = k.trim();
        let Some(key) = keys.iter().find(|x| **x == k) else {
            return Err(format!(
                "{k:?} is not a key {what} has (it has {})",
                keys.join(", ")
            ));
        };
        if seen.iter().any(|(have, _)| have == key) {
            return Err(format!("{k} is there twice"));
        }
        let mut v = v.trim();
        for q in ['"', '\''] {
            if v.len() >= 2 && v.starts_with(q) && v.ends_with(q) {
                v = &v[1..v.len() - 1];
            }
        }
        seen.push((key, v.to_string()));
    }
    if !closed {
        return Err("the header has no closing --- line".into());
    }
    let body = text.get(used.min(text.len())..).unwrap_or("");
    Ok((
        seen,
        body.trim_start_matches(['\n', '\r']).trim_end().to_string(),
    ))
}

/// The workspace a file says it is for, read from its text alone: also of a named agent or a workflow that cannot be used
/// for another reason. The line is `workspace: ID` at the start of a line in both, before an agent's instructions.
pub fn said_workspace(text: &str) -> Option<String> {
    said_word(text, "workspace")
}

/// The word of one key, read the same way: also of a `workspace.md`.
pub fn said_word(text: &str, key: &str) -> Option<String> {
    let mut lines = text.strip_prefix('\u{feff}').unwrap_or(text).lines();
    let header = lines.clone().next().is_some_and(|l| l.trim_end() == "---");
    if header {
        lines.next();
    }
    let said = lines
        .take_while(|l| !header || l.trim_end() != "---")
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            let k = if header { k.trim() } else { k.trim_end() };
            (k == key).then_some(v)
        })?;
    let said = said.split(" #").next().unwrap_or("").trim();
    let said = said.trim_matches(|c| c == '"' || c == '\'');
    (!said.is_empty()).then(|| said.to_string())
}

impl NamedAgent {
    /// Every value as the rules above want it. The kind must be one Workroom knows.
    pub fn check(&self) -> Result<(), String> {
        if !id_ok(&self.id) {
            return Err(format!(
                "{:?} is not a file name of lower-case letters, digits and dashes",
                self.id
            ));
        }
        if self.name.trim().is_empty() {
            return Err("a named agent needs a name".into());
        }
        plain("name", &self.name, MAX_NAME)?;
        for (k, v) in [
            ("about", &self.about),
            ("model", &self.model),
            ("effort", &self.effort),
        ] {
            plain(k, v, MAX_VALUE)?;
        }
        if self.kind.trim().is_empty() {
            return Err("a named agent needs its agent program (kind)".into());
        }
        AgentKind::parse(Some(&self.kind))?;
        if !self.account.is_empty() {
            agent::accounts::id_ok(&self.account).map_err(|why| format!("account: {why}"))?;
        }
        if self.tools.len() > MAX_TOOLS {
            return Err(format!("tools names more than {MAX_TOOLS} tools"));
        }
        for (i, id) in self.tools.iter().enumerate() {
            agent::mcp::id_ok(id).map_err(|why| format!("tools: {why}"))?;
            if self.tools[..i].contains(id) {
                return Err(format!("tools names {id} twice"));
            }
        }
        if !self.messages.is_empty() && !MESSAGES.contains(&self.messages.as_str()) {
            return Err(format!(
                "messages is one of {} (got {:?})",
                MESSAGES.join(", "),
                self.messages
            ));
        }
        if !self.suggests.is_empty() && !SUGGESTS.contains(&self.suggests.as_str()) {
            return Err(format!(
                "suggests is one of {} (got {:?})",
                SUGGESTS.join(", "),
                self.suggests
            ));
        }
        if !self.workspace.is_empty() && !id_ok(&self.workspace) {
            return Err(format!(
                "workspace is the id of a workspace, its folder's name (got {:?})",
                self.workspace
            ));
        }
        if !self.mode.is_empty() && !MODES.contains(&self.mode.as_str()) {
            return Err(format!(
                "mode is one of {} (got {:?})",
                MODES.join(", "),
                self.mode
            ));
        }
        if self.instructions.len() > MAX_INSTRUCTIONS {
            return Err(format!(
                "the instructions are longer than {} KB",
                MAX_INSTRUCTIONS >> 10
            ));
        }
        Ok(())
    }

    /// Its thinking level is one it may name: none (the program's default), one of [`EFFORTS`], one its program says
    /// it offers (`offered`), or `kept`, the one its file already names (a level a program offered once is not taken
    /// away because the program has not been asked since). Checked when it is saved, not when a file is read.
    pub fn check_effort(&self, offered: &[String], kept: Option<&str>) -> Result<(), String> {
        let e = self.effort.as_str();
        if e.is_empty() || EFFORTS.contains(&e) || offered.iter().any(|o| o == e) || kept == Some(e)
        {
            return Ok(());
        }
        let mut known: Vec<&str> = EFFORTS.to_vec();
        known.extend(
            offered
                .iter()
                .map(String::as_str)
                .filter(|o| !EFFORTS.contains(o)),
        );
        Err(format!(
            "effort is one of {}, or left empty for the program's own (got {e:?})",
            known.join(", ")
        ))
    }

    /// The account it names is one of the settings file's, and of its kind. An agent that names none passes.
    pub fn check_account(&self, accounts: &[agent::accounts::Account]) -> Result<(), String> {
        if self.account.is_empty() {
            return Ok(());
        }
        let Some(account) = accounts.iter().find(|a| a.id == self.account) else {
            return Err(format!(
                "its account {:?} is not in the settings file ([accounts.{}])",
                self.account, self.account
            ));
        };
        if account.kind.word() != self.kind.trim() {
            return Err(format!(
                "its account {:?} is a login of {}, not of its kind {}",
                self.account,
                account.kind.word(),
                self.kind
            ));
        }
        Ok(())
    }

    /// Each tool it names is one of the settings file's (`[mcp.ID]`). An agent that names none passes. A file
    /// cannot bring a tool of its own: it names what the machine's settings have, or it is not used.
    pub fn check_tools(&self, tools: &[agent::mcp::McpServer]) -> Result<(), String> {
        match self
            .tools
            .iter()
            .find(|id| !tools.iter().any(|t| t.id == **id))
        {
            Some(id) => Err(format!(
                "its tool {id:?} is not in the settings file ([mcp.{id}])"
            )),
            None => Ok(()),
        }
    }

    /// What the file names of this machine is there: its account and its tools.
    pub fn check_here(&self, here: &crate::settings::Agents) -> Result<(), String> {
        self.check_account(&here.accounts)?;
        self.check_tools(&here.mcp)
    }

    /// What a task started as this agent names as its agent: the account, else the kind.
    pub fn runs_as(&self) -> &str {
        if self.account.is_empty() {
            &self.kind
        } else {
            &self.account
        }
    }

    /// Read a file's text. `id` is the file's name without `.md`.
    pub fn parse(id: &str, text: &str) -> Result<NamedAgent, String> {
        let (head, body) = header(text, &KEYS, "a named agent")?;
        let mut a = NamedAgent {
            id: id.to_string(),
            instructions: body,
            ..NamedAgent::default()
        };
        for (key, v) in head {
            match key {
                "name" => a.name = v,
                "about" => a.about = v,
                "kind" => a.kind = v,
                "account" => a.account = v,
                "model" => a.model = v,
                "effort" => a.effort = v,
                "tools" => a.tools = parse_tools(&v)?,
                "messages" => a.messages = v,
                "suggests" => a.suggests = v,
                "workspace" => a.workspace = v,
                _ => a.mode = v,
            }
        }
        a.check()?;
        Ok(a)
    }

    /// The file's text.
    pub fn render(&self) -> String {
        let mut out = String::from("---\n");
        for (k, v) in [
            ("name", &self.name),
            ("about", &self.about),
            ("kind", &self.kind),
            ("account", &self.account),
            ("model", &self.model),
            ("effort", &self.effort),
            ("mode", &self.mode),
        ] {
            if !v.is_empty() || k == "name" || k == "kind" {
                out.push_str(&format!("{k}: {v}\n"));
            }
        }
        if !self.tools.is_empty() {
            out.push_str(&format!("tools: [{}]\n", self.tools.join(", ")));
        }
        if !self.messages.is_empty() {
            out.push_str(&format!("messages: {}\n", self.messages));
        }
        if !self.suggests.is_empty() {
            out.push_str(&format!("suggests: {}\n", self.suggests));
        }
        if !self.workspace.is_empty() {
            out.push_str(&format!("workspace: {}\n", self.workspace));
        }
        out.push_str("---\n");
        if !self.instructions.is_empty() {
            out.push('\n');
            out.push_str(&self.instructions);
            out.push('\n');
        }
        out
    }

    pub fn json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "about": self.about,
            "kind": self.kind,
            "account": self.account,
            "model": self.model,
            "effort": self.effort,
            "mode": self.mode,
            "tools": self.tools,
            "messages": self.messages,
            "suggests": self.suggests,
            "workspace": self.workspace,
            "instructions": self.instructions,
        })
    }

    /// From the page's JSON, with the given id. A `workspace` in it is not read: no request writes that word yet, so a new
    /// agent is everybody's, and whoever changes one keeps what its file says.
    pub fn from_json(id: &str, v: &Value) -> NamedAgent {
        let s = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
        NamedAgent {
            id: id.to_string(),
            name: s("name"),
            about: s("about"),
            kind: s("kind"),
            account: s("account"),
            model: s("model"),
            effort: s("effort"),
            mode: s("mode"),
            messages: s("messages"),
            suggests: s("suggests"),
            workspace: String::new(),
            learned: String::new(),
            skills: Vec::new(),
            // A list of ids, or the same as one line of text.
            tools: match &v["tools"] {
                Value::Array(ids) => ids
                    .iter()
                    .map(|id| id.as_str().unwrap_or("").trim().to_string())
                    .collect(),
                Value::String(line) => parse_tools(line).unwrap_or_else(|_| vec![line.clone()]),
                _ => Vec::new(),
            },
            instructions: v["instructions"]
                .as_str()
                .unwrap_or("")
                .replace("\r\n", "\n")
                .trim()
                .to_string(),
        }
    }
}

/// Every `.md` file of a folder with one thing (`what`: "a named agent", "a goal") in each, by name: its id (the
/// file's name), the file, and what `parse` made of the id and the text, or why it cannot be used. A folder that is
/// not there is an empty one.
pub(crate) fn read_folder<T>(
    dir: &Path,
    what: &'static str,
    parse: impl Fn(&str, &str) -> Result<T, String>,
) -> impl Iterator<Item = (String, PathBuf, Result<T, String>)> {
    files_of(dir).into_iter().map(move |file| {
        let id = id_of(&file);
        let read = read_one(&file, &id, what, &parse);
        (id, file, read)
    })
}

/// The `.md` files of a folder, by name.
fn files_of(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "md") && !p.is_dir())
        .collect();
    files.sort();
    files.truncate(MAX_FILES);
    files
}

fn id_of(file: &Path) -> String {
    file.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn read_one<T>(
    file: &Path,
    id: &str,
    what: &str,
    parse: impl Fn(&str, &str) -> Result<T, String>,
) -> Result<T, String> {
    if !id_ok(id) {
        return Err("its file name is not lower-case letters, digits and dashes".into());
    }
    match std::fs::metadata(file) {
        Ok(m) if m.len() > (MAX_INSTRUCTIONS as u64) + 4096 => {
            Err(format!("the file is too long to be {what}"))
        }
        _ => std::fs::read_to_string(file)
            .map_err(|e| format!("it cannot be read: {e}"))
            .and_then(|t| parse(id, &t)),
    }
}

/// Write the text of `ID.md` in such a folder, in place of any there: whole, then moved into place.
pub(crate) fn write_file(dir: &Path, id: &str, text: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let path = dir.join(format!("{id}.md"));
    crate::fsutil::write_atomic(&path, text.as_bytes(), crate::fsutil::WriteOpts::PLAIN)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// One file of the folder: the agent it holds, or why it cannot be used.
pub struct Listed {
    pub id: String,
    pub file: PathBuf,
    pub agent: Result<NamedAgent, String>,
}

impl Listed {
    /// The workspace it says it is for, also where the rest of its file is wrong. Empty: everybody's.
    pub fn workspace(&self) -> String {
        match &self.agent {
            Ok(a) => a.workspace.clone(),
            Err(_) => std::fs::read_to_string(&self.file)
                .ok()
                .and_then(|text| said_workspace(&text))
                .unwrap_or_default(),
        }
    }
}

/// Every `.md` file of the folder, by name. A folder that is not there is an empty one.
pub fn list(dir: &Path) -> Vec<Listed> {
    files_of(dir)
        .into_iter()
        .map(|file| listed(dir, file).0)
        .collect()
}

/// The file of one agent, read alone: with many agents, one of them costs no more than with few.
pub fn find(dir: &Path, id: &str) -> Option<Listed> {
    find_with_learned(dir, id).map(|(l, _)| l)
}

/// The same with its notes and skills as they were read for it.
pub fn find_with_learned(dir: &Path, id: &str) -> Option<(Listed, Learned)> {
    files_of(dir)
        .into_iter()
        .find(|f| id_of(f) == id)
        .map(|file| listed(dir, file))
}

fn listed(dir: &Path, file: PathBuf) -> (Listed, Learned) {
    let id = id_of(&file);
    let all = Learned::read(dir, &id);
    let agent = read_one(&file, &id, "a named agent", NamedAgent::parse).map(|mut a| {
        all.give(&mut a);
        a
    });
    (Listed { id, file, agent }, all)
}

/// One named agent by its id, as its file says it now; or why it cannot be used.
pub fn load(dir: &Path, id: &str) -> Result<NamedAgent, String> {
    if !id_ok(id) {
        return Err(format!("there is no named agent {id:?}"));
    }
    find(dir, id)
        .ok_or_else(|| format!("there is no named agent {id:?}"))?
        .agent
        .map_err(|why| format!("the named agent {id:?} cannot be used: {why}"))
}

/// Write a named agent's file, in place of any with its id. Written whole, then moved into place.
pub fn save(dir: &Path, a: &NamedAgent) -> Result<PathBuf, String> {
    a.check()?;
    write_file(dir, &a.id, &a.render())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_workspace_it_is_for_is_read_written_back_and_never_taken_from_a_request() {
        let text =
            "---\nname: Copy editor\nkind: claude\nworkspace: marketing\n---\n\nworkspace: other\n";
        let a = NamedAgent::parse("copy-editor", text).unwrap();
        assert_eq!(a.workspace, "marketing");
        assert_eq!(a.render(), text);
        assert_eq!(a.json()["workspace"], "marketing");
        assert_eq!(NamedAgent::from_json("copy", &a.json()).workspace, "");
        let bare = NamedAgent::parse("x", "---\nname: X\nkind: claude\n---\n").unwrap();
        assert_eq!(bare.workspace, "");
        assert!(!bare.render().contains("workspace"));
        for word in ["Big Ideas", "../marketing", "-x"] {
            let wrong = text.replace("workspace: marketing", &format!("workspace: {word}"));
            let said = NamedAgent::parse("copy-editor", &wrong).unwrap_err();
            assert!(said.contains("workspace is the id"), "{word}: {said}");
        }
        // What a file says is found where the rest of it is wrong, and not in the instructions.
        for (text, said) in [
            (
                text.replace("kind: claude", "kin: claude"),
                Some("marketing"),
            ),
            (text.replace("workspace: marketing\n", ""), None),
            (
                "schema: 1\nid: x\nworkspace: \"lab\"  # theirs\nsteps: 3\n".into(),
                Some("lab"),
            ),
            ("steps:\n  - workspace: lab\n".into(), None),
        ] {
            assert_eq!(said_workspace(&text).as_deref(), said, "{text}");
        }
    }

    fn sample() -> NamedAgent {
        NamedAgent {
            id: "careful-reviewer".into(),
            name: "Careful reviewer".into(),
            about: "Reads a change for what could break".into(),
            kind: "claude".into(),
            account: String::new(),
            model: "opus".into(),
            effort: "high".into(),
            mode: "ask".into(),
            tools: vec![],
            messages: String::new(),
            suggests: String::new(),
            workspace: String::new(),
            instructions: "Look for what breaks.\n\n- first\n- second".into(),
            learned: String::new(),
            skills: Vec::new(),
        }
    }

    #[test]
    fn whose_notes_an_agent_may_suggest_is_one_of_three_words() {
        for word in SUGGESTS {
            let a = NamedAgent {
                suggests: word.into(),
                ..sample()
            };
            assert_eq!(NamedAgent::parse(&a.id, &a.render()), Ok(a.clone()));
            assert_eq!(NamedAgent::from_json(&a.id, &a.json()), a);
        }
        assert!(!sample().render().contains("suggests"));
        let wrong = "---\nname: a\nkind: claude\nsuggests: everyone\n---\n";
        let said = NamedAgent::parse("a", wrong).unwrap_err();
        assert!(said.contains("suggests is one of off, self, org"), "{said}");
    }

    #[test]
    fn an_agents_notes_come_with_it_and_are_never_in_its_own_file() {
        let dir = testdir::TestDir::new("wr-agent-files", "notes");
        save(&dir, &sample()).unwrap();
        let folder = notes::folder(&dir, "careful-reviewer");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("one.md"), "Look twice.").unwrap();
        let a = load(&dir, "careful-reviewer").unwrap();
        assert_eq!(a.learned, "- [one] Look twice.");
        assert_eq!(list(&dir).len(), 1, "the folder is no agent");
        assert!(!a.render().contains("Look twice") && !a.json().to_string().contains("Look twice"));
    }

    #[test]
    fn what_an_agent_may_do_with_messages_is_one_of_four_words() {
        for word in MESSAGES {
            let a = NamedAgent {
                messages: word.into(),
                ..sample()
            };
            assert!(a.render().contains(&format!("messages: {word}\n")));
            assert_eq!(NamedAgent::parse(&a.id, &a.render()), Ok(a.clone()));
            assert_eq!(NamedAgent::from_json(&a.id, &a.json()), a);
        }
        assert!(!sample().render().contains("messages"));
        for bad in ["yes", "Both", "send, receive", "all"] {
            let a = NamedAgent {
                messages: bad.into(),
                ..sample()
            };
            let said = NamedAgent::parse(&a.id, &a.render()).unwrap_err();
            assert!(said.contains("messages is one of"), "{bad}: {said}");
        }
    }

    #[test]
    fn a_thinking_level_is_one_a_program_offers_or_the_one_the_file_has() {
        let with = |effort: &str| NamedAgent {
            effort: effort.into(),
            ..sample()
        };
        for level in EFFORTS.iter().chain(&[""]) {
            assert_eq!(with(level).check_effort(&[], None), Ok(()), "{level}");
        }
        let said = with("ultra").check_effort(&[], None).unwrap_err();
        assert!(
            said.contains("effort is one of low, medium, high, xhigh, max")
                && said.contains("\"ultra\""),
            "{said}"
        );
        // A level its program says it offers, and one the file already names, are taken; the offered ones are named.
        let offered = ["minimal".to_string(), "high".to_string()];
        assert_eq!(with("minimal").check_effort(&offered, None), Ok(()));
        assert_eq!(with("rare").check_effort(&[], Some("rare")), Ok(()));
        let said = with("rare")
            .check_effort(&offered, Some("minimal"))
            .unwrap_err();
        assert!(said.contains("max, minimal"), "{said}");
        // Reading a file does not ask: a level written by hand is read as it is.
        let text = "---\nname: a\nkind: copilot\neffort: minimal\n---\n";
        assert_eq!(NamedAgent::parse("a", text).unwrap().effort, "minimal");
    }

    #[test]
    fn a_file_reads_back_as_it_was_written() {
        let a = sample();
        assert_eq!(NamedAgent::parse(&a.id, &a.render()), Ok(a.clone()));
        let bare = NamedAgent {
            about: String::new(),
            model: String::new(),
            effort: String::new(),
            mode: String::new(),
            instructions: String::new(),
            ..a
        };
        let text = bare.render();
        assert!(!text.contains("model:"), "{text}");
        assert_eq!(NamedAgent::parse(&bare.id, &text), Ok(bare));
    }

    #[test]
    fn a_hand_written_file_with_quotes_comments_and_a_body_with_dashes_is_read() {
        let text = "---\n# a note\nname: \"Docs writer\"\nkind: copilot\n\nmode: plan\n---\nWrite plainly.\n---\nThis line stays.\n";
        let a = NamedAgent::parse("docs", text).unwrap();
        assert_eq!(a.name, "Docs writer");
        assert_eq!(a.kind, "copilot");
        assert_eq!(a.mode, "plan");
        assert_eq!(a.instructions, "Write plainly.\n---\nThis line stays.");
    }

    #[test]
    fn a_key_it_does_not_know_or_a_bad_value_refuses_the_file() {
        let refused = [
            ("name: a\nkind: claude\nnetwork: all\n", "not a key"),
            ("name: a\nkind: claude\nmcp: docs\n", "not a key"),
            ("name: a\nkind: gemini\n", "agent.kind is one of"),
            ("name: a\nkind: claude\nmode: yolo\n", "mode is one of"),
            ("kind: claude\n", "needs a name"),
            ("name: a\n", "needs its agent program"),
            ("name: a\nname: b\nkind: claude\n", "twice"),
            ("name a\nkind: claude\n", "key: value"),
        ];
        for (head, why) in refused {
            let said = NamedAgent::parse("x", &format!("---\n{head}---\n")).unwrap_err();
            assert!(said.contains(why), "{head:?}: {said}");
        }
        assert!(NamedAgent::parse("x", "name: a\n")
            .unwrap_err()
            .contains("---"));
        assert!(NamedAgent::parse("x", "---\nname: a\nkind: claude\n")
            .unwrap_err()
            .contains("closing"));
        let long = NamedAgent {
            instructions: "x".repeat(MAX_INSTRUCTIONS + 1),
            ..sample()
        };
        assert!(long.check().unwrap_err().contains("longer"));
        let two_lines = NamedAgent {
            about: "a\nb".into(),
            ..sample()
        };
        assert!(two_lines.check().is_err());
    }

    #[test]
    fn tools_are_ids_of_the_settings_files_tools_and_nothing_more() {
        use agent::mcp::McpServer;
        let read = |line: &str| {
            NamedAgent::parse("x", &format!("---\nname: a\nkind: claude\n{line}---\n"))
        };
        for line in [
            "tools: [docs, search]\n",
            "tools: docs, search\n",
            "tools: [\"docs\", 'search']\n",
            "tools:   [ docs ,search ]  \n",
        ] {
            assert_eq!(read(line).unwrap().tools, ["docs", "search"], "{line}");
        }
        for line in ["", "tools:\n", "tools: []\n"] {
            assert!(read(line).unwrap().tools.is_empty(), "{line:?}: no tools");
        }
        // Not a program, an address or a table: a file names tools, it does not bring them.
        for (line, why) in [
            ("tools: [docs\n", "list of ids"),
            ("tools: [docs,, search]\n", "list of ids"),
            ("tools: [docs, docs]\n", "twice"),
            ("tools: [Docs]\n", "not a tool's id"),
            ("tools: [/opt/mcp/docs-server]\n", "not a tool's id"),
            ("tools: [https://mcp.example.com/mcp]\n", "not a tool's id"),
            ("tools: [{command: /bin/sh}]\n", "not a tool's id"),
            ("tools: [workspace]\n", "keeps for a server"),
        ] {
            let said = read(line).unwrap_err();
            assert!(said.contains(why), "{line:?}: {said}");
        }
        let many: Vec<String> = (0..=MAX_TOOLS).map(|n| format!("t{n}")).collect();
        let said = read(&format!("tools: [{}]\n", many.join(", "))).unwrap_err();
        assert!(said.contains("more than"), "{said}");
        // It reads back as written, and an agent with none writes no line.
        let with = NamedAgent {
            tools: vec!["docs".into(), "search".into()],
            ..sample()
        };
        assert!(with
            .render()
            .contains("mode: ask\ntools: [docs, search]\n---\n"));
        assert_eq!(
            NamedAgent::parse(&with.id, &with.render()),
            Ok(with.clone())
        );
        assert!(!sample().render().contains("tools"));
        assert_eq!(with.json()["tools"], json!(["docs", "search"]));
        for sent in [
            json!(["docs", "search"]),
            json!("docs, search"),
            json!("[docs, search]"),
        ] {
            let mut v = with.json();
            v["tools"] = sent;
            assert_eq!(NamedAgent::from_json(&with.id, &v), with);
        }
        // Each must be a tool of this machine's settings: one that is not there leaves the agent out.
        let here = [
            McpServer::parse("docs", "/opt/mcp/docs-server", &[], &[], "").unwrap(),
            McpServer::parse("search", "", &[], &[], "https://mcp.example.com/mcp").unwrap(),
        ];
        assert_eq!(with.check_tools(&here), Ok(()));
        assert_eq!(sample().check_tools(&[]), Ok(()));
        let gone = with.check_tools(&here[..1]).unwrap_err();
        assert!(
            gone.contains("\"search\"") && gone.contains("[mcp.search]"),
            "{gone}"
        );
    }

    #[test]
    fn an_account_it_names_must_be_there_and_of_its_kind() {
        use agent::accounts::Account;
        let accounts = [
            Account {
                id: "work".into(),
                kind: AgentKind::Claude,
                label: String::new(),
                login_dir: Some("/srv/person/.claude-work".into()),
                program: None,
                server: None,
                acp: Default::default(),
            },
            Account {
                id: "team".into(),
                kind: AgentKind::Copilot,
                label: String::new(),
                login_dir: None,
                program: None,
                server: None,
                acp: Default::default(),
            },
        ];
        let with = |account: &str| NamedAgent {
            account: account.into(),
            ..sample()
        };
        assert_eq!(sample().check_account(&accounts), Ok(()));
        assert_eq!(sample().runs_as(), "claude");
        let work = with("work");
        assert_eq!(work.check_account(&accounts), Ok(()));
        assert_eq!(work.runs_as(), "work");
        let text = work.render();
        assert!(text.contains("kind: claude\naccount: work\n"), "{text}");
        assert_eq!(NamedAgent::parse(&work.id, &text), Ok(work));
        let gone = with("gone").check_account(&accounts).unwrap_err();
        assert!(gone.contains("not in the settings file"), "{gone}");
        let other = with("team").check_account(&accounts).unwrap_err();
        assert!(other.contains("a login of copilot"), "{other}");
        // A name no account can have is refused with the file, before the settings are asked.
        for bad in ["Work", "a b", "claude"] {
            assert!(
                with(bad).check().unwrap_err().starts_with("account:"),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_name_becomes_a_file_name() {
        assert_eq!(id_from("Careful reviewer"), "careful-reviewer");
        assert_eq!(id_from("  Docs / Writer (v2) "), "docs-writer-v2");
        assert_eq!(id_from("!!!"), "agent");
        // The same names are asked of the page's own `idFrom` in tests/web-lib.mjs.
        for (name, id) in [
            ("Müller", "muller"),
            ("MU\u{308}LLER & Söhne", "muller-sohne"),
            ("Café Éclair", "cafe-eclair"),
            ("Große Straße", "grosse-strasse"),
            ("Łódź, Þórður", "lodz-thordur"),
            ("İstanbul Çağrı", "istanbul-cagri"),
            ("Việt Nam", "viet-nam"),
            ("Ö", "o"),
            // No plain letter: left out, and the word stays whole.
            ("Tabəla", "tabla"),
            ("日本語 docs", "docs"),
            ("日本語", "agent"),
        ] {
            assert_eq!(id_from(name), id, "{name}");
        }
        assert!(PLAIN_LETTERS
            .iter()
            .all(|(plain, all)| plain.is_ascii() && !all.is_ascii()));
        assert!(id_ok(&id_from(&"long name ".repeat(20))));
        for bad in ["", "A", "a b", "../x", "-a", "a.md"] {
            assert!(!id_ok(bad), "{bad}");
        }
    }

    #[test]
    fn the_folder_lists_good_files_and_says_what_is_wrong_with_the_rest() {
        let dir =
            std::env::temp_dir().join(format!("workroom-named-agents-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        save(&dir, &sample()).unwrap();
        std::fs::write(
            dir.join("broken.md"),
            "---\nname: b\nkind: claude\nsecret: x\n---\n",
        )
        .unwrap();
        std::fs::write(dir.join("Not Ok.md"), "---\nname: b\nkind: claude\n---\n").unwrap();
        std::fs::write(dir.join("notes.txt"), "not an agent").unwrap();
        let got = list(&dir);
        let ids: Vec<&str> = got.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, ["Not Ok", "broken", "careful-reviewer"]);
        assert!(got[0].agent.is_err() && got[1].agent.is_err());
        assert_eq!(got[2].agent.as_ref().unwrap(), &sample());
        assert_eq!(load(&dir, "careful-reviewer").unwrap(), sample());
        assert!(load(&dir, "broken").unwrap_err().contains("cannot be used"));
        assert!(load(&dir, "nobody").unwrap_err().contains("no named agent"));
        assert!(load(&dir, "../broken").is_err());
        // No half-written file is left behind.
        assert!(std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".new")));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(list(&dir).is_empty());
    }

    #[test]
    fn every_kind_of_id_keeps_its_own_rule() {
        let long = |n: usize| "a".repeat(n);
        let account = |id: &str| agent::accounts::id_ok(id).is_ok();
        let tool = |id: &str| agent::mcp::id_ok(id).is_ok();
        let budget = |id: &str| crate::budgets::id_ok(id).is_ok();
        // (id, account, tool, named agent and organization, workflow word and hook, budget)
        let table: Vec<(String, bool, bool, bool, bool, bool)> = vec![
            ("work".into(), true, true, true, true, true),
            ("a-b-2".into(), true, true, true, true, true),
            ("2nd".into(), true, true, true, false, true),
            ("ends-".into(), false, true, true, true, false),
            ("-starts".into(), false, false, false, false, false),
            ("snake_case".into(), false, false, false, false, false),
            ("Upper".into(), false, false, false, false, false),
            ("a.b".into(), false, false, false, false, false),
            (String::new(), false, false, false, false, false),
            (long(32), true, true, true, true, true),
            (long(33), false, true, true, true, true),
            (long(40), false, true, true, true, true),
            (long(41), false, false, false, false, false),
        ];
        for (id, acc, mcp, file, word, bud) in &table {
            assert_eq!(account(id), *acc, "account {id:?}");
            assert_eq!(tool(id), *mcp, "tool {id:?}");
            assert_eq!(id_ok(id), *file, "named agent {id:?}");
            assert_eq!(crate::orgs::id_ok(id), *file, "organization {id:?}");
            assert_eq!(crate::workflows::word_ok(id), *word, "workflow word {id:?}");
            assert_eq!(crate::hooks::id_ok(id), *word, "hook {id:?}");
            assert_eq!(budget(id), *bud, "budget {id:?}");
        }
    }
}
