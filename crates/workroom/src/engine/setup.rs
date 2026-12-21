//! A project's setup: one command of the person's (`npm ci`, `make deps`, `uv sync --offline`) that Workroom runs on a
//! task's work copy before its agent starts, whenever the agent is given a new sandbox: the task's first turn, and any
//! turn after the sandbox was made anew (a restart, a change of settings). What it installs is there when the agent
//! starts, so an agent need not ask for packages it cannot download, and the check carries them in like anything an
//! agent installed (`check_carry`).
//!
//! - **Set by the person only**, in the project's settings (`POST /api/projects/N/setup`), and written to the record
//!   (`project.task_setup`). An agent cannot reach the page's API, and no workflow action sets it.
//! - **Run in a sandbox of its own, as the check is**: the work copy's files, the project's tool folders and read-only
//!   folders (`agent.tools`, `agent.extra_ro`: a package cache there is how an install works with no network), no
//!   network, no sign-in, no git metadata. It is never run in the agent's own sandbox, which may show a sign-in and has
//!   the agent's network. What it runs is the work as it is: a Makefile an agent changed is run as changed, as the
//!   check runs it.
//! - **Brought back into the work copy** before the agent starts: what it wrote is the agent's to see, as if it had
//!   run it. Ignored files (installed packages) stay out of every commit; anything else it writes shows in the task's
//!   changes.
//! - **Not a gate**: a setup that fails is said in the conversation and the record with the end of what it printed,
//!   and the agent starts without it. It runs again before the next turn, until it ends with 0.
//! - It runs in a folder of its own, so a tool that writes the folder's path into what it installs (a Python virtual
//!   environment) makes a copy that does not run in the agent's folder: install those with a path of their own.

use std::time::Instant;

use super::check::{offline_hint, tail, Fenced, FencedEnd};
use super::*;

/// The longest command taken.
pub(super) const MAX_SETUP: usize = 2000;
/// The longest a setup may run before Workroom ends it.
const SETUP_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How much of the end of what it printed is read.
const MAX_SETUP_OUTPUT: usize = 16 * 1024;
/// How much of that the conversation and the record keep.
const KEPT: usize = 4000;

/// How a setup ended: whether it ended with 0, its code when it had one, and why not in words.
pub(super) struct SetupEnd {
    pub ok: bool,
    pub exit_code: Option<i32>,
    pub why: String,
    pub output: String,
}

/// A setup's end, from how its program ended behind the fence.
fn setup_end(ran: Fenced) -> SetupEnd {
    let output = ran.output;
    let (ok, exit_code, why) = match ran.end {
        FencedEnd::NotStarted(why) => (false, None, why),
        FencedEnd::Unread => (false, None, "its end could not be read".to_string()),
        FencedEnd::Stopped => (false, None, "it was stopped by a person".to_string()),
        FencedEnd::TimedOut => (
            false,
            None,
            format!(
                "it ran longer than {} minutes and was ended",
                SETUP_TIMEOUT.as_secs() / 60
            ),
        ),
        FencedEnd::Ended(Outcome::Program(0) | Outcome::Unrecorded(0)) => {
            (true, Some(0), String::new())
        }
        FencedEnd::Ended(Outcome::Program(code) | Outcome::Unrecorded(code)) => (
            false,
            Some(code),
            format!(
                "it ended with {code}{}",
                offline_hint(&output).unwrap_or_default()
            ),
        ),
        FencedEnd::Ended(Outcome::Fence(why)) => (false, None, format!("the sandbox: {why}")),
        FencedEnd::Ended(Outcome::Killed(signal)) => {
            (false, None, format!("it was ended by signal {signal}"))
        }
    };
    SetupEnd {
        ok,
        exit_code,
        why,
        output,
    }
}

/// The command as the person wrote it, checked: one shell command of at most [`MAX_SETUP`] bytes. Empty is none.
pub(super) fn setup_command(body: &Value) -> Result<String, String> {
    let command = body["command"]
        .as_str()
        .ok_or("send {\"command\": \"...\"}; an empty command means none")?
        .trim()
        .to_string();
    if command.len() > MAX_SETUP || command.contains('\0') {
        return Err(format!(
            "a setup is one shell command of at most {MAX_SETUP} bytes"
        ));
    }
    Ok(command)
}

