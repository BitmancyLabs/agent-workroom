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
    // Each requirement is a quoted string, which may hold commas of its own (`"flit_core >=3.12,<5"`).
    let mut out = Vec::new();
    let mut quote: Option<char> = None;
    let mut word = String::new();
    for c in inside.chars() {
        match quote {
            Some(q) if c == q => {
                let w = word.trim();
                if !w.is_empty() {
                    out.push(w.to_string());
                }
                word.clear();
                quote = None;
            }
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => quote = Some(c),
            None => {}
        }
    }
    out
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

/// The packages a list names, each as its name and the version it pins (`""` when it pins none), in its order:
/// a `requirements*.txt` line by line, a `uv.lock` by its `[[package]]` entries less the project itself.
pub(super) fn named_in(list: &str, text: &str) -> Vec<(String, String)> {
    if list == "uv.lock" {
        return text
            .split("[[package]]")
            .skip(1)
            .filter(|b| {
                !b.lines().map(str::trim).any(|l| {
                    l.starts_with("source = { editable") || l.starts_with("source = { virtual")
                })
            })
            .filter_map(|b| {
                let value = |key: &str| {
                    b.lines().map(str::trim).find_map(|l| {
                        l.strip_prefix(key)
                            .and_then(|r| r.trim_start().strip_prefix('='))
                            .map(|v| v.trim().trim_matches('"').to_string())
                    })
                };
                Some((value("name")?, value("version").unwrap_or_default()))
            })
            .collect();
    }
    text.replace("\\\r\n", " ")
        .replace("\\\n", " ")
        .lines()
        .filter_map(|line| {
            let line = line.split(" #").next().unwrap_or("").trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('-') {
                return None;
            }
            let word = line
                .split(|c: char| c.is_whitespace() || c == ';')
                .next()
                .unwrap_or("");
            if word.contains("://") || word.starts_with('.') || word.starts_with('/') {
                return None;
            }
            let (name, version) = match word.split_once("==") {
                Some((n, v)) => (n, v),
                None => (
                    word.split(['<', '>', '=', '!', '~']).next().unwrap_or(word),
                    "",
                ),
            };
            let name = name.split('[').next().unwrap_or(name).trim();
            (!name.is_empty()).then(|| (name.to_string(), version.trim().to_string()))
        })
        .collect()
}

/// A package's name as pip compares them, from a requirement: `Flit_Core >=3.12` is `flit-core`.
fn package_key(requirement: &str) -> String {
    requirement
        .split(|c: char| c.is_whitespace() || "<>=!~;[(".contains(c))
        .next()
        .unwrap_or("")
        .to_lowercase()
        .replace(['_', '.'], "-")
}

/// The first `NAME==VERSION` pip names in `log` after `marker`, as `NAME VERSION`.
fn named_after(log: &str, marker: &str) -> Option<String> {
    let rest = &log[log.find(marker)? + marker.len()..];
    rest.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '"' || c == '\'')
        .find_map(|w| {
            let (n, v) = w.split_once("==")?;
            let v = v.trim_end_matches([',', ':', ';']);
            (!n.is_empty() && !v.is_empty() && !n.contains('/')).then(|| format!("{n} {v}"))
        })
}

/// What went wrong when pip downloaded `list` for Python `python`, in a sentence a person reads; what pip printed
/// (`log`) stays behind it as the details.
pub(super) fn plain_failure(log: &str, list: &str, python: &str) -> String {
    let lower = log.to_lowercase();
    if lower.contains("ran longer than") {
        return format!(
            "Downloading the packages of {list} took too long and was stopped. Try again later."
        );
    }
    if lower.contains("do not match the hashes") {
        let which = named_after(log, "tampered with them.")
            .or_else(|| named_after(log, "DO NOT MATCH THE HASHES"))
            .unwrap_or_else(|| "A package".into());
        return format!(
            "{which}: the file for Python {python} on this computer is not one {list} allows. The list's checksums are \
             for other files, so it was probably made for another Python version or another kind of computer."
        );
    }
    if lower.contains("hashes are required in --require-hashes mode") {
        return format!(
            "{list} gives checksums for some packages but not for all of them, and pip will not download a list like that."
        );
    }
    if lower.contains("could not find a version that satisfies")
        || lower.contains("no matching distribution found")
    {
        let which = named_after(log, "satisfies the requirement")
            .or_else(|| named_after(log, "No matching distribution found for"))
            .unwrap_or_else(|| "A package".into());
        return format!(
            "{which} has no ready-made file for Python {python} on this computer, and Workroom only downloads \
             ready-made files: nothing is built here."
        );
    }
    if [
        "failed to establish a new connection",
        "name or service not known",
        "temporary failure in name resolution",
        "proxyerror",
        "connection refused",
        "network is unreachable",
        "read timed out",
    ]
    .iter()
    .any(|w| lower.contains(w))
    {
        return "The Python package index (pypi.org) could not be reached from this computer. Check its network, then try again.".into();
    }
    format!("pip stopped with an error while downloading the packages of {list}. What it printed is under Details.")
}

