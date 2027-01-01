//! Area: Checks.
//!
//! An agent's own runs with `run_check`, and the project's quick check after a turn: when a run is made, what
//! it may use, and how it stands while it goes.

use super::super::check_line::{End, Seen, MOST_WAITING};
use super::check_needs;
use super::output::failures;
use super::output::failures_list;
use super::output::fenced_end;
use super::words::{
    end_told, has_check, long_asked, others_words, run_words, ALL_KEPT, RUN_CHECK_OUTPUT,
};
use super::*;

/// How long `wait_for` looks for a run one or two above the newest, in case `run_check` was sent in the same step.
const WAIT_FOR_START: Duration = Duration::from_secs(10);

/// A run of the agent's, ready to be made when its turn in the line comes.
struct Try {
    /// It surely only reads, so it needs no build, and maybe no place on the machine.
    light: Option<Looks>,
    task_id: i64,
    turn_id: i64,
    n: i64,
    agent: AgentEntry,
    work: PathBuf,
    repo: PathBuf,
    prepare: String,
    command: String,
    whole: bool,
    /// It is the project's own check: asked for with no command, or with the same one. It gets the mark that Workroom's
    /// own run of it gets.
    own: bool,
    /// The agent's own command, and no project's: whether it may run with no sandbox ([`Engine::may_run`]).
    of_agent: Option<bool>,
    needs: Vec<&'static str>,
    project: Value,
    /// The project's quick check (`quick_check.rs`): the task and the project it is run for.
    quick: Option<(Value, Value)>,
    /// Workroom runs that quick check itself, after a turn: its row (`quick_after.rs`).
    after: Option<i64>,
    /// The turn only tries things: what is built from its files is for this run alone, never for a later one, and the
    /// run is in a sandbox whatever the settings say by now.
    tries: bool,
}

/// What an agent is told of a command of its own whose turn came when its work no longer ran in a sandbox, where it was
/// asked for: nobody allowed it to run with none.
const NOT_ASKED_YET: &str =
    "Since you asked for it, this project's work runs with no sandbox, where the person's rules \
on commands hold for it. Ask for it again.";

/// And where the person's rules came to refuse every command of an agent's.
const REFUSED_SINCE: &str = "The person's rules do not let an agent run commands any more.";

/// Ends a run in the line even when making it panicked: the runs behind it would wait for good otherwise.
struct Leaves<'a>(&'a Engine, i64, i64);

impl Drop for Leaves<'_> {
    fn drop(&mut self) {
        self.0.check_line.end(
            self.1,
            self.2,
            End {
                text: format!(
                    "Run {} could not be made: Workroom failed on it. Ask for it again.",
                    self.2
                ),
                short: None,
                state: "error",
            },
        );
    }
}

/// A command that builds nothing: does it need a place on the machine all the same?
#[derive(Debug, Clone, Copy, PartialEq)]
enum Looks {
    Small,
    /// It holds all that it reads in memory.
    InMemory,
}

/// Programs that only read and print, beside those of `agent::reading`: these are asked about in the check's sandbox alone,
/// where the question is not what they may do but whether they need a build.
const ALSO_READ: [&str; 1] = ["df"];

/// What of git only reads.
const GIT_READS: [&str; 7] = [
    "log",
    "status",
    "diff",
    "show",
    "rev-parse",
    "ls-files",
    "blame",
];

/// Does the command surely only read, and none of the folders `built`? None when that is not sure.
fn looks(command: &str, built: &[String]) -> Option<Looks> {
    let parts = agent::reading::parts(command)?;
    let reads = |p: &agent::reading::Part| {
        let more = p.plain_words().is_some_and(|w| match w[..] {
            [program] => ALSO_READ.contains(&program),
            ["git", what, ..] => GIT_READS.contains(&what),
            [program, ..] => ALSO_READ.contains(&program),
            [] => false,
        });
        (p.reads() || more) && !built.iter().any(|name| p.text().contains(name.as_str()))
    };
    if parts.is_empty() || !parts.iter().all(reads) {
        return None;
    }
    let in_memory =
        |p: &agent::reading::Part| ["sort", "jq", "tac"].iter().any(|n| p.starts_with(n));
    Some(if parts.iter().any(in_memory) {
        Looks::InMemory
    } else {
        Looks::Small
    })
}

impl Engine {
    /// Does this command of the agent's need no build? One that names a folder of the ready-made build may be looking for
    /// what is in it, so it is as any other until the task has its copy.
    fn only_looks(&self, task_id: i64, project: &Value, command: &str) -> Option<Looks> {
        let built = if self.keeps_a_build(task_id) {
            Vec::new()
        } else {
            self.built_folders(project)
        };
        looks(command, &built)
    }

    /// Does the agent's sandbox for this task get this machine's browsers ([`BrowserParts`])? When the person said
    /// the project's check uses a browser: the agent then drives a page as its check does.
    pub(in crate::engine) fn browsers_for(&self, task_id: i64) -> bool {
        self.row("tasks", task_id)
            .ok()
            .and_then(|t| {
                self.row("projects", t["project_id"].as_i64().unwrap_or(0))
                    .ok()
            })
            .is_some_and(|p| {
                p["kind"].as_str() != Some(chats::CHATS) && check_needs(&p).contains(&"browsers")
            })
    }