/// Told the agent after [`work_note`] when the setup of its sandbox did not end with 0 this turn.
pub(super) const SETUP_FAILED_NOTE: &str = "\n- This time the setup did not end with 0, so what it installs may be missing or \
half made in your work copy. If your work needs it, tell the person what failed instead of working around it.";

/// What a take-back says of a link it left out.
const LINK_LEFT_OUT: &str = "a link: links are not taken back";
/// The most links kept from one setup.
const MAX_LINKS: usize = 200_000;

/// Where the link at `rel` (a path below the top of a copy) with the text `target` leads, as a path below the same top:
/// `None` when its text is absolute or climbs above the top. Read as text: nothing on the way is looked at.
fn link_inside(rel: &str, target: &Path) -> Option<()> {
    if target.is_absolute() || target.as_os_str().is_empty() {
        return None;
    }
    let mut depth: usize = rel.split('/').count().checked_sub(1)?;
    for part in target.components() {
        match part {
            std::path::Component::Normal(_) => depth += 1,
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => depth = depth.checked_sub(1)?,
            _ => return None,
        }
    }
    Some(())
}

/// Make again in `to` (the agent's work copy) the links the setup made in `from` (its own copy, which nothing runs in
/// now) that the take-back left out, each one only when it leads inside the copy, its name is free in `to` and every
/// folder on the way there is a folder (no link followed). Workroom's own places at the top (`.git`, `.workroom`) get
/// none. Says how many it made.
fn keep_links(from: &Path, to: &Path, left_out: &[(String, String)]) -> usize {
    let mut made = 0;
    for (rel, _) in left_out.iter().filter(|(_, why)| why == LINK_LEFT_OUT) {
        if made >= MAX_LINKS {
            break;
        }
        let first = rel.split('/').next().unwrap_or("");
        if first.starts_with(".git") || first == ".workroom" {
            continue;
        }
        let Ok(target) = std::fs::read_link(from.join(rel)) else {
            continue;
        };
        if link_inside(rel, &target).is_none() {
            continue;
        }
        let parts: Vec<&str> = rel.split('/').collect();
        let (name, folders) = parts.split_last().expect("a path has a last part");
        let mut dir =
            match fence::sys::open_dir_no_links(to).and_then(|p| fence::sys::open_pinned_dir(&p)) {
                Ok(d) => d,
                Err(_) => return made,
            };
        let mut reached = true;
        for folder in folders {
            let next = fence::sys::pin_at(&dir, std::ffi::OsStr::new(folder)).and_then(|pin| {
                if fence::sys::meta_of(&pin)?.kind == fence::sys::Kind::Dir {
                    fence::sys::open_pinned_dir(&pin)
                } else {
                    Err(std::io::Error::other("not a folder"))
                }
            });
            match next {
                Ok(d) => dir = d,
                Err(_) => {
                    reached = false;
                    break;
                }
            }
        }
        let name = std::ffi::OsStr::new(name);
        if reached
            && matches!(fence::sys::meta_at(&dir, name), Ok(None))
            && fence::sys::symlink_at(target.as_os_str(), &dir, name).is_ok()
        {
            made += 1;
        }
    }
    made
}

