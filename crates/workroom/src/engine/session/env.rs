//! The environment an agent program starts with in its sandbox. A later step's variable takes the place of an earlier one's.
//!
//! Area: Turns.

use super::making::Making;
use super::programs::Pi;
use super::shown::Shown;
use super::*;
use crate::engine::how_runs::open_path;
use crate::engine::no_sandbox::server_at;

/// The file Claude Code keeps its sign-in in, in the folder named to it.
const CLAUDE_SIGN_IN: &str = ".credentials.json";

impl Engine {
    /// The program's own folder and its own variables.
    pub(super) fn env_of_program(&self, making: &Making, start: &mut Start) -> R<()> {
        let (agent, login) = (&making.agent, &making.login);
        let (claude, is_open) = (making.claude, making.is_open);
        let env = &mut start.env;
        // The agent's own folder: Claude Code's settings folder, or another program's home folder. It is kept with
        // the session, so a conversation can be resumed in the next turn.
        let own = if claude { "CLAUDE_CONFIG_DIR" } else { "HOME" };
        env.insert(own.to_string(), login.to_string_lossy().into_owned());
        for (name, value) in agent.kind.env() {
            env.insert(name.to_string(), value.to_string());
        }
        // The person's day and time. Only an agent is told: a sandbox for a check or the setup counts in UTC, so that
        // its result is the same on every computer.
        if let Some(zone) = &making.zone {
            env.insert("TZ".into(), zone.clone());
        }
        // Claude Code keeps its sign-in in this folder, apart from its settings: the person's own, with the lock their
        // other sessions take to renew it.
        let own_sign_in = agent.login_file.as_ref().filter(|_| claude && is_open);
        if own_sign_in.is_some_and(|f| !f.ends_with(CLAUDE_SIGN_IN)) {
            return Err(no(
                409,
                format!("with no sandbox Claude Code finds its sign-in only in a file named {CLAUDE_SIGN_IN}, and this account's has another name: give the account the folder it was signed in to"),
            ));
        }
        if let Some(folder) = own_sign_in.and_then(|f| f.parent()) {
            env.insert(
                "CLAUDE_SECURESTORAGE_CONFIG_DIR".into(),
                folder.to_string_lossy().into_owned(),
            );
        }
        if !claude {
            // This program's home folder is its own (above), not the sandbox's, where a read-only bind of a tool's
            // packages is put (`/tmp/home/.cargo/registry`): such a tool is told the place with its own variable.
            for (name, value) in crate::sandbox_tools::tool_homes(&agent.extra_ro) {
                env.insert(name.to_string(), value);
            }
        }
        // Where the project's downloaded Python packages are, for pip and uv (`packages.rs`); not to ask the
        // package index where this agent's network does not reach it.
        if let Some(dir) = self.packages_shown(agent) {
            for (name, value) in packages::env_for(&dir, !packages::reaches_index(agent)) {
                env.insert(name.to_string(), value);
            }
        }
        if agent.hermes.is_some() {
            // Its own folder in the session's, its managed settings where the sandbox shows them, and the folder a
            // sandbox launcher names for its install's state: Hermes then runs on the Python it was given and
            // repairs, updates and builds nothing.
            env.insert(
                "HERMES_HOME".into(),
                login.join(".hermes").to_string_lossy().into_owned(),
            );
            env.insert(
                "HERMES_MANAGED_DIR".into(),
                agent::hermes::FENCED_MANAGED_DIR.into(),
            );
            env.insert(
                "HERMES_INSTALL_STATE_DIR".into(),
                making.hermes_state().to_string_lossy().into_owned(),
            );
        }
        // Not CLAUDE_CODE_SUBPROCESS_ENV_SCRUB: with it the program (2.1.339) puts empty .env, package.json and lock
        // files into every work folder and commands cannot change them. There is no
        // credential in this environment to remove.
        Ok(())
    }
}

