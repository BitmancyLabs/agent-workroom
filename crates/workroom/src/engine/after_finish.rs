//! After Finish: a command of the person's own, set on a project, that Workroom runs once a task of it is finished
//! (merged), such as a build and a restart of what the project runs (`make deploy`, `./scripts/release.sh`). Off for
//! every project until the person writes one.
//!
//! It is held to the rules for anything that runs outside the sandbox, as Push branch and Open draft PR are
//! (`publish.rs`):
//!
//! - **Set by the person only**, in the project's settings (`POST /api/projects/N/after-finish`), and written to the
//!   record (`project.after_finish`). An agent cannot reach the page's API, and no workflow action sets it.
//! - **Started by the person's Finish only**: nothing else runs it. Finish's confirm names it before anything is merged.
//! - **Run on this machine, outside the sandbox**, in the project folder, as the person: with bash, or sh where there
//!   is none (`shell.rs`), Workroom's own environment (but what would change how bash reads the command) and
//!   `WORKROOM_TASK`, `WORKROOM_BRANCH`, `WORKROOM_BASE`, `WORKROOM_MERGE_COMMIT` and `WORKROOM_PROJECT`. What it runs is the merged work, which the person read before pressing Finish: a Makefile an
//!   agent changed is run as changed. That is what running `make` in the project folder after a merge does too.
//! - **Written to the record** when it starts (`task.after_finish_start`) and when it ends (`task.after_finish`), with
//!   how it ended and the end of what it printed; the task's conversation says both. Every part of the command counts,
//!   not its last alone (`parts/`): one that ended with 0 while a part of it failed is said to have failed.
//!
//! A second command may run once for all that was finished together (`finish_command.rs`), under the same rules and by the
//! same way. It is given `WORKROOM_TASKS` (their numbers, with blanks between) and `WORKROOM_TITLES` (one a line) in
//! place of `WORKROOM_TASK` and `WORKROOM_BRANCH`, and what it says is said in the conversation of each of them. The
//! line of finished work waits for both.
//!
//! It outlives Workroom: a command that restarts Workroom itself (a deploy of a new version) is not cut off by that
//! restart. Where systemd's user manager is there it runs as a unit of its own (`systemd-run --user`), else as a
//! process group of its own. It writes what it prints and how it ended into a folder of Workroom's
//! (`after-finish/tN-TIME/`), and the Workroom that is running when it ends (the new one, after a restart) reads that
//! and says it. It is ended after a time limit ([`limit`]).

use super::*;

/// The longest command.
pub(super) const MAX_AFTER_FINISH: usize = 2000;
/// How long it may run for what it does itself.
const OWN_WORK: Duration = Duration::from_secs(3600);
/// How many restarts of Workroom it may wait for besides: its own, and that of another one's command which it has to
/// let go first.
const RESTARTS: u32 = 2;

/// How long each of those waits may take at least, whatever the settings say of a restart's own wait: the command also
/// waits for the other one's command to end, and it had an hour for each while a restart still waited for turns.
const EACH_WAIT: Duration = Duration::from_secs(3600);

/// How long it may run before it is ended: [`OWN_WORK`] and [`RESTARTS`] times the wait a restart has under the
/// settings (`restart.rs`), [`EACH_WAIT`] at least, so that a command that restarts Workroom is never ended for having
/// waited.
fn limit(wait_secs: u64) -> Duration {
    OWN_WORK + Duration::from_secs(wait_secs).max(EACH_WAIT) * RESTARTS
}
/// How much of what it printed the conversation and the record keep: the end of it.
const KEPT: usize = 4000;

/// The limit a run was started with, in seconds: the settings may say another by now. A run of an earlier version kept
/// none; it had [`OWN_WORK`].
fn limit_of(about: &Value) -> i64 {
    about["limit"].as_i64().unwrap_or(OWN_WORK.as_secs() as i64)
}

/// How the last run of a task's own command went.
pub(super) enum OwnRun {
    Runs,
    /// `at`: when it ended. `well`: nothing says that it failed.
    Ended {
        well: bool,
        at: i64,
    },
}

/// What a command runs for.
enum For<'a> {
    /// One finished task, of this branch.
    Task(i64, &'a str),
    /// All that was finished together (`finish_command.rs`).
    Group(&'a [i64]),
}

impl For<'_> {
    fn tasks(&self) -> Vec<i64> {
        match self {
            For::Task(id, _) => vec![*id],
            For::Group(ids) => ids.to_vec(),
        }
    }

    /// What the command is called in a conversation.
    fn step(&self) -> &'static str {
        step_words(matches!(self, For::Group(_)))
    }
}

fn step_words(group: bool) -> &'static str {
    if group {
        "own step for all that was finished together"
    } else {
        "own step after Finish"
    }
}

/// The project's own commands for after Finish: for each task, and once for all that was finished together.
pub(super) fn commands(project: &Value) -> Vec<&str> {
    ["after_finish", "after_group"]
        .iter()
        .map(|c| project[c].as_str().unwrap_or("").trim())
        .filter(|c| !c.is_empty())
        .collect()
}