impl Engine {
    /// Set or clear a project's setup. An empty command means none.
    pub fn set_task_setup(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"].as_str() == Some(chats::CHATS) {
            return Err(no(409, "a quick chat has no work copy to set up"));
        }
        let command = setup_command(body).map_err(|e| no(400, e))?;
        if project["task_setup"].as_str() == Some(command.as_str()) {
            return Ok(project);
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE projects SET task_setup = ?1 WHERE id = ?2",
                params![command, project_id],
            )
        })?;
        self.rec(
            "person",
            "project.task_setup",
            &format!("project/{project_id}"),
            json!({"project": project_id, "command": command}),
        )
        .map_err(|e| {
            no(
                500,
                format!("the change could not be written to the record: {e}"),
            )
        })?;
        self.emit(0, 0, "state", json!({"project": project_id}));
        self.row("projects", project_id)
    }

    /// Before the agent's program starts in a sandbox that has not been set up yet: run the project's setup on its
    /// work copy, when the project has one. On the turn's own thread, so the turn shows as running meanwhile and a
    /// stop asked for ends the setup too.
    pub(super) fn set_up_sandbox(&self, live: &Live, ctx: &TurnCtx) {
        let project = self
            .row("tasks", ctx.task_id)
            .ok()
            .and_then(|t| t["project_id"].as_i64())
            .and_then(|p| self.row("projects", p).ok());
        let Some(project) = project else {
            return;
        };
        let command = project["task_setup"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        if command.is_empty() {
            live.set_up.store(true, Ordering::SeqCst);
            return;
        }
        let agent = self.project_agent(&project);
        let work = lock(&live.fence).work_copy().to_path_buf();
        self.emit(
            ctx.task_id,
            ctx.sid,
            "note",
            json!({"text": format!("Running the project's setup before the agent starts, in a sandbox of its own with no network: {command}"),
                "setup": "started"}),
        );
        let started = Instant::now();
        let end = self.setup_in_sandbox(ctx.task_id, &agent, &work, &command, &live.stop_asked);
        let ms = started.elapsed().as_millis() as i64;
        let output = tail(&end.output, KEPT);
        self.note(
            ctx.task_id,
            "workroom",
            "task.setup",
            json!({"session": ctx.sid, "turn": ctx.turn_id, "command": command, "ok": end.ok,
                "exit_code": end.exit_code, "duration_ms": ms, "why": clip(&end.why, 600), "output": output}),
        );
        let secs = format!("{:.1} s", ms as f64 / 1000.0);
        if end.ok {
            live.set_up.store(true, Ordering::SeqCst);
            self.emit(
                ctx.task_id,
                ctx.sid,
                "note",
                json!({"text": format!("The project's setup ended with 0 in {secs}; what it wrote is in the agent's work copy."),
                    "setup": "passed", "output": output}),
            );
        } else {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "note",
                json!({"text": format!("The project's setup did not end with 0 ({}), after {secs}. The agent starts without it, and it runs again before the next turn. What it printed last:\n{output}", end.why),
                    "setup": "failed", "error": true, "output": output}),
            );
        }
    }

    /// Run `command` on the folder `work` (the agent's work copy, which nothing runs in now) in a sandbox made for
    /// this one run, and bring what it changed back into `work`. The sandbox is the check's: the project's tool
    /// folders and read-only folders, no login folder, no sign-in and no network.
    fn setup_in_sandbox(
        &self,
        task_id: i64,
        agent: &AgentEntry,
        work: &Path,
        command: &str,
        stop: &AtomicBool,
    ) -> SetupEnd {
        let failed = |why: String| SetupEnd {
            ok: false,
            exit_code: None,
            why,
            output: String::new(),
        };
        let dir = self.home.join("setups").join(format!("t{task_id}"));
        // What a run that Workroom's end cut off left behind goes first.
        if let Ok(top) = fence::sys::open_dir_readable(&dir) {
            let _ = fence::remove::empty_dir(&top);
        }
        if let Err(e) = crate::fsutil::private_dir(&dir) {
            return failed(e);
        }
        let mut start = Start::new(Backend::Bwrap, "setup", &dir, &self.cfg.fence_bin);
        if std::fs::symlink_metadata(entry::SYSTEM_LINKS).is_ok_and(|m| m.is_dir()) {
            start.ro_binds.push((
                entry::SYSTEM_LINKS.to_string(),
                entry::SYSTEM_LINKS.to_string(),
            ));
        }
        start.ro_binds.extend(agent.tool_binds());
        start.ro_binds.extend(agent.extra_ro.iter().cloned());
        if let Some(path) = agent.fenced_path() {
            start.env.insert("PATH".into(), path);
        }
        if let Some(dir) = self.packages_shown(agent) {
            for (name, value) in super::packages::env_for(&dir, true) {
                start.env.insert(name.into(), value);
            }
        }
        if std::env::var_os("XDG_RUNTIME_DIR").is_some()
            && Path::new(fence::bwrap::SYSTEMD_RUN).exists()
        {
            start.scope = Some(Scope {
                unit: None,
                memory_max: "4G".to_string(),
                tasks_max: 512,
                extra_props: Vec::new(),
            });
        }
        start.now = now();
        let mut fence = match Session::start(start) {
            Ok(f) => f,
            Err(e) => return failed(format!("the sandbox could not be made: {e}")),
        };
        let argv: Vec<OsString> = ["/bin/sh", "-c", command]
            .iter()
            .map(OsString::from)
            .collect();
        let mut end = match fence.hand_in(work) {
            Err(e) => failed(format!(
                "the work copy could not be handed to the sandbox: {e}"
            )),
            Ok(_) => setup_end(self.run_in_fence(
                &mut fence,
                &argv,
                SETUP_TIMEOUT,
                MAX_SETUP_OUTPUT,
                Some(stop),
            )),
        };
        fence.stop();
        // What it wrote goes back into the agent's work copy, also after a failure: a half-made install is the
        // agent's to see, as it would be had the agent run the command.
        match fence.take_back() {
            Err(e) => {
                end.ok = false;
                end.why =
                    format!("what it wrote could not be brought back into the work copy: {e}");
            }
            // A take-back brings no link back (they are the agent's to make, never the host's), but an install is
            // made of them (`node_modules/.bin`, pnpm's whole tree). Those that lead to a place inside the copy are
            // made again in the agent's work copy, which only the agent's own sandbox reads.
            Ok(receipt) => {
                let kept = keep_links(fence.work_copy(), work, &receipt.report().left_out);
                if kept > 0 {
                    end.output.push_str(&format!(
                        "\n[Workroom] {kept} links the setup made inside the work copy are kept there."
                    ));
                }
            }
        }
        let _ = fence.discard();
        let _ = std::fs::remove_dir(&dir);
        end
    }
}

