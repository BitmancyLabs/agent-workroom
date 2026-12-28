//! The `run_command` action: a step's command run in a sandbox of its own, on the task's last commit.

use super::*;
use crate::engine::check::{place_word, Limits};
use crate::engine::check_line::Place;
use crate::engine::how_runs::{open_path, NoSandbox};

/// The first line of a command that ran again without the build output kept from the item's earlier commands.
const TOO_BIG_NOTE: &str =
    "[Workroom] The build output kept from this item's earlier commands had grown past what a \
sandbox is handed, so it was removed and this command ran on the commit alone.";

/// The words of the action's command.
fn words_to_run(value: &Value) -> Vec<String> {
    let words = value["run"].as_array().into_iter().flatten();
    words
        .filter_map(|w| w.as_str().map(str::to_string))
        .collect()
}

impl Engine {
    /// Make the action's program ready to run, and let it wait for its place on this machine (`command_wait.rs`).
    pub(super) fn act_run_command(
        self: &Arc<Self>,
        at: &At,
        value: &Value,
        chain: &mut Chain,
    ) -> Result<(), String> {
        let task_id = at.task_id;
        let run = words_to_run(value);
        if run.is_empty() {
            return Err("run_command names no program".into());
        }
        let refused = |why: String| {
            self.flow_log(
                at,
                chain,
                "run_command",
                "not run",
                &why,
                json!({"run": run, "why": why}),
            );
            why
        };
        // A command of a workflow starts by itself, so it waits for the same word an agent waits for.
        self.require_consent().map_err(|r| refused(r.text))?;
        // The item's work is its branch: made now when no agent has worked on it yet.
        self.worktree_and_session(task_id, &at.actor)
            .map_err(|r| refused(r.text))?;
        let task = self.task(task_id).map_err(|r| refused(r.text))?;
        let head = worktree::head(Path::new(&task.worktree)).unwrap_or_default();
        self.command_waits(at, value, chain, &head)
    }

