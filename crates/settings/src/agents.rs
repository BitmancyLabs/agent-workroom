//! Who works on a task: the accounts the settings name, their sign-ins and model servers, the agents a project's
//! task may choose, and what each runs with.

use super::*;

/// `agent.default` names what every project runs, or one that `agent.kinds` offers: a word that is neither is
/// refused, not skipped, since a task would quietly run as something else.
pub(crate) fn default_ok(
    every: &dyn Fn(&str) -> Option<String>,
    accounts: &[Account],
) -> Result<(), String> {
    let Some(word) = every("WORKROOM_AGENT_DEFAULT").filter(|w| !w.trim().is_empty()) else {
        return Ok(());
    };
    let word = word.trim();
    let own = agent::entry::default_kind(basics::paths::user_home().as_deref(), every)?;
    let offered: Vec<String> = std::iter::once(own.word().to_string())
        .chain(chosen(every, accounts)?.into_iter().map(|c| match c {
            Chosen::Kind(k) => k.word().to_string(),
            Chosen::Account(a) => a.id.clone(),
        }))
        .collect();
    if offered.iter().any(|w| w == word) {
        return Ok(());
    }
    Err(format!(
        "{AGENT_DEFAULT} is one of what tasks are offered ({}), not {word:?}: offer it first (agent.kinds)",
        offered.join(", ")
    ))
}

