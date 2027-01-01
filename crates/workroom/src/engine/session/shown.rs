//! What an agent's sandbox is shown beside its work copy: the sign-in, the wall, Workroom's own program, the tools, the
//! browsers and the repositories. Of two binds at one place the later wins, so the order here is part of what the
//! sandbox is.
//!
//! Area: Turns.

use super::making::Making;
use super::*;

/// What was shown, as the later steps go by it.
pub(super) struct Shown {
    pub this_program: String,
    pub sign_in: Option<entry::SignInShown>,
    pub not_taken_out: Option<String>,
    pub tools: Vec<(String, String)>,
    pub run_check_cmd: bool,
    pub shown_browsers: check_fix::BrowserParts,
}

impl Engine {
    /// The start that the next steps fill: the session's folders, and what the sandbox has of a way out.
    pub(super) fn start_to_fill(&self, making: &Making) -> R<Start> {
        let (agent, is_open) = (&making.agent, making.is_open);
        let (net, messages) = (making.net(), making.messages);
        let mut start = self.start_for(&agent.id, &making.dir, is_open);
        start.login_dir = Some(making.login.clone());
        // Its home folder stays in memory (`home_on_disk` is off): an agent has a sign-in.
        start.scratch = self.scratch_root().map_err(|e| no(500, e))?;
        if making.claude {
            // Claude Code keeps the socket of its background program here, and what goes with it. Its own sandbox hides
            // the folder from the commands it runs, so it may hold a key: it is not put on the disk.
            start
                .memory_dirs
                .push(format!("/tmp/cc-daemon-{}", fence::sys::uid()));
        }
        start.work_read_only = making.access.read_only();
        // With no sandbox the program connects by itself: only Workroom's own tools are reached through the socket.
        start.relay = if is_open { messages } else { net };
        start.socat_bridge = net && !is_open;
        // With a way out, hold the Node debugger's port inside the fence before the agent begins, so that a command
        // cannot open the inspector (`SIGUSR1` on a Node runtime) and drive the agent out with its sign-in. The holder is
        // the `workroom` binary shown at `wall::FENCED_WORKROOM`, bound just below for every agent with egress. Without a
        // way out the door leads nowhere, so it is not held. Harmless for an agent that is not Node and for Claude Code,
        // which ends at the signal rather than opening the port.
        start.hold_inspector = (net && !is_open).then(|| wall::FENCED_WORKROOM.to_string());
        start.say_bridge = making.agent_alone();
        // The bridge's second port only for the message tools, which are reached on it: without them a program of
        // the agent's own may listen on 127.0.0.1:8081.
        start.workroom_port = messages && !is_open;
        Ok(start)
    }

    /// Show the agent program and what goes with it, in this order.
    pub(super) fn show(
        &self,
        making: &Making,
        open: Option<&no_sandbox::Open>,
        start: &mut Start,
    ) -> R<Shown> {
        let (task_id, agent) = (making.task_id, &making.agent);
        let (claude, is_open) = (making.claude, making.is_open);
        // Where the sandbox is shown Workroom itself, it is this start's own copy (`programs.rs`): the installed file
        // may be the next version's by now. For Model only that is the agent program too.
        let this_program = crate::programs::own(&self.cfg.program_bin.to_string_lossy());
        start.ro_binds.extend(
            agent
                .program_binds()
                .into_iter()
                .map(|(from, to)| (crate::programs::own(&from), to)),
        );
        let (sign_in, not_taken_out) = self.show_sign_in(making, start);
        self.show_wall(making, open, &this_program, start);
        // A real folder only: a link there would show whatever it leads to.
        if std::fs::symlink_metadata(entry::SYSTEM_LINKS).is_ok_and(|m| m.is_dir()) {
            start.ro_binds.push((
                entry::SYSTEM_LINKS.to_string(),
                entry::SYSTEM_LINKS.to_string(),
            ));
        }
        // The system's certificate list, for an agent program that reads it (Claude Code carries its own).
        if !claude {
            start.ro_binds.extend(entry::cert_binds());
        }
        let tools = agent.tool_binds();
        start.ro_binds.extend(tools.iter().cloned());
        // Workroom's run_check as a command (`run_check_cli.rs`), for an agent program that takes no remote tools:
        // this program, read-only, under the one name it answers to there, first on the PATH. Not for Claude Code,
        // which has the tool, and whose commands run with no network; nor when the program is not there to show.
        let run_check_cmd =
            !claude && self.check_tool_for(task_id) && Path::new(&this_program).is_file();
        if run_check_cmd && !is_open {
            start.ro_binds.push((
                this_program.clone(),
                crate::run_check_cli::FENCED_RUN_CHECK.to_string(),
            ));
        }
        // Workroom's own tools as a program (`tools_bridge.rs`), shown the same way: whether the agent program takes
        // remote tools is known only once it runs.
        if !claude && making.messages && !is_open {
            start.ro_binds.push((
                this_program.clone(),
                agent::mcp::WORKROOM_BRIDGE.to_string(),
            ));
        }
        // The project's check uses a browser: so may the agent, with the same read-only browsers (`check_fix.rs`).
        let shown_browsers = if making.browsers {
            check_fix::BrowserParts::find(&self.home)
        } else {
            check_fix::BrowserParts::default()
        };
        start.ro_binds.extend(shown_browsers.binds.iter().cloned());
        self.show_task_tools(making, start)?;
        start.ro_binds.extend(agent.extra_ro.iter().cloned());
        Ok(Shown {
            this_program,
            sign_in,
            not_taken_out,
            tools,
            run_check_cmd,
            shown_browsers,
        })
    }