/// The browsers, and where programs are found.
pub(super) fn env_of_path(making: &Making, shown: &Shown, start: &mut Start) {
    let (agent, is_open) = (&making.agent, making.is_open);
    let (shown_browsers, run_check_cmd) = (&shown.shown_browsers, shown.run_check_cmd);
    let env = &mut start.env;
    if let Some(b) = &shown_browsers.browsers {
        env.insert("PLAYWRIGHT_BROWSERS_PATH".into(), b.clone());
    }
    let path = shown_browsers.path(agent.fenced_path());
    let path = if is_open {
        let own = match run_check_cmd {
            true => format!("{}:", crate::run_check_cli::FENCED_BIN_DIR),
            false => String::new(),
        };
        Some(format!("{own}{}", open_path(path)))
    } else if run_check_cmd {
        Some(format!(
            "{}:{}",
            crate::run_check_cli::FENCED_BIN_DIR,
            path.unwrap_or_else(|| agent::entry::FENCED_PATH.to_string())
        ))
    } else {
        path
    };
    if let Some(path) = path {
        env.insert("PATH".into(), path);
    }
}

/// The proxy, and the account's own model server.
pub(super) fn env_of_server(making: &Making, pi: &Pi, start: &mut Start) -> R<()> {
    let (agent, is_open) = (&making.agent, making.is_open);
    let env = &mut start.env;
    if making.tunnels() && !is_open {
        for name in ["HTTPS_PROXY", "https_proxy"] {
            env.insert(
                name.to_string(),
                fence::bwrap::SANDBOX_PROXY_URL.to_string(),
            );
        }
    }
    // A local-model account: the program is pointed at the person's own server, with a placeholder for a token.
    // These variables are set for such an account only. An account with a sign-in is never given a base
    // address, a token or a key: Claude Code would prefer them to its sign-in.
    if let Some(server) = agent.server.as_ref().filter(|_| making.claude) {
        for (name, value) in server.env(&server_at(server, is_open)) {
            env.insert(name.to_string(), value);
        }
    }
    if let (Some(install), Some(base_url), Some(server)) = (&agent.pi, &pi.base_url, &agent.server)
    {
        for (name, value) in install.env(pi.tools) {
            env.insert(name.to_string(), value);
        }
        for (name, value) in agent::pi::server_env(server, base_url, making.pi_told.as_ref()) {
            env.insert(name.to_string(), value);
        }
    }
    // Model only: Workroom's own chat agent is told the server, the model and its size. It speaks plain HTTP,
    // so it reaches only a server behind the bridge: one of plain HTTP, or one with a key or a password the
    // proxy adds.
    if agent.kind == AgentKind::Model {
        match &agent.server {
            Some(server) if server.bridged() => {
                for (name, value) in chat_agent::env_for(server, &server_at(server, is_open)) {
                    env.insert(name.to_string(), value);
                }
            }
            Some(server) => {
                return Err(no(
                    409,
                    format!(
                        "Model only reaches a model server through Workroom's own bridge: one at an http:// \
                         address, or one with a key or a password. {} is an https:// address with neither",
                        server.base_url()
                    ),
                ))
            }
            None => {
                return Err(no(
                    409,
                    "Model only runs only as an account with a model server of your own",
                ))
            }
        }
    }
    // Hermes is told its server in its managed settings, and Pi in its model list; for one behind the bridge it
    // speaks to the bridge itself, never through a proxy, which refuses a request that names a place.
    if let Some(server) = agent
        .server
        .as_ref()
        .filter(|s| (agent.hermes.is_some() || agent.pi.is_some()) && s.bridged())
    {
        for (name, value) in server.env(&server_at(server, is_open)) {
            if name.contains("PROXY") || name.contains("proxy") {
                env.insert(name.to_string(), value);
            }
        }
    }
    // The message tools are reached on the bridge's second port itself, never through a proxy: a program that
    // would send `http://` there through one is told not to, for that one address.
    if making.messages && !is_open {
        for name in ["NO_PROXY", "no_proxy"] {
            let have = env.get(name).cloned().unwrap_or_default();
            env.insert(name.to_string(), no_proxy_with_messages(&have));
        }
    }
    Ok(())
}
