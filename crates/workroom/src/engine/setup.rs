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
//!   and the agent starts without it. It runs again before the next turn, until it ends with 0 and no part of it
//!   failed (`parts/`). Where that cannot be known the agent starts with it, and the conversation says so.
//! - **Stopped with the turn**: a stop ends it at once and nothing it wrote is kept. It runs again before the next turn.
//! - It runs in a folder of its own, so a tool that writes the folder's path into what it installs (a Python virtual
//!   environment) makes a copy that does not run in the agent's folder: install those with a path of their own.

use super::how_runs::NoSandbox;
use std::time::Instant;

use super::check::{offline_hint, tail, Fenced, FencedEnd};
use super::command_memory::Ceiling;
use super::command_sandbox::{begin, cleared, CommandSandbox};
use super::*;

/// The longest command taken.
pub(super) const MAX_SETUP: usize = 2000;
/// How much of the end of what it printed is read.
const MAX_SETUP_OUTPUT: usize = 16 * 1024;
/// How much of that the conversation and the record keep.
const KEPT: usize = 4000;

/// How a setup ended: whether it went well (it ended with 0 and no part of it failed), its code when it had one, and
/// why not in words. One that is `ok` with a `why` ended with 0, and that is all that is known.
pub(super) struct SetupEnd {
    pub ok: bool,
    /// A stop ended it, so what it had written is half of something and nobody's to use.
    pub stopped: bool,
    pub exit_code: Option<i32>,
    pub why: String,
    pub output: String,
}