    /// Run the action's program behind a fence of its own, in the place it was given, and say how it ended: `Ok(true)`
    /// for 0, `Ok(false)` for anything else it ended with, for a part of a `bash -c` command that failed, and for a run
    /// that took too long. A command that could not run at all, or that a person stopped, is neither: the task waits for
    /// the person. The caller holds the item, whose row says that the command runs.
    pub(super) fn command_runs(
        &self,
        at: &At,
        value: &Value,
        chain: &mut Chain,
        head: &str,
        stop: &AtomicBool,
        place: Place<'_>,
    ) -> Result<bool, String> {
        let task_id = at.task_id;
        let run = words_to_run(value);
        let timeout = value["timeout"]
            .as_i64()
            .unwrap_or(crate::workflows::DEFAULT_TIMEOUT)
            .clamp(1, crate::workflows::MAX_TIMEOUT);
        let shown = run
            .iter()
            .map(|w| agent::accounts::shell_word(w))
            .collect::<Vec<_>>()
            .join(" ");
        let task = self.task(task_id).map_err(|r| r.text)?;
        let project = self.row("projects", task.project_id).map_err(|r| r.text)?;
        let worktree = PathBuf::from(&task.worktree);
        // The project's tool folders, folders shown and downloaded packages are there, as they are for its agent and
        // its check.
        let agent = self.project_agent(&project);
        self.flow_state(task_id);
        self.emit(
            task_id,
            0,
            "workflow",
            json!({"step": at.step_id(), "trigger": at.trigger, "action": "run_command", "result": "running",
                "text": format!("running {shown}"), "run": run, "head": head}),
        );
        let clock = std::time::Instant::now();
        let env = BTreeMap::from([
            ("WORKROOM_ITEM_ID".to_string(), task_id.to_string()),
            ("WORKROOM_STEP".to_string(), at.step_id().to_string()),
            ("WORKROOM_WORKFLOW".to_string(), at.workflow.clone()),
        ]);
        let (followed, argv) = parts::Followed::of_words(&run);
        let open = self.with_no_sandbox(task_id, "workroom");
        let ran = self.command_in_sandbox(
            task_id,
            &agent,
            &worktree,
            head,
            (&argv, &followed),
            timeout,
            stop,
            env,
            open.as_ref(),
        );
        // Ended with Workroom, when both were told to stop: it is cut, and the next start sees to it.
        told::hold_if_told();
        drop(place);
        lock(&self.commands).remove(&task_id);
        self.flow_put(task_id, |f| f["running"] = Value::Null);
        let ms = clock.elapsed().as_millis() as i64;
        let output = tail(&redact(&ran.output), MAX_COMMAND_OUTPUT);
        let (result, exit_code, why): (&str, Option<i32>, String) = match &ran.end {
            FencedEnd::Ended(Outcome::Program(0)) | FencedEnd::Ended(Outcome::Unrecorded(0)) => {
                // A shell's command (`bash -c '...'`) has parts: one that failed is the command's failure, and what
                // cannot be judged is said beside its `ok`, since a step has no third way to go.
                match verdict::of_parts(&followed.judge(0, &ran.said)) {
                    Ok(why) => (COMMAND_OK, Some(0), why.unwrap_or_default()),
                    Err(why) => (
                        COMMAND_FAILED,
                        Some(0),
                        format!("{why}{}", verdict::MAY_FAIL),
                    ),
                }
            }
            FencedEnd::Ended(Outcome::Program(code))
            | FencedEnd::Ended(Outcome::Unrecorded(code)) => {
                (COMMAND_FAILED, Some(*code), format!("it ended with {code}"))
            }
            FencedEnd::Ended(Outcome::Killed(signal)) => (
                COMMAND_FAILED,
                None,
                format!("it was ended by signal {signal}"),
            ),
            // Only an agent's run is ended for its silence.
            FencedEnd::TimedOut | FencedEnd::Silent => (
                COMMAND_FAILED,
                None,
                format!("it ran longer than {timeout} seconds and was ended"),
            ),
            FencedEnd::Ended(Outcome::Fence(why)) => {
                ("not run", None, format!("the sandbox: {why}"))
            }
            FencedEnd::NotStarted(why) => ("not run", None, why.clone()),
            FencedEnd::Unread => (
                "not run",
                None,
                "the command's end could not be read".into(),
            ),
            FencedEnd::Stopped => ("stopped", None, "it was stopped by a person".into()),
            // The disk's fault and not the command's: no word on the work, as for one that could not start.
            FencedEnd::ByWorkroom(why) => ("not run", None, format!("Workroom stopped it: {why}")),
        };
        // The command ran on the commit `head`. Its word is about that commit and no other.
        let head_after = worktree::head(&worktree).unwrap_or_default();
        let text = if why.is_empty() {
            format!("{shown}: {result}")
        } else {
            format!("{shown}: {result} ({why})")
        };
        self.flow_log(
            at,
            chain,
            "run_command",
            result,
            &text,
            json!({"run": run, "timeout": timeout, "head": head, "head_after": head_after, "exit_code": exit_code, "no_sandbox": open.is_some(), "duration_ms": ms,
                "why": clip(&why, 600), "network": "none", "output_sha256": ledger::hex::sha256_hex(&output), "output": output}),
        );
        let told = format!(
            "The command `{shown}` ran on the item's last commit: {result}{}. The end of what it wrote:\n\n{}",
            if why.is_empty() { String::new() } else { format!(" ({why})") },
            tail(&output, MAX_COMMAND_OUTPUT_TOLD)
        );
        // Kept with the item too, for the agent of a later step that says `show: [command_output]`. The commands
        // a step runs one after another on the same commit (the tests, then a linter) are kept together: the
        // agent shown them is told each one's end, not only the last one's.
        let before = self.flow_kept(task_id, "command");
        let all = match before["told_all"].as_str().or(before["told"].as_str()) {
            Some(earlier)
                if before["step"] == at.step_id()
                    && before["head"] == head
                    && chain.command.is_some() =>
            {
                format!("{earlier}\n\n{told}")
            }
            _ => told.clone(),
        };
        self.flow_keep(
            task_id,
            "command",
            &json!({"step": at.step_id(), "head": head, "result": result, "told": told, "told_all": all, "ts": now(),
                "run": run, "exit_code": exit_code, "no_sandbox": open.is_some(), "duration_ms": ms, "why": clip(&why, 600),
                "output": tail(&output, MAX_COMMAND_OUTPUT_TOLD)}),
        );
        chain.command = Some(match chain.command.take() {
            Some(earlier) => format!("{earlier}\n\n{told}"),
            None => told,
        });
        if matches!(result, COMMAND_OK | COMMAND_FAILED) {
            // `ok` and `failed` are followed only while the task's branch is still at the commit the command
            // ran on: now, and again when a later `use_outcome` of the list reads the word.
            still_at(head, &head_after, BY_COMMAND)
                .map_err(|why| format!("{why}, so its result ({result}) was not followed"))?;
            chain.about = Some((head.to_string(), BY_COMMAND));
            chain.stale = None;
        }
        match result {
            COMMAND_OK => Ok(true),
            COMMAND_FAILED => Ok(false),
            "stopped" => Err(format!("the command {shown} was stopped by a person")),
            _ => Err(format!("the command {shown} could not be run: {why}")),
        }
    }