    /// Is `run_check` offered to the agent of this task: its project has a check, or a quick one?
    pub(in crate::engine) fn check_tool_for(&self, task_id: i64) -> bool {
        self.checked_project(task_id).is_some()
    }

    /// The project of this task, when `run_check` is offered in it. Never in a side question.
    pub(in crate::engine) fn checked_project(&self, task_id: i64) -> Option<Value> {
        let task = self.row("tasks", task_id).ok()?;
        if self.is_side(task_id) {
            return None;
        }
        self.row("projects", task["project_id"].as_i64().unwrap_or(0))
            .ok()
            .filter(|p| {
                p["kind"].as_str() != Some(chats::CHATS)
                    && (has_check(p) || quick_check::command_of(p).is_some())
            })
    }

    /// Whether an agent asked `run_check` for the project's quick check, which takes no command beside it.
    fn given_quick(quick: &Value, command: bool) -> R<bool> {
        match quick {
            Value::Null | Value::Bool(false) => Ok(false),
            Value::Bool(true) if command => Err(no(
                400,
                "quick runs the project's own quick check: give no command with it",
            )),
            Value::Bool(true) => Ok(true),
            _ => Err(no(400, "quick: true or false")),
        }
    }

    /// The command an agent gave `run_check`, checked against [`check::MAX_COMMAND`].
    fn given_command(command: &Value) -> R<Option<String>> {
        match command {
            Value::Null => Ok(None),
            Value::String(c)
                if !c.trim().is_empty() && c.len() <= check::MAX_COMMAND && !c.contains('\0') =>
            {
                Ok(Some(c.trim().to_string()))
            }
            Value::String(c) if c.trim().is_empty() => Ok(None),
            Value::String(c) if !c.contains('\0') && c.len() > check::MAX_COMMAND => Err(no(
                400,
                format!(
                    "command is {} bytes, and the limit is {} bytes: write a script into your working folder with the file tool, run that, and take it away when done",
                    c.len(),
                    check::MAX_COMMAND
                ),
            )),
            _ => Err(no(
                400,
                format!(
                    "command: one shell command of at most {} bytes",
                    check::MAX_COMMAND
                ),
            )),
        }
    }

