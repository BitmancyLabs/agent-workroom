//! The language versions a project asks for, and whether agents have them: a project that says it needs Python 3.11
//! (`requires-python` in `pyproject.toml`, `.python-version`) or a Node.js version (`.nvmrc`, `.node-version`,
//! `engines.node` in `package.json`) cannot run its tests in a sandbox that shows an older one, and an agent there
//! learns it only once a test fails, and the person only from the agent's reply.
//!
//! So Workroom reads what the project asks for, what the sandbox has (the tool folders first, then the system's
//! `/usr/bin`, as the sandbox's PATH has them), and what this machine has elsewhere in the usual places (uv's and
//! pyenv's Pythons, nvm's Node.js), and says the gap in words: when a folder is checked before it becomes a project,
//! when a task starts, and to the agent. Nothing here changes a setting: a folder found is offered with the setting that
//! shows it (`agent.tools`), read-only, as `sandbox_tools` offers the rest.
//!
//! It reads files and folder names, and runs a program only to ask it its version (`node --version`), which its
//! folder's name does not say when it is the system's. It runs none that lies in a project: that is the project's own, for
//! the sandbox. What it does run is started in the computer's top folder, with no project's folder on its PATH.

use std::path::{Path, PathBuf};

use crate::checks::{check, Check, Status};

/// Where the sandbox's own programs are: the system's, which it shows read-only.
pub const SYSTEM_BIN: &str = "/usr/bin";

/// A version as major, minor and patch numbers.
pub type Version = (u32, u32, u32);

/// One language a project asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    /// "Python" or "Node.js", as the first-project checks name kinds.
    pub kind: &'static str,
    /// The lowest major and minor version it takes.
    pub min: (u32, u32),
    /// Where it says so: "pyproject.toml (requires-python >=3.11)".
    pub said: String,
}

/// What the sandbox has of a language a project asks for, when that is older.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    pub need: Need,
    /// The version the sandbox would run, and where; none when it has none at all.
    pub have: Option<(Version, PathBuf)>,
    /// Folders of this machine with a version that is new enough, newest first, each with its version.
    pub found: Vec<(Version, PathBuf)>,
}

/// The program a language's version is asked of.
fn program(kind: &str) -> &'static str {
    if kind == "Python" {
        "python3"
    } else {
        "node"
    }
}

/// The first `X.Y` (or `X`) of a version text, past any word before it: `>=3.11` is 3.11, `v20` is 20.0.
fn first_version(text: &str) -> Option<(u32, u32)> {
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let mut parts = text[start..]
        .split(|c: char| !c.is_ascii_digit())
        .take(2)
        .map(|p| p.parse::<u32>().ok());
    let major = parts.next()??;
    let minor = parts.next().flatten().unwrap_or(0);
    Some((major, minor))
}

/// The lowest version a requirement takes (`>=3.11,<4`, `~=3.11`, `^20`, `18.x || 20.x`, `3.11`); none when it only
/// caps one (`<4`) or names none (`lts/*`).
pub fn lowest(spec: &str) -> Option<(u32, u32)> {
    spec.split("||")
        .filter_map(|alt| {
            alt.split([',', ' '])
                .map(str::trim)
                .filter(|c| !c.is_empty() && !c.starts_with('<') && !c.starts_with("!="))
                .find_map(first_version)
        })
        .min()
}

/// The value of `key = "..."` in a TOML file's `[section]`, read as lines: enough for one string.
fn toml_string(text: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == format!("[{section}]");
            continue;
        }
        if !inside {
            continue;
        }
        let Some(rest) = line.strip_prefix(key) else {
            continue;
        };
        let rest = rest.trim_start();
        if let Some(value) = rest.strip_prefix('=') {
            let value = value.trim();
            let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            return value[1..].split(quote).next().map(str::to_string);
        }
    }
    None
}

/// The first line of a small file in `dir`, trimmed; none when it is not there or empty.
fn first_line(dir: &Path, name: &str) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(name)).ok()?;
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))?;
    Some(line.to_string())
}

