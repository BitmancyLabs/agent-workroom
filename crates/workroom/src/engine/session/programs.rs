//! The settings an agent program finds in its sandbox, each written in a folder of Workroom's that the sandbox cannot
//! write: Claude Code's list of tools, Hermes Agent's settings, and Pi's tools.
//!
//! Area: Turns.

use super::making::{fail, Making};
use super::*;
use crate::engine::no_sandbox::server_at;

/// What Pi is told in its environment.
pub(super) struct Pi {
    /// It has tools through Workroom's extension.
    pub tools: bool,
    pub base_url: Option<String>,
}

/// The agent's tools as programs, for one with no sandbox: Workroom's own and the services among them, and the
/// programs, each where it is on this machine. `start` has the places they are named by already.
fn programs_here(agent: &AgentEntry, messages: bool, start: &Start) -> Vec<Value> {
    let places = fence::none::Places::new(&start.ro_binds);
    agent::mcp::placed(
        agent::mcp::acp_servers(&agent.mcp, false, messages),
        |word| places.here(word),
    )
}

impl Engine {
    pub(super) fn show_task_tools(&self, making: &Making, start: &mut Start) -> R<()> {
        let (sid, agent) = (making.sid, &making.agent);
        let (messages, is_open) = (making.messages, making.is_open);
        // The task's tools (MCP servers): a program's file where the fence does not show it already, and for
        // Claude Code the list of exactly these servers, in a folder of Workroom's that the sandbox cannot write.
        start.ro_binds.extend(agent.mcp_binds());
        if making.claude && (!agent.mcp.is_empty() || messages) {
            let shown = self.home.join("mcp").join(format!("s{sid}"));
            let list = if is_open {
                agent::mcp::claude_programs(&programs_here(agent, messages, start))
            } else {
                agent::mcp::claude_config(&agent.mcp, messages)
            }
            .to_string();
            crate::fsutil::private_dir(&shown)
                .and_then(|()| {
                    std::fs::write(shown.join("servers.json"), list)
                        .map_err(|e| format!("cannot write {}: {e}", shown.display()))
                })
                .map_err(|e| fail("the list of the agent's tools could not be written", e))?;
            start.ro_binds.push((
                shown.to_string_lossy().into_owned(),
                entry::FENCED_MCP_DIR.to_string(),
            ));
        }
        Ok(())
    }

    pub(super) fn hermes_settings(&self, making: &Making, start: &mut Start) -> R<()> {
        let (sid, agent, is_open) = (making.sid, &making.agent, making.is_open);
        // Hermes Agent: its managed settings, which win over any it writes for itself, from a folder of Workroom's that
        // the sandbox cannot write (`agent::hermes`), and a folder of its own for the state of its install.
        let hermes_state = making.hermes_state();
        if agent.hermes.is_some() {
            let managed = self.home.join("hermes").join(format!("s{sid}"));
            let text = match &agent.server {
                Some(server) => agent::hermes::managed_config(server, &server_at(server, is_open)),
                None => {
                    return Err(no(
                        409,
                        "Hermes Agent runs only as an account with a model server of your own",
                    ))
                }
            };
            crate::fsutil::private_dir(&managed)
                .and_then(|()| {
                    std::fs::write(managed.join("config.yaml"), text)
                        .map_err(|e| format!("cannot write {}: {e}", managed.display()))
                })
                .map_err(|e| fail("Hermes Agent's settings could not be written", e))?;
            start.ro_binds.push((
                managed.to_string_lossy().into_owned(),
                agent::hermes::FENCED_MANAGED_DIR.to_string(),
            ));
            // In the folder the agent writes: made without following a link it may have left in its place.
            login_folder(&making.login, ".hermes-install-state", true)
                .map_err(|e| no(500, format!("cannot make {}: {e}", hermes_state.display())))?;
        }
        Ok(())
    }

    pub(super) fn pi_settings(&self, making: &Making, start: &mut Start) -> R<Pi> {
        let (sid, agent) = (making.sid, &making.agent);
        let (messages, is_open) = (making.messages, making.is_open);
        // Pi: the task's tools, through an extension of Workroom's own, since its adapter passes none on. From a folder
        // of Workroom's that the sandbox cannot write.
        let pi_tools = match &agent.pi {
            Some(install) => {
                let shown = self.home.join("pi").join(format!("s{sid}"));
                let (servers, at) = if is_open {
                    let at = shown.to_string_lossy().into_owned();
                    (programs_here(agent, messages, start), at)
                } else {
                    let at = agent::pi::FENCED_TOOLS_DIR.to_string();
                    (agent::mcp::acp_servers(&agent.mcp, false, messages), at)
                };
                if !servers.is_empty() {
                    crate::fsutil::private_dir(&shown)
                        .and_then(|()| {
                            install.tools_files(&servers, &at).iter().try_for_each(
                                |(name, text, program)| {
                                    let file = shown.join(name);
                                    use std::os::unix::fs::PermissionsExt;
                                    let mode = if *program { 0o700 } else { 0o600 };
                                    std::fs::write(&file, text)
                                        .and_then(|()| {
                                            std::fs::set_permissions(
                                                &file,
                                                std::fs::Permissions::from_mode(mode),
                                            )
                                        })
                                        .map_err(|e| {
                                            format!("cannot write {}: {e}", file.display())
                                        })
                                },
                            )
                        })
                        .map_err(|e| fail("the agent's tools could not be written", e))?;
                    start.ro_binds.push((
                        shown.to_string_lossy().into_owned(),
                        agent::pi::FENCED_TOOLS_DIR.to_string(),
                    ));
                }
                !servers.is_empty()
            }
            None => false,
        };
        // Pi: told the account's server as the sandbox reaches it. Its model list and settings say the same, written
        // in its own folder before each turn ([`Engine::write_pi_files`]).
        let pi_base_url = match (&agent.pi, &agent.server) {
            (None, _) => None,
            (Some(_), Some(server)) => Some(server_at(server, is_open)),
            (Some(_), None) => {
                return Err(no(
                    409,
                    "Pi runs only as an account with a model server of your own",
                ))
            }
        };
        Ok(Pi {
            tools: pi_tools,
            base_url: pi_base_url,
        })
    }
}