/// What an agent is told of the project's own steps around its work, from the project's row: the setup that ran before
/// it started, the check run on its commits, and what Finish does. Without it an agent that cannot push, open a pull
/// request or run a test that needs what its sandbox lacks stops to ask how to finish, when the person's Finish (or
/// the check) does that part. `tools`: the agent has Workroom's own tools, so it is told of `run_check`.
///
/// What it cannot verify it says first, in its reply's first lines: a person reads those, and learned of unrun tests
/// from an agent's last lines once, after its findings.
pub(super) fn work_note(project: &Value, tools: bool) -> Option<String> {
    let word = |k: &str| project[k].as_str().unwrap_or("").trim().to_string();
    let (setup, check, prepare, after) = (
        word("task_setup"),
        word("check_command"),
        word("check_prepare"),
        word("after_finish"),
    );
    // A plain folder whose history Workroom keeps (`kept.rs`): its person may never have heard of a commit, a branch
    // or a pull request, so its agent is told of none, and is not sent looking for a project's tests.
    let kept = super::kept::is_kept(project);
    let base = word("base_branch");
    let base = if base.is_empty() {
        "the project's base branch".to_string()
    } else {
        base
    };
    let mut lines = Vec::new();
    if !setup.is_empty() {
        lines.push(format!(
            "- Before your first turn in a new sandbox, Workroom runs the project's setup on your work copy, with no \
             network: `{setup}`. What it installs (ignored folders such as installed packages) is in your work copy."
        ));
    }
    if !check.is_empty() {
        let first = if prepare.is_empty() {
            String::new()
        } else {
            format!(" after `{prepare}`")
        };
        let needs = super::check_fix::check_needs(project);
        let may = match (needs.contains(&"nested"), needs.contains(&"browsers")) {
            (true, true) => {
                " (it may start sandboxes of its own and use this machine's Playwright browsers)"
            }
            (true, false) => " (it may start sandboxes of its own)",
            (false, true) => " (it may use this machine's Playwright browsers)",
            (false, false) => "",
        };
        // The agent's own sandbox has the browsers too (`session.rs`).
        let own = if needs.contains(&"browsers") {
            " Your own sandbox has the same browsers (PLAYWRIGHT_BROWSERS_PATH, Chromium first on the PATH), so you \
             can run a page test yourself as well."
        } else {
            ""
        };
        let asked = super::check::check_when(project) == "asked";
        let when = match (asked, kept) {
            (true, _) => "When the person asks for it",
            (false, false) => "After a turn that commits work",
            (false, true) => "After a turn that changes files",
        };
        let on = if kept { "the work" } else { "the commit" };
        let rounds = super::check_fix::fix_rounds(project);
        let back = if rounds > 0 && !asked {
            format!(
                " When it fails, Workroom sends you the tests that failed and the end of its output (up to {rounds} \
                 times in a row): fix the work and end your turn, and it runs again."
            )
        } else {
            String::new()
        };
        // An agent with no remote tools runs the same as a command (`run_check_cli.rs`), which its sandbox has.
        let run = if tools {
            " To run it, or only the tests you are fixing, in that sandbox yourself, on your work copy as it is now, \
             use Workroom's run_check tool."
        } else {
            " To run it, or only the tests you are fixing, in that sandbox yourself, on your work copy as it is now, \
             run `run-check COMMAND` in your shell (such as `run-check cargo test NAME`; with no command it runs the \
             whole check). It prints how the run ended, the tests that failed and the end of the output, and ends \
             with 0 when it passed, 1 when it failed, and 2 when it could not run."
        };
        lines.push(format!(
            "- {when}, Workroom runs the project's check on {on}, in a sandbox of its \
             own with no network{may}, and shows the person the result: `{check}`{first}.{back} It is how this \
             project's work is verified: never ask the person to run tests, builds or checks for you.{run}{own}"
        ));
    } else if !kept {
        lines.push(
            "- This project has no check in Workroom, so nothing tests the work after your turn, and the person has \
             been told so. Find how the project checks its own work (its README, its scripts, its build or CI files), \
             if it has a way, and run that. As soon as you find you cannot (a tool, a version or a package your \
             sandbox lacks, or no network), say so in the first lines of your reply, with what is missing, and go on \
             with the work."
                .to_string(),
        );
    }
    if kept {
        let then = if after.is_empty() {
            String::new()
        } else {
            format!(", and then runs `{after}` in the folder, outside any sandbox, as the person")
        };
        let unrun = if check.is_empty() {
            ""
        } else {
            " A check your sandbox cannot run: say which ones you did not run, and why, in the first lines of your \
             reply, before what you found; do not ask the person to run them."
        };
        lines.push(format!(
            "- Keeping the work is the person's step: Keep the work puts your changes into their folder, beside any \
             changes of their own{then}.{unrun}"
        ));
        return Some(format!(
            "\n\nHow this project's work gets done around your turns:\n{}",
            lines.join("\n")
        ));
    }
    lines.push(match after.is_empty() {
        false => format!(
            "- When the person presses Finish, Workroom merges the task into {base} and then runs `{after}` in the \
             project folder, outside any sandbox, as the person: that is how this project's work is delivered (a push, \
             a pull request, its own checks, a deploy). You do not push or open pull requests yourself. A check your \
             sandbox cannot run is left to that step: say which ones you did not run, and why, in the first lines of \
             your reply, before what you found; do not ask the person to run them."
        ),
        true => format!(
            "- The person delivers the work: Finish merges it into {base}, and the task's page has Push branch and \
             Open draft PR. You do not push or open pull requests yourself. A check your sandbox cannot run: say which \
             ones you did not run, and why, in the first lines of your reply, before what you found; do not ask the \
             person to run them."
        ),
    });
    Some(format!(
        "\n\nHow this project's work gets done around your turns:\n{}",
        lines.join("\n")
    ))
}

