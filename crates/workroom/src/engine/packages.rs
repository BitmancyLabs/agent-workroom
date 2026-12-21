//! A project's Python packages, downloaded once: an agent's sandbox, a check's and a setup's have no network, so a
//! project whose tests install the packages its lists pin (`requirements*.txt`, `uv.lock`) cannot run them there
//! unless the packages are on this machine where the sandbox can read them. The package caches a machine has are
//! not enough: they hold what was installed before, often not every version a list pins, and pip asks its index
//! even for a package it has cached.
//!
//! So the person can have Workroom download them, once, with a button (`POST /api/projects/N/packages`):
//!
//! - **Only the packages the project's lists pin**, as prebuilt files (`pip download --only-binary=:all:`), with the
//!   hashes a list gives checked, plus the build tools its `pyproject.toml` names. Nothing of the project runs, and no
//!   package is built or installed on this machine.
//! - **For the Python the sandbox runs**: the project's tool folders first, then the system's, as an agent's
//!   commands find it, so the files fit it.
//! - **Into a folder of Workroom's own** beside its data folder (`workroom-packages/pN/python`), replaced whole by
//!   the next download, and shown to the project's agents, checks and setups read-only at its own path. pip and uv are told it (`PIP_FIND_LINKS`,
//!   `UV_FIND_LINKS`), and where the sandbox has no way to the package index, not to ask it (`PIP_NO_INDEX`,
//!   `UV_OFFLINE`). So the project's own install (`make venv`, `pip install -r ...`) works in the sandbox as written,
//!   in the folder it runs in.
//!
//! It is written to the record (`project.packages`). The person is told once a project, when a task starts, that its
//! lists name packages agents cannot download, and where the button is.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use super::*;

/// The longest a download may run.
const DOWNLOAD_TIME: Duration = Duration::from_secs(10 * 60);
/// How much of the end of what it printed is kept.
const KEPT: usize = 3000;
/// The hosts pip and uv download from: an agent whose network reaches them is not told to stay off the index.
const INDEX_HOSTS: [&str; 2] = ["pypi.org", "files.pythonhosted.org"];

/// The build tools a `pyproject.toml` names (`[build-system] requires`), as written.
pub(super) fn build_requires(pyproject: &str) -> Vec<String> {
    let mut in_build = false;
    let mut collecting = false;
    let mut text = String::new();
    for line in pyproject.lines() {
        let t = line.trim();
        if t.starts_with('[') && !collecting {
            in_build = t == "[build-system]";
            continue;
        }
        if !in_build {
            continue;
        }
        if !collecting {
            if let Some(rest) = t.strip_prefix("requires") {
                if let Some(rest) = rest.trim_start().strip_prefix('=') {
                    collecting = true;
                    text.push_str(rest);
                }
            }
        } else {
            text.push_str(t);
        }
        if collecting && text.contains(']') {
            break;
        }
    }
    let Some(inside) = text
        .split_once('[')
        .and_then(|(_, r)| r.split_once(']'))
        .map(|(i, _)| i)
    else {
        return Vec::new();
    };
    inside
        .split(',')
        .map(|s| s.trim().trim_matches(|c| c == '"' || c == '\''))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// What pip and uv are told in a sandbox that shows the folder `dir`: where the packages are, and, `offline`, not to
/// ask the package index.
pub(super) fn env_for(dir: &str, offline: bool) -> Vec<(&'static str, String)> {
    let mut out = vec![
        ("PIP_FIND_LINKS", dir.to_string()),
        ("UV_FIND_LINKS", dir.to_string()),
    ];
    if offline {
        out.push(("PIP_NO_INDEX", "1".into()));
        out.push(("UV_OFFLINE", "1".into()));
    }
    out
}

/// Whether an agent's network reaches the package index.
pub(super) fn reaches_index(agent: &AgentEntry) -> bool {
    agent
        .egress
        .iter()
        .any(|(host, _)| INDEX_HOSTS.contains(&host.as_str()))
}

/// Run `cmd` to its end or [`DOWNLOAD_TIME`], with what it prints in `log`; `Err` with the end of it when it did not
/// end with 0.
fn run(mut cmd: Command, log: &Path, started: Instant) -> Result<(), String> {
    let out =
        std::fs::File::create(log).map_err(|e| format!("cannot write {}: {e}", log.display()))?;
    let err = out
        .try_clone()
        .map_err(|e| format!("cannot write {}: {e}", log.display()))?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|e| format!("it could not start: {e}"))?;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if started.elapsed() > DOWNLOAD_TIME => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "it ran longer than {} minutes and was ended",
                    DOWNLOAD_TIME.as_secs() / 60
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(format!("its end could not be read: {e}")),
        }
    };
    if status.success() {
        return Ok(());
    }
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let tail: String = {
        let chars: Vec<char> = text.trim().chars().collect();
        chars[chars.len().saturating_sub(KEPT)..].iter().collect()
    };
    Err(format!("it ended with {status}:\n{tail}"))
}

