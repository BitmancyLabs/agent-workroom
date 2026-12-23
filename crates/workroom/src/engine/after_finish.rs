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

/// How long it may run before it is ended: [`OWN_WORK`] and [`RESTARTS`] of the longest wait a restart can have under
/// the settings (`restart.rs`), so that a command that restarts Workroom is never ended for having waited.
fn limit(wait_secs: u64, longer_secs: u64) -> Duration {
    let longest = wait_secs.max(longer_secs);
    OWN_WORK + Duration::from_secs(longest) * RESTARTS
}
/// How much of what it printed the conversation and the record keep: the end of it.
const KEPT: usize = 4000;

/// The limit a run was started with, in seconds: the settings may say another by now. A run of an earlier version kept
/// none; it had [`OWN_WORK`].
fn limit_of(about: &Value) -> i64 {
    about["limit"].as_i64().unwrap_or(OWN_WORK.as_secs() as i64)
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

impl Engine {
    /// Set or clear a project's after-finish command. An empty command means none.
    pub fn set_after_finish(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(no(409, "a quick chat is never finished"));
        }
        let command = body["command"]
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
        if project.after_finish == command {
            return self.row("projects", project_id);
        }
        self.save_project_setting(
            project_id,
            "UPDATE projects SET after_finish = ?1 WHERE id = ?2",
            params![command, project_id],
            "project.after_finish",
            json!({"project": project_id, "command": command}),
        )
    }

    /// Start the project's after-finish command for a task just merged, when the project has one. Says so in the task's
    /// conversation; how it ended is said when it ends.
    pub(super) fn after_finish_start(&self, task: &Value, project: &Value, merged: &str) {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let branch = task["branch"].as_str().unwrap_or("");
        let _ = self.after_finish_launch(task_id, branch, project, merged, false);
    }

    /// Run the project's after-finish command again for a task finished before, with the merge its last Finish made
    /// (from the record): for a run that failed, once the person fixed what made it fail. The project's command as it
    /// is now is the one run. Refused while a run of the task has not ended yet.
    pub fn after_finish_again(&self, task_id: i64) -> R<Value> {
        let task = self.task(task_id)?;
        let project_id = task.project_id;
        let project = self.row("projects", project_id)?;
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
        if let Some(run) = self.after_finish_running(task_id) {
            return Err(no(
                409,
                format!(
                    "The command for after Finish of this task is still running; it prints to {}. Run it again once it ended.",
                    run.join("log").display()
                ),
            ));
        }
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
        let run = self
            .after_finish_launch(task_id, branch, &project, merged, true)
            .map_err(|why| no(500, why))?;
        Ok(json!({"ok": true, "run": run.to_string_lossy(), "merge_commit": merged}))
    }

    /// A run of this task's command that has not been said to have ended yet.
    fn after_finish_running(&self, task_id: i64) -> Option<PathBuf> {
        let prefix = format!("t{task_id}-");
        std::fs::read_dir(self.home.join("after-finish"))
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|run| {
                run.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix))
                    && run.join("about.json").is_file()
                    && !run.join("told").exists()
            })
    }

    /// Whether a run of this task's command began at `since` or later: its folder (`tN-TIME`) says when.
    pub(super) fn after_finish_began(&self, task_id: i64, since: i64) -> bool {
        let prefix = format!("t{task_id}-");
        std::fs::read_dir(self.home.join("after-finish"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let time = name.strip_prefix(&prefix)?.split('-').next()?.to_string();
                time.parse::<i64>().ok()
            })
            .any(|began| began >= since)
    }

    fn after_finish_launch(
        &self,
        task_id: i64,
        branch: &str,
        project: &Value,
        merged: &str,
        again: bool,
    ) -> Result<PathBuf, String> {
        let command = project["after_finish"].as_str().unwrap_or("").trim();
        if command.is_empty() || task_id == 0 {
            return Err("no command for after Finish".into());
        }
        let dir = PathBuf::from(project.folder());
        let started = now();
        let agents = self.agents();
        let limit = limit(agents.restart_wait_secs, agents.restart_longer_secs).as_secs();
        // A folder of its own for each run, also for two in the same second (a run again right after one that failed
        // at once): a second run in the first's folder would find its ending there and never say its own.
        let runs = self.home.join("after-finish");
        let run = (0..100)
            .map(|n| match n {
                0 => runs.join(format!("t{task_id}-{started}")),
                n => runs.join(format!("t{task_id}-{started}-{n}")),
            })
            .find(|p| !p.exists())
            .unwrap_or_else(|| runs.join(format!("t{task_id}-{started}-{}", std::process::id())));
        let began = crate::fsutil::private_dir(&run)
            .and_then(|()| {
                std::fs::write(
                    run.join("about.json"),
                    json!({"task": task_id, "command": command, "started": started, "limit": limit})
                        .to_string(),
                )
                .map_err(|e| format!("cannot write in {}: {e}", run.display()))
            })
            .and_then(|()| {
                let (followed, shell, line) = shell::followed_to(command, PARTS);
                if let Some(mark) = followed.mark() {
                    std::fs::write(run.join("mark"), mark)
                        .map_err(|e| format!("cannot write in {}: {e}", run.display()))?;
                }
                let vars = [
                    ("WORKROOM_TASK", task_id.to_string()),
                    ("WORKROOM_BRANCH", branch.to_string()),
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
                ];
                launch(&dir, &run, shell, &vars)
            });
        match began {
            Ok(how) => {
                self.note(
                    task_id,
                    "person",
                    "task.after_finish_start",
                    json!({"command": command, "dir": dir.to_string_lossy(), "run": run.to_string_lossy(), "how": how, "again": again, "merge_commit": merged}),
                );
                let first = if again {
                    format!(
                        "Running this project's own step after Finish again, on the merge {}",
                        &merged[..merged.len().min(10)]
                    )
                } else {
                    "Running this project's own step after Finish".to_string()
                };
                self.emit(
                    task_id,
                    0,
                    "note",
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
                self.note(
                    task_id,
                    "person",
                    "task.after_finish",
                    json!({"command": command, "dir": dir.to_string_lossy(), "result": "not started", "why": why}),
                );
                self.emit(
                    task_id,
                    0,
                    "note",
                    json!({"text": format!("The project's command for after Finish could not start: {why}"), "warn": true, "after_finish": "failed"}),
                );
                Err(why)
            }
        }
    }

    /// After a start of Workroom: watch every run that has not been said yet. One that ended while no Workroom ran
    /// (a command that restarted Workroom) is said now.
    pub(super) fn after_finish_resume(self: &Arc<Self>) {
        let Ok(list) = std::fs::read_dir(self.home.join("after-finish")) else {
            return;
        };
        for entry in list.flatten() {
            let run = entry.path();
            if run.is_dir() && !run.join("told").exists() && run.join("about.json").is_file() {
                let me = self.clone();
                std::thread::spawn(move || me.after_finish_watch(run));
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
        self.after_finish_end(&run, &about);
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
                    format!("This project's own step after Finish ended well (0), in {took}: `{command}`."),
                    false,
                ),
                Ok(Some(why)) => (
                    "unsure",
                    format!("This project's own step after Finish, `{command}`, is not known to have gone well, after {took}: {why}."),
                    true,
                ),
                Err(why) => (
                    "failed",
                    format!("Finish merged the work here, but a part of the project's step after Finish, `{command}`, failed after {took}: {why}{}.", verdict::MAY_FAIL),
                    true,
                ),
            },
            Some(124) | Some(137) => (
                "failed",
                format!(
                    "This project's own step after Finish ran longer than {} minutes and was ended: `{command}`.",
                    limit_of(about) / 60
                ),
                true,
            ),
            Some(n) => (
                "failed",
                format!("Finish merged the work here, but the project's step after Finish, `{command}`, failed after {took} (exit code {n})."),
                true,
            ),
            None => (
                "unknown",
                format!("This project's own step after Finish wrote no ending (it was stopped, or the machine went down while it ran): `{command}`."),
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
        self.note(
            task_id,
            "person",
            "task.after_finish",
            json!({"command": command, "run": run.to_string_lossy(), "result": result, "exit_code": code, "seconds": seconds, "output": said,
                "why": parts.unwrap_or_else(Some)}),
        );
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
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": text, "warn": warn, "after_finish": result, "hint": hint, "summary": summary, "output": said,
                "pulls": pulls, "project": project_id}),
        );
    }
}

/// How long a run took, in words a reader takes in at once: seconds under two minutes, else minutes.
fn took_words(seconds: i64) -> String {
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
        let minutes = |wait: u64, longer: u64| limit(wait * 60, longer * 60).as_secs() / 60;
        assert_eq!(minutes(15, 60), 180, "as the settings are by default");
        assert_eq!(minutes(15, 0), 90, "with no longer wait");
        assert_eq!(minutes(90, 60), 240, "the longer of the two");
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
