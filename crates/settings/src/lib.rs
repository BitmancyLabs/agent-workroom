//! The settings file, and the order in which a setting is decided: a flag on the command line, then an environment
//! variable, then the file, then the default. Every setting is also an environment variable of the same meaning,
//! so a program started with variables alone works as before.
//!
//! The file is `$WORKROOM_CONFIG`, else `$XDG_CONFIG_HOME/workroom/config.toml`, else
//! `~/.config/workroom/config.toml`. It is TOML with plain values only: strings, and a whole number for the port.
//! It holds no secrets: the page's password is kept apart (`password.rs`).
//!
//! A project can have settings of its own, which an agent working on that project runs with in place of the ones above.
//! They are in the same file, under the project's folder, and only for which agent program runs, what an agent can reach
//! and the rules:
//!
//!   [projects."/srv/work/game"]
//!   agent.egress = "api.anthropic.com:443,apis.roblox.com:443"
//!   rules.commands = "allow"
//!
//! A project whose `agent.kind` differs from the one every project gets runs that kind's program as it is found on
//! PATH, with that kind's sign-in file and network list, unless the project sets its own network list: the program,
//! sign-in and network settings above are for the kind they were set for.
//!
//! `agent.kinds` names more kinds a person may choose for one task, in place of the kind its project runs. Such a task
//! runs that kind's program as it is found on PATH, with that kind's sign-in and network list, and its project's
//! tool folders, folders shown and rules.
//!
//! An account is a login a person already has: an agent program with the folder that program keeps one login in
//! (`agent::accounts`). Each is a table of the same file, named by a short id:
//!
//!   [accounts.work]
//!   kind = "claude"
//!   label = "Work plan"
//!   login_dir = "~/.claude-work"
//!
//! Each kind's own default login is an account without being written, named by the kind's word. `agent.kinds` names
//! accounts by their id beside kinds, and a task chosen to run as one runs that kind's program with that account's
//! sign-in file. An account with `base_url` and `model` in place of `login_dir` is a local-model account
//! (`agent::server`): a model server of the person's own, no sign-in, and no key. An account with `api` (a
//! provider known by name, such as `anthropic`), or with `base_url` and `key_header` (a gateway of the person's
//! own), is a key account: the key itself is never in this file (`keys.rs`). A local-model account whose server asks for
//! a password says so (`wants_password = true`), and the password is kept where the keys are. The tables are made from the page
//! (`/api/accounts`) or in a text editor; `workroom config` reads and checks them, changes the keys of one that is
//! there already, one at a time, and keeps an account's key outside the file, read from standard input so that it
//! is in no command line:
//!
//!   workroom config account ID list | get KEY | set KEY VALUE | unset KEY
//!   workroom config account ID key | key remove | key status
//!
//!   workroom config path | list | get KEY | set KEY VALUE | unset KEY
//!   workroom config project DIR list | get KEY | set KEY VALUE | unset KEY
//!
//! A tool is an MCP server of this machine (`agent::mcp`), a table named by a short id: a program that runs in
//! the agent's sandbox (`command`, with `args` and `env`), or a remote server over HTTPS (`url`). A named agent's
//! file names the tools it uses by their ids; an agent that names none is given none but those for every agent
//! (`agents = "every"`), which each task gets, with or without a named agent. `name` is what the person calls it.
//! The tables hold no key, token or password: there is no place for one, and a value that looks like one is refused.
//!
//!   [mcp.docs]
//!   name = "Company documents"
//!   command = "/opt/mcp/docs-server"
//!   args = ["--root", "/srv/docs"]
//!   env = { DOCS_LANG = "en" }
//!
//!   [mcp.search]
//!   url = "https://mcp.example.com/mcp"
//!   agents = "every"
//!
//! A project belongs to one organization (`orgs.rs`): `org = "ID"` in the project's table, the built-in one when
//! the key is not there. It is the one thing of an organization that is a machine setting, because a project is
//! named by its folder on this machine.
//!
//!   [projects."/srv/work/letter"]
//!   org = "newsroom"
//!
//!   workroom config project DIR get org | set org ID | unset org
//!   workroom config orgs
//!
//! A project may name the workflow its new tasks get (`workflows/`), one of its organization's:
//! `workflow = "ID"` in the same table. Without it they get the organization's `default.yaml`, or the built-in
//! workflow. Like `org`, it changes nothing an agent can reach or do.
//!
//!   workroom config project DIR get workflow | set workflow ID | unset workflow
//!   workroom config workflows
//!
//! Work that starts by itself is the machine's to allow (`engine/intake.rs`). `intake.schedules = "on"` lets the
//! schedules written in workflow files fire, and a project carries the word such a schedule names it by
//! (`intake = "WORD"` in the project's table), since a workflow file holds no folder. A webhook is a table,
//! `[hooks.ID]` with `project`, `workflow`, `org` and `title`; its key is not here but in the data folder
//! (`hooks.rs`). `intake.hooks_start = "run"` lets an item a webhook made run its first step without the person.
//!
//!   [intake]
//!   schedules = "on"
//!
//!   [hooks.inbox]
//!   project = "/srv/work/letter"
//!   workflow = "triage"
//!
//!   workroom config project DIR get intake | set intake WORD | unset intake
//!   workroom config schedules
//!   workroom config hooks

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

pub mod budget_table;
pub mod sandbox_off;
pub mod web_search;

mod file;
pub use file::*;

mod table;
pub use table::*;

use agent::accounts::Account;
use agent::entry::AgentEntry;
use agent::kinds::AgentKind;
use agent::mcp::McpServer;
use basics::paths::folder_var;
use budget_table::{Budget, BudgetText, BUDGETS, BUDGET_KEYS};

use toml_edit::{value, Array, DocumentMut, InlineTable, Item, Table};

