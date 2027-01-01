//! An agent's way out of its sandbox: the proxy on the session's socket, or with no sandbox Workroom's tools alone.
//!
//! Area: Turns.

use super::before::Key;
use super::making::{fail, Making};
use super::shown::Shown;
use super::*;

impl Engine {
    pub(super) fn way_out(
        &self,
        making: &Making,
        open: Option<&no_sandbox::Open>,
        shown: &Shown,
        fence: &Session,
        (keyed, password): Key,
    ) -> R<Option<Proxy>> {
        let (sid, agent, messages) = (making.sid, &making.agent, making.messages);
        Ok(if making.is_open {
            match fence.sock_dir().map(|dir| dir.join("relay.sock")) {
                Some(sock) => {
                    if let Some(open) = open {
                        self.open_programs(open, &shown.this_program, &sock)
                            .map_err(|e| no(500, e))?;
                    }
                    // Workroom's tools and nothing else: no place is reached through it.
                    let local = Some(self.workroom_local(sid));
                    let started = Proxy::start_checked(&sock, vec![], vec![], None, None, local);
                    Some(
                        started.map_err(|e| {
                            fail("Workroom's tools could not be given", e.to_string())
                        })?,
                    )
                }
                None => None,
            }
        } else if making.net() {
            let sock = fence
                .sock_dir()
                .ok_or_else(|| no(500, "the sandbox has no socket folder"))?
                .join("relay.sock");
            // The place with a key is reached by the proxy's own TLS, with the key's header set there. The proxy's own
            // path is answered by Workroom's message tools, as this session's agent.
            let server = match keyed {
                Some(_) => None,
                None => agent.server.as_ref().and_then(|s| {
                    let (host, port) = s.joined()?;
                    let model = Some(s.model.clone()).filter(|m| !m.is_empty());
                    Some(proxy::Server {
                        host,
                        port,
                        model,
                        password,
                    })
                }),
            };
            let local = messages.then(|| self.workroom_local(sid));
            // Only the agent program itself gets a tunnel, and commands and tool programs to what is open to them.
            let (listed, open_places) = (agent.tunnel_places(), agent.open_places());
            let started = Proxy::start_checked(&sock, listed, open_places, server, keyed, local);
            Some(started.map_err(|e| fail("the network proxy could not start", e.to_string()))?)
        } else {
            None
        })
    }
}