/// The command a request sets, as it is kept.
pub(super) fn command_in(given: &Value) -> R<String> {
    let command = given
        .as_str()
        .ok_or_else(|| {
            no(
                400,
                "send {\"command\": \"...\"}; an empty command means none",
            )
        })?
        .trim()
        .to_string();
    if command.len() > MAX_AFTER_FINISH || command.contains('\0') {
        return Err(no(
            400,
            format!(
                "the command run after Finish is one shell command of at most {MAX_AFTER_FINISH} bytes"
            ),
        ));
    }
    Ok(command)
}

/// The shell lines that run the command and leave how it ended where Workroom looks. Everything it uses comes in
/// variables, so nothing of the command is quoted into it; the shell that runs the command (`shell::line`) is its
/// argument. That shell is not given the variables bash reads a file or its options from: sh took no notice of them,
/// and one the person exported for their terminal could fail the command.
const WRAPPER: &str = r#"run="$WORKROOM_AFTER_FINISH_RUN"
/usr/bin/timeout --kill-after=30 "$WORKROOM_AFTER_FINISH_LIMIT" /usr/bin/env -u BASH_ENV -u SHELLOPTS -u BASHOPTS "$1" -c "$WORKROOM_AFTER_FINISH" >"$run/log" 2>&1 </dev/null
echo $? >"$run/status.new" && mv "$run/status.new" "$run/status""#;

/// The variable that names the file where the command's shell says how each part of it ended (`parts/`). A Workroom
/// that starts later reads it with the mark kept beside it (`mark`).
const PARTS: &str = "WORKROOM_AFTER_FINISH_PARTS";

/// What failed in a command that ended with 0, or else what cannot be said of it, from the run's own folder.
fn parts_of(run: &Path, command: &str) -> Result<Option<String>, String> {
    let mark = std::fs::read_to_string(run.join("mark")).ok();
    let followed = shell::followed_before(command, mark);
    let mut sieve = followed.sieve();
    // Piece by piece: the command can write to that file too, as much as it likes.
    if let Ok(mut file) = std::fs::File::open(run.join("parts")) {
        let mut piece = [0u8; 8192];
        while let Ok(n @ 1..) = file.read(&mut piece) {
            sieve.pass(&piece[..n]);
        }
    }
    verdict::of_parts(&followed.judge(0, &sieve.end().1))
}

/// The variables of the person's environment a systemd unit is given: its manager's own may lack them.
const PASSED: [&str; 8] = [
    "PATH",
    "HOME",
    "USER",
    "LANG",
    "LC_ALL",
    "SSH_AUTH_SOCK",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
];

/// At a start of Workroom: a run whose end was said, or that never began, and whose end the last Workroom did not come to
/// keep. Without it the run would be taken to go on for ever.
fn keep_end(run: &Path) {
    let kept = run.join("result");
    if kept.exists() {
        return;
    }
    let read = |name: &str| std::fs::read_to_string(run.join(name)).unwrap_or_default();
    let about: Value = serde_json::from_str(&read("about.json")).unwrap_or_default();
    let command = about["command"].as_str().unwrap_or("");
    let well = read("status").trim() == "0" && matches!(parts_of(run, command), Ok(None));
    let how = if well { "done" } else { "failed" };
    let _ = crate::fsutil::write_atomic(&kept, how.as_bytes(), crate::fsutil::WriteOpts::default());
}

/// The task whose run has its folder and did not start, as Workroom was stopped in between, and whether that was today.
/// One that could not start was told of, and has its `result`.
fn never_began(run: &Path) -> Option<(i64, bool)> {
    let (task, time) = run
        .file_name()?
        .to_str()?
        .strip_prefix('t')?
        .split_once('-')?;
    let began: i64 = time.split('-').next()?.parse().ok()?;
    if run.join("result").exists() {
        return None;
    }
    Some((task.parse().ok()?, now() - began <= 24 * 60 * 60))
}

