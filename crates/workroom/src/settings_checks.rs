//! Whether the person's settings fit this machine: the data folder, the agent program and its sign-in, the accounts and
//! their keys, the agents a task may choose, the tools shown to them, the budgets and the port, with the fix for each
//! that does not. It changes nothing. What agents need whatever the settings is in `machine_checks.rs`.

use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::ask::first_line;
use crate::checks::{check, Check, Status};
use crate::disk::{free_bytes, LOW_SPACE};
use crate::settings::{self, Settings};

fn gigabytes(n: u64) -> String {
    format!("{:.1} GB", n as f64 / (1u64 << 30) as f64)
}

/// What doctor says of the agent program's sign-in file. `set` is what the settings say of it
/// (`agent.login_file`, or WORKROOM_AGENT_LOGIN_FILE), when they say anything. A person who set `none` meant it
/// (an agent on a model server of their own, or with an API key, needs no sign-in): that is no warning. Nor is a
/// sign-in that is not there when new work runs as an account that needs none (`no_sign_in_needed`, its id): a
/// model server of the person's own or an API key.
fn sign_in_check(
    kind: agent::kinds::AgentKind,
    login_file: Option<&Path>,
    set: Option<&str>,
    no_sign_in_needed: Option<&str>,
) -> Check {
    let meant_none = set.is_some_and(|s| s.trim() == "none");
    // The program's own sign-in command, for the program that runs: Copilot CLI's is not Claude Code's.
    let sign_in = kind.sign_in_command().unwrap_or("the program");
    match login_file {
        Some(f) if !f.exists() => check(
            "sign-in",
            Status::Warn,
            format!("the sign-in file {} is not there, so none is shown to the agent", f.display()),
            vec![format!("Check the setting agent.login_file, or sign in: run `{sign_in}` once in a terminal.")],
        ),
        Some(f) => check(
            "sign-in",
            Status::Pass,
            format!("the agent program's sign-in file is there ({}); Workroom does not open it", f.display()),
            vec![],
        ),
        None if meant_none => check(
            "sign-in",
            Status::Pass,
            "none is shown to the agent, as your settings say (agent.login_file is none). A task on an account \
             with a model server of your own or an API key needs none",
            vec![],
        ),
        None => match no_sign_in_needed {
            Some(id) => check(
                "sign-in",
                Status::Pass,
                format!(
                    "no sign-in file for the agent program was found, and none is needed: new work runs as the \
                     account {id}, on a model server of your own or with an API key"
                ),
                vec![],
            ),
            // Either of two ways will do, and the second needs no sign-in at all: the page's setup has a step for it
            // right after this one.
            None => check(
                "sign-in",
                Status::Warn,
                "no sign-in file for the agent program was found",
                vec![
                    format!("Either sign in: run `{sign_in}` once in a terminal. Workroom never asks for your sign-in and never reads it."),
                    "Or add an account that needs no sign-in, a model server of your own or an API key, and run new work as it: on the page, setup's step Your accounts, or Accounts.".into(),
                    "If the agent signs in another way, this is not a problem. To say that no sign-in is meant: workroom config set agent.login_file none".into(),
                ],
            ),
        },
    }
}

/// The checks that depend on the settings: the agent program, its sign-in, the data folder and the port.
pub fn configured(settings: &Settings, home: Option<&Path>, port: Option<u16>) -> Vec<Check> {
    let user_home = crate::paths::user_home();
    let user_home = user_home.as_deref();
    let shown_home = home
        .map(Path::to_path_buf)
        .or_else(|| settings::home_folder(None, settings));
    let mut out = vec![data_folder_check(shown_home.as_deref())];
    let data = shown_home.unwrap_or_else(|| PathBuf::from("/nonexistent"));
    // New work runs as an account that needs no sign-in: a model server of the person's own, or an API key.
    let no_sign_in_needed = settings::Agents::of(settings, user_home, &data)
        .ok()
        .and_then(|agents| new_work_needs_no_sign_in(&agents, &settings.project_dirs()));
    let no_sign_in_needed = no_sign_in_needed.as_deref();
    let (program, agent) = agent_program_check(settings, user_home, &data, no_sign_in_needed);
    out.push(program);
    if let Some(agent) = &agent {
        out.push(sign_in_check(
            agent.kind,
            agent.login_file.as_deref(),
            settings.var("WORKROOM_AGENT_LOGIN_FILE").as_deref(),
            no_sign_in_needed,
        ));
    }
    out.extend(kept_keys(settings, user_home, &data));
    let (more_agents, others_to_choose) = more_agents_check(settings, user_home, &data);
    out.extend(more_agents);
    if let (Some(agent), Some(home)) = (&agent, user_home) {
        out.extend(sandbox_tools_checks(settings, agent, home, &data, None));
        if agent.kind != agent::kinds::AgentKind::Claude || others_to_choose {
            out.extend(crate::sandbox_tools::home_note(&agent.extra_ro));
        }
    }
    out.extend(budget_checks(settings, user_home, &data));
    out.push(port_check(settings, port));
    out
}