// The parts of the module, whose items are named as the module's own.
mod agents;
pub use agents::*;
mod entries;
mod named;
mod projects;

/// What a saved file holds where nothing is set. A blank one is what an editor leaves for a moment while it saves.
const NOTHING_SET: &str = "# Nothing is set here: Workroom uses its defaults.\n";

/// What new work runs as when nobody chooses ([`Agents::default_word`]): the agent every project runs, or one that
/// `agent.kinds` offers. It widens nothing (each one it may name is offered already, and "Before you start" lists
/// them), so it does not ask again; it only says which of them a task gets when its form, webhook or schedule names
/// none. A person with a paid sign-in and a model server of their own picks which one runs by default here.
pub const AGENT_DEFAULT: &str = "agent.default";

/// Which agents an agent at work may send a message to (`engine::messages`): those of every other item of its
/// project (`project`, the default), of its item's family only (`family`), or none (`off`). A message from one agent
/// can start another's turn, so this is one of the settings that ask "Before you start" again.
pub const MESSAGES_REACH: &str = "messages.reach";

/// Which other items' sessions an agent at work may read (`engine::session_reading`): their conversations and records,
/// read-only. The items of its project and of its goal in the organization's other projects (`goal`, the default),
/// of its project (`project`), of its item's family (`family`), or none (`off`). What an agent reads can steer it, so
/// this is one of the settings that ask "Before you start" again when widened.
pub const SESSIONS_REACH: &str = "sessions.reach";

/// Which service an agent's `web_search` goes to (`engine::web`): `exa` (the default), `parallel`, `searxng` (the
/// person's own server, at [`WEB_SEARXNG`]), `account` (an account of the person's, at [`WEB_ACCOUNT`]) or `off`. A
/// search leaves this machine, so a change of it asks "Before you start" again. It says nothing of `read_web_page`,
/// which reads the address itself and asks no service.
pub const WEB_SEARCH: &str = "web.search";
pub(crate) const WEB_SEARXNG: &str = "web.searxng";
pub const WEB_ACCOUNT: &str = "web.account";

/// The accounts an item moves along, in order, when its account reaches its usage limit ([`Settings::fallback`],
/// `engine::rest`). None by default: an item waits for its own account's reset.
pub const FALLBACK: &str = "agent.fallback";

/// How many turns may run at once on each account or model server ([`Settings::turns_at_once`]), on this machine, and
/// how much of its memory must be free for one to start: what turns wait in line for (`engine::turn_line`). None and
/// 0, the defaults: no limit.
pub const TURNS_AT_ONCE: &str = "agent.turns_at_once";
pub const MACHINE_TURNS: &str = "machine.turns";
pub const MACHINE_FREE_MEMORY: &str = "machine.free_memory";

/// The last percent of each limit of an account's plan that the person keeps for themselves ([`Settings::keep_for_me`],
/// `engine::kept_for_me`): past it, turns they did not ask for wait in line. None by default.
pub const KEEP_FOR_ME: &str = "agent.keep_for_me";
/// Whether such a turn goes on with the next account of [`FALLBACK`] instead (`on`), or waits (`off`, the default).
pub const KEPT_GOES_ON: &str = "agent.kept_goes_on";

/// How many heavy commands may go at once on this machine, and how much of its memory must be free for one to start
/// beside another (`engine::check_line`). 0, the default of the first: no limit. The second is worked out from the
/// machine when nothing sets it.
pub const MACHINE_COMMANDS: &str = "machine.commands";
pub const MACHINE_COMMAND_MEMORY: &str = "machine.command_memory";

/// How little of this machine's memory may be free before commands are paused (`engine::memory_watch`). Worked out from
/// the machine when nothing sets it; 0: none is ever paused.
pub const MACHINE_PAUSE_BELOW: &str = "machine.pause_below";

/// How much of the disk with Workroom's data is to stay free before Workroom clears what it can build again, and after how
/// many days what a still task keeps of it goes in any case (`engine::disk_room`). The first is worked out from the disk
/// when nothing sets it. 0: never.
pub const MACHINE_FREE_DISK: &str = "machine.free_disk";
/// How long a check, a setup or an agent's own run of a check may go on (`engine::check`), and the most memory one
/// sandbox may hold (`engine::sandbox_room`).
pub const MACHINE_COMMAND_MINUTES: &str = "machine.command_minutes";
pub const MACHINE_SANDBOX_MEMORY: &str = "machine.sandbox_memory";
/// The most one copy of a project may hold (`copy_size::Room`).
pub const MACHINE_COPY_SIZE: &str = "machine.copy_size";
pub const MACHINE_BUILDS_DAYS: &str = "machine.builds_days";

/// How long a turn may go without a line from its agent program before it is ended ([`Settings::quiet_secs`]).
pub const QUIET_MINUTES: &str = "agent.quiet_minutes";

/// How long an agent's program is kept, held still, after its turn, so that the next turn in the same task goes on in
/// it instead of starting the sandbox's program again ([`Settings::warm_secs`], `engine::warm`). 0, the default: off.
pub(crate) const WARM_MINUTES: &str = "agent.warm_minutes";

/// How long a restart of Workroom waits for running commands to end ([`Settings::restart_wait_secs`],
/// `engine::restart`).
pub(crate) const RESTART_WAIT_MINUTES: &str = "restart.wait_minutes";

/// How long whoever drives a task for the person may be quiet before the task is the person's
/// ([`Settings::maker_quiet_secs`], `engine::whose_move`). 0: it never becomes theirs that way.
pub const MAKER_QUIET_HOURS: &str = "tasks.maker_quiet_hours";

/// How many days an "always allow" given for a project holds before it lapses and Workroom asks again
/// ([`Settings::project_allow_secs`], `engine::lapses`). 0, the default: until the person takes it back.
pub const PROJECT_ALLOW_DAYS: &str = "rules.project_allow_days";

