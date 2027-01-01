//! The sandbox of a search through an account (`searcher/`): that of a turn of the same account that only reads, made by
//! the same steps, and with less in it. It has the program, its wall, its sign-in and its way out. It has no work, no
//! tool, folder or server of the person's or the project's, and none of Workroom's tools.
//!
//! All of it is in one folder of its own, its name for the sign-in too, so that what a stop of Workroom leaves goes with
//! that folder (`opening.rs`).
//!
//! Area: Turns.

use super::making::{fail, Making};
use super::*;
use crate::engine::searcher::{MakesRoom, Room};

impl MakesRoom for Engine {
    fn room_for_search(&self, agent: &AgentEntry, dir: &Path) -> R<Room> {
        let mut agent = agent.clone();
        agent.extra_ro.clear();
        agent.mcp.clear();
        let tools = std::mem::take(&mut agent.tools);
        // A program that runs on one of them (a script of Node's) needs them.
        if agent.program_problem().is_some() {
            agent.tools = tools;
        }
        let making = Making {
            sid: 0,
            task_id: 0,
            task: &Value::Null,
            access: Access::Reads,
            // It counts in UTC: the program that searches is not told where the person lives.
            zone: None,
            began: Began::ByItself,
            shares: Vec::new(),
            messages: false,
            with_messages: false,
            with_ask: false,
            parts: Vec::new(),
            browsers: false,
            // Also where the project's agents run with none.
            runs: Runs::Sandboxed,
            is_open: false,
            claude: agent.protocol() == Protocol::ClaudeStream,
            pi_thinks: None,
            pi_told: None,
            built_for: String::new(),
            dir: dir.join("box"),
            login: dir.join("login"),
            sign_in: dir.join("sign-in"),
            agent,
        };
        for folder in [&making.dir, &making.login] {
            crate::fsutil::private_dir(folder).map_err(|e| no(500, e))?;
        }
        if let Some(name) = making.agent.login_link() {
            std::os::unix::fs::symlink(entry::FENCED_LOGIN_FILE, making.login.join(name))
                .map_err(|e| fail("the sign-in could not be shown", e.to_string()))?;
        }
        let mut start = self.start_to_fill(&making)?;
        let shown = self.show(&making, None, &mut start)?;
        let pi = self.pi_settings(&making, &mut start)?;
        self.env_of_program(&making, &mut start)?;
        env::env_of_path(&making, &shown, &mut start);
        env::env_of_server(&making, &pi, &mut start)?;
        let (fence, _) = self.make_empty(false, start)?;
        let way_out = self.way_out(&making, None, &shown, &fence, (None, None))?;
        Ok(Room {
            fence,
            program: making.agent.fenced_program(),
            sign_in: shown.sign_in,
            way_out,
        })
    }

    fn clear_room(&self, room: Option<Room>, dir: &Path) {
        if let Some(room) = room {
            drop(room.way_out);
            // The sign-in's own name here goes first, whatever else can't.
            let out = room.sign_in.map_or(Ok(()), |shown| shown.take_out());
            let gone = room.fence.discard().map_err(|e| e.to_string());
            for why in [out, gone].into_iter().filter_map(Result::err) {
                eprintln!("workroom: after a search: {why}");
            }
        }
        check::remove_tree(dir);
    }
}