    /// `run_check`, called by the agent of `task_id` in its turn `turn_id`: the command on its work copy as it is when
    /// the run begins, in the check's sandbox. The run stands in the task's line (`check_line.rs`) and goes on by
    /// itself. Gives what came of it in words when it ends soon, else that it goes or waits; the word for how it
    /// stands; and its number. Said in the conversation and the record. The project's quick check stands in the same
    /// line, and is made in `quick_check.rs`.
    pub(in crate::engine) fn check_call(
        self: &Arc<Self>,
        called: &allowed::Called,
        args: &Value,
    ) -> R<(String, &'static str, i64)> {
        let (task_id, turn_id) = (called.task_id, called.turn_id);
        if !self.check_tool_for(task_id) {
            return Err(no(
                404,
                "there is no tool \"run_check\" here: this project has no check",
            ));
        }
        let task = self.row("tasks", task_id)?;
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let given = Self::given_command(&args["command"])?;
        let long = long_asked(args)?;
        let quick = Self::given_quick(&args["quick"], given.is_some())?;
        let whole = given.is_none();
        // Asked for by name, or the only check the project has.
        let quick = match quick_check::command_of(&project) {
            Some(c) if quick || (whole && !has_check(&project)) => Some(c.to_string()),
            None if quick => return Err(no(
                409,
                "this project has no quick check: give a command, or nothing for its whole check",
            )),
            _ => None,
        };
        let is_quick = quick.is_some();
        let command = quick.or(given).unwrap_or_else(|| {
            project["check_command"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_string()
        });
        let prepare = if whole && !is_quick {
            project["check_prepare"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_string()
        } else {
            String::new()
        };
        let live = self
            .running_session(task_id)?
            .and_then(|s| s["id"].as_i64())
            .and_then(|sid| lock(&self.live).get(&sid).cloned())
            .ok_or_else(|| no(409, "run_check runs in a turn of yours"))?;
        let tries = self.access_of(turn_id).tries();
        let own = whole || project["check_command"].as_str().map(str::trim) == Some(&command);
        // A project's own commands are the person's word already; any other is the agent's.
        let of_agent = if own || quick_check::command_of(&project) == Some(&command) {
            None
        } else {
            Some(self.may_run(called, &live, &command, tries)?)
        };
        let work = lock(&live.fence).work_copy().to_path_buf();
        let n = self.join_run(task_id, &command, is_quick)?;
        self.check_line.asked_in(task_id, n, turn_id);
        if matches!(self.check_line.seen(task_id, n), Seen::Waiting { .. }) {
            let note = if is_quick {
                json!({"text": format!("The agent asked for the project's quick check, `{command}`. It waits until the run before it is done."),
                    "check_quick": "waiting", "run": n, "command": command})
            } else {
                json!({"text": format!("The agent asked for another check, `{command}`. It waits until the one before it is done."),
                    "check_try": "waiting", "run": n, "command": command})
            };
            self.emit(task_id, 0, "note", note);
        }
        // Asked for while the turn was being stopped: what a stop drops was dropped before this run was in the line.
        if live.stop_asked.load(Ordering::SeqCst) {
            self.stop_turns_runs(task_id);
        }
        let light = if whole || is_quick {
            None
        } else {
            self.only_looks(task_id, &project, &command)
        };
        let run = Try {
            light,
            task_id,
            turn_id,
            n,
            agent: self.project_agent(&project),
            work,
            repo: PathBuf::from(task["worktree"].as_str().unwrap_or("")),
            prepare,
            own,
            of_agent,
            command,
            whole,
            needs: check_needs(&project),
            quick: is_quick.then(|| (task, project.clone())),
            after: None,
            tries,
            project,
        };
        let engine = Arc::clone(self);
        std::thread::spawn(move || engine.make_in_line(&run));
        let (text, state) = self.run_words(task_id, n, self.check_line.held(task_id, n), long);
        Ok((text, state, n))
    }

    /// A command of the agent's own, asked for with `run_check`, by the person's rules on commands. In the sandbox only a
    /// rule that refuses them all counts, as the run works on a copy and nobody is asked about it. With no sandbox it is
    /// asked about as the agent's other commands are. Gives whether it may run with none, and an error where it is refused.
    fn may_run(
        &self,
        called: &allowed::Called,
        live: &Arc<Live>,
        command: &str,
        tries: bool,
    ) -> R<bool> {
        let open = !tries && self.with_no_sandbox(called.task_id, "workroom").is_some();
        let agent = self.agent_in_turn(called.task_id, live)?;
        if !open && agent.rules.get(rules::Kind::Commands) != rules::Answer::Deny {
            return Ok(false);
        }
        let input = json!({ "command": command });
        let wish = allowed::Wish {
            tool: rules::command_tool(agent.protocol()).into(),
            what: clip(command, 500),
            names: gate::Looked::Text(input.clone()),
            input,
            description: "With run_check, to check its work".into(),
            edit: false,
            undone: "Nothing was run",
        };
        self.allowed(called, wish).map(|_| open)
    }

    /// Why a command of the agent's own is not run now that its turn has come, where the person's settings changed since
    /// it was asked for ([`Engine::may_run`]). The conversation says it, as it may have said that the run waits.
    fn may_not_begin(&self, run: &Try, open: bool) -> Option<End> {
        let may_open = run.of_agent?;
        let why = match self.agent_of_task(run.task_id) {
            // Its rules can't be read, for example because this kind of agent was turned off.
            Err(e) => e.text,
            Ok(agent) if agent.rules.get(rules::Kind::Commands) == rules::Answer::Deny => {
                REFUSED_SINCE.into()
            }
            Ok(_) if open && !may_open => NOT_ASKED_YET.into(),
            Ok(_) => return None,
        };
        self.emit(
            run.task_id,
            0,
            "note",
            json!({"text": format!("The agent's check `{}` was not run. {why}", run.command), "check_try": "error",
                "run": run.n, "command": run.command, "why": why, "error": true}),
        );
        Some(End {
            text: format!("The check was not run. {why}"),
            short: None,
            state: "error",
        })
    }

    /// The project's quick check, run by Workroom itself after a turn as run `n` of the task's line, on the work as it
    /// came back from that turn. How it ends is kept in the row `after` (`quick_after.rs`).
    pub(in crate::engine) fn make_quick_after(
        &self,
        (task, project): (Value, Value),
        n: i64,
        after: i64,
    ) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let worktree = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        self.make_in_line(&Try {
            light: None,
            task_id,
            turn_id: 0,
            n,
            agent: self.project_agent(&project),
            work: worktree.clone(),
            repo: worktree,
            prepare: String::new(),
            own: false,
            of_agent: None,
            command: quick_check::command_of(&project).unwrap_or("").to_string(),
            whole: true,
            needs: check_needs(&project),
            quick: Some((task, project.clone())),
            after: Some(after),
            tries: false,
            project,
        });
    }

    /// Wait until the run's turn in the task's line has come, and until it has its place on the machine, and make it.
    fn make_in_line(&self, run: &Try) {
        let (task_id, n, is_quick) = (run.task_id, run.n, run.quick.is_some());
        let itself = run.after.is_some();
        let asked = if itself {
            "After the turn Workroom runs"
        } else {
            "The agent asked for"
        };
        let _leaves = Leaves(self, task_id, n);
        if !self.check_line.my_turn(task_id, n) {
            return;
        }
        if itself {
            // The lists say what it waits for: no longer a run before it.
            self.line_changed();
        }
        // Its turn in the task's line has come; now a place on the machine, which the end of the turn ends too.
        let gone = || matches!(self.check_line.seen(task_id, n), Seen::Ended(_));
        let waits = || {
            if self.check_line.room(task_id, n, true) {
                let for_what = if self.check_line.is_shut() {
                    "Workroom is about to restart, so it does not begin now"
                } else {
                    "It waits for room on this machine"
                };
                let note = if is_quick {
                    json!({"text": format!("{asked} the project's quick check, `{}`. {for_what}.", run.command),
                        "check_quick": "room", "run": n, "command": run.command, "after_turn": itself})
                } else {
                    json!({"text": format!("The agent asked for a check, `{}`. {for_what}.", run.command),
                        "check_try": "room", "run": n, "command": run.command})
                };
                self.emit(task_id, 0, "note", note);
            }
        };
        let what = if itself {
            quick_after::WHAT
        } else if is_quick {
            "The agent's quick check"
        } else {
            "The agent's check"
        };
        let (mut copy, mut no_copy) = (None, None);
        if run.light.is_none() && !run.tries {
            // While a restart waits the run does not begin, and its copy may be large: it stands in the machine's line
            // until that opens again, and only then is the copy begun.
            if self.check_line.is_shut() && self.may_want_copy(task_id, &run.project) {
                let over = || gone() || !self.check_line.is_shut();
                drop(self.heavy_place(task_id, what, &over, &waits));
            }
            let waits = || {
                if self.check_line.room(task_id, n, true) {
                    let mark = if is_quick { "check_quick" } else { "check_try" };
                    let text = format!("{asked} {}, `{}`. It waits for this task's copy of the project's ready-made build.",
                        if is_quick { "the project's quick check" } else { "a check" }, run.command);
                    self.emit(
                        task_id,
                        0,
                        "note",
                        json!({"text": text, mark: "room", "for": "copy", "run": n, "command": run.command, "after_turn": itself}),
                    );
                }
            };
            let places = (&*run.repo, &*run.work);
            match self.copy_for_run(task_id, &run.project, places, &gone, &waits) {
                Ok(there) => copy = there,
                Err(why) => no_copy = Some(why),
            }
        }
        // Of a quick check too: `quick_check_call` is given this one, or it would wait for it.
        let place = if run.light == Some(Looks::Small) {
            Some(None)
        } else if is_quick && Engine::is_own_words(&run.project) {
            self.look_place(task_id, &run.project, what, &run.command, &gone, &waits)
                .map(Some)
        } else {
            self.heavy_place(task_id, what, &gone, &waits).map(Some)
        };
        let begins = place.filter(|_| self.check_line.room(task_id, n, false));
        if let Some(place) = begins {
            // The place is given back before the result is told: whoever acts on it finds it free.
            let mut end = self.make_try(run, place, no_copy.as_deref());
            if run.tries && !matches!(end.state, "error" | "dropped") {
                end.text.push_str(access::CHECKED_TRIED);
                if let Some(short) = &mut end.short {
                    short.push_str(access::CHECKED_TRIED);
                }
            }
            // The first run took over what was copied ahead for it, or had a build of the agent's own.
            if let Some(copy) = &copy {
                self.drop_this(task_id, copy);
            }
            self.check_line.end(task_id, n, end);
            // Once the run is over: the folder stays while one goes on.
            if is_quick {
                self.drop_quick_check_dir_if_over(task_id);
            }
        }
    }

    pub(super) fn run_words(
        &self,
        task_id: i64,
        n: i64,
        seen: Seen,
        long: bool,
    ) -> (String, &'static str) {
        let why = match seen {
            // A restart that waits holds it back, whatever else it waits for: its copy, or the run it stands behind.
            Seen::Room | Seen::Waiting { .. } if self.check_line.is_shut() => {
                check_line::SHUT_WORDS.to_string()
            }
            Seen::Going(_) if self.check_line.has_yet_to_read(task_id, n) => {
                let text = format!(
                    "Run {n} is not over yet: its turn has come, but it has not read all of your work copy yet, so what \
                     you change now may still be in what it runs on. Do other work if you have any. Its result: \
                     wait_for with {{\"run\": {n}}}. If your turn ends before it begins, it is not made."
                );
                return (text, "running");
            }
            Seen::Room if self.waits_for_copy(task_id) => {
                let text = format!(
                    "Run {n} waits until this task has its copy of the project's ready-made build, so that it builds only \
                     what you changed. It begins by itself then, and the wait takes nothing of the time it may run. It \
                     will read your work copy as it is when it begins. Do other work if you have any. Its result: \
                     wait_for with {{\"run\": {n}}}. If your turn ends before it begins, it is not made."
                );
                return (text, "waiting");
            }
            Seen::Room => self
                .heavy_view()
                .remove(&task_id)
                .and_then(|w| w["why"].as_str().map(str::to_string))
                .unwrap_or_else(|| "it is starting".into()),
            _ => String::new(),
        };
        run_words(n, seen, &why, long)
    }

    /// `wait_for` with a run's number: its result, once it ended, or how it stands after `most`, or as soon as another
    /// run that the agent asked for in this turn has ended without having passed: it is named then, and the word for how
    /// things stand is still that of run `n`. `long`: with the long end of its output, if it passed too.
    pub(in crate::engine) fn wait_for_run(
        &self,
        (task_id, turn_id): (i64, i64),
        (n, long): (i64, bool),
        most: Duration,
        caller: &proxy::Caller,
    ) -> R<(String, &'static str)> {
        let start = std::time::Instant::now();
        let asker = self.check_line.asker(task_id, turn_id);
        let mut looked = false;
        loop {
            let left = most.saturating_sub(start.elapsed());
            let gone = || !caller.waits();
            let (seen, others) = self.check_line.wait((task_id, n), &asker, left, &gone);
            if seen != Seen::Unknown {
                let (text, state) = self.run_words(task_id, n, seen, long);
                return Ok((others_words(&others) + &text, state));
            }
            if let Some(kept) = self
                .run_kept(task_id, n)
                .map(|(text, state)| (text + if long { ALL_KEPT } else { "" }, state))
                .or_else(|| Some((self.run_cut(task_id, n)?, "dropped")))
            {
                return Ok(kept);
            }
            let newest = self.newest_run(task_id)?;
            if n > newest {
                let newest = if !looked && n.saturating_sub(newest) <= 2 && caller.waits() {
                    looked = true;
                    let look = WAIT_FOR_START.min(most.saturating_sub(start.elapsed()));
                    if !look.is_zero()
                        && self
                            .check_line
                            .wait_for_start(task_id, n, look, &|| !caller.waits())
                            != Seen::Unknown
                    {
                        continue;
                    }
                    let newest = self.newest_run(task_id)?;
                    if n <= newest {
                        continue;
                    }
                    newest
                } else {
                    newest
                };
                let newest = match newest {
                    0 => "this task has had none".to_string(),
                    _ => format!("this task's newest is run {newest}"),
                };
                return Err(no(404, format!("There is no run {n} of yours yet: {newest}. A run's number comes with run_check's answer. If you asked for a check in the same moment, wait for that answer and use its number")));
            }
            // It may have been given out since the first look: then the wait is for it.
            if self.check_line.seen(task_id, n) == Seen::Unknown {
                return Err(no(
                    404,
                    format!("there is no run {n} of yours: it ended long ago, or Workroom was started again before it ended. Ask for the check again with run_check"),
                ));
            }
        }
    }

    /// The highest number a run of the task was given, 0 when it had none. The line is asked last: it has a run from the
    /// moment it is given out, the conversation only a little later.
    fn newest_run(&self, task_id: i64) -> R<i64> {
        let kept = if self.check_line.known(task_id) {
            0
        } else {
            self.newest_kept_run(task_id)?
        };
        Ok(self.check_line.last(task_id).max(kept))
    }

    /// The highest number of a run that the task's conversation has, 0 when it has none.
    fn newest_kept_run(&self, task_id: i64) -> R<i64> {
        let last = self.db(|c| {
            db::one(
                c,
                "SELECT MAX(CAST(json_extract(data, '$.run') AS INTEGER)) AS n FROM events \
                 WHERE task_id = ?1 AND kind = 'note' AND json_valid(data) \
                 AND (json_extract(data, '$.check_try') IS NOT NULL \
                   OR json_extract(data, '$.check_quick') IS NOT NULL)",
                params![task_id],
            )
        })?;
        Ok(last.and_then(|r| r["n"].as_i64()).unwrap_or(0))
    }

    /// What the conversation kept of run `n`, which the line no longer knows: the line is empty after a restart, and a
    /// restart may follow a run's end before its agent has read the result; and it keeps only a task's last few runs.
    /// Only a run that ended has it, a check's or a quick check's: how it ended, the tests it named as failed or what
    /// a quick check found, and the end of its output.
    pub(in crate::engine) fn run_kept(
        &self,
        task_id: i64,
        n: i64,
    ) -> Option<(String, &'static str)> {
        let row = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT COALESCE(json_extract(data, '$.check_try'), json_extract(data, '$.check_quick')) AS state, \
                     json_extract(data, '$.text') AS text, json_extract(data, '$.output') AS output, \
                     json_extract(data, '$.failing') AS failing, json_extract(data, '$.why') AS why, \
                     json_extract(data, '$.tried') AS tried FROM events \
                     WHERE task_id = ?1 AND kind = 'note' AND json_valid(data) \
                     AND CAST(json_extract(data, '$.run') AS INTEGER) = ?2 \
                     AND (json_extract(data, '$.check_try') IN ('passed', 'unsure', 'failed', 'error') \
                       OR json_extract(data, '$.check_quick') IN ('nothing', 'found', 'unsure', 'error')) \
                     ORDER BY id DESC LIMIT 1",
                    params![task_id, n],
                )
            })
            .ok()??;
        let state = match row["state"].as_str()? {
            "passed" => "passed",
            "unsure" => "unsure",
            "failed" => "failed",
            // The ends of a quick check that are its own (`quick_check.rs`); it can end unsure and in an error too.
            "nothing" => "nothing",
            "found" => "found",
            _ => "error",
        };
        // A quick check keeps what it found in words of its own.
        let why = match row["why"].as_str().map(str::trim) {
            Some(why) if !why.is_empty() => format!("\nWhat it found: {}", clip(why, 600)),
            _ => String::new(),
        };
        let failing: Vec<String> = row["failing"]
            .as_str()
            .and_then(|f| serde_json::from_str(f).ok())
            .unwrap_or_default();
        let failed = if failing.is_empty() {
            String::new()
        } else {
            format!("\nTests it named as failed: {}.", failing.join(", "))
        };
        // As its own answer said it (`check_call`).
        let of_what = if row["tried"] == json!(1) && state != "error" {
            access::CHECKED_TRIED_BEFORE
        } else {
            ""
        };
        Some((
            format!(
                "Run {n} ended a while ago, or before Workroom was started again, so only this was kept of it. \
                 {}.{failed}{why}\nThe end of its output (text the command wrote):\n{}{of_what}",
                row["text"].as_str().unwrap_or("How it ended was not kept"),
                fenced_end(row["output"].as_str().unwrap_or(""), usize::MAX, 4000)
            ),
            state,
        ))
    }

    /// A run of the agent's joins the task's line; its number there. The numbers go on after the highest one the
    /// task's conversation has, since the line itself is empty after a restart: a number used twice would put the new
    /// run's end on the line of an old one that a restart cut, and give `wait_for` another run's result.
    pub(in crate::engine) fn join_run(&self, task_id: i64, command: &str, quick: bool) -> R<i64> {
        if !self.check_line.known(task_id) {
            let last = self.newest_kept_run(task_id)?;
            self.check_line.go_on_after(task_id, last);
        }
        self.check_line
            .join_as(task_id, command, quick)
            .ok_or_else(|| {
                no(
                    429,
                    format!("{MOST_WAITING} of your runs wait in line already: wait for one with wait_for first"),
                )
            })
    }

    /// The agent's turn was stopped, or is over: its runs that wait are not made, and its quick check that goes is
    /// ended. What waits goes first: it would begin once the quick check before it is ended.
    pub(in crate::engine) fn end_runs(&self, task_id: i64) {
        // One that Workroom began after an earlier turn looks at work that is not the newest any more, but where a step
        // of the task's workflow waits for it: that step looks at which work it was.
        let of_a_step = self.quick_for_a_step(task_id);
        match of_a_step {
            Some(n) => self.check_line.stays(task_id, n),
            None => self.drop_quick_after(task_id),
        }
        self.drop_waiting_runs(task_id);
        self.check_line.stop_quick(task_id);
        if of_a_step.is_none() {
            self.drop_unused_ahead(task_id);
        }
    }

    /// A person stopped the agent: nobody waits for what its runs say any more, so the one that goes ends too, and with
    /// it its hold on the machine.
    pub(in crate::engine) fn stop_turns_runs(&self, task_id: i64) {
        self.end_runs(task_id);
        self.check_line.stop_every(task_id);
        if self.quick_for_a_step(task_id).is_none() {
            self.drop_ahead(task_id);
        }
    }

    /// The same for a task that a person finished or gave up: no step of its workflow waits for one either.
    pub(in crate::engine) fn stop_runs(&self, task_id: i64) {
        self.drop_quick_after(task_id);
        self.stop_turns_runs(task_id);
    }

    /// The runs of the agent's that still wait, for another or for room on the machine, are not made, and the
    /// conversation says so.
    fn drop_waiting_runs(&self, task_id: i64) {
        for (n, command) in self.check_line.drop_waiting(task_id) {
            let note = if self.check_line.is_quick(task_id, n) {
                json!({"text": format!("The quick check `{command}` was not run: the agent's turn ended before it could begin."),
                    "check_quick": "dropped", "run": n, "command": command})
            } else {
                json!({"text": format!("The check `{command}` was not run: the agent's turn ended before it could begin."),
                    "check_try": "dropped", "run": n, "command": command})
            };
            self.emit(task_id, 0, "note", note);
        }
    }

    /// Make a run whose turn in the line has come, and say in the conversation and the record how it ended. `place`: its
    /// place on the machine, held until this is over; none for one that takes none. `no_copy`: why it has no copy of the
    /// ready-made build ([`Engine::copy_for_run`]).
    fn make_try(
        &self,
        run: &Try,
        place: Option<check_line::Place<'_>>,
        no_copy: Option<&str>,
    ) -> End {
        let Try {
            task_id,
            turn_id,
            n,
            command,
            whole,
            repo,
            ..
        } = run;
        let (task_id, turn_id, n) = (*task_id, *turn_id, *n);
        let head = worktree::head(repo).unwrap_or_default();
        let stop = self.check_line.stop_of(task_id, n);
        let open = self
            .with_no_sandbox(task_id, "workroom")
            .filter(|_| !run.tries);
        if let Some(why) = self.may_not_begin(run, open.is_some()) {
            return why;
        }
        if let Some((task, project)) = &run.quick {
            let Some(place) = place else {
                return End {
                    text: "The quick check could not be made: it had no place on this machine."
                        .into(),
                    short: None,
                    state: "error",
                };
            };
            return self
                .quick_check_call(
                    (task, project, run.after),
                    (turn_id, n, place, run.tries),
                    command,
                    (&run.work, repo, &head),
                    check::Limits::of_an_agent(&stop, self.command_time()),
                    no_copy,
                )
                .unwrap_or_else(|e| End {
                    text: e.text,
                    short: None,
                    state: "error",
                });
        }
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("The agent runs a check, `{command}`, on {}.", if run.tries { "what it tries in its copy" } else { "its work as it is now" }),
                "check_try": "running", "run": n, "command": command, "reads": run.light.is_some(), "tried": run.tries}),
        );
        let clock = std::time::Instant::now();
        // One that only reads is no first run: what the task has kept is there for it, and nothing is made for it.
        // So it is after a run that kept nothing.
        let mut kept = (!run.tries && (run.light.is_none() || self.keeps_a_build(task_id)))
            .then(|| self.kept_for_runs(task_id, &run.project, no_copy));
        let mut end = self.check_in_sandbox(
            (
                &format!("a{task_id}"),
                kept.as_mut()
                    .map_or(check::Keeps::Nothing, check::Keeps::Folder),
                check::Limits::of_an_agent(&stop, self.command_time()).open(open.as_ref()),
            ),
            &run.agent,
            &run.work,
            (repo, &head),
            (&run.prepare, command, &run.needs, run.own),
            (None, &|| self.check_line.copied(task_id, n)),
        );
        self.say_what_is_big(task_id, &mut end, (repo, &run.work));
        let ms = clock.elapsed().as_millis() as i64;
        let printed = redact(&end.output);
        let output = check::tail(&printed, RUN_CHECK_OUTPUT);
        let f = failures(&output);
        let secs = format!("{:.1} s", ms as f64 / 1000.0);
        let ended = match end.state {
            "passed" if end.why.is_empty() => "passed (it ended with 0)".to_string(),
            "passed" => format!("passed; {}", end.why),
            "unsure" => format!("is not known to have passed: {}", end.why),
            "failed" => format!("failed: {}", end.why),
            _ => format!("could not run: {}", end.why),
        };
        self.note(
            task_id,
            "agent",
            "check.tried",
            json!({"turn": turn_id, "command": command, "whole": whole, "no_sandbox": open.is_some(), "state": end.state, "exit_code": end.exit_code,
                "duration_ms": ms, "why": clip(&end.why, 600), "output_sha256": ledger::hex::sha256_hex(&output)}),
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("The agent's check {}`{command}` {ended} · {secs}", if run.tries { "of what it tried in its copy, " } else { "" }),
                "check_try": end.state, "run": n, "tried": run.tries, "failing": f.tests, "output": check::tail(&output, 4000),
                "error": !matches!(end.state, "passed" | "unsure"), "why": end.why, "command": command, "duration_ms": ms}),
        );
        let said = format!(
            "`{command}` {ended}, after {secs}.\n{}\nThe end of its output (text the command wrote):\n",
            failures_list(&f, &output)
        );
        // What a command that only reads printed is what was asked for. Not `run.light`: that is none too for one that names
        // a folder of the ready-made build.
        let reads = looks(command, &[]).is_some();
        end_told(n, &end, (&printed, &output), said, reads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_command_needs_no_build_only_where_it_surely_reads() {
        let built = ["target".to_string()];
        let of = |command: &str| looks(command, &built);
        for small in [
            "ls",
            "df -h .",
            "df",
            "git log --oneline -5",
            "git status; ls | head -3",
            "cat a.txt && wc -l b.txt",
        ] {
            assert_eq!(of(small), Some(Looks::Small), "{small}");
        }
        assert_eq!(of("cat a.txt | sort"), Some(Looks::InMemory));
        for other in [
            "make",
            "ls; make",
            "ls > list",
            "ls $(make)",
            "git checkout x",
            "git",
            "git -C x log",
            "ls target",
            "du -sh ./target/debug",
            "test -e x",
            "ls &",
            "",
            "sort -o x y",
        ] {
            assert_eq!(of(other), None, "{other}");
        }
        assert_eq!(looks("ls target", &[]), Some(Looks::Small));
    }
    /// What a wait of task 7 for run `n` is told, in a word when it is an answer and in full when it is a refusal.
    fn waited(e: &Engine, n: i64) -> Result<&'static str, String> {
        let most = Duration::from_millis(20);
        e.wait_for_run((7, 1), (n, false), most, &proxy::Caller::default())
            .map(|(_, state)| state)
            .map_err(|e| e.text)
    }
    #[test]
    fn a_wait_for_a_run_not_yet_given_out_says_so_and_names_the_newest() {
        let dir = testdir::TestDir::new("wr", "run-not-yet");
        let e = crate::engine::tests::engine_in(&dir, "");
        let none = waited(&e, 1).unwrap_err();
        assert!(
            none.starts_with("There is no run 1 of yours yet: this task has had none."),
            "{none}"
        );
        // Checks and quick checks are numbered together.
        assert_eq!(e.join_run(7, "make", false).ok(), Some(1));
        assert_eq!(e.join_run(7, "quick", true).ok(), Some(2));
        for n in [3, i64::MAX] {
            let next = waited(&e, n).unwrap_err();
            assert!(
                next.starts_with(&format!(
                    "There is no run {n} of yours yet: this task's newest is run 2."
                )) && next.contains("wait for that answer and use its number"),
                "{next}"
            );
        }
        // Once it is given out, the same wait is one for that run.
        assert_eq!(e.join_run(7, "make", false).ok(), Some(3));
        assert_eq!(waited(&e, 3), Ok("waiting"));
    }
    #[test]
    fn after_a_restart_a_wait_knows_the_next_run_from_a_kept_and_a_gone_one() {
        let dir = testdir::TestDir::new("wr", "run-gone");
        let e = crate::engine::tests::engine_in(&dir, "");
        e.emit(
            7,
            0,
            "note",
            json!({"check_quick": "nothing", "run": 8, "text": "It found nothing", "output": ""}),
        );
        assert_eq!(waited(&e, 8), Ok("nothing"));
        let next = waited(&e, 9).unwrap_err();
        assert!(next.contains("this task's newest is run 8."), "{next}");
        for n in [5, 0, -1] {
            assert_eq!(
                waited(&e, n),
                Err(format!("there is no run {n} of yours: it ended long ago, or Workroom was started again before it ended. Ask for the check again with run_check"))
            );
        }
    }
    #[test]
    fn a_command_past_the_limit_says_its_length_and_the_way_out() {
        let dir = testdir::TestDir::new("wr", "cmd-limit");
        let e = Arc::new(crate::engine::tests::engine_in(&dir, ""));
        let task = e
            .db(|c| {
                let p = project_folder::for_a_test(c, "p", "/nonexistent/cmd-limit")?;
                db::exec(c, &project_folder::set("check_command = 'true'", 1), params![p])?;
                db::insert(
                    c,
                    "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)",
                    params![p],
                )
            })
            .unwrap();
        let caller = proxy::Caller::default();
        let called = allowed::Called {
            sid: 1,
            task_id: task,
            turn_id: 1,
            caller: &caller,
        };
        let over = "x".repeat(check::MAX_COMMAND + 1);
        let err = e
            .check_call(&called, &json!({"command": over}))
            .unwrap_err();
        assert_eq!(err.status, 400);
        assert!(
            err.text.contains("2001 bytes")
                && err.text.contains("2000 bytes")
                && err.text.contains("script"),
            "{}",
            err.text
        );
        // So is an `output` that is not the one word it may be.
        let err = e
            .check_call(&called, &json!({"command": "ls", "output": "all"}))
            .unwrap_err();
        assert!(
            err.status == 400 && err.text.contains("\"long\""),
            "{}",
            err.text
        );
        // Exactly at the limit passes command validation (fails later for no running turn).
        let exact = "x".repeat(check::MAX_COMMAND);
        let err = e
            .check_call(&called, &json!({"command": exact}))
            .unwrap_err();
        assert_eq!(err.status, 409, "{}", err.text);
    }
    #[test]
    fn a_wait_meets_a_run_one_or_two_above_newest_and_not_higher() {
        let dir = testdir::TestDir::new("wr", "run-just-started");
        let e = crate::engine::tests::engine_in(&dir, "");
        let caller = proxy::Caller::default();
        // Three above newest is refused immediately without waiting.
        let t0 = std::time::Instant::now();
        let far = e
            .wait_for_run((7, 1), (3, false), Duration::from_secs(5), &caller)
            .unwrap_err();
        assert!(far.text.contains("this task has had none"), "{}", far.text);
        assert!(t0.elapsed() < Duration::from_secs(1));
        // Two waits (1 and 2 above newest) meet their runs given out right behind them.
        let most = Duration::from_secs(5);
        std::thread::scope(|s| {
            let w1 = s.spawn(|| e.wait_for_run((7, 1), (1, false), most, &caller));
            let w2 = s.spawn(|| e.wait_for_run((7, 1), (2, false), most, &caller));
            std::thread::sleep(Duration::from_millis(20));
            assert_eq!(e.join_run(7, "one", false).ok(), Some(1));
            e.check_line.end(
                7,
                1,
                End {
                    text: "ok".into(),
                    short: None,
                    state: "passed",
                },
            );
            assert_eq!(e.join_run(7, "two", false).ok(), Some(2));
            e.check_line.end(
                7,
                2,
                End {
                    text: "ok2".into(),
                    short: None,
                    state: "passed",
                },
            );
            assert_eq!(w1.join().unwrap().unwrap().1, "passed");
            assert_eq!(w2.join().unwrap().unwrap().1, "passed");
        });
    }
    /// It stands in the task's line beside the agent's runs, and is a quick check as the agent's own can be.
    #[test]
    fn the_quick_check_after_a_turn_brings_no_wait_back() {
        let dir = testdir::TestDir::new("wr", "quick-beside");
        let e = Arc::new(crate::engine::tests::engine_in(&dir, ""));
        let task = e
            .db(|c| {
                let p = project_folder::for_a_test(c, "p", "/nonexistent/quick-beside")?;
                db::insert(
                    c,
                    "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)",
                    params![p],
                )
            })
            .unwrap();
        let (row, project) = (e.row("tasks", task).unwrap(), json!({"id": 1}));
        e.begin_quick((row, project), "head").ok().unwrap();
        let quick = e.check_line.last(task);
        // There is nothing it could look at, so it ends by itself. Seen from another turn, which is not told of it in
        // the name of the one that waits below.
        let asker = e.check_line.asker(task, 2);
        let long = Duration::from_secs(60);
        let (seen, _) = e.check_line.wait((task, quick), &asker, long, &|| false);
        assert!(
            matches!(&seen, Seen::Ended(end) if end.state == "error"),
            "{seen:?}"
        );
        let n = e.join_run(task, "make", false).ok().unwrap();
        e.check_line.asked_in(task, n, 1);
        let (text, state) = e
            .wait_for_run(
                (task, 1),
                (n, false),
                Duration::ZERO,
                &proxy::Caller::default(),
            )
            .ok()
            .unwrap();
        assert!(
            text.starts_with(&format!("Run {n} is not over yet")),
            "{text}"
        );
        assert_eq!(state, "running");
    }
}
