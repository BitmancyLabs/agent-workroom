//! Before an agent's sandbox is made: what is refused, the account's key or password for the proxy, and the session's
//! folder.
//!
//! Area: Turns.

use super::making::{fail, Making};
use super::*;
use crate::engine::how_runs::NoSandbox;
use crate::keys;

/// The key of the account and the place it is for, or the password of its own server, as the proxy adds them.
pub(super) type Key = (Option<proxy::Keyed>, Option<proxy::Password>);

impl Engine {
    /// What is refused before anything is made, and what the page says while the sandbox is made.
    pub(super) fn refuse_before(&self, making: &Making) -> R<()> {
        let (task_id, agent, is_open) = (making.task_id, &making.agent, making.is_open);
        if let Some(why) = agent.program_problem() {
            return Err(no(409, why));
        }
        // Making the sandbox copies the work copy in, which takes seconds for a large one (its build output too): the
        // page says so while it lasts, under the message the person just sent, instead of seeming to do nothing.
        self.emit_passing(
            task_id,
            "preparing",
            json!({"text": if is_open { "Getting the work copy ready" } else { "Getting the sandbox ready: copying the work copy in" }}),
        );
        // A model server's address that is this page: the page answers the agent's own requests, so it is never one.
        if let Some(server) = &agent.server {
            if self.is_this_page(&server.host, server.port) {
                return Err(no(
                    409,
                    format!(
                        "the account's base_url names Workroom's own page ({}:{}): an agent must not reach the page that \
                         answers its requests. Point base_url at the model server's own port.",
                        server.host, server.port
                    ),
                ));
            }
        }
        // A place on the network list that is this page: the same, for the list the person wrote. (The proxy itself
        // joins no other listed name to this machine: `proxy::is_inner`.)
        // With no sandbox no list holds the agent, which reaches the page as any program of the person's does.
        for (setting, places) in [
            ("agent.egress", &agent.egress),
            ("agent.commands_egress", &agent.commands_egress),
        ]
        .into_iter()
        .filter(|_| !is_open)
        {
            if let Some((host, port)) = places
                .iter()
                .find(|(host, port)| self.is_this_page(host, *port))
            {
                return Err(no(
                    409,
                    format!(
                        "the network list names Workroom's own page ({host}:{port}): an agent must not reach the \
                         page that answers its requests. Take it out of {setting}."
                    ),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn key_for_proxy(&self, agent: &AgentEntry) -> R<Key> {
        // A key account, or one whose own server asks for a password: the key is there and is for the place the account
        // names now, and TLS can be checked, before anything is made. The key itself is not kept here: the proxy asks
        // for it at each connection.
        Ok(match agent.server.as_ref().and_then(keys::Bound::of) {
            Some(bound) => {
                keys::for_place(&self.home, keys::Owner::Login(&agent.id), &bound)
                    .map_err(|why| no(409, why))?;
                let plain = agent
                    .server
                    .as_ref()
                    .is_some_and(|s| s.scheme == agent::server::Scheme::Http);
                let tls = match plain {
                    true => None,
                    false => {
                        let more = keys::extra_roots();
                        let (tls, _) = proxy::tls_config(more.as_deref()).map_err(|why| {
                            no(
                                409,
                                format!(
                                    "no TLS connection can be checked, so the key is not sent: {why}"
                                ),
                            )
                        })?;
                        Some(tls)
                    }
                };
                let (home, id, place) = (self.home.clone(), agent.id.clone(), bound.clone());
                let header = agent.server.as_ref().and_then(|s| s.key.clone());
                let value: proxy::KeyValue = Arc::new(move || {
                    let key = keys::for_place(&home, keys::Owner::Login(&id), &place)?;
                    Ok(match &header {
                        Some(header) => header.value(&key),
                        // A password (`agent::server::PASSWORD_HEADER`).
                        None => format!("Bearer {key}"),
                    })
                });
                if bound.own_server {
                    let unencrypted = agent
                        .server
                        .as_ref()
                        .is_some_and(agent::server::ModelServer::password_in_plain);
                    let password = proxy::Password {
                        value,
                        tls,
                        unencrypted,
                    };
                    (None, Some(password))
                } else {
                    let keyed = proxy::Keyed {
                        host: bound.host.clone(),
                        port: bound.port,
                        header: bound.header.clone(),
                        value,
                        tls,
                    };
                    (Some(keyed), None)
                }
            }
            None => (None, None),
        })
    }

    /// The session's folder, new or emptied, and the agent program's own. Old work that is still in it is set aside.
    pub(super) fn fresh_folder(&self, making: &Making) -> R<()> {
        let (sid, task_id) = (making.sid, making.task_id);
        let (dir, login) = (&making.dir, &making.login);
        let pending = self.row("sessions", sid)?["work_pending"]
            .as_str()
            .unwrap_or("")
            .to_string();
        if dir.exists() && !pending.is_empty() {
            // The last attempt to bring this session's work out failed, so the folder holds the only copy of it.
            // It is set aside, whole, and the session gets a new folder.
            let aside = crate::fsutil::free_name(
                &self.home.join("sessions"),
                &format!("s{sid}-kept-{}", now()),
            );
            std::fs::rename(dir, &aside).map_err(|e| {
                fail(
                    "the session folder with work still in it cannot be set aside",
                    e.to_string(),
                )
            })?;
            // With the other projects' copies beside it, where the task has them: then the folder of them all.
            let shown = match aside.join("more").is_dir() {
                true => aside,
                false => aside.join("work"),
            };
            let shown = shown.to_string_lossy().into_owned();
            self.emit(task_id, sid, "note", json!({"text": format!("Work that could not be brought out of the sandbox earlier ({pending}) is kept in {shown}. The new sandbox starts from the task's worktree."), "error": true}));
            self.note(task_id, "workroom", "work.problem", json!({"session": sid, "what": "kept aside", "folder": shown, "why": clip(&pending, 600)}));
        } else if dir.exists() {
            let top = fence::sys::open_dir_readable(dir)
                .map_err(|e| fail("the session folder cannot be opened", e.to_string()))?;
            fence::remove::empty_dir(&top)
                .map_err(|e| fail("the old session folder cannot be emptied", e.to_string()))?;
        }
        if !pending.is_empty() {
            // Before there is a new folder: with this unsaved, the next start would take that one for the old work. No
            // turn starts then, and the next start finds no folder and comes here again.
            let sql = "UPDATE sessions SET work_pending = '' WHERE id = ?1";
            self.db(|c| db::exec(c, sql, params![sid]))
                .map_err(|e| {
                    let what = "no turn was started, because it could not be saved that earlier work is set aside";
                    fail(what, e.text)
                })?;
        }
        crate::fsutil::private_dir(dir).map_err(|e| no(500, e))?;
        crate::fsutil::private_dir(login).map_err(|e| no(500, e))?;
        Ok(())
    }

    /// Workroom's folder for a session with no sandbox; none for one in a sandbox.
    pub(super) fn open_or_forget(&self, making: &Making) -> R<Option<no_sandbox::Open>> {
        let (sid, task_id, began) = (making.sid, making.task_id, making.began);
        Ok(match making.is_open {
            true => Some(
                self.open_session(sid, NoSandbox { task_id, began }, &making.agent)
                    .map_err(|e| no(500, e))?,
            ),
            // What an agent with no sandbox could change is not gone on with in one.
            false => {
                self.forget_open(sid);
                None
            }
        })
    }
}