/// The data folder `dir`, there already or to be made: whether this user can write it, and how much room it has.
fn data_folder_check(dir: Option<&Path>) -> Check {
    let Some(dir) = dir else {
        return check(
            "data folder",
            Status::Fail,
            crate::paths::NO_DATA_FOLDER,
            vec![],
        );
    };
    let mut at = dir;
    while !at.exists() {
        match at.parent() {
            Some(p) => at = p,
            None => break,
        }
    }
    let writable = rustix::fs::access(at, rustix::fs::Access::WRITE_OK).is_ok();
    let space = free_bytes(dir);
    let made = if dir.exists() { "" } else { " (will be made)" };
    match (writable, space) {
        (false, _) => check(
            "data folder",
            Status::Fail,
            format!("{} cannot be written by this user", at.display()),
            vec!["Pick another: workroom config set home /some/folder".into()],
        ),
        (true, Some(n)) if n < LOW_SPACE => check(
            "data folder",
            Status::Warn,
            format!(
                "{}{made}: only {} free; each task copies its project",
                dir.display(),
                gigabytes(n)
            ),
            vec![],
        ),
        (true, Some(n)) => check(
            "data folder",
            Status::Pass,
            format!("{}{made}, {} free", dir.display(), gigabytes(n)),
            vec![],
        ),
        (true, None) => check(
            "data folder",
            Status::Pass,
            format!("{}{made}", dir.display()),
            vec![],
        ),
    }
}

/// The agent every project runs, unless it names another: whether its program answers. With the check, that agent,
/// where its program is found.
fn agent_program_check(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
    no_sign_in_needed: Option<&str>,
) -> (Check, Option<agent::entry::AgentEntry>) {
    // The accounts' sign-ins, which no tool folder may meet. A fault in the accounts themselves is told by
    // `more_agents_check`.
    let accounts = settings::accounts_of(settings, user_home, data, &[]).unwrap_or_default();
    let kept = settings::kept_places(&accounts, &|name| settings.var(name));
    match agent::entry::agent_from_lookup(user_home, data, &|name| settings.var(name), &kept) {
        Err(why) => {
            let unusable = check(
                "agent program",
                Status::Fail,
                why,
                agent::entry::no_agent_program_fixes(),
            );
            (unusable, None)
        }
        // No agent program on this machine, and none set: Workroom starts all the same, and setup's accounts step
        // offers the ways out. Nothing to warn of when new work runs as a model server of the person's own.
        Ok(agent) if !agent.program_found() => {
            let none_here = match no_sign_in_needed {
                Some(id) => check(
                    "agent program",
                    Status::Pass,
                    format!("no agent program of a plan is on this machine; new work runs as the account {id}, on a model server of your own or with an API key"),
                    vec![],
                ),
                None => check(
                    "agent program",
                    Status::Warn,
                    agent::entry::NO_AGENT_PROGRAM,
                    agent::entry::no_agent_program_fixes(),
                ),
            };
            (none_here, None)
        }
        Ok(agent) => {
            let asked = match first_line(&agent.program, &["--version"], Duration::from_secs(20)) {
                Ok(v) => check(
                    "agent program",
                    Status::Pass,
                    format!(
                        "{} ({})",
                        agent.program.display(),
                        if v.is_empty() { "no version said" } else { &v }
                    ),
                    vec![],
                ),
                Err(e) => check(
                    "agent program",
                    Status::Fail,
                    format!("{} does not answer --version: {e}", agent.program.display()),
                    vec![],
                ),
            };
            (asked, Some(agent))
        }
    }
}