/// pip as `python` runs it: its own, else one in a virtual environment made for the download.
fn pip_of(python: &Path, scratch: &Path, started: Instant) -> Result<Vec<PathBuf>, String> {
    let has = Command::new(python)
        .args(["-m", "pip", "--version"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if has {
        return Ok(vec![python.to_path_buf(), "-m".into(), "pip".into()]);
    }
    let venv = scratch.join("venv");
    let mut cmd = Command::new(python);
    cmd.args(["-m", "venv"]).arg(&venv);
    run(cmd, &scratch.join("venv.log"), started).map_err(|why| {
        format!(
            "{} has no pip to download with, and no virtual environment could be made with one: {why}",
            python.display()
        )
    })?;
    Ok(vec![venv.join("bin/python"), "-m".into(), "pip".into()])
}

/// Download the packages of `lists` (paths from `project`) for `python` into `dest`, with `uv` to read a `uv.lock`.
/// What was left out, in words.
fn download(
    project: &Path,
    lists: &[String],
    python: &Path,
    uv: Option<&Path>,
    dest: &Path,
    scratch: &Path,
) -> Result<Vec<String>, String> {
    let started = Instant::now();
    let pip = pip_of(python, scratch, started)?;
    let pip_cmd = || {
        let mut c = Command::new(&pip[0]);
        c.args(&pip[1..])
            .current_dir(project)
            .env("PIP_DISABLE_PIP_VERSION_CHECK", "1")
            .env("PIP_NO_INPUT", "1")
            .env("PIP_PROGRESS_BAR", "off")
            .env_remove("PIP_NO_INDEX")
            .env_remove("PIP_FIND_LINKS")
            .args(["download", "--only-binary=:all:", "--dest"])
            .arg(dest);
        c
    };
    let mut left = Vec::new();
    for (n, list) in lists.iter().enumerate() {
        let file = if list == "uv.lock" {
            let Some(uv) = uv else {
                left.push("uv.lock (uv is not on this machine to read it)".to_string());
                continue;
            };
            let out = scratch.join("uv-lock.txt");
            let mut cmd = Command::new(uv);
            cmd.current_dir(project)
                .args([
                    "export",
                    "--frozen",
                    "--no-emit-project",
                    "--format",
                    "requirements-txt",
                    "-o",
                ])
                .arg(&out);
            run(cmd, &scratch.join("uv-export.log"), started)
                .map_err(|why| format!("uv.lock could not be read: {why}"))?;
            out
        } else {
            project.join(list)
        };
        let mut cmd = pip_cmd();
        cmd.arg("-r").arg(&file);
        run(cmd, &scratch.join(format!("list-{n}.log")), started)
            .map_err(|why| format!("the packages of {list} could not be downloaded: {why}"))?;
    }
    let tools = std::fs::read_to_string(project.join("pyproject.toml"))
        .map(|t| build_requires(&t))
        .unwrap_or_default();
    if !tools.is_empty() {
        let mut cmd = pip_cmd();
        cmd.args(&tools);
        if let Err(why) = run(cmd, &scratch.join("build.log"), started) {
            left.push(format!(
                "the build tools pyproject.toml names ({}): {}",
                tools.join(", "),
                why.lines().last().unwrap_or("")
            ));
        }
    }
    Ok(left)
}

/// The files in a folder and their size in all.
fn files_in(dir: &Path) -> (usize, u64) {
    std::fs::read_dir(dir)
        .map(|e| {
            e.flatten()
                .filter_map(|e| e.metadata().ok().filter(|m| m.is_file()))
                .fold((0, 0), |(n, b), m| (n + 1, b + m.len()))
        })
        .unwrap_or((0, 0))
}

/// One download at a time for each project.
static DOWNLOADING: Mutex<Vec<i64>> = Mutex::new(Vec::new());

impl Engine {
    /// Where downloaded packages are kept: beside Workroom's data folder, not in it, since no sandbox is shown any of
    /// that (`~/.local/share/workroom-packages` for `~/.local/share/workroom`).
    pub(super) fn packages_root(&self) -> PathBuf {
        let name = self
            .home
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "workroom".into());
        self.home.with_file_name(format!("{name}-packages"))
    }

    /// The folder a project's packages are downloaded into.
    pub(super) fn packages_dir(&self, project_id: i64) -> PathBuf {
        self.packages_root()
            .join(format!("p{project_id}"))
            .join("python")
    }

    /// The agent a project's checks and setups run as: the one its folder's settings give, with its downloaded
    /// packages shown.
    pub(super) fn project_agent(&self, project: &Value) -> AgentEntry {
        let mut agent = self.agent_for(project["path"].as_str().unwrap_or(""));
        if let Some(id) = project["id"].as_i64() {
            agent.extra_ro.extend(self.packages_bind(id));
        }
        agent
    }

    /// The read-only bind of a project's downloaded packages, at their own path, when it has any.
    pub(super) fn packages_bind(&self, project_id: i64) -> Option<(String, String)> {
        let dir = self.packages_dir(project_id);
        (files_in(&dir).0 > 0).then(|| {
            let p = dir.to_string_lossy().into_owned();
            (p.clone(), p)
        })
    }

    /// The folder of a task's project's downloaded packages, as a sandbox shows it, when the agent has it.
    pub(super) fn packages_shown(&self, agent: &AgentEntry) -> Option<String> {
        let top = self.packages_root();
        agent
            .extra_ro
            .iter()
            .find(|(src, _)| Path::new(src).starts_with(&top))
            .map(|(_, dst)| dst.clone())
    }

    /// What a project's lists name and what was downloaded of them.
    pub fn project_packages(&self, project_id: i64) -> R<Value> {
        let project = self.row("projects", project_id)?;
        let dir = PathBuf::from(project["path"].as_str().unwrap_or(""));
        let about: Value =
            std::fs::read_to_string(self.packages_dir(project_id).with_file_name("about.json"))
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or(Value::Null);
        let (count, bytes) = files_in(&self.packages_dir(project_id));
        let agent = self.agent_for(&dir.to_string_lossy());
        Ok(json!({
            "lists": crate::first_project::python_lists(&dir),
            "downloaded": if count > 0 { json!({"count": count, "bytes": bytes, "about": about}) } else { Value::Null },
            "index": reaches_index(&agent),
            "busy": lock(&DOWNLOADING).contains(&project_id),
        }))
    }

    /// Download the packages a project's lists pin, for the Python its sandbox runs, into Workroom's folder for them.
    pub fn download_packages(&self, project_id: i64) -> R<Value> {
        let project = self.row("projects", project_id)?;
        if project["kind"].as_str() == Some(chats::CHATS) {
            return Err(no(409, "a quick chat has no packages"));
        }
        let dir = PathBuf::from(project["path"].as_str().unwrap_or(""));
        let found = crate::first_project::python_lists(&dir);
        if found.is_empty() {
            return Err(no(
                409,
                "this project has no list of Python packages at its top (requirements.txt, uv.lock) to download from",
            ));
        }
        let agent = self.agent_for(&dir.to_string_lossy());
        let Some((version, python)) = crate::runtimes::in_sandbox(
            "Python",
            &agent.tools,
            Path::new(crate::runtimes::SYSTEM_BIN),
        ) else {
            return Err(no(
                409,
                "the sandbox has no Python to download packages for: add one to the project's tool folders first",
            ));
        };
        {
            let mut busy = lock(&DOWNLOADING);
            if busy.contains(&project_id) {
                return Err(no(409, "its packages are being downloaded now"));
            }
            busy.push(project_id);
        }
        let out = (|| {
            let dest = self.packages_dir(project_id);
            let top = dest.parent().unwrap_or(&dest).to_path_buf();
            let fresh = top.join("python.new");
            let scratch = top.join("scratch");
            for d in [&fresh, &scratch] {
                let _ = std::fs::remove_dir_all(d);
                crate::fsutil::private_dir(d).map_err(|e| no(500, e))?;
            }
            let uv = which("uv");
            let left = download(&dir, &found, &python, uv.as_deref(), &fresh, &scratch);
            let _ = std::fs::remove_dir_all(&scratch);
            let left = match left {
                Ok(left) => left,
                Err(why) => {
                    let _ = std::fs::remove_dir_all(&fresh);
                    let _ = self.rec(
                        "person",
                        "project.packages",
                        &format!("project/{project_id}"),
                        json!({"project": project_id, "ok": false, "why": why}),
                    );
                    return Err(no(
                        502,
                        format!("The packages could not be downloaded: {why}"),
                    ));
                }
            };
            let _ = std::fs::remove_dir_all(&dest);
            std::fs::rename(&fresh, &dest)
                .map_err(|e| no(500, format!("cannot keep the download: {e}")))?;
            let (count, bytes) = files_in(&dest);
            let about = json!({
                "lists": found, "left_out": left, "when": now(),
                "python": format!("{}.{}.{}", version.0, version.1, version.2),
            });
            let _ = std::fs::write(top.join("about.json"), about.to_string());
            self.rec(
                "person",
                "project.packages",
                &format!("project/{project_id}"),
                json!({"project": project_id, "ok": true, "count": count, "bytes": bytes, "lists": found, "left_out": left}),
            )
            .map_err(|e| no(500, format!("the download could not be written to the record: {e}")))?;
            self.emit(0, 0, "state", json!({"project": project_id}));
            Ok(())
        })();
        lock(&DOWNLOADING).retain(|p| *p != project_id);
        out?;
        self.project_packages(project_id)
    }

    /// Tell the person, when a task's first turn starts, that its project lists Python packages its agents cannot
    /// download, and where the button is. Once a project; not when they are downloaded or the network reaches the
    /// index.
    pub(in crate::engine) fn packages_notice(&self, ctx: &TurnCtx) {
        if ctx.turn_no != 1 || ctx.read_only || self.is_chat(ctx.task_id) {
            return;
        }
        let Ok(task) = self.task(ctx.task_id) else {
            return;
        };
        let Ok(project) = self.row("projects", task.project_id) else {
            return;
        };
        let dir = PathBuf::from(project["path"].as_str().unwrap_or(""));
        let found = crate::first_project::python_lists(&dir);
        if found.is_empty() || self.packages_bind(task.project_id).is_some() {
            return;
        }
        if self
            .task_agent(ctx.task_id)
            .is_ok_and(|a| reaches_index(&a))
        {
            return;
        }
        let earlier = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT COUNT(*) AS n FROM events e JOIN tasks t ON t.id = e.task_id \
                     WHERE t.project_id = ?1 AND e.kind = 'note' AND e.data LIKE '%\"packages\":true%'",
                    params![task.project_id],
                )
            })
            .ok()
            .flatten()
            .and_then(|r| r["n"].as_i64())
            .unwrap_or(0);
        if earlier > 0 {
            return;
        }
        self.emit(
            ctx.task_id,
            ctx.sid,
            "note",
            json!({"text": format!(
                "This project lists Python packages ({}), and agents here have no network to download them, so its \
                 tests may not run. To fix it once, press Download packages in the project's settings: Workroom \
                 fetches the exact packages the lists name, and agents and checks install them from there.",
                found.join(", ")
            ), "packages": true}),
        );
    }
}

/// A program on Workroom's own PATH.
fn which(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|p| p.join(name))
            .find(|p| p.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_tools_are_read_from_pyproject_on_one_line_or_many() {
        assert_eq!(
            build_requires("[project]\nname = \"x\"\n\n[build-system]\nrequires = [\"setuptools>=61\", 'wheel']\nbuild-backend = \"x\"\n"),
            vec!["setuptools>=61", "wheel"]
        );
        assert_eq!(
            build_requires("[build-system]\nrequires = [\n  \"hatchling\",\n]\n[tool.x]\nrequires = [\"no\"]\n"),
            vec!["hatchling"]
        );
        assert!(build_requires("[project]\nrequires = [\"no\"]\n").is_empty());
    }

    #[test]
    fn pip_and_uv_are_told_the_folder_and_offline_not_to_ask_the_index() {
        let on = env_for("/p", false);
        assert_eq!(
            on,
            vec![
                ("PIP_FIND_LINKS", "/p".into()),
                ("UV_FIND_LINKS", "/p".into())
            ]
        );
        let off = env_for("/p", true);
        assert!(
            off.contains(&("PIP_NO_INDEX", "1".into()))
                && off.contains(&("UV_OFFLINE", "1".into()))
        );
    }
}