/// How many daily backups of Workroom's own data are kept ([`Settings::backup_keep`], `backup.rs`); 0 makes none.
pub const BACKUP_KEEP: &str = "backup.keep";

/// Whether a task's first turn, and Update from the base, fetch the remote branch a project's base follows and say
/// when the base is behind it, with a button that brings it up to date (`engine::base_remote`): `on`, the default;
/// `update`, which brings the base up to date by itself first where that loses nothing (a fast-forward); or `off`. It reaches nothing an agent can
/// use, so it is not one a project has of its own (those are about its agents) and it asks nothing again.
pub const BASE_CHECK_REMOTE: &str = "base.check_remote";

/// Whether the schedules of workflow files fire. Off unless the person turns it on, on this machine: an
/// organization's folder that was copied here starts nothing by being here.
pub const INTAKE_SCHEDULES: &str = "intake.schedules";
/// Whether an item a webhook made runs its first step's actions by itself (`run`) or waits for the person
/// (`wait`, the default): what such an item holds was written outside.
pub const INTAKE_HOOKS_START: &str = "intake.hooks_start";

/// The table of the file that holds the projects' own settings, one table per project folder.
const PROJECTS: &str = "projects";

/// The organization a project belongs to: one more key of a project's table, `org = "ID"`. It is not one of
/// `PROJECT_KEYS`: it changes nothing an agent can reach or do, only which named agents and standing notes its
/// tasks are offered (`orgs.rs`). Without it a project is in the built-in organization.
pub const PROJECT_ORG: &str = "org";

/// The workspace of its organization a project is in (`workspaces.rs`): one more key of a project's table,
/// `workspace = "ID"`. Like `org` it is not one of `PROJECT_KEYS`: no setting comes from it. The limits of that workspace's
/// file only narrow what the settings give (`engine/holds.rs`). Without it the project is the organization's own.
pub const PROJECT_WORKSPACE: &str = "workspace";

/// The workflow a project's new tasks get: one more key of a project's table, `workflow = "ID"`, naming a
/// workflow of the project's organization (`workflows/`). Like `org` it is not one of `PROJECT_KEYS`. Without it
/// they get the organization's default.
pub const PROJECT_WORKFLOW: &str = "workflow";

/// The word a workflow's schedule names a project by: one more key of a project's table, `intake = "WORD"`. A
/// workflow file holds nothing of the machine, so it cannot name a folder: it names this word, and the settings
/// of each machine say which project carries it. Like `org` it is not one of `PROJECT_KEYS`.
pub const PROJECT_INTAKE: &str = "intake";

/// The table of the file that holds the webhooks, one table per hook id.
const HOOKS: &str = "hooks";

/// What a hook's table may hold: the project its items are made in (by its folder), the workflow they are put on
/// (else the one any new task of the project gets), the organization the person means (checked against the
/// project's, never used to choose), and a JSON pointer to an item's title in a request's body. No key is among
/// them: a hook's key is kept apart (`hooks.rs`).
pub const HOOK_KEYS: [&str; 4] = ["project", "workflow", "org", "title"];

/// The table of the file that holds the accounts, one table per account id.
pub const ACCOUNTS: &str = "accounts";

/// What an account's table may hold. `login_dir` is for a kind whose folder can be moved (claude, copilot).
/// `base_url` and `model` make a local-model account (`agent::server`), of Claude Code only. `api`, or `base_url`
/// with `key_header`, make a key account: where its key goes and in which header. The key itself is not among
/// them and is refused here ([`NOT_IN_THE_FILE`]). `context_tokens` is how many tokens a local-model account's
/// model takes: the one key that is written as a number. `wants_password` says that a local-model account's server asks
/// for a password, written as `true` (or [`UNENCRYPTED`]); the password is not among them either. `runs_on` is what the person calls the
/// computer a local-model account's model runs on, for the page to show.
pub const ACCOUNT_KEYS: [&str; 15] = [
    "kind",
    "label",
    "login_dir",
    "program",
    "base_url",
    "model",
    RUNS_ON,
    "api",
    "key_header",
    WANTS_PASSWORD,
    CONTEXT_TOKENS,
    "args",
    "egress",
    "login_file",
    // The organizations whose projects may use it, split at commas. Empty: every organization.
    "orgs",
];

/// The words of [`FALLBACK`]: each account's id or kind word, blanks around it dropped.
fn fallback_words(v: &str) -> Vec<String> {
    v.split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// A list of [`FALLBACK`] is names of accounts, none twice. One name alone is kept, so a list can be written one
/// name at a time (the page adds one with each Add), but moves nothing until a second is named: [`Settings::fallback`]
/// reads it as none. Whether each is an account of the file is looked at when an item moves: one that is not, or that
/// `agent.kinds` does not offer, is passed over.
fn fallback_ok(v: &str) -> Result<(), String> {
    let words = fallback_words(v);
    for (i, w) in words.iter().enumerate() {
        let slug = w.len() <= 64
            && w.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !slug {
            return Err(format!(
                "{w:?} is not the name of an account (lower-case letters, digits and dashes)"
            ));
        }
        if words[..i].contains(w) {
            return Err(format!("{w} is named twice"));
        }
    }
    Ok(())
}

/// What the number of each account is, and the most it may be: in [`TURNS_AT_ONCE`] and in [`KEEP_FOR_ME`].
pub(crate) type Numbered = (&'static str, u64);
const TURNS: Numbered = ("the number of turns", 1000);
const PERCENT: Numbered = ("the percent kept", 99);

/// The words of [`TURNS_AT_ONCE`] or [`KEEP_FOR_ME`]: each account's id or kind word with its number, `ID=N`, none
/// twice and none 0 (an account nothing may run on is one to take out of `agent.kinds`, not a line that never moves).
fn numbered_words(v: &str, (what, most): Numbered) -> Result<Vec<(String, u64)>, String> {
    let mut out: Vec<(String, u64)> = Vec::new();
    for word in fallback_words(v) {
        let (id, n) = word
            .split_once('=')
            .map(|(id, n)| (id.trim(), n.trim()))
            .ok_or_else(|| format!("{word:?} is not an account with its number, such as qwen=1"))?;
        let n = n
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=most).contains(n))
            .ok_or_else(|| format!("{word:?}: {what} is from 1 to {most}"))?;
        fallback_ok(id)?;
        if id.is_empty() || out.iter().any(|(known, _)| known == id) {
            return Err(format!("{word:?} names no account, or one named already"));
        }
        out.push((id.to_string(), n));
    }
    Ok(out)
}