/// How each of those that are left out starts, which a failure of the whole list does too; the id follows.
pub const LEFT_OUT: &str = "agent.kinds names ";
/// How the list of them starts.
pub const MAY_CHOOSE: &str = "a task may also choose ";

/// The agents a task may choose (agent.kinds): one whose program is not found is left out, not a failure. With the
/// check, whether another than Claude Code is among them; that is not asked where one is left out.
fn more_agents_check(
    settings: &Settings,
    user_home: Option<&Path>,
    data: &Path,
) -> (Option<Check>, bool) {
    match settings::task_agents(settings, user_home, data) {
        Err(why) => (Some(check("more agents", Status::Fail, why, vec![])), false),
        Ok((_, left_out)) if !left_out.is_empty() => {
            let some_missing = check(
                "more agents",
                Status::Warn,
                left_out.join("; "),
                vec!["Install the program, or take its name out of agent.kinds.".into()],
            );
            (Some(some_missing), false)
        }
        Ok((choices, _)) if !choices.is_empty() => {
            let mut kinds: Vec<&str> = choices.keys().map(|(_, k)| k.as_str()).collect();
            let others = kinds
                .iter()
                .any(|k| *k != agent::kinds::AgentKind::Claude.word());
            kinds.sort_unstable();
            kinds.dedup();
            let all_here = check(
                "more agents",
                Status::Pass,
                format!("{MAY_CHOOSE}{}", kinds.join(", ")),
                vec![],
            );
            (Some(all_here), others)
        }
        Ok(_) => (None, false),
    }
}

fn port_check(settings: &Settings, port: Option<u16>) -> Check {
    match settings::port(port, settings) {
        Err(why) => check("port", Status::Fail, why, vec![]),
        Ok(p) => match TcpListener::bind((Ipv4Addr::LOCALHOST, p)) {
            Ok(_) => check(
                "port",
                Status::Pass,
                format!("127.0.0.1:{p} is free"),
                vec![],
            ),
            Err(e) => check(
                "port",
                Status::Warn,
                format!("127.0.0.1:{p} is taken ({e}); a Workroom may be running there already"),
                vec![format!(
                    "Pick another: workroom start --port N, or workroom config set port N"
                )],
            ),
        },
    }
}

/// The tools and package caches found on this machine that agents are not shown yet, with the settings that show
/// them (`sandbox_tools`). An offer the agent's own rules would refuse is not made.
/// `kinds` keeps what is for those kinds of project only (the first-project checks).
pub fn sandbox_tools_checks(
    settings: &Settings,
    agent: &agent::entry::AgentEntry,
    home: &Path,
    data: &Path,
    kinds: Option<&[&str]>,
) -> Vec<Check> {
    use crate::sandbox_tools::{checks, look, Machine, Shown};
    let accounts = settings::accounts_of(settings, Some(home), data, &[]).unwrap_or_default();
    let kept = settings::kept_places(&accounts, &|name| settings.var(name));
    let var = |name: &str| std::env::var(name).ok();
    let found = look(&Machine { home, var: &var });
    let allowed = |var: &str, value: &str| {
        agent::entry::agent_from_lookup(
            Some(home),
            data,
            &|name| {
                if name == var {
                    Some(value.to_string())
                } else {
                    settings.var(name)
                }
            },
            &kept,
        )
        .map(|_| ())
    };
    let shown = Shown {
        tools: &agent.tools,
        extra_ro: &agent.extra_ro,
    };
    checks(&found, &shown, kinds, &allowed, "workroom config set")
}

/// The folders of the projects there are, as the database has them. None: it is not there, or cannot be read.
fn folders_of_projects(data: &Path) -> Option<Vec<String>> {
    use crate::project_folder::{self, WorksIn};
    let file = crate::paths::db_file(data);
    let conn = file
        .exists()
        .then(|| crate::db::open_to_read(&file).ok())??;
    let all = project_folder::all(&conn).ok()?;
    Some(all.iter().map(|p| p.folder().to_string()).collect())
}