/// A download that did not end well: in a sentence, and what was printed behind it.
pub(super) struct Failed {
    pub said: String,
    pub details: String,
}

impl Failed {
    fn plain(said: String, details: String) -> Self {
        Failed { said, details }
    }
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
fn pip_of(python: &Path, scratch: &Path, started: Instant) -> Result<Vec<PathBuf>, Failed> {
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
        Failed::plain(
            format!(
                "{} has no pip to download with, and Workroom could not make a place with one.",
                python.display()
            ),
            why,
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
    version: &str,
) -> Result<Vec<String>, Failed> {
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
            run(cmd, &scratch.join("uv-export.log"), started).map_err(|why| {
                Failed::plain("uv could not read the project's uv.lock.".into(), why)
            })?;
            out
        } else {
            project.join(list)
        };
        let mut cmd = pip_cmd();
        cmd.arg("-r").arg(&file);
        run(cmd, &scratch.join(format!("list-{n}.log")), started)
            .map_err(|why| Failed::plain(plain_failure(&why, list, version), why))?;
    }
    // The build tools the lists do not pin already: a list's pin is the version the project installs.
    let pinned: Vec<String> = lists
        .iter()
        .flat_map(|l| {
            named_in(
                l,
                &std::fs::read_to_string(project.join(l)).unwrap_or_default(),
            )
        })
        .map(|(n, _)| package_key(&n))
        .collect();
    let tools: Vec<String> = std::fs::read_to_string(project.join("pyproject.toml"))
        .map(|t| build_requires(&t))
        .unwrap_or_default()
        .into_iter()
        .filter(|t| !pinned.contains(&package_key(t)))
        .collect();
    if !tools.is_empty() {
        let mut cmd = pip_cmd();
        cmd.args(&tools);
        if let Err(why) = run(cmd, &scratch.join("build.log"), started) {
            let names: Vec<&str> = tools
                .iter()
                .map(|t| {
                    t.split(|c: char| c.is_whitespace() || "<>=!~;[(".contains(c))
                        .next()
                        .unwrap_or(t)
                })
                .collect();
            left.push(format!(
                "{}, which pyproject.toml needs to build the project. {}",
                names.join(", "),
                plain_failure(&why, "pyproject.toml", version)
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

    /// What a project's lists name and what was downloaded of them, the Python they would be downloaded for, and
    /// when that Python is older than the project asks for, the gap with the newer one this computer has.
    pub fn project_packages(&self, project_id: i64) -> R<Value> {
        let project = self.row("projects", project_id)?;
        let dir = PathBuf::from(project["path"].as_str().unwrap_or(""));
        let dest = self.packages_dir(project_id);
        let read = |name: &str| -> Value {
            std::fs::read_to_string(dest.with_file_name(name))
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or(Value::Null)
        };
        let about = read("about.json");
        let failed = read("failed.json");
        let (count, bytes) = files_in(&self.packages_dir(project_id));
        let agent = self.agent_for(&dir.to_string_lossy());
        let lists = crate::first_project::python_lists(&dir);
        let named: Vec<Value> = lists
            .iter()
            .map(|list| {
                let text = std::fs::read_to_string(dir.join(list)).unwrap_or_default();
                let packages: Vec<Value> = named_in(list, &text)
                    .into_iter()
                    .map(|(name, version)| json!({"name": name, "version": version}))
                    .collect();
                json!({"list": list, "packages": packages})
            })
            .collect();
        let python = crate::runtimes::in_sandbox(
            "Python",
            &agent.tools,
            Path::new(crate::runtimes::SYSTEM_BIN),
        )
        .map(|(v, p)| json!({"version": format!("{}.{}.{}", v.0, v.1, v.2), "path": p}));
        let gap = python_gap(&dir, &agent).map(|g| {
            json!({
                "words": g.words(),
                "needs": crate::runtimes::short(g.need.min),
                "found": g.best().map(|(v, d)| json!({"version": format!("{}.{}.{}", v.0, v.1, v.2), "folder": d})),
            })
        });
        Ok(json!({
            "lists": lists,
            "named": named,
            "python": python,
            "gap": gap,
            "downloaded": if count > 0 { json!({"count": count, "bytes": bytes, "about": about}) } else { Value::Null },
            "failed": failed,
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
        if let Some(gap) = python_gap(&dir, &agent) {
            let then = match gap.best() {
                Some((v, d)) => format!(
                    "Python {}.{}.{} is on this computer: show it to agents (add {} to the project's tool folders), \
                     then download.",
                    v.0,
                    v.1,
                    v.2,
                    d.display()
                ),
                None => format!(
                    "Install Python {} or newer, add its folder to the project's tool folders, then download.",
                    crate::runtimes::short(gap.need.min)
                ),
            };
            return Err(no(
                409,
                format!(
                    "{} Packages downloaded for that Python would not fit the project. {then}",
                    gap.words()
                ),
            ));
        }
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
            let shown = format!("{}.{}", version.0, version.1);
            let left = download(
                &dir,
                &found,
                &python,
                uv.as_deref(),
                &fresh,
                &scratch,
                &shown,
            );
            let _ = std::fs::remove_dir_all(&scratch);
            let left = match left {
                Ok(left) => left,
                Err(failed) => {
                    let _ = std::fs::remove_dir_all(&fresh);
                    let _ = std::fs::write(
                        top.join("failed.json"),
                        json!({"said": failed.said, "details": failed.details, "when": now()})
                            .to_string(),
                    );
                    let _ = self.rec(
                        "person",
                        "project.packages",
                        &format!("project/{project_id}"),
                        json!({"project": project_id, "ok": false, "why": failed.said}),
                    );
                    self.emit(0, 0, "state", json!({"project": project_id}));
                    return Err(no(
                        502,
                        format!("The packages could not be downloaded. {}", failed.said),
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
            let _ = std::fs::remove_file(top.join("failed.json"));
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

/// The Python the project at `dir` asks for, when the sandbox `agent` runs in has only an older one, or none.
fn python_gap(dir: &Path, agent: &AgentEntry) -> Option<crate::runtimes::Gap> {
    let home = crate::paths::user_home()?;
    let var = |name: &str| std::env::var(name).ok();
    crate::runtimes::gaps(
        dir,
        &agent.tools,
        Path::new(crate::runtimes::SYSTEM_BIN),
        &home,
        &var,
    )
    .into_iter()
    .find(|g| g.need.kind == "Python")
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
        assert_eq!(
            build_requires("[build-system]\nrequires = [\"flit_core >=3.12,<5\"]\n"),
            vec!["flit_core >=3.12,<5"]
        );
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

    #[test]
    fn a_list_s_packages_are_named_with_the_versions_they_pin() {
        let req = "# pinned\n--find-links /x\nPyYAML==6.0.5 \\\n    --hash=sha256:aa \\\n    --hash=sha256:bb\n\
                   typing-extensions==4.16.0 ; python_full_version < '3.13' \\\n    --hash=sha256:cc\n\
                   requests[socks]>=2 # any\n./local-pkg\nhttps://x.invalid/a.whl\n";
        assert_eq!(
            named_in("requirements-ci.txt", req),
            vec![
                ("PyYAML".to_string(), "6.0.5".to_string()),
                ("typing-extensions".to_string(), "4.16.0".to_string()),
                ("requests".to_string(), String::new()),
            ]
        );
        let lock = "version = 1\n\n[[package]]\nname = \"me\"\nversion = \"0.1.0\"\nsource = { editable = \".\" }\n\n\
                    [[package]]\nname = \"idna\"\nversion = \"3.10\"\nsource = { registry = \"https://pypi.org/simple\" }\n";
        assert_eq!(package_key("Flit_Core >=3.12,<5"), package_key("flit-core"));
        assert_eq!(
            named_in("uv.lock", lock),
            vec![("idna".to_string(), "3.10".to_string())]
        );
    }

    #[test]
    fn what_pip_printed_is_said_in_one_plain_sentence() {
        let hashes = "Collecting PyYAML==6.0.5 (from -r /p/requirements-ci.txt (line 10))\n  Downloading \
                      pyyaml-6.0.5-cp310-cp310-manylinux2014_aarch64.whl (782 kB)\nERROR: THESE PACKAGES DO NOT MATCH \
                      THE HASHES FROM THE REQUIREMENTS FILE. If you have updated the package versions, please update the \
                      hashes. Otherwise, examine the package contents carefully; someone may have tampered with them.\n    \
                      PyYAML==6.0.5 from https://files.pythonhosted.org/packages/86/64/pyyaml-6.0.5-cp310.whl (from -r \
                      /p/requirements-ci.txt (line 10)):\n        Expected sha256 0d38\n             Got        0265\n";
        let said = plain_failure(hashes, "requirements-ci.txt", "3.10");
        assert!(
            said.starts_with("PyYAML 6.0.5: the file for Python 3.10"),
            "{said}"
        );
        assert!(!said.contains("sha256") && !said.contains("http"), "{said}");
        let missing = "ERROR: Could not find a version that satisfies the requirement demo-pkg==9.9 (from versions: none)\n\
                       ERROR: No matching distribution found for demo-pkg==9.9\n";
        assert!(plain_failure(missing, "r.txt", "3.12")
            .starts_with("demo-pkg 9.9 has no ready-made file for Python 3.12"));
        let net = "WARNING: Retrying ... NewConnectionError: Failed to establish a new connection: [Errno -3] Temporary \
                   failure in name resolution\n";
        assert!(plain_failure(net, "r.txt", "3.12").contains("could not be reached"));
        assert!(
            plain_failure("Traceback ...\nKeyError: x", "r.txt", "3.12").contains("under Details")
        );
    }
}