/// The account key that says how many tokens the model takes. In the file it is a number; one in quotes is read too.
pub const CONTEXT_TOKENS: &str = "context_tokens";

/// The account key that says which computer its model runs on, in the person's own words. An address can't tell: one of
/// this computer may be the near end of a tunnel to another. It is shown to people and changes nothing else.
pub const RUNS_ON: &str = "runs_on";

/// The account key that says its model server asks for a password. In the file it is `true`; "true" in quotes is read
/// too, and `false` is the same as leaving it out.
pub const WANTS_PASSWORD: &str = "wants_password";
/// Its value for a server of plain HTTP on a private network: the person's own yes that the password goes there with nothing
/// encrypted, so that others on that network could read it.
pub const UNENCRYPTED: &str = "unencrypted";

/// Names a person might give a key in an account's table. Each is refused with where a key is kept instead.
pub const NOT_IN_THE_FILE: [&str; 6] = ["key", "api_key", "apikey", "token", "secret", "password"];

/// The table of the file that holds the tools (MCP servers), one table per id.
const MCP: &str = "mcp";

/// What a tool's table may hold: `command` with `args` (a list of words) and `env` (a table of plain values) for a
/// program in the sandbox, or `url` for a remote server. None of them is for a key or a header.
pub const MCP_KEYS: [&str; 8] = [
    "name",
    "command",
    "args",
    "env",
    "url",
    "agents",
    "key_header",
    "orgs",
];

/// The one word `agents` of a tool may hold: every agent gets the tool, in every task. A tool without it is for the
/// named agents whose files name it.
pub const EVERY_AGENT: &str = "every";

/// The longest name a person may give a tool, in characters.
const MAX_MCP_NAME: usize = 60;

fn env(name: &str) -> Option<String> {
    if name == "WORKROOM_HOME" && basics::paths::kept_from_tests(name) {
        return None;
    }
    std::env::var(name).ok()
}

fn key_of_env(var: &str) -> Option<&'static str> {
    SETTINGS.iter().find(|s| s.var == var).map(|s| s.key)
}

pub fn env_of_key(key: &str) -> Option<&'static str> {
    setting(key).map(|s| s.var)
}

/// Where the settings file is.
pub fn file_path() -> Option<PathBuf> {
    let text = |p: &PathBuf| p.to_str().is_some();
    folder_var("WORKROOM_CONFIG")
        .filter(text)
        .or_else(|| {
            Some(
                folder_var("XDG_CONFIG_HOME")
                    .filter(text)?
                    .join("workroom/config.toml"),
            )
        })
        .or_else(|| {
            Some(
                folder_var("HOME")
                    .filter(text)?
                    .join(".config/workroom/config.toml"),
            )
        })
}

/// Where a value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Environment,
    File,
}

/// What a setting is, and what decided it: a flag given to the program, its environment variable, the file, or
/// nothing (the default).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub key: &'static str,
    pub value: Option<String>,
    pub by: &'static str,
}

/// The settings file as read, and the environment in front of it.
#[derive(Debug, Clone)]
pub struct Settings {
    pub path: Option<PathBuf>,
    doc: DocumentMut,
}

/// Read a value of the file: a string, or a whole number. Anything else is refused by `check_doc`.
fn plain(item: &Item) -> Option<String> {
    match item.as_value()? {
        toml_edit::Value::String(s) => Some(s.value().clone()),
        toml_edit::Value::Integer(i) => Some(i.value().to_string()),
        _ => None,
    }
}

fn item_at<'a>(doc: &'a DocumentMut, key: &str) -> Option<&'a Item> {
    match key.split_once('.') {
        Some((table, name)) => doc.get(table)?.as_table_like()?.get(name),
        None => doc.get(key),
    }
}

impl Settings {
    /// Read the file at its usual place. A missing file is an empty one.
    pub fn load() -> Result<Settings, String> {
        Settings::load_from(file_path())
    }

    /// As [`Settings::load`], for a start of Workroom, and for a command that may write the file: one found empty may be one that another program is
    /// just saving, so it is looked at again for two seconds. One that is not there is a computer's first.
    pub fn load_to_change() -> Result<Settings, String> {
        Settings::load_to_change_from(file_path())
    }