/// The budgets of the settings file, one line each: what it limits, and, for one in `usd` or `tokens` on an
/// account whose program does not report that, that it cannot be measured and stops nothing.
fn budget_checks(settings: &Settings, user_home: Option<&Path>, data: &Path) -> Vec<Check> {
    use crate::budgets::{Measure, Scope};
    use agent::kinds::{AgentKind, Protocol};
    let budgets = match settings.budgets() {
        Ok(b) => b,
        Err(why) => return vec![check("budgets", Status::Fail, why, vec![])],
    };
    let accounts = settings::accounts_of(settings, user_home, data, &[]).unwrap_or_default();
    let projects = budgets
        .iter()
        .any(|b| matches!(b.scope, Scope::Project(_)))
        .then(|| folders_of_projects(data))
        .flatten();
    budgets
        .iter()
        .map(|b| {
            let name = "budget";
            let words = format!("{}: {}", b.id, b.in_words());
            let not_there = match &b.scope {
                Scope::Workspace { org, id } => crate::orgs::root()
                    .is_none_or(|root| !crate::workspaces::is_there(&root, org, id))
                    .then(|| crate::budgets::no_workspace(org, id)),
                // Before anything has run there is no list of projects to ask.
                Scope::Project(folder) => projects
                    .as_ref()
                    .is_some_and(|all| !all.contains(folder))
                    .then(|| crate::budgets::no_project(folder)),
                _ => None,
            };
            if let Some(why) = not_there {
                let hint = "Name one that is there (`workroom config orgs` shows the workspaces), or take the budget out.";
                return check(name, Status::Warn, format!("{words}: {why}"), vec![hint.into()]);
            }
            let Scope::Account(id) = &b.scope else {
                return check(name, Status::Pass, words, vec![]);
            };
            let account = accounts.iter().find(|a| a.id == *id);
            let kind = account
                .map(|a| a.kind)
                .or_else(|| AgentKind::of_default_login(id));
            let Some(kind) = kind else {
                return check(
                    name,
                    Status::Warn,
                    format!("{words}: there is no account {id}, so it counts nothing"),
                    vec![format!("Name an account of the settings file, or a program's own login: {}", AgentKind::ALL.into_iter().filter_map(|k| AgentKind::of_default_login(k.word())).map(|k| k.word()).collect::<Vec<_>>().join(", "))],
                );
            };
            let own_server = account.is_some_and(|a| a.server.is_some());
            let cannot = match (b.measure, kind.protocol()) {
                (Measure::Turns, _) => None,
                (Measure::Usd, Protocol::Acp) => Some(format!(
                    "{} may not say what a turn costs, as not every program does",
                    kind.name()
                )),
                (Measure::Tokens, _) if !crate::budgets::says_tokens(kind) => Some(
                    "not every program says how many tokens a turn used".to_string(),
                ),
                (Measure::Usd, _) if own_server => Some(
                    "it runs on a model server of your own or an API key, and no cost is kept for either".to_string(),
                ),
                _ => None,
            };
            match cannot {
                None => check(name, Status::Pass, words, vec![]),
                Some(why) => check(
                    name,
                    Status::Warn,
                    format!(
                        "{words}: it may not be measurable, and then it stops nothing: {why}. Workroom works out no price of its own"
                    ),
                    vec!["A budget with measure = \"turns\" can always be counted.".into()],
                ),
            }
        })
        .collect()
}

/// Of a tool the person signed in to: whether that can be used. None for any other.
fn signed_in_to(data: &Path, id: &str, bound: &crate::keys::Bound) -> Option<Check> {
    let (status, said) = match crate::signins::read(data, id) {
        Ok(None) => return None,
        Ok(Some(one)) if one.ended => (Status::Warn, "the sign-in to it has ended".to_string()),
        Ok(Some(one)) if one.bound != *bound => (
            Status::Warn,
            format!(
                "the sign-in was made for {}, and the tool now names {}; it is not used",
                one.bound.words(),
                bound.words()
            ),
        ),
        Ok(Some(one)) => (
            Status::Pass,
            format!(
                "you are signed in to it at {}, and that is kept outside every sandbox",
                one.client.issuer
            ),
        ),
        Err(why) => (Status::Warn, why),
    };
    let then = match status {
        Status::Pass => vec![],
        _ => vec!["Sign in to it again: on the Tools page, open its row.".to_string()],
    };
    Some(check("tool sign-in", status, format!("{id}: {said}"), then))
}