/// What the project at `dir` asks for, read from its files at the top.
pub fn needs(dir: &Path) -> Vec<Need> {
    let mut out = Vec::new();
    let python = first_line(dir, ".python-version")
        .and_then(|v| first_version(&v).map(|m| (m, format!(".python-version ({v})"))))
        .or_else(|| {
            let text = std::fs::read_to_string(dir.join("pyproject.toml")).ok()?;
            let spec = toml_string(&text, "project", "requires-python")?;
            lowest(&spec).map(|m| (m, format!("pyproject.toml (requires-python {spec})")))
        });
    if let Some((min, said)) = python {
        out.push(Need {
            kind: "Python",
            min,
            said,
        });
    }
    let node = [".nvmrc", ".node-version"]
        .iter()
        .find_map(|name| {
            let v = first_line(dir, name)?;
            first_version(&v).map(|m| (m, format!("{name} ({v})")))
        })
        .or_else(|| {
            let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
            let json: serde_json::Value = serde_json::from_str(&text).ok()?;
            let spec = json["engines"]["node"].as_str()?.to_string();
            lowest(&spec).map(|m| (m, format!("package.json (engines.node {spec})")))
        });
    if let Some((min, said)) = node {
        out.push(Need {
            kind: "Node.js",
            min,
            said,
        });
    }
    out
}

/// A version in a name such as `python3.12`, `cpython-3.12.7-linux-x86_64-gnu`, `3.11.9` or `v20.11.0`.
pub fn version_in_name(name: &str) -> Option<Version> {
    let start = name.find(|c: char| c.is_ascii_digit())?;
    let nums: Vec<u32> = name[start..]
        .split(|c: char| !c.is_ascii_digit())
        .take_while(|p| !p.is_empty())
        .take(3)
        .filter_map(|p| p.parse().ok())
        .collect();
    match nums.as_slice() {
        [major, minor, patch] => Some((*major, *minor, *patch)),
        [major, minor] => Some((*major, *minor, 0)),
        _ => None,
    }
}

/// Whether the program or folder at `path` is the project's own: in its folder `project`, or reached through it. Each
/// link on the way is followed by itself, since one that lies in the project is the project's to change, wherever it
/// leads.
pub fn is_of(project: &Path, path: &Path) -> bool {
    use std::path::Component;
    let roots = [Some(project.to_path_buf()), project.canonicalize().ok()];
    let mut left = path.to_path_buf();
    for _ in 0..40 {
        let mut at = PathBuf::new();
        let mut parts = left.components();
        let next = loop {
            match parts.next() {
                None => return false,
                Some(Component::CurDir) => continue,
                Some(Component::ParentDir) => {
                    at.pop();
                }
                Some(part) => at.push(part),
            }
            if roots.iter().flatten().any(|r| at.starts_with(r)) {
                return true;
            }
            if let Ok(to) = std::fs::read_link(&at) {
                at.pop();
                break at.join(to).join(parts.as_path());
            }
        };
        left = next;
    }
    true
}

/// The version of the Python a virtual environment was made from, as its `pyvenv.cfg` says it.
fn version_of_env(exe: &Path) -> Option<Version> {
    let text = std::fs::read_to_string(exe.parent()?.parent()?.join("pyvenv.cfg")).ok()?;
    text.lines().find_map(|l| {
        let (key, value) = l.split_once('=')?;
        matches!(key.trim(), "version" | "version_info")
            .then(|| version_in_name(value))
            .flatten()
    })
}

/// Whether `path` is the own of one of `projects`.
pub fn of_any(projects: &[PathBuf], path: &Path) -> bool {
    projects.iter().any(|p| is_of(p, path))
}

/// The folders of `path` (a PATH) that are no project's own, and hold no project's program of a name in `started`.
pub fn outside_of(path: &std::ffi::OsStr, projects: &[PathBuf], started: &[&str]) -> Vec<PathBuf> {
    std::env::split_paths(path)
        .filter(|p| p.is_absolute() && !of_any(projects, p))
        .filter(|p| {
            !started.iter().any(|name| {
                let program = p.join(name);
                program.is_file() && of_any(projects, &program)
            })
        })
        .collect()
}

/// The version of a language's program at `exe`, by asking it unless it is the own of one of `projects`; Python's minor version from the name it leads to
/// (`python3` -> `python3.10`), which a shim that answers for another Python cannot change.
pub fn version_of(kind: &str, exe: &Path, projects: &[PathBuf]) -> Option<Version> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    version_on(&path, kind, exe, projects)
}