impl Engine {
    /// The project's [`work_note`] for a turn of a task with a worktree; none for a quick chat.
    pub(in crate::engine) fn work_note_for(&self, ctx: &TurnCtx, tools: bool) -> Option<String> {
        let task = self.task(ctx.task_id).ok()?;
        let project = self.row("projects", task.project_id).ok()?;
        if project["kind"].as_str() == Some(chats::CHATS) {
            return None;
        }
        let mut note = work_note(&project, tools)?;
        // A language version the project asks for that the sandbox has only older: said before the agent finds out
        // from a failed test.
        for gap in self.runtime_gaps(ctx) {
            note.push('\n');
            note.push_str(&gap.agent_line());
        }
        // The project's Python packages, downloaded by the person (`packages.rs`).
        if let Some(dir) = self.task_agent(ctx.task_id).ok().and_then(|a| {
            self.packages_shown(&a)
                .map(|d| (d, super::packages::reaches_index(&a)))
        }) {
            let (dir, index) = dir;
            note.push_str(&format!(
                "\n- The Python packages this project's lists pin are downloaded in {dir}, read-only: pip and uv find \
                 them there (PIP_FIND_LINKS, UV_FIND_LINKS){}, so the project's own install of them works in your work \
                 copy.",
                if index { "" } else { " without asking the package index, which the sandbox cannot reach" }
            ));
        }
        // The setup of this turn's sandbox did not end with 0: what it installs may be missing or half there.
        let unset = lock(&self.live)
            .get(&ctx.sid)
            .is_some_and(|live| !live.set_up.load(Ordering::SeqCst));
        if unset
            && !project["task_setup"]
                .as_str()
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            note.push_str(SETUP_FAILED_NOTE);
        }
        Some(note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_is_one_shell_command_of_a_bounded_length() {
        assert_eq!(
            setup_command(&json!({"command": "  npm ci --offline \n"})).unwrap(),
            "npm ci --offline"
        );
        assert_eq!(setup_command(&json!({"command": ""})).unwrap(), "");
        assert!(setup_command(&json!({})).unwrap_err().contains("send {"));
        assert!(setup_command(&json!({"command": 3})).is_err());
        assert!(setup_command(&json!({"command": "a\0b"}))
            .unwrap_err()
            .contains("at most"));
        let long = "x".repeat(MAX_SETUP + 1);
        assert!(setup_command(&json!({"command": long}))
            .unwrap_err()
            .contains("at most"));
    }

    #[test]
    fn only_a_link_that_stays_inside_the_copy_is_kept() {
        let inside = |rel: &str, t: &str| link_inside(rel, Path::new(t)).is_some();
        assert!(inside("node_modules/.bin/vite", "../vite/bin/vite.js"));
        assert!(inside("node_modules/x", ".pnpm/x@1/node_modules/x"));
        assert!(inside("a/b/c", "../../d"));
        assert!(!inside("a/b/c", "../../../d"), "one step above the top");
        assert!(!inside("top", "../x"));
        assert!(!inside("a/l", "/etc/hostname"));
        assert!(!inside("a/l", ""));
    }

    #[test]
    fn a_link_is_made_again_only_inside_the_agents_copy_and_never_through_a_link() {
        let t = testdir::TestDir::new("wr-setup", "links");
        let (from, to, away) = (
            t.path().join("from"),
            t.path().join("to"),
            t.path().join("away"),
        );
        for d in [
            &from.join("nm/.bin"),
            &from.join("nm/vite"),
            &to.join("nm/.bin"),
            &to.join("nm/vite"),
            &away,
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::os::unix::fs::symlink("../vite/v.js", from.join("nm/.bin/vite")).unwrap();
        std::os::unix::fs::symlink("/etc/hostname", from.join("nm/.bin/out")).unwrap();
        std::fs::create_dir_all(from.join("lnk")).unwrap();
        std::os::unix::fs::symlink("x", from.join("lnk/l")).unwrap();
        std::os::unix::fs::symlink("vite", from.join(".gitx")).unwrap();
        // In the agent's copy a folder on the way is a link elsewhere: nothing is made through it.
        std::os::unix::fs::symlink(&away, to.join("lnk")).unwrap();
        let left: Vec<(String, String)> = [
            "nm/.bin/vite",
            "nm/.bin/out",
            "lnk/l",
            ".gitx",
            "nm/vite/missing",
        ]
        .iter()
        .map(|r| (r.to_string(), LINK_LEFT_OUT.to_string()))
        .collect();
        assert_eq!(keep_links(&from, &to, &left), 1);
        assert_eq!(
            std::fs::read_link(to.join("nm/.bin/vite")).unwrap(),
            Path::new("../vite/v.js")
        );
        assert!(std::fs::symlink_metadata(to.join("nm/.bin/out")).is_err());
        assert!(
            std::fs::read_dir(&away).unwrap().next().is_none(),
            "nothing made through a link"
        );
        assert!(std::fs::symlink_metadata(to.join(".gitx")).is_err());
        // Made once: a name already there is left as it is.
        assert_eq!(keep_links(&from, &to, &left), 0);
    }

    #[test]
    fn the_agent_is_told_what_runs_around_its_turns_and_that_finish_delivers() {
        let none = work_note(&json!({"base_branch": "main"}), true).unwrap();
        assert!(none.contains("Finish merges it into main") && none.contains("Open draft PR"));
        assert!(!none.contains("setup") && !none.contains("check on the commit"));
        // With no check, the agent looks for the project's own way and says first what it could not run.
        assert!(
            none.contains("This project has no check in Workroom")
                && none.contains("say so in the first lines of your reply")
        );
        let all = work_note(&json!({"base_branch": "main", "task_setup": "make web-deps",
            "check_command": "make test", "check_prepare": "make build", "after_finish": "ship-it"}), true)
        .unwrap();
        for said in [
            "`make web-deps`",
            "`make test` after `make build`",
            "merges the task into main and then runs `ship-it`",
            "You do not push",
            "say which ones you did not run, and why, in the first lines of your reply",
            "up to 2 times in a row",
            "use Workroom's run_check tool",
            "never ask the person to run tests, builds or checks",
        ] {
            assert!(all.contains(said), "{said:?} in {all}");
        }
        assert!(!all.contains("Playwright") && !all.contains("sandboxes of its own"));
        assert!(!all.contains("then end your turn") && !all.contains("has no check in Workroom"));
        // A plain folder whose history Workroom keeps: no branch, commit, push or pull request, and no hunt for tests.
        let plain = work_note(
            &json!({"base_branch": "main", "history": "/data/history/p1"}),
            true,
        )
        .unwrap();
        assert!(
            plain.contains("Keep the work puts your changes into their folder"),
            "{plain}"
        );
        for word in [
            "branch",
            "commit",
            "push",
            "pull request",
            "Open draft PR",
            "has no check",
            "CI files",
            "main",
        ] {
            assert!(!plain.contains(word), "{word:?} in {plain}");
        }
        let plain_all = work_note(
            &json!({"history": "/h", "check_command": "make test", "after_finish": "sync-it"}),
            true,
        )
        .unwrap();
        assert!(
            plain_all.contains(
                "After a turn that changes files, Workroom runs the project's check on the work"
            ) && plain_all.contains("then runs `sync-it` in the folder")
                && plain_all.contains("say which ones you did not run")
                && !plain_all.contains("commit"),
            "{plain_all}"
        );
        // An agent without Workroom's tools is not told to use one: it is told of the command instead.
        let bare = work_note(&json!({"check_command": "make test"}), false).unwrap();
        assert!(
            bare.contains("`make test`")
                && !bare.contains("run_check")
                && bare.contains("run `run-check COMMAND` in your shell")
        );
        let heavy = work_note(&json!({"check_command": "make ci", "check_fix": "0", "check_needs": "nested,browsers"}), true)
            .unwrap();
        assert!(heavy.contains(
            "it may start sandboxes of its own and use this machine's Playwright browsers"
        ));
        assert!(
            !heavy.contains("times in a row"),
            "no rounds: nothing is sent back"
        );
        assert!(
            heavy.contains("Your own sandbox has the same browsers")
                && !all.contains("Your own sandbox")
        );
        let asked = work_note(
            &json!({"check_command": "make ci", "check_when": "asked"}),
            true,
        )
        .unwrap();
        assert!(
            asked.contains("When the person asks for it, Workroom runs the project's check")
                && !asked.contains("times in a row")
        );
    }

    #[test]
    fn only_an_end_with_0_is_a_setup_that_went_well() {
        let ran = |end| {
            Fenced {
            end,
            output: "npm ERR! request to https://registry.npmjs.org/x failed, reason: getaddrinfo EAI_AGAIN".into(),
        }
        };
        assert!(setup_end(ran(FencedEnd::Ended(Outcome::Program(0)))).ok);
        assert!(setup_end(ran(FencedEnd::Ended(Outcome::Unrecorded(0)))).ok);
        let failed = setup_end(ran(FencedEnd::Ended(Outcome::Program(1))));
        assert!(!failed.ok && failed.exit_code == Some(1));
        assert!(
            failed.why.contains("network"),
            "an install that wanted the network says so: {}",
            failed.why
        );
        for end in [
            FencedEnd::TimedOut,
            FencedEnd::Stopped,
            FencedEnd::Unread,
            FencedEnd::NotStarted("no".into()),
            FencedEnd::Ended(Outcome::Killed(9)),
        ] {
            assert!(!setup_end(ran(end)).ok);
        }
    }
}