/// Key accounts, accounts whose own server asks for a password, and tools that want a key: whether each has it, and which certificate authorities a key's place is
/// checked against. Nothing is said on a machine with none of either and no more authorities named. No key is read into
/// this.
fn kept_keys(settings: &Settings, user_home: Option<&Path>, data: &Path) -> Vec<Check> {
    use crate::keys::{extra_roots, Bound, Owner, EXTRA_ROOTS};
    let mut out = Vec::new();
    let accounts = settings::accounts_of(settings, user_home, data, &[]).unwrap_or_default();
    let tools: Vec<_> = settings
        .mcp_ids()
        .iter()
        .filter_map(|id| settings.mcp_text(id)?.server(id).ok())
        .collect();
    let of_accounts = accounts
        .iter()
        .filter_map(|a| Some((Owner::Login(&a.id), Bound::of(a.server.as_ref()?)?)));
    let of_tools = tools
        .iter()
        .filter_map(|t| Some((Owner::Tool(&t.id), Bound::of_tool(t)?)));
    let keyed: Vec<(Owner, Bound)> = of_accounts.chain(of_tools).collect();
    let more = extra_roots();
    let moved: Vec<(&str, String)> = STORE_VARS
        .iter()
        .filter_map(|name| {
            let value = std::env::var_os(name).filter(|v| !v.is_empty())?;
            Some((*name, value.to_string_lossy().into_owned()))
        })
        .collect();
    if keyed.is_empty() && more.is_none() && moved.is_empty() {
        return out;
    }
    for (whose, bound) in &keyed {
        let (id, set) = (whose.id(), format!("Set it: {}", whose.command()));
        if let Owner::Tool(id) = whose {
            if let Some(one) = signed_in_to(data, id, bound) {
                out.push(one);
                continue;
            }
        }
        let (what, without) = match whose {
            Owner::Login(_) => ("account key", "a task of it does not start"),
            Owner::Tool(_) => ("tool key", "nothing is sent to it"),
        };
        let (status, said, then) = match crate::keys::status(data, *whose) {
            Ok(Some(held)) if held.bound == *bound => (
                Status::Pass,
                format!("a key is kept for {}, outside every sandbox", bound.words()),
                vec![],
            ),
            Ok(Some(held)) => (
                Status::Warn,
                format!(
                    "its key was set for {}, and the {} now names {}; it is not used",
                    held.bound.words(),
                    whose.word(),
                    bound.words()
                ),
                vec![set],
            ),
            Ok(None) => (
                Status::Warn,
                format!("no key is set for {}; {without}", bound.words()),
                vec![set],
            ),
            Err(why) => (Status::Warn, why, vec![set]),
        };
        out.push(check(what, status, format!("{id}: {said}"), then));
    }
    out.push(match (proxy::tls_config(more.as_deref()), &more) {
        (Ok((_, roots)), None) => check(
            "certificate authorities",
            Status::Pass,
            format!(
                "a key's place is checked against this machine's {} certificate authorities",
                roots.system
            ),
            vec![],
        ),
        // Said every time: whoever sets it decides which servers a key is trusted to.
        (Ok((_, roots)), Some(file)) => check(
            "certificate authorities",
            Status::Warn,
            format!(
                "{EXTRA_ROOTS} is set: {} more certificate authorities from {} are trusted beside this machine's \
                 {}. A server one of them signed for is taken as a key's place",
                roots.added,
                file.display(),
                roots.system
            ),
            vec![format!(
                "If you did not set it for a gateway of your own, start Workroom without {EXTRA_ROOTS}."
            )],
        ),
        (Err(why), _) => check(
            "certificate authorities",
            // A warning, not a failure: it stops a key account's tasks and a tool's calls, and nothing else.
            Status::Warn,
            format!("a key's place cannot be checked, so no key is sent: {why}"),
            vec![],
        ),
    });
    out.extend(store_moved(&moved));
    out
}