    fn load_to_change_from(path: Option<PathBuf>) -> Result<Settings, String> {
        let begun = std::time::Instant::now();
        loop {
            let read = Settings::load_from(path.clone())?;
            let there = read.path.as_ref().is_some_and(|p| p.exists());
            if !(there && read.is_blank()) || begun.elapsed().as_secs() >= 2 {
                return Ok(read);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    pub fn load_from(path: Option<PathBuf>) -> Result<Settings, String> {
        path.iter().for_each(|p| basics::paths::in_a_unit_test(p));
        let text = match &path {
            Some(p) => match std::fs::read_to_string(p) {
                Ok(t) => t,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                Err(e) => return Err(format!("cannot read {}: {e}", p.display())),
            },
            None => String::new(),
        };
        let shown = path.clone().unwrap_or_default();
        let doc: DocumentMut = text
            .parse()
            .map_err(|e| format!("{} is not TOML: {e}", shown.display()))?;
        check_doc(&doc, &shown)?;
        Ok(Settings { path, doc })
    }

    /// Whether the file is not there or has nothing in it, not even a comment: as it is for a moment while an editor saves.
    pub fn is_blank(&self) -> bool {
        self.doc.to_string().trim().is_empty()
    }

    /// A value from the file alone.
    pub fn file_value(&self, key: &str) -> Option<String> {
        item_at(&self.doc, key).and_then(plain)
    }

    /// A value of the file as it is written there: a number plain (`7595`), a string in its quotes (`"none"`), and
    /// without the spaces and comment around it. None when the file does not set it.
    pub fn file_text(&self, key: &str) -> Option<String> {
        item_at(&self.doc, key).and_then(plain)?;
        let mut value = item_at(&self.doc, key)?.as_value()?.clone();
        value.decor_mut().clear();
        Some(value.to_string())
    }

    /// A value and where it came from: the environment first, then the file. An environment variable that is
    /// set and empty counts as set where empty means none (no network, no sign-in file, no folders), and as unset
    /// where empty would only mean the default (`home`, `port`, `agent.program`), so the file's value is used.
    pub fn get(&self, key: &str) -> Option<(String, Source)> {
        if let Some(v) = env_of_key(key)
            .and_then(env)
            .filter(|v| !v.is_empty() || !EMPTY_IS_DEFAULT.contains(&key))
        {
            return Some((v, Source::Environment));
        }
        self.file_value(key).map(|v| (v, Source::File))
    }

    /// Every setting in the order of `SETTINGS`, with what decided it. `flags` are the settings given on the command line
    /// (`--home`, `--port`), which win over everything else.
    pub fn resolve(&self, flags: &[(&'static str, String)]) -> Vec<Resolved> {
        SETTINGS
            .iter()
            .map(|Setting { key, .. }| {
                let (value, by) = match flags.iter().find(|(k, _)| k == key) {
                    Some((_, v)) => (Some(v.clone()), "flag"),
                    None => match self.get(key) {
                        Some((v, Source::Environment)) => (Some(v), "environment"),
                        Some((v, Source::File)) => (Some(v), "file"),
                        None => (None, "default"),
                    },
                };
                Resolved { key, value, by }
            })
            .collect()
    }

    /// Look a setting up by its environment variable's name, as the agent's rules do.
    pub fn var(&self, name: &str) -> Option<String> {
        match key_of_env(name) {
            Some(key) => self.get(key).map(|(v, _)| v),
            None => env(name),
        }
    }

    /// What new work runs as when nobody chooses (`agent.default`), trimmed; None when it names nothing.
    pub fn agent_default(&self) -> Option<String> {
        self.var("WORKROOM_AGENT_DEFAULT")
            .map(|w| w.trim().to_string())
            .filter(|w| !w.is_empty())
    }

    /// Are the schedules of workflow files on, on this machine?
    pub fn schedules_on(&self) -> bool {
        self.word(INTAKE_SCHEDULES) == Some("on")
    }

    /// The accounts of [`FALLBACK`], in order. A list the file check would refuse reads as none, and so does one
    /// name alone: there is no other account to go on with.
    pub fn fallback(&self) -> Vec<String> {
        match self.get(FALLBACK).map(|(v, _)| v) {
            Some(v) if fallback_ok(&v).is_ok() && fallback_words(&v).len() >= 2 => {
                fallback_words(&v)
            }
            _ => Vec::new(),
        }
    }

    /// Whether [`FALLBACK`] names one account alone: kept, but it moves nothing until a second is named.
    pub fn fallback_alone(&self) -> bool {
        self.get(FALLBACK)
            .is_some_and(|(v, _)| fallback_ok(&v).is_ok() && fallback_words(&v).len() == 1)
    }

    /// How many turns may run at once on each account the person named ([`TURNS_AT_ONCE`]). A list the file check would
    /// refuse reads as none.
    pub fn turns_at_once(&self) -> Vec<(String, u64)> {
        self.get(TURNS_AT_ONCE)
            .and_then(|(v, _)| numbered_words(&v, TURNS).ok())
            .unwrap_or_default()
    }

    /// The last percent of each limit of an account's plan that the person keeps for themselves ([`KEEP_FOR_ME`]). A
    /// list the file check would refuse reads as none.
    pub fn keep_for_me(&self) -> Vec<(String, u64)> {
        self.get(KEEP_FOR_ME)
            .and_then(|(v, _)| numbered_words(&v, PERCENT).ok())
            .unwrap_or_default()
    }

    /// The same as the file has it, whatever the environment says: the list a change of the file starts from.
    pub fn keep_for_me_in_file(&self) -> Vec<(String, u64)> {
        self.file_value(KEEP_FOR_ME)
            .and_then(|v| numbered_words(&v, PERCENT).ok())
            .unwrap_or_default()
    }

    /// How many turns may run at once on this machine, 0 for no limit ([`MACHINE_TURNS`]).
    pub fn machine_turns(&self) -> u64 {
        self.count(MACHINE_TURNS)
    }

    /// How many GB of memory must be free for a turn to start, 0 for no limit ([`MACHINE_FREE_MEMORY`]).
    pub fn machine_free_memory(&self) -> u64 {
        self.count(MACHINE_FREE_MEMORY)
    }

    /// How many heavy commands may go at once on this machine, 0 for no limit ([`MACHINE_COMMANDS`]).
    pub fn machine_commands(&self) -> u64 {
        self.count(MACHINE_COMMANDS)
    }

    /// How many GB of memory must be free for a heavy command to start beside another, 0 for no limit; none when nothing
    /// sets it, and the machine's own memory says ([`MACHINE_COMMAND_MEMORY`]).
    pub fn machine_command_memory(&self) -> Option<u64> {
        self.get(MACHINE_COMMAND_MEMORY)
            .filter(|(v, _)| !v.is_empty())
            .map(|_| self.count(MACHINE_COMMAND_MEMORY))
    }

    /// How many seconds a check, a setup or an agent's own run of a check may take, 0 for as long as it needs
    /// ([`MACHINE_COMMAND_MINUTES`]).
    pub fn machine_command_secs(&self) -> u64 {
        self.count(MACHINE_COMMAND_MINUTES) * 60
    }

    /// The most GB one copy of a project may hold, 0 for no limit; none when nothing sets it, and the project's own size
    /// and the disk say ([`MACHINE_COPY_SIZE`]).
    pub fn machine_copy_size(&self) -> Option<u64> {
        self.get(MACHINE_COPY_SIZE)
            .filter(|(v, _)| !v.is_empty())
            .map(|_| self.count(MACHINE_COPY_SIZE))
    }

    /// The most GB of memory one sandbox may hold, 0 for no limit; none when nothing sets it, and the machine's own
    /// memory says ([`MACHINE_SANDBOX_MEMORY`]).
    pub fn machine_sandbox_memory(&self) -> Option<u64> {
        self.get(MACHINE_SANDBOX_MEMORY)
            .filter(|(v, _)| !v.is_empty())
            .map(|_| self.count(MACHINE_SANDBOX_MEMORY))
    }

    /// Below how many GB of free memory commands are paused, 0 for never; none when nothing sets it, and the machine's
    /// own memory says ([`MACHINE_PAUSE_BELOW`]).
    pub fn machine_pause_below(&self) -> Option<u64> {
        self.get(MACHINE_PAUSE_BELOW)
            .filter(|(v, _)| !v.is_empty())
            .map(|_| self.count(MACHINE_PAUSE_BELOW))
    }

    /// How many GB of the disk are to stay free, 0 for none looked after; none when nothing sets it, and the disk's own
    /// size says ([`MACHINE_FREE_DISK`]).
    pub fn machine_free_disk(&self) -> Option<u64> {
        self.get(MACHINE_FREE_DISK)
            .filter(|(v, _)| !v.is_empty())
            .map(|_| self.count(MACHINE_FREE_DISK))
    }

    /// After how many days what a still task keeps of its test runs goes, 0 for never ([`MACHINE_BUILDS_DAYS`]).
    pub fn machine_builds_days(&self) -> u64 {
        self.count(MACHINE_BUILDS_DAYS)
    }

    /// How many seconds a turn may go without a line from its agent program before it is ended, 0 for never
    /// ([`QUIET_MINUTES`]). A value the file check would refuse reads as the default.
    pub fn quiet_secs(&self) -> u64 {
        self.count(QUIET_MINUTES) * 60
    }

    /// How many seconds an agent's program is kept ready after its turn, 0 for not at all ([`WARM_MINUTES`]). A
    /// value the file check would refuse reads as the default.
    pub fn warm_secs(&self) -> u64 {
        self.count(WARM_MINUTES) * 60
    }

    /// How many seconds a restart of Workroom waits at most for running commands to end, 0 for not at all
    /// ([`RESTART_WAIT_MINUTES`]). A value the file check would refuse reads as the default.
    pub fn restart_wait_secs(&self) -> u64 {
        self.count(RESTART_WAIT_MINUTES) * 60
    }

    /// How many seconds a task's maker may be quiet before the task is the person's, 0 for as long as it likes
    /// ([`MAKER_QUIET_HOURS`]). A value the file check would refuse reads as the default.
    pub fn maker_quiet_secs(&self) -> u64 {
        self.count(MAKER_QUIET_HOURS) * 3600
    }

    /// How many seconds an "always allow" given for a project holds, 0 for until it is taken back
    /// ([`PROJECT_ALLOW_DAYS`]). A value the file check would refuse reads as the default.
    pub fn project_allow_secs(&self) -> i64 {
        (self.count(PROJECT_ALLOW_DAYS) * 86_400) as i64
    }

    /// How many daily backups to keep, 0 for none ([`BACKUP_KEEP`]). A value the file check would refuse reads as
    /// the default.
    pub fn backup_keep(&self) -> usize {
        self.count(BACKUP_KEEP) as usize
    }

    /// The number a [`Shape::Count`] setting is: a value the file check would refuse reads as its default.
    fn count(&self, key: &str) -> u64 {
        let v = self.get(key).map(|(v, _)| v);
        setting(key).map_or(0, |s| s.count_of(v.as_deref()))
    }

    /// The word a [`Shape::Word`] setting is, its default when it is not set; none for a word the file check would
    /// refuse.
    fn word(&self, key: &str) -> Option<&'static str> {
        let v = self.get(key).map(|(v, _)| v);
        setting(key).and_then(|s| s.word_of(v.as_deref()))
    }

    /// Which agents an agent may message: `project`, `goal`, `family` or `off` ([`MESSAGES_REACH`]). A word that is not one
    /// of them is refused where the file is checked ([`check_all`]); one written into the file by hand reads as
    /// `off`, the narrowest.
    pub fn messages_reach(&self) -> &'static str {
        self.word(MESSAGES_REACH).unwrap_or("off")
    }

    /// Which other items' sessions an agent may read: `goal`, `project`, `family` or `off` ([`SESSIONS_REACH`]). A word
    /// written into the file by hand that is not one of them reads as `off`, the narrowest.
    pub fn sessions_reach(&self) -> &'static str {
        self.word(SESSIONS_REACH).unwrap_or("off")
    }

    /// Where an agent's web searches go ([`WEB_SEARCH`]); none when they are off, for a word that is not one of the
    /// setting's, for a server of the person's own whose address is not there or cannot be read, or for an account
    /// that is not named: never another service in its place.
    pub fn searches(&self) -> Option<web_search::Service> {
        use web_search::{own_address, Service};
        match self.word(WEB_SEARCH)? {
            "exa" => Some(Service::Exa),
            "parallel" => Some(Service::Parallel),
            "searxng" => {
                let (at, _) = self.get(WEB_SEARXNG)?;
                Some(Service::Searxng(own_address(&at).ok()?))
            }
            "account" => {
                let (id, _) = self.get(WEB_ACCOUNT)?;
                let id = id.trim();
                (!id.is_empty()).then(|| Service::Account(id.to_string()))
            }
            _ => None,
        }
    }

    /// Does a task look at the remote branch its project's base follows ([`BASE_CHECK_REMOTE`])? A word the file
    /// check would refuse reads as on, the default.
    pub fn base_check_remote(&self) -> bool {
        self.word(BASE_CHECK_REMOTE) != Some("off")
    }

    /// Is the base brought up to date with its remote branch by itself, before a task starts and at Update from the
    /// base ([`BASE_CHECK_REMOTE`] `update`)? Only the person's own word turns it on.
    pub fn base_updates_itself(&self) -> bool {
        self.word(BASE_CHECK_REMOTE) == Some("update")
    }

    /// Does an item a webhook made run its first step's actions by itself?
    pub fn hooks_run(&self) -> bool {
        self.word(INTAKE_HOOKS_START) == Some("run")
    }

    /// Change the file: a value for `key`, or none.
    pub fn put(&mut self, key: &str, new: Option<&str>) {
        let (table, name) = match key.split_once('.') {
            Some((t, n)) => (Some(t), n),
            None => (None, key),
        };
        let item = || match (key, new) {
            ("port", Some(v)) => v.parse::<i64>().map(value).unwrap_or_else(|_| value(v)),
            (_, Some(v)) => value(v),
            (_, None) => Item::None,
        };
        match table {
            None => entries::set(self.doc.as_table_mut(), name, item()),
            Some(t) => {
                // `[agent]` and `agent = { ... }` are both a table of settings; either is changed in place.
                match self.doc.get_mut(t).and_then(Item::as_table_like_mut) {
                    Some(table) => entries::set(table, name, item()),
                    None if new.is_none() => {}
                    None => {
                        let mut table = Table::new();
                        table.insert(name, item());
                        self.doc[t] = Item::Table(table);
                    }
                }
            }
        }
    }

    /// Write the file in one step: a new file beside it, then a rename. One with nothing set says so, and is not blank.
    pub fn save(&self) -> Result<PathBuf, String> {
        let path = self
            .path
            .clone()
            .ok_or("no place for the settings file: set HOME or WORKROOM_CONFIG")?;
        // A settings file that is a link (into a folder of dotfiles) stays one: the file it leads to is written.
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        let text = match self.is_blank() {
            true => NOTHING_SET.to_string(),
            // Something is set again: it says so no more.
            false if self.doc.iter().next().is_some() => {
                self.doc.to_string().replace(NOTHING_SET, "")
            }
            false => self.doc.to_string(),
        };
        basics::fsutil::write_atomic(&path, text.as_bytes(), basics::fsutil::WriteOpts::PLAIN)
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        Ok(path)
    }
}

/// The data folder: the folder named with `--home`, else the setting `home`, else `$XDG_DATA_HOME/workroom`, else
/// `~/.local/share/workroom`.
pub fn home_folder(given: Option<String>, settings: &Settings) -> Option<PathBuf> {
    let text = |p: &PathBuf| p.to_str().is_some();
    given
        .or_else(|| {
            settings
                .get("home")
                .map(|(v, _)| v)
                .filter(|s| !s.is_empty())
        })
        .map(PathBuf::from)
        .or_else(|| Some(folder_var("XDG_DATA_HOME").filter(text)?.join("workroom")))
        .or_else(|| {
            Some(
                folder_var("HOME")
                    .filter(text)?
                    .join(".local/share/workroom"),
            )
        })
}

/// The data folder as `start` uses it: the one `given` or the settings name ([`home_folder`]), made when it
/// is not there, by its real path.
pub fn data_folder(given: Option<String>, settings: &Settings) -> Result<PathBuf, String> {
    let home = home_folder(given, settings).ok_or(basics::paths::NO_DATA_FOLDER)?;
    std::fs::create_dir_all(&home).map_err(|e| format!("cannot make {}: {e}", home.display()))?;
    std::fs::canonicalize(&home).map_err(|e| format!("cannot use {}: {e}", home.display()))
}

/// The port the page listens on when nothing says another.
pub const DEFAULT_PORT: u16 = 7480;

/// The port: `--port`, else the setting, else the default.
pub fn port(given: Option<u16>, settings: &Settings) -> Result<u16, String> {
    match given {
        Some(p) => Ok(p),
        None => match settings.get("port").filter(|(v, _)| !v.is_empty()) {
            Some((v, src)) => v.parse().map_err(|_| {
                format!(
                    "{} is not a port number: {v}",
                    if src == Source::Environment {
                        "WORKROOM_PORT"
                    } else {
                        "the setting port"
                    }
                )
            }),
            None => Ok(DEFAULT_PORT),
        },
    }
}

/// The address the page listens on: `--host`, else the setting, else 127.0.0.1. It is an IP address of this machine
/// (`0.0.0.0` for all of them); a name is not looked up.
pub fn host(given: Option<String>, settings: &Settings) -> Result<IpAddr, String> {
    let (text, from) = match given {
        Some(h) => (h, "--host"),
        None => match settings.get("host").filter(|(v, _)| !v.is_empty()) {
            Some((v, Source::Environment)) => (v, "WORKROOM_HOST"),
            Some((v, Source::File)) => (v, "the setting host"),
            None => return Ok(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        },
    };
    parse_host(&text).map_err(|why| format!("{from}: {why}"))
}

pub fn parse_host(text: &str) -> Result<IpAddr, String> {
    let bare = text.trim_start_matches('[').trim_end_matches(']');
    match bare {
        "localhost" => Ok(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        _ => bare.parse().map_err(|_| {
            format!("{text} is not an IP address of this machine (such as 127.0.0.1, 0.0.0.0 or 192.0.2.20)")
        }),
    }
}

/// The words of the settings that are none of their setting's words, each with what it reads as (its narrowest:
/// `off`, `wait`), in words for the person; none when every word is one. [`check_all`] refuses such a word only
/// where it is being set.
pub fn word_warnings(settings: &Settings) -> Option<String> {
    let said: Vec<String> = SETTINGS
        .iter()
        .filter_map(|s| {
            let Shape::Word(words) = s.shape else {
                return None;
            };
            let (v, _) = settings.get(s.key)?;
            if v.is_empty() || words.contains(&v.as_str()) {
                return None;
            }
            Some(format!(
                "{} is {}, not {v:?}, so it reads as {}",
                s.key,
                basics::words::or_list(words),
                narrowest(s.key)
            ))
        })
        .collect();
    (!said.is_empty()).then(|| {
        format!(
            "A setting holds a word it does not take: {}.",
            said.join("; ")
        )
    })
}

/// What a word setting holding none of its words reads as: the word that lets the least run by itself, as its
/// reader ([`Settings::messages_reach`], [`Settings::schedules_on`], [`Settings::hooks_run`]) takes it.
fn narrowest(key: &str) -> &'static str {
    match key {
        INTAKE_HOOKS_START => "wait",
        _ => "off",
    }
}

/// Would the program start with these settings? The same checks `start` makes, without starting anything. The
/// value of `file_key`, when given, is taken from the file even where the environment has one: it is the value
/// being saved.
pub fn check_all(settings: &Settings, file_key: Option<&str>) -> Result<(), String> {
    let pick = |key: &str| -> Option<String> {
        if Some(key) == file_key {
            settings.file_value(key)
        } else {
            settings.get(key).map(|(v, _)| v)
        }
    };
    // What can be told from each value alone, in the order of the table. The data folder, the agent's kind and
    // rules, and the lists of places are checked below, where they are used.
    // A word (`messages.reach`, `intake.schedules`...) is checked strictly only where it is being set: elsewhere a
    // word that is not one of the setting's reads as its narrowest ([`Setting::word_of`]), and [`word_warnings`]
    // says so. Else an old word written by hand, or in the environment, would refuse every save of any other
    // setting, and a reload would leave agents with the wider value from before.
    for s in &SETTINGS {
        if matches!(s.shape, Shape::Word(_)) && Some(s.key) != file_key {
            continue;
        }
        if let Some(v) = pick(s.key).filter(|v| !v.is_empty()) {
            check_value(s, &v)?;
        }
    }
    // The web search settings, like a word: checked where one of them is being set.
    if matches!(file_key, Some(WEB_SEARCH | WEB_SEARXNG | WEB_ACCOUNT)) {
        let at = pick(WEB_SEARXNG).filter(|v| !v.is_empty());
        if let Some(at) = &at {
            web_search::own_address(at).map_err(|why| format!("{WEB_SEARXNG}: {why}"))?;
        } else if pick(WEB_SEARCH).as_deref() == Some("searxng") {
            return Err(format!(
                "searches cannot go to your own SearXNG server without its address: set {WEB_SEARXNG} (Your SearXNG \
                 server's address) first, and clear it only after {WEB_SEARCH} names another service"
            ));
        }
        let account = pick(WEB_ACCOUNT).filter(|v| !v.trim().is_empty());
        if pick(WEB_SEARCH).as_deref() == Some("account") && account.is_none() {
            return Err(format!(
                "searches cannot go to one of your accounts without choosing one: set {WEB_ACCOUNT} first, and clear \
                 it only after {WEB_SEARCH} names another service"
            ));
        }
    }
    let home = pick("home")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .or_else(|| home_folder(None, settings))
        .ok_or("no data folder: set home")?;
    if !home.is_absolute() {
        return Err(format!(
            "home must be an absolute path (got {})",
            home.display()
        ));
    }
    let user_home = basics::paths::user_home();
    let global = |name: &str| match key_of_env(name) {
        Some(key) => pick(key),
        None => env(name),
    };
    let accounts = accounts_of(settings, user_home.as_deref(), &home, &[])?;
    // Only where it is being set: an account taken out later leaves a number nothing counts against, which refuses
    // no other save.
    for (key, numbered) in [(TURNS_AT_ONCE, TURNS), (KEEP_FOR_ME, PERCENT)] {
        if file_key != Some(key) {
            continue;
        }
        for (id, _) in numbered_words(&pick(key).unwrap_or_default(), numbered)? {
            if AgentKind::parse(Some(&id)).is_err() && !accounts.iter().any(|a| a.id == id) {
                return Err(format!(
                    "{key}: there is no account {id:?} (Accounts shows each one's id)"
                ));
            }
        }
    }
    let kept = kept_places(&accounts, &global);
    mcp_of(settings, user_home.as_deref(), &home, &kept)?;
    agent::entry::agent_from_lookup(user_home.as_deref(), &home, &global, &kept)?;
    for dir in settings.project_dirs() {
        agent::entry::agent_from_lookup(
            user_home.as_deref(),
            &home,
            &|name| settings.project_var_with(&dir, name, &global),
            &kept,
        )
        .map_err(|why| format!("in the settings of the project {dir}: {why}"))?;
    }
    agents_to_choose(
        user_home.as_deref(),
        &home,
        &global,
        settings,
        &accounts,
        &|program| agent::entry::find_program(program).is_some(),
    )?;
    default_ok(&global, &accounts)?;
    Ok(())
}

#[cfg(test)]
mod tests;