    /// The sign-in as it is shown, and why it could not be shown through a folder of Workroom's.
    fn show_sign_in(
        &self,
        making: &Making,
        start: &mut Start,
    ) -> (Option<entry::SignInShown>, Option<String>) {
        let (sid, agent) = (making.sid, &making.agent);
        let (claude, is_open) = (making.claude, making.is_open);
        // The sign-in is shown through a folder of Workroom's (`entry::SignInShown`). An agent other than Claude Code
        // has no wall of its own, so for it the file is there only until its conversation is open. Claude Code's stays
        // for the turn, behind its wall, and a renewed sign-in replaces it while the turn runs. Where a folder cannot
        // be used, the file itself is shown for the whole turn, and the sandbox's description says so.
        let mut sign_in = None;
        let mut not_taken_out = None;
        // Claude Code with no sandbox is told where the person's own is kept instead (below).
        let shown_file = agent.login_file.as_ref().filter(|_| !(claude && is_open));
        if let Some(file) = shown_file.filter(|f| f.exists()) {
            let shown_dir = self.home.join("sign-in").join(format!("s{sid}"));
            match crate::fsutil::private_dir(&shown_dir)
                .and_then(|()| entry::SignInShown::try_new(file, &shown_dir))
            {
                Ok(shown) => sign_in = Some(shown),
                Err(why) => not_taken_out = Some(why),
            }
            match &sign_in {
                Some(shown) => start.ro_binds.push((
                    shown.dir().to_string_lossy().into_owned(),
                    entry::FENCED_LOGIN_DIR.to_string(),
                )),
                None => start.ro_binds.push((
                    file.to_string_lossy().into_owned(),
                    entry::FENCED_LOGIN_FILE.to_string(),
                )),
            }
        }
        (sign_in, not_taken_out)
    }

    fn show_wall(
        &self,
        making: &Making,
        open: Option<&no_sandbox::Open>,
        this_program: &str,
        start: &mut Start,
    ) {
        // The wall, for Claude Code. Its settings go in before the operator's extra binds: of two binds at one place
        // the later wins, and the record says when that happened.
        if let Some(open) = open {
            start.ro_binds.extend(open.binds());
        } else if making.claude {
            start.ro_binds.push((
                self.home.join("wall").to_string_lossy().into_owned(),
                wall::FENCED_SETTINGS_DIR.to_string(),
            ));
            start
                .ro_binds
                .push((this_program.to_string(), wall::FENCED_WORKROOM.to_string()));
            // Behind the wall Claude Code starts a sandbox of its own for every command, inside this one. No other
            // agent's sandbox may make one.
            start.claude_commands = true;
        } else if making.net() {
            // For every other agent with a way out, show the `workroom` binary at the same place, so the port holder
            // (`hold_inspector`) can run it inside the fence. It is bound read-only and otherwise unused by the agent.
            start.ro_binds.push((
                self.cfg.program_bin.to_string_lossy().into_owned(),
                wall::FENCED_WORKROOM.to_string(),
            ));
        }
    }

    /// The views of the task's repository and of the other projects' it changes. Gives the task's own.
    pub(super) fn show_repositories(
        &self,
        making: &Making,
        start: &mut Start,
    ) -> R<Option<(PathBuf, PathBuf)>> {
        let (sid, parts) = (making.sid, &making.parts);
        // The task's repository, read-only (`worktree::view`): its folder and the repository's objects are shown at
        // their own paths, and a `.git` file at the top of the work copy names the view (`git_view_to`, before each
        // turn), so git in the work copy reads the repository Workroom laid out. Nothing names it in the environment:
        // a repository a command or test makes elsewhere (a project's tests that `git init` in /tmp) is its own, as on
        // any computer. A quick chat gets none (its repository holds every other chat), nor does a worktree whose
        // objects cannot be found: their `.git` file names a place that is not there.
        let git_view = self.git_view_place(making.task_id, sid);
        let of_parts = parts
            .iter()
            .filter_map(|part| self.view_place_of_part(sid, part));
        for (view, objects) in git_view.iter().chain(&of_parts.collect::<Vec<_>>()) {
            crate::fsutil::private_dir(view).map_err(|e| no(500, e))?;
            for p in [view, objects] {
                let p = p.to_string_lossy().into_owned();
                start.ro_binds.push((p.clone(), p));
            }
        }
        Ok(git_view)
    }
}