/// The accounts of the file, each checked: its kind is one Workroom knows, its login folder is one an account may
/// have (`agent::accounts::login_dir`), an open ACP agent names its program, and no two accounts of a kind share a
/// login. `projects` are more project folders a login folder must not meet, besides those with settings of their own
/// in the file: a running Workroom gives the projects it knows.
pub fn accounts_of(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
    projects: &[PathBuf],
) -> Result<Vec<Account>, String> {
    let mut all: Vec<PathBuf> = settings
        .project_dirs()
        .into_iter()
        .map(PathBuf::from)
        .collect();
    all.extend(projects.iter().cloned());
    let mut out: Vec<Account> = Vec::new();
    for id in settings.account_ids() {
        let at = |why: String| format!("[{ACCOUNTS}.{id}]: {why}");
        agent::accounts::id_ok(&id).map_err(at)?;
        let text = settings.account_text(&id).unwrap_or_default();
        if text.kind.is_empty() {
            return Err(at(
                "an account needs its kind: claude, copilot, antigravity, hermes, pi or acp".into(),
            ));
        }
        let kind = AgentKind::parse(Some(&text.kind))
            .map_err(|why| at(why.replacen("agent.kind", "kind", 1)))?;
        if let Some(bad) = text
            .org_ids()
            .into_iter()
            .find(|o| !basics::names::file_id_ok(o))
        {
            return Err(at(format!(
                "orgs names organizations by their ids, split at commas: {bad:?} is not one"
            )));
        }
        for (key, v) in text.pairs() {
            let max = if key == "label" || key == RUNS_ON {
                agent::accounts::MAX_LABEL
            } else {
                1024
            };
            if v.chars().count() > max || v.chars().any(char::is_control) {
                return Err(at(format!(
                    "{key} is one line of plain text, of at most {max} characters"
                )));
            }
        }
        let login_dir = match text.login_dir.as_str() {
            "" => None,
            dir => Some(agent::accounts::login_dir(kind, dir, user_home, data, &all).map_err(at)?),
        };
        let program = Some(text.program.clone()).filter(|p| !p.is_empty());
        if kind == AgentKind::Acp && program.is_none() {
            return Err(at(
                "an account of an open ACP agent needs its program".into()
            ));
        }
        let acp = acp_own(kind, &text, user_home, data, &all).map_err(at)?;
        let server = account_server(kind, &text)
            .and_then(|server| with_password(server, &text, data, &id))
            .map_err(at)?;
        if !text.runs_on.is_empty() && !server.as_ref().is_some_and(|s| s.key.is_none()) {
            return Err(at(format!(
                "{RUNS_ON} is for a local-model account (base_url and model, with no api and no key_header): it says \
                 which computer your own model runs on"
            )));
        }
        if kind.needs_model_server() && server.is_none() {
            return Err(at(if kind.takes("key") {
                format!(
                    "an account of {} needs base_url and model, a model server of your own, or api and model, a \
                     provider you have a key for ({})",
                    kind.name(),
                    agent::server::APIS
                        .iter()
                        .filter(|a| a.kind == kind)
                        .map(|a| a.word)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            } else {
                format!(
                    "an account of {} needs base_url and model: it runs on a model server of your own",
                    kind.name()
                )
            }));
        }
        // An account is a program and the place of one login: a second name for the same login is a mistake. Two
        // key accounts of one place are not: each has a key of its own.
        let keyed = server.as_ref().is_some_and(|s| s.key.is_some());
        // The same server and model under two context sizes is the same login too, and with a password and without.
        let place = |s: &Option<agent::server::ModelServer>| {
            s.clone().map(|s| agent::server::ModelServer {
                context_tokens: None,
                password: None,
                ..s
            })
        };
        if let Some(twin) = out.iter().filter(|_| !keyed).find(|a| {
            a.kind == kind
                && a.login_dir == login_dir
                && a.program == program
                && a.acp == acp
                && place(&a.server) == place(&server)
        }) {
            return Err(at(format!(
                "is the same login as the account {}: the same program and login folder",
                twin.id
            )));
        }
        out.push(Account {
            id,
            kind,
            label: text.label,
            login_dir,
            program,
            server,
            acp,
        });
    }
    Ok(out)
}

/// What an account of an open ACP agent (`acp`) names of its own (`args`, `egress`, `login_file`), each checked as
/// `agent.args`, `agent.egress` and an account's sign-in are: a named profile of a program Workroom does not know.
/// Another kind's program, words and places are Workroom's own, so for it these keys are refused, not ignored.
fn acp_own(
    kind: AgentKind,
    text: &AccountText,
    user_home: Option<&Path>,
    data: &Path,
    projects: &[PathBuf],
) -> Result<agent::accounts::AcpOwn, String> {
    let given = [
        ("args", &text.args),
        ("egress", &text.egress),
        ("login_file", &text.login_file),
    ];
    if kind != AgentKind::Acp {
        if let Some((key, _)) = given.iter().find(|(_, v)| !v.is_empty()) {
            return Err(format!(
                "{key} is for an account of an open ACP agent (kind = \"acp\"), whose program Workroom does not \
                 know; {} is started with its own",
                kind.name()
            ));
        }
        return Ok(agent::accounts::AcpOwn::default());
    }
    let egress = proxy::parse_places(&text.egress).map_err(|why| format!("egress: {why}"))?;
    let sign_in_file = match text.login_file.as_str() {
        "" => None,
        file => Some(agent::accounts::sign_in_file(
            file, user_home, data, projects,
        )?),
    };
    Ok(agent::accounts::AcpOwn {
        args: text.args.split_whitespace().map(str::to_string).collect(),
        egress,
        sign_in_file,
    })
}

/// Refuses an account whose login folder meets one of `projects`, the project folders a running Workroom knows
/// (its database's), besides those of the file that [`accounts_of`] looks at: a login is kept outside every project,
/// where git would take the sign-in into a commit and a task's work copy would show it to the agent. The same holds
/// for every sign-in file of `agents`: each account's, the one set by hand (`agent.login_file`, for every project or
/// one), and each kind's default one in the home folder.
pub fn logins_outside(agents: &Agents, projects: &[PathBuf]) -> Result<(), String> {
    let accounts = &agents.accounts;
    login_dirs_outside(accounts, projects)?;
    sign_in_files_outside(agents, projects)
}

/// No account's login folder meets a project.
fn login_dirs_outside(accounts: &[Account], projects: &[PathBuf]) -> Result<(), String> {
    for account in accounts {
        let Some(login) = &account.login_dir else {
            continue;
        };
        if let Some(project) = projects
            .iter()
            .find(|p| agent::accounts::folders_meet(login, p))
        {
            return Err(format!(
                "[{ACCOUNTS}.{}]: its login folder {} meets the project {}; a login is kept outside every project",
                account.id,
                login.display(),
                project.display()
            ));
        }
    }
    Ok(())
}

/// No sign-in file (an account's, one set by hand, each kind's default one) lies in a project.
fn sign_in_files_outside(agents: &Agents, projects: &[PathBuf]) -> Result<(), String> {
    let accounts = &agents.accounts;
    let mut files: Vec<PathBuf> = accounts.iter().filter_map(Account::login_file).collect();
    files.extend(
        std::iter::once(&agents.every)
            .chain(agents.projects.values())
            .chain(agents.choices.values())
            .filter_map(|a| a.login_file.clone()),
    );
    if let Some(home) = &agents.every.user_home {
        files.extend(
            AgentKind::ALL
                .iter()
                .filter_map(|k| k.sign_in())
                .map(|f| home.join(f)),
        );
    }
    for file in &files {
        if let Some(project) = projects
            .iter()
            .find(|p| agent::accounts::folders_meet(file, p))
        {
            return Err(format!(
                "the sign-in file {} lies in the project {}; a sign-in is kept outside every project, where git \
                 would take it into a commit",
                file.display(),
                project.display()
            ));
        }
    }
    Ok(())
}

/// Takes out of `agents` every account whose login folder meets one of `projects`, and says why, in words for the
/// person; none when no account does. For a Workroom that starts with such an account (a project added before the
/// rule, say): it starts, so the person can move the login or remove the account, and no task runs as that account
/// meanwhile, as none runs as an account that is gone. The file is left as it is.
pub fn without_logins_in(agents: &mut Agents, projects: &[PathBuf]) -> Option<String> {
    let bad: Vec<(String, String)> = agents
        .accounts
        .iter()
        .filter_map(|a| {
            login_dirs_outside(std::slice::from_ref(a), projects)
                .err()
                .map(|why| (a.id.clone(), why))
        })
        .collect();
    if bad.is_empty() {
        return None;
    }
    let ids: Vec<&str> = bad.iter().map(|(id, _)| id.as_str()).collect();
    agents.accounts.retain(|a| !ids.contains(&a.id.as_str()));
    agents
        .choices
        .retain(|(_, id), _| !ids.contains(&id.as_str()));
    Some(format!(
        "An account is not used: {}. Until its login is moved out of the project, or the account is removed, no task \
         runs as {}.",
        bad.iter()
            .map(|(_, why)| why.as_str())
            .collect::<Vec<_>>()
            .join("; "),
        ids.join(", ")
    ))
}

/// A local-model account's server, from `base_url` and `model` of its table: none when neither is written.
///
/// Only an account of Claude Code or Hermes Agent can have one for now. It has no sign-in, so a `login_dir` beside it
/// is refused: a program given both a sign-in and a server of the person's own would send one to the other. `model`
/// is needed with it, and means nothing without it. `context_tokens` is for such an account only: how many tokens its model takes.
pub(super) fn account_server(
    kind: AgentKind,
    text: &AccountText,
) -> Result<Option<agent::server::ModelServer>, String> {
    if !text.api.is_empty() || !text.key_header.is_empty() {
        let server = key_account_server(kind, text)?;
        if !text.context_tokens.is_empty() {
            return Err(
                "context_tokens is for a local-model account (base_url and model, with no key): an account with \
                 an API key is not given one"
                    .into(),
            );
        }
        return Ok(Some(server));
    }
    if text.base_url.is_empty() {
        return if !text.model.is_empty() {
            Err("model is the model of a local-model account, which also needs base_url (the server's address)".into())
        } else if !text.context_tokens.is_empty() {
            Err(
                "context_tokens is how many tokens the model of a local-model account takes, which also needs \
                 base_url (the server's address) and model: an account with a sign-in runs its maker's models, \
                 whose size the program knows"
                    .into(),
            )
        } else {
            Ok(None)
        };
    }
    if !kind.takes("server") {
        let served: Vec<String> = AgentKind::ALL
            .into_iter()
            .filter(|k| k.takes("server"))
            .map(|k| format!("{} (kind = \"{}\")", k.name(), k.word()))
            .collect();
        return Err(format!(
            "base_url is for an account of {}, the programs Workroom points at a model server of your own for now; \
             {} is not",
            served.join(" or "),
            kind.name()
        ));
    }
    if !text.login_dir.is_empty() {
        return Err(
            "an account has login_dir (a sign-in) or base_url (a model server of your own with no sign-in), not \
             both: a sign-in is never sent to another server"
                .into(),
        );
    }
    if text.model.is_empty() {
        return Err(
            "a local-model account needs model: the model's name as its server knows it".into(),
        );
    }
    let mut server = agent::server::ModelServer::parse(&text.base_url, &text.model)?;
    if !text.context_tokens.is_empty() {
        server.context_tokens = Some(agent::server::context_tokens_ok(&text.context_tokens)?);
    }
    Ok(Some(server))
}

/// The server with the password it asks for (`wants_password`), as the place it is kept at: `data` is the data folder,
/// `id` the account's. Only a model server of the person's own has one: a provider's or a gateway's key is `key_header`'s.
fn with_password(
    server: Option<agent::server::ModelServer>,
    text: &AccountText,
    data: &Path,
    id: &str,
) -> Result<Option<agent::server::ModelServer>, String> {
    let unencrypted = match text.wants_password.as_str() {
        "" => return Ok(server),
        "true" => false,
        UNENCRYPTED => true,
        _ => {
            return Err(format!(
                "{WANTS_PASSWORD} is true, \"{UNENCRYPTED}\" or left out"
            ))
        }
    };
    let Some(server) = server.filter(|s| s.key.is_none()) else {
        return Err(format!(
            "{WANTS_PASSWORD} is for a local-model account (base_url and model, with no api and no key_header): it \
             says that your own model server asks for a password"
        ));
    };
    let at = agent::server::PasswordAt {
        data: data.to_path_buf(),
        account: id.to_string(),
        unencrypted,
    };
    server.with_password(at).map(Some)
}

/// The tools (MCP servers) of the file, each checked (`agent::mcp::McpServer::parse`): one of a program and a
/// remote server, nothing in it that looks like a key, and a program given by its path lying where an agent may be
/// shown a file (`agent::entry::mcp_program_place`): not among private files, and not at any account's sign-in
/// (`kept`). Whether the program is there is looked at when a task that uses the tool starts: a tool that is not
/// installed yet does not stop the settings.
pub fn mcp_of(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
    kept: &[PathBuf],
) -> Result<Vec<McpServer>, String> {
    let mut out = Vec::new();
    for id in settings.mcp_ids() {
        let at = |why: String| format!("[{MCP}.{id}]: {why}");
        let text = settings.mcp_text(&id).unwrap_or_default();
        let server = text.server(&id).map_err(at)?;
        mcp_name_ok(&text.name).map_err(at)?;
        if text.command.starts_with('/') {
            let login_file = settings
                .var("WORKROOM_AGENT_LOGIN_FILE")
                .filter(|f| !f.is_empty() && f != "none")
                .map(PathBuf::from);
            agent::entry::mcp_program_place(
                &text.command,
                user_home,
                data,
                login_file.as_deref(),
                kept,
            )
            .map_err(at)?;
        }
        out.push(server);
    }
    Ok(out)
}

/// What a person may call a tool: one line of plain text, or nothing.
fn mcp_name_ok(name: &str) -> Result<(), String> {
    if name.chars().count() > MAX_MCP_NAME {
        return Err(format!("name is longer than {MAX_MCP_NAME} characters"));
    }
    if name.chars().any(char::is_control) {
        return Err("name is one line of plain text".into());
    }
    if agent::mcp::looks_like_secret(name) {
        return Err("name looks like a key, a token or a password".into());
    }
    Ok(())
}

/// A key account's place, from `api`, or `base_url` with `key_header`, of its table.
///
/// The program that speaks the provider's API runs it: Claude Code for Anthropic's, Model only (Workroom's own agent)
/// for the OpenAI-style ones. A gateway of the person's own is either's: Claude Code asks its Messages API, Model only
/// its chat API. Model only has no models of its own, so its account names one. It has no sign-in beside the key: a
/// program given both would send one where the other belongs.
pub(super) fn key_account_server(
    kind: AgentKind,
    text: &AccountText,
) -> Result<agent::server::ModelServer, String> {
    let server = agent::server::ModelServer::keyed(
        &text.api,
        &text.base_url,
        &text.key_header,
        &text.model,
    )?;
    let wanted = match server.api() {
        Some(api) => api.kind,
        // A gateway: whichever of the two the account names, Claude Code when it names another.
        None if kind == AgentKind::Model => AgentKind::Model,
        None => AgentKind::Claude,
    };
    if kind != wanted {
        return Err(format!(
            "an account with a key for {} is an account of {} (kind = \"{}\"), the program that speaks its \
             API; {} is not",
            server.place(),
            wanted.name(),
            wanted.word(),
            kind.name()
        ));
    }
    if kind == AgentKind::Model && server.model.is_empty() {
        return Err(format!(
            "an account of Model only with a key names its model (model = \"...\"), as {} calls it: Model only \
             has no model of its own to fall back on",
            server.api().map_or("the gateway", |a| a.name)
        ));
    }
    if !text.login_dir.is_empty() {
        return Err(
            "an account has login_dir (a sign-in) or a key (api, or base_url with key_header), not both: a \
             sign-in is never sent beside a key"
                .into(),
        );
    }
    Ok(server)
}

/// What no agent is shown as a tool folder, whichever login it runs with: every account's login folder and sign-in
/// file, and the sign-in file set for every project (`agent.login_file`).
pub fn kept_places(accounts: &[Account], every: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = accounts.iter().flat_map(Account::kept).collect();
    if let Some(file) = every("WORKROOM_AGENT_LOGIN_FILE").filter(|f| !f.is_empty() && f != "none")
    {
        out.push(PathBuf::from(file));
    }
    out
}

/// Every agent as the settings say: the one every project has, each project's own, and what each project sets of its
/// own. Workroom reads them when it starts and again whenever the settings file changes, so a change is used from the
/// next turn of an agent without a restart.
#[derive(Debug, Clone)]
pub struct Agents {
    /// The settings file they are of was blank ([`Settings::is_blank`]).
    pub of_blank: bool,
    pub every: AgentEntry,
    pub projects: BTreeMap<String, AgentEntry>,
    pub own: BTreeMap<String, Vec<(&'static str, String)>>,
    /// The agents a person may choose for a task in place of the one its project runs (`agent.kinds`): kinds, and
    /// accounts by their id.
    pub choices: TaskAgents,
    /// The accounts of the settings file, whether or not `agent.kinds` offers them for a task.
    pub accounts: Vec<Account>,
    /// What `agent.kinds` names that is left out because its program is not found, in words for the person.
    pub left_out: Vec<String>,
    /// The organization of each project that is not in the built-in one, by the project's folder.
    pub orgs: BTreeMap<String, String>,
    /// The workspace of its organization each project names, by the project's folder.
    pub workspaces: BTreeMap<String, String>,
    /// The workflow each project names for its new tasks, by the project's folder.
    pub workflows: BTreeMap<String, String>,
    /// The budgets of the settings file (`budgets/`).
    pub budgets: Vec<Budget>,
    /// The word schedules name each project by, by the project's folder.
    pub intakes: BTreeMap<String, String>,
    /// The webhooks, by their id.
    pub hooks: BTreeMap<String, HookText>,
    /// `intake.schedules` is on; `intake.hooks_start` is run.
    pub schedules_on: bool,
    pub hooks_run: bool,
    /// What the settings let run with no sandbox, before the organizations of this computer are asked.
    pub sandbox_off: sandbox_off::SandboxOff,
    /// `messages.reach`: `project`, `family` or `off`.
    pub messages_reach: &'static str,
    /// `sessions.reach`: `goal`, `project`, `family` or `off`.
    pub sessions_reach: &'static str,
    /// `web.search`: where an agent's web searches go; none when they are off.
    pub searches: Option<crate::web_search::Service>,
    /// `agent.quiet_minutes`, in seconds: how long a turn may go without a line from its agent; 0 for never.
    pub quiet_secs: u64,
    /// `agent.warm_minutes`, in seconds: how long an agent's program is kept ready after its turn; 0 for not at all.
    pub warm_secs: u64,
    /// `restart.wait_minutes`, in seconds: how long a restart waits for running commands to end; 0 for not at all.
    pub restart_wait_secs: u64,
    /// `tasks.maker_quiet_hours`, in seconds: how long a task's maker may be quiet before the task is the person's; 0
    /// for as long as it likes.
    pub maker_quiet_secs: u64,
    /// `backup.keep`: how many daily backups are kept; 0 makes none.
    pub backup_keep: usize,
    /// `rules.project_allow_days`, in seconds: how long an "always allow" for a project holds; 0 for until taken back.
    pub project_allow_secs: i64,
    /// The accounts an item moves along when its account reaches its usage limit ([`FALLBACK`]).
    pub fallback: Vec<String>,
    /// The limits turns wait in line for (`engine::turn_line`): `agent.turns_at_once`, each account with its number;
    /// `machine.turns` and `machine.free_memory` (GB), 0 for no limit.
    pub turns_at_once: Vec<(String, u64)>,
    /// `agent.keep_for_me`: the last percent of an account's plan that the person keeps (`engine::kept_for_me`).
    pub keep_for_me: Vec<(String, u64)>,
    /// `agent.kept_goes_on`: what that holds goes on with the next account of `fallback`.
    pub kept_goes_on: bool,
    pub machine_turns: u64,
    pub machine_free_memory: u64,
    /// The limits heavy commands wait for each other by (`engine::check_line`): `machine.commands`, 0 for no limit, and
    /// `machine.command_memory` (GB), none for the machine's own.
    pub machine_commands: u64,
    pub machine_command_memory: Option<u64>,
    /// What one command, and one sandbox, may take (`engine::sandbox_room`): `machine.command_minutes` in seconds, 0 for
    /// as long as it needs, and `machine.sandbox_memory` (GB), 0 for no limit and none for the machine's own.
    pub machine_command_secs: u64,
    pub machine_sandbox_memory: Option<u64>,
    /// The most one copy of a project may hold (`copy_size::Room`): `machine.copy_size` (GB), 0 for no limit and none for
    /// what the project and the disk say.
    pub machine_copy_size: Option<u64>,
    /// Below how many GB of free memory commands are paused (`engine::memory_watch`): `machine.pause_below`, none for
    /// the machine's own.
    pub machine_pause_below: Option<u64>,
    /// The room on the disk Workroom looks after (`engine::disk_room`): `machine.free_disk` (GB), none for the disk's own,
    /// and `machine.builds_days`, 0 for never.
    pub machine_free_disk: Option<u64>,
    pub machine_builds_days: u64,
    /// The tools (MCP servers) of the settings file, which a named agent names by their ids.
    pub mcp: Vec<McpServer>,
    /// Those of them every agent gets, in every task (`agents = "every"`), by their ids.
    pub mcp_every: Vec<String>,
    /// What the person calls each of them that has a name of its own.
    pub mcp_names: BTreeMap<String, String>,
    /// The settings say the agent's sign-in file is none (`agent.login_file`, or WORKROOM_AGENT_LOGIN_FILE): a
    /// person who set it meant it (an agent on a model server of their own, or with an API key, needs none). This
    /// is not the same as no sign-in file being found, which "Before you start" says apart.
    pub sign_in_none: bool,
    /// `agent.default`: what new work runs as when nobody chooses; empty for what each project runs.
    pub default: String,
    /// The accounts only some organizations may use (`orgs` of `[accounts.ID]`), with those organizations. An
    /// account not here may be used by every organization.
    pub account_orgs: BTreeMap<String, Vec<String>>,
    /// Which computer an account's own model runs on, for those whose person says so (`runs_on` of `[accounts.ID]`).
    pub account_computers: BTreeMap<String, String>,
    /// The folder of the quick chats, which is every organization's: each chat says its own ([`Agents::offered`]).
    pub chats: String,
}

impl Agents {
    pub fn of(
        settings: &Settings,
        user_home: Option<&Path>,
        data: &Path,
    ) -> Result<Agents, String> {
        let accounts = accounts_of(settings, user_home, data, &[])?;
        let kept = kept_places(&accounts, &|name| settings.var(name));
        let every =
            agent::entry::agent_from_lookup(user_home, data, &|name| settings.var(name), &kept)?;
        let projects = project_agents(settings, user_home, data)?;
        let own = settings
            .project_dirs()
            .into_iter()
            .map(|dir| {
                let values = settings.project_values(&dir);
                (dir, values)
            })
            .collect();
        let (choices, left_out) = task_agents(settings, user_home, data)?;
        let orgs = settings.project_orgs();
        let mcp = mcp_of(settings, user_home, data, &kept)?;
        // As `agent::entry` reads it: the word `none`, and an empty word, both leave the agent with no sign-in file.
        let sign_in_none = settings
            .var("WORKROOM_AGENT_LOGIN_FILE")
            .is_some_and(|s| s == "none" || s.is_empty());
        let default = settings.agent_default().unwrap_or_default();
        let account_orgs = settings
            .account_ids()
            .into_iter()
            .filter_map(|id| {
                let only = settings.account_text(&id)?.org_ids();
                (!only.is_empty()).then_some((id, only))
            })
            .collect();
        let account_computers = settings
            .account_ids()
            .into_iter()
            .filter_map(|id| {
                let computer = settings.account_text(&id)?.runs_on;
                (!computer.is_empty()).then_some((id, computer))
            })
            .collect();
        Ok(Agents {
            of_blank: settings.is_blank(),
            default,
            account_orgs,
            account_computers,
            chats: data.join("chats").to_string_lossy().into_owned(),
            sign_in_none,
            budgets: settings.budgets()?,
            mcp_every: settings.mcp_every(),
            mcp_names: settings.mcp_names(),
            mcp,
            workspaces: settings.project_workspaces(),
            workflows: settings.project_workflows(),
            intakes: settings.project_intakes(),
            hooks: settings.hooks(),
            schedules_on: settings.schedules_on(),
            hooks_run: settings.hooks_run(),
            sandbox_off: settings.sandbox_off(),
            messages_reach: settings.messages_reach(),
            sessions_reach: settings.sessions_reach(),
            searches: settings.searches(),
            quiet_secs: settings.quiet_secs(),
            warm_secs: settings.warm_secs(),
            restart_wait_secs: settings.restart_wait_secs(),
            maker_quiet_secs: settings.maker_quiet_secs(),
            backup_keep: settings.backup_keep(),
            project_allow_secs: settings.project_allow_secs(),
            fallback: settings.fallback(),
            turns_at_once: settings.turns_at_once(),
            keep_for_me: settings.keep_for_me(),
            kept_goes_on: settings.word(KEPT_GOES_ON) == Some("on"),
            machine_turns: settings.machine_turns(),
            machine_free_memory: settings.machine_free_memory(),
            machine_commands: settings.machine_commands(),
            machine_command_memory: settings.machine_command_memory(),
            machine_command_secs: settings.machine_command_secs(),
            machine_sandbox_memory: settings.machine_sandbox_memory(),
            machine_copy_size: settings.machine_copy_size(),
            machine_pause_below: settings.machine_pause_below(),
            machine_free_disk: settings.machine_free_disk(),
            machine_builds_days: settings.machine_builds_days(),
            orgs,
            every,
            projects,
            own,
            choices,
            accounts,
            left_out,
        })
    }

    /// The agents a person may choose for a task on the project in `dir`: the one the project runs first, then the
    /// others `agent.kinds` names, each built with the project's settings. For the folder of the quick chats, those of
    /// every organization: whoever starts a chat, or lists them for one, asks [`Agents::may_use`] with the chat's own.
    pub fn offered(&self, dir: &str) -> Vec<&AgentEntry> {
        let key = if self.projects.contains_key(dir) {
            dir
        } else {
            ""
        };
        // The project's own first, unless it has no program to run (a machine with no agent program): a person is
        // not offered a login that cannot start.
        let own = self.for_dir(dir);
        let mut out = if own.program_found() {
            vec![own]
        } else {
            vec![]
        };
        out.extend(
            self.choices
                .iter()
                .filter(|((d, _), _)| d == key)
                .map(|(_, a)| a),
        );
        // An account only some organizations may use is offered only to their projects.
        if dir != self.chats {
            let org = self.org_of(dir);
            out.retain(|a| self.may_use(&a.id, org));
        }
        out
    }

    /// Whether the projects of organization `org` may run as the account (or kind) `id`: every account may be used
    /// by every organization, unless its `orgs` names some.
    pub fn may_use(&self, id: &str, org: &str) -> bool {
        self.account_orgs
            .get(id)
            .is_none_or(|only| only.iter().any(|o| o == org))
    }

    /// The agent named by a kind's word or by an account's id, as offered for a task on the project in `dir`. The
    /// empty word is the project's own. A name that is not offered gives none: never another login of the same kind.
    pub fn of_kind(&self, dir: &str, kind: &str) -> Option<&AgentEntry> {
        if kind.is_empty() {
            let own = self.for_dir(dir);
            // The project's own login of a machine with no agent program runs nothing: a task that names no agent
            // (one made before an account was added) runs as what new work runs as now, when that is another.
            if !own.program_found() {
                let word = self.default_word(dir);
                if !word.is_empty() {
                    return self.offered(dir).into_iter().find(|a| a.id == word);
                }
            }
            return Some(own);
        }
        self.offered(dir).into_iter().find(|a| a.id == kind)
    }

    /// The word a task on the project in `dir` runs as when nobody chooses, for what shows it: [`Agents::default_for`],
    /// with the project's own (the empty word) where that refuses.
    pub fn default_word(&self, dir: &str) -> String {
        self.default_for(dir).unwrap_or_default()
    }

    /// The word a task on the project in `dir` runs as when nobody chooses: the empty word, the project's own, when
    /// `agent.default` is empty, names what the project runs, or the project sets its own `agent.kind` (a project's
    /// own setting wins over the one of every project, as everywhere else); else `agent.default`, where it is offered
    /// there. Where it is not (its program is not found now, or the project's own `agent.kinds` leaves it out), why,
    /// in words for the person: the work is not given the project's own login instead, which may be a paid sign-in
    /// the person kept from work nobody pointed at it.
    pub fn default_for(&self, dir: &str) -> Result<String, String> {
        self.default_among(dir, &self.offered(dir))
    }

    /// The same for work of the organization `org`, which a quick chat names itself: an account that only others may
    /// use is not what it runs as.
    pub fn default_in(&self, dir: &str, org: &str) -> Result<String, String> {
        let mut offered = self.offered(dir);
        offered.retain(|a| self.may_use(&a.id, org));
        self.default_among(dir, &offered)
    }

    fn default_among(&self, dir: &str, offered: &[&AgentEntry]) -> Result<String, String> {
        if self.default.is_empty() {
            // On a machine with no agent program the project's own login cannot start: new work runs as the first
            // account offered, which is then the only way work can run at all.
            if !self.for_dir(dir).program_found() {
                return Ok(offered.first().map(|a| a.id.clone()).unwrap_or_default());
            }
            return Ok(String::new());
        }
        let own_kind = self.own.get(dir).is_some_and(|values| {
            values
                .iter()
                .any(|(k, v)| *k == "agent.kind" && !v.is_empty())
        });
        if own_kind {
            return Ok(String::new());
        }
        if self.for_dir(dir).id == self.default {
            return Ok(String::new());
        }
        if offered.iter().any(|a| a.id == self.default) {
            return Ok(self.default.clone());
        }
        Err(format!(
            "new work runs as {} (agent.default), which is not offered {} now (its program is not found, \
             agent.kinds leaves it out, or only other organizations may use it), so it is not started as another: \
             choose who runs it, or set agent.default to one that is offered",
            self.default,
            if self.projects.contains_key(dir) {
                "for this project"
            } else {
                "here"
            },
        ))
    }

    /// The account an agent runs as, when it is one of the file's.
    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// An offered agent's name for a person: the account's, or the program's.
    pub fn name_of(&self, agent: &AgentEntry) -> String {
        self.account(&agent.id)
            .map(Account::name)
            .unwrap_or_else(|| agent.kind.name().to_string())
    }

    /// The organization the project in `dir` belongs to.
    pub fn org_of(&self, dir: &str) -> &str {
        self.orgs
            .get(dir)
            .map_or(basics::names::DEFAULT_ORG, String::as_str)
    }

    /// The agent for work on the project in `dir`: with the project's own settings, when it has some.
    pub fn for_dir(&self, dir: &str) -> &AgentEntry {
        self.projects.get(dir).unwrap_or(&self.every)
    }
}

/// The agent for each project that has settings of its own, as `start` runs it: the project's values in place of the
/// ones every other project gets.
pub(crate) fn project_agents(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
) -> Result<BTreeMap<String, AgentEntry>, String> {
    let accounts = accounts_of(settings, user_home, data, &[])?;
    let kept = kept_places(&accounts, &|name| settings.var(name));
    let mut out = BTreeMap::new();
    for dir in settings.project_dirs() {
        let agent = agent::entry::agent_from_lookup(
            user_home,
            data,
            &|name| settings.project_var(&dir, name),
            &kept,
        )
        .map_err(|why| format!("in the settings of the project {dir}: {why}"))?;
        out.insert(dir, agent);
    }
    Ok(out)
}

/// One name of `agent.kinds`: a kind, which is that kind's own default login, or an account of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Chosen {
    Kind(AgentKind),
    Account(Box<Account>),
}

/// What a person may choose for a task besides the agent its project runs (`agent.kinds`), each once: kinds by their
/// word and accounts by their id. `acp` is not one: it needs a program of its own, which is set for `agent.kind` or
/// in an account. A word that is neither is refused, not skipped: a task must not quietly lose an agent to a typo.
pub fn chosen(
    every: &dyn Fn(&str) -> Option<String>,
    accounts: &[Account],
) -> Result<Vec<Chosen>, String> {
    let mut out = Vec::new();
    for word in every("WORKROOM_AGENT_KINDS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|w| !w.is_empty())
    {
        let one = match accounts.iter().find(|a| a.id == word) {
            Some(account) => Chosen::Account(Box::new(account.clone())),
            None => {
                let kind = AgentKind::parse(Some(word)).map_err(|why| {
                    format!(
                        "agent.kinds: {}, or the id of an account in [{ACCOUNTS}]",
                        why.trim_start_matches("agent.kind ")
                    )
                })?;
                if kind == AgentKind::Acp {
                    return Err(
                        "agent.kinds: acp needs a program of its own, so it can only be agent.kind or an account"
                            .into(),
                    );
                }
                if kind.needs_model_server() {
                    return Err(format!(
                        "agent.kinds: {} runs on a model server of your own, so it is named by an account \
                         (kind = \"{}\", with base_url and model)",
                        kind.name(),
                        kind.word()
                    ));
                }
                Chosen::Kind(kind)
            }
        };
        if !out.contains(&one) {
            out.push(one);
        }
    }
    Ok(out)
}

/// The value of a setting for an agent that runs as `account`, chosen for a task: the account's own program and
/// sign-in file where it names them, and for the rest what an agent of its kind gets ([`value_for_kind`]): the
/// kind's network list and words, and the project's tool folders, folders shown and rules. An account of an open ACP
/// agent (`acp`) is another program than the one `agent.kind = "acp"` sets these for, and gets no sign-in file, no
/// words and no network list. An account with a login
/// folder is given that folder's sign-in file and no other, whether or not the file is there.
pub(crate) fn value_for_account(
    account: &Account,
    name: &str,
    base: &dyn Fn(&str) -> Option<String>,
    every: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    match name {
        // A local-model account has no sign-in and its own network list, whatever is set for its kind
        // (`AgentEntry::with_server` holds the same for the entry that is built).
        "WORKROOM_AGENT_LOGIN_FILE" if account.server.is_some() => Some("none".into()),
        // A model server of the person's own, or (for Model only) a provider's or gateway's place with a key.
        agent::entry::MODEL_SERVER_VAR
            if account
                .server
                .as_ref()
                .is_some_and(|s| s.key.is_none() || account.kind == AgentKind::Model) =>
        {
            Some("1".into())
        }
        "WORKROOM_AGENT_EGRESS" if account.server.is_some() => Some(
            account
                .server
                .iter()
                .flat_map(|s| s.tunnels())
                .map(|(h, p)| format!("{h}:{p}"))
                .collect::<Vec<_>>()
                .join(","),
        ),
        // An open ACP agent's account is a program of its own, a named profile. The words, sign-in file and network
        // list set for `agent.kind = "acp"` are another program's, so it is given none of them: only what the account
        // names itself (`args`, `egress`, `login_file`), and nothing where it names nothing.
        "WORKROOM_AGENT_LOGIN_FILE" if account.kind == AgentKind::Acp => Some(
            account
                .acp
                .sign_in_file
                .as_ref()
                .map_or("none".into(), |f| f.to_string_lossy().into_owned()),
        ),
        "WORKROOM_AGENT_ARGS" if account.kind == AgentKind::Acp => Some(account.acp.args.join(" ")),
        "WORKROOM_AGENT_EGRESS" if account.kind == AgentKind::Acp => Some(
            account
                .acp
                .egress
                .iter()
                .map(|(h, p)| format!("{h}:{p}"))
                .collect::<Vec<_>>()
                .join(","),
        ),
        "WORKROOM_AGENT_PROGRAM" if account.program.is_some() => account.program.clone(),
        "WORKROOM_AGENT_LOGIN_FILE" if account.login_dir.is_some() => account
            .login_file()
            .map(|f| f.to_string_lossy().into_owned()),
        _ => value_for_kind(account.kind, name, base, every),
    }
}

/// The value of a setting for an agent of `kind` chosen for a task, where `base` gives the values of the agent its
/// project runs and `every` those of every project. The program, its words, its sign-in and its network list are set
/// for one kind of agent: another kind takes none of them, so it gets that kind's own, unless the settings of every
/// project are for that kind. The rest (tool folders, folders shown, rules) are the project's, whichever kind runs.
pub(crate) fn value_for_kind(
    kind: AgentKind,
    name: &str,
    base: &dyn Fn(&str) -> Option<String>,
    every: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    if name == "WORKROOM_AGENT_KIND" {
        return Some(kind.word().into());
    }
    if FOLLOW_THE_KIND.contains(&name) {
        let home = basics::paths::user_home();
        let of = |var: &dyn Fn(&str) -> Option<String>| {
            agent::entry::default_kind(home.as_deref(), var).ok()
        };
        return if of(base) == Some(kind) {
            base(name)
        } else if of(every) == Some(kind) {
            every(name)
        } else {
            None
        };
    }
    base(name)
}

/// The agents a person may choose for a task in place of the one its project runs: by the project's folder (`""` for
/// the projects with no settings of their own), then the kind's word or the account's id, which is the entry's `id`.
/// A kind the project runs anyway is not in it.
pub type TaskAgents = BTreeMap<(String, String), AgentEntry>;

/// The agents a person may choose for a task, and what `agent.kinds` names that is left out: a kind whose program is not
/// found (`found` says whether one is), with words for the person. A missing program does not stop the start: its kind
/// is simply not offered, nor named in "Before you start", until it is installed and Workroom starts again. Any other
/// fault in the settings of a kind still does.
pub(super) fn agents_to_choose(
    user_home: Option<&Path>,
    data: &Path,
    every: &dyn Fn(&str) -> Option<String>,
    settings: &Settings,
    accounts: &[Account],
    found: &dyn Fn(&str) -> bool,
) -> Result<(TaskAgents, Vec<String>), String> {
    let kinds = chosen(every, accounts)?;
    let kept = kept_places(accounts, every);
    let mut out = BTreeMap::new();
    let mut left_out: Vec<String> = Vec::new();
    if kinds.is_empty() {
        return Ok((out, left_out));
    }
    let mut dirs = vec![String::new()];
    dirs.extend(settings.project_dirs());
    for dir in dirs {
        let base = |name: &str| {
            if dir.is_empty() {
                every(name)
            } else {
                settings.project_var_with(&dir, name, every)
            }
        };
        let own = agent::entry::default_kind(user_home, &base)?;
        for one in &kinds {
            let (kind, id, name) = match one {
                // The project's own kind is its own agent already.
                Chosen::Kind(kind) if *kind == own => continue,
                Chosen::Kind(kind) => (*kind, kind.word().to_string(), kind.name().to_string()),
                Chosen::Account(a) => (a.kind, a.id.clone(), a.name()),
            };
            let lookup = |name: &str| match one {
                Chosen::Kind(kind) => value_for_kind(*kind, name, &base, every),
                Chosen::Account(a) => value_for_account(a, name, &base, every),
            };
            let program = lookup("WORKROOM_AGENT_PROGRAM")
                .filter(|p| !p.is_empty())
                .or_else(|| kind.program().map(str::to_string))
                .or_else(|| model_only_program(kind))
                .unwrap_or_default();
            if !found(&program) {
                let why = format!(
                    "agent.kinds names {id}, but its program `{program}` was not found: tasks are not offered {name} \
                     until it is installed and Workroom starts again"
                );
                if !left_out.contains(&why) {
                    left_out.push(why);
                }
                continue;
            }
            let found = agent::entry::agent_from_lookup(user_home, data, &lookup, &kept);
            // An install of Hermes Agent that cannot be used (gone, half updated, or with a key file among what would
            // be shown) is left out with why, as a program that is not found is: it is not the settings' fault, and
            // it does not stop every other agent.
            if let Err(why) = &found {
                let install = [
                    (agent::entry::HERMES_INSTALL_PROBLEM, "Hermes Agent's"),
                    (agent::entry::PI_INSTALL_PROBLEM, "Pi's"),
                ]
                .into_iter()
                .find_map(|(lead, whose)| why.strip_prefix(lead).map(|p| (whose, p)));
                if let Some((whose, problem)) = install {
                    let why = format!(
                        "agent.kinds names {id}, but {whose} install cannot be used: {problem}. Tasks are not \
                         offered {name} until it is put right and Workroom starts again or its settings change"
                    );
                    if !left_out.contains(&why) {
                        left_out.push(why);
                    }
                    continue;
                }
            }
            let mut agent = found.map_err(|why| {
                let place = if dir.is_empty() {
                    String::new()
                } else {
                    format!(" in the settings of the project {dir}")
                };
                format!("agent.kinds names {id}{place}: {why}")
            })?;
            // An account's agent is named by the account: its sessions, its record entries and its task.
            agent.id = id.clone();
            if let Chosen::Account(a) = one {
                if let Some(server) = &a.server {
                    agent = agent.with_server(server.clone());
                }
            }
            out.insert((dir.clone(), id), agent);
        }
    }
    Ok((out, left_out))
}

/// The agents a person may choose for a task, as `start` runs them, and the words for each kind left out because its
/// program is not found.
pub fn task_agents(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
) -> Result<(TaskAgents, Vec<String>), String> {
    let accounts = accounts_of(settings, user_home, data, &[])?;
    agents_to_choose(
        user_home,
        data,
        &|name| settings.var(name),
        settings,
        &accounts,
        &|program| agent::entry::find_program(program).is_some(),
    )
}

/// Model only runs Workroom's own chat agent: this program, wherever it is.
pub fn model_only_program(kind: AgentKind) -> Option<String> {
    (kind == AgentKind::Model)
        .then(|| {
            agent::entry::this_program()
                .ok()
                .map(|p| p.display().to_string())
        })
        .flatten()
}