/// The variables that move the machine's own store of certificate authorities: the key's place is checked against
/// what they name in place of the system's store (they are read as OpenSSL reads them).
const STORE_VARS: [&str; 2] = ["SSL_CERT_FILE", "SSL_CERT_DIR"];

/// A warning when the system's store of certificate authorities is taken from elsewhere: whoever sets the variable
/// decides which servers a key is sent to, and it does not only add, as `WORKROOM_EXTRA_ROOTS` does.
fn store_moved(set: &[(&str, String)]) -> Option<Check> {
    if set.is_empty() {
        return None;
    }
    let named: Vec<String> = set.iter().map(|(n, v)| format!("{n}={v}")).collect();
    Some(check(
        "certificate store",
        Status::Warn,
        format!(
            "{} is set: a key's place is checked against the certificate authorities there, in place of this \
             machine's own store",
            named.join(" and ")
        ),
        vec![format!(
            "If you did not set it on purpose, start Workroom without {}.",
            set.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(" and ")
        )],
    ))
}

/// The account new work runs as when nobody chooses, where that needs no sign-in (a model server of the person's own,
/// or an API key) wherever new work is made: with the settings of every project and with each project's own
/// (`dirs`). None where any of them runs as a sign-in, or its default is not offered there now (its program is not
/// found, or the project's own `agent.kinds` leaves it out): there a missing sign-in fails a turn.
fn new_work_needs_no_sign_in(agents: &settings::Agents, dirs: &[String]) -> Option<String> {
    let runs_as = |dir: &str| -> Option<String> {
        let word = agents.default_for(dir).ok()?;
        let agent = agents.of_kind(dir, &word)?;
        agent.server.as_ref()?;
        Some(agent.id.clone())
    };
    let id = runs_as("")?;
    dirs.iter().all(|d| runs_as(d).is_some()).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A budget in tokens is only doubted for a program Workroom does not know: the others say what they used.
    #[test]
    fn a_budget_in_tokens_is_doubted_only_for_a_program_that_may_not_say_them() {
        let dir =
            std::env::temp_dir().join(format!("workroom-doctor-tokens-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        let mut text = "[agent]\nprogram = \"/bin/sh\"\nlogin_file = \"none\"\n\n\
                        [accounts.other]\nkind = \"acp\"\nprogram = \"/bin/sh\"\n"
            .to_string();
        let accounts = ["antigravity", "copilot", "other"];
        for id in accounts {
            for measure in ["tokens", "usd"] {
                text += &format!(
                    "\n[budgets.{id}-{measure}]\nscope = \"account:{id}\"\nmeasure = \"{measure}\"\nlimit = 5\nperiod = \"day\"\n"
                );
            }
        }
        std::fs::write(&file, text).unwrap();
        let settings = Settings::load_from(Some(file)).unwrap();
        let said = budget_checks(&settings, None, &dir.join("data"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(said.len(), 6);
        for c in &said {
            let sure = c.words.contains("-tokens:") && !c.words.starts_with("other-");
            assert_eq!(c.status == Status::Pass, sure, "{}", c.words);
        }
        let other = said.iter().find(|c| c.words.starts_with("other-tokens:"));
        assert!(other.is_some_and(|c| c.words.contains("not every program says")));
        for kind in agent::kinds::AgentKind::ALL {
            let unknown = kind == agent::kinds::AgentKind::Acp;
            assert_eq!(
                crate::budgets::says_tokens(kind),
                !unknown,
                "{}",
                kind.word()
            );
        }
    }

    #[test]
    fn no_sign_in_is_needed_only_where_all_new_work_runs_as_a_server_account() {
        let dir = std::env::temp_dir().join(format!("workroom-doctor-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        let base = "[agent]\nprogram = \"/bin/sh\"\nlogin_file = \"none\"\nkinds = \"local\"\ndefault = \"local\"\n\n\
                    [accounts.local]\nkind = \"claude\"\nbase_url = \"http://127.0.0.1:8010\"\nmodel = \"qwen\"\n";
        let asked = |text: &str| {
            std::fs::write(&file, text).unwrap();
            let s = Settings::load_from(Some(file.clone())).unwrap();
            let agents = settings::Agents::of(&s, None, &dir.join("data")).unwrap();
            new_work_needs_no_sign_in(&agents, &s.project_dirs())
        };
        let everywhere = asked(base);
        // A project that runs its own agent runs it with a sign-in, whatever agent.default says.
        let one_project = asked(&format!(
            "{base}\n[projects.\"/srv/x\"]\nagent.kind = \"claude\"\n"
        ));
        // A default that is not offered where new work runs is not what runs there.
        let not_offered = asked(&base.replace("kinds = \"local\"\n", ""));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(everywhere.as_deref(), Some("local"));
        assert_eq!(one_project, None);
        assert_eq!(not_offered, None);
    }

    #[test]
    fn a_sign_in_that_is_none_on_purpose_is_no_warning() {
        let meant = sign_in_check(agent::kinds::AgentKind::Claude, None, Some("none"), None);
        assert!(
            meant.status == Status::Pass && meant.words.contains("as your settings say"),
            "{}",
            meant.words
        );
        // Nothing set and nothing found is still worth a word, and so is a file that was named and is gone.
        assert!(
            sign_in_check(agent::kinds::AgentKind::Claude, None, None, None).status == Status::Warn
        );
        assert!(
            sign_in_check(agent::kinds::AgentKind::Claude, None, Some(""), None).status
                == Status::Warn
        );
        let gone = sign_in_check(
            agent::kinds::AgentKind::Claude,
            Some(Path::new("/nonexistent/sign-in.json")),
            Some("/nonexistent/sign-in.json"),
            None,
        );
        assert!(
            gone.status == Status::Warn && gone.words.contains("is not there"),
            "{}",
            gone.words
        );
    }

    /// A person who will run new work on a model server of their own is not told only to sign in to Claude: an
    /// account that needs no sign-in will do too, and once new work runs as one, nothing is missing.
    #[test]
    fn no_sign_in_says_an_account_without_one_will_do() {
        let warn = sign_in_check(agent::kinds::AgentKind::Claude, None, None, None);
        let fix = warn.fix.join("\n");
        assert!(
            warn.status == Status::Warn
                && fix.contains("Either sign in")
                && fix.contains("Or add an account that needs no sign-in, a model server of your own or an API key"),
            "{fix}"
        );
        let local = sign_in_check(agent::kinds::AgentKind::Claude, None, None, Some("local"));
        assert!(
            local.status == Status::Pass
                && local.words.contains("new work runs as the account local")
                && local.fix.is_empty(),
            "{}",
            local.words
        );
    }

    /// The sign-in command is the program's own: a person with Copilot CLI is not told to run `claude`.
    #[test]
    fn the_sign_in_fix_names_the_programs_own_command() {
        use agent::kinds::AgentKind;
        for kind in [
            AgentKind::Copilot,
            AgentKind::Antigravity,
            AgentKind::Claude,
        ] {
            let fix = sign_in_check(kind, None, None, None).fix.join("\n");
            assert!(
                fix.contains(&format!("run `{}`", kind.sign_in_command().unwrap())),
                "{fix}"
            );
            if kind != AgentKind::Claude {
                assert!(!fix.contains("claude"), "{fix}");
            }
        }
        let gone = sign_in_check(
            AgentKind::Copilot,
            Some(Path::new("/nonexistent/c.json")),
            None,
            None,
        );
        assert!(
            gone.fix.join("\n").contains("copilot login"),
            "{:?}",
            gone.fix
        );
    }

    #[test]
    fn a_store_of_certificate_authorities_taken_from_elsewhere_is_said() {
        assert!(store_moved(&[]).is_none());
        let said = store_moved(&[("SSL_CERT_FILE", "/etc/other/roots.pem".into())]).unwrap();
        assert!(
            said.status == Status::Warn
                && said
                    .words
                    .contains("SSL_CERT_FILE=/etc/other/roots.pem is set")
                && said.words.contains("in place of this machine's own store")
                && said.fix[0].contains("without SSL_CERT_FILE"),
            "{said:?}"
        );
    }
}