/// A setup's end, from how its command and each part of it (`parts/`) ended behind the fence.
fn setup_end(followed: &parts::Followed, ran: Fenced, limits: check::Limits) -> SetupEnd {
    let output = ran.output;
    let stopped = matches!(ran.end, FencedEnd::Stopped);
    let (ok, exit_code, why) = match ran.end {
        FencedEnd::NotStarted(why) => (false, None, why),
        FencedEnd::Unread => (false, None, "its end could not be read".to_string()),
        FencedEnd::Stopped => (false, None, "it was stopped by a person".to_string()),
        FencedEnd::ByWorkroom(why) => (false, None, format!("Workroom stopped it: {why}")),
        // Only an agent's run is ended for its silence.
        FencedEnd::TimedOut | FencedEnd::Silent => (false, None, limits.ran_out(&ran.end)),
        FencedEnd::Ended(Outcome::Program(0) | Outcome::Unrecorded(0)) => {
            match verdict::of_parts(&followed.judge(0, &ran.said)) {
                Ok(why) => (true, Some(0), why.unwrap_or_default()),
                Err(why) => (
                    false,
                    Some(0),
                    format!(
                        "{why}{}{}",
                        offline_hint(&output).unwrap_or_default(),
                        verdict::MAY_FAIL
                    ),
                ),
            }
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
        stopped,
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

/// Told the agent after [`work_note`] when the setup of its sandbox failed this turn.
pub(super) const SETUP_FAILED_NOTE: &str = "\n- This time the setup did not end well, so what it installs may be missing or \
half made in your work copy. If your work needs it, tell the person what failed instead of working around it.";

/// How much of the list of files a person merges an agent is told, in bytes; of a longer one, how many lines more there
/// are.
const HELD_TOLD: usize = 3000;

/// Which files a person merges (`pull_files.rs`), as the person wrote them, and what follows for the work. None where
/// GitHub does not merge the project's finished work by itself (as `finish_pull::by_itself` says it, which stands in an
/// area above this one: a test holds the two together), or where no file is named.
fn person_merges_note(project: &Value) -> Option<String> {
    let of = |key: &str| project[key].as_str().unwrap_or("");
    let hold = of("finish_hold");
    if hold.is_empty()
        || of("finish_by") != super::finish_pull::ONLINE
        || of("finish_merge") != super::pull_rules::RULES
    {
        return None;
    }
    let mut size = 0;
    let told: Vec<&str> = hold
        .lines()
        .take_while(|line| {
            size += line.len() + 1;
            size <= HELD_TOLD
        })
        .collect();
    let more = match hold.lines().count() - told.len() {
        0 => String::new(),
        n => format!(
            "\n  (and {n} more, not shown here: Workroom goes by the whole list, which the person has in the project's \
             settings)"
        ),
    };
    Some(format!(
        "\n- Some files of this project are merged by a person: work that changes one of them waits online until a person \
         has merged it, and other work does not. Where the task can be done without changing one, leave them as they are. \
         Where it needs one, or is about one, change it as asked, with no question first, and say in your last message \
         which one and why. A name alone counts wherever it lies, and * is any letters in one name:\n  {}{more}",
        told.join("\n  ")
    ))
}

impl Engine {
    /// Set or clear a project's setup. An empty command means none.
    pub fn set_task_setup(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(no(409, "a quick chat has no work copy to set up"));
        }
        let command = setup_command(body).map_err(|e| no(400, e))?;
        if project.task_setup == command {
            return self.row("projects", project_id);
        }
        self.save_project_setting(
            project_id,
            &project_folder::set("task_setup = ?1", 2),
            params![command, project_id],
            "project.task_setup",
            json!({"project": project_id, "command": command}),
        )
    }

    /// Before the agent's program starts in a sandbox that has not been set up yet: run the project's setup on its
    /// work copy, when the project has one, and the setup of each other project the task changes on the copy of that. On
    /// the turn's own thread, so the turn shows as running meanwhile and a stop asked for ends the setup too.
    pub(super) fn set_up_sandbox(&self, live: &Live, ctx: &TurnCtx) {
        let work = lock(&live.fence).work_copy().to_path_buf();
        let mut copies = vec![(ctx.task_id, String::new(), Some(work))];
        for part in lock(&live.parts).iter() {
            let copy = lock(&live.fence).more_copy(&part.name);
            copies.push((part.id, part.project.clone(), copy));
        }
        let mut well = true;
        for (row, name, work) in copies {
            let project = self
                .row("tasks", row)
                .ok()
                .and_then(|t| t["project_id"].as_i64())
                .and_then(|p| self.row("projects", p).ok());
            let (Some(project), Some(work)) = (project, work) else {
                well = false;
                continue;
            };
            well &= self.set_up_copy(live, ctx, &project, &name, &work);
        }
        if well {
            live.set_up.store(true, Ordering::SeqCst);
        }
    }

    /// The setup of one project, on the copy `work` of it. `name`: of a project the task changes beside its own. Whether
    /// it need not run again.
    fn set_up_copy(
        &self,
        live: &Live,
        ctx: &TurnCtx,
        project: &Value,
        name: &str,
        work: &Path,
    ) -> bool {
        let the_setup = match name {
            "" => "The project's setup".to_string(),
            name => format!("The setup of {name}"),
        };
        let command = project["task_setup"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_string();
        if command.is_empty() {
            return true;
        }
        let agent = self.project_agent(project);
        // A place on this machine, waited for before its time begins. A turn that is stopped meanwhile needs none.
        let gone = || live.stop_asked.load(Ordering::SeqCst);
        // It is the same command each time, so one that took little the last times waits for little.
        let whose = (project["id"].as_i64().unwrap_or(0), "The project's setup");
        let Some(place) = self.heavy_place_of(ctx.task_id, whose, &command, &gone) else {
            return false;
        };
        self.emit(
            ctx.task_id,
            ctx.sid,
            "note",
            json!({"text": format!("Running {} before the agent starts, {}: {command}", the_setup.replacen('T', "t", 1), if live.open.is_some() { "with no sandbox" } else { "in a sandbox of its own with no network" }),
                "setup": "started"}),
        );
        let started = Instant::now();
        let end = self.setup_in_sandbox(
            ctx.task_id,
            &agent,
            work,
            &command,
            &live.stop_asked,
            live.open.as_ref().map(|open| &open.by),
        );
        let ms = started.elapsed().as_millis() as i64;
        // One that is not known to have gone well may have done only a part.
        place.ran(whose, &command, end.ok && end.why.is_empty());
        drop(place);
        let output = tail(&end.output, KEPT);
        self.note(
            ctx.task_id,
            "workroom",
            "task.setup",
            json!({"session": ctx.sid, "turn": ctx.turn_id, "of_project": project["id"], "command": command, "ok": end.ok,
                "exit_code": end.exit_code, "duration_ms": ms, "why": clip(&end.why, 600), "output": output}),
        );
        let secs = format!("{:.1} s", ms as f64 / 1000.0);
        if end.ok {
            let (state, how) = if end.why.is_empty() {
                ("passed", format!("ended with 0 in {secs}"))
            } else {
                (
                    "unsure",
                    format!("is not known to have gone well, after {secs}: {}", end.why),
                )
            };
            self.emit(
                ctx.task_id,
                ctx.sid,
                "note",
                json!({"text": format!("{the_setup} {how}; what it wrote is in the agent's work copy."),
                    "setup": state, "output": output}),
            );
        } else if end.stopped {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "note",
                json!({"text": format!("{the_setup} was stopped after {secs}, and nothing it wrote is kept. It runs again before the next turn."),
                    "setup": "stopped", "output": output}),
            );
        } else {
            self.emit(
                ctx.task_id,
                ctx.sid,
                "note",
                json!({"text": format!("{the_setup} did not end well ({}), after {secs}. The agent starts without it, and it runs again before the next turn. What it printed last:\n{output}", end.why),
                    "setup": "failed", "error": true, "output": output}),
            );
        }
        end.ok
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
        open: Option<&NoSandbox>,
    ) -> SetupEnd {
        let not_run = |why: String, stopped: bool| SetupEnd {
            ok: false,
            stopped,
            exit_code: None,
            why,
            output: String::new(),
        };
        let dir = self.home.join("setups").join(format!("t{task_id}"));
        // What it wrote goes back into the agent's work copy, also after a failure: a half-made install is the
        // agent's to see, as it would be had the agent run the command. After a stop nothing does.
        let most = self
            .row("tasks", task_id)
            .map(|t| self.copy_limits(Path::new(t["worktree"].as_str().unwrap_or(""))))
            .unwrap_or_else(|_| self.copy_room().limits(None));
        let ran = self.run_on_copy(
            &dir,
            ("setup", open),
            agent,
            (work, most),
            &[command],
            (stop, None),
            |_| {},
            |_| {},
        );
        let (mut ends, back) = match ran {
            Ok(ran) => ran,
            Err(why) => return not_run(why, false),
        };
        let mut end = ends
            .pop()
            .unwrap_or_else(|| not_run("it was stopped by a person".into(), true));
        if end.stopped {
            return end;
        }
        match back {
            Err(e) => {
                end.ok = false;
                end.why =
                    format!("what it wrote could not be brought back into the work copy: {e}");
            }
            // An install is made of links (`node_modules/.bin`, pnpm's whole tree, a Python `.venv`). The take-back
            // brings those that stay put (inside the copy, or into the system's or a tool's folder:
            // `fence::copy::link_may_come_back`) and leaves out any other.
            Ok(receipt) => {
                let kept = receipt.report().linked.len();
                if kept > 0 {
                    end.output.push_str(&format!(
                        "\n[Workroom] {kept} links the setup made are kept in the work copy."
                    ));
                }
            }
        }
        end
    }

    /// Run `commands`, one after another, on a copy of the folder `work` in a sandbox made for this and nothing else
    /// at `dir` (which is emptied before and after), and bring what they changed back into `work`. The sandbox is the
    /// check's: the project's tool folders and read-only folders, no login folder, no sign-in and no network. A stop
    /// asked for ends the one that runs, and the ones after it do not start; nothing is brought back then, which for a
    /// half-made install of many files would keep the person's stop waiting. `before` and `after` are given the
    /// sandbox's copy when nothing runs in it. Gives how each that started ended, and what came back; an error when
    /// none could be started. `ceiling`: the memory they are held to, when that is less than any other's.
    /// `most`: how much `work` may hold, read from the task's worktree: an agent may have written `work`, so git is never
    /// asked there.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_on_copy(
        &self,
        dir: &Path,
        (what, open): (&str, Option<&NoSandbox>),
        agent: &AgentEntry,
        (work, most): (&Path, fence::copy::Limits),
        commands: &[&str],
        (stop, ceiling): (&AtomicBool, Option<&Ceiling>),
        before: impl FnOnce(&Path),
        after: impl FnOnce(&Path),
    ) -> Result<(Vec<SetupEnd>, Result<fence::session::Receipt, String>), String> {
        let limits = check::Limits::as_set(self.command_time())
            .within(ceiling)
            .open(open);
        let mut fence = begin(self.command_start(CommandSandbox {
            what,
            dir,
            agent,
            open: open.is_some(),
            path: agent.fenced_path(),
            env: BTreeMap::new(),
            limits: most,
            memory_max: limits.memory_max(self.sandbox_memory(false)),
        })?)?;
        if let Err(e) = fence.hand_in(work) {
            cleared(fence, dir);
            return Err(format!(
                "the work copy could not be handed to the sandbox: {e}"
            ));
        }
        before(fence.work_copy());
        let mut ends = Vec::new();
        for command in commands {
            if !ends.is_empty() && stop.load(Ordering::SeqCst) {
                break;
            }
            let (followed, argv) = shell::followed(command);
            let ran = self.run_in_fence(
                &mut fence,
                (&argv, Some(&followed)),
                limits,
                MAX_SETUP_OUTPUT,
                Some(stop),
                None,
            );
            ends.push(setup_end(&followed, ran, limits));
        }
        fence.stop();
        after(fence.work_copy());
        let stopped = ends.len() < commands.len() || ends.last().is_some_and(|e| e.stopped);
        let back = if stopped {
            Err("it was stopped, so nothing it wrote was brought back".into())
        } else {
            fence.take_back().map_err(|e| e.to_string())
        };
        cleared(fence, dir);
        Ok((ends, back))
    }
}

/// Put on the project's row for [`work_note`]: the task is on a workflow of its own that is not over, and that says what
/// follows a check, not Workroom.
const FLOW_DECIDES: &str = "flow_decides";

/// What runs once the person has finished the task, for it and once for all that they finish together.
fn after_words(each: &str, group: &str) -> String {
    match (each.is_empty(), group.is_empty()) {
        (true, true) => String::new(),
        (false, true) => format!("`{each}`"),
        (true, false) => format!("`{group}` (once for all that is finished together)"),
        (false, false) => {
            format!("`{each}`, and `{group}` once for all that is finished together,")
        }
    }
}

/// What an agent is told of the project's ready-made build: beside a check or a quick check alone, and in a plain
/// folder, never to a turn that keeps nothing or has no sandbox.
fn ready_build_line(project: &Value, tools: bool, ready: bool) -> Option<String> {
    if !ready || super::ready::command_of(project).is_none() {
        return None;
    }
    let (through, again) = if tools {
        ("Workroom's run_check tool", "the tool")
    } else {
        ("`run-check`", "`run-check`")
    };
    Some(format!(
        "- A run through {through} starts from a build Workroom keeps ready, whereas one in your own shell starts \
         from nothing and leaves files that take the ready one's place, so run every build and every test of what \
         was built through {again}, even a single one. What builds nothing (a formatter, a search, a small \
         script) stays in your own shell: through {again} it only takes a place in the line of runs."
    ))
}

/// What an agent is told of the project's own steps around its work, from the project's row: the setup that ran before
/// it started, the check run on its commits, and what Finish does. Without it an agent that cannot push, open a pull
/// request or run a test that needs what its sandbox lacks stops to ask how to finish, when the person's Finish (or
/// the check) does that part. `tools`: the agent has Workroom's own tools, so it is told of `run_check`. `newest`: it has
/// `bring_in_newest` among them ([`Engine::newest_for`]). `ready`: the turn may change files in a sandbox, so a
/// ready-made build ([`super::ready::command_of`]) is of use to it.
///
/// What it cannot verify it says first, in its reply's first lines: a person reads those, and learned of unrun tests
/// from an agent's last lines once, after its findings.
pub(super) fn work_note(project: &Value, tools: bool, newest: bool, ready: bool) -> Option<String> {
    let word = |k: &str| project[k].as_str().unwrap_or("").trim().to_string();
    let (setup, check, prepare, each, group) = (
        word("task_setup"),
        word("check_command"),
        word("check_prepare"),
        word("after_finish"),
        word("after_group"),
    );
    let after = after_words(&each, &group);
    // A plain folder whose history Workroom keeps (`kept.rs`): its person may never have heard of a commit, a branch
    // or a pull request, so its agent is told of none, and is not sent looking for a project's tests.
    let kept = super::kept::is_kept(project);
    let flow_decides = project[FLOW_DECIDES] == true;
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
        // The agent's own sandbox has the browsers too (`session/shown.rs`).
        let own = if needs.contains(&"browsers") {
            " Your own sandbox has the same browsers (PLAYWRIGHT_BROWSERS_PATH, Chromium first on the PATH), so you \
             can run a page test yourself as well."
        } else {
            ""
        };
        let when = super::check::check_when(project);
        let (asked, at_finish) = (when == "asked", when == super::check::AT_FINISH);
        let when = match (asked || at_finish, kept) {
            (true, _) if asked => "When the person asks for it",
            (true, false) => "When the person finishes the task, or asks for it",
            (true, true) => "When the person keeps the work, or asks for it",
            (false, false) => "After a turn that commits work",
            (false, true) => "After a turn that changes files",
        };
        let on = if kept { "the work" } else { "the commit" };
        let rounds = super::check_fix::fix_rounds(project);
        let back = if flow_decides && !asked {
            " What it says is not sent to you: this task's workflow says what comes next."
                .to_string()
        } else if rounds > 0 && at_finish {
            let press = if kept { "Keep the work" } else { "Finish" };
            format!(
                " When it fails there, Workroom sends you what failed and the end of its output: fix the work and end \
                 your turn; it runs again when the person presses {press} again."
            )
        } else if rounds > 0 && !asked {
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
             whole check). It prints how the run ended, the tests that failed and only the end of the output, so your \
             command needs no `| tail` or `| grep`. It ends with 0 when it passed, 1 when it failed, 3 when it ended \
             without an error and is not known to have passed, and 2 when it could not run."
        };
        lines.push(format!(
            "- {when}, Workroom runs the project's check on {on}, in a sandbox of its \
             own with no network{may}, and shows the person the result: `{check}`{first}.{back} It is how this \
             project's work is verified: never ask the person to run tests, builds or checks for you.{run} Use it for \
             anything heavy whose result you need and not the files it writes: there it waits until this machine has \
             room beside other tasks' heavy commands, which a command in your own shell does not.{own}"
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
    // Beside the check or without one, in words that fit any work: what it looks for is the person's.
    if let Some(quick) = super::quick_check::command_of(project) {
        let ask = if tools {
            "call Workroom's run_check tool with quick true"
        } else {
            "run `run-check --quick` in your shell"
        };
        // Where the check of all the work waits for Finish, this one runs after each turn (`quick_after.rs`).
        let by_itself = if super::check::check_when(project) != super::check::AT_FINISH {
            String::new()
        } else {
            let rounds = super::check_fix::fix_rounds(project);
            let back = if flow_decides {
                ", and shows the person what it finds. That is not sent to you: this task's workflow says what comes next"
                    .to_string()
            } else if rounds > 0 {
                format!(
                    ", and sends you what it finds (up to {rounds} times in a row): fix that and end your turn, and it \
                     runs again"
                )
            } else {
                String::new()
            };
            format!(
                " Workroom also runs it by itself after each turn that changed something{back}."
            )
        };
        lines.push(format!(
            "- The project has a quick check, `{quick}`, for you to use while you work: {ask}, instead of putting a \
             command together yourself. Workroom gives it the files this task has changed so far, and you get what it \
             prints. When it finds nothing, say that it found nothing in what it looked at: it is not the project's \
             check, and does not say that the work is finished.{by_itself}"
        ));
    }
    lines.extend(ready_build_line(project, tools, ready));
    if kept {
        let then = if after.is_empty() {
            String::new()
        } else {
            format!(", and then runs {after} in the folder, outside any sandbox, as the person")
        };
        let unrun = if check.is_empty() {
            ""
        } else {
            " A check your sandbox cannot run: say which ones you did not run, and why, in the first lines of your \
             reply, before what you found; do not ask the person to run them."
        };
        let newest = if newest {
            " If they ask you to finish and their folder has changed since, call Workroom's bring_in_newest tool and end \
             your turn; do not send them to press anything first."
        } else {
            ""
        };
        lines.push(format!(
            "- Keeping the work is the person's step: Keep the work puts your changes into their folder, beside any \
             changes of their own{then}.{newest}{unrun}"
        ));
        return Some(format!(
            "\n\nHow this project's work gets done around your turns:\n{}",
            lines.join("\n")
        ));
    }
    let online = project["finish_by"] == super::finish_pull::ONLINE;
    let then = match after.is_empty() {
        true => String::new(),
        false => format!(
            "; then Workroom runs {after} in the project folder, outside any sandbox, as the person"
        ),
    };
    lines.push(match after.is_empty() {
        _ if online => format!(
            "- The person delivers the work: Finish opens a pull request into {base} online (or adds to the one that is \
             open), and the work comes into the project once it is merged there{then}. You do not push or open pull \
             requests yourself. A check your sandbox cannot run: say which ones you did not run, and why, in the first \
             lines of your reply, before what you found; do not ask the person to run them."
        ),
        false => format!(
            "- When the person presses Finish, Workroom merges the task into {base} and then runs {after} in the \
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
    lines.push(if newest {
        format!(
            "- When the person asks you to finish and {base} has newer work than your task, call Workroom's \
             bring_in_newest tool and end your turn: Workroom merges {base} in, and gives you the files to combine if \
             both sides changed the same lines. Do not send the person to press Update first, and do not try the merge \
             out yourself."
        )
    } else {
        format!(
            "- When {base} has newer work that clashes with yours, Finish tells the person and asks you to combine the \
             two: do not try the merge out yourself, or send the person through steps for it."
        )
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
        let mut project = self.row("projects", task.project_id).ok()?;
        if project["kind"].as_str() == Some(chats::CHATS) {
            return None;
        }
        // A side question changes nothing.
        let held = person_merges_note(&project).filter(|_| task.side_of == 0);
        // Model only is told no more than what the project asks (`acp_argv`).
        if ctx.kind == AgentKind::Model {
            return held;
        }
        // As `after_failed_check` decides it.
        if let Ok(row) = self.row("tasks", ctx.task_id) {
            project[FLOW_DECIDES] =
                json!(self.held_by_its_workflow(&row, &project, false).is_some());
        }
        let keeps = !ctx.access.keeps_nothing();
        let ready = keeps
            && ctx.open.is_none()
            && super::ready::command_of(&project).is_some()
            && !self.built_folders(&project).is_empty();
        let mut note = work_note(&project, tools, tools && keeps, ready)?;
        note.push_str(&held.unwrap_or_default());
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

    /// The note of a turn whose work is kept: with Workroom's tools it has `bring_in_newest` too.
    fn work_note(project: &Value, tools: bool) -> Option<String> {
        super::work_note(project, tools, tools, true)
    }

    #[test]
    fn where_finished_work_goes_online_the_agent_is_told_so_and_elsewhere_that_it_is_merged_here() {
        let tail =
            "You do not push or open pull requests yourself. A check your sandbox cannot run";
        let told = |by: &str, after: &str| {
            let p = json!({"base_branch": "main", "finish_by": by, "after_finish": after});
            work_note(&p, true).unwrap()
        };
        let online = "- The person delivers the work: Finish opens a pull request into main online (or adds to the one that is \
                      open), and the work comes into the project once it is merged there";
        assert!(told("pull_request", "").contains(&format!("{online}. {tail}: say which ones")));
        let then = "; then Workroom runs `ship-it` in the project folder, outside any sandbox, as the person";
        let with = told("pull_request", "ship-it");
        assert!(
            with.contains(&format!("{online}{then}. {tail}: say which ones")),
            "{with}"
        );
        for said in [told("pull_request", ""), with] {
            assert!(
                !said.contains("merges it into main")
                    && !said.contains("merges the task into main")
            );
            assert!(!said.contains("Open draft PR"));
        }
        // Into the project folder: the words as they were, to the letter.
        assert!(told("", "").contains(
            "\n- The person delivers the work: Finish merges it into main, and the task's page has Push branch and Open \
             draft PR. You do not push or open pull requests yourself. A check your sandbox cannot run: say which ones you \
             did not run, and why, in the first lines of your reply, before what you found; do not ask the person to run \
             them.\n"
        ));
        assert!(told("", "ship-it").contains(
            "\n- When the person presses Finish, Workroom merges the task into main and then runs `ship-it` in the project \
             folder, outside any sandbox, as the person: that is how this project's work is delivered (a push, a pull \
             request, its own checks, a deploy). You do not push or open pull requests yourself. A check your sandbox \
             cannot run is left to that step: say which ones you did not run, and why, in the first lines of your reply, \
             before what you found; do not ask the person to run them.\n"
        ));
    }

    #[test]
    fn a_turn_that_keeps_nothing_is_not_told_to_bring_in_the_newest_version() {
        for project in [json!({"base_branch": "main"}), json!({"history": "/h"})] {
            let told = |newest| super::work_note(&project, true, newest, true).unwrap();
            assert!(told(true).contains("bring_in_newest"));
            assert!(!told(false).contains("bring_in_newest"));
        }
    }

    #[test]
    fn the_files_a_person_merges_are_told_where_github_merges_the_rest() {
        let project = |by: &str, merge: &str, hold: &str| json!({"finish_by": by, "finish_merge": merge, "finish_hold": hold});
        let told = person_merges_note(&project("pull_request", "rules", "prices.csv\ncontracts/"))
            .unwrap();
        assert!(
            told.ends_with("in one name:\n  prices.csv\n  contracts/"),
            "{told}"
        );
        for by in ["", "pull_request"] {
            for merge in ["", "rules"] {
                let p = project(by, merge, "prices.csv");
                let is = crate::engine::finish_pull::by_itself(&p);
                assert_eq!(person_merges_note(&p).is_some(), is, "{p}");
                assert_eq!(person_merges_note(&project(by, merge, "")), None);
            }
        }
        // 54 lines of about 25 letters are told whole; of the longest list that can be, what fits, in whole lines.
        let lines = |n: usize, long: usize| {
            let lines = (0..n).map(|i| format!("{i:0long$}"));
            lines.collect::<Vec<_>>().join("\n")
        };
        let ours = person_merges_note(&project("pull_request", "rules", &lines(54, 25))).unwrap();
        assert!(ours.ends_with(&format!("{:025}", 53)), "{ours}");
        let long = person_merges_note(&project("pull_request", "rules", &lines(200, 200))).unwrap();
        assert!(
            long.contains(&format!("\n  {:0200}\n  (and 186 more", 13)),
            "{long}"
        );
        assert!(long.len() < HELD_TOLD + 1000);
    }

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
        // The take-back's own rule (`fence::copy`), with no roots: what an install makes comes back.
        let inside =
            |rel: &str, t: &str| fence::copy::link_may_come_back(rel, std::ffi::OsStr::new(t), &[]);
        assert!(inside("node_modules/.bin/vite", "../vite/bin/vite.js"));
        assert!(inside("node_modules/x", ".pnpm/x@1/node_modules/x"));
        assert!(inside("a/b/c", "../../d"));
        assert!(!inside("a/b/c", "../../../d"), "one step above the top");
        assert!(!inside("top", "../x"));
        assert!(!inside("a/l", "/etc/hostname"));
        assert!(!inside("a/l", ""));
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
            "Use it for anything heavy whose result you need",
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
        // A quick check is told of with or without a check, in words that fit any work, and as a command to an agent
        // without the tool.
        let texts = json!({"history": "/h", "quick_check": "sh words.sh"});
        let quick = work_note(&texts, true).unwrap();
        assert!(
            quick.contains("a quick check, `sh words.sh`")
                && quick.contains("run_check tool with quick true")
        );
        assert!(quick.contains("found nothing in what it looked at"));
        assert!(
            !quick.contains("test") && !quick.contains("commit"),
            "{quick}"
        );
        assert!(work_note(&texts, false)
            .unwrap()
            .contains("run `run-check --quick`"));
        assert!(!all.contains("quick check"));
        let asked = work_note(
            &json!({"check_command": "make ci", "check_when": "asked"}),
            true,
        )
        .unwrap();
        assert!(
            asked.contains("When the person asks for it, Workroom runs the project's check")
                && !asked.contains("times in a row")
        );
        // The check at Finish, the quick one after each turn: which of the two sends what back, and when.
        let both = json!({"history": "/h", "check_command": "sh all.sh", "quick_check": "sh words.sh", "check_when": "finish", "check_fix": "3"});
        let both = work_note(&both, true).unwrap();
        for part in [
            "When the person keeps the work, or asks for it, Workroom runs the project's check on the work",
            "it runs again when the person presses Keep the work again",
            "Workroom also runs it by itself after each turn that changed something, and sends you what it finds (up to 3 times in a row)",
        ] {
            assert!(both.contains(part), "{part}: {both}");
        }
        assert!(!quick.contains("by itself after each turn"));
        // On a workflow that is not over nothing of either is sent to it, and it is not told that it is.
        let own = json!({"check_command": "make ci", "quick_check": "make lint", "check_when": "finish", FLOW_DECIDES: true});
        let own = work_note(&own, true).unwrap();
        assert!(
            own.contains("not sent to you: this task's workflow says what comes next")
                && !own.contains("sends you what")
                && !own.contains("sends you the tests"),
            "{own}"
        );
    }

    #[test]
    fn a_ready_made_build_is_told_once_beside_the_check_and_quick_check() {
        let count = |s: &str, needle: &str| s.matches(needle).count();
        let with_check =
            json!({"base_branch": "main", "check_command": "make test", "ready_build": "make"});
        let told = work_note(&with_check, true).unwrap();
        assert_eq!(count(&told, "keeps ready"), 1, "{told}");
        assert!(
            told.contains("Workroom's run_check tool")
                && told.contains("even a single one")
                && told.contains("What builds nothing")
                && !told.contains("`run-check`"),
            "{told}"
        );
        // Without Workroom's tools, `run-check` is named and never `run_check`.
        let bare = work_note(&with_check, false).unwrap();
        assert_eq!(count(&bare, "keeps ready"), 1, "{bare}");
        assert!(
            bare.contains("`run-check`") && !bare.contains("run_check"),
            "{bare}"
        );
        // With a quick check alone and no check of its own, it is still told once.
        let quick_only =
            json!({"history": "/h", "quick_check": "sh words.sh", "ready_build": "make"});
        let qtold = work_note(&quick_only, true).unwrap();
        assert_eq!(count(&qtold, "keeps ready"), 1, "{qtold}");
        assert_eq!(
            count(&work_note(&quick_only, false).unwrap(), "keeps ready"),
            1
        );
        for word in ["branch", "commit", "push", "pull request", "main"] {
            assert!(!qtold.contains(word), "{word:?} in {qtold}");
        }
        // Without a ready-made build, or with neither check nor quick check, nothing is added.
        let without = work_note(
            &json!({"base_branch": "main", "check_command": "make test"}),
            true,
        )
        .unwrap();
        assert!(!without.contains("keeps ready"), "{without}");
        let alone = json!({"base_branch": "main", "ready_build": "make"});
        assert_eq!(
            work_note(&alone, true),
            work_note(&json!({"base_branch": "main"}), true)
        );
        // A turn that keeps nothing (or has no sandbox) is not told of the ready-made build.
        assert_eq!(
            super::work_note(&with_check, true, true, false),
            Some(without)
        );
    }

    fn ended(followed: &parts::Followed, ran: Fenced) -> SetupEnd {
        setup_end(followed, ran, check::Limits::from(Duration::from_secs(60)))
    }

    #[test]
    fn only_an_end_with_0_is_a_setup_that_went_well() {
        let one = parts::Followed::new("npm ci", true);
        let ran = |end| {
            Fenced {
            end,
            output: "npm ERR! request to https://registry.npmjs.org/x failed, reason: getaddrinfo EAI_AGAIN".into(),
            said: Vec::new(),
        }
        };
        assert!(ended(&one, ran(FencedEnd::Ended(Outcome::Program(0)))).ok);
        assert!(ended(&one, ran(FencedEnd::Ended(Outcome::Unrecorded(0)))).ok);
        let failed = ended(&one, ran(FencedEnd::Ended(Outcome::Program(1))));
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
            FencedEnd::ByWorkroom("the disk was almost full".into()),
            FencedEnd::NotStarted("no".into()),
            FencedEnd::Ended(Outcome::Killed(9)),
        ] {
            let by_a_stop = matches!(end, FencedEnd::Stopped);
            let ended = ended(&one, ran(end));
            assert!(!ended.ok && ended.stopped == by_a_stop);
        }
    }

    #[test]
    fn a_setup_whose_part_failed_did_not_go_well() {
        let end = |command: &str| {
            let (followed, code, output, said) = parts::run_for_test(command);
            let ran = Fenced {
                end: FencedEnd::Ended(Outcome::Program(code)),
                output,
                said,
            };
            ended(&followed, ran)
        };
        let hidden = end("sh -c 'exit 3' | tail -5");
        assert!(!hidden.ok && hidden.exit_code == Some(0));
        assert!(
            hidden.why.contains("ended with 3") && hidden.why.contains("|| true"),
            "{}",
            hidden.why
        );
        assert!(end("(sh -c 'exit 3' || true) | tail -5").why.is_empty());
        let half = end("sh -c 'exit 3' & echo installed");
        assert!(half.ok && half.why.contains("not known"), "{}", half.why);
    }
}