/// [`version_of`], where programs are found on `path`.
fn version_on(
    path: &std::ffi::OsStr,
    kind: &str,
    exe: &Path,
    projects: &[PathBuf],
) -> Option<Version> {
    let named = (kind == "Python")
        .then(|| std::fs::canonicalize(exe).ok())
        .flatten()
        .and_then(|real| {
            real.file_name()
                .and_then(|n| n.to_str())
                .filter(|n| n.starts_with("python3."))
                .and_then(version_in_name)
        });
    if of_any(projects, exe) {
        return (kind == "Python")
            .then(|| version_of_env(exe))
            .flatten()
            .or(named);
    }
    // The name says the minor version only (`python3.10`): the program says its patch, where it runs and agrees.
    // It may be a script that looks for the next one (pyenv's), so it finds no project's program either.
    let paths = outside_of(path, projects, &[program(kind)]);
    let asked = std::process::Command::new(exe)
        .arg("--version")
        .current_dir("/")
        .env("PATH", std::env::join_paths(paths).unwrap_or_default())
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .and_then(|out| {
            let text = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            version_in_name(text.trim())
        });
    match (named, asked) {
        (Some(n), Some(a)) if (n.0, n.1) == (a.0, a.1) => Some(a),
        (Some(n), _) => Some(n),
        (None, a) => a,
    }
}

/// The program of a language the sandbox would run, and its version: the first of the tool folders that has it, as
/// the sandbox's PATH puts them first, then the system's. `projects` are the folders of all projects.
pub fn in_sandbox(
    kind: &str,
    tools: &[PathBuf],
    system: &Path,
    projects: &[PathBuf],
) -> Option<(Version, PathBuf)> {
    let name = program(kind);
    tools
        .iter()
        .map(|t| agent::entry::programs_of(t).join(name))
        .chain(std::iter::once(system.join(name)))
        .filter(|p| p.is_file())
        .find_map(|p| version_of(kind, &p, projects).map(|v| (v, p)))
}