    /// Where the end of its command leads the item: on in the list, to another step, or to the person.
    pub(super) fn command_did(&self, at: &At, ran: Result<bool, String>, chain: &mut Chain) -> Did {
        match ran {
            Ok(true) => {
                chain.reported = Some(Ok(Reported {
                    word: COMMAND_OK.into(),
                    from: "command",
                }));
                Did::Next
            }
            // A command that failed ends the list: its word is followed at once, where the step has it.
            Ok(false) => match follow(&at.step, COMMAND_FAILED) {
                Ok(to) => Did::Move {
                    to,
                    word: COMMAND_FAILED.into(),
                },
                Err(why) => Did::Flag(format!("a command failed, and {why}")),
            },
            Err(why) => Did::Flag(why),
        }
    }

    /// A workflow's command in its sandbox, or with none (`command_once`). The build output kept from the item's earlier commands grows
    /// with each of them, until the copy is more than a sandbox is handed and the item would stop for it: it goes, and the
    /// command runs once more on the commit alone, as the project's check does (`check.rs`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn command_in_sandbox(
        &self,
        task_id: i64,
        agent: &AgentEntry,
        worktree: &Path,
        head: &str,
        command: (&[OsString], &parts::Followed),
        timeout: i64,
        stop: &AtomicBool,
        env: BTreeMap<String, String>,
        open: Option<&NoSandbox>,
    ) -> Fenced {
        let run = || {
            let env = env.clone();
            self.command_once(
                task_id, agent, worktree, head, command, timeout, stop, env, open,
            )
        };
        let ran = run();
        if !matches!(&ran.end, FencedEnd::NotStarted(why) if crate::copy_size::too_big(why)) {
            return ran;
        }
        self.drop_check_copy(&command_copy(task_id));
        let mut ran = run();
        ran.output = format!("{TOO_BIG_NOTE}\n{}", ran.output);
        ran
    }

    /// The sandbox a workflow's command runs in, made for this one run: the files of the task's commit as its
    /// working folder, the project's tool folders and downloaded packages read-only, no login folder, no sign-in and
    /// no way to the network (no relay socket is made, so the fence has none at all). The environment is the fence's
    /// own short list and what is named here; nothing of Workroom's own environment is passed.
    #[allow(clippy::too_many_arguments)]
    fn command_once(
        &self,
        task_id: i64,
        agent: &AgentEntry,
        worktree: &Path,
        head: &str,
        (argv, followed): (&[OsString], &parts::Followed),
        timeout: i64,
        stop: &AtomicBool,
        env: BTreeMap<String, String>,
        open: Option<&NoSandbox>,
    ) -> Fenced {
        let failed = |why: String| Fenced {
            end: FencedEnd::NotStarted(why),
            output: String::new(),
            said: Vec::new(),
        };
        // The command runs on the commit, not on the worktree, as the project's check does: what an agent or a
        // tool left in the worktree and did not commit never reaches it.
        let key = command_copy(task_id);
        let copy = match self.check_copy(&key, worktree, head, true) {
            Ok(copy) => copy,
            Err(e) => {
                return failed(format!(
                    "the item's commit could not be laid out for the command: {e}"
                ))
            }
        };
        let dir = self.home.join("commands").join(format!("t{task_id}"));
        // What a run that Workroom's end cut off left behind goes first.
        if let Ok(top) = fence::sys::open_dir_readable(&dir) {
            let _ = fence::remove::empty_dir(&top);
        }
        if let Err(e) = crate::fsutil::private_dir(&dir) {
            return failed(e);
        }
        let mut start = self.start_for("command", &dir, open.is_some());
        start.scratch = match self.scratch_root() {
            Ok(root) => root,
            Err(why) => return failed(why),
        };
        // In memory all the same when the step gives the command something that can be a key (`Spec::gets_a_secret`).
        start.home_on_disk = true;
        start.limits = self
            .copy_room()
            .limits(crate::copy_size::Own::of(worktree, head));
        if std::fs::symlink_metadata(entry::SYSTEM_LINKS).is_ok_and(|m| m.is_dir()) {
            start.ro_binds.push((
                entry::SYSTEM_LINKS.to_string(),
                entry::SYSTEM_LINKS.to_string(),
            ));
        }
        start.ro_binds.extend(agent.tool_binds());
        start.ro_binds.extend(agent.extra_ro.iter().cloned());
        start.env = env;
        let path = match open {
            Some(_) => Some(open_path(agent.fenced_path())),
            None => agent.fenced_path(),
        };
        if let Some(path) = path {
            start.env.insert("PATH".into(), path);
        }
        // Where the project's downloaded Python packages are (`packages.rs`). A value the command came with stays.
        if let Some(dir) = self.packages_shown(agent) {
            for (name, value) in crate::engine::packages::env_for(&dir, true) {
                start.env.entry(name.into()).or_insert(value);
            }
        }
        if std::env::var_os("XDG_RUNTIME_DIR").is_some()
            && Path::new(fence::bwrap::SYSTEMD_RUN).exists()
        {
            start.scope = Some(Scope {
                unit: None,
                memory_max: sandbox_room::as_systemd(self.sandbox_memory(false)),
                tasks_max: sandbox_room::TASKS_MAX,
                extra_props: Vec::new(),
            });
        }
        let mut fence = match Session::start(start) {
            Ok(f) => f,
            Err(e) => {
                return failed(format!(
                    "{} could not be made: {e}",
                    place_word(open.is_some())
                ))
            }
        };
        let end = match fence.hand_in(&copy) {
            Err(e) => failed(format!(
                "the item's commit could not be handed to the sandbox: {e}"
            )),
            Ok(_) => self.run_in_fence(
                &mut fence,
                (argv, Some(followed)),
                Limits::from(Duration::from_secs(timeout as u64)).open(open),
                MAX_COMMAND_OUTPUT,
                Some(stop),
                None,
            ),
        };
        fence.stop();
        // What the command built comes back to the task's copy for commands, for the next run, and to nothing
        // else. A copy that did not come back whole is not used again.
        if fence.take_back().is_err() {
            self.drop_check_copy(&key);
        }
        let _ = fence.discard();
        let _ = std::fs::remove_dir(&dir);
        end
    }

    /// Stop the command a task's workflow runs now, or its wait for a place. Returns whether there was one.
    pub(in crate::engine) fn stop_command(&self, task_id: i64) -> R<bool> {
        let Some(stop) = lock(&self.commands).get(&task_id).cloned() else {
            return self.stop_command_wait(task_id);
        };
        stop.store(true, Ordering::SeqCst);
        // Stopped by a person, it is not run again, also where Workroom ends before it has.
        self.flow_put(task_id, |f| {
            if f["running"]["action"] == "run_command" {
                f["running"]["again"] = json!(false);
            }
        });
        self.happened(
            "person",
            "workflow.stop",
            &subject(task_id),
            json!({"what": if self.is_making(task_id) { "made_files" } else { "run_command" }}),
        );
        self.tell(
            task_id,
            0,
            if self.is_making(task_id) {
                "Stop asked by a person. The command that writes files again is ended."
            } else {
                "Stop asked by a person. The workflow's command is ended."
            },
        );
        Ok(true)
    }
}