impl Engine {
    /// Set or clear a project's after-finish command. An empty command means none.
    pub fn set_after_finish(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(no(409, "a quick chat is never finished"));
        }
        let command = command_in(&body["command"])?;
        let waited_for = project.waits_for_each();
        let waits = match &body["next_waits"] {
            Value::Null => waited_for,
            given => given
                .as_bool()
                .ok_or_else(|| no(400, "next_waits: true or false"))?,
        };
        if !body["group"].is_null() {
            self.set_after_group(
                &project,
                &body["group"],
                &body["group_minutes"],
                &body["group_waits"],
            )?;
        }
        if project.after_finish == command && waited_for == waits {
            return self.row("projects", project_id);
        }
        let set = self.save_project_setting(
            project_id,
            &project_folder::set("after_finish = ?1, after_finish_waits = ?2", 3),
            params![
                command,
                if waits { "" } else { rows::NOT_WAITED_FOR },
                project_id
            ],
            "project.after_finish",
            json!({"project": project_id, "command": command, "next_waits": waits}),
        )?;
        if !command.is_empty() {
            self.combined_is_shown(&project)?;
        }
        if command.is_empty() || !waits {
            self.finish_waits_no_more(project_id, false)?;
        }
        Ok(set)
    }

    /// Start the project's after-finish command for a task just merged, when the project has one. Says so in the task's
    /// conversation; how it ended is said when it ends.
    pub(super) fn after_finish_start(&self, task: &Value, project: &Value, merged: &str) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let branch = task["branch"].as_str().unwrap_or("");
        let command = project["after_finish"].as_str().unwrap_or("").trim();
        let of = For::Task(task_id, branch);
        let _ = self.after_finish_launch(&of, command, project, merged, false);
    }

    /// Start the project's command for all that was finished together, for these tasks.
    pub(super) fn after_group_launch(
        &self,
        project: &Value,
        tasks: &[i64],
        again: bool,
    ) -> Result<PathBuf, String> {
        let command = project["after_group"].as_str().unwrap_or("").trim();
        let (dir, base) = (Path::new(project.folder()), project.base_branch());
        let tip = worktree::head_of(dir, base).unwrap_or_default();
        self.after_finish_launch(&For::Group(tasks), command, project, &tip, again)
    }

    /// The same again, by the person's hand: refused while anything the project waits for runs.
    pub(super) fn after_group_again(&self, project: &Value, tasks: &[i64]) -> R<Value> {
        if project["after_group"]
            .as_str()
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            return Err(no(
                409,
                "This project has no command for all that was finished together now. Set one in the project's settings, then run it again.",
            ));
        }
        let _alone = self.after_finish_free(project)?;
        // Where the line does not wait for it, there is one at a time all the same.
        if let Some(out) = self.finish_group_runs(project["id"].as_i64().unwrap_or(0))? {
            return Err(conflict(format!(
                "It runs now, for {}. Run it again when that has ended.",
                self.finish_named(&out.tasks)
            )));
        }
        let run = self
            .after_group_launch(project, tasks, true)
            .map_err(|why| no(500, why))?;
        Ok(json!({"ok": true, "run": run.to_string_lossy()}))
    }

    /// One command after Finish at a time: refused while another of the project's runs that the line waits for. Nothing
    /// goes into the project until what this gives is dropped.
    fn after_finish_free(&self, project: &Value) -> R<finish_line::Moving> {
        let project_id = project["id"].as_i64().unwrap_or(0);
        let alone = self.finish_alone(project_id)?;
        match self.finish_command(project_id)? {
            Some(out) if out.ended.is_none() => Err(conflict(format!(
                "Another step of this project still runs. {}. Run this one again when that has ended.",
                self.finish_command_words(&out)
            ))),
            _ => Ok(alone),
        }
    }

    /// Run the project's after-finish command again for a task finished before, with the merge its last Finish made
    /// (from the record): for a run that failed, once the person fixed what made it fail. The project's command as it
    /// is now is the one run. Refused while a run of the task has not ended yet.
    /// With `{"group": true}` it is the command for all that was finished together, for those it last ran for with this
    /// task.
    pub fn after_finish_again(&self, task_id: i64, body: &Value) -> R<Value> {
        let task = self.task(task_id)?;
        let project_id = task.project_id;
        let project = self.row("projects", project_id)?;
        if body["group"] == true {
            let said = self.db(|c| {
                db::one(
                    c,
                    "SELECT json_extract(data, '$.group') AS tasks FROM events WHERE task_id = ?1 AND kind = 'note' \
                     AND json_valid(data) AND json_extract(data, '$.group') IS NOT NULL ORDER BY id DESC LIMIT 1",
                    params![task_id],
                )
            })?;
            let tasks: Vec<i64> = said
                .and_then(|r| serde_json::from_str(r["tasks"].as_str()?).ok())
                .ok_or_else(|| {
                    conflict("The step for all that was finished together never ran for this task.")
                })?;
            return self.after_group_again(&project, &tasks);
        }
        if project["after_finish"]
            .as_str()
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            return Err(no(
                409,
                "This project has no command for after Finish now. Set one in the project's settings, then run it again.",
            ));
        }
        // It starts by itself yet.
        self.finish_not_owed(task_id)?;
        if let Some(run) = self.after_finish_running(task_id) {
            return Err(no(
                409,
                format!(
                    "The command for after Finish of this task is still running; it prints to {}. Run it again once it ended.",
                    run.join("log").display()
                ),
            ));
        }
        let _alone = self.after_finish_free(&project)?;
        let entries = self.record_entries(Some(task_id), None, usize::MAX)?;
        let last = entries["entries"]
            .as_array()
            .and_then(|l| l.iter().rev().find(|e| e["action"] == "task.merge"))
            .cloned();
        let Some(merge) = last else {
            return Err(no(
                409,
                "This task was never finished, so there is no merge to run the command for after Finish on.",
            ));
        };
        let merged = merge["detail"]["merge_commit"].as_str().unwrap_or("");
        let branch = merge["detail"]["branch"].as_str().unwrap_or("");
        if merged.is_empty() {
            return Err(no(
                409,
                "The record of this task's Finish names no merge commit.",
            ));
        }
        let command = project["after_finish"].as_str().unwrap_or("").trim();
        let run = self
            .after_finish_launch(&For::Task(task_id, branch), command, &project, merged, true)
            .map_err(|why| no(500, why))?;
        Ok(json!({"ok": true, "run": run.to_string_lossy(), "merge_commit": merged}))
    }

    /// The runs of every project's commands that have not been said to have ended yet, each its folder. Read from the
    /// disk alone: it waits for no line and holds none.
    pub(super) fn after_finish_runs(&self) -> impl Iterator<Item = PathBuf> {
        std::fs::read_dir(self.home.join("after-finish"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|run| run.join("about.json").is_file() && !run.join("told").exists())
    }

    /// A run of this task's command that has not been said to have ended yet.
    fn after_finish_running(&self, task_id: i64) -> Option<PathBuf> {
        let prefix = format!("t{task_id}-");
        self.after_finish_runs().find(|run| {
            run.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix))
        })
    }

    /// The last run of this task's command that began at `since` or later: its folder (`tN-TIME`, `tN-TIME-1`) says
    /// when.
    pub(super) fn after_finish_last(&self, task_id: i64, since: i64) -> Option<PathBuf> {
        let prefix = format!("t{task_id}-");
        std::fs::read_dir(self.home.join("after-finish"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let mut parts = name.strip_prefix(&prefix)?.split('-');
                let time: i64 = parts.next()?.parse().ok()?;
                let nth: i64 = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                (time >= since).then(|| ((time, nth), e.path()))
            })
            .max_by_key(|(when, _)| *when)
            .map(|(_, run)| run)
    }

    /// Whether a run of this task's command began at `since` or later.
    pub(super) fn after_finish_began(&self, task_id: i64, since: i64) -> bool {
        self.after_finish_last(task_id, since).is_some()
    }

    /// How the last run of this task's command that began at `since` or later went; None where there is none.
    pub(super) fn after_finish_end_of(&self, task_id: i64, since: i64) -> Option<OwnRun> {
        let run = self.after_finish_last(task_id, since)?;
        let kept = run.join("result");
        let Ok(result) = std::fs::read_to_string(&kept) else {
            return Some(OwnRun::Runs);
        };
        let at = std::fs::metadata(&kept)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |t| i64::try_from(t.as_secs()).unwrap_or(0));
        Some(OwnRun::Ended {
            // One that cannot be judged ended with 0, and would end so each time.
            well: matches!(result.trim(), "done" | "unsure"),
            at,
        })
    }

    fn after_finish_launch(
        &self,
        of: &For,
        command: &str,
        project: &Value,
        merged: &str,
        again: bool,
    ) -> Result<PathBuf, String> {
        let tasks = of.tasks();
        if command.is_empty() || tasks.is_empty() || tasks.contains(&0) {
            return Err("no command for after Finish".into());
        }
        let project_id = project["id"].as_i64().unwrap_or(0);
        let group = matches!(of, For::Group(_));
        let dir = PathBuf::from(project.folder());
        let started = now();
        let agents = self.agents();
        let limit = limit(agents.restart_wait_secs).as_secs();
        // A folder of its own for each run, also for two in the same second (a run again right after one that failed
        // at once): a second run in the first's folder would find its ending there and never say its own.
        let runs = self.home.join("after-finish");
        let whose = match of {
            For::Task(id, _) => format!("t{id}"),
            For::Group(_) => format!("p{project_id}"),
        };
        let run = (0..100)
            .map(|n| match n {
                0 => runs.join(format!("{whose}-{started}")),
                n => runs.join(format!("{whose}-{started}-{n}")),
            })
            .find(|p| !p.exists())
            .unwrap_or_else(|| runs.join(format!("{whose}-{started}-{}", std::process::id())));
        let made = crate::fsutil::private_dir(&run);
        // Kept before it starts, so that nothing goes in beside it.
        let kept = if group || project["after_finish_waits"] != rows::NOT_WAITED_FOR {
            self.finish_waits_for(project_id, group, &tasks, &run)
        } else {
            Ok(())
        };
        if let (true, Err(why)) = (group, &kept) {
            // Nothing is lost, and nothing to tell: it is still to run for them, and is tried when the line is next
            // looked at.
            let _ = std::fs::remove_dir_all(&run);
            return Err(why.clone());
        }
        let began = made
            .and(kept)
            .and_then(|()| {
                std::fs::write(
                    run.join("about.json"),
                    json!({"task": tasks[0], "tasks": tasks, "group": group, "command": command, "started": started, "limit": limit, people::FIELD: people::at_hand()}).to_string(),
                )
                .map_err(|e| format!("cannot write in {}: {e}", run.display()))
            })
            .and_then(|()| {
                let (followed, shell, line) = shell::followed_to(command, PARTS);
                if let Some(mark) = followed.mark() {
                    std::fs::write(run.join("mark"), mark)
                        .map_err(|e| format!("cannot write in {}: {e}", run.display()))?;
                }
                let mut vars = match of {
                    For::Task(id, branch) => vec![
                        ("WORKROOM_TASK", self.told_in(*id).to_string()),
                        ("WORKROOM_BRANCH", branch.to_string()),
                    ],
                    For::Group(ids) => {
                        let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
                        vec![
                            ("WORKROOM_TASKS", ids.join(" ")),
                            ("WORKROOM_TITLES", self.titles_of(&tasks)),
                        ]
                    }
                };
                vars.extend([
                    ("WORKROOM_BASE", project.base_branch().to_string()),
                    ("WORKROOM_MERGE_COMMIT", merged.to_string()),
                    ("WORKROOM_PROJECT", dir.to_string_lossy().into_owned()),
                    ("WORKROOM_AFTER_FINISH", line),
                    (
                        "WORKROOM_AFTER_FINISH_RUN",
                        run.to_string_lossy().into_owned(),
                    ),
                    ("WORKROOM_AFTER_FINISH_LIMIT", limit.to_string()),
                    (PARTS, run.join("parts").to_string_lossy().into_owned()),
                ]);
                launch(&dir, &run, shell, &vars)
            });
        match began {
            Ok(how) => {
                let detail = json!({"command": command, "dir": dir.to_string_lossy(), "run": run.to_string_lossy(), "how": how, "again": again, "merge_commit": merged});
                self.after_finish_noted(&tasks, group, true, detail);
                let first = if again {
                    format!(
                        "Running this project's {} again, on the merge {}",
                        of.step(),
                        &merged[..merged.len().min(10)]
                    )
                } else {
                    format!("Running this project's {}", of.step())
                };
                self.after_finish_tell(
                    &tasks,
                    group,
                    json!({"text": format!("{first}: `{command}`. You set it in the project's settings (After Finish); it runs in the project folder on this machine, outside the sandbox, and this conversation says when it ends. Until then what it prints goes to {}.", run.join("log").display()),
                        "after_finish": "started", "project": project["id"]}),
                );
                if let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) {
                    let watched = run.clone();
                    std::thread::spawn(move || me.after_finish_watch(watched));
                }
                Ok(run)
            }
            Err(why) => {
                let detail = json!({"command": command, "dir": dir.to_string_lossy(), "result": "not started", "why": why});
                self.after_finish_noted(&tasks, group, false, detail);
                self.after_finish_tell(
                    &tasks,
                    group,
                    json!({"text": format!("This project's {} could not start: {why}", of.step()), "warn": true, "after_finish": "failed"}),
                );
                self.finish_command_ended(&run, "failed");
                Err(why)
            }
        }
    }

    /// Workroom was stopped when it was about to start a run for these tasks.
    pub(super) fn after_finish_never_began(&self, tasks: &[i64], group: bool) {
        let Some(first) = tasks.first() else {
            return;
        };
        let why = "Workroom was stopped just before it";
        eprintln!(
            "workroom: the {} of task {first} did not start: {why}",
            step_words(group)
        );
        // Who pressed Finish went with the run's own note: it is said for the person whose task it is.
        people::by(&self.person_of_task(*first), || {
            self.after_finish_noted(
                tasks,
                group,
                false,
                json!({"result": "not started", "why": why}),
            );
        });
        self.after_finish_tell(
            tasks,
            group,
            json!({"text": format!("This project's {} did not start: {why}. Run it again.", step_words(group)), "warn": true, "after_finish": "failed"}),
        );
    }

    /// A task's own command was left out, for the reason `words` says: the person can have it run.
    pub(super) fn after_finish_not_run(&self, task_id: i64, words: &str) {
        let note = json!({"text": words, "warn": true, "after_finish": "failed"});
        self.after_finish_tell(&[task_id], false, note);
    }

    /// The titles of these tasks, one a line.
    fn titles_of(&self, tasks: &[i64]) -> String {
        let title = |id: &i64| {
            let task = self.row("tasks", *id).unwrap_or(Value::Null);
            subject_line(task["title"].as_str().unwrap_or(""), 200)
        };
        tasks.iter().map(title).collect::<Vec<_>>().join("\n")
    }

    /// The record's entry of a run: of the task it is for, or of the project where it is for several.
    fn after_finish_noted(&self, tasks: &[i64], group: bool, starts: bool, mut detail: Value) {
        if !group {
            let action = if starts {
                "task.after_finish_start"
            } else {
                "task.after_finish"
            };
            return self.note(tasks[0], "person", action, detail);
        }
        let project = self
            .row("tasks", tasks[0])
            .map_or(0, |t| t["project_id"].as_i64().unwrap_or(0));
        detail["tasks"] = json!(tasks);
        let action = if starts {
            "project.after_group_start"
        } else {
            "project.after_group_end"
        };
        self.happened("person", action, &format!("project/{project}"), detail);
    }

    /// Say it in the conversation of each task it is for.
    fn after_finish_tell(&self, tasks: &[i64], group: bool, mut note: Value) {
        if group {
            note["group"] = json!(tasks);
        }
        for task in tasks {
            let told_in = self.told_in(*task);
            let mut note = note.clone();
            if told_in != *task {
                // Several projects have such a step: whose this is is said.
                let name = self
                    .row("tasks", *task)
                    .and_then(|t| self.project(t["project_id"].as_i64().unwrap_or(0)))
                    .map(|p| p.name)
                    .unwrap_or_default();
                for key in ["text", "summary"] {
                    if let Some(said) = note[key].as_str() {
                        note[key] = json!(format!("In the project {name}: {said}"));
                    }
                }
            }
            self.emit(told_in, 0, "note", note);
        }
    }

    /// After a start of Workroom: watch every run that has not been said yet. One that ended while no Workroom ran
    /// (a command that restarted Workroom) is said now.
    pub(super) fn after_finish_resume(self: &Arc<Self>) {
        self.finish_commands_resume();
        let Ok(list) = std::fs::read_dir(self.home.join("after-finish")) else {
            return;
        };
        for entry in list.flatten() {
            let run = entry.path();
            if !run.is_dir() {
                continue;
            }
            if run.join("told").exists() {
                keep_end(&run);
                continue;
            }
            if run.join("about.json").is_file() {
                let me = self.clone();
                std::thread::spawn(move || me.after_finish_watch(run));
            } else if let Some((task, today)) = never_began(&run) {
                // One that nothing waits for has no row that would tell of it (`finish_commands_resume`). One of days ago
                // is told of where the command for several still comes for its task.
                if (today || self.finish_group_waits_for(task, &run))
                    && std::fs::write(run.join("told"), "").is_ok()
                {
                    keep_end(&run);
                    self.after_finish_never_began(&[task], false);
                }
            }
        }
    }

    /// Wait for a run to end, then say how it ended. A run that wrote no ending well past its time limit (the machine
    /// went down under it) is said as such.
    fn after_finish_watch(self: Arc<Self>, run: PathBuf) {
        let about: Value = std::fs::read_to_string(run.join("about.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let started = about["started"].as_i64().unwrap_or_else(now);
        let give_up = started + limit_of(&about) + 120;
        loop {
            if run.join("status").is_file() || now() > give_up {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let whose = about[people::FIELD].as_str().unwrap_or("");
        people::by(whose, || self.after_finish_end(&run, &about));
    }

    fn after_finish_end(&self, run: &Path, about: &Value) {
        // Said once: the first to get here says it.
        if std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(run.join("told"))
            .is_err()
        {
            return;
        }
        let task_id = about["task"].as_i64().unwrap_or(0);
        // A run of an older Workroom names its one task only.
        let tasks: Vec<i64> = serde_json::from_value(about["tasks"].clone())
            .ok()
            .filter(|t: &Vec<i64>| !t.is_empty())
            .unwrap_or_else(|| vec![task_id]);
        let group = about["group"] == true;
        let own = step_words(group);
        let step = own.trim_start_matches("own ");
        let command = about["command"].as_str().unwrap_or("");
        let seconds = now() - about["started"].as_i64().unwrap_or_else(now);
        let code: Option<i32> = std::fs::read_to_string(run.join("status"))
            .ok()
            .and_then(|t| t.trim().parse().ok());
        let said = std::fs::read(run.join("log"))
            .map(|b| shell::without_ours(&String::from_utf8_lossy(&b)))
            .unwrap_or_default();
        let said = clip_ends(&redact(said.trim()), KEPT);
        let took = took_words(seconds);
        let parts = match code {
            Some(0) => parts_of(run, command),
            _ => Ok(None),
        };
        let (result, text, warn) = match code {
            Some(0) => match &parts {
                Ok(None) => (
                    "done",
                    format!("This project's {own} ended well (0), in {took}: `{command}`."),
                    false,
                ),
                Ok(Some(why)) => (
                    "unsure",
                    format!("This project's {own}, `{command}`, is not known to have gone well, after {took}: {why}."),
                    true,
                ),
                Err(why) => (
                    "failed",
                    format!("Finish merged the work here, but a part of the project's {step}, `{command}`, failed after {took}: {why}{}.", verdict::MAY_FAIL),
                    true,
                ),
            },
            Some(124) | Some(137) => (
                "failed",
                format!(
                    "This project's {own} ran longer than {} minutes and was ended: `{command}`.",
                    limit_of(about) / 60
                ),
                true,
            ),
            Some(n) => (
                "failed",
                format!("Finish merged the work here, but the project's {step}, `{command}`, failed after {took} (exit code {n})."),
                true,
            ),
            None => (
                "unknown",
                format!("This project's {own} wrote no ending (it was stopped, or the machine went down while it ran): `{command}`."),
                true,
            ),
        };
        // What a reader needs from what it printed: the pull requests it names, and its last line, which is where a
        // command usually says why it stopped. The whole of it stays below, for the page to fold.
        let pulls = pull_requests(&said);
        let mut summary = text.clone();
        if let Some(url) = pulls.last() {
            summary.push_str(&format!(" It opened or named the pull request {url}."));
        }
        if result != "done" {
            if let Some(last) = last_words(&said) {
                summary.push_str(&format!(" It said last: {last}."));
            }
            summary.push_str(if result == "unsure" {
                " What it printed is below: look whether it did what you wanted. Press Run it again if it did not."
            } else if pulls.is_empty() {
                " What it printed is below. Once what made it fail is fixed, press Run it again."
            } else {
                " The pull request says which of its checks failed. Once that is fixed, press Run it again."
            });
        }
        let detail = json!({"command": command, "run": run.to_string_lossy(), "result": result, "exit_code": code, "seconds": seconds, "output": said,
            "why": parts.unwrap_or_else(Some)});
        self.after_finish_noted(&tasks, group, false, detail);
        let text = if said.is_empty() {
            text
        } else {
            format!("{text}\nWhat it printed last:\n{said}")
        };
        // A push or pull request GitHub refused for want of access: say so in plain words, and how to fix it.
        let hint = if result == "failed" {
            push_refused::explain(&said, "press Run it again")
        } else {
            None
        };
        let text = match &hint {
            Some(h) => format!("{text}\n{h}"),
            None => text,
        };
        let project_id = self
            .row("tasks", task_id)
            .ok()
            .and_then(|t| t["project_id"].as_i64());
        self.after_finish_tell(
            &tasks,
            group,
            json!({"text": text, "warn": warn, "after_finish": result, "hint": hint, "summary": summary, "output": said,
                "pulls": pulls, "project": project_id}),
        );
        // Last: what goes in next goes in after all of it is said.
        self.finish_command_ended(run, result);
        self.look_online_after(tasks);
    }
}

/// How long a run took, in words a reader takes in at once: seconds under two minutes, else minutes.
pub(super) fn took_words(seconds: i64) -> String {
    if seconds < 120 {
        format!("{seconds} s")
    } else {
        format!("{} minutes", (seconds + 30) / 60)
    }
}

/// The pull requests' addresses in what a command printed, in order, each once.
fn pull_requests(said: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in said.split(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | ';' | ',')
    }) {
        let word = word.trim_end_matches(['.', ':']);
        let Some(rest) = word.strip_prefix("https://") else {
            continue;
        };
        let parts: Vec<&str> = rest.split('/').collect();
        let is_pull = parts.len() == 5
            && parts[3] == "pull"
            && !parts[4].is_empty()
            && parts[4].bytes().all(|b| b.is_ascii_digit())
            && parts[..3].iter().all(|p| !p.is_empty());
        if is_pull && !out.iter().any(|o| o == word) {
            out.push(word.to_string());
        }
    }
    out
}

/// The last line of what a command printed that says something, shortened: `None` when it printed nothing.
fn last_words(said: &str) -> Option<String> {
    let line = said.lines().rev().map(str::trim).find(|l| !l.is_empty())?;
    let line = line.trim_end_matches('.');
    Some(if line.chars().count() > 200 {
        format!("{}…", line.chars().take(200).collect::<String>())
    } else {
        line.to_string()
    })
}

/// Start the wrapper outside Workroom's own process tree, and say how: as a systemd unit of its own where the user
/// manager is there, else as a process group of its own.
fn launch(dir: &Path, run: &Path, shell: &str, vars: &[(&str, String)]) -> Result<String, String> {
    use std::os::unix::process::CommandExt;
    if !dir.is_dir() {
        return Err(format!("the project folder {} is not there", dir.display()));
    }
    let systemd_run = Path::new(fence::bwrap::SYSTEMD_RUN);
    if systemd_run.exists() && std::env::var_os("XDG_RUNTIME_DIR").is_some() {
        // Named after its run's folder (t7-1797625976, t7-1797625976-1), which is the run's own.
        let unit = format!(
            "workroom-after-finish-{}",
            run.file_name().and_then(|n| n.to_str()).unwrap_or("run")
        );
        let mut c = Command::new(systemd_run);
        c.args(["--user", "--collect", "--quiet", "--no-ask-password"])
            .arg(format!("--unit={unit}"))
            .arg(format!("--working-directory={}", dir.display()));
        for name in PASSED {
            if let Ok(v) = std::env::var(name) {
                c.arg(format!("--setenv={name}={v}"));
            }
        }
        for (name, value) in vars {
            c.arg(format!("--setenv={name}={value}"));
        }
        c.args(["/bin/sh", "-c", WRAPPER, "after-finish", shell])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if let Ok(out) = c.output() {
            if out.status.success() {
                return Ok(format!("systemd unit {unit}.service"));
            }
            let _ = std::fs::write(
                run.join("systemd-run.txt"),
                String::from_utf8_lossy(&out.stderr).as_bytes(),
            );
        }
    }
    let mut child = Command::new("/bin/sh")
        .args(["-c", WRAPPER, "after-finish", shell])
        .current_dir(dir)
        .envs(vars.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("/bin/sh could not start: {e}"))?;
    let pid = child.id();
    // Waited for here, so it leaves no zombie; how it ended is read from its folder, not from here.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(format!("process group {pid}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_may_wait_for_two_of_the_longest_restarts_and_still_do_its_own_work() {
        let minutes = |wait: u64| limit(wait * 60).as_secs() / 60;
        assert_eq!(minutes(10), 180, "as the settings are by default");
        assert_eq!(minutes(0), 180, "with no wait for a restart");
        assert_eq!(minutes(90), 240, "a longer wait than an hour");
        assert_eq!(limit_of(&json!({"limit": 10_800})), 10_800);
        assert_eq!(
            limit_of(&json!({})),
            3600,
            "a run an earlier version started"
        );
    }

    #[test]
    fn the_command_is_not_given_what_the_person_set_for_their_own_bash() {
        let run = testdir::TestDir::new("workroom-after-finish", "own-bash");
        let own = run.path().join("own.sh");
        std::fs::write(&own, "echo sourced; exit 9\n").unwrap();
        let (shell, line) = shell::line("echo /no-such-file*; echo \"ran$not_set\"; exit 3");
        let ended = Command::new("/bin/sh")
            .args(["-c", WRAPPER, "after-finish", shell])
            .env("WORKROOM_AFTER_FINISH_RUN", run.path())
            .env("WORKROOM_AFTER_FINISH_LIMIT", "20")
            .env("WORKROOM_AFTER_FINISH", line)
            .env("BASH_ENV", &own)
            .env("BASHOPTS", "failglob")
            .env("SHELLOPTS", "nounset")
            .status()
            .unwrap();
        assert!(ended.success());
        let read = |name: &str| std::fs::read_to_string(run.path().join(name)).unwrap();
        assert_eq!(read("log"), "/no-such-file*\nran\n");
        assert_eq!(read("status").trim(), "3");
    }

    #[test]
    fn how_its_parts_ended_is_read_from_the_runs_own_folder() {
        let end = |name: &str, command: &str| {
            let run = testdir::TestDir::new("workroom-after-finish", name);
            let (followed, shell, line) = shell::followed_to(command, PARTS);
            if let Some(mark) = followed.mark() {
                std::fs::write(run.path().join("mark"), mark).unwrap();
            }
            let ended = Command::new("/bin/sh")
                .args(["-c", WRAPPER, "after-finish", shell])
                .env("WORKROOM_AFTER_FINISH_RUN", run.path())
                .env("WORKROOM_AFTER_FINISH_LIMIT", "20")
                .env("WORKROOM_AFTER_FINISH", line)
                .env(PARTS, run.path().join("parts"))
                .status()
                .unwrap();
            assert!(ended.success());
            let read = |name: &str| std::fs::read_to_string(run.path().join(name)).unwrap();
            assert_eq!(read("status").trim(), "0");
            // What is printed is the command's own, with nothing of bash's in it.
            assert_eq!(read("log"), "sent\n");
            parts_of(run.path(), command)
        };
        let hidden = end("parts-hidden", "sh -c 'echo sent; exit 4' | tail -5").unwrap_err();
        assert!(hidden.contains("ended with 4"), "{hidden}");
        assert_eq!(end("parts-well", "true; echo sent | cat"), Ok(None));
        assert_eq!(end("parts-one", "echo sent"), Ok(None));
        let half = end("parts-half", "sh -c 'exit 3' & echo sent").unwrap();
        assert!(half.is_some_and(|w| w.contains("not known")));
    }

    #[test]
    fn a_file_of_ends_that_the_command_fills_is_no_pass() {
        let run = testdir::TestDir::new("workroom-after-finish", "parts-filled");
        std::fs::write(run.path().join("mark"), "aa").unwrap();
        let line = "\u{1e}aa\u{1f}X\u{1f}7\u{1f}0\u{1f}0\u{1f}\u{1d}\u{1f}";
        std::fs::write(run.path().join("parts"), line.repeat(200_000)).unwrap();
        let end = parts_of(run.path(), "true; echo sent").unwrap();
        assert!(end.is_some_and(|w| w.contains("more commands than Workroom follows")));
    }

    #[test]
    fn the_pull_requests_and_last_words_of_what_it_printed_are_found() {
        let said = "pushing the task's work\nopened https://github.com/acme/app/pull/351; waiting for green CI\n\
                    see https://github.com/acme/app/pull/351.\nPR 351: checks failed: page\n\n";
        assert_eq!(
            pull_requests(said),
            ["https://github.com/acme/app/pull/351"]
        );
        assert_eq!(
            last_words(said).as_deref(),
            Some("PR 351: checks failed: page")
        );
        assert!(
            pull_requests("https://github.com/acme/app/pulls and https://x/y/z/pull/").is_empty()
        );
        assert_eq!(last_words("  \n"), None);
        assert_eq!(took_words(45), "45 s");
        assert_eq!(took_words(358), "6 minutes");
    }
}