/// The usual places this machine keeps other versions of a language, each a folder with a `bin`: uv's and pyenv's
/// Pythons, nvm's Node.js versions. `var` reads the environment (uv's own place for them, when it names one).
pub fn on_machine(
    kind: &str,
    home: &Path,
    var: &dyn Fn(&str) -> Option<String>,
) -> Vec<(Version, PathBuf)> {
    let places: Vec<PathBuf> = if kind == "Python" {
        let uv = var("UV_PYTHON_INSTALL_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".local/share/uv/python"));
        vec![uv, home.join(".pyenv/versions")]
    } else {
        vec![home.join(".nvm/versions/node")]
    };
    let name = program(kind);
    let mut out: Vec<(Version, PathBuf)> = places
        .iter()
        .filter_map(|p| std::fs::read_dir(p).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|d| d.join("bin").join(name).is_file())
        .filter_map(|d| {
            let v = d
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(version_in_name)?;
            Some((v, d))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    out
}

/// What the project at `dir` (its folder, or a task's copy of it) asks for that the sandbox has only older, or not at
/// all. `projects` are the folders of all projects.
pub fn gaps(
    dir: &Path,
    projects: &[PathBuf],
    tools: &[PathBuf],
    system: &Path,
    home: &Path,
    var: &dyn Fn(&str) -> Option<String>,
) -> Vec<Gap> {
    needs(dir)
        .into_iter()
        .filter_map(|need| {
            let have = in_sandbox(need.kind, tools, system, projects);
            if have.as_ref().is_some_and(|(v, _)| (v.0, v.1) >= need.min) {
                return None;
            }
            let found = on_machine(need.kind, home, var)
                .into_iter()
                .filter(|(v, _)| (v.0, v.1) >= need.min)
                .collect();
            Some(Gap { need, have, found })
        })
        .collect()
}

/// `3.11`, or `3.12.7` for a version found.
pub fn short(v: (u32, u32)) -> String {
    format!("{}.{}", v.0, v.1)
}
fn full(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

impl Gap {
    /// The gap in words a person reads: what the project asks for, what agents have.
    pub fn words(&self) -> String {
        let have = match &self.have {
            Some((v, _)) => format!("agents here have {} {}", self.need.kind, full(*v)),
            None => format!("agents here have no {}", self.need.kind),
        };
        format!(
            "This project asks for {} {} or newer, but {have}, so its tests can't run in the sandbox.",
            self.need.kind,
            short(self.need.min)
        )
    }

    /// The newest folder found that is new enough.
    pub fn best(&self) -> Option<&(Version, PathBuf)> {
        self.found.first()
    }

    /// What the agent is told of it, one line of the project's note on its work.
    pub fn agent_line(&self) -> String {
        let have = match &self.have {
            Some((v, p)) => format!(
                "the {} in your sandbox is {} ({})",
                self.need.kind,
                full(*v),
                p.display()
            ),
            None => format!("your sandbox has no {}", self.need.kind),
        };
        format!(
            "- The project asks for {} {} or newer, in its {}, and {have}: what needs the newer one cannot run here, \
             and the sandbox has no network to fetch it. Do not try to install another; say so in the first lines of \
             your reply, and that the person can show agents a newer one in the project's tool folders.",
            self.need.kind,
            short(self.need.min),
            self.need.said
        )
    }
}

/// The first-project checks of these gaps: each said, with the setting that shows the newest folder found, for the
/// project (`config` is `workroom config project DIR set`), its tool folders kept.
pub fn checks(gaps: &[Gap], tools: &[PathBuf], config: &str) -> Vec<Check> {
    gaps.iter()
        .map(|g| {
            let mut fix = Vec::new();
            match g.best() {
                Some((v, dir)) => {
                    let value = tools
                        .iter()
                        .map(|t| t.to_string_lossy().into_owned())
                        .chain(std::iter::once(dir.to_string_lossy().into_owned()))
                        .collect::<Vec<_>>()
                        .join(":");
                    fix.push(format!(
                        "{} {} is on this machine. To show it to agents and checks, read-only:",
                        g.need.kind,
                        full(*v)
                    ));
                    fix.push(format!("{config} agent.tools {}", worktree::shell_word(&value)));
                }
                None => fix.push(format!(
                    "Install {} {} or newer in a folder of its own (uv python install {}, say), then show that folder \
                     to agents in the project's tool folders",
                    g.need.kind,
                    short(g.need.min),
                    short(g.need.min)
                )),
            }
            check(
                "language version",
                Status::Warn,
                format!("{} It says so in {}.", g.words(), g.need.said),
                fix,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("wr-runtimes-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_lowest_version_a_requirement_takes_is_read_from_the_usual_ways_of_writing_one() {
        assert_eq!(lowest(">=3.11"), Some((3, 11)));
        assert_eq!(lowest(">=3.11,<4"), Some((3, 11)));
        assert_eq!(lowest("<4, >=3.10"), Some((3, 10)));
        assert_eq!(lowest("~=3.12"), Some((3, 12)));
        assert_eq!(lowest("^20.0.0"), Some((20, 0)));
        assert_eq!(lowest("18.x || 20.x"), Some((18, 0)));
        assert_eq!(lowest("<4"), None);
        assert_eq!(lowest("lts/*"), None);
        assert_eq!(
            version_in_name("cpython-3.12.7-linux-x86_64-gnu"),
            Some((3, 12, 7))
        );
        assert_eq!(version_in_name("python3.10"), Some((3, 10, 0)));
        assert_eq!(version_in_name("v20.11.0"), Some((20, 11, 0)));
        assert_eq!(version_in_name("Python 3.10.12"), Some((3, 10, 12)));
    }

    #[test]
    fn a_project_says_what_it_needs_in_its_own_files() {
        let d = scratch("needs");
        std::fs::write(
            d.join("pyproject.toml"),
            "[build-system]\nrequires-python = \">=2.0\"\n\n[project]\nname = \"x\"\nrequires-python = \">=3.11\"\n",
        )
        .unwrap();
        std::fs::write(d.join("package.json"), r#"{"engines": {"node": ">=20"}}"#).unwrap();
        let n = needs(&d);
        assert_eq!(n.len(), 2);
        assert_eq!((n[0].kind, n[0].min), ("Python", (3, 11)));
        assert!(n[0].said.contains("requires-python >=3.11"));
        assert_eq!((n[1].kind, n[1].min), ("Node.js", (20, 0)));
        // A version file wins: it is the one meant for this folder.
        std::fs::write(d.join(".python-version"), "3.12\n").unwrap();
        assert_eq!(needs(&d)[0].min, (3, 12));
        let _ = std::fs::remove_dir_all(&d);
        assert!(needs(&scratch("none")).is_empty());
    }

    #[test]
    fn a_gap_is_said_with_the_newest_python_found_and_the_setting_that_shows_it() {
        let d = scratch("gap");
        std::fs::write(
            d.join("pyproject.toml"),
            "[project]\nrequires-python = \">=3.11\"\n",
        )
        .unwrap();
        let system = d.join("usr-bin");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(system.join("python3.10"), "").unwrap();
        std::os::unix::fs::symlink("python3.10", system.join("python3")).unwrap();
        let home = d.join("home");
        for v in [
            "cpython-3.11.9-linux-x86_64-gnu",
            "cpython-3.12.7-linux-x86_64-gnu",
            "cpython-3.9.1-linux-x86_64-gnu",
        ] {
            let bin = home.join(".local/share/uv/python").join(v).join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            // As uv makes it: python3 leads to python3.X.
            let exe = format!("python3.{}", version_in_name(v).unwrap().1);
            std::fs::write(bin.join(&exe), "").unwrap();
            std::os::unix::fs::symlink(&exe, bin.join("python3")).unwrap();
        }
        let none = |_: &str| None;
        let g = gaps(&d, std::slice::from_ref(&d), &[], &system, &home, &none);
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].have.as_ref().map(|h| h.0), Some((3, 10, 0)));
        assert_eq!(g[0].found.len(), 2, "3.9 is too old");
        assert!(g[0]
            .best()
            .unwrap()
            .1
            .ends_with("cpython-3.12.7-linux-x86_64-gnu"));
        assert!(g[0]
            .words()
            .contains("asks for Python 3.11 or newer, but agents here have Python 3.10.0"));
        assert!(g[0]
            .agent_line()
            .contains("say so in the first lines of your reply"));
        let c = checks(
            &g,
            &[PathBuf::from("/opt/tools")],
            "workroom config project /w set",
        );
        assert_eq!(c.len(), 1);
        assert!(c[0].fix.iter().any(|f| f
            .starts_with("workroom config project /w set agent.tools /opt/tools:")
            && f.contains("cpython-3.12.7")));
        // A tool folder with a new enough one closes the gap: the sandbox runs it first.
        let shown = g[0].best().unwrap().1.clone();
        assert!(gaps(
            &d,
            std::slice::from_ref(&d),
            &[shown],
            &system,
            &home,
            &none
        )
        .is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_program_of_the_project_is_not_run_to_learn_its_version() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = testdir::TestDir::new("workroom", "runtimes-own");
        let (project, out) = (dir.path().join("project"), dir.path().join("out"));
        let (bin, linked) = (project.join(".venv/bin"), project.join("linked"));
        let ran = dir.path().join("ran");
        for d in [&bin, &linked, &out] {
            std::fs::create_dir_all(d).unwrap();
        }
        let script = format!("#!/bin/sh\ntouch '{}'\necho Python 3.9.9\n", ran.display());
        for f in [bin.join("python3"), bin.join("node"), out.join("python3")] {
            std::fs::write(&f, &script).unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        symlink(out.join("python3"), linked.join("python3")).unwrap();
        symlink(&out, project.join("env")).unwrap();
        symlink(project.join("env"), dir.path().join("through")).unwrap();
        std::fs::write(
            project.join(".venv/pyvenv.cfg"),
            "home = /x\nversion = 3.12.4\n",
        )
        .unwrap();
        let version =
            |kind: &str, exe: PathBuf| version_of(kind, &exe, std::slice::from_ref(&project));
        assert_eq!(version("Python", bin.join("python3")), Some((3, 12, 4)));
        assert_eq!(version("Python", linked.join("python3")), None);
        for link in [project.join("env"), dir.path().join("through")] {
            assert_eq!(version("Python", link.join("python3")), None);
        }
        assert_eq!(version("Node.js", bin.join("node")), None);
        // Nor one of another project, which a tool folder may name.
        let other = [dir.path().join("other"), project.clone()];
        let tools = [project.join(".venv")];
        let sandbox = |kind| in_sandbox(kind, &tools, Path::new("/none"), &other);
        assert_eq!(sandbox("Node.js"), None);
        assert_eq!(sandbox("Python").map(|(v, _)| v), Some((3, 12, 4)));
        assert!(!ran.exists());
        assert_eq!(version("Python", out.join("python3")), Some((3, 9, 9)));
        assert!(ran.exists());
        // One that is asked starts in no project's folder.
        let places = dir.path().join("places");
        let script = format!(
            "#!/bin/sh\n{{ pwd; echo \"$PATH\"; }} >'{}'\necho v20.1.0\n",
            places.display()
        );
        std::fs::write(out.join("node"), script).unwrap();
        std::fs::set_permissions(out.join("node"), std::fs::Permissions::from_mode(0o755)).unwrap();
        // Nor is a project's folder on its PATH, or one that leads to a project's program of that name.
        symlink(bin.join("node"), dir.path().join("node")).unwrap();
        let path = std::env::join_paths([&bin, &dir.path().to_path_buf(), &out]).unwrap();
        let node = version_on(&path, "Node.js", &out.join("node"), &other);
        assert_eq!(node, Some((20, 1, 0)));
        assert_eq!(
            std::fs::read_to_string(&places).unwrap(),
            format!("/\n{}\n", out.display())
        );
    }
}
